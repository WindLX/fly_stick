use super::joystick::JoystickEvents;
use crate::utils::JoystickState;

use std::collections::HashMap;
use std::path::Path;

use evdev::Device;

/// Non-blocking evdev reader with capabilities and axis limits cached at open.
pub struct Joystick {
    device: Device,
    axes: Vec<evdev::AbsoluteAxisCode>,
    buttons: Vec<evdev::KeyCode>,
    hats: Vec<evdev::AbsoluteAxisCode>,
    axis_info: HashMap<evdev::AbsoluteAxisCode, (i32, i32)>,
}

impl Joystick {
    /// Open an enumerated event node and separate directional hats from analog axes.
    pub fn new(device_path: &str) -> Result<Self, std::io::Error> {
        let device = Device::open(Path::new(device_path))?;

        // Set device to non-blocking mode
        device.set_nonblocking(true)?;

        let mut axes = Vec::new();
        let mut buttons = Vec::new();
        let mut hats = Vec::new();
        let mut axis_info = HashMap::new();

        if let Ok(abs_info) = device.get_absinfo() {
            for (axis, info) in abs_info {
                axis_info.insert(axis, (info.minimum(), info.maximum()));
                if axis == evdev::AbsoluteAxisCode::ABS_HAT0X
                    || axis == evdev::AbsoluteAxisCode::ABS_HAT0Y
                {
                    hats.push(axis);
                } else {
                    axes.push(axis);
                }
            }
        }

        if let Some(key_info) = device.supported_keys() {
            for key in key_info {
                buttons.push(key);
            }
        }

        Ok(Joystick {
            device,
            axes,
            buttons,
            hats,
            axis_info,
        })
    }

    /// Drain pending events; no input produces empty maps rather than an error.
    pub fn get_state(&mut self) -> Result<JoystickState, std::io::Error> {
        self.get_events().map(|events| events.delta)
    }

    /// Preserve ordered key edges as well as the final value of each changed code.
    pub fn get_events(&mut self) -> Result<JoystickEvents, std::io::Error> {
        let mut events = JoystickEvents::default();

        match self.device.fetch_events() {
            Ok(fetch_events) => {
                for event in fetch_events {
                    match event.destructure() {
                        evdev::EventSummary::Key(_, key_type, value) => {
                            if self.buttons.contains(&key_type) {
                                events.record_button(key_type.code(), value);
                            }
                        }
                        evdev::EventSummary::AbsoluteAxis(_, axis, value) => {
                            if let Some((min, max)) = self.axis_info.get(&axis) {
                                let normalized =
                                    (value - min) as f32 / (max - min) as f32 * 2.0 - 1.0;
                                if self.axes.contains(&axis) {
                                    events.delta.axes.insert(axis.0, normalized);
                                } else if self.hats.contains(&axis) {
                                    let value = if value < 0 {
                                        -1
                                    } else if value > 0 {
                                        1
                                    } else {
                                        0
                                    };
                                    events.delta.hats.insert(axis.0, value);
                                }
                            }
                        }
                        _ => (),
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                // No events available, return empty state
            }
            Err(e) => {
                return Err(e);
            }
        }

        Ok(events)
    }
}
