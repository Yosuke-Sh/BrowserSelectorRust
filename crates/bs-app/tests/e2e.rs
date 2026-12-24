//! Black-box tests: start the real exe and look at its windows through Win32.
//!
//! They need an interactive desktop and run one at a time (`common::serial`). Every test gets
//! a temp `%APPDATA%`, its own single-instance name, `RegisterProtocol=false` and dummy
//! browsers, so nothing real is launched or registered. Run: `cargo test --release -p bs-app
//! --test e2e` (the memory test is skipped in debug builds).

mod common;

use common::*;
use serde_json::json;
use std::time::{Duration, Instant};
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
    // Windows drops MB_TOPMOST when it refuses the foreground to a background run (seen in
    // full-suite runs), so topmost is only required once the box actually got the foreground.
    if dlg.is_foreground() {
        let topmost = wait_for("topmost", 5, || {
            windows_of(pid)
                .into_iter()
                .find(|w| w.hwnd == dlg.hwnd && w.topmost())
        });
        assert!(topmost.topmost());
    } else {
        eprintln!("note: message box did not get the foreground; topmost not checked");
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
    picker.key(0x32, Some('2')); // tile 2 = the recorder, which exits at once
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

// ---------------------------------------------------------------- appearance

fn dwm_of(w: &Win) -> (i32, i32, i32) {
    bs_win::dwm::query(w.hwnd).expect("DWM attributes")
}

#[test]
fn backdrop_mode_maps_to_the_dwm_backdrop_type() {
    let _g = serial();
    // DWMSBT: 1 none, 2 main window (Mica), 3 transient (Acrylic), 4 tabbed (Mica Alt).
    for (mode, glass, want) in [
        (0, true, 2),
        (1, true, 3),
        (2, true, 4),
        (3, true, 1),
        (4, true, 1),
        (0, false, 1), // EnableGlassEffect=false forces the opaque look
    ] {
        let sb = Sandbox::new(|a| {
            a["BackdropMode"] = json!(mode);
            a["EnableGlassEffect"] = json!(glass);
        });
        let mut p = sb.spawn(&[URL]);
        let w = p.wait_main_window();
        wait_for("DWM backdrop applied", 10, || {
            (dwm_of(&w).0 == want).then_some(())
        });
    }
}

#[test]
fn theme_and_corner_settings_reach_dwm() {
    let _g = serial();
    // Corner preference: 1 do not round, 2 round, 3 round small.
    for (theme, radius, dark, corner) in [(1, 0.0, 1, 1), (0, 4.0, 0, 3), (0, 12.0, 0, 2)] {
        let sb = Sandbox::new(|a| {
            a["ThemeMode"] = json!(theme);
            a["WindowCornerRadius"] = json!(radius);
        });
        let mut p = sb.spawn(&[URL]);
        let w = p.wait_main_window();
        wait_for("DWM attributes applied", 10, || {
            let (_, d, c) = dwm_of(&w);
            (d == dark && c == corner).then_some(())
        });
    }
}

#[test]
fn window_opacity_makes_the_window_layered_only_below_one() {
    let _g = serial();
    for (opacity, want) in [(1.0, None), (0.6, Some(153u8)), (0.0, Some(77))] {
        let sb = Sandbox::new(|a| a["WindowOpacity"] = json!(opacity));
        let mut p = sb.spawn(&[URL]);
        let w = p.wait_main_window();
        sleep_ms(600);
        let ex = p.windows().into_iter().find(|x| x.hwnd == w.hwnd).unwrap();
        assert_eq!(ex.ex_style & 0x0008_0000 != 0, want.is_some(), "{opacity}");
        assert_eq!(w.layered_alpha(), want, "opacity {opacity}");
    }
}

#[test]
fn initial_window_size_is_honored() {
    let _g = serial();
    let sb = Sandbox::with_visual(
        |_| {},
        |v| {
            v["InitialWindowWidth"] = json!(560);
            v["InitialWindowHeight"] = json!(340);
        },
    );
    let mut p = sb.spawn(&[URL]);
    let w = p.wait_main_window();
    sleep_ms(600);
    let (cw, ch) = w.client_size();
    let s = w.scale();
    assert!((f64::from(cw) - 560.0 * s).abs() <= 2.0, "{cw} at {s}");
    assert!((f64::from(ch) - 340.0 * s).abs() <= 2.0, "{ch} at {s}");
}

/// Client-area pixel colors of an opaque picker: theme, custom color and gradient.
#[test]
fn opaque_picker_paints_theme_custom_and_gradient_backgrounds() {
    let _g = serial();
    let near = |got: (u8, u8, u8), want: (u8, u8, u8)| {
        let d = |a: u8, b: u8| i32::from(a).abs_diff(i32::from(b));
        d(got.0, want.0) <= 3 && d(got.1, want.1) <= 3 && d(got.2, want.2) <= 3
    };
    // A margin spot with no content: bottom left, away from the tiles and the gear.
    let bottom_left = |w: &Win| (6, w.client_size().1 - 6);
    let cases = [
        ("light", 0, json!({}), (0xFA, 0xFA, 0xFA)),
        ("dark", 1, json!({}), (0x20, 0x20, 0x26)),
        (
            "custom",
            0,
            json!({"BackgroundColor": "#336699"}),
            (0x33, 0x66, 0x99),
        ),
    ];
    for (name, theme, visual, want) in cases {
        let sb = Sandbox::with_visual(
            |a| {
                a["BackdropMode"] = json!(4); // opaque: the pixels are ours, not the backdrop's
                a["ThemeMode"] = json!(theme);
            },
            |v| {
                for (k, x) in visual.as_object().unwrap() {
                    v[k] = x.clone();
                }
            },
        );
        let mut p = sb.spawn(&[URL]);
        let w = p.wait_main_window();
        sleep_ms(700);
        let shot = w.capture();
        let (x, y) = bottom_left(&w);
        let got = w.pixel(&shot, x, y);
        assert!(near(got, want), "{name}: {got:?} vs {want:?}");
    }

    // Vertical gradient red -> blue: red on top, blue at the bottom.
    let sb = Sandbox::with_visual(
        |a| a["BackdropMode"] = json!(4),
        |v| {
            v["UseBackgroundGradient"] = json!(true);
            v["GradientStartColor"] = json!("#FF0000");
            v["GradientEndColor"] = json!("#0000FF");
            v["GradientDirection"] = json!(0);
        },
    );
    let mut p = sb.spawn(&[URL]);
    let w = p.wait_main_window();
    sleep_ms(700);
    let shot = w.capture();
    let top = w.pixel(&shot, 6, 6);
    let bottom = w.pixel(&shot, 6, bottom_left(&w).1);
    assert!(top.0 > 200 && top.2 < 60, "top {top:?}");
    assert!(bottom.2 > 200 && bottom.0 < 60, "bottom {bottom:?}");
}

#[test]
fn picker_with_gradient_and_shadows_stays_under_35_mb() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: memory is only meaningful for release builds");
        return;
    }
    let _g = serial();
    let sb = Sandbox::with_visual(
        |_| {},
        |v| {
            v["UseBackgroundGradient"] = json!(true);
            v["GradientStartColor"] = json!("#223355");
            v["GradientEndColor"] = json!("#552233");
            v["GradientDirection"] = json!(2);
            v["TileElevationStyle"] = json!(1);
            v["ShowLogo"] = json!(true);
        },
    );
    let mut p = sb.spawn(&[URL]);
    let _w = p.wait_main_window();
    sleep_ms(2500);
    let mb = p.private_bytes() as f64 / 1_048_576.0;
    eprintln!("picker with gradient + shadows + logo: Private = {mb:.1} MB");
    assert!(mb < 35.0, "Private = {mb:.1} MB");
}

