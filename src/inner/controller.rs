//! GameInput's generic controller reports use zero-based indices per category.
use super::{description::DeviceDescription, joystick::JoystickEvents};
use crate::utils::JoystickState;
use std::io;

/// Full device state before projection: unit axes, binary keys and one index per POV.
#[derive(Clone, Debug)]
pub(super) struct Frame {
    pub axes: Vec<f32>,
    pub buttons: Vec<u8>,
    pub hats: Vec<u32>,
}

// Center, then clockwise from north. Public hat Y increases downward.
const POV: [(i8, i8); 9] = [
    (0, 0),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];

impl Frame {
    pub fn new([axes, buttons, hats]: [u32; 3]) -> io::Result<Self> {
        if axes > 65536 || buttons > 65536 || hats > 32768 {
            return Err(io::Error::other("controller exceeds u16 code range"));
        }
        Ok(Self {
            axes: vec![0.5; axes as usize],
            buttons: vec![0; buttons as usize],
            hats: vec![0; hats as usize],
        })
    }

    /// Reject mismatched profiles before any HID access or indexed writes.
    pub fn validate_codes(&self, desc: &DeviceDescription) -> io::Result<()> {
        for (kind, items, count) in [
            ("axis", &desc.axes, self.axes.len()),
            ("button", &desc.buttons, self.buttons.len()),
            ("hat component", &desc.hats, 2 * self.hats.len()),
        ] {
            for item in items {
                if item.code as usize >= count {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("unknown GameInput {kind} {}", item.code),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Only write fields declared in the profile. A held button at startup
    /// is physical state, not a rising edge for Trigger consumers.
    pub fn seed(&self, state: &mut JoystickState) {
        for (&code, v) in &mut state.axes {
            *v = 2. * self.axes[code as usize] - 1.;
        }
        for (&code, v) in &mut state.buttons {
            *v = self.buttons[code as usize];
        }
        for (&code, v) in &mut state.hats {
            let (x, y) = POV[self.hats[(code / 2) as usize] as usize];
            *v = if code % 2 == 0 { x } else { y };
        }
    }

    /// Only changed components enter the delta; retain every button edge.
    pub fn append(&self, old: &Self, out: &mut JoystickEvents) -> io::Result<()> {
        for (i, (&v, &was)) in self.axes.iter().zip(&old.axes).enumerate() {
            if v != was {
                out.delta.axes.insert(i as u16, 2. * v - 1.);
            }
        }
        for (i, (&v, &was)) in self.buttons.iter().zip(&old.buttons).enumerate() {
            if v != was {
                out.record_button(i as u16, v.into());
            }
        }
        for (i, (&v, &was)) in self.hats.iter().zip(&old.hats).enumerate() {
            let &(x, y) = POV
                .get(v as usize)
                .ok_or_else(|| io::Error::other("invalid GameInput switch"))?;
            let (px, py) = POV[was as usize];
            if x != px {
                out.delta.hats.insert((2 * i) as u16, x);
            }
            if y != py {
                out.delta.hats.insert((2 * i + 1) as u16, y);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inner::description::DeviceDescription;

    #[test]
    fn history_preserves_short_press_and_hat_return() {
        let idle = Frame::new([4, 16, 1]).unwrap();
        let mut active = idle.clone();
        active.axes[0] = 1.;
        active.buttons[0] = 1;
        active.buttons[15] = 1;
        active.hats[0] = 2;
        let mut events = JoystickEvents::default();
        active.append(&idle, &mut events).unwrap();
        assert_eq!((events.delta.hats[&0], events.delta.hats[&1]), (1, -1));
        assert_eq!(events.delta.axes[&0], 1.);
        idle.append(&active, &mut events).unwrap();
        assert_eq!(
            events.button_events,
            [(0, true), (15, true), (0, false), (15, false)]
        );
        assert_eq!(events.delta.buttons[&0], 0);
        assert_eq!(events.delta.hats[&1], 0);
    }

    #[test]
    fn rejects_invalid_code_and_overflow() {
        let desc: DeviceDescription = toml::from_str("axes=[{code=4}]").unwrap();
        let frame = Frame::new([4, 0, 0]).unwrap();
        assert_eq!(
            frame.validate_codes(&desc).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(Frame::new([0, 0, 32769]).is_err());
    }
}
