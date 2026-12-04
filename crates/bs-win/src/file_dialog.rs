//! Native "Open file" dialog (`GetOpenFileNameW`).

use std::ffi::c_void;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::core::{PCWSTR, PWSTR};

/// Shows the dialog modally over `owner` (a raw HWND, 0 for none). `filters` are
/// `(label, "*.exe;*.dll")` pairs. Returns `None` when cancelled.
pub fn open_file(owner: isize, title: &str, filters: &[(&str, &str)]) -> Option<PathBuf> {
    // The filter is "label\0pattern\0label\0pattern\0\0".
    let mut filter: Vec<u16> = Vec::new();
    for (label, pattern) in filters {
        filter.extend(label.encode_utf16().chain([0]));
        filter.extend(pattern.encode_utf16().chain([0]));
    }
    filter.push(0);
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut buffer = vec![0u16; 1024];

    let ofn = &mut OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(owner as *mut c_void),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: `ofn` points at buffers (`filter`, `title`, `buffer`) that outlive the call, and
    // `nMaxFile` is the real size of `buffer`.
    if !unsafe { GetOpenFileNameW(ofn) }.as_bool() {
        return None; // cancelled (or failed: nothing useful to report either way)
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}
