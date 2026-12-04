use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize_repr, Deserialize_repr)]
#[repr(u8)]
pub enum ThemeMode {
    Light = 0,
    Dark = 1,
    #[default]
    System = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize_repr, Deserialize_repr)]
#[repr(u8)]
pub enum BackdropMode {
    #[default]
    Mica = 0,
    Acrylic = 1,
    MicaAlt = 2,
    SolidTranslucent = 3,
    Opaque = 4,
}

/// `appsettings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub enable_logging: bool,
    pub theme_mode: ThemeMode,
    /// Name such as `"Information"` (a string here, unlike `LogSettings`).
    pub log_level: String,
    pub check_for_updates: bool,
    /// Hours.
    pub update_check_interval: i32,
    pub language: String,
    pub custom_protocol: String,
    pub register_protocol: bool,
    /// Start at Windows logon. The registry is the source of truth; this mirrors it.
    pub start_with_windows: bool,
    pub close_after_url_rule_match: bool,
    pub enable_glass_effect: bool,
    /// Seconds before auto-launching the default browser; 0 disables.
    pub default_delay: i32,
    pub always_resident_in_tray: bool,
    pub backdrop_mode: BackdropMode,
    pub window_opacity: f64,
    pub window_corner_radius: f64,
    pub show_title_bar: bool,
    pub always_on_top: bool,
    /// ISO-8601 text or null.
    pub last_update_check_utc: Option<String>,
    pub skipped_update_version: String,
    pub include_prereleases: bool,
    pub update_pending_on_next_launch: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            enable_logging: true,
            theme_mode: ThemeMode::System,
            log_level: "Information".into(),
            check_for_updates: true,
            update_check_interval: 24,
            language: "en-US".into(),
            custom_protocol: "browserselector".into(),
            register_protocol: true,
            start_with_windows: false,
            close_after_url_rule_match: true,
            enable_glass_effect: true,
            default_delay: 0,
            always_resident_in_tray: false,
            backdrop_mode: BackdropMode::Mica,
            window_opacity: 1.0,
            window_corner_radius: 8.0,
            show_title_bar: true,
            always_on_top: true,
            last_update_check_utc: None,
            skipped_update_version: String::new(),
            include_prereleases: false,
            update_pending_on_next_launch: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_object_gives_defaults() {
        let s: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, AppSettings::default());
    }

    #[test]
    fn enums_are_numbers_and_dates_roundtrip() {
        let json = r#"{"ThemeMode":1,"BackdropMode":4,"LastUpdateCheckUtc":"2026-10-25T04:43:45.5104933+00:00"}"#;
        let s: AppSettings = serde_json::from_str(json).unwrap();
        assert_eq!(
            (s.theme_mode, s.backdrop_mode),
            (ThemeMode::Dark, BackdropMode::Opaque)
        );
        let out = serde_json::to_value(&s).unwrap();
        assert_eq!(out["ThemeMode"], 1);
        assert_eq!(
            out["LastUpdateCheckUtc"],
            "2026-10-25T04:43:45.5104933+00:00"
        );
    }
}
