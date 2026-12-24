//! The picker window: view-model wiring for `ui/picker.slint`, plus the testable logic
//! (key handling, countdown) as plain functions.

use crate::{app, update_ui};
use bs_core::appearance::{self, Appearance};
use bs_core::i18n::I18n;
use bs_core::layout::{Direction, TILE_MARGIN_TOTAL, calculate_columns, move_index};
use bs_core::model::{
    AppSettings, BackdropMode, Browser, Color, ThemeMode, TileElevationStyle, VisualSettings,
};
use bs_core::settings_store::SettingsStore;
use bs_win::dwm::{self, Corner};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::platform::Key;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;
use uuid::Uuid;

use crate::ui::{BrowserItem, Look, Picker, Theme};

/// Hotkey labels by position: 1-9, then A-Z (same order as the WPF app).
const BADGES: &str = "123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

// ---------------------------------------------------------------- pure logic

/// Label shown on a tile: the browser's own hotkey, else the positional badge.
pub fn hotkey_label(index: usize, custom: &str) -> String {
    let custom = custom.trim();
    if custom.is_empty() {
        BADGES
            .chars()
            .nth(index)
            .map(String::from)
            .unwrap_or_default()
    } else {
        custom.to_uppercase()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyAction {
    Close,
    Launch {
        slot: usize,
        keep_open: bool,
    },
    Move(Direction),
    /// Ctrl+, opens the settings window.
    Settings,
    Ignore,
}

/// Maps a Slint key event to an action. `focused` is the tile index, `hotkeys` the custom
/// hotkey of each tile (may be empty strings).
pub fn key_action(
    text: &str,
    ctrl: bool,
    shift: bool,
    focused: usize,
    hotkeys: &[&str],
) -> KeyAction {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return KeyAction::Ignore;
    };
    let is = |k: Key| c == char::from(k);
    if is(Key::Escape) {
        KeyAction::Close
    } else if is(Key::LeftArrow) || is(Key::Backtab) || (is(Key::Tab) && shift) {
        KeyAction::Move(Direction::Left)
    } else if is(Key::RightArrow) || is(Key::Tab) {
        KeyAction::Move(Direction::Right)
    } else if is(Key::UpArrow) {
        KeyAction::Move(Direction::Up)
    } else if is(Key::DownArrow) {
        KeyAction::Move(Direction::Down)
    } else if is(Key::Return) || c == ' ' {
        KeyAction::Launch {
            slot: focused,
            keep_open: ctrl,
        }
    } else if ctrl && c == ',' {
        KeyAction::Settings
    } else if !ctrl {
        hotkey_slot(c, hotkeys).map_or(KeyAction::Ignore, |slot| KeyAction::Launch {
            slot,
            keep_open: false,
        })
    } else {
        KeyAction::Ignore
    }
}

/// Tile for a pressed character: a custom hotkey wins, else the positional badge.
fn hotkey_slot(c: char, hotkeys: &[&str]) -> Option<usize> {
    let c = c.to_ascii_uppercase();
    hotkeys
        .iter()
        .position(|h| h.trim().to_uppercase() == c.to_string())
        .or_else(|| BADGES.find(c).filter(|&i| i < hotkeys.len()))
}

/// Seconds-based auto-launch state (port of `CountdownController`, minus the tray parts).
#[derive(Debug, PartialEq, Eq)]
pub struct Countdown {
    remaining: u32,
    running: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Tick {
    Idle,
    Remaining(u32),
    Elapsed,
}

impl Countdown {
    /// 0 seconds means disabled.
    pub fn start(seconds: u32) -> Self {
        Self {
            remaining: seconds,
            running: seconds > 0,
        }
    }

    pub fn remaining(&self) -> u32 {
        self.remaining
    }

    /// Stops the countdown; true if it was running.
    pub fn pause(&mut self) -> bool {
        std::mem::replace(&mut self.running, false)
    }

    pub fn tick(&mut self) -> Tick {
        if !self.running {
            return Tick::Idle;
        }
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining == 0 {
            self.running = false;
            Tick::Elapsed
        } else {
            Tick::Remaining(self.remaining)
        }
    }
}

// ---------------------------------------------------------------- window

/// Everything the picker needs, gathered by `app` at startup.
pub struct Config {
    pub store: SettingsStore,
    pub browsers: Vec<Browser>,
    pub i18n: I18n,
    pub app: AppSettings,
    pub visual: VisualSettings,
    pub url: String,
    pub focus: Option<Uuid>,
    pub delay: u32,
    pub debug_mem: bool,
}

/// State behind the callbacks. Lives as long as the window (the closures hold `Rc`s).
struct Session {
    ui: slint::Weak<Picker>,
    store: SettingsStore,
    i18n: I18n,
    /// All browsers; `visible` indexes the enabled ones in tile order.
    browsers: Vec<Browser>,
    visible: Vec<usize>,
    columns: usize,
    close_after_launch: bool,
    countdown: RefCell<Countdown>,
    timer: Timer,
}

impl Session {
    /// Any user interaction stops the countdown and hides the badge.
    fn on_activity(&self) {
        if self.countdown.borrow_mut().pause() {
            log::info!("countdown cancelled by user input");
            self.timer.stop();
            if let Some(ui) = self.ui.upgrade() {
                ui.set_countdown(0);
            }
        }
    }

    fn on_tick(&self) {
        let tick = self.countdown.borrow_mut().tick();
        let Some(ui) = self.ui.upgrade() else { return };
        match tick {
            Tick::Idle => {}
            Tick::Remaining(n) => ui.set_countdown(n as i32),
            Tick::Elapsed => {
                self.timer.stop();
                ui.set_countdown(0);
                log::info!("countdown elapsed; launching the default browser");
                let slot = self
                    .visible
                    .iter()
                    .position(|&i| self.browsers[i].is_default)
                    .unwrap_or(0);
                self.launch(slot, false);
            }
        }
    }

    fn on_key(&self, text: &str, ctrl: bool, shift: bool) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        let focused = ui.get_focused_index().max(0) as usize;
        let hotkeys: Vec<&str> = self
            .visible
            .iter()
            .map(|&i| self.browsers[i].hotkey.as_str())
            .collect();
        match key_action(text, ctrl, shift, focused, &hotkeys) {
            KeyAction::Close => app::request_close(),
            KeyAction::Launch { slot, keep_open } => self.launch(slot, keep_open),
            KeyAction::Move(dir) => {
                if let Some(i) = move_index(focused, self.visible.len(), self.columns, dir) {
                    ui.set_focused_index(i as i32);
                }
            }
            KeyAction::Settings => app::open_settings(),
            KeyAction::Ignore => return false,
        }
        true
    }

    /// Launches the browser on tile `slot` with the URL currently in the box.
    fn launch(&self, slot: usize, keep_open: bool) {
        let (Some(ui), Some(&index)) = (self.ui.upgrade(), self.visible.get(slot)) else {
            return;
        };
        let url = bs_core::url::add_protocol_if_needed(ui.get_url().trim());
        if url.is_empty() {
            return; // nothing to open (same as the WPF CanLaunch check)
        }
        if !bs_core::url::is_valid(&url) {
            ui.set_error_text(self.i18n.get("MessageBox.InputError").into());
            return;
        }
        let result = app::launch_browser(&self.store, &self.browsers[index], &url, &self.i18n);
        match result {
            Ok(()) if self.close_after_launch && !keep_open => app::request_close(),
            Ok(()) => ui.set_error_text("".into()),
            Err(e) => {
                self.on_activity();
                ui.set_error_text(self.i18n.format("Log.BrowserLaunchError", &[&e]).into());
            }
        }
    }
}

fn to_image(icon: bs_win::icon::Rgba) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &icon.pixels,
        icon.width,
        icon.height,
    ))
}

