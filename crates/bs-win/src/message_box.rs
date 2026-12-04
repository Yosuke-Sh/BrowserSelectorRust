//! Plain message boxes (for `--help` / `--version` / fatal errors in a windows-subsystem exe).

use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::HSTRING;

fn show(title: &str, text: &str, style: MESSAGEBOX_STYLE) {
    // SAFETY: both strings are NUL-terminated HSTRINGs that outlive the call; no owner window.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | style,
        );
    }
}

/// Modal OK box with an information icon.
pub fn info(title: &str, text: &str) {
    show(title, text, MB_ICONINFORMATION);
}

/// Modal OK box with an error icon.
pub fn error(title: &str, text: &str) {
    show(title, text, MB_ICONERROR);
}
