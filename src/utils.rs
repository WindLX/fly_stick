use crate::inner::description::{DeviceDescription, DeviceItem};

use std::collections::HashMap;

use pyo3::{prelude::*, types::PyDict};

/// Joystick information containing path and name
#[derive(Debug, Clone)]
#[pyclass(from_py_object)]
pub struct JoystickInfo {
    #[pyo3(get)]
    pub path: String,
    #[pyo3(get)]
    pub name: String,
}

#[pymethods]
impl JoystickInfo {
    #[new]
    pub fn new(path: String, name: String) -> Self {
        Self { path, name }
    }
}

#[derive(Debug, Clone, Default)]
#[pyclass(from_py_object)]
/// Represents input data from a joystick or game controller device.
///
/// This structure contains axes, button, and hat values. `PyJoystick.get_state()`
/// returns values from this read's event delta; `PyDevicePool` returns accumulated
/// snapshots. Each map is keyed by a hardware code.
///
/// # Fields
///
/// * `axes` - A mapping of axis identifiers to their normalized values (-1.0 to 1.0)
/// * `buttons` - A mapping of button identifiers to their press state (0 = released, 1 = pressed)
/// * `hats` - A mapping of hat identifiers to their directional state (-1, 0, or 1)
///
/// Python receives copies of these maps; edits do not affect the reader.
pub struct JoystickState {
    #[pyo3(get)]
    pub axes: HashMap<u16, f32>,
    #[pyo3(get)]
    pub buttons: HashMap<u16, u8>,
    #[pyo3(get)]
    pub hats: HashMap<u16, i8>,
}

#[pymethods]
impl JoystickState {
    /// Creates a new JoystickState instance with empty input data.
    #[new]
    pub fn new() -> Self {
        JoystickState {
            axes: HashMap::new(),
            buttons: HashMap::new(),
            hats: HashMap::new(),
        }
    }

    pub fn __eq__(&self, other: &Self) -> bool {
        self == other
    }

    pub fn __repr__(&self) -> String {
        format!(
            "JoystickState {{ axes: {:?}, buttons: {:?}, hats: {:?} }}",
            self.axes, self.buttons, self.hats
        )
    }

    /// Copy the three numeric-code maps into a Python dictionary.
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let dict = PyDict::new(py);

        // Convert axes
        let axes_dict = PyDict::new(py);
        for (code, value) in &self.axes {
            axes_dict.set_item(*code, *value)?;
        }
        dict.set_item("axes", axes_dict)?;

        // Convert buttons
        let buttons_dict = PyDict::new(py);
        for (code, value) in &self.buttons {
            buttons_dict.set_item(*code, *value)?;
        }
        dict.set_item("buttons", buttons_dict)?;

        // Convert hats
        let hats_dict = PyDict::new(py);
        for (code, value) in &self.hats {
            hats_dict.set_item(*code, *value)?;
        }
        dict.set_item("hats", hats_dict)?;

        Ok(dict)
    }

    /// Project only declared, present codes. Missing aliases use decimal code strings.
    pub fn to_alias_dict<'py>(
        &self,
        py: Python<'py>,
        desc: &DeviceDescription,
    ) -> PyResult<Bound<'py, PyDict>> {
        let result_dict = PyDict::new(py);

        let axes_dict = self.get_alias_axes(py, desc)?;
        result_dict.set_item("axes", axes_dict)?;

        let buttons_dict = self.get_alias_buttons(py, desc)?;
        result_dict.set_item("buttons", buttons_dict)?;

        let hats_dict = self.get_alias_hats(py, desc)?;
        result_dict.set_item("hats", hats_dict)?;

        Ok(result_dict)
    }

    /// Copy present \1 into a dictionary keyed by alias or decimal code.
    pub fn get_alias_axes<'py>(
        &self,
        py: Python<'py>,
        desc: &DeviceDescription,
    ) -> PyResult<Bound<'py, PyDict>> {
        let axes_alias_map = Self::find_by_alias(&desc.axes, &self.axes);
        let axes_dict = PyDict::new(py);
        for (alias, value) in axes_alias_map {
            axes_dict.set_item(alias, value)?;
        }
        Ok(axes_dict)
    }

    /// Copy present \1 into a dictionary keyed by alias or decimal code.
    pub fn get_alias_buttons<'py>(
        &self,
        py: Python<'py>,
        desc: &DeviceDescription,
    ) -> PyResult<Bound<'py, PyDict>> {
        let buttons_alias_map = Self::find_by_alias(&desc.buttons, &self.buttons);
        let buttons_dict = PyDict::new(py);
        for (alias, value) in buttons_alias_map {
            buttons_dict.set_item(alias, value)?;
        }
        Ok(buttons_dict)
    }

    /// Copy present \1 into a dictionary keyed by alias or decimal code.
    pub fn get_alias_hats<'py>(
        &self,
        py: Python<'py>,
        desc: &DeviceDescription,
    ) -> PyResult<Bound<'py, PyDict>> {
        let hats_alias_map = Self::find_by_alias(&desc.hats, &self.hats);
        let hats_dict = PyDict::new(py);
        for (alias, value) in hats_alias_map {
            hats_dict.set_item(alias, value)?;
        }
        Ok(hats_dict)
    }
}

