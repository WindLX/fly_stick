use crate::utils::JoystickState;

use std::fs;

use pyo3::prelude::*;
use serde::{Deserialize, Serialize};

/// A runtime code and its optional Windows cold-start selector.
///
/// HID usage is (usage page, usage ID), never a byte offset or a GameInput index.
/// Report and link collection only disambiguate repeated usages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[pyclass(from_py_object)]
pub struct DeviceItem {
    #[pyo3(get)]
    pub code: u16,
    #[pyo3(get)]
    pub alias: Option<String>,
    #[pyo3(get)]
    pub hid_usage: Option<(u16, u16)>,
    #[pyo3(get)]
    pub hid_report_id: Option<u8>,
    #[pyo3(get)]
    pub hid_collection: Option<u16>,
}

impl DeviceItem {
    pub fn new(code: u16, alias: Option<String>) -> Self {
        Self {
            code,
            alias,
            hid_usage: None,
            hid_report_id: None,
            hid_collection: None,
        }
    }

    fn validate_selector(&self) -> Result<(), String> {
        if self.hid_usage.is_none()
            && (self.hid_report_id.is_some() || self.hid_collection.is_some())
        {
            return Err(format!(
                "code {}: hid_report_id and hid_collection require hid_usage",
                self.code
            ));
        }
        Ok(())
    }
}

#[pymethods]
impl DeviceItem {
    #[new]
    #[pyo3(signature = (code, alias=None, *, hid_usage=None, hid_report_id=None, hid_collection=None))]
    fn from_python(
        code: u16,
        alias: Option<String>,
        hid_usage: Option<(u16, u16)>,
        hid_report_id: Option<u8>,
        hid_collection: Option<u16>,
    ) -> PyResult<Self> {
        let item = Self {
            code,
            alias,
            hid_usage,
            hid_report_id,
            hid_collection,
        };
        item.validate_selector()
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        Ok(item)
    }
}

/// One physical device, matched by exact name and optionally by path.
/// The three code namespaces are independent. Unlisted controls stay out of pool snapshots.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[pyclass(from_py_object)]
pub struct DeviceDescription {
    #[serde(default = "default_device_name")]
    #[pyo3(get)]
    pub device_name: String,
    #[serde(default)]
    #[pyo3(get)]
    pub device_path: Option<String>,
    #[pyo3(get)]
    pub author: Option<String>,
    #[pyo3(get)]
    pub created: Option<String>,
    #[pyo3(get)]
    pub description: Option<String>,
    #[serde(default)]
    #[pyo3(get)]
    pub axes: Vec<DeviceItem>,
    #[serde(default)]
    #[pyo3(get)]
    pub buttons: Vec<DeviceItem>,
    #[serde(default)]
    #[pyo3(get)]
    pub hats: Vec<DeviceItem>,
}

fn default_device_name() -> String {
    "Unknown Device".to_string()
}

#[pymethods]
/// Python and TOML constructors enforce the same code and alias constraints.
impl DeviceDescription {
    #[new]
    #[pyo3(signature = (device_name=None, author=None, created=None, description=None, axes=None, buttons=None, hats=None, device_path=None))]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device_name: Option<String>,
        author: Option<String>,
        created: Option<String>,
        description: Option<String>,
        axes: Option<Vec<DeviceItem>>,
        buttons: Option<Vec<DeviceItem>>,
        hats: Option<Vec<DeviceItem>>,
        device_path: Option<String>,
    ) -> PyResult<Self> {
        let description = Self {
            device_name: device_name.unwrap_or_else(default_device_name),
            device_path,
            author,
            created,
            description,
            axes: axes.unwrap_or_default(),
            buttons: buttons.unwrap_or_default(),
            hats: hats.unwrap_or_default(),
        };
        description
            .validate()
            .map_err(PyErr::new::<pyo3::exceptions::PyValueError, _>)?;
        Ok(description)
    }

    /// Create a DeviceDescription instance from a TOML file.
    ///
    /// # Arguments
    /// * `toml_file` - Path to the TOML file containing device configuration
    ///
    /// # Returns
    /// DeviceDescription instance with axes, buttons, and hats populated
    #[staticmethod]
    pub fn from_toml(toml_file: &str) -> PyResult<Self> {
        let content = fs::read_to_string(toml_file)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyIOError, _>(e.to_string()))?;
        let device: DeviceDescription = toml::from_str(&content)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyValueError, _>(e.to_string()))?;
        device
            .validate()
            .map_err(PyErr::new::<pyo3::exceptions::PyValueError, _>)?;
        Ok(device)
    }

    /// Build a state dictionary from the device description.
    ///
    /// # Returns
    /// An independent zero snapshot, not a read from hardware.
    pub fn build_state(&self) -> JoystickState {
        let mut input_data = JoystickState::new();

        for axis in &self.axes {
            input_data.axes.insert(axis.code, 0.0);
        }

        for button in &self.buttons {
            input_data.buttons.insert(button.code, 0);
        }

        for hat in &self.hats {
            input_data.hats.insert(hat.code, 0);
        }

        input_data
    }
}

