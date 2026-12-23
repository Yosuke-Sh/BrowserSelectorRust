//! Export / import of the five settings files as one JSON file.
//!
//! An imported file decides which programs the app starts, so reading it is strict: unlike the
//! normal (lenient) loading, nothing missing, unknown or unreadable is replaced by a default.

use crate::model::{AppSettings, Browser, LogSettings, UrlRule, VisualSettings};
use crate::settings_edit;
use crate::settings_store::{ALL_FILES, SettingsFile, SettingsStore, write_atomic};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{fmt, fs, io};

pub const FORMAT: &str = "BrowserSelectorRust.Settings";
/// Bump when a setting is added, removed or changes meaning; the fixture `export_v1.json`
/// must keep importing.
pub const VERSION: u64 = 1;
pub const MAX_BYTES: u64 = 1024 * 1024;
const MAX_BROWSERS: usize = 100;
/// Longest text a browser field may have: everything in it must be reviewable on screen.
const MAX_FIELD: usize = 2048;
/// Folder (inside the settings folder) with the files as they were before the last import.
pub const BACKUP_DIR: &str = "backup-before-import";

#[derive(Debug, Clone, PartialEq)]
pub struct Bundle {
    pub app: AppSettings,
    pub browsers: Vec<Browser>,
    pub rules: Vec<UrlRule>,
    pub visual: VisualSettings,
    pub log: LogSettings,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BundleError {
    TooLarge,
    /// Not JSON, or not an export of this app.
    NotSettings,
    /// Made by a newer version of the format.
    Newer(u64),
    /// A rule (pattern) names a browser that is not in the list.
    MissingBrowser {
        pattern: String,
        browser: String,
    },
    /// Anything else; the text says which part (not localized).
    Invalid(String),
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("the file is too large"),
            Self::NotSettings => f.write_str("not a settings export"),
            Self::Newer(v) => write!(f, "format version {v} is newer than {VERSION}"),
            Self::MissingBrowser { pattern, browser } => {
                write!(f, "rule {pattern:?} names the missing browser {browser:?}")
            }
            Self::Invalid(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for BundleError {}

/// Equal JSON, except that `1` and `1.0` are the same number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a == b || a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// One section, accepted only if reading it and writing it again gives the same JSON: that
/// rejects wrong types, missing or unknown keys and values the lenient readers would replace.
fn section<T: DeserializeOwned + Serialize>(
    map: &Map<String, Value>,
    name: &str,
) -> Result<T, BundleError> {
    let invalid = |why: &str| BundleError::Invalid(format!("{name}: {why}"));
    let value = map.get(name).ok_or_else(|| invalid("missing"))?;
    let parsed: T = serde_json::from_value(value.clone()).map_err(|e| invalid(&e.to_string()))?;
    let written = serde_json::to_value(&parsed).map_err(|e| invalid(&e.to_string()))?;
    if same(value, &written) {
        Ok(parsed)
    } else {
        Err(invalid("missing, unknown or unusable values"))
    }
}

/// Control and invisible formatting characters could make a path or argument on the
/// confirmation screen read as something else.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

impl Bundle {
    /// Parses and validates a whole export. Touches no file.
    pub fn parse(bytes: &[u8]) -> Result<Self, BundleError> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err(BundleError::TooLarge);
        }
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let value: Value = serde_json::from_slice(bytes).map_err(|_| BundleError::NotSettings)?;
        let Some(map) = value
            .as_object()
            .filter(|m| m.get("Format") == Some(&json!(FORMAT)))
        else {
            return Err(BundleError::NotSettings);
        };
        match map.get("Version").and_then(Value::as_u64) {
            Some(VERSION) => {}
            Some(v) if v > VERSION => return Err(BundleError::Newer(v)),
            _ => return Err(BundleError::NotSettings),
        }
        let bundle = Self {
            app: section(map, "AppSettings")?,
            browsers: section(map, "Browsers")?,
            rules: section(map, "UrlRules")?,
            visual: section(map, "VisualSettings")?,
            log: section(map, "LogSettings")?,
        };
        if map.len() != 7 {
            return Err(BundleError::Invalid("unknown section".into()));
        }
        bundle.validate()?;
        Ok(bundle)
    }

    fn validate(&self) -> Result<(), BundleError> {
        let invalid = |why: String| Err(BundleError::Invalid(why));
        if self.browsers.len() > MAX_BROWSERS {
            return invalid(format!("Browsers: more than {MAX_BROWSERS}"));
        }
        let mut ids = HashSet::new();
        for (i, b) in self.browsers.iter().enumerate() {
            let n = i + 1;
            if b.id.is_nil() || !ids.insert(b.id) {
                return invalid(format!("Browsers #{n}: empty or duplicate Id"));
            }
            // The executable need not exist here (another PC), and must not be probed before
            // the user agrees (a UNC path would contact its server).
            if let Err(problem) = settings_edit::validate_browser(b, |_| true) {
                return invalid(format!("Browsers #{n}: {problem:?}"));
            }
            for text in [&b.name, &b.executable_path, &b.arguments, &b.icon_path] {
                if text.chars().count() > MAX_FIELD || text.chars().any(is_hidden) {
                    return invalid(format!("Browsers #{n}: too long or has hidden characters"));
                }
            }
        }
        for (i, r) in self.rules.iter().enumerate() {
            let n = i + 1;
            if let Err(problem) = settings_edit::validate_rule(r) {
                return invalid(format!("UrlRules #{n}: {problem:?}"));
            }
            let wanted = r.browser_name.to_uppercase();
            if !self
                .browsers
                .iter()
                .any(|b| b.name.to_uppercase() == wanted)
            {
                return Err(BundleError::MissingBrowser {
                    pattern: r.pattern.clone(),
                    browser: r.browser_name.clone(),
                });
            }
        }
        if settings_edit::validate_protocol(&self.app.custom_protocol).is_err() {
            return invalid("AppSettings: CustomProtocol".into());
        }
        // These two become part of the log file's path.
        for part in [&self.log.log_file_prefix, &self.log.log_file_suffix] {
            if part
                .chars()
                .any(|c| is_hidden(c) || r#"\/:*?"<>|"#.contains(c))
            {
                return invalid("LogSettings: log file name".into());
            }
        }
        Ok(())
    }

    fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(&json!({
            "Format": FORMAT,
            "Version": VERSION,
            "AppSettings": self.app,
            "Browsers": self.browsers,
            "UrlRules": self.rules,
            "VisualSettings": self.visual,
            "LogSettings": self.log,
        }))
    }
}

/// The settings as saved on disk, as one export file. A damaged file is an error (never
/// exported as defaults), and so is anything an import would refuse.
pub fn export(store: &SettingsStore) -> Result<String, BundleError> {
    fn load<T: SettingsFile>(store: &SettingsStore) -> Result<T, BundleError> {
        store
            .load()
            .map_err(|e| BundleError::Invalid(format!("{}: {e}", T::FILE)))
    }
    let bundle = Bundle {
        app: load(store)?,
        browsers: load(store)?,
        rules: load(store)?,
        visual: load(store)?,
        log: load(store)?,
    };
    let text = bundle
        .to_json()
        .map_err(|e| BundleError::Invalid(e.to_string()))?;
    Bundle::parse(text.as_bytes())?;
    Ok(text)
}

/// Why [`apply`] failed. The settings are as before unless `restored` is false.
#[derive(Debug)]
pub struct ApplyError {
    pub cause: io::Error,
    pub restored: bool,
    pub backup: PathBuf,
}

/// Replaces the settings files with the bundle's. What describes this machine stays as it is:
/// autostart, protocol registration and update bookkeeping. The registry is not touched.
pub fn apply(store: &SettingsStore, bundle: &Bundle) -> Result<(), ApplyError> {
    let backup = store.dir().join(BACKUP_DIR);
    let fail = |cause, restored| ApplyError {
        cause,
        restored,
        backup: backup.clone(),
    };

    let mut app = bundle.app.clone();
    let here: AppSettings = store.load().unwrap_or_default();
    app.start_with_windows = here.start_with_windows;
    app.register_protocol = here.register_protocol;
    app.custom_protocol = here.custom_protocol;
    app.last_update_check_utc = here.last_update_check_utc;
    app.skipped_update_version = here.skipped_update_version;
    app.update_pending_on_next_launch = here.update_pending_on_next_launch;

    let before = read_all(store.dir()).map_err(|e| fail(e, true))?;
    save_backup(&backup, &before).map_err(|e| fail(e, true))?;

    let written = store
        .save(&bundle.browsers)
        .and_then(|()| store.save(&bundle.rules))
        .and_then(|()| store.save(&app))
        .and_then(|()| store.save(&bundle.visual))
        .and_then(|()| store.save(&bundle.log));
    written.map_err(|e| {
        let restored = restore(store.dir(), &before);
        fail(io::Error::other(e.to_string()), restored)
    })
}

/// Name and bytes of each settings file, `None` where there is none.
type Files = Vec<(&'static str, Option<Vec<u8>>)>;

fn read_all(dir: &Path) -> io::Result<Files> {
    ALL_FILES
        .iter()
        .map(|&name| match fs::read(dir.join(name)) {
            Ok(bytes) => Ok((name, Some(bytes))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((name, None)),
            Err(e) => Err(e),
        })
        .collect()
}

/// One generation: each import overwrites the previous backup.
fn save_backup(backup: &Path, files: &[(&str, Option<Vec<u8>>)]) -> io::Result<()> {
    fs::create_dir_all(backup)?;
    for (name, bytes) in files {
        let path = backup.join(name);
        match bytes {
            Some(bytes) => write_atomic(&path, bytes)?,
            None if path.exists() => fs::remove_file(&path)?,
            None => {}
        }
    }
    Ok(())
}

/// Puts the changed files back. False if any of them could not be restored.
fn restore(dir: &Path, files: &[(&str, Option<Vec<u8>>)]) -> bool {
    let mut ok = true;
    for (name, bytes) in files {
        let path = dir.join(name);
        // Untouched files (such as the one that could not be written) need no write.
        if fs::read(&path).ok() == *bytes {
            continue;
        }
        let result = match bytes {
            Some(bytes) => write_atomic(&path, bytes),
            None => fs::remove_file(&path),
        };
        ok &= result.is_ok();
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    const V1: &str = include_str!("../tests/fixtures/export_v1.json");

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("bs-bundle-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample() -> Value {
        serde_json::from_str(V1).unwrap()
    }

    fn parse(v: &Value) -> Result<Bundle, BundleError> {
        Bundle::parse(v.to_string().as_bytes())
    }

    /// A settings folder with recognisable, non-default content.
    fn current(dir: &Path) -> SettingsStore {
        let store = SettingsStore::new(dir);
        let app = AppSettings {
            start_with_windows: true,
            register_protocol: false,
            custom_protocol: "mine".into(),
            skipped_update_version: "9.9.9".into(),
            ..AppSettings::default()
        };
        store.save(&app).unwrap();
        store.save(&vec![Browser::default()]).unwrap();
        fs::write(dir.join("urlrules.json"), "[]  ").unwrap(); // odd bytes must survive
        store
    }

    fn bytes(dir: &Path) -> Files {
        read_all(dir).unwrap()
    }

    #[test]
    fn the_version_1_file_imports_and_round_trips() {
        let bundle = Bundle::parse(V1.as_bytes()).unwrap();
        assert_eq!(bundle.browsers.len(), 2);
        assert_eq!(bundle.rules.len(), 1);
        assert_eq!(
            Bundle::parse(bundle.to_json().unwrap().as_bytes()).unwrap(),
            bundle
        );
        // A BOM and integers for fractional settings are still the same file.
        let mut v = sample();
        v["VisualSettings"]["IconScale"] = json!(1);
        let text = format!("\u{feff}{v}");
        assert!(Bundle::parse(text.as_bytes()).is_ok());
    }

    #[test]
    fn export_then_apply_reproduces_the_settings() {
        let (from, to) = (TempDir::new(), TempDir::new());
        let source = SettingsStore::new(&from.0);
        apply(&source, &Bundle::parse(V1.as_bytes()).unwrap()).unwrap();
        let text = export(&source).unwrap();

        let target = current(&to.0);
        apply(&target, &Bundle::parse(text.as_bytes()).unwrap()).unwrap();
        for name in [
            "browsers.json",
            "urlrules.json",
            "visualsettings.json",
            "logsettings.json",
        ] {
            assert_eq!(
                fs::read(from.0.join(name)).unwrap(),
                fs::read(to.0.join(name)).unwrap()
            );
        }
        // This machine's state is kept.
        let app: AppSettings = target.load().unwrap();
        assert!(app.start_with_windows && !app.register_protocol);
        assert_eq!(app.custom_protocol, "mine");
        assert_eq!(app.skipped_update_version, "9.9.9");
        assert_eq!(app.language, "ja-JP");
    }

    #[test]
    fn apply_keeps_one_backup_of_the_previous_files() {
        let tmp = TempDir::new();
        let store = current(&tmp.0);
        let before = bytes(&tmp.0);
        let bundle = Bundle::parse(V1.as_bytes()).unwrap();
        apply(&store, &bundle).unwrap();
        assert_eq!(bytes(&tmp.0.join(BACKUP_DIR)), before);
        let second = bytes(&tmp.0);
        apply(&store, &bundle).unwrap();
        assert_eq!(bytes(&tmp.0.join(BACKUP_DIR)), second);
    }

    #[test]
    fn a_failure_midway_restores_every_file() {
        let tmp = TempDir::new();
        let store = current(&tmp.0);
        let before = bytes(&tmp.0);
        // Readable but not replaceable: the third write fails after two succeeded.
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1) // FILE_SHARE_READ
            .open(tmp.0.join("appsettings.json"))
            .unwrap();
        let error = apply(&store, &Bundle::parse(V1.as_bytes()).unwrap()).unwrap_err();
        drop(lock);
        assert!(error.restored, "{error:?}");
        assert_eq!(bytes(&tmp.0), before);
        assert!(!tmp.0.join("appsettings.json.tmp").exists());
    }

    #[test]
    fn broken_files_are_refused() {
        assert_eq!(Bundle::parse(b"{ nope"), Err(BundleError::NotSettings));
        assert_eq!(Bundle::parse(b"[]"), Err(BundleError::NotSettings));
        let big = vec![b' '; MAX_BYTES as usize + 1];
        assert_eq!(Bundle::parse(&big), Err(BundleError::TooLarge));

        let with = |edit: &dyn Fn(&mut Value)| {
            let mut v = sample();
            edit(&mut v);
            parse(&v).unwrap_err()
        };
        assert_eq!(
            with(&|v| v["Format"] = json!("x")),
            BundleError::NotSettings
        );
        assert_eq!(
            with(&|v| v["Version"] = json!("1")),
            BundleError::NotSettings
        );
        assert_eq!(with(&|v| v["Version"] = json!(2)), BundleError::Newer(2));
        assert_eq!(
            with(&|v| v["UrlRules"][0]["BrowserName"] = json!("Nobody")),
            BundleError::MissingBrowser {
                pattern: "*.example.com".into(),
                browser: "Nobody".into()
            }
        );
        type Edit = fn(&mut Value);
        let cases: &[(&str, Edit)] = &[
            ("missing section", |v| {
                v.as_object_mut().unwrap().remove("LogSettings");
            }),
            ("extra section", |v| v["Other"] = json!(1)),
            ("section type", |v| v["Browsers"] = json!({})),
            ("field type", |v| {
                v["AppSettings"]["DefaultDelay"] = json!("5")
            }),
            ("enum value", |v| v["AppSettings"]["ThemeMode"] = json!(9)),
            ("missing key", |v| {
                v["Browsers"][0].as_object_mut().unwrap().remove("Id");
            }),
            ("unknown key", |v| v["AppSettings"]["Nope"] = json!(1)),
            ("bad color", |v| {
                v["VisualSettings"]["FocusColor"] = json!("blue")
            }),
            ("bad id", |v| v["Browsers"][0]["Id"] = json!("abc")),
            ("nil id", |v| {
                v["Browsers"][0]["Id"] = json!("00000000-0000-0000-0000-000000000000")
            }),
            ("duplicate id", |v| {
                v["Browsers"][1]["Id"] = v["Browsers"][0]["Id"].clone()
            }),
            ("empty path", |v| {
                v["Browsers"][0]["ExecutablePath"] = json!(" ")
            }),
            ("newline in args", |v| {
                v["Browsers"][0]["Arguments"] = json!("a\nb")
            }),
            ("bidi override", |v| {
                v["Browsers"][0]["ExecutablePath"] = json!("C:\\\u{202e}exe.a")
            }),
            ("soft hyphen", |v| {
                v["Browsers"][0]["Arguments"] = json!("a\u{ad}b")
            }),
            ("long args", |v| {
                v["Browsers"][0]["Arguments"] = json!(" ".repeat(MAX_FIELD + 1))
            }),
            ("priority", |v| v["UrlRules"][0]["Priority"] = json!(0)),
            ("protocol", |v| {
                v["AppSettings"]["CustomProtocol"] = json!("http")
            }),
            ("log path", |v| {
                v["LogSettings"]["LogFilePrefix"] = json!("..\\x")
            }),
        ];
        for (name, edit) in cases {
            let e = with(edit);
            assert!(matches!(e, BundleError::Invalid(_)), "{name}: {e:?}");
        }
    }

    #[test]
    fn export_refuses_damaged_or_unimportable_settings() {
        let tmp = TempDir::new();
        let store = SettingsStore::new(&tmp.0);
        assert!(export(&store).is_ok(), "nothing saved yet: defaults");
        fs::write(tmp.0.join("urlrules.json"), "{ damaged").unwrap();
        assert!(matches!(export(&store), Err(BundleError::Invalid(_))));
        let orphan = UrlRule {
            pattern: "a".into(),
            browser_name: "Gone".into(),
            ..UrlRule::default()
        };
        store.save(&vec![orphan]).unwrap();
        assert!(matches!(
            export(&store),
            Err(BundleError::MissingBrowser { .. })
        ));
    }
}