/// The browsers that do not fit are reached by scrolling: the focused tile is always in view.
#[test]
fn arrow_keys_scroll_the_focused_tile_into_view() {
    const VK_LEFT: u16 = 0x25;
    const VK_RIGHT: u16 = 0x27;
    let _g = serial();
    let sb = Sandbox::with_visual(
        |a| a["BackdropMode"] = json!(4),
        |v| v["FocusColor"] = json!("#FF0000"),
    );
    // 20 tiles in a 491x300 window: most of them are below the bottom edge.
    let mut list: serde_json::Value = serde_json::from_slice(&sb.file("browsers.json")).unwrap();
    let recorder = list[1].clone();
    let many: Vec<_> = (0..20)
        .map(|i| {
            let mut b = recorder.clone();
            b["Id"] = json!(format!("00000000-0000-0000-0000-0000000001{i:02}"));
            b["IsDefault"] = json!(i == 19); // focused at start
            b["DisplayOrder"] = json!(i);
            b
        })
        .collect();
    list = json!(many);
    std::fs::write(sb.dir().join("browsers.json"), list.to_string()).unwrap();

    let mut p = sb.spawn(&[URL]);
    let w = p.wait_main_window();
    sleep_ms(700);
    // The focus ring is the only pure red on screen; a tile in view shows all four sides.
    let ring_pixels = || {
        let shot = w.capture();
        let (cw, ch) = w.client_size();
        (0..ch)
            .flat_map(|y| (0..cw).map(move |x| (x, y)))
            .filter(|&(x, y)| w.pixel(&shot, x, y) == (255, 0, 0))
            .count()
    };
    let first = ring_pixels();
    assert!(first > 300, "ring on the last tile at start: {first}");
    w.key(VK_RIGHT, None); // wraps to the first tile
    sleep_ms(500);
    let last = ring_pixels();
    assert!(
        last > first * 9 / 10,
        "ring on the first tile: {last} vs {first}"
    );
    w.key(VK_LEFT, None); // and back to the last
    sleep_ms(500);
    let back = ring_pixels();
    assert!(
        back > first * 9 / 10,
        "ring back on the last tile: {back} vs {first}"
    );

    // A tile in the scrolled grid still takes clicks: click the middle of the ring.
    let shot = w.capture();
    let (cw, ch) = w.client_size();
    let red: Vec<(i32, i32)> = (0..ch)
        .flat_map(|y| (0..cw).map(move |x| (x, y)))
        .filter(|&(x, y)| w.pixel(&shot, x, y) == (255, 0, 0))
        .collect();
    let mid = |v: Vec<i32>| (v.iter().min().unwrap() + v.iter().max().unwrap()) / 2;
    w.click(
        mid(red.iter().map(|p| p.0).collect()),
        mid(red.iter().map(|p| p.1).collect()),
    );
    assert_eq!(sb.wait_records(1), [URL]);
}

