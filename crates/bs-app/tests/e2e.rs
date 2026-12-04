//! Black-box tests: start the real exe and look at its windows through Win32.
//!
//! They need an interactive desktop and run one at a time (`common::serial`). Every test gets
//! a temp `%APPDATA%`, its own single-instance name, `RegisterProtocol=false` and dummy
//! browsers, so nothing real is launched or registered. Run: `cargo test --release -p bs-app
//! --test e2e` (the memory test is skipped in debug builds).

mod common;

use common::*;
use serde_json::json;
use windows::Win32::UI::WindowsAndMessaging::WM_CLOSE;

const URL: &str = "https://example.com";

// ---------------------------------------------------------------- message boxes

#[test]
fn version_box_is_topmost_and_closes_on_ok() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&["--version"]);
    let pid = p.pid();
    let dlg = wait_for("message box", 15, || {
        windows_of(pid)
            .into_iter()
            .find(|w| w.visible && w.is_dialog())
    });
    assert!(dlg.topmost(), "message box must be topmost");
    if !dlg.is_foreground() {
        // Windows may refuse to hand the foreground to a background test run; not a failure.
        eprintln!("note: message box is topmost but not the foreground window");
    }
    dlg.post(WM_CLOSE, 0, 0); // same result as OK for an OK-only box
    assert_eq!(p.wait_exit(10), 0);
}

#[test]
fn launch_failure_in_picker_is_inline_not_a_message_box() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&[URL]);
    let picker = p.wait_main_window();
    sleep_ms(500);
    picker.enter(); // focused tile 0 = the browser that does not exist
    wait_for("launch attempt in the log", 10, || {
        sb.log_text().contains("launching Missing").then_some(())
    });
    sleep_ms(800);
    assert!(p.dialog().is_none(), "no message box may appear");
    assert!(p.running());
    assert!(
        p.main_window().is_some(),
        "picker stays open and responsive"
    );
    p.main_window().unwrap().esc();
    p.wait_exit(10); // still reacts to keys
}

#[test]
fn hotkey_launches_dummy_browser_and_exits() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&[URL]);
    let picker = p.wait_main_window();
    sleep_ms(500);
    picker.key(0x32, Some('2')); // tile 2 = cmd.exe /c exit
    assert_eq!(p.wait_exit(10), 0);
    assert!(sb.log_text().contains("launching Dummy"));
}

// ---------------------------------------------------------------- picker window

#[test]
fn picker_with_title_bar_has_close_and_minimize_only() {
    let _g = serial();
    let sb = Sandbox::new(|a| a["ShowTitleBar"] = json!(true));
    let mut p = sb.spawn(&[URL]);
    let w = p.wait_main_window();
    sleep_ms(500); // WS_MAXIMIZEBOX is removed once the native window exists
    let w = p.windows().into_iter().find(|x| x.hwnd == w.hwnd).unwrap();
    assert!(
        w.has_style(WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX),
        "{:x}",
        w.style
    );
    assert!(!w.has_style(WS_MAXIMIZEBOX), "{:x}", w.style);
    assert!(w.has_icon(), "picker has a window icon");
}

#[test]
fn picker_without_title_bar_has_no_caption_buttons() {
    let _g = serial();
    let sb = Sandbox::new(|a| a["ShowTitleBar"] = json!(false));
    let mut p = sb.spawn(&[URL]);
    let w = p.wait_main_window();
    sleep_ms(500); // styles are removed once the native window exists
    let w = p.windows().into_iter().find(|x| x.hwnd == w.hwnd).unwrap();
    // (WS_CAPTION stays set by Slint's frameless mode; the client area covers it.)
    assert!(
        w.style & (WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) == 0,
        "{:x}",
        w.style
    );
}

#[test]
fn always_on_top_setting_controls_topmost() {
    let _g = serial();
    for on in [true, false] {
        let sb = Sandbox::new(|a| a["AlwaysOnTop"] = json!(on));
        let mut p = sb.spawn(&[URL]);
        assert_eq!(p.wait_main_window().topmost(), on, "AlwaysOnTop={on}");
    }
}

#[test]
fn esc_closes_the_picker_and_the_process_exits() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&[URL]);
    let w = p.wait_main_window();
    sleep_ms(500);
    w.esc();
    assert_eq!(p.wait_exit(10), 0);
}

// ---------------------------------------------------------------- settings window

#[test]
fn settings_window_opens_with_icon_and_cancel_keeps_files() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let before = sb.snapshot();
    let mut p = sb.spawn(&["--settings"]);
    let w = p.wait_main_window();
    assert!(w.has_icon(), "settings window has a window icon");
    w.post(WM_CLOSE, 0, 0);
    assert_eq!(p.wait_exit(10), 0);
    assert_eq!(sb.snapshot(), before, "closing must not rewrite anything");
}

