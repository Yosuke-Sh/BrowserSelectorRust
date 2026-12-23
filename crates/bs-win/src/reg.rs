//! Thin safe helpers over the registry value APIs (no key handles are kept open).

use std::io;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, KEY_READ, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    RegSetKeyValueW,
};
use windows::core::{HSTRING, Owned, PWSTR};

/// Reads a string value (`name` = "" is the key's default value). REG_EXPAND_SZ is expanded.
pub(crate) fn read_string(root: HKEY, subkey: &str, name: &str) -> Option<String> {
    let (subkey, name) = (HSTRING::from(subkey), HSTRING::from(name));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut bytes = 0u32;
    // SAFETY: `bytes` is a valid out-pointer; with no data buffer the call only reports the size.
    let rc = unsafe { RegGetValueW(root, &subkey, &name, flags, None, None, Some(&mut bytes)) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
    // SAFETY: `buf` provides `bytes` writable bytes; the size is passed alongside the pointer.
    let rc = unsafe {
        RegGetValueW(
            root,
            &subkey,
            &name,
            flags,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if rc != ERROR_SUCCESS {
        return None;
    }
    buf.truncate((bytes as usize / 2).min(buf.len()));
    while buf.last() == Some(&0) {
        buf.pop();
    }
    Some(String::from_utf16_lossy(&buf))
}

/// Names of the direct child keys; empty if the key cannot be opened.
pub(crate) fn subkeys(root: HKEY, subkey: &str) -> Vec<String> {
    let mut key = HKEY::default();
    // SAFETY: owned NUL-terminated path and a valid out-pointer.
    let rc = unsafe { RegOpenKeyExW(root, &HSTRING::from(subkey), None, KEY_READ, &mut key) };
    if rc != ERROR_SUCCESS {
        return Vec::new();
    }
    // SAFETY: the open succeeded, so we own the handle; `Owned` closes it.
    let key = unsafe { Owned::new(key) };
    let mut names = Vec::new();
    loop {
        let mut buf = [0u16; 256]; // key names are at most 255 characters
        let mut len = buf.len() as u32;
        // SAFETY: `len` holds the size of `buf` on input and the name length on output.
        let rc = unsafe {
            RegEnumKeyExW(
                *key,
                names.len() as u32,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if rc != ERROR_SUCCESS {
            return names;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
}

pub(crate) fn read_dword(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
    let (subkey, name) = (HSTRING::from(subkey), HSTRING::from(name));
    let (mut value, mut bytes) = (0u32, 4u32);
    // SAFETY: `value` is a 4-byte buffer and `bytes` says so.
    let rc = unsafe {
        RegGetValueW(
            root,
            &subkey,
            &name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut bytes),
        )
    };
    (rc == ERROR_SUCCESS).then_some(value)
}

/// Sets a REG_SZ value, creating the key (and parents) if needed.
pub(crate) fn set_string(root: HKEY, subkey: &str, name: &str, value: &str) -> io::Result<()> {
    let (subkey, name) = (HSTRING::from(subkey), HSTRING::from(name));
    let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: `data` is a NUL-terminated UTF-16 buffer and its byte length is passed.
    unsafe {
        RegSetKeyValueW(
            root,
            &subkey,
            &name,
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    }
    .ok()
    .map_err(io::Error::from)
}

/// Deletes a key with all its children. A missing key counts as success.
pub(crate) fn delete_tree(root: HKEY, subkey: &str) -> io::Result<()> {
    // SAFETY: plain call with an owned, NUL-terminated HSTRING.
    let rc = unsafe { RegDeleteTreeW(root, &HSTRING::from(subkey)) };
    if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rc.0 as i32))
    }
}

/// Deletes one value. A missing value or key counts as success.
pub(crate) fn delete_value(root: HKEY, subkey: &str, name: &str) -> io::Result<()> {
    // SAFETY: plain call with owned, NUL-terminated HSTRINGs.
    let rc = unsafe { RegDeleteKeyValueW(root, &HSTRING::from(subkey), &HSTRING::from(name)) };
    if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rc.0 as i32))
    }
}
