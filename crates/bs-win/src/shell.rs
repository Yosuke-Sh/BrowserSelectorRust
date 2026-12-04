//! ShellExecute "open" (folders, URIs, files) with the default handler.

use std::io;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

pub fn open(target: &str) -> io::Result<()> {
    // SAFETY: `target` outlives the call; the verb is a static wide string; no window handle.
    let h = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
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
