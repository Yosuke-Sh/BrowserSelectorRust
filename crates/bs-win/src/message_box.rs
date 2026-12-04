//! Plain message boxes (for `--help` / `--version` / fatal errors in a windows-subsystem exe).
//!
//! Always topmost + foreground: the picker is an always-on-top window, and an owner-less box
//! created below it would be unreachable while the UI thread sits in the box's modal loop.

use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TASKMODAL, MB_TOPMOST,
    MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::HSTRING;

fn show(owner: Option<isize>, title: &str, text: &str, style: MESSAGEBOX_STYLE) {
    let owner = owner.map(|h| HWND(h as *mut c_void));
    // Without an owner, TASKMODAL is what keeps the box modal for this thread's windows.
    let modal = if owner.is_none() {
        MB_TASKMODAL
    } else {
        MESSAGEBOX_STYLE(0)
    };
    // SAFETY: both strings are NUL-terminated HSTRINGs that outlive the call; `owner` is a
    // window of this process (or none).
    unsafe {
        MessageBoxW(
            owner,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_SETFOREGROUND | MB_TOPMOST | modal | style,
        );
    }
}

/// Modal OK box with an information icon. `owner` is a raw HWND of an open window, if any.
pub fn info(owner: Option<isize>, title: &str, text: &str) {
    show(owner, title, text, MB_ICONINFORMATION);
}

/// Modal OK box with an error icon.
pub fn error(owner: Option<isize>, title: &str, text: &str) {
    show(owner, title, text, MB_ICONERROR);
}
