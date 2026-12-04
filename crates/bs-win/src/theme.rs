//! System light/dark theme.

use crate::reg;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

/// True if apps should use the dark theme (`AppsUseLightTheme == 0`); light if unreadable.
pub fn system_is_dark() -> bool {
    reg::read_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn does_not_panic() {
        let _ = super::system_is_dark();
    }
}
