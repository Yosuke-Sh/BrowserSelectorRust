//! Reading and writing the JSON settings files in a caller-supplied directory.

use crate::model::{AppSettings, Browser, LogSettings, UrlRule, VisualSettings};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    Json(serde_json::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::Json(e) => write!(f, "invalid JSON: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// A value stored as one JSON file.
pub trait SettingsFile: Serialize + DeserializeOwned + Default {
    const FILE: &'static str;
}

impl SettingsFile for AppSettings {
    const FILE: &'static str = "appsettings.json";
}
impl SettingsFile for VisualSettings {
    const FILE: &'static str = "visualsettings.json";
}
impl SettingsFile for LogSettings {
    const FILE: &'static str = "logsettings.json";
}
impl SettingsFile for Vec<Browser> {
    const FILE: &'static str = "browsers.json";
}
impl SettingsFile for Vec<UrlRule> {
    const FILE: &'static str = "urlrules.json";
}

/// Files copied by [`import_legacy`] and replaced by [`crate::bundle::apply`].
pub(crate) const ALL_FILES: [&str; 5] = [
    AppSettings::FILE,
    VisualSettings::FILE,
    LogSettings::FILE,
    <Vec<Browser>>::FILE,
    <Vec<UrlRule>>::FILE,
];

/// Settings directory handle. The directory is created on first save.
pub struct SettingsStore {
    dir: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Loads a settings file. A missing file gives the defaults; a broken one is an error,
    /// so the caller can decide whether to overwrite it.
    pub fn load<T: SettingsFile>(&self) -> Result<T, StoreError> {
        match fs::read_to_string(self.dir.join(T::FILE)) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Browsers sorted by `DisplayOrder` (stable), as the C# `BrowserService` returns them.
    pub fn load_browsers(&self) -> Result<Vec<Browser>, StoreError> {
        let mut browsers: Vec<Browser> = self.load()?;
        browsers.sort_by_key(|b| b.display_order);
        Ok(browsers)
    }

    /// Saves atomically (temp file in the same directory, then rename over the target).
    /// shortcut: no retry on sharing violations like the C# version; add if it shows up in practice.
    pub fn save<T: SettingsFile>(&self, value: &T) -> Result<(), StoreError> {
        let json = serde_json::to_string_pretty(value)?;
        write_atomic(&self.dir.join(T::FILE), json.as_bytes())?;
        Ok(())
    }
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    // A virus scanner or another reader can briefly lock the target on Windows.
    let mut result = fs::rename(&tmp, path);
    for _ in 1..5 {
        if !matches!(&result, Err(e) if e.kind() == io::ErrorKind::PermissionDenied) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        result = fs::rename(&tmp, path);
    }
    result.inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// One-time import of the WPF version's settings. Does nothing (returns 0) when `new_dir`
/// already holds any file. `old_dir` is only read. Returns the number of files copied;
/// custom language files and logs are not imported.
pub fn import_legacy(old_dir: &Path, new_dir: &Path) -> io::Result<usize> {
    let has_files = fs::read_dir(new_dir)
        .map(|mut entries| entries.any(|e| e.is_ok_and(|e| e.path().is_file())))
        .unwrap_or(false);
    if has_files {
        return Ok(0);
    }
    let mut copied = 0;
    for name in ALL_FILES {
        match fs::read(old_dir.join(name)) {
            Ok(bytes) => {
                write_atomic(&new_dir.join(name), &bytes)?;
                copied += 1;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BackdropMode, BrowserType, Color, ThemeMode};

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    /// Unique empty directory under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("bs-core-{tag}-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture_store() -> SettingsStore {
        SettingsStore::new(FIXTURES)
    }

    #[test]
    fn loads_real_fixture_files() {
        let store = fixture_store();

        let app: AppSettings = store.load().unwrap();
        assert_eq!(
            (app.theme_mode, app.backdrop_mode),
            (ThemeMode::System, BackdropMode::Mica)
        );
        assert_eq!(
            app.last_update_check_utc.as_deref(),
            Some("2026-10-25T04:43:45.5104933+00:00")
        );

        let browsers = store.load_browsers().unwrap();
        assert_eq!(browsers.len(), 3);
        assert_eq!(browsers[0].name, "Google Chrome");
        assert_eq!(browsers[0].r#type, BrowserType::Chrome);
        assert_eq!(browsers[2].r#type, BrowserType::Brave);
        assert_eq!(browsers[0].last_used, "0001-01-01T00:00:00");
        assert!(browsers.iter().all(Browser::is_valid));

        let visual: VisualSettings = store.load().unwrap();
        assert_eq!(visual.background_color, Color::WHITE);
        assert_eq!(visual.gradient_start_color, Color::TRANSPARENT);
        assert_eq!(visual.initial_window_width, 491.0);

        let log: LogSettings = store.load().unwrap();
        assert!(!log.enable_console_logging);

        let rules: Vec<UrlRule> = store.load().unwrap();
        assert!(rules.is_empty());
    }

    #[test]
    fn rule_dates_roundtrip_verbatim() {
        let text = fs::read_to_string(format!("{FIXTURES}/urlrules_sample.json")).unwrap();
        let rules: Vec<UrlRule> = serde_json::from_str(&text).unwrap();
        assert_eq!(rules[0].created_at, "2025-08-16T10:49:00.1234567+09:00");
        let back: Vec<UrlRule> =
            serde_json::from_str(&serde_json::to_string(&rules).unwrap()).unwrap();
        assert_eq!(back, rules);
    }

    #[test]
    fn save_then_load_roundtrips_and_writes_compatible_json() {
        let tmp = TempDir::new("rt");
        let store = SettingsStore::new(tmp.0.join("nested")); // created on save
        let fx = fixture_store();

        let visual: VisualSettings = fx.load().unwrap();
        let browsers = fx.load_browsers().unwrap();
        let app: AppSettings = fx.load().unwrap();
        store.save(&visual).unwrap();
        store.save(&browsers).unwrap();
        store.save(&app).unwrap();

        assert_eq!(store.load::<VisualSettings>().unwrap(), visual);
        assert_eq!(store.load::<Vec<Browser>>().unwrap(), browsers);
        assert_eq!(store.load::<AppSettings>().unwrap(), app);

        let raw: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(store.dir().join("visualsettings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(raw["BackgroundColor"]["A"], 255);
        assert_eq!(raw["TileElevationStyle"], 1);
        let raw: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(store.dir().join("browsers.json")).unwrap())
                .unwrap();
        assert_eq!(raw[0]["Type"], 1);
        assert!(raw[0].get("IsValid").is_none());
        assert!(!store.dir().join("browsers.json.tmp").exists());
    }

    #[test]
    fn missing_file_is_default_and_broken_file_is_error() {
        let tmp = TempDir::new("missing");
        let store = SettingsStore::new(&tmp.0);
        assert_eq!(store.load::<AppSettings>().unwrap(), AppSettings::default());
        assert!(store.load::<Vec<Browser>>().unwrap().is_empty());

        fs::write(tmp.0.join("appsettings.json"), "{ not json").unwrap();
        assert!(matches!(
            store.load::<AppSettings>(),
            Err(StoreError::Json(_))
        ));
    }

    #[test]
    fn save_overwrites_existing_file() {
        let tmp = TempDir::new("overwrite");
        let store = SettingsStore::new(&tmp.0);
        let mut app = AppSettings::default();
        store.save(&app).unwrap();
        app.language = "ja-JP".into();
        store.save(&app).unwrap();
        assert_eq!(store.load::<AppSettings>().unwrap().language, "ja-JP");
    }

    #[test]
    fn import_copies_only_into_empty_dir_and_leaves_old_untouched() {
        let old = TempDir::new("old");
        let new = TempDir::new("new");
        for f in ["appsettings.json", "browsers.json"] {
            fs::copy(format!("{FIXTURES}/{f}"), old.0.join(f)).unwrap();
        }
        fs::write(old.0.join("other.txt"), "x").unwrap();
        let before = fs::read(old.0.join("browsers.json")).unwrap();

        let target = new.0.join("sub");
        assert_eq!(import_legacy(&old.0, &target).unwrap(), 2);
        assert!(target.join("appsettings.json").is_file());
        assert!(!target.join("other.txt").exists());
        assert_eq!(fs::read(old.0.join("browsers.json")).unwrap(), before);

        // Second run: target now has files, so nothing happens.
        fs::write(old.0.join("urlrules.json"), "[]").unwrap();
        assert_eq!(import_legacy(&old.0, &target).unwrap(), 0);
        assert!(!target.join("urlrules.json").exists());
    }

    #[test]
    fn import_with_missing_old_dir_copies_nothing() {
        let new = TempDir::new("new2");
        assert_eq!(import_legacy(&new.0.join("nope"), &new.0).unwrap(), 0);
    }
}