#[test]
fn settings_save_without_changes_keeps_valid_settings() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&["--settings"]);
    let w = p.wait_main_window();
    sleep_ms(800);
    let (cw, ch) = w.client_size();
    let scale = cw as f64 / 820.0; // the window opens at 820 logical px wide
    // Save is the left one of the two 110 px buttons in the bottom-right corner.
    w.click(cw - (185.0 * scale) as i32, ch - (28.0 * scale) as i32);
    assert_eq!(p.wait_exit(10), 0, "Save closes the window");
    for f in [
        "appsettings.json",
        "browsers.json",
        "urlrules.json",
        "visualsettings.json",
    ] {
        serde_json::from_slice::<serde_json::Value>(&sb.file(f)).unwrap();
    }
    let browsers: serde_json::Value = serde_json::from_slice(&sb.file("browsers.json")).unwrap();
    assert_eq!(browsers.as_array().unwrap().len(), 2);
    assert!(sb.log_text().contains("settings saved"));
}

#[test]
fn settings_opened_from_the_picker_is_above_it() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&[URL]);
    let picker = p.wait_main_window();
    // A second invocation is forwarded to the running instance.
    let mut second = sb.spawn(&["--settings"]);
    assert_eq!(second.wait_exit(10), 0);
    let pid = p.pid();
    let (settings, order) = wait_for("settings window", 10, || {
        let ws: Vec<Win> = windows_of(pid)
            .into_iter()
            .filter(|w| w.visible && !w.title.is_empty() && !w.is_dialog())
            .collect();
        (ws.len() == 2).then(|| {
            let s = ws.iter().find(|w| w.hwnd != picker.hwnd).unwrap().clone();
            (s, ws.iter().map(|w| w.hwnd).collect::<Vec<_>>())
        })
    });
    assert!(settings.topmost());
    assert_eq!(
        order[0], settings.hwnd,
        "settings is above the picker in z-order"
    );
}

// ---------------------------------------------------------------- resident mode

#[test]
fn tray_mode_stays_alive_without_a_window_and_serves_forwarded_urls() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&["--tray"]);
    sleep_ms(2000);
    assert!(p.running());
    assert!(
        p.main_window().is_none(),
        "no window while idle in the tray"
    );

    let mut second = sb.spawn(&[URL]);
    assert_eq!(
        second.wait_exit(10),
        0,
        "second instance forwards and leaves"
    );
    let w = p.wait_main_window();
    w.esc();
    sleep_ms(800);
    assert!(p.running(), "resident process survives closing the picker");
    assert!(p.main_window().is_none());
}

#[test]
fn resident_idle_memory_is_small() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: memory is only meaningful for release builds");
        return;
    }
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&["--tray"]);
    sleep_ms(3000);
    let mb = p.private_bytes() as f64 / 1_048_576.0;
    assert!(mb < 8.0, "resident idle Private = {mb:.1} MB");
}

// ---------------------------------------------------------------- settings dialogs

#[test]
fn esc_closes_an_open_dialog_but_not_the_settings_window() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let mut p = sb.spawn(&["--settings"]);
    let w = p.wait_main_window();
    sleep_ms(800);
    let scale = w.client_size().0 as f64 / 820.0;
    let at = |x: f64, y: f64| ((x * scale) as i32, (y * scale) as i32);
    let click = |x: f64, y: f64| {
        let (x, y) = at(x, y);
        w.click(x, y);
        sleep_ms(500);
    };
    click(176.0, 29.0); // "Browser" tab
    let list = |px: &(Vec<u8>, usize)| {
        // Rows below the toolbar: the list area, which a dialog overlay darkens.
        let (data, width) = px;
        data[(200 * width * 4)..].to_vec()
    };
    let before = list(&w.capture());
    click(51.0, 77.0); // "Add"
    let open = list(&w.capture());
    assert!(
        before != open,
        "the Add dialog should be on screen (nonzero bytes {})",
        before.iter().filter(|&&b| b != 0).count()
    );
    w.esc();
    sleep_ms(500);
    assert!(p.running(), "Esc must not close the settings window");
    let after = list(&w.capture());
    assert!(after != open, "Esc did nothing: the dialog is still open");
    assert!(
        after == before,
        "Esc closed the dialog but the page looks different"
    );
    w.post(WM_CLOSE, 0, 0);
    assert_eq!(p.wait_exit(10), 0);
}
