//! Monitor under the cursor: work area and DPI scale (port of C# `MonitorHelper`).

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// Rectangle in physical pixels (virtual-screen coordinates, may be negative).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorInfo {
    /// Area not covered by the taskbar.
    pub work_area: Rect,
    /// Effective DPI / 96 (1.0 = 100 %).
    pub scale: f64,
}

/// The monitor nearest to the cursor, or `None` if the cursor position is unavailable.
pub fn under_cursor() -> Option<MonitorInfo> {
    let mut pt = POINT::default();
    // SAFETY: `pt` is a valid out-pointer.
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    // SAFETY: plain call with a value-type argument.
    let monitor = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info.cbSize` is set as the API requires.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: both out-pointers are valid locals. On failure the 96 default stays.
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    let w = info.rcWork;
    Some(MonitorInfo {
        work_area: Rect {
            left: w.left,
            top: w.top,
            right: w.right,
            bottom: w.bottom,
        },
        scale: f64::from(dpi_x) / 96.0,
    })
}

/// Top-left that centers a `width` x `height` window in `work`, clamped so the window's
/// top-left never leaves the work area (C# `CalculateCenteredPosition`).
pub fn centered_position(work: Rect, width: i32, height: i32) -> (i32, i32) {
    let (w, h) = (work.right - work.left, work.bottom - work.top);
    let x = work.left + (w - width) / 2;
    let y = work.top + (h - height) / 2;
    let max_x = work.left + (w - width).max(0);
    let max_y = work.top + (h - height).max(0);
    (x.clamp(work.left, max_x), y.clamp(work.top, max_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };

    #[test]
    fn centers_on_negative_monitor() {
        assert_eq!(centered_position(WORK, 400, 200), (-1160, 420));
    }

    #[test]
    fn oversized_window_is_pinned_to_origin() {
        assert_eq!(centered_position(WORK, 3000, 2000), (-1920, 0));
    }

    #[test]
    fn cursor_monitor_has_sane_values() {
        let m = under_cursor().expect("a monitor exists");
        assert!(m.work_area.right > m.work_area.left && m.scale >= 1.0);
    }
}