#[test]
fn the_log_keeps_only_scheme_and_host_of_urls() {
    let _g = serial();
    let sb = recording_sandbox();
    let file = sb.root.join("secret-dir").join("secret-page.html");
    let urls = [
        "https://secret-user:secret-pw@host.test/secret-path?secret-query#secret-fragment"
            .to_owned(),
        "browserselector://https://host.test/secret-protocol".to_owned(),
        file.to_string_lossy().into_owned(),
    ];
    for url in &urls {
        assert_eq!(sb.spawn(&["--silent", url]).wait_exit(20), 0);
    }
    assert_eq!(sb.wait_records(3).len(), 3);
    let log = sb.log_text();
    assert!(log.contains("https://host.test"), "{log}");
    assert!(!log.contains("secret"), "{log}");
}

/// A picker counting down, with the centre of the default tile and an empty spot (client pixels).
/// Driven by window messages, so it also works on a locked desktop.
fn counting_picker() -> (Sandbox, Proc, Win, (i32, i32), (i32, i32)) {
    let sb = Sandbox::with_visual(
        |a| {
            a["DefaultDelay"] = json!(4);
            a["BackdropMode"] = json!(4);
        },
        |v| v["FocusColor"] = json!("#FF0000"),
    );
    sb.use_recorder();
    // Keep a real cursor out of the way: its own move would become the baseline.
    // SAFETY: plain call; it just fails on a locked desktop.
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursorPos(0, 0);
    }
    let mut p = sb.spawn(&[URL]);
    let w = p.wait_main_window();
    sleep_ms(700);
    let shot = w.capture();
    let (cw, ch) = w.client_size();
    let red: Vec<(i32, i32)> = (0..ch)
        .flat_map(|y| (0..cw).map(move |x| (x, y)))
        .filter(|&(x, y)| w.pixel(&shot, x, y) == (255, 0, 0))
        .collect();
    let mid = |v: Vec<i32>| (v.iter().min().unwrap() + v.iter().max().unwrap()) / 2;
    let tile = (
        mid(red.iter().map(|p| p.0).collect()),
        mid(red.iter().map(|p| p.1).collect()),
    );
    (sb, p, w, tile, (6, ch - 6))
}

