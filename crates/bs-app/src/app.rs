//! Startup flow (port of `App.xaml.cs`): CLI -> single instance -> settings -> rules -> direct
//! launch or picker, and the resident lifecycle (tray, picker opened and dropped per request).

use crate::integration;
use crate::picker;
use crate::ui::{Picker, SettingsWindow, Tray};
use crate::{ipc, logging, settings, time, tray, update_ui};
use bs_core::cli::{self, Options};
use bs_core::i18n::I18n;
use bs_core::model::{AppSettings, Browser, LogSettings, UrlRule, VisualSettings};
use bs_core::settings_store::SettingsStore;
use bs_core::{rules, url};
use bs_win::message_box;
use bs_win::single_instance::{self, Instance, Primary};
use slint::ComponentHandle;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

const APP_NAME: &str = "BrowserSelector";
const DEBUG_MEM_FLAG: &str = "--debug-mem";
/// How long a second process keeps trying to hand its command line over.
const SEND_LIMIT: Duration = Duration::from_secs(10);

/// Command lines from later instances that have not been handled yet.
static INBOX: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
/// Set once the event loop is told to quit: from then on messages stay in `INBOX`.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// What to do after the command line and settings are known.
#[derive(Debug, PartialEq, Eq)]
pub enum Startup {
    Help,
    Version,
    /// Open the settings window (`--settings`).
    Settings,
    /// Nothing to do (e.g. `--silent` without a URL).
    Nothing,
    /// Launch this browser with the URL and exit, without any window.
    Direct(Uuid),
    /// Show the picker; `focus` is the preselected tile, `delay` the auto-launch seconds (0 = off).
    Picker {
        focus: Option<Uuid>,
        delay: u32,
    },
}

/// Pure decision, in the order of the WPF startup: help, version, `--settings`, `--silent`, URL rule,
/// `-b`, otherwise the picker.
///
/// WPF quirks kept: `--auto-launch` only sets the delay to 0 (so it disables the countdown);
/// `-d` overrides `DefaultDelay`. Differences: `-b` with a URL launches directly (WPF only
/// preselected it), and a rule match with `CloseAfterUrlRuleMatch` off preselects the tile
/// instead of launching and keeping the window.
pub fn decide(
    opts: &Options,
    app: &AppSettings,
    rules: &[UrlRule],
    browsers: &[Browser],
) -> Startup {
    if opts.show_help {
        return Startup::Help;
    }
    if opts.show_version {
        return Startup::Version;
    }
    if opts.settings {
        return Startup::Settings;
    }
    let url = opts.url.as_deref().filter(|u| !u.trim().is_empty());
    let mut enabled = browsers.iter().filter(|b| b.is_enabled);

    // `--tray` without a URL: just sit in the tray.
    if opts.tray && url.is_none() {
        return Startup::Nothing;
    }

    if opts.silent {
        let default = browsers.iter().find(|b| b.is_enabled && b.is_default);
        return match (url, default.or(enabled.next())) {
            (Some(_), Some(b)) => Startup::Direct(b.id),
            _ => Startup::Nothing,
        };
    }

    let matched = url
        .and_then(|u| rules::find_matching_browser(u, rules, browsers))
        .map(|b| b.id);
    if let Some(id) = matched.filter(|_| app.close_after_url_rule_match) {
        return Startup::Direct(id);
    }

    let requested = opts
        .browser_id
        .filter(|id| browsers.iter().any(|b| b.id == *id));
    if let (Some(id), Some(_)) = (requested, url) {
        return Startup::Direct(id);
    }

    let delay = match url {
        Some(_) => opts.delay.unwrap_or(app.default_delay.max(0) as u32),
        None => 0,
    };
    Startup::Picker {
        focus: requested.or(matched),
        delay,
    }
}

/// `%APPDATA%` (falls back to the temp dir so a broken environment still starts).
fn appdata() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// Logs the process memory when `--debug-mem` is on.
pub fn log_mem(enabled: bool, label: &str) {
    if enabled {
        let m = bs_win::memory::current();
        log::info!(
            "[mem] {label}: private={:.1} MB working_set={:.1} MB",
            m.private_bytes as f64 / 1_048_576.0,
            m.working_set_bytes as f64 / 1_048_576.0
        );
    }
}

