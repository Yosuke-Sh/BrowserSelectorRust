//! Windows integration for this exe: autostart, per-user browser registration and the custom
//! protocol. Everything uses `current_exe()`, and a moved exe is re-registered at startup.

use bs_core::model::AppSettings;
use bs_win::{autostart, browser_registration as browser, protocol, uninstall};

/// Inno Setup's entry for the `AppId` in installer/BrowserSelectorRust.iss.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{06DFBE41-4A8D-4C77-9AD2-2C8156331EBF}_is1";

/// Name of the Run value and of the browser registration (distinct from the WPF app).
/// `BS_REG_NAME` lets the tests use throwaway names.
pub fn reg_name() -> String {
    std::env::var("BS_REG_NAME")
        .ok()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "BrowserSelectorRust".into())
}

pub fn exe_path() -> std::io::Result<String> {
    Ok(std::env::current_exe()?.to_string_lossy().into_owned())
}

pub fn register_browser() -> std::io::Result<()> {
    browser::register(
        &reg_name(),
        "BrowserSelector (Rust)",
        "BrowserSelector - choose a browser for every link",
        &exe_path()?,
    )
}

pub fn unregister_browser() -> std::io::Result<()> {
    browser::unregister(&reg_name())
}

pub fn set_autostart(on: bool) -> std::io::Result<()> {
    if on {
        autostart::register(&reg_name(), &exe_path()?)
    } else {
        autostart::unregister(&reg_name())
    }
}

/// Startup check: registrations that exist but point to another path (the exe was moved)
/// are rewritten. Nothing is created that the user did not ask for.
pub fn refresh_stale(app: &AppSettings) {
    let Ok(exe) = exe_path() else { return };
    if let Some(dir) = std::path::Path::new(&exe).parent() {
        let dir = dir.to_string_lossy();
        match uninstall::sync_version(
            UNINSTALL_KEY,
            &dir,
            "BrowserSelector (Rust)",
            bs_core::version(),
        ) {
            Ok(true) => log::info!("installed apps entry: version updated"),
            Ok(false) => {}
            Err(e) => log::warn!("installed apps entry: could not update: {e}"),
        }
    }
    let name = reg_name();
    let mut fixes: Vec<(&str, std::io::Result<()>)> = Vec::new();
    if autostart::is_registered(&name) && !autostart::is_current(&name, &exe) {
        fixes.push(("autostart", autostart::register(&name, &exe)));
    }
    if browser::is_registered(&name) && !browser::is_current(&name, &exe) {
        fixes.push(("browser registration", register_browser()));
    }
    if app.register_protocol
        && !protocol::is_current(&app.custom_protocol, &exe)
        && bs_core::settings_edit::validate_protocol(&app.custom_protocol).is_ok()
    {
        fixes.push((
            "protocol",
            protocol::register(&app.custom_protocol, "URL:BrowserSelector Protocol", &exe),
        ));
    }
    for (what, result) in fixes {
        match result {
            Ok(()) => log::info!("{what}: path updated to {exe}"),
            Err(e) => log::warn!("{what}: could not update: {e}"),
        }
    }
}
