use crate::utils::JoystickState;

#[cfg(target_os = "linux")]
pub use super::linux::Joystick;
#[cfg(windows)]
pub use super::windows::Joystick;

/// One drain of the platform queue. The delta keeps the last value per code;
/// the ordered edge list also retains press/release pairs between polls.
#[derive(Debug, Default)]
pub struct JoystickEvents {
    pub delta: JoystickState,
    pub button_events: Vec<(u16, bool)>,
}

impl JoystickEvents {
    /// Ignore evdev auto-repeat (2); only physical transitions affect Trigger.
    pub(super) fn record_button(&mut self, code: u16, value: i32) {
        match value {
            1 => {
                self.delta.buttons.insert(code, 1);
                self.button_events.push((code, true));
            }
            0 => {
                self.delta.buttons.insert(code, 0);
                self.button_events.push((code, false));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_repeat_is_not_a_release_and_delta_keeps_last_edge() {
        let mut events = JoystickEvents::default();
        events.record_button(288, 1);
        events.record_button(288, 2);
        assert_eq!(events.delta.buttons.get(&288), Some(&1));
        assert_eq!(events.button_events, vec![(288, true)]);

        events.record_button(288, 0);
        assert_eq!(events.delta.buttons.get(&288), Some(&0));
        assert_eq!(events.button_events, vec![(288, true), (288, false)]);
    }
}