/// Launches `b` and records the usage (`UseCount`, `LastUsed`) in browsers.json.
/// A failed save is only logged: the browser did start.
pub fn launch_browser(
    store: &SettingsStore,
    b: &Browser,
    url: &str,
    i18n: &I18n,
) -> io::Result<()> {
    let length = url.encode_utf16().count();
    if length > cli::MAX_URL_LENGTH {
        let text = i18n.format("Error.UrlTooLong", &[&length, &cli::MAX_URL_LENGTH]);
        return Err(io::Error::new(io::ErrorKind::InvalidInput, text));
    }
    let shown = url::for_log(url);
    log::info!("launching {} ({}) with {shown}", b.name, b.executable_path);
    bs_win::launch::launch(&b.executable_path, &b.arguments, url)?;
    record_use(store, b.id);
    Ok(())
}

/// Counts a launch on the file as it is now, not as it was when the picker opened, so that
/// changes saved meanwhile survive. Nothing is written if the browser is not in it.
fn record_use(store: &SettingsStore, id: Uuid) {
    let mut browsers = match store.load_browsers() {
        Ok(list) => list,
        Err(e) => return log::warn!("usage not recorded; browsers.json: {e}"),
    };
    let Some(b) = browsers.iter_mut().find(|b| b.id == id) else {
        return log::warn!("usage not recorded; browser {id} is not in browsers.json");
    };
    b.use_count += 1;
    b.last_used = time::utc_now().iso8601();
    if let Err(e) = store.save(&browsers) {
        log::warn!("could not save browsers.json: {e}");
    }
}

/// Loads browsers.json; detects (and saves) browsers when the file is missing or empty.
/// A damaged file is never overwritten.
fn load_or_detect_browsers(store: &SettingsStore) -> Vec<Browser> {
    match store.load_browsers() {
        Ok(list) if !list.is_empty() => list,
        Ok(_) => {
            let detected = bs_win::registry::detect_browsers();
            log::info!("detected {} browsers", detected.len());
            if !detected.is_empty()
                && let Err(e) = store.save(&detected)
            {
                log::warn!("could not save detected browsers: {e}");
            }
            detected
        }
        Err(e) => {
            log::warn!("browsers.json is unreadable ({e}); using detected browsers unsaved");
            bs_win::registry::detect_browsers()
        }
    }
}

/// Settings as they are on disk right now. Re-read for every launch request, so edits made
/// while the process is resident apply without a restart.
struct Loaded {
    app: AppSettings,
    rules: Vec<UrlRule>,
    browsers: Vec<Browser>,
    visual: VisualSettings,
    i18n: I18n,
}

fn load_all(store: &SettingsStore) -> Loaded {
    let app = store.load::<AppSettings>().unwrap_or_else(|e| {
        log::warn!("appsettings.json: {e}");
        AppSettings::default()
    });
    Loaded {
        rules: store.load().unwrap_or_else(|e| {
            log::warn!("urlrules.json: {e}");
            Vec::new()
        }),
        browsers: load_or_detect_browsers(store),
        visual: store.load().unwrap_or_else(|e| {
            log::warn!("visualsettings.json: {e}");
            VisualSettings::default()
        }),
        i18n: I18n::new(&app.language),
        app,
    }
}

/// The running process: what is on screen and whether it stays alive without a picker.
/// Lives on the UI thread only (see `with_app`).
struct App {
    dir: PathBuf,
    debug_mem: bool,
    /// `AlwaysResidentInTray` at startup.
    resident: bool,
    picker: RefCell<Option<Picker>>,
    settings: RefCell<Option<SettingsWindow>>,
    tray: RefCell<Option<Tray>>,
    /// Counts pickers, so that a close request cannot hit the picker that replaced its target.
    generation: Cell<u32>,
}

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

/// Runs `f` with the app if this is the UI thread and it is set up.
fn with_app(f: impl FnOnce(&App)) {
    if let Some(app) = APP.with(|a| a.get().cloned()) {
        f(&app);
    }
}

