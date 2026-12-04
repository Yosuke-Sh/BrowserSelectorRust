//! Icon extraction to straight-alpha RGBA (port of the C# `ExtractFromExecutable` path:
//! `ExtractIconEx` large icon). No disk cache and no image-file/associated-icon fallbacks.

use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::HSTRING;

/// 8-bit RGBA pixels, straight (non-premultiplied) alpha, top-down rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Extracts icon number `index` (large size, usually 32x32) from an exe/dll/ico.
pub fn extract(path: &str, index: i32) -> Option<Rgba> {
    let mut large = HICON::default();
    // SAFETY: `large` is a valid out-pointer and we ask for exactly one icon.
    let n = unsafe { ExtractIconExW(&HSTRING::from(path), index, Some(&mut large), None, 1) };
    if n == 0 || large.is_invalid() {
        return None;
    }
    let result = icon_to_rgba(large);
    // SAFETY: `large` was created by ExtractIconExW and is not used afterwards.
    let _ = unsafe { DestroyIcon(large) };
    result
}

/// Number of icons in an exe/dll/ico (0 if none or unreadable).
pub fn count(path: &str) -> u32 {
    // SAFETY: index -1 with no output buffers only asks for the count.
    unsafe { ExtractIconExW(&HSTRING::from(path), -1, None, None, 0) }
}

/// Deletes the GDI bitmaps of an ICONINFO when dropped.
struct IconBitmaps(ICONINFO);

impl Drop for IconBitmaps {
    fn drop(&mut self) {
        for bmp in [self.0.hbmColor, self.0.hbmMask] {
            if !bmp.is_invalid() {
                // SAFETY: GetIconInfo gave us ownership of these bitmaps.
                let _ = unsafe { DeleteObject(HGDIOBJ(bmp.0)) };
            }
        }
    }
}

struct MemDc(HDC);

impl Drop for MemDc {
    fn drop(&mut self) {
        // SAFETY: the DC was created by CreateCompatibleDC and is deleted exactly once.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

fn icon_to_rgba(icon: HICON) -> Option<Rgba> {
    let mut info = ICONINFO::default();
    // SAFETY: `info` is a valid out-pointer.
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let bitmaps = IconBitmaps(info);
    let color = bitmaps.0.hbmColor;
    if color.is_invalid() {
        return None; // monochrome icon: not worth supporting
    }

    let mut bm = BITMAP::default();
    // SAFETY: `bm` is a BITMAP and its size is passed.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(color.0),
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast::<c_void>()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth as u32, bm.bmHeight as u32);

    // SAFETY: a screen-compatible memory DC; released by `MemDc::drop`.
    let dc = MemDc(unsafe { CreateCompatibleDC(None) });
    let mut px = dib_bgra(dc.0, color, w, h)?;

    // Icons without an alpha channel carry their transparency in the AND mask (0 = opaque).
    if px.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        let mask = dib_bgra(dc.0, bitmaps.0.hbmMask, w, h)?;
        for (p, m) in px
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask.as_chunks::<4>().0)
        {
            p[3] = if m[0] == 0 { 255 } else { 0 };
        }
    }
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2); // BGRA -> RGBA
    }
    Some(Rgba {
        width: w,
        height: h,
        pixels: px,
    })
}

/// Reads a bitmap as top-down 32-bit BGRA.
fn dib_bgra(dc: HDC, bitmap: HBITMAP, w: u32, h: u32) -> Option<Vec<u8>> {
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // negative = top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // SAFETY: `buf` holds w*h*4 bytes, matching the 32bpp header; `bi` is a valid BITMAPINFO.
    let lines = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            h,
            Some(buf.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };
    (lines == h as i32).then_some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_explorer_icon() {
        let icon = extract(r"C:\Windows\explorer.exe", 0).expect("explorer has an icon");
        assert!(icon.width >= 16 && icon.height >= 16);
        assert_eq!(icon.pixels.len(), (icon.width * icon.height * 4) as usize);
        assert!(
            icon.pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0),
            "some visible pixels"
        );
        assert!(
            icon.pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 0),
            "some transparent corners"
        );
    }

    #[test]
    fn missing_file_or_index_is_none() {
        assert!(extract(r"C:\no\such\file.exe", 0).is_none());
        assert!(extract(r"C:\Windows\explorer.exe", 9999).is_none());
    }
}
