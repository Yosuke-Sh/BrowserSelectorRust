//! The settings window: one Slint component created on open and dropped on close.
//!
//! The window edits *copies* of the settings (`State`). Nothing touches the files until Save,
//! so Cancel (or closing the window) is a complete undo. Dialogs are overlays inside the same
//! window (see `ui/dialogs`), so there is one native window to create and drop.

mod browsers;
mod forms;
mod rules;
mod transfer;

use crate::ui::{SettingsWindow, Tr, VisualData};
use crate::{app, picker};
use bs_core::i18n::I18n;
use bs_core::model::{AppSettings, Browser, LogSettings, UrlRule, VisualSettings};
use bs_core::settings_edit;
use bs_core::settings_store::SettingsStore;
use bs_win::dwm::{self, Corner};
use slint::{ComponentHandle, Timer};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// Everything the window edits, plus what the callbacks need.
struct State {
    store: SettingsStore,
    i18n: I18n,
    app: AppSettings,
    visual: VisualSettings,
    log: LogSettings,
    browsers: Vec<Browser>,
    rules: Vec<UrlRule>,
    /// Open browser dialog: `None` = adding, `Some(i)` = editing `browsers[i]`.
    editing_browser: Option<Option<usize>>,
    /// Same for the rule dialog.
    editing_rule: Option<Option<usize>>,
    /// File the icon dialog is showing icons of.
    icon_source: String,
    /// Export file shown in the import confirmation, waiting for the answer.
    importing: Option<bs_core::bundle::Bundle>,
}

type Shared = Rc<RefCell<State>>;

/// Runs `f` with the state and the window, if the window still exists.
fn with(
    shared: &Shared,
    ui: &slint::Weak<SettingsWindow>,
    f: impl FnOnce(&mut State, &SettingsWindow),
) {
    if let Some(ui) = ui.upgrade() {
        f(&mut shared.borrow_mut(), &ui);
    }
}

/// Reads a settings file; a broken one gives the defaults (and a log line) like the picker does.
fn load_or_default<T: bs_core::settings_store::SettingsFile>(store: &SettingsStore) -> T {
    store.load().unwrap_or_else(|e| {
        log::warn!("{}: {e}", T::FILE);
        T::default()
    })
}

/// Builds and shows the window. Drop the returned handle to destroy it.
/// `keep_on_top`: the picker (always on top) is open, so stay above it.
pub fn open(
    store: SettingsStore,
    keep_on_top: bool,
) -> Result<SettingsWindow, slint::PlatformError> {
    let app_settings: AppSettings = load_or_default(&store);
    let browsers = store.load_browsers().unwrap_or_else(|e| {
        log::warn!("browsers.json: {e}");
        Vec::new()
    });
    let state = State {
        i18n: I18n::new(&app_settings.language),
        visual: load_or_default(&store),
        log: load_or_default(&store),
        rules: load_or_default(&store),
        app: app_settings,
        browsers,
        store,
        editing_browser: None,
        editing_rule: None,
        icon_source: String::new(),
        importing: None,
    };

    let ui = SettingsWindow::new()?;
    let dark = picker::is_dark(state.app.theme_mode);
    ui.set_dark(dark);
    ui.set_ui_font(picker::ui_font(&state.app.language).into());
    ui.set_keep_on_top(keep_on_top);

    // Localization: the Slint side calls `Tr.t(key)`; the I18n lives in the closure.
    let i18n = I18n::new(&state.app.language);
    ui.global::<Tr>().on_t(move |key| i18n.get(&key).into());

    forms::load(&ui, &state);
    ui.global::<VisualData>()
        .set_can_capture_size(app::picker_size().is_some());
    let shared: Shared = Rc::new(RefCell::new(state));
    browsers::refresh(&ui, &shared.borrow());
    rules::refresh(&ui, &shared.borrow());

    let weak = ui.as_weak();
    browsers::hook(&ui, &shared);
    rules::hook(&ui, &shared);
    forms::hook(&ui, &shared);
    transfer::hook(&ui, &shared);
    crate::update_ui::hook_settings(&ui);

    let (s, w) = (shared.clone(), weak.clone());
    ui.on_save(move || with(&s, &w, |st, ui| st.save(ui)));
    ui.on_cancel(app::request_close_settings);
    ui.window().on_close_requested(|| {
        app::request_close_settings();
        slint::CloseRequestResponse::KeepWindowShown
    });

    ui.show()?;
    style_when_native(weak, dark, 0);
    Ok(ui)
}

/// Brings an already open window to the front.
pub fn bring_to_front(ui: &SettingsWindow) {
    if let Some(hwnd) = picker::native_hwnd(ui.window()) {
        bs_win::window::bring_to_front(hwnd);
    }
}

/// The native window exists only after the event loop has turned (same dance as the picker):
/// poll for the HWND, then give the title bar the right light/dark look.
fn style_when_native(ui: slint::Weak<SettingsWindow>, dark: bool, tries: u32) {
    let delay = Duration::from_millis(if tries == 0 { 0 } else { 5 });
    Timer::single_shot(delay, move || {
        let Some(window) = ui.upgrade() else { return };
        match picker::native_hwnd(window.window()) {
            Some(hwnd) => {
                dwm::apply(
                    hwnd,
                    bs_core::model::BackdropMode::Opaque,
                    dark,
                    Corner::Round,
                );
            }
            None if tries < 200 => style_when_native(ui, dark, tries + 1),
            None => log::warn!("settings window has no native handle"),
        }
    });
}