fn post_at(w: &Win, msg: u32, wparam: usize, (x, y): (i32, i32)) {
    w.post(msg, wparam, (y as isize) << 16 | (x as isize & 0xFFFF));
}

/// Windows sends a move when a window appears under a resting cursor: that is not the user.
#[test]
fn the_first_mouse_move_does_not_cancel_the_countdown() {
    use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
    let _g = serial();
    for over_tile in [true, false] {
        let (sb, mut p, w, tile, empty) = counting_picker();
        post_at(&w, WM_MOUSEMOVE, 0, if over_tile { tile } else { empty });
        assert_eq!(p.wait_exit(20), 0);
        assert_eq!(sb.wait_records(1), [URL], "over_tile={over_tile}");
    }
}

#[test]
fn moving_clicking_or_scrolling_the_mouse_cancels_the_countdown() {
    use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL};
    let _g = serial();
    for case in [
        "tile to empty",
        "empty to tile",
        "empty",
        "click",
        "url box",
        "wheel",
    ] {
        let (sb, _p, w, tile, empty) = counting_picker();
        let (from, to) = match case {
            "tile to empty" => (tile, empty),
            "empty to tile" => (empty, tile),
            _ => (empty, (empty.0 + 1, empty.1)), // one pixel is enough
        };
        post_at(&w, WM_MOUSEMOVE, 0, from);
        sleep_ms(100);
        match case {
            "click" => post_at(&w, WM_LBUTTONDOWN, 1, from),
            // The URL field is at y = 60..96 (logical).
            "url box" => {
                let at = (w.client_size().0 / 2, (78.0 * w.scale()) as i32);
                post_at(&w, WM_LBUTTONDOWN, 1, at);
            }
            // The wheel message carries screen coordinates; the position is not used.
            "wheel" => w.post(WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 0),
            _ => post_at(&w, WM_MOUSEMOVE, 0, to),
        }
        sleep_ms(4500); // past the countdown
        assert!(
            sb.log_text().contains("countdown cancelled by user input"),
            "{case}: {}",
            sb.log_text()
        );
        assert!(sb.records().is_empty(), "{case}");
    }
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

// ---------------------------------------------------------------- export / import

/// The settings window, with the two footer buttons (left of Save and Cancel).
fn transfer_window(sb: &Sandbox) -> (Proc, Win) {
    let mut p = sb.spawn(&["--settings"]);
    let w = p.wait_main_window();
    sleep_ms(800);
    (p, w)
}

fn click_footer(w: &Win, x: f64) {
    let (cw, ch) = w.client_size();
    let scale = cw as f64 / 820.0;
    w.click((x * scale) as i32, ch - (28.0 * scale) as i32);
}
const EXPORT_X: f64 = 67.0;
const IMPORT_X: f64 = 185.0;

#[test]
fn export_writes_the_saved_settings_to_the_chosen_file() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let before = sb.snapshot();
    let (mut p, w) = transfer_window(&sb);
    click_footer(&w, EXPORT_X);
    let target = sb.root.join("exported.json");
    choose_file(&mut p, &target, "BrowserSelector-settings");
    let end = Instant::now() + Duration::from_secs(10);
    while !target.exists() && Instant::now() < end {
        sleep_ms(50);
    }
    if !target.exists() {
        // Where did it go? Names only, from the places a dialog falls back to.
        let home = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap());
        let places = [
            sb.root.clone(),
            home.join("Documents"),
            home.join("Desktop"),
            ".".into(),
        ];
        for json in places
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|f| f.extension().is_some_and(|e| e == "json"))
        {
            println!("found {}", json.display());
        }
        panic!("no export at {}\n{}", target.display(), sb.log_text());
    }
    sleep_ms(200); // until it is fully written
    let text = std::fs::read(&target).unwrap();
    let bundle = bs_core::bundle::Bundle::parse(&text).unwrap();
    assert_eq!(bundle.browsers.len(), 2);
    sleep_ms(500);
    assert_eq!(sb.snapshot(), before, "exporting changes nothing");
    w.post(WM_CLOSE, 0, 0);
    assert_eq!(p.wait_exit(10), 0);
}