/// Ends the event loop; whatever is still in the inbox is handed to a new process.
pub fn quit() {
    QUITTING.store(true, Ordering::Release);
    let _ = slint::quit_event_loop();
}

fn inbox() -> MutexGuard<'static, VecDeque<String>> {
    INBOX.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs on the pipe thread: queue first, then wake the UI thread.
fn on_message(message: String) {
    inbox().push_back(message);
    // Fails before the event loop exists; `run` drains the queue when it starts it.
    let _ = slint::invoke_from_event_loop(handle_inbox);
}

fn handle_inbox() {
    with_app(|app| {
        while !QUITTING.load(Ordering::Acquire) {
            // A separate statement: the lock must not be held while handling the message.
            let next = inbox().pop_front();
            let Some(message) = next else { break };
            let opts = cli::parse(ipc::decode(&message));
            if opts.quit {
                quit();
            } else {
                app.launch(opts);
            }
        }
    });
}

/// Gives up the instance slot, restarts after an applied update, and opens the links that
/// arrived too late to be handled here, each in a new process.
fn release(primary: Option<Primary>, instance: &str) {
    drop(primary); // stops and joins the pipe thread: nothing is queued after this
    let restarted = update_ui::restart_if_requested();
    let late: Vec<Vec<String>> = inbox()
        .drain(..)
        .map(|m| ipc::decode(&m))
        .filter(|args| {
            let opts = cli::parse(args);
            !opts.quit && opts.url.is_some()
        })
        .collect();
    if late.is_empty() {
        return;
    }
    // The updated exe must get the slot first, or it would not end up resident.
    let start = Instant::now();
    while restarted && !single_instance::is_taken(instance) && start.elapsed() < SEND_LIMIT {
        std::thread::sleep(Duration::from_millis(20));
    }
    for args in late {
        let spawned = std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).args(args).spawn());
        if let Err(e) = spawned {
            log::error!("could not reopen a late link: {e}");
        }
    }
}

/// Asks the UI thread to close (drop) the picker. Safe to call from the picker's own callbacks.
pub fn request_close() {
    let mut generation = 0;
    with_app(|app| generation = app.generation.get());
    let _ = slint::invoke_from_event_loop(move || {
        with_app(|app| {
            if app.generation.get() == generation {
                app.close_picker();
            }
        });
    });
}

/// Opens the settings window, or brings the open one to the front.
pub fn open_settings() {
    // Deferred: this is called from callbacks of the picker / tray menu.
    let _ = slint::invoke_from_event_loop(|| with_app(App::open_settings));
}

/// Asks the UI thread to close (drop) the settings window.
pub fn request_close_settings() {
    let _ = slint::invoke_from_event_loop(|| with_app(App::close_settings));
}

/// Logical size of the open picker (for "use the current size" in the settings window).
pub fn picker_size() -> Option<(f64, f64)> {
    let mut size = None;
    with_app(|app| {
        size = app.picker.borrow().as_ref().map(|p| {
            let w = p.window();
            let logical = w.size().to_logical(w.scale_factor());
            (f64::from(logical.width), f64::from(logical.height))
        });
    });
    size
}

/// Settings directory (None before the app is set up).
pub fn data_dir() -> Option<PathBuf> {
    let mut dir = None;
    with_app(|app| dir = Some(app.dir.clone()));
    dir
}

/// Runs `f` with the open picker and settings window (either may be absent).
pub fn with_windows(f: impl FnOnce(Option<&Picker>, Option<&SettingsWindow>)) {
    with_app(|app| f(app.picker.borrow().as_ref(), app.settings.borrow().as_ref()));
}

/// Arguments for the process that replaces this one after an update: back into the tray when
/// resident, otherwise the same command line (the picker comes back with its URL).
pub fn restart_args() -> Vec<OsString> {
    let mut args = Vec::new();
    with_app(|app| {
        args = if app.resident {
            vec!["--tray".into()]
        } else {
            std::env::args_os().skip(1).collect()
        };
    });
    args
}

/// Tray "open": the picker without a URL.
pub fn open_from_tray() {
    with_app(|app| {
        app.launch(cli::parse(std::iter::empty::<OsString>()));
    });
}

