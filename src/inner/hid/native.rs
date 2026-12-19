//! Windows-only HID access. All buffers are sized from HIDP_CAPS; neither
//! report sizes nor the order of descriptor fields are device conventions.
use super::{populate, DeviceDescription, Field, Frame, Value};
use std::{
    ffi::c_void,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;

unsafe extern "C" {
    fn stick_hid(id: *const [u8; 32], read: bool, handle: *mut *mut c_void) -> i32;
}

/// GameInput resolves the exact collection, including when two devices share a name.
fn open(id: &[u8; 32], read: bool) -> io::Result<OwnedHandle> {
    let mut handle = std::ptr::null_mut();
    // SAFETY: stick_hid transfers exactly one CreateFile handle on S_OK.
    let hr = unsafe { stick_hid(id, read, &mut handle) };
    if hr != 0 {
        return Err(io::Error::other(format!(
            "open HID interface: HRESULT 0x{hr:08X}"
        )));
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// Some GameInput devices have no HID interface. Product strings are optional
/// enumeration metadata, not a prerequisite for receiving controller events.
pub(in crate::inner) fn product_name(id: &[u8; 32]) -> Option<String> {
    let handle = match open(id, false) {
        Ok(handle) => handle,
        Err(e) => {
            log::debug!("HID product metadata unavailable: {e}");
            return None;
        }
    };
    let mut maker = [0u16; 128];
    let mut product = [0u16; 128];
    // SAFETY: HidD string lengths are byte counts including the terminating NUL.
    unsafe {
        if !HidD_GetProductString(
            handle.as_raw_handle(),
            product.as_mut_ptr().cast(),
            size_of_val(&product) as u32,
        ) {
            return None;
        }
        if !HidD_GetManufacturerString(
            handle.as_raw_handle(),
            maker.as_mut_ptr().cast(),
            size_of_val(&maker) as u32,
        ) {
            maker.fill(0);
        }
    }
    let text = |s: &[u16]| {
        String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap())
            .trim()
            .to_owned()
    };
    let (maker, product) = (text(&maker), text(&product));
    if product.is_empty() {
        return None;
    }
    Some(if product.starts_with(&maker) {
        product
    } else {
        format!("{maker} {product}")
    })
}

/// The preparsed descriptor is allocated by hid.dll, not Rust's allocator.
struct Descriptor(PHIDP_PREPARSED_DATA);
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            HidD_FreePreparsedData(self.0);
        }
    }
}

fn status(code: i32) -> io::Result<()> {
    if code == HIDP_STATUS_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::other(format!("HID parser status 0x{code:08X}")))
    }
}

pub(in crate::inner) fn initialize(
    id: &[u8; 32],
    desc: &DeviceDescription,
    frame: &mut Frame,
) -> io::Result<()> {
    let handle = open(id, true)?;
    let mut pp = 0;
    let mut caps = HIDP_CAPS::default();
    // SAFETY: descriptor and handle outlive every query. SDK lengths below
    // are element counts for capability arrays, byte counts for reports.
    if !unsafe { HidD_GetPreparsedData(handle.as_raw_handle(), &mut pp) } {
        return Err(io::Error::last_os_error());
    }
    let descriptor = Descriptor(pp);
    status(unsafe { HidP_GetCaps(descriptor.0, &mut caps) })?;
    let mut nv = caps.NumberInputValueCaps;
    let mut nb = caps.NumberInputButtonCaps;
    let mut values = vec![HIDP_VALUE_CAPS::default(); nv.into()];
    let mut buttons = vec![HIDP_BUTTON_CAPS::default(); nb.into()];
    if nv > 0 {
        status(unsafe { HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut nv, pp) })?;
    }
    if nb > 0 {
        status(unsafe { HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut nb, pp) })?;
    }
    let mut fields = Vec::new();
    // IsRange selects the active member of each SDK union. Ignore arrays:
    // HidP_GetData cannot supply them as individual scalar controls.
    for cap in &values[..nv as usize] {
        if !cap.IsAbsolute || (!cap.IsRange && cap.ReportCount != 1) {
            continue;
        }
        let (first, last, index) = unsafe {
            if cap.IsRange {
                let r = cap.Anonymous.Range;
                (r.UsageMin, r.UsageMax, r.DataIndexMin)
            } else {
                let r = cap.Anonymous.NotRange;
                (r.Usage, r.Usage, r.DataIndex)
            }
        };
        fields.push(Field {
            page: cap.UsagePage,
            first,
            last,
            index,
            report: cap.ReportID,
            collection: cap.LinkCollection,
            value: Some(Value {
                min: cap.LogicalMin,
                max: cap.LogicalMax,
                bits: cap.BitSize,
                has_null: cap.HasNull,
            }),
        });
    }
    for cap in &buttons[..nb as usize] {
        let (first, last, index) = unsafe {
            if cap.IsRange {
                let r = cap.Anonymous.Range;
                (r.UsageMin, r.UsageMax, r.DataIndexMin)
            } else {
                let r = cap.Anonymous.NotRange;
                (r.Usage, r.Usage, r.DataIndex)
            }
        };
        fields.push(Field {
            page: cap.UsagePage,
            first,
            last,
            index,
            report: cap.ReportID,
            collection: cap.LinkCollection,
            value: None,
        });
    }
    let mut report = vec![0u8; caps.InputReportByteLength.into()];
    let capacity = unsafe { HidP_MaxDataListLength(HidP_Input, pp) };
    if report.is_empty() || capacity == 0 {
        return Err(io::Error::other("empty HID input descriptor"));
    }
    let mut data = vec![HIDP_DATA::default(); capacity as usize];
    populate(frame, desc, &fields, |report_id| {
        report.fill(0);
        report[0] = report_id;
        let mut count = capacity;
        // SAFETY: both buffers have the sizes obtained from this same descriptor.
        unsafe {
            if !HidD_GetInputReport(
                handle.as_raw_handle(),
                report.as_mut_ptr().cast(),
                report.len() as u32,
            ) {
                return Err(io::Error::last_os_error());
            }
            if report[0] != report_id {
                return Err(io::Error::other("unexpected HID report ID"));
            }
            status(HidP_GetData(
                HidP_Input,
                data.as_mut_ptr(),
                &mut count,
                pp,
                report.as_mut_ptr(),
                report.len() as u32,
            ))?;
            Ok(data[..count as usize]
                .iter()
                .map(|d| (d.DataIndex, d.Anonymous.RawValue))
                .collect())
        }
    })
}
