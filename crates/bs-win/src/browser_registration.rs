//! Per-user "web browser" registration so the app shows up under Windows "Default apps"
//! without the installer. Same layout as the Inno Setup script, but under HKCU.

use crate::reg;
use std::io;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

const REGISTERED_APPS: &str = r"Software\RegisteredApplications";

/// `app` becomes part of registry paths, so only plain characters are allowed.
fn check(app: &str) -> io::Result<()> {
    if !app.is_empty() && app.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid application name",
        ))
    }
}

fn client_key(app: &str) -> String {
    format!(r"Software\Clients\StartMenuInternet\{app}")
}

/// ProgID suffix, description, Capabilities section, value name.
const PROG_IDS: [(&str, &str, &str, &str); 4] = [
    ("http", "HTTP Protocol", "URLAssociations", "http"),
    ("https", "HTTPS Protocol", "URLAssociations", "https"),
    ("htm", "HTML File", "FileAssociations", ".htm"),
    ("html", "HTML File", "FileAssociations", ".html"),
];

fn notify() {
    // SAFETY: no pointers are passed; the shell just refreshes its association cache.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Registers `app` (e.g. "BrowserSelectorRust", shown as `display`) for `exe`.
pub fn register(app: &str, display: &str, description: &str, exe: &str) -> io::Result<()> {
    check(app)?;
    let root = HKEY_CURRENT_USER;
    let set = |key: &str, name: &str, value: &str| reg::set_string(root, key, name, value);
    let client = client_key(app);
    let caps = format!(r"{client}\Capabilities");
    let run = format!("\"{exe}\"");

    set(&client, "", display)?;
    set(&caps, "ApplicationName", display)?;
    set(&caps, "ApplicationDescription", description)?;
    set(&caps, "ApplicationIcon", &format!("{exe},0"))?;
    set(&format!(r"{client}\DefaultIcon"), "", &format!("{exe},0"))?;
    set(&format!(r"{client}\shell\open\command"), "", &run)?;
    for (kind, label, section, name) in PROG_IDS {
        let prog = format!("{app}.{kind}");
        set(&format!(r"{caps}\{section}"), name, &prog)?;
        let class = format!(r"Software\Classes\{prog}");
        set(&class, "", &format!("{display} {label}"))?;
        // Name and icon "Default apps" shows for this ProgID (else it reads the exe's resource).
        set(&format!(r"{class}\Application"), "ApplicationName", display)?;
        set(
            &format!(r"{class}\Application"),
            "ApplicationIcon",
            &format!("{exe},0"),
        )?;
        set(&format!(r"{class}\DefaultIcon"), "", &format!("{exe},0"))?;
        set(
            &format!(r"{class}\shell\open\command"),
            "",
            &format!("{run} \"%1\""),
        )?;
    }
    set(REGISTERED_APPS, app, &caps)?;
    notify();
    Ok(())
}

/// Removes everything `register` wrote (succeeds if nothing is registered).
pub fn unregister(app: &str) -> io::Result<()> {
    check(app)?;
    let root = HKEY_CURRENT_USER;
    reg::delete_value(root, REGISTERED_APPS, app)?;
    reg::delete_tree(root, &client_key(app))?;
    for (kind, ..) in PROG_IDS {
        reg::delete_tree(root, &format!(r"Software\Classes\{app}.{kind}"))?;
    }
    notify();
    Ok(())
}

pub fn is_registered(app: &str) -> bool {
    check(app).is_ok() && reg::read_string(HKEY_CURRENT_USER, REGISTERED_APPS, app).is_some()
}

/// True if the registered command runs exactly `exe` (so a moved exe can be detected).
pub fn is_current(app: &str, exe: &str) -> bool {
    check(app).is_ok()
        && reg::read_string(
            HKEY_CURRENT_USER,
            &format!(r"{}\shell\open\command", client_key(app)),
            "",
        )
        .is_some_and(|c| c.eq_ignore_ascii_case(&format!("\"{exe}\"")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes the throwaway registration even if an assertion fails.
    struct Cleanup(String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = unregister(&self.0);
        }
    }

    #[test]
    fn register_roundtrip_and_cleanup() {
        let app = format!("BsRustTestApp{}", std::process::id());
        let _cleanup = Cleanup(app.clone());
        let exe = r"C:\Apps\my app.exe";
        assert!(!is_registered(&app));
        register(&app, "Test App", "Test description", exe).unwrap();
        assert!(is_registered(&app) && is_current(&app, exe));
        assert!(!is_current(&app, r"C:\Other.exe"));

        let r = HKEY_CURRENT_USER;
        let caps = format!(r"{}\Capabilities", client_key(&app));
        let read = |k: &str, n: &str| reg::read_string(r, k, n);
        assert_eq!(
            read(&format!(r"{caps}\URLAssociations"), "https").unwrap(),
            format!("{app}.https")
        );
        assert_eq!(
            read(&format!(r"{caps}\FileAssociations"), ".html").unwrap(),
            format!("{app}.html")
        );
        assert_eq!(
            read(&format!(r"{caps}\FileAssociations"), ".htm").unwrap(),
            format!("{app}.htm")
        );
        assert_eq!(read(REGISTERED_APPS, &app).unwrap(), caps);
        assert_eq!(
            read(
                &format!(r"Software\Classes\{app}.https\Application"),
                "ApplicationName"
            )
            .unwrap(),
            "Test App"
        );
        assert_eq!(
            read(
                &format!(r"Software\Classes\{app}.http\shell\open\command"),
                ""
            )
            .unwrap(),
            format!("\"{exe}\" \"%1\"")
        );

        unregister(&app).unwrap();
        assert!(!is_registered(&app));
        assert!(read(REGISTERED_APPS, &app).is_none());
        assert!(read(&client_key(&app), "").is_none());
        for (kind, ..) in PROG_IDS {
            assert!(read(&format!(r"Software\Classes\{app}.{kind}"), "").is_none());
        }
        unregister(&app).unwrap(); // idempotent
        assert!(register("a\\b", "", "", "").is_err() && unregister("").is_err());
    }
}