impl App {
    fn store(&self) -> SettingsStore {
        SettingsStore::new(&self.dir)
    }

    /// One launch request: the first command line and every forwarded one take this path.
    /// Returns false if something failed (already reported to the user).
    fn launch(&self, mut opts: Options) -> bool {
        let loaded = load_all(&self.store());
        let inner = opts
            .url
            .as_deref()
            .and_then(|u| url::strip_protocol(u, &loaded.app.custom_protocol));
        if let Some(inner) = inner {
            // Any web page can trigger the protocol, so it must not reach local files.
            opts.url = if url::is_local(&inner) {
                log::warn!("ignored a local file sent through the custom protocol");
                None
            } else {
                Some(inner)
            };
        }
        let startup = decide(&opts, &loaded.app, &loaded.rules, &loaded.browsers);
        log::info!("startup decision: {startup:?}");
        match startup {
            // Help and version are answered before any instance logic.
            Startup::Help | Startup::Version | Startup::Nothing => true,
            Startup::Settings => {
                self.open_settings();
                true
            }
            Startup::Direct(id) => self.launch_direct(id, &opts, loaded),
            Startup::Picker { focus, delay } => {
                // A picker that is already open is replaced: new URL, fresh countdown, on top.
                self.close_picker_window();
                self.generation.set(self.generation.get().wrapping_add(1));
                let result = picker::open(picker::Config {
                    store: self.store(),
                    browsers: loaded.browsers,
                    i18n: loaded.i18n,
                    app: loaded.app,
                    visual: loaded.visual,
                    url: opts.url.unwrap_or_default(),
                    focus,
                    delay,
                    debug_mem: self.debug_mem,
                });
                match result {
                    Ok(ui) => {
                        *self.picker.borrow_mut() = Some(ui);
                        update_ui::render();
                        true
                    }
                    Err(e) => {
                        log::error!("picker failed: {e}");
                        message_box::error(self.owner(), APP_NAME, &e.to_string());
                        false
                    }
                }
            }
        }
    }

    fn launch_direct(&self, id: Uuid, opts: &Options, loaded: Loaded) -> bool {
        let url = url::add_protocol_if_needed(opts.url.as_deref().unwrap_or_default());
        let result = loaded
            .browsers
            .iter()
            .find(|b| b.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "browser not found"))
            .and_then(|b| launch_browser(&self.store(), b, &url, &loaded.i18n));
        log_mem(self.debug_mem, "after direct launch");
        if let Err(e) = result {
            log::error!("launch failed: {e}");
            let text = loaded.i18n.format("Log.BrowserLaunchError", &[&e]);
            // A picker that is already open shows the error inline instead of a modal box.
            if let Some(ui) = self.picker.borrow().as_ref() {
                ui.set_error_text(text.into());
            } else {
                message_box::error(self.owner(), loaded.i18n.get("MessageBox.Error"), &text);
            }
            return false;
        }
        true
    }

    /// Native handle of an open window, to own message boxes (an owner-less box would land
    /// behind the always-on-top picker).
    fn owner(&self) -> Option<isize> {
        let settings = self.settings.borrow();
        let picker = self.picker.borrow();
        settings
            .as_ref()
            .map(|ui| ui.window())
            .or(picker.as_ref().map(|ui| ui.window()))
            .and_then(picker::native_hwnd)
    }

    /// Drops the picker (if any); everything it held is freed with it.
    fn close_picker_window(&self) {
        if let Some(ui) = self.picker.borrow_mut().take() {
            let _ = ui.hide();
        }
    }

    fn open_settings(&self) {
        if let Some(ui) = self.settings.borrow().as_ref() {
            settings::bring_to_front(ui);
            return;
        }
        let on_top = self.picker.borrow().is_some();
        match settings::open(self.store(), on_top) {
            Ok(ui) => {
                *self.settings.borrow_mut() = Some(ui);
                update_ui::render();
            }
            Err(e) => {
                log::error!("settings window failed: {e}");
                message_box::error(self.owner(), APP_NAME, &e.to_string());
            }
        }
    }

    /// Settings closed: free the window and give the pages back; finish if nothing else is open.
    fn close_settings(&self) {
        if let Some(ui) = self.settings.borrow_mut().take() {
            let _ = ui.hide();
        }
        bs_win::memory::trim();
        log_mem(self.debug_mem, "settings closed + trim");
        if !self.resident && self.picker.borrow().is_none() {
            quit();
        }
    }

    /// Picker closed: free it, give the pages back, and either stay in the tray or finish.
    fn close_picker(&self) {
        self.close_picker_window();
        bs_win::memory::trim();
        log_mem(self.debug_mem, "picker closed + trim");
        if !self.resident && self.settings.borrow().is_none() {
            quit();
        }
    }
}