impl State {
    /// Validates the forms, writes every file, applies the protocol registration, closes.
    /// On failure the message goes to the footer and the window stays open.
    fn save(&mut self, ui: &SettingsWindow) {
        match self.try_save(ui) {
            Ok(restart_needed) => {
                ui.set_error("".into());
                if restart_needed {
                    // Saved already; stay open so the note is seen (no modal box that could end
                    // up behind another window). Cancel / close finishes.
                    let note = self.i18n.get("Settings.RestartRequiredMessage");
                    ui.set_notice(note.into());
                } else {
                    app::request_close_settings();
                }
            }
            Err(message) => ui.set_error(message.into()),
        }
    }

    /// `Ok(true)` when a saved setting only takes effect after a restart.
    fn try_save(&mut self, ui: &SettingsWindow) -> Result<bool, String> {
        let invalid = |i: settings_edit::Invalid| self.i18n.get(i.key()).to_owned();
        let mut app = self.app.clone();
        // The updater writes these while the window is open; do not overwrite them with the
        // copy read at open time.
        if let Ok(disk) = self.store.load::<AppSettings>() {
            app.last_update_check_utc = disk.last_update_check_utc;
            app.skipped_update_version = disk.skipped_update_version;
        }
        let mut visual = self.visual.clone();
        let mut log = self.log.clone();
        forms::read(ui, &mut app, &mut visual, &mut log).map_err(invalid)?;
        let failed =
            |e: &dyn std::fmt::Display| self.i18n.format("Settings.Error.SaveFailed", &[e]);

        settings_edit::renumber(&mut self.browsers);
        if let Ok(on_disk) = self.store.load_browsers() {
            settings_edit::carry_usage(&mut self.browsers, &on_disk);
        }
        let store = &self.store;
        store.save(&self.browsers).map_err(|e| failed(&e))?;
        store.save(&self.rules).map_err(|e| failed(&e))?;
        store.save(&app).map_err(|e| failed(&e))?;
        store.save(&visual).map_err(|e| failed(&e))?;
        store.save(&log).map_err(|e| failed(&e))?;
        log::info!("settings saved");

        apply_protocol(&self.app, &app).map_err(|e| failed(&e))?;
        crate::integration::set_autostart(app.start_with_windows).map_err(|e| failed(&e))?;
        let restart = app.always_resident_in_tray != self.app.always_resident_in_tray
            || app.language != self.app.language;
        (self.app, self.visual, self.log) = (app, visual, log);
        Ok(restart)
    }
}

/// Registers (or removes) `<name>://` for this exe in HKCU according to the saved settings.
fn apply_protocol(old: &AppSettings, new: &AppSettings) -> std::io::Result<()> {
    let exe = std::env::current_exe()?.to_string_lossy().into_owned();
    // A previous name is removed only if it is ours (its command runs this exe).
    let is_ours = |name: &str| {
        bs_win::protocol::command(name)
            .is_some_and(|c| c.to_lowercase().contains(&exe.to_lowercase()))
    };
    if old.register_protocol
        && (!new.register_protocol || old.custom_protocol != new.custom_protocol)
        && is_ours(&old.custom_protocol)
    {
        bs_win::protocol::unregister(&old.custom_protocol)?;
    }
    if new.register_protocol {
        bs_win::protocol::register(&new.custom_protocol, "URL:BrowserSelector Protocol", &exe)?;
    }
    Ok(())
}

/// Opens the log folder in Explorer (created if it does not exist yet).
fn open_log_folder(dir: &Path) {
    let logs = dir.join("logs");
    let _ = std::fs::create_dir_all(&logs);
    if let Err(e) = bs_win::shell::open(&logs.to_string_lossy()) {
        log::warn!("could not open the log folder: {e}");
    }
}

// Callback adapters: each runs the handler with the state and the window (if still alive).
// One per arity, because Slint callbacks take their arguments separately.

fn bind0(
    shared: &Shared,
    ui: &slint::Weak<SettingsWindow>,
    f: impl Fn(&mut State, &SettingsWindow) + 'static,
) -> impl Fn() + 'static {
    let (s, w) = (shared.clone(), ui.clone());
    move || with(&s, &w, |st, ui| f(st, ui))
}

fn bind1<A>(
    shared: &Shared,
    ui: &slint::Weak<SettingsWindow>,
    f: impl Fn(&mut State, &SettingsWindow, A) + 'static,
) -> impl Fn(A) + 'static {
    let (s, w) = (shared.clone(), ui.clone());
    move |a| with(&s, &w, |st, ui| f(st, ui, a))
}

fn bind2<A, B>(
    shared: &Shared,
    ui: &slint::Weak<SettingsWindow>,
    f: impl Fn(&mut State, &SettingsWindow, A, B) + 'static,
) -> impl Fn(A, B) + 'static {
    let (s, w) = (shared.clone(), ui.clone());
    move |a, b| with(&s, &w, |st, ui| f(st, ui, a, b))
}

/// Native file picker over the settings window. Must not be called with the state borrowed:
/// the dialog runs its own message loop.
fn pick_file(ui: &SettingsWindow, title: &str, filters: &[(&str, &str)]) -> Option<String> {
    let owner = picker::native_hwnd(ui.window()).unwrap_or(0);
    bs_win::file_dialog::open_file(owner, title, filters).map(|p| p.to_string_lossy().into_owned())
}
