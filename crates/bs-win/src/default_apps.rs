//! Opens the Windows "Default apps" settings page.

use std::io;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::w;

pub fn open() -> io::Result<()> {
    // SAFETY: all string arguments are static NUL-terminated wide strings; no window handle.
    let h = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:defaultapps"),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute reports success with a value greater than 32.
    if h.0 as isize > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "ShellExecuteW failed ({})",
            h.0 as isize
        )))
    }
}