impl JoystickState {
    // Helper function to find value by alias
    fn find_by_alias<T: Clone>(items: &[DeviceItem], data: &HashMap<u16, T>) -> HashMap<String, T> {
        items
            .iter()
            .filter_map(|item| {
                let value = data.get(&item.code)?;
                let key = item.alias.clone().unwrap_or_else(|| item.code.to_string());
                Some((key, value.clone()))
            })
            .collect()
    }
}

// Implement PartialEq for JoystickState to enable comparison
impl PartialEq for JoystickState {
    fn eq(&self, other: &Self) -> bool {
        self.axes == other.axes && self.buttons == other.buttons && self.hats == other.hats
    }
}

/// Enumerate device names and opaque paths suitable for opening a reader.
#[pyfunction]
pub fn fetch_connected_joysticks() -> PyResult<Vec<JoystickInfo>> {
    Ok(enumerate_devices()?)
}

#[cfg(windows)]
pub(crate) use crate::inner::windows::enumerate_devices;

#[cfg(target_os = "linux")]
pub(crate) fn enumerate_devices() -> std::io::Result<Vec<JoystickInfo>> {
    let devices = evdev::enumerate().collect::<Vec<_>>();
    let mut device_list = Vec::new();

    for (path, device) in devices {
        let device_info = JoystickInfo {
            path: path.to_string_lossy().to_string(),
            name: device.name().unwrap_or("Unknown").to_string(),
        };
        device_list.push(device_info);
    }

    Ok(device_list)
}

/// Controls how the device pool presents button states.
/// `Trigger` delivers a press pulse once per reader cursor, merging presses that
/// occurred between observations. `Hold` returns the current physical button state.
/// Hat and axis states remain persistent in both modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[pyclass(from_py_object)]
pub enum DeviceButtonMode {
    Trigger,
    Hold,
}

#[pymethods]
impl DeviceButtonMode {
    #[new]
    pub fn new(mode: &str) -> PyResult<Self> {
        match mode {
            "trigger" => Ok(DeviceButtonMode::Trigger),
            "hold" => Ok(DeviceButtonMode::Hold),
            _ => Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "Invalid button mode. Use 'trigger' or 'hold'.",
            )),
        }
    }

    #[staticmethod]
    pub fn trigger() -> Self {
        DeviceButtonMode::Trigger
    }

    #[staticmethod]
    pub fn hold() -> Self {
        DeviceButtonMode::Hold
    }

    pub fn __repr__(&self) -> String {
        match self {
            DeviceButtonMode::Trigger => "DeviceButtonMode.Trigger".to_string(),
            DeviceButtonMode::Hold => "DeviceButtonMode.Hold".to_string(),
        }
    }

    pub fn __str__(&self) -> String {
        match self {
            DeviceButtonMode::Trigger => "Trigger".to_string(),
            DeviceButtonMode::Hold => "Hold".to_string(),
        }
    }

    pub fn __eq__(&self, other: &Self) -> bool {
        self == other
    }
}
