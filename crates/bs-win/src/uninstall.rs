//! The Inno Setup uninstall entry. The in-app updater replaces only the exe, so the version
//! shown in "Installed apps" is brought up to date here.

use crate::reg;
use std::io;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

/// Rewrites `DisplayVersion` / `DisplayName` under `HKCU\key` if that entry was installed to
/// `exe_dir` (so a portable copy changes nothing). True if something was written.
pub fn sync_version(key: &str, exe_dir: &str, display: &str, version: &str) -> io::Result<bool> {
    let root = HKEY_CURRENT_USER;
    let Some(location) = reg::read_string(root, key, "InstallLocation") else {
        return Ok(false);
    };
    let dir = |s: &str| s.trim_end_matches('\\').to_lowercase();
    if dir(&location) != dir(exe_dir)
        || reg::read_string(root, key, "DisplayVersion").as_deref() == Some(version)
    {
        return Ok(false);
    }
    reg::set_string(root, key, "DisplayVersion", version)?;
    reg::set_string(root, key, "DisplayName", &format!("{display} {version}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_entry_of_this_folder_is_updated() {
        let key = format!(r"Software\BsRustTestUninstall{}", std::process::id());
        let root = HKEY_CURRENT_USER;
        let read = |name: &str| reg::read_string(root, &key, name);
        let sync = |dir: &str| sync_version(&key, dir, "App", "2.0.0").unwrap();

        assert!(!sync(r"C:\A"), "no entry: nothing is created");
        assert!(read("DisplayVersion").is_none());
        reg::set_string(root, &key, "InstallLocation", r"C:\A\").unwrap();
        reg::set_string(root, &key, "DisplayVersion", "1.0.0").unwrap();
        let other = sync(r"C:\Portable");
        let own = sync(r"c:\a");
        let again = sync(r"C:\A");
        let (version, name) = (read("DisplayVersion"), read("DisplayName"));
        reg::delete_tree(root, &key).unwrap();

        assert_eq!((other, own, again), (false, true, false));
        assert_eq!(version.as_deref(), Some("2.0.0"));
        assert_eq!(name.as_deref(), Some("App 2.0.0"));
    }
}