impl DeviceDescription {
    /// Validate each namespace separately, including collisions with decimal keys.
    pub fn validate(&self) -> Result<(), String> {
        if self.device_name.trim().is_empty() {
            return Err("device_name must not be empty".to_string());
        }
        if self
            .device_path
            .as_ref()
            .is_some_and(|path| path.trim().is_empty())
        {
            return Err("device_path must not be empty when provided".to_string());
        }
        for (kind, items) in [
            ("axes", &self.axes),
            ("buttons", &self.buttons),
            ("hats", &self.hats),
        ] {
            let mut codes = std::collections::HashSet::new();
            let mut keys = std::collections::HashSet::new();
            for item in items {
                item.validate_selector()?;
                if !codes.insert(item.code) {
                    return Err(format!("duplicate {kind} code {}", item.code));
                }
                let key = item.alias.as_deref().unwrap_or("");
                if item
                    .alias
                    .as_ref()
                    .is_some_and(|alias| alias.trim().is_empty())
                {
                    return Err(format!("{kind} alias must not be empty"));
                }
                let key = if key.is_empty() {
                    item.code.to_string()
                } else {
                    key.to_string()
                };
                if !keys.insert(key.clone()) {
                    return Err(format!("duplicate {kind} alias key {key:?}"));
                }
            }
        }
        Ok(())
    }