#[test]
fn import_asks_first_and_a_later_save_keeps_the_imported_settings() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../bs-core/tests/fixtures/export_v1.json")
        .canonicalize()
        .unwrap();
    // The dialog does not take the `\\?\` form.
    let file = std::path::PathBuf::from(file.to_string_lossy().trim_start_matches(r"\\?\"));
    let broken = sb.root.join("broken.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &broken,
        text.replace("\"Priority\": 50", "\"Priority\": 500"),
    )
    .unwrap();
    let before = sb.snapshot();
    let (mut p, w) = transfer_window(&sb);

    click_footer(&w, IMPORT_X);
    choose_file(&mut p, &broken, "");
    wait_for("refusal", 10, || {
        sb.log_text()
            .contains("settings import refused")
            .then_some(())
    });
    sleep_ms(500);
    assert_eq!(sb.snapshot(), before);

    // Esc on the confirmation changes nothing.
    click_footer(&w, IMPORT_X);
    choose_file(&mut p, &file, "");
    sleep_ms(800);
    w.esc();
    sleep_ms(800);
    assert_eq!(sb.snapshot(), before, "cancelled");
    assert!(p.running());

    // By keyboard: Tab to "Import", Space.
    click_footer(&w, IMPORT_X);
    choose_file(&mut p, &file, "");
    sleep_ms(800);
    w.key(0x09, Some('\t'));
    sleep_ms(300);
    w.key(0x20, Some(' '));
    wait_for("import", 10, || {
        sb.log_text().contains("settings imported").then_some(())
    });
    sleep_ms(800);
    let imported = sb.snapshot();
    assert_ne!(imported, before);
    let app: serde_json::Value = serde_json::from_slice(&sb.file("appsettings.json")).unwrap();
    assert_eq!(app["DefaultDelay"], 5);
    assert_eq!(
        app["RegisterProtocol"], false,
        "this machine's value is kept"
    );
    for (name, old) in ["appsettings.json", "browsers.json"].iter().zip(&before) {
        let backup = sb.dir().join("backup-before-import").join(name);
        assert_eq!(&std::fs::read(backup).unwrap(), old);
    }

    // Save (the left one of the two buttons in the bottom-right corner).
    click_footer(&w, 820.0 - 185.0);
    wait_for("save", 10, || {
        sb.log_text().contains("settings saved").then_some(())
    });
    let browsers: serde_json::Value = serde_json::from_slice(&sb.file("browsers.json")).unwrap();
    assert_eq!(browsers[0]["Name"], "Imported One");
    assert_eq!(browsers.as_array().unwrap().len(), 2);
    let app: serde_json::Value = serde_json::from_slice(&sb.file("appsettings.json")).unwrap();
    assert_eq!(app["DefaultDelay"], 5);
    assert_eq!(app["Language"], "ja-JP");
    drop(p);
}

// ---------------------------------------------------------------- system integration

#[test]
fn register_and_unregister_flags_manage_the_browser_registration() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let exe = env!("CARGO_BIN_EXE_browser-selector");
    assert!(!bs_win::browser_registration::is_registered(&sb.reg_name));
    assert_eq!(sb.spawn(&["--register"]).wait_exit(15), 0);
    assert!(bs_win::browser_registration::is_registered(&sb.reg_name));
    assert!(bs_win::browser_registration::is_current(&sb.reg_name, exe));
    assert_eq!(sb.spawn(&["--unregister"]).wait_exit(15), 0);
    assert!(!bs_win::browser_registration::is_registered(&sb.reg_name));
}

