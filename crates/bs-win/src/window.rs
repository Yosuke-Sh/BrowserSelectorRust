//! Window style tweaks and dragging for the picker's own HWND.

use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HTCAPTION, IsIconic, LWA_ALPHA, PostMessageW,
    SW_RESTORE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WM_NCLBUTTONDOWN, WS_EX_LAYERED, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
};

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

/// Removes the given WS_* style bits and redraws the frame.
fn clear_style(raw: isize, bits: u32) {
    let h = hwnd(raw);
    // SAFETY: plain style read/write and a frame refresh on the caller's own window.
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        SetWindowLongPtrW(h, GWL_STYLE, style & !(bits as isize));
        let _ = SetWindowPos(
            h,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Frameless picker: no system menu / minimize / maximize, so DWM draws no caption buttons.
pub fn remove_caption_buttons(raw: isize) {
    clear_style(raw, WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0);
}

/// Decorated picker: keep minimize and close, drop maximize (a picker has no use for it).
pub fn disable_maximize(raw: isize) {
    clear_style(raw, WS_MAXIMIZEBOX.0);
}

/// Starts the system move loop, as if the caption had been pressed (call on mouse down).
pub fn start_drag(raw: isize) {
    // SAFETY: releases our mouse capture, then posts the caption-click message to the window.
    unsafe {
        let _ = ReleaseCapture();
        let _ = PostMessageW(
            Some(hwnd(raw)),
            WM_NCLBUTTONDOWN,
            WPARAM(HTCAPTION as usize),
            LPARAM(0),
        );
    }
}

/// Restores a minimized window and asks Windows to put it in front (it may only flash the
/// taskbar button if the system refuses to steal focus).
pub fn bring_to_front(raw: isize) {
    let h = hwnd(raw);
    // SAFETY: plain window-management calls on the caller's own window.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// WPF `Window.Opacity` clamp (0.3..=1) as a layered-window alpha byte.
pub fn opacity_alpha(opacity: f64) -> u8 {
    let o = if opacity.is_nan() {
        1.0
    } else {
        opacity.clamp(0.3, 1.0)
    };
    (o * 255.0).round() as u8
}

/// Whole-window opacity (`AppSettings.WindowOpacity`). Does nothing at 1.0, so the default
/// window stays a normal (non-layered) one.
pub fn set_opacity(raw: isize, opacity: f64) {
    let alpha = opacity_alpha(opacity);
    if alpha == 255 {
        return;
    }
    let h = hwnd(raw);
    // SAFETY: style update and layered attributes on the caller's own window.
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        let _ = SetLayeredWindowAttributes(h, Default::default(), alpha, LWA_ALPHA);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_is_clamped_like_wpf() {
        assert_eq!(opacity_alpha(1.0), 255);
        assert_eq!(opacity_alpha(5.0), 255);
        assert_eq!(opacity_alpha(0.0), 77); // 0.3
        assert_eq!(opacity_alpha(0.5), 128);
        assert_eq!(opacity_alpha(f64::NAN), 255);
    }
}
