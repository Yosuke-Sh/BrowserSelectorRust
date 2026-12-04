//! Installed-browser detection (port of C# `WindowsRegistryService`).
//!
//! Like the C# version this only reads `HKLM\...\App Paths\<exe>` (64-bit view and the explicit
//! `WOW6432Node` path); it does not look at `StartMenuInternet`.

use crate::reg;
use bs_core::model::{Browser, BrowserType};
use std::collections::HashSet;
use std::path::Path;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const APP_PATHS_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths";

/// (exe name, WOW6432Node?, display name, type, display order) - same values as the C# code.
const SOURCES: &[(&str, bool, &str, BrowserType, i32)] = &[
    ("chrome.exe", false, "Google Chrome", BrowserType::Chrome, 1),
    (
        "chrome.exe",
        true,
        "Google Chrome (32-bit)",
        BrowserType::Chrome,
        2,
    ),
    (
        "firefox.exe",
        false,
        "Mozilla Firefox",
        BrowserType::Firefox,
        3,
    ),
    (
        "firefox.exe",
        true,
        "Mozilla Firefox (32-bit)",
        BrowserType::Firefox,
        4,
    ),
    ("msedge.exe", false, "Microsoft Edge", BrowserType::Edge, 5),
    ("opera.exe", false, "Opera", BrowserType::Opera, 6),
    ("brave.exe", false, "Brave Browser", BrowserType::Brave, 7),
    ("vivaldi.exe", false, "Vivaldi", BrowserType::Vivaldi, 8),
];

/// Detects installed browsers, deduplicated by path and sorted by `display_order`.
pub fn detect_browsers() -> Vec<Browser> {
    detect_with(
        |exe, wow| {
            let root = if wow { APP_PATHS_WOW } else { APP_PATHS };
            reg::read_string(HKEY_LOCAL_MACHINE, &format!(r"{root}\{exe}"), "")
        },
        |p| p.exists(),
    )
}

/// Detection logic with the registry and file system injected (for tests).
fn detect_with(
    read_path: impl Fn(&str, bool) -> Option<String>,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Browser> {
    let mut seen = HashSet::new();
    let mut found: Vec<Browser> = SOURCES
        .iter()
        .filter_map(|&(exe, wow, name, r#type, display_order)| {
            let path = read_path(exe, wow).filter(|p| !p.is_empty() && exists(Path::new(p)))?;
            Some(Browser {
                name: name.into(),
                executable_path: path,
                r#type,
                display_order,
                ..Default::default()
            })
        })
        // C# `GroupBy(path.ToUpperInvariant()).First()`: first occurrence wins.
        .filter(|b| seen.insert(b.executable_path.to_uppercase()))
        .collect();
    found.sort_by_key(|b| b.display_order); // stable, like LINQ OrderBy
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedupes_case_insensitively_and_orders() {
        let read = |exe: &str, wow: bool| match (exe, wow) {
            ("chrome.exe", false) => Some(r"C:\X\Chrome.exe".to_string()),
            ("chrome.exe", true) => Some(r"c:\x\chrome.EXE".to_string()),
            ("msedge.exe", _) => Some(r"C:\E\msedge.exe".to_string()),
            ("firefox.exe", false) => Some(r"C:\missing.exe".to_string()),
            _ => None,
        };
        let list = detect_with(read, |p| !p.ends_with("missing.exe"));
        let names: Vec<_> = list.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Google Chrome", "Microsoft Edge"]);
    }

    #[test]
    fn finds_a_browser_on_this_machine() {
        let list = detect_browsers();
        assert!(!list.is_empty(), "Edge ships with Windows");
        assert!(
            list.iter()
                .all(|b| b.is_valid() && Path::new(&b.executable_path).exists())
        );
    }
}
