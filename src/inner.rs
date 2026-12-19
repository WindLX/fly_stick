//! Select native I/O at compile time. Frame and HID decoding also run in host tests.

#[cfg(any(windows, test))]
mod controller;
pub mod description;
pub mod device_pool;
#[cfg(any(windows, test))]
mod hid;
pub mod joystick;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
pub(crate) mod windows;
