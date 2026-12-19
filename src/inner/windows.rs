//! GameInput v0: one independent history cursor per open device.
use super::{controller::Frame, description::DeviceDescription, hid, joystick::JoystickEvents};
use crate::utils::{JoystickInfo, JoystickState};
use std::{
    ffi::{c_char, c_void, CStr},
    io,
    sync::Mutex,
};

struct Identity {
    id: [u8; 32],
    name: String,
}
type Devices = Mutex<Vec<Identity>>;

// Opaque COM references owned by one Joystick. SDK signatures live in gameinput.cpp.
#[repr(C)]
#[derive(Default)]
struct Session {
    api: *mut c_void,
    device: *mut c_void,
    cursor: *mut c_void,
}

// GameInput interfaces are free-threaded; only &mut Joystick advances the cursor.
unsafe impl Send for Session {}
unsafe impl Sync for Session {}

unsafe extern "C" {
    fn stick_list(ctx: *const c_void) -> i32;
    fn stick_open(s: *mut Session, id: *const [u8; 32], counts: *mut u32) -> i32;
    fn stick_close(s: *mut Session);
    fn stick_next(
        s: *mut Session,
        counts: *const u32,
        axes: *mut f32,
        buttons: *mut u8,
        hats: *mut u32,
    ) -> i32;
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { stick_close(self) }
    }
}

/// S_FALSE denotes an exhausted history, not a disconnected device.
fn check(hr: i32, op: &str) -> io::Result<bool> {
    match hr {
        0 => Ok(true),
        1 => Ok(false),
        _ => Err(io::Error::other(format!("{op}: HRESULT 0x{hr:08X}"))),
    }
}

// Blocking enumeration drains its callbacks before releasing the borrowed collection.
#[no_mangle]
unsafe extern "C" fn fly_stick_collect_device(
    ctx: *const Devices,
    id: *const [u8; 32],
    vid: u16,
    pid: u16,
    name: *const c_char,
) {
    // SAFETY: GameInput owns both pointers during the callback only.
    let id = unsafe { *id };
    let name = if name.is_null() {
        format!("{vid:04X}:{pid:04X}")
    } else {
        unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    };
    let mut devices = unsafe { &*ctx }.lock().unwrap();
    if !devices.iter().any(|d| d.id == id) {
        devices.push(Identity { id, name });
    }
}

pub(crate) fn enumerate_devices() -> io::Result<Vec<JoystickInfo>> {
    let devices = Devices::default();
    check(
        unsafe { stick_list(std::ptr::from_ref(&devices).cast()) },
        "enumerate GameInput devices",
    )?;
    Ok(devices
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|device| {
            use std::fmt::Write;
            let mut path = String::from("gameinput:");
            for byte in device.id {
                write!(path, "{byte:02x}").unwrap();
            }
            let name = hid::product_name(&device.id).unwrap_or(device.name);
            JoystickInfo { path, name }
        })
        .collect())
}

/// Own the COM references and reuse two frames for every history read.
pub struct Joystick {
    id: [u8; 32],
    session: Session,
    current: Frame,
    next: Frame,
}

impl Joystick {
    /// Reopen the exact application-local ID, never a device at the same list index.
    pub fn new(path: &str) -> io::Result<Self> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a path from fetch_connected_joysticks()",
            )
        };
        let hex = path
            .strip_prefix("gameinput:")
            .filter(|s| s.len() == 64 && s.is_ascii())
            .ok_or_else(invalid)?;
        let mut id = [0; 32];
        for (i, byte) in id.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| invalid())?;
        }
        let mut session = Session::default();
        let mut counts = [0; 3];
        check(
            unsafe { stick_open(&mut session, &id, counts.as_mut_ptr()) },
            "open GameInput device",
        )?;
        let current = Frame::new(counts)?;
        Ok(Self {
            id,
            session,
            next: current.clone(),
            current,
        })
    }

    /// The pool alone supplies a profile. Direct PyJoystick reads remain deltas.
    pub(super) fn seed(
        &mut self,
        desc: &DeviceDescription,
        state: &mut JoystickState,
    ) -> io::Result<()> {
        self.current.validate_codes(desc)?;
        if desc
            .axes
            .iter()
            .chain(&desc.buttons)
            .chain(&desc.hats)
            .any(|i| i.hid_usage.is_some())
        {
            hid::initialize(&self.id, desc, &mut self.current)?;
        }
        self.current.seed(state);
        Ok(())
    }

    /// Return changes only; a stationary controller produces an empty map.
    pub fn get_state(&mut self) -> io::Result<JoystickState> {
        Ok(self.get_events()?.delta)
    }

    /// Keep ordered edges even when the last state in a batch equals the first.
    pub fn get_events(&mut self) -> io::Result<JoystickEvents> {
        let mut events = JoystickEvents::default();
        // Drain this device's history in order, not just its latest snapshot.
        // SAFETY: counts come from the three live output buffers. The SDK writes
        // at most that many elements and retains no buffer pointers.
        while check(
            unsafe {
                stick_next(
                    &mut self.session,
                    [
                        self.next.axes.len() as u32,
                        self.next.buttons.len() as u32,
                        self.next.hats.len() as u32,
                    ]
                    .as_ptr(),
                    self.next.axes.as_mut_ptr(),
                    self.next.buttons.as_mut_ptr(),
                    self.next.hats.as_mut_ptr(),
                )
            },
            "read GameInput history",
        )? {
            self.next.append(&self.current, &mut events)?;
            std::mem::swap(&mut self.current, &mut self.next);
        }
        Ok(events)
    }
}