#[test]
fn autostart_flags_and_quit_flag() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let name = &sb.reg_name;
    assert_eq!(sb.spawn(&["--enable-autostart"]).wait_exit(15), 0);
    assert!(bs_win::autostart::is_registered(name));
    assert_eq!(sb.spawn(&["--disable-autostart"]).wait_exit(15), 0);
    assert!(!bs_win::autostart::is_registered(name));
    // --quit ends a resident instance; with none running it is a no-op.
    let mut resident = sb.spawn(&["--tray"]);
    sleep_ms(1500);
    assert!(resident.running());
    assert_eq!(sb.spawn(&["--quit"]).wait_exit(15), 0);
    assert_eq!(resident.wait_exit(15), 0);
    assert_eq!(sb.spawn(&["--quit"]).wait_exit(15), 0);
}

#[test]
fn saving_settings_toggles_autostart_from_the_registry_state() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let exe = env!("CARGO_BIN_EXE_browser-selector");
    let name = &sb.reg_name;
    let save_and_close = |p: &mut Proc, click: bool| {
        let w = p.wait_main_window();
        sleep_ms(1500);
        let (cw, ch) = w.client_size();
        let scale = cw as f64 / 820.0;
        if click {
            w.click(
                (AUTOSTART_BOX.0 * scale) as i32,
                (AUTOSTART_BOX.1 * scale) as i32,
            );
            sleep_ms(200);
        }
        // Re-click Save until the process exits: a click posted too early can be dropped.
        for _ in 0..10 {
            w.click(cw - (185.0 * scale) as i32, ch - (28.0 * scale) as i32);
            sleep_ms(1000);
            if !p.running() {
                break;
            }
        }
        assert_eq!(p.wait_exit(10), 0, "Save closes the window");
    };

    // Off -> tick the box -> Save registers `"<exe>" --tray`.
    save_and_close(&mut sb.spawn(&["--settings"]), true);
    assert!(
        bs_win::autostart::is_current(name, exe),
        "registered after Save"
    );
    let json: serde_json::Value = serde_json::from_slice(&sb.file("appsettings.json")).unwrap();
    assert_eq!(json["StartWithWindows"], json!(true));

    // The window shows the registry state: opens ticked, Save without a click keeps it.
    save_and_close(&mut sb.spawn(&["--settings"]), false);
    assert!(bs_win::autostart::is_registered(name));
    // Untick -> Save removes it.
    save_and_close(&mut sb.spawn(&["--settings"]), true);
    assert!(!bs_win::autostart::is_registered(name));
}

/// Position of the "start with Windows" checkbox in the settings window at 820 logical px.
const AUTOSTART_BOX: (f64, f64) = (40.0, 222.0);

// ---------------------------------------------------------------- the URL itself

/// Escapes that change meaning when decoded.
const ESCAPED: &str =
    "https://a.test/login?next=https%3A%2F%2Fb.test%2F%3Fx%3D1%26y%3D2&z=C%23%20100%25#f%2Fg";

fn recording_sandbox() -> Sandbox {
    let sb = Sandbox::new(|_| {});
    sb.use_recorder();
    sb
}

#[test]
fn urls_reach_the_browser_unchanged_by_every_route() {
    let _g = serial();
    let sb = recording_sandbox();

    // Direct launch.
    assert_eq!(sb.spawn(&["--silent", ESCAPED]).wait_exit(15), 0);
    assert_eq!(sb.wait_records(1), [ESCAPED]);

    // Picker.
    sb.clear_records();
    let mut p = sb.spawn(&[ESCAPED]);
    let picker = p.wait_main_window();
    sleep_ms(500);
    picker.enter();
    assert_eq!(p.wait_exit(15), 0);
    assert_eq!(sb.wait_records(1), [ESCAPED]);

    // Forwarded to a resident instance.
    sb.clear_records();
    let _resident = sb.spawn(&["--tray"]);
    sleep_ms(1500);
    assert_eq!(sb.spawn(&["--silent", ESCAPED]).wait_exit(15), 0);
    assert_eq!(sb.wait_records(1), [ESCAPED]);
}

