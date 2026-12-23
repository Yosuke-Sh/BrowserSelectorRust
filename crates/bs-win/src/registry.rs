//! Installed-browser detection (port of C# `WindowsRegistryService`).
//!
//! The C# version only reads `HKLM\...\App Paths\<exe>`. This also reads the same under `HKCU`
//! (per-user installs) and the browsers listed in `StartMenuInternet` (what "Default apps"
//! shows), so browsers that are not in the fixed list are found too.

use crate::reg;
use bs_core::model::{Browser, BrowserType};
use std::collections::HashSet;
use std::path::Path;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const APP_PATHS_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths";
const CLIENTS: &str = r"SOFTWARE\Clients\StartMenuInternet";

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

/// A `StartMenuInternet` entry: display name and the command that opens it.
struct Client {
    name: String,
    command: String,
}

/// Detects installed browsers, deduplicated by path and sorted by `display_order`.
pub fn detect_browsers() -> Vec<Browser> {
    let mut clients = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for id in reg::subkeys(hive, CLIENTS) {
            let key = format!(r"{CLIENTS}\{id}");
            let Some(command) = reg::read_string(hive, &format!(r"{key}\shell\open\command"), "")
            else {
                continue;
            };
            let name = reg::read_string(hive, &key, "").unwrap_or(id);
            clients.push(Client { name, command });
        }
    }
    detect_with(
        |user, exe, wow| {
            let hive = if user {
                HKEY_CURRENT_USER
            } else {
                HKEY_LOCAL_MACHINE
            };
            let root = if wow { APP_PATHS_WOW } else { APP_PATHS };
            reg::read_string(hive, &format!(r"{root}\{exe}"), "")
        },
        clients,
        |p| p.exists(),
        std::env::current_exe().ok().as_deref(),
    )
}

/// The program of a registry command line: `"C:\x y\b.exe" -a` or `C:\x y\b.exe`.
fn program_of(command: &str) -> &str {
    let command = command.trim();
    if let Some(quoted) = command.strip_prefix('"') {
        return quoted.split('"').next().unwrap_or_default();
    }
    match command.to_ascii_lowercase().find(".exe") {
        Some(i) => &command[..i + 4],
        None => command,
    }
}

/// Ourselves, the WPF version, and Internet Explorer (which only forwards to Edge).
fn is_excluded(path: &str, own_exe: Option<&Path>) -> bool {
    let file = path.rsplit(['\\', '/']).next().unwrap_or_default();
    let file = file.to_ascii_lowercase().replace('-', "");
    file.starts_with("browserselector")
        || file == "iexplore.exe"
        || own_exe.is_some_and(|own| own.to_string_lossy().eq_ignore_ascii_case(path))
}

/// Detection logic with the registry and file system injected (for tests).
fn detect_with(
    app_path: impl Fn(bool, &str, bool) -> Option<String>,
    clients: Vec<Client>,
    exists: impl Fn(&Path) -> bool,
    own_exe: Option<&Path>,
) -> Vec<Browser> {
    let browser = |name: &str, path: &str, r#type, display_order| Browser {
        name: name.into(),
        executable_path: path.into(),
        r#type,
        display_order,
        ..Default::default()
    };
    let mut found: Vec<Browser> = Vec::new();
    for user in [false, true] {
        for &(exe, wow, name, r#type, order) in SOURCES {
            if user && wow {
                continue; // HKCU has no separate 32-bit view
            }
            if let Some(path) = app_path(user, exe, wow) {
                found.push(browser(name, program_of(&path), r#type, order));
            }
        }
    }
    // Browsers known only from `StartMenuInternet` come after the fixed list.
    let after = SOURCES.len() as i32;
    for (i, client) in clients.iter().enumerate() {
        let path = program_of(&client.command);
        let file = path.rsplit('\\').next().unwrap_or_default();
        let r#type = SOURCES
            .iter()
            .find(|s| s.0.eq_ignore_ascii_case(file))
            .map_or(BrowserType::Custom, |s| s.3);
        found.push(browser(&client.name, path, r#type, after + 1 + i as i32));
    }

    let mut paths = HashSet::new();
    found.retain(|b| {
        let path = &b.executable_path;
        !path.is_empty()
            && !is_excluded(path, own_exe)
            && exists(Path::new(path))
            // C# `GroupBy(path.ToUpperInvariant()).First()`: first occurrence wins.
            && paths.insert(path.to_uppercase())
    });
    found.sort_by_key(|b| b.display_order); // stable, like LINQ OrderBy
    // Rules refer to browsers by name, so two installs of one browser need different names.
    let mut names = HashSet::new();
    for b in &mut found {
        let base = b.name.clone();
        let mut n = 2;
        while !names.insert(b.name.clone()) {
            b.name = format!("{base} ({n})");
            n += 1;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(name: &str, command: &str) -> Client {
        Client {
            name: name.into(),
            command: command.into(),
        }
    }

    fn names(list: &[Browser]) -> Vec<&str> {
        list.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn dedupes_case_insensitively_and_orders() {
        let read = |user: bool, exe: &str, wow: bool| match (user, exe, wow) {
            (false, "chrome.exe", false) => Some(r"C:\X\Chrome.exe".to_string()),
            (false, "chrome.exe", true) => Some(r"c:\x\chrome.EXE".to_string()),
            (false, "msedge.exe", _) => Some(r"C:\E\msedge.exe".to_string()),
            (false, "firefox.exe", false) => Some(r"C:\missing.exe".to_string()),
            _ => None,
        };
        let list = detect_with(read, Vec::new(), |p| !p.ends_with("missing.exe"), None);
        assert_eq!(names(&list), ["Google Chrome", "Microsoft Edge"]);
    }

    #[test]
    fn finds_per_user_installs_and_start_menu_browsers() {
        let read = |user: bool, exe: &str, wow: bool| match (user, exe, wow) {
            (false, "chrome.exe", false) => Some(r"C:\M\chrome.exe".to_string()),
            (true, "chrome.exe", false) => Some(r#""C:\U\chrome.exe""#.to_string()),
            _ => None,
        };
        let clients = vec![
            client("Google Chrome", r#""C:\M\chrome.exe""#), // same path as App Paths
            client("Google Chrome", r"C:\P\chrome.exe"),
            client("Waterfox", r#""C:\W a\waterfox.exe" -osint"#),
            client("Unquoted", r"C:\Program Files\U\u.EXE -x"),
        ];
        let list = detect_with(read, clients, |_| true, None);
        assert_eq!(
            names(&list),
            [
                "Google Chrome",
                "Google Chrome (2)",
                "Google Chrome (3)",
                "Waterfox",
                "Unquoted"
            ]
        );
        assert_eq!(list[1].executable_path, r"C:\U\chrome.exe");
        assert_eq!(list[3].executable_path, r"C:\W a\waterfox.exe");
        assert_eq!(list[4].executable_path, r"C:\Program Files\U\u.EXE");
    }

    #[test]
    fn leaves_out_ourselves_the_wpf_version_and_ie() {
        let clients = vec![
            client("Us", r#""C:\A\browser-selector.exe" "%1""#),
            client("WPF", r"C:\B\BrowserSelector.UI.exe"),
            client("Renamed us", r"C:\C\picker.exe"),
            client("IE", r"C:\Program Files\Internet Explorer\IEXPLORE.EXE"),
            client("Real", r"C:\D\real.exe"),
        ];
        let own = Path::new(r"c:\c\PICKER.exe");
        let list = detect_with(|_, _, _| None, clients, |_| true, Some(own));
        assert_eq!(names(&list), ["Real"]);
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