    /// Create a DeviceDescription instance from a TOML file (Rust-only version).
    pub fn from_toml_rust(toml_file: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let content = fs::read_to_string(toml_file)?;
        let device: DeviceDescription = toml::from_str(&content)?;
        device
            .validate()
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        Ok(device)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_device_item_creation() {
        let item = DeviceItem::new(1, Some("test_alias".to_string()));
        assert_eq!(item.code, 1);
        assert_eq!(item.alias, Some("test_alias".to_string()));

        let item_no_alias = DeviceItem::new(2, None);
        assert_eq!(item_no_alias.code, 2);
        assert_eq!(item_no_alias.alias, None);
    }

    #[test]
    fn test_input_data_creation() {
        let input_data = JoystickState::new();
        assert!(input_data.axes.is_empty());
        assert!(input_data.buttons.is_empty());
        assert!(input_data.hats.is_empty());
    }

    #[test]
    fn test_device_description_creation() {
        let desc = DeviceDescription::new(
            Some("Test Device".to_string()),
            Some("Test Author".to_string()),
            Some("2023-01-01".to_string()),
            Some("Test Description".to_string()),
            Some(vec![DeviceItem::new(0, Some("X".to_string()))]),
            Some(vec![DeviceItem::new(1, Some("Button A".to_string()))]),
            Some(vec![DeviceItem::new(2, Some("Hat".to_string()))]),
            Some("/dev/input/event0".to_string()),
        )
        .unwrap();

        assert_eq!(desc.device_name, "Test Device");
        assert_eq!(desc.device_path.as_deref(), Some("/dev/input/event0"));
        assert_eq!(desc.author, Some("Test Author".to_string()));
        assert_eq!(desc.created, Some("2023-01-01".to_string()));
        assert_eq!(desc.description, Some("Test Description".to_string()));
        assert_eq!(desc.axes.len(), 1);
        assert_eq!(desc.buttons.len(), 1);
        assert_eq!(desc.hats.len(), 1);
    }

    #[test]
    fn test_device_description_defaults() {
        let desc = DeviceDescription::new(None, None, None, None, None, None, None, None).unwrap();
        assert_eq!(desc.device_name, "Unknown Device");
        assert_eq!(desc.author, None);
        assert_eq!(desc.created, None);
        assert_eq!(desc.description, None);
        assert!(desc.axes.is_empty());
        assert!(desc.buttons.is_empty());
        assert!(desc.hats.is_empty());
        assert_eq!(desc.device_path, None);
    }

    #[test]
    fn test_device_description_validation_rejects_duplicate_code_and_key() {
        let duplicate_code = DeviceDescription::new(
            None,
            None,
            None,
            None,
            Some(vec![
                DeviceItem::new(1, None),
                DeviceItem::new(1, Some("roll".to_string())),
            ]),
            None,
            None,
            None,
        );
        assert!(duplicate_code.is_err());

        let duplicate_key = DeviceDescription::new(
            None,
            None,
            None,
            None,
            Some(vec![
                DeviceItem::new(1, None),
                DeviceItem::new(2, Some("1".to_string())),
            ]),
            None,
            None,
            None,
        );
        assert!(duplicate_key.is_err());
    }

    #[test]
    fn test_build_state_empty() {
        let desc = DeviceDescription::new(None, None, None, None, None, None, None, None).unwrap();
        let input_data = desc.build_state();
        assert!(input_data.axes.is_empty());
        assert!(input_data.buttons.is_empty());
        assert!(input_data.hats.is_empty());
    }

    #[test]
    fn test_build_state_with_items() {
        let desc = DeviceDescription::new(
            None,
            None,
            None,
            None,
            Some(vec![DeviceItem::new(0, None), DeviceItem::new(1, None)]),
            Some(vec![DeviceItem::new(2, None)]),
            Some(vec![DeviceItem::new(3, None)]),
            None,
        )
        .unwrap();

        let input_data = desc.build_state();

        assert_eq!(input_data.axes.len(), 2);
        assert_eq!(input_data.axes.get(&0), Some(&0.0));
        assert_eq!(input_data.axes.get(&1), Some(&0.0));

        assert_eq!(input_data.buttons.len(), 1);
        assert_eq!(input_data.buttons.get(&2), Some(&0));

        assert_eq!(input_data.hats.len(), 1);
        assert_eq!(input_data.hats.get(&3), Some(&0));
    }

    #[test]
    fn test_from_toml_rust_valid() {
        let toml_content = r#"
device_name = "Test Gamepad"
author = "Test Author"
created = "2023-01-01"
description = "A test gamepad"

[[axes]]
code = 0
alias = "X"

[[axes]]
code = 1
alias = "Y"

[[buttons]]
code = 304
alias = "A"

[[hats]]
code = 16
alias = "DPAD"
"#;

        let mut temp_file = NamedTempFile::new().unwrap();
        temp_file.write_all(toml_content.as_bytes()).unwrap();
        let path = temp_file.path().to_str().unwrap();

        let desc = DeviceDescription::from_toml_rust(path).unwrap();
        assert_eq!(desc.device_name, "Test Gamepad");
        assert_eq!(desc.author, Some("Test Author".to_string()));
        assert_eq!(desc.axes.len(), 2);
        assert_eq!(desc.buttons.len(), 1);
        assert_eq!(desc.hats.len(), 1);
        assert_eq!(desc.axes[0].code, 0);
        assert_eq!(desc.axes[0].alias, Some("X".to_string()));
    }

    #[test]
    fn test_from_toml_rust_minimal() {
        let toml_content = r#"
# Minimal TOML with defaults
"#;

        let mut temp_file = NamedTempFile::new().unwrap();
        temp_file.write_all(toml_content.as_bytes()).unwrap();
        let path = temp_file.path().to_str().unwrap();

        let desc = DeviceDescription::from_toml_rust(path).unwrap();
        assert_eq!(desc.device_name, "Unknown Device");
        assert_eq!(desc.author, None);
        assert!(desc.axes.is_empty());
        assert!(desc.buttons.is_empty());
        assert!(desc.hats.is_empty());
    }

    #[test]
    fn test_from_toml_rust_file_not_found() {
        let result = DeviceDescription::from_toml_rust("nonexistent_file.toml");
        assert!(result.is_err());
    }

    #[test]
    fn test_from_toml_rust_invalid_toml() {
        let invalid_toml = r#"
device_name = "Test
invalid toml content
"#;

        let mut temp_file = NamedTempFile::new().unwrap();
        temp_file.write_all(invalid_toml.as_bytes()).unwrap();
        let path = temp_file.path().to_str().unwrap();

        let result = DeviceDescription::from_toml_rust(path);
        assert!(result.is_err());
    }

    #[test]
    fn test_serde_serialization() {
        let desc = DeviceDescription::new(
            Some("Test Device".to_string()),
            Some("Author".to_string()),
            None,
            None,
            Some(vec![DeviceItem::new(0, Some("X".to_string()))]),
            None,
            None,
            None,
        )
        .unwrap();

        let serialized = toml::to_string(&desc).unwrap();
        let deserialized: DeviceDescription = toml::from_str(&serialized).unwrap();

        assert_eq!(desc.device_name, deserialized.device_name);
        assert_eq!(desc.author, deserialized.author);
        assert_eq!(desc.axes.len(), deserialized.axes.len());
        assert_eq!(desc.axes[0].code, deserialized.axes[0].code);
    }

    #[test]
    fn test_toml_optional_device_path_roundtrip() {
        let desc = DeviceDescription::new(
            Some("Test Device".to_string()),
            None,
            None,
            None,
            None,
            None,
            None,
            Some("/dev/input/event5".to_string()),
        )
        .unwrap();
        let serialized = toml::to_string(&desc).unwrap();
        let deserialized: DeviceDescription = toml::from_str(&serialized).unwrap();
        assert_eq!(
            deserialized.device_path.as_deref(),
            Some("/dev/input/event5")
        );
    }
}