#[test]
fn an_overlong_url_is_reported_and_never_truncated() {
    let _g = serial();
    let sb = recording_sandbox();
    let url = |len: usize| format!("https://a.test/{}", "a".repeat(len - 15));

    let longest = url(bs_core::cli::MAX_URL_LENGTH);
    assert_eq!(sb.spawn(&["--silent", &longest]).wait_exit(15), 0);
    assert_eq!(sb.wait_records(1), [longest]);

    sb.clear_records();
    let mut p = sb.spawn(&["--silent", &url(bs_core::cli::MAX_URL_LENGTH + 1)]);
    let pid = p.pid();
    let dlg = wait_for("error box", 15, || {
        windows_of(pid)
            .into_iter()
            .find(|w| w.visible && w.is_dialog())
    });
    dlg.post(WM_CLOSE, 0, 0);
    assert_eq!(p.wait_exit(10), 1);
    assert!(sb.wait_records(0).is_empty());
}

// ---------------------------------------------------------------- links opened at the same time

/// Starts one `--silent` process per URL (all at once unless `sequential`), then checks that
/// every one succeeded and every URL was opened exactly once.
fn open_links(sb: &Sandbox, tag: &str, n: usize, sequential: bool) {
    sb.clear_records();
    let urls: Vec<String> = (0..n)
        .map(|i| format!("https://a.test/{tag}/{i}"))
        .collect();
    let mut procs = Vec::new();
    for url in &urls {
        let mut p = sb.spawn(&["--silent", url]);
        if sequential {
            assert_eq!(p.wait_exit(30), 0, "{url}");
        }
        procs.push(p);
    }
    for p in &mut procs {
        assert_eq!(p.wait_exit(30), 0, "{tag}");
    }
    assert_opened_once(sb, urls);
}

fn assert_opened_once(sb: &Sandbox, mut urls: Vec<String>) {
    let mut got = sb.wait_records(urls.len());
    if got.len() != urls.len() {
        let records: Vec<_> = std::fs::read_dir(sb.root.join("records"))
            .map(|d| d.flatten().map(|e| e.file_name()).collect())
            .unwrap_or_default();
        eprintln!("records: {records:?}\n{}", sb.log_text());
    }
    got.sort();
    urls.sort();
    assert_eq!(got, urls);
}

#[test]
fn links_opened_at_once_without_a_resident_all_arrive() {
    let _g = serial();
    let sb = recording_sandbox();
    open_links(&sb, "sequential", 4, true);
    for round in 0..8 {
        open_links(&sb, &format!("round{round}"), 4, false);
    }
    open_links(&sb, "burst", 16, false);
}

#[test]
fn links_forwarded_at_once_to_a_resident_all_arrive() {
    let _g = serial();
    let sb = recording_sandbox();
    let mut resident = sb.spawn(&["--tray"]);
    sleep_ms(1500);
    for round in 0..4 {
        open_links(&sb, &format!("resident{round}"), 8, false);
    }
    assert!(resident.running());
}

#[test]
fn a_link_forwarded_while_the_picker_closes_is_not_lost() {
    let _g = serial();
    let sb = recording_sandbox();
    for round in 0..16u64 {
        sb.wait_idle();
        sb.clear_records();
        let mut first = sb.spawn(&["https://a.test/first"]);
        let picker = first.wait_main_window();
        sleep_ms(300);
        let url = format!("https://a.test/closing{round}");
        // Odd rounds open a second picker, which must survive the close of the first one.
        let silent = round % 2 == 0;
        let args: &[&str] = if silent { &["--silent", &url] } else { &[&url] };
        let mut second = sb.spawn(args);
        sleep_ms(round / 2 * 12); // sweep the moment Esc arrives across the forwarding
        picker.esc();
        if !silent {
            // The second picker may belong to the first process, the second one (if it
            // became the primary) or a third one (a link that arrived too late).
            wait_for("second picker", 20, || {
                for w in windows_of_test_exe() {
                    if w.hwnd != picker.hwnd {
                        sleep_ms(300);
                        w.enter();
                        sleep_ms(700);
                    }
                }
                (!sb.records().is_empty()).then_some(())
            });
        }
        assert_eq!(first.wait_exit(20), 0);
        assert_eq!(second.wait_exit(20), 0);
        assert_opened_once(&sb, vec![url]);
    }
}

