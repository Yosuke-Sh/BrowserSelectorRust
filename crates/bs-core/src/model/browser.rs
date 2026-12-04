use super::DATE_MIN;
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize_repr, Deserialize_repr)]
#[repr(u8)]
pub enum BrowserType {
    #[default]
    Custom = 0,
    Chrome = 1,
    Firefox = 2,
    Edge = 3,
    Safari = 4,
    Opera = 5,
    InternetExplorer = 6,
    Brave = 7,
    Vivaldi = 8,
}

/// A launchable browser entry (`browsers.json` is an array of these).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Browser {
    pub id: Uuid,
    pub r#type: BrowserType,
    pub name: String,
    pub executable_path: String,
    pub icon_path: String,
    pub icon_index: i32,
    pub arguments: String,
    pub is_default: bool,
    pub is_enabled: bool,
    pub display_order: i32,
    /// ISO-8601 text, kept as-is.
    pub last_used: String,
    pub use_count: i32,
    pub hotkey: String,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            r#type: BrowserType::Custom,
            name: String::new(),
            executable_path: String::new(),
            icon_path: String::new(),
            icon_index: 0,
            arguments: String::new(),
            is_default: false,
            is_enabled: true,
            display_order: 0,
            last_used: DATE_MIN.into(),
            use_count: 0,
            hotkey: String::new(),
        }
    }
}

impl Browser {
    /// C# `IsValid`: name and path must be non-blank.
    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty() && !self.executable_path.trim().is_empty()
    }

    /// C# `DisplayName`.
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            "Unknown Browser"
        } else {
            &self.name
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_get_defaults() {
        let b: Browser = serde_json::from_str(r#"{"Name":"X","Unknown":1}"#).unwrap();
        assert!(b.is_enabled);
        assert_eq!(b.last_used, DATE_MIN);
        assert!(!b.is_valid());
        assert_eq!(Browser::default().display_name(), "Unknown Browser");
    }

    #[test]
    fn type_is_numeric() {
        let json = serde_json::to_string(&BrowserType::Brave).unwrap();
        assert_eq!(json, "7");
    }
}
