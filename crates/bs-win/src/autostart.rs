//! Start with Windows: a value under `HKCU\...\CurrentVersion\Run` (no elevation needed).

use crate::reg;
use std::io;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn command(exe: &str) -> String {
    format!("\"{exe}\" --tray")
}

/// Creates or updates the value `name` so that Windows starts `exe --tray` at logon.
pub fn register(name: &str, exe: &str) -> io::Result<()> {
    reg::set_string(HKEY_CURRENT_USER, RUN_KEY, name, &command(exe))
}

/// Removes the value (succeeds if it does not exist).
pub fn unregister(name: &str) -> io::Result<()> {
    reg::delete_value(HKEY_CURRENT_USER, RUN_KEY, name)
}

pub fn is_registered(name: &str) -> bool {
    reg::read_string(HKEY_CURRENT_USER, RUN_KEY, name).is_some()
}

/// True if the value exists and runs exactly `exe` (so a moved exe can be detected).
pub fn is_current(name: &str, exe: &str) -> bool {
    reg::read_string(HKEY_CURRENT_USER, RUN_KEY, name)
        .is_some_and(|c| c.eq_ignore_ascii_case(&command(exe)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_roundtrip() {
        let name = format!("BsRustTestRun{}", std::process::id());
        assert!(!is_registered(&name));
        register(&name, r"C:\Apps\my app.exe").unwrap();
        assert!(is_registered(&name));
        assert!(is_current(&name, r"C:\Apps\my app.exe"));
        assert!(!is_current(&name, r"C:\Other\app.exe"));
        assert_eq!(
            reg::read_string(HKEY_CURRENT_USER, RUN_KEY, &name).unwrap(),
            r#""C:\Apps\my app.exe" --tray"#
        );
        unregister(&name).unwrap();
        assert!(!is_registered(&name));
        unregister(&name).unwrap(); // idempotent
    }
}