/// Icon number `index` of an exe/dll/ico as an image (empty image if it cannot be read).
pub fn load_icon(file: &str, index: i32) -> Image {
    bs_win::icon::extract(file, index)
        .map(to_image)
        .unwrap_or_default()
}

pub fn slint_color(c: Color) -> slint::Color {
    slint::Color::from_argb_u8(c.a, c.r, c.g, c.b)
}

/// Pushes the resolved colors and shapes into the `Look` global.
fn set_look(look: &Look<'_>, a: &Appearance, v: &VisualSettings) {
    let (gs, ge, dir) = a.gradient.unwrap_or((a.bg, a.bg, Default::default()));
    look.set_bg_custom(a.bg_custom);
    look.set_gradient(a.gradient.is_some());
    look.set_bg(slint_color(a.bg));
    look.set_grad_start(slint_color(gs));
    look.set_grad_end(slint_color(ge));
    look.set_grad_angle(appearance::gradient_angle(dir));
    look.set_tile_bg(slint_color(a.tile_bg));
    look.set_tile_hover(slint_color(a.tile_hover));
    look.set_tile_fg(slint_color(a.tile_fg));
    look.set_tile_dim(slint_color(a.tile_dim));
    look.set_focus(slint_color(a.focus));
    look.set_message(slint_color(a.message));
    look.set_shadow(slint_color(a.shadow));
    look.set_bevel_light(slint_color(a.bevel_light));
    look.set_bevel_dark(slint_color(a.bevel_dark));
    let max_radius = v.browser_button_width.min(v.browser_button_height) / 2.0;
    look.set_tile_radius(v.browser_button_corner_radius.clamp(0.0, max_radius) as f32);
    look.set_focus_thickness(v.focus_thickness.clamp(1.0, 8.0) as f32);
    look.set_elevation(match a.elevation {
        TileElevationStyle::None => 0,
        TileElevationStyle::Shadow => 1,
        TileElevationStyle::Bevel => 2,
        TileElevationStyle::Outline => 3,
    });
}

