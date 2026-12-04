use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize_repr, Deserialize_repr)]
#[repr(u8)]
pub enum LogLevel {
    Trace = 0,
    Debug = 1,
    #[default]
    Information = 2,
    Warning = 3,
    Error = 4,
    Critical = 5,
}

/// `logsettings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct LogSettings {
    pub enable_logging: bool,
    pub log_level: LogLevel,
    /// Empty means "use the default folder".
    pub log_output_folder: String,
    /// MB.
    pub max_log_file_size: i32,
    pub log_retention_days: i32,
    pub enable_console_logging: bool,
    pub enable_file_logging: bool,
    pub log_file_prefix: String,
    pub log_file_suffix: String,
    pub timestamp_format: String,
    pub log_message_template: String,
}

impl Default for LogSettings {
    fn default() -> Self {
        Self {
            enable_logging: true,
            log_level: LogLevel::Information,
            log_output_folder: String::new(),
            max_log_file_size: 10,
            log_retention_days: 30,
            enable_console_logging: true,
            enable_file_logging: true,
            log_file_prefix: "BrowserSelector".into(),
            log_file_suffix: "log".into(),
            timestamp_format: "yyyy-MM-dd HH:mm:ss.fff".into(),
            log_message_template: "[{Timestamp}] [{Level}] [{EventId}] [{Category}] {RequestTarget} {UserInfo} {ProcessTarget} {ProcessAction} {ProcessResult} {Message}".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_is_numeric() {
        let s: LogSettings = serde_json::from_str(r#"{"LogLevel":4}"#).unwrap();
        assert_eq!(s.log_level, LogLevel::Error);
        assert_eq!(serde_json::to_value(&s).unwrap()["LogLevel"], 4);
        assert_eq!(s.log_file_prefix, "BrowserSelector");
    }
}
