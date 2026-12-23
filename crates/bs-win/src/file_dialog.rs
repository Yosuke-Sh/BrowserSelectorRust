//! Native "Open file" and "Save as" dialogs.

use std::ffi::c_void;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::core::{PCWSTR, PWSTR};

/// Shows the dialog modally over `owner` (a raw HWND, 0 for none). `filters` are
/// `(label, "*.exe;*.dll")` pairs. Returns `None` when cancelled.
pub fn open_file(owner: isize, title: &str, filters: &[(&str, &str)]) -> Option<PathBuf> {
    show(owner, title, filters, None)
}

/// Like [`open_file`] for a file to write; asks before overwriting. `name` is preset, and its
/// extension is added to a name typed without one.
pub fn save_file(
    owner: isize,
    title: &str,
    filters: &[(&str, &str)],
    name: &str,
) -> Option<PathBuf> {
    show(owner, title, filters, Some(name))
}

fn show(
    owner: isize,
    title: &str,
    filters: &[(&str, &str)],
    save_as: Option<&str>,
) -> Option<PathBuf> {
    // The filter is "label\0pattern\0label\0pattern\0\0".
    let mut filter: Vec<u16> = Vec::new();
    for (label, pattern) in filters {
        filter.extend(label.encode_utf16().chain([0]));
        filter.extend(pattern.encode_utf16().chain([0]));
    }
    filter.push(0);
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut buffer = vec![0u16; 1024];
    let mut extension: Vec<u16> = Vec::new();
    if let Some(name) = save_as {
        for (slot, c) in buffer.iter_mut().zip(name.encode_utf16()) {
            *slot = c;
        }
        let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
        extension = ext.encode_utf16().chain([0]).collect();
    }

    let ofn = &mut OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(owner as *mut c_void),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: if save_as.is_some() {
            PCWSTR(extension.as_ptr())
        } else {
            PCWSTR::null()
        },
        Flags: OFN_EXPLORER
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | if save_as.is_some() {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // SAFETY: `ofn` points at buffers (`filter`, `title`, `buffer`, `extension`) that outlive
    // the call, and `nMaxFile` is the real size of `buffer`.
    let chosen = unsafe {
        match save_as {
            Some(_) => GetSaveFileNameW(ofn),
            None => GetOpenFileNameW(ofn),
        }
    };
    if !chosen.as_bool() {
        return None; // cancelled (or failed: nothing useful to report either way)
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}