fn tile_for(index: usize, browser: &Browser) -> BrowserItem {
    let icon_file = if browser.icon_path.trim().is_empty() {
        &browser.executable_path
    } else {
        &browser.icon_path
    };
    BrowserItem {
        name: browser.name.as_str().into(),
        icon: load_icon(icon_file, browser.icon_index),
        initial: browser
            .name
            .chars()
            .next()
            .map_or_else(|| "?".into(), |c| c.to_uppercase().to_string().into()),
        hotkey: hotkey_label(index, &browser.hotkey).into(),
        is_default: browser.is_default,
    }
}

pub fn is_dark(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => bs_win::theme::system_is_dark(),
    }
}

/// On a Japanese Windows the fallback for Han text is a Japanese font, which lacks many
/// Simplified Chinese characters (they come out blank). "" is the system font.
pub fn ui_font(language: &str) -> &'static str {
    if language.starts_with("zh") {
        "Microsoft YaHei UI"
    } else {
        ""
    }
}

pub fn native_hwnd(window: &slint::Window) -> Option<isize> {
    match window.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Backdrop {
    mode: BackdropMode,
    dark: bool,
    corner: Corner,
    frameless: bool,
    opacity: f64,
    debug_mem: bool,
}

/// The native window only exists once the event loop has turned, and DWM needs its HWND.
/// So: poll from a 0 ms timer (retry every 5 ms). Doubles as the "picker shown" marker.
fn finish_show(ui: slint::Weak<Picker>, b: Backdrop, tries: u32) {
    let delay = Duration::from_millis(if tries == 0 { 0 } else { 5 });
    Timer::single_shot(delay, move || {
        let Some(picker) = ui.upgrade() else { return };
        match native_hwnd(picker.window()) {
            Some(hwnd) => {
                if b.frameless {
                    bs_win::window::remove_caption_buttons(hwnd);
                } else {
                    bs_win::window::disable_maximize(hwnd);
                }
                bs_win::window::set_opacity(hwnd, b.opacity);
                if dwm::apply(hwnd, b.mode, b.dark, b.corner) {
                    picker.set_backdrop_active(true);
                }
                let age = bs_win::memory::ms_since_process_start().unwrap_or_default();
                log::info!("picker shown at {age:.0} ms after process start ({tries} retries)");
                app::log_mem(b.debug_mem, "picker shown");
            }
            None if tries < 200 => finish_show(ui, b, tries + 1),
            None => log::warn!("no native window handle; backdrop not applied"),
        }
    });
}

/// Builds and shows the window. The caller owns the returned handle: dropping it destroys the
/// window (and with it the icons, the session and its timers). Closing is requested through
/// `app::request_close`, never done here, because a component must not be dropped from inside
/// its own callback.
pub fn open(cfg: Config) -> Result<Picker, slint::PlatformError> {
    let Config {
        store,
        browsers,
        i18n,
        app: app_settings,
        visual,
        url,
        focus,
        delay,
        debug_mem,
    } = cfg;

    let visible: Vec<usize> = (0..browsers.len())
        .filter(|&i| browsers[i].is_enabled)
        .collect();
    let items: Vec<BrowserItem> = visible
        .iter()
        .enumerate()
        .map(|(slot, &i)| tile_for(slot, &browsers[i]))
        .collect();

    // Sizes are in logical px (DIPs), like WPF.
    let (width, height) = (
        visual.initial_window_width.max(320.0),
        visual.initial_window_height.max(200.0),
    );
    let tile_w = visual.browser_button_width.max(60.0);
    let tile_h = visual.browser_button_height.max(40.0);
    let columns = calculate_columns(width - 40.0, tile_w + TILE_MARGIN_TOTAL, items.len());
    let dark = is_dark(app_settings.theme_mode);

    let ui = Picker::new()?;
    let frameless = !app_settings.show_title_bar;
    ui.set_on_top(app_settings.always_on_top);
    ui.set_frameless(frameless); // before show(): the window is created with these decorations
    ui.global::<Theme>().set_dark(dark);
    ui.set_ui_font(ui_font(&app_settings.language).into());
    ui.set_initial_width(width as f32);
    ui.set_initial_height(height as f32);
    ui.set_tile_width(tile_w as f32);
    ui.set_tile_height(tile_h as f32);
    ui.set_icon_size(appearance::icon_px(
        visual.browser_icon_size,
        visual.icon_scale,
        visual.show_browser_name,
        tile_h,
    ) as f32);
    ui.set_show_logo(visual.show_logo);
    set_look(
        &ui.global::<Look>(),
        &appearance::resolve(&visual, dark),
        &visual,
    );
    ui.set_show_url_input(visual.show_url_input);
    ui.set_show_browser_name(visual.show_browser_name);
    ui.set_show_focus(visual.show_focus_indicator);
    ui.set_columns(columns as i32);
    ui.set_title_text(
        i18n.get(if url.is_empty() {
            "MainWindow.TitleMessage"
        } else {
            "MainWindow.SelectBrowser"
        })
        .into(),
    );
    ui.set_url_placeholder(i18n.get("MainWindow.UrlPrompt").into());
    ui.set_default_label(i18n.get("MainWindow.DefaultBrowserBadge").into());
    ui.set_url(url.as_str().into());
    ui.set_browsers(Rc::new(VecModel::from(items)).into());
    let focused = focus
        .and_then(|id| visible.iter().position(|&i| browsers[i].id == id))
        .or_else(|| visible.iter().position(|&i| browsers[i].is_default))
        .unwrap_or(0);
    ui.set_focused_index(focused as i32);

    // Center on the monitor under the cursor (physical pixels, so scale the logical size).
    if let Some(m) = bs_win::monitor::under_cursor() {
        let (x, y) = bs_win::monitor::centered_position(
            m.work_area,
            (width * m.scale).round() as i32,
            (height * m.scale).round() as i32,
        );
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }

    let countdown = Countdown::start(if url.is_empty() { 0 } else { delay });
    ui.set_countdown(countdown.remaining() as i32);
    let counting = countdown.remaining() > 0;
    let session = Rc::new(Session {
        ui: ui.as_weak(),
        store,
        i18n,
        browsers,
        visible,
        columns,
        close_after_launch: app_settings.close_after_url_rule_match,
        countdown: RefCell::new(countdown),
        timer: Timer::default(),
    });

    if counting {
        let weak = Rc::downgrade(&session);
        session
            .timer
            .start(TimerMode::Repeated, Duration::from_secs(1), move || {
                if let Some(s) = Weak::upgrade(&weak) {
                    s.on_tick();
                }
            });
    }

    let s = session.clone();
    ui.on_launch(move |slot, keep_open| s.launch(slot.max(0) as usize, keep_open));
    let s = session.clone();
    ui.on_key(move |text, ctrl, shift| s.on_key(&text, ctrl, shift));
    let s = session.clone();
    ui.on_activity(move || s.on_activity());
    ui.on_open_settings(app::open_settings);
    ui.on_update_apply(update_ui::apply);
    ui.on_update_skip(update_ui::skip);
    ui.on_update_later(update_ui::later);

    let mode = if app_settings.enable_glass_effect {
        app_settings.backdrop_mode
    } else {
        BackdropMode::Opaque
    };
    let weak = ui.as_weak();
    ui.on_drag_window(move || {
        if let Some(hwnd) = weak.upgrade().and_then(|ui| native_hwnd(ui.window())) {
            bs_win::window::start_drag(hwnd);
        }
    });
    ui.window().on_close_requested(|| {
        app::request_close();
        slint::CloseRequestResponse::KeepWindowShown
    });
    ui.show()?;
    finish_show(
        ui.as_weak(),
        Backdrop {
            mode,
            dark,
            corner: dwm::corner_for_radius(app_settings.window_corner_radius),
            frameless,
            opacity: app_settings.window_opacity,
            debug_mem,
        },
        0,
    );
    Ok(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(text: &str, ctrl: bool, shift: bool) -> KeyAction {
        key_action(text, ctrl, shift, 2, &["", "", "", ""])
    }

    fn special(k: Key) -> String {
        char::from(k).to_string()
    }

    #[test]
    fn navigation_keys() {
        assert_eq!(press(&special(Key::Escape), false, false), KeyAction::Close);
        assert_eq!(
            press(&special(Key::UpArrow), false, false),
            KeyAction::Move(Direction::Up)
        );
        assert_eq!(
            press(&special(Key::Tab), false, false),
            KeyAction::Move(Direction::Right)
        );
        assert_eq!(
            press(&special(Key::Tab), false, true),
            KeyAction::Move(Direction::Left)
        );
        assert_eq!(
            press(&special(Key::Backtab), false, true),
            KeyAction::Move(Direction::Left)
        );
    }

    #[test]
    fn enter_and_space_launch_the_focused_tile() {
        let expect = |keep_open| KeyAction::Launch { slot: 2, keep_open };
        assert_eq!(press(&special(Key::Return), false, false), expect(false));
        assert_eq!(press(" ", false, false), expect(false));
        assert_eq!(press(&special(Key::Return), true, false), expect(true));
    }

    #[test]
    fn hotkeys_use_badges_and_custom_keys() {
        assert_eq!(
            press("2", false, false),
            KeyAction::Launch {
                slot: 1,
                keep_open: false
            }
        );
        assert_eq!(
            press("4", false, false),
            KeyAction::Launch {
                slot: 3,
                keep_open: false
            }
        );
        assert_eq!(press("5", false, false), KeyAction::Ignore); // only 4 tiles
        assert_eq!(press("2", true, false), KeyAction::Ignore);
        let custom = key_action("c", false, false, 0, &["", "c", ""]);
        assert_eq!(
            custom,
            KeyAction::Launch {
                slot: 1,
                keep_open: false
            }
        );
    }

    #[test]
    fn settings_shortcut_and_junk() {
        assert_eq!(press(",", true, false), KeyAction::Settings);
        assert_eq!(press("", false, false), KeyAction::Ignore);
        assert_eq!(press("ab", false, false), KeyAction::Ignore);
    }

    #[test]
    fn theme_slint_repeats_the_rust_palette() {
        let slint = include_str!("../ui/theme.slint").to_lowercase();
        for p in [appearance::LIGHT, appearance::DARK] {
            for c in [p.window, p.text, p.border, p.accent] {
                let hex = c.to_hex().to_lowercase();
                assert!(slint.contains(&hex), "{hex} missing from theme.slint");
            }
        }
    }

    #[test]
    fn labels() {
        assert_eq!(hotkey_label(0, ""), "1");
        assert_eq!(hotkey_label(9, ""), "A");
        assert_eq!(hotkey_label(40, ""), "");
        assert_eq!(hotkey_label(0, " x "), "X");
    }

    #[test]
    fn countdown_runs_down_and_pauses() {
        let mut c = Countdown::start(2);
        assert_eq!(c.tick(), Tick::Remaining(1));
        assert_eq!(c.tick(), Tick::Elapsed);
        assert_eq!(c.tick(), Tick::Idle);

        let mut c = Countdown::start(5);
        assert!(c.pause());
        assert!(!c.pause());
        assert_eq!(c.tick(), Tick::Idle);

        assert_eq!(Countdown::start(0).tick(), Tick::Idle);
    }
}
