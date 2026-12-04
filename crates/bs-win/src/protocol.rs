//! Custom URL protocol registration under `HKCU\Software\Classes\<name>` (port of C#
//! `ProtocolHandler`, HKCU only so no elevation is needed).

use crate::reg;
use std::io;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

/// Only plain scheme characters, so `name` can never address another registry path.
fn key_path(name: &str) -> io::Result<String> {
    let ok = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    if ok {
        Ok(format!(r"Software\Classes\{name}"))
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid protocol name",
        ))
    }
}

/// Registers `name://...` to run `"<app_path>" "%1"`.
pub fn register(name: &str, description: &str, app_path: &str) -> io::Result<()> {
    let key = key_path(name)?;
    let set = |sub: &str, value: &str, label: &str| {
        let path = if sub.is_empty() {
            key.clone()
        } else {
            format!(r"{key}\{sub}")
        };
        reg::set_string(HKEY_CURRENT_USER, &path, label, value)
    };
    set("", description, "")?;
    set("", "", "URL Protocol")?;
    set("DefaultIcon", &format!("{app_path},0"), "")?;
    set(r"shell\open\command", &format!("\"{app_path}\" \"%1\""), "")
}

/// Removes the registration (succeeds if it does not exist).
pub fn unregister(name: &str) -> io::Result<()> {
    reg::delete_tree(HKEY_CURRENT_USER, &key_path(name)?)
}

pub fn is_registered(name: &str) -> bool {
    key_path(name).is_ok_and(|key| reg::read_string(HKEY_CURRENT_USER, &key, "").is_some())
}

/// True if the registered command runs exactly `app_path`.
pub fn is_current(name: &str, app_path: &str) -> bool {
    command(name).is_some_and(|c| c.eq_ignore_ascii_case(&format!("\"{app_path}\" \"%1\"")))
}

/// The registered command line, if any.
pub fn command(name: &str) -> Option<String> {
    let key = key_path(name).ok()?;
    reg::read_string(HKEY_CURRENT_USER, &format!(r"{key}\shell\open\command"), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_roundtrip_and_name_validation() {
        let name = format!("bsrusttest{}", std::process::id());
        assert!(!is_registered(&name));
        register(&name, "Test Protocol", r"C:\Apps\app.exe").unwrap();
        assert!(is_registered(&name));
        assert_eq!(command(&name).unwrap(), r#""C:\Apps\app.exe" "%1""#);
        assert!(is_current(&name, r"C:\Apps\app.exe"));
        assert!(!is_current(&name, r"C:\Moved\app.exe"));
        unregister(&name).unwrap();
        assert!(!is_registered(&name));
        unregister(&name).unwrap(); // idempotent

        for bad in ["", "..", r"a\b", "a b"] {
            assert!(
                register(bad, "", "").is_err() && unregister(bad).is_err(),
                "{bad:?}"
            );
        }
    }
}