pub fn run() -> ExitCode {
    let started = bs_win::memory::ms_since_process_start().unwrap_or_default();
    let args: Vec<OsString> = std::env::args_os()
        .skip(1)
        .filter(|a| a != DEBUG_MEM_FLAG)
        .collect();
    let debug_mem =
        std::env::var_os("BS_DEBUG_MEM").is_some() || std::env::args().any(|a| a == DEBUG_MEM_FLAG);
    let opts = cli::parse(args.iter());

    // No settings and no instance logic needed for these two.
    if opts.show_help {
        message_box::info(None, APP_NAME, cli::HELP_TEXT);
        return ExitCode::SUCCESS;
    }
    if opts.show_version {
        message_box::info(
            None,
            APP_NAME,
            &format!("{APP_NAME} v{}", bs_core::version()),
        );
        return ExitCode::SUCCESS;
    }

    // Hidden, for tests: the version on stdout, or in the file named by the next argument.
    if args.first().is_some_and(|a| a == "--print-version") {
        let version = bs_core::version();
        return match args.get(1) {
            Some(file) => match std::fs::write(file, version) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            },
            None => {
                println!("{version}");
                ExitCode::SUCCESS
            }
        };
    }

    if opts.register || opts.unregister {
        let result = if opts.register {
            integration::register_browser()
        } else {
            integration::unregister_browser()
        };
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                message_box::error(None, APP_NAME, &e.to_string());
                ExitCode::FAILURE
            }
        };
    }

    if opts.enable_autostart || opts.disable_autostart {
        return match integration::set_autostart(opts.enable_autostart) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                message_box::error(None, APP_NAME, &e.to_string());
                ExitCode::FAILURE
            }
        };
    }

    // Fast path: a second process hands its command line over and leaves, before anything
    // heavy (Slint, settings) is initialised. The handler only runs in the primary.
    // BS_INSTANCE_NAME lets the end-to-end tests run beside a real instance.
    let instance = std::env::var("BS_INSTANCE_NAME")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| single_instance::DEFAULT_NAME.to_owned());
    let message = ipc::encode(&args);
    let start = Instant::now();
    let primary = loop {
        match single_instance::acquire_named(&instance, on_message) {
            Ok(Instance::Secondary(second)) => match second.send(&message) {
                Ok(()) => return ExitCode::SUCCESS,
                // Not received, so the primary was exiting: claim the slot, or try again.
                Err(_) if start.elapsed() < SEND_LIMIT => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => {
                    message_box::error(
                        None,
                        APP_NAME,
                        &format!("Could not reach the running instance: {e}"),
                    );
                    return ExitCode::FAILURE;
                }
            },
            Ok(Instance::Primary(p)) => break Some(p),
            // Without the slot we still work, just not as a single instance.
            Err(_) => break None,
        }
    };
    // `--quit` with nothing running: nothing to do.
    if opts.quit && primary.is_some() {
        release(primary, &instance);
        return ExitCode::SUCCESS;
    }

    let appdata = appdata();
    let store = SettingsStore::new(appdata.join("BrowserSelectorRust"));
    let imported = bs_core::settings_store::import_legacy(&appdata.join(APP_NAME), store.dir());
    let app_settings = store.load::<AppSettings>();
    let log_settings = store.load::<LogSettings>();
    logging::init(
        app_settings.as_ref().unwrap_or(&AppSettings::default()),
        log_settings.as_ref().unwrap_or(&LogSettings::default()),
        &store.dir().join("logs"),
        debug_mem,
    );
    // The command line can carry passwords and tokens: only scheme and host are logged.
    let shown = Options {
        url: opts.url.as_deref().map(url::for_log),
        unrecognized: vec!["(hidden)".into(); opts.unrecognized.len()],
        ..opts.clone()
    };
    log::info!("start: {shown:?}");
    log::info!("process was created {started:.0} ms before main");
    log_mem(debug_mem, "main start");
    match imported {
        Ok(0) => {}
        Ok(n) => log::info!("imported {n} settings files from the WPF version"),
        Err(e) => log::warn!("legacy import failed: {e}"),
    }
    if primary.is_none() {
        log::warn!("single instance slot unavailable; running unshared");
    }
    let app_settings = app_settings.unwrap_or_else(|e| {
        log::warn!("appsettings.json: {e}");
        AppSettings::default()
    });

    // Hidden `--update-now [restart args]`: check + install now, then start `<exe> <restart
    // args>` (default `--tray`). The instance slot is released first so the new process owns it.
    if let Some(pos) = args.iter().position(|a| a == "--update-now") {
        let restart = match &args[pos + 1..] {
            [] => vec![OsString::from("--tray")],
            rest => rest.to_vec(),
        };
        let ok = update_ui::run_now(store.dir(), restart);
        release(primary, &instance);
        return if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    integration::refresh_stale(&app_settings);

    let app = Rc::new(App {
        dir: store.dir().to_path_buf(),
        debug_mem,
        resident: app_settings.always_resident_in_tray || opts.tray,
        picker: RefCell::new(None),
        settings: RefCell::new(None),
        tray: RefCell::new(None),
        generation: Cell::new(0),
    });
    APP.with(|a| a.set(app.clone()).ok());

    if app.resident {
        match tray::create(&I18n::new(&app_settings.language)) {
            Ok(t) => *app.tray.borrow_mut() = Some(t),
            Err(e) => log::warn!("tray icon unavailable: {e}"),
        }
    }

    let ok = app.launch(opts);
    // Not resident and nothing on screen (direct launch, `--silent`, error): done.
    let done = !app.resident && app.picker.borrow().is_none() && app.settings.borrow().is_none();
    let mut loop_result = Ok(());
    if app.resident && app.picker.borrow().is_none() && app.settings.borrow().is_none() {
        bs_win::memory::trim(); // sitting in the tray: start-up garbage out of the working set
    }
    if !done {
        update_ui::start(app.resident);
        // Messages that arrived before the event loop existed.
        let _ = slint::invoke_from_event_loop(handle_inbox);
        loop_result = slint::run_event_loop_until_quit();
    }
    // Remove the tray icon and the picker before the instance slot is released.
    app.tray.borrow_mut().take();
    app.close_picker_window();
    app.settings.borrow_mut().take();
    log_mem(debug_mem, "before exit");
    release(primary, &instance);
    match loop_result {
        Ok(()) if ok => ExitCode::SUCCESS,
        Ok(()) => ExitCode::FAILURE,
        Err(e) => {
            log::error!("event loop failed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser(name: &str, default: bool, enabled: bool) -> Browser {
        Browser {
            name: name.into(),
            is_default: default,
            is_enabled: enabled,
            ..Browser::default()
        }
    }

    fn rule(pattern: &str, browser: &str) -> UrlRule {
        UrlRule {
            pattern: pattern.into(),
            browser_name: browser.into(),
            ..UrlRule::default()
        }
    }

    fn opts(args: &[&str]) -> Options {
        cli::parse(args.iter().copied())
    }

    fn setup() -> (AppSettings, Vec<UrlRule>, Vec<Browser>) {
        (
            AppSettings::default(),
            vec![rule("*.github.com", "Edge")],
            vec![
                browser("Chrome", false, true),
                browser("Edge", false, true),
                browser("Off", true, false),
            ],
        )
    }

    #[test]
    fn usage_is_recorded_only_for_a_browser_in_a_readable_file() {
        let dir = std::env::temp_dir().join(format!("bs-record-use-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SettingsStore::new(&dir);
        let file = dir.join("browsers.json");
        let b = browser("Chrome", true, true);

        record_use(&store, b.id); // no file: none is created
        assert!(!file.exists());
        std::fs::write(&file, "{ damaged").unwrap();
        record_use(&store, b.id);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ damaged");

        store.save(&vec![b.clone()]).unwrap();
        record_use(&store, Uuid::new_v4());
        assert_eq!(store.load_browsers().unwrap()[0].use_count, 0);
        record_use(&store, b.id);
        assert_eq!(store.load_browsers().unwrap()[0].use_count, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn help_and_version_come_first() {
        let (a, r, b) = setup();
        assert_eq!(decide(&opts(&["-h", "-v"]), &a, &r, &b), Startup::Help);
        assert_eq!(decide(&opts(&["-v"]), &a, &r, &b), Startup::Version);
    }

    #[test]
    fn matching_rule_launches_directly_when_closing_after_match() {
        let (mut a, r, b) = setup();
        let o = opts(&["https://www.github.com/x"]);
        assert_eq!(decide(&o, &a, &r, &b), Startup::Direct(b[1].id));
        a.close_after_url_rule_match = false;
        assert_eq!(
            decide(&o, &a, &r, &b),
            Startup::Picker {
                focus: Some(b[1].id),
                delay: 0
            }
        );
    }

    #[test]
    fn browser_option_launches_with_url_and_preselects_without() {
        let (a, r, b) = setup();
        let id = b[0].id.to_string();
        assert_eq!(
            decide(&opts(&["-b", &id, "https://example.com"]), &a, &r, &b),
            Startup::Direct(b[0].id)
        );
        assert_eq!(
            decide(&opts(&["-b", &id]), &a, &r, &b),
            Startup::Picker {
                focus: Some(b[0].id),
                delay: 0
            }
        );
        let unknown = Uuid::new_v4().to_string();
        assert_eq!(
            decide(&opts(&["-b", &unknown]), &a, &r, &b),
            Startup::Picker {
                focus: None,
                delay: 0
            }
        );
    }

    #[test]
    fn silent_uses_default_or_first_enabled_browser() {
        let (a, r, mut b) = setup();
        let o = opts(&["--silent", "https://example.com"]);
        assert_eq!(decide(&o, &a, &r, &b), Startup::Direct(b[0].id)); // default is disabled
        b[1].is_default = true;
        assert_eq!(decide(&o, &a, &r, &b), Startup::Direct(b[1].id));
        assert_eq!(decide(&opts(&["--silent"]), &a, &r, &b), Startup::Nothing);
    }

    #[test]
    fn settings_flag_wins_over_url_and_silent() {
        let (a, r, b) = setup();
        assert_eq!(
            decide(&opts(&["--settings"]), &a, &r, &b),
            Startup::Settings
        );
        let o = opts(&["--settings", "--silent", "https://example.com"]);
        assert_eq!(decide(&o, &a, &r, &b), Startup::Settings);
        assert_eq!(
            decide(&opts(&["-v", "--settings"]), &a, &r, &b),
            Startup::Version
        );
    }

    #[test]
    fn tray_flag_without_url_shows_nothing() {
        let (a, r, b) = setup();
        assert_eq!(decide(&opts(&["--tray"]), &a, &r, &b), Startup::Nothing);
        assert!(matches!(
            decide(&opts(&["-t", "https://example.com"]), &a, &r, &b),
            Startup::Picker { .. }
        ));
    }

    #[test]
    fn delay_comes_from_cli_or_settings_and_needs_a_url() {
        let (mut a, r, b) = setup();
        a.default_delay = 7;
        let url = "https://example.com";
        let delay = |args: &[&str]| match decide(&opts(args), &a, &r, &b) {
            Startup::Picker { delay, .. } => delay,
            other => panic!("{other:?}"),
        };
        assert_eq!(delay(&[url]), 7);
        assert_eq!(delay(&["-d", "3", url]), 3);
        assert_eq!(delay(&["--auto-launch", url]), 0); // WPF quirk: disables the countdown
        assert_eq!(delay(&[]), 0);
    }
}
