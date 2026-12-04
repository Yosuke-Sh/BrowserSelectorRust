//! DWM window styling: system backdrop, dark title bar, rounded corners.
//! Setup proven by `spikes/picker` (software renderer + transparent window + frame extension).

use bs_core::model::BackdropMode;
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DWMWCP_ROUNDSMALL, DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::UI::Controls::MARGINS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    DoNotRound,
    Round,
    RoundSmall,
}

/// C# `ResolveCornerPreference`: 0 -> square, below 8 -> small radius, else normal.
pub fn corner_for_radius(radius: f64) -> Corner {
    if radius <= 0.0 {
        Corner::DoNotRound
    } else if radius < 8.0 {
        Corner::RoundSmall
    } else {
        Corner::Round
    }
}

/// `None` for modes that are drawn by the app itself (no DWM backdrop).
fn backdrop_type(mode: BackdropMode) -> DWM_SYSTEMBACKDROP_TYPE {
    match mode {
        BackdropMode::Mica => DWMSBT_MAINWINDOW,
        BackdropMode::Acrylic => DWMSBT_TRANSIENTWINDOW,
        BackdropMode::MicaAlt => DWMSBT_TABBEDWINDOW,
        BackdropMode::SolidTranslucent | BackdropMode::Opaque => DWMSBT_NONE,
    }
}

fn set_attr(
    hwnd: HWND,
    attr: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE,
    value: i32,
) -> bool {
    // SAFETY: the attribute value is a live 4-byte i32 and its size is passed with it.
    unsafe { DwmSetWindowAttribute(hwnd, attr, (&value as *const i32).cast::<c_void>(), 4) }.is_ok()
}

/// Styles the window `hwnd` (a raw Win32 handle of this process). Returns true if a DWM
/// backdrop is now active, i.e. the window should draw a transparent background.
/// Dark mode and corners are best effort. Backdrops need Windows 11 22H2 (build 22621); older
/// systems (including 21H2's legacy Mica attribute) simply return false.
pub fn apply(hwnd: isize, mode: BackdropMode, dark: bool, corner: Corner) -> bool {
    let hwnd = HWND(hwnd as *mut c_void);
    set_attr(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
    let corner = match corner {
        Corner::DoNotRound => DWMWCP_DONOTROUND,
        Corner::Round => DWMWCP_ROUND,
        Corner::RoundSmall => DWMWCP_ROUNDSMALL,
    };
    set_attr(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        DWM_WINDOW_CORNER_PREFERENCE(corner.0).0,
    );

    let backdrop = backdrop_type(mode);
    if !set_attr(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, backdrop.0) || backdrop == DWMSBT_NONE {
        return false;
    }
    // -1 on every side = "sheet of glass": the whole client area shows the backdrop.
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: `margins` is a valid MARGINS; `hwnd` is the caller's window.
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) }.is_ok()
}

/// What DWM currently says about a window: (backdrop type, immersive dark mode, corner
/// preference), the raw `DWMSBT_*` / bool / `DWMWCP_*` values. For tests and diagnostics.
pub fn query(hwnd: isize) -> Option<(i32, i32, i32)> {
    let h = HWND(hwnd as *mut c_void);
    let get = |attr| {
        let mut v = 0i32;
        // SAFETY: `v` is a live 4-byte out value and its size is passed with it.
        unsafe { DwmGetWindowAttribute(h, attr, (&mut v as *mut i32).cast::<c_void>(), 4) }
            .ok()
            .map(|()| v)
    };
    Some((
        get(DWMWA_SYSTEMBACKDROP_TYPE)?,
        get(DWMWA_USE_IMMERSIVE_DARK_MODE)?,
        get(DWMWA_WINDOW_CORNER_PREFERENCE)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_thresholds() {
        assert_eq!(corner_for_radius(0.0), Corner::DoNotRound);
        assert_eq!(corner_for_radius(7.9), Corner::RoundSmall);
        assert_eq!(corner_for_radius(8.0), Corner::Round);
    }

    #[test]
    fn modes_map_to_dwm_types() {
        assert_eq!(backdrop_type(BackdropMode::Mica), DWMSBT_MAINWINDOW);
        assert_eq!(backdrop_type(BackdropMode::Acrylic), DWMSBT_TRANSIENTWINDOW);
        assert_eq!(backdrop_type(BackdropMode::MicaAlt), DWMSBT_TABBEDWINDOW);
        assert_eq!(backdrop_type(BackdropMode::Opaque), DWMSBT_NONE);
    }

    #[test]
    fn invalid_window_reports_no_backdrop() {
        assert!(!apply(0, BackdropMode::Mica, true, Corner::Round));
    }
}