#[test]
fn links_racing_with_quit_are_not_lost() {
    let _g = serial();
    let sb = recording_sandbox();
    for round in 0..8 {
        sb.wait_idle();
        sb.clear_records();
        let resident = (round % 2 == 0).then(|| {
            let p = sb.spawn(&["--tray"]);
            sleep_ms(1200);
            p
        });
        let urls: Vec<String> = (0..4)
            .map(|i| format!("https://a.test/quit{round}/{i}"))
            .collect();
        let mut procs: Vec<Proc> = urls[..2]
            .iter()
            .map(|u| sb.spawn(&["--silent", u]))
            .collect();
        procs.push(sb.spawn(&["--quit"]));
        procs.extend(urls[2..].iter().map(|u| sb.spawn(&["--silent", u])));
        for p in &mut procs {
            assert_eq!(p.wait_exit(30), 0);
        }
        assert_opened_once(&sb, urls);
        if let Some(mut r) = resident {
            assert_eq!(r.wait_exit(15), 0);
        }
    }
}

// ---------------------------------------------------------------- settings changed meanwhile

#[test]
fn a_launch_does_not_roll_back_browsers_edited_while_the_picker_was_open() {
    let _g = serial();
    let sb = recording_sandbox();
    let browsers =
        || -> serde_json::Value { serde_json::from_slice(&sb.file("browsers.json")).unwrap() };
    let used = browsers()[0]["UseCount"].as_i64().unwrap_or(0);

    let mut p = sb.spawn(&[URL]);
    let picker = p.wait_main_window();
    sleep_ms(500);
    let mut edited = browsers();
    let mut added = edited[0].clone();
    added["Id"] = json!("00000000-0000-0000-0000-000000000009");
    added["Name"] = json!("Added");
    added["IsDefault"] = json!(false);
    added["DisplayOrder"] = json!(2);
    edited.as_array_mut().unwrap().push(added);
    std::fs::write(sb.dir().join("browsers.json"), edited.to_string()).unwrap();

    picker.enter();
    assert_eq!(p.wait_exit(15), 0);
    assert_eq!(sb.wait_records(1), [URL]);
    let after = browsers();
    assert_eq!(after.as_array().unwrap().len(), 2, "{after}");
    assert_eq!(after[0]["UseCount"], json!(used + 1));
    assert_eq!(after[1]["Name"], json!("Added"));
}

// ---------------------------------------------------------------- local files and protocol

#[test]
fn local_html_files_are_opened_as_file_urls() {
    let _g = serial();
    let sb = recording_sandbox();
    for (path, url) in [
        (
            r"C:\tmp\my page #1 100% 日本.html",
            "file:///C:/tmp/my%20page%20%231%20100%25%20%E6%97%A5%E6%9C%AC.html",
        ),
        (r"\\server\share\a.htm", "file://server/share/a.htm"),
    ] {
        sb.clear_records();
        assert_eq!(sb.spawn(&["--silent", path]).wait_exit(15), 0);
        assert_eq!(sb.wait_records(1), [url]);

        sb.clear_records();
        let mut p = sb.spawn(&[path]);
        let picker = p.wait_main_window();
        sleep_ms(500);
        picker.enter();
        assert_eq!(p.wait_exit(15), 0);
        assert_eq!(sb.wait_records(1), [url]);
    }
}

#[test]
fn the_custom_protocol_prefix_is_removed() {
    let _g = serial();
    let sb = recording_sandbox();
    let url = "https://example.com/a?x=%26";
    for arg in [
        format!("browserselector://{url}"),
        format!("BrowserSelector://{url}"),
    ] {
        sb.clear_records();
        assert_eq!(sb.spawn(&["--silent", &arg]).wait_exit(15), 0);
        assert_eq!(sb.wait_records(1), [url]);
    }
    // Web pages can trigger the protocol, so it must not reach local files.
    sb.clear_records();
    for local in [
        r"browserselector://C:\a.html",
        "browserselector://file:///C:/a.html",
    ] {
        assert_eq!(sb.spawn(&["--silent", local]).wait_exit(15), 0);
    }
    assert!(sb.wait_records(0).is_empty());
}
