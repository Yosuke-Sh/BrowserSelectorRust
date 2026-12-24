//! The update controller on the UI thread: when to check, the state shown in the picker
//! banner and the settings Update tab, and the (non-modal) user actions. Network work runs on
//! a thread that is spawned per check / apply and ends with it; results come back through
//! `invoke_from_event_loop`.

use crate::app;
use crate::time;
use crate::ui::{Picker, SettingsWindow, UpdateData};
use crate::update::{self as upd, Endpoint, Failure, Outcome};
use bs_core::i18n::I18n;
use bs_core::model::AppSettings;
use bs_core::settings_store::SettingsStore;
use bs_core::update::{Update, Version};
use slint::{ComponentHandle, Timer, TimerMode};
use std::cell::RefCell;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A found update survives restarts of a non-resident process in this file (next to the
/// settings), so the picker can show the banner without a network call.
const CACHE_FILE: &str = "update.json";
/// First automatic check this long after start (the window the user asked for comes first).
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(8);
const TICK: Duration = Duration::from_secs(3600);

enum Status {
    Idle,
    /// With the update known before the check, so the banner stays up meanwhile.
    Checking(Option<Update>),
    UpToDate,
    Available(Update),
    Applying,
    /// `applying`: the failed step; `checksum`: verification (not network) failed.
    Failed {
        applying: bool,
        checksum: bool,
        message: String,
        update: Option<Update>,
    },
    /// The release page was opened instead of installing.
    PageOpened(Update),
}

struct State {
    status: Status,
    /// "Later" was pressed: no banner until the next check or restart.
    dismissed: bool,
    timer: Option<Timer>,
}

thread_local! {
    static STATE: RefCell<State> = const {
        RefCell::new(State { status: Status::Idle, dismissed: false, timer: None })
    };
}

/// Arguments for the next process, started after this one has exited (see `restart_if_requested`).
static RESTART: Mutex<Option<Vec<OsString>>> = Mutex::new(None);

pub fn request_restart(args: Vec<OsString>) {
    *RESTART.lock().unwrap_or_else(|e| e.into_inner()) = Some(args);
}

/// Starts the new exe if an update replaced this one. Call after the single-instance slot
/// is released (the new process must become the primary).
/// Returns true if a new process was started.
pub fn restart_if_requested() -> bool {
    let args = RESTART.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(args) = args
        && let Ok(exe) = std::env::current_exe()
    {
        match std::process::Command::new(&exe).args(&args).spawn() {
            Ok(_) => {
                // Not the arguments: they can be a URL.
                log::info!("restarted {}", exe.display());
                return true;
            }
            Err(e) => log::error!("could not restart after the update: {e}"),
        }
    }
    false
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn store() -> Option<SettingsStore> {
    app::data_dir().map(SettingsStore::new)
}

fn settings(store: &SettingsStore) -> AppSettings {
    store.load().unwrap_or_default()
}

// ---------------------------------------------------------------- schedule

/// Called once before the event loop runs: reads the cached update and schedules the checks
/// (shortly after start, then hourly while the process stays resident).
pub fn start(resident: bool) {
    if let Some(store) = store() {
        load_cache(&store);
        render(); // the window opened before the cache was read
    }
    Timer::single_shot(FIRST_CHECK_DELAY, maybe_check);
    if resident {
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, TICK, maybe_check);
        STATE.with(|s| s.borrow_mut().timer = Some(timer));
    }
}

/// Checks if enabled and the interval has passed.
fn maybe_check() {
    let Some(store) = store() else { return };
    let s = settings(&store);
    if s.check_for_updates
        && bs_core::update::is_due(
            s.last_update_check_utc.as_deref(),
            s.update_check_interval,
            unix_now(),
        )
    {
        start_check(false, None);
    }
}

fn load_cache(store: &SettingsStore) {
    let path = store.dir().join(CACHE_FILE);
    let cached: Option<Update> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let s = settings(store);
    let current = Version::parse(bs_core::version());
    let usable = cached.filter(|u| {
        let v = Version::parse(&u.version);
        s.check_for_updates
            && v.is_some()
            && v > current
            && v != Version::parse(&s.skipped_update_version)
    });
    match usable {
        Some(u) => set_status(Status::Available(u)),
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn save_cache(store: &SettingsStore, update: Option<&Update>) {
    let path = store.dir().join(CACHE_FILE);
    match update.and_then(|u| serde_json::to_vec(u).ok()) {
        Some(bytes) => {
            let _ = std::fs::write(path, bytes);
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn set_status(status: Status) {
    STATE.with(|s| s.borrow_mut().status = status);
}

// ---------------------------------------------------------------- actions

/// "Check now" (and the timer). `manual` also reports the skipped version.
/// `prereleases`: the Update tab's checkbox, which may not be saved yet.
pub fn start_check(manual: bool, prereleases: Option<bool>) {
    let busy = STATE.with(|s| matches!(s.borrow().status, Status::Checking(_) | Status::Applying));
    let Some(dir) = app::data_dir().filter(|_| !busy) else {
        return;
    };
    set_status(Status::Checking(available()));
    render();
    let spawned = std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            let mut s = settings(&SettingsStore::new(&dir));
            if let Some(p) = prereleases {
                s.include_prereleases = p;
            }
            let result = upd::check(&Endpoint::from_env(), &s, !manual);
            let _ = slint::invoke_from_event_loop(move || checked(result));
        });
    if let Err(e) = spawned {
        log::warn!("could not start the update check: {e}");
        set_status(Status::Idle);
        render();
    }
}

/// Settings-tab button: uses the checkbox as shown, saved or not.
pub fn check_now(prereleases: bool) {
    start_check(true, Some(prereleases));
}

fn checked(result: Result<Option<Update>, Failure>) {
    let store = store();
    match result {
        Ok(found) => {
            log::info!(
                "update check: {}",
                found.as_ref().map_or("up to date", |u| &u.version)
            );
            if let Some(store) = &store {
                record_check_time(store);
                save_cache(store, found.as_ref());
            }
            STATE.with(|s| s.borrow_mut().dismissed = false);
            set_status(found.map_or(Status::UpToDate, Status::Available));
        }
        Err(e) => {
            // Rate limit, no network, bad JSON...: quiet, the next tick tries again.
            log::warn!("update check failed: {e}");
            set_status(Status::Failed {
                applying: false,
                checksum: false,
                message: e.to_string(),
                update: previous(),
            });
        }
    }
    render();
}

fn record_check_time(store: &SettingsStore) {
    // Only rewrite a file that was read fine; the settings window may be open, which is why
    // it re-reads this field when it saves.
    if let Ok(mut s) = store.load::<AppSettings>() {
        s.last_update_check_utc = Some(time::utc_now().iso8601());
        if let Err(e) = store.save(&s) {
            log::warn!("could not save the last check time: {e}");
        }
    }
}

/// The update known before a running check (the check itself does not lose it on failure).
fn previous() -> Option<Update> {
    STATE.with(|s| match &s.borrow().status {
        Status::Checking(u) => u.clone(),
        _ => None,
    })
}

fn available() -> Option<Update> {
    STATE.with(|s| match &s.borrow().status {
        Status::Available(u) | Status::PageOpened(u) => Some(u.clone()),
        Status::Failed {
            update: Some(u), ..
        }
        | Status::Checking(Some(u)) => Some(u.clone()),
        _ => None,
    })
}

/// Download, verify, install; then restart (or exit for the installer).
pub fn apply() {
    let Some(update) = available() else { return };
    set_status(Status::Applying);
    render();
    let spawned = std::thread::Builder::new()
        .name("update-apply".into())
        .spawn({
            let update = update.clone();
            move || {
                let result = upd::apply(&Endpoint::from_env(), &update, &upd::updates_dir());
                let _ = slint::invoke_from_event_loop(move || applied(update, result));
            }
        });
    if let Err(e) = spawned {
        log::warn!("could not start the update: {e}");
        set_status(Status::Available(update));
        render();
    }
}

fn applied(update: Update, result: Result<Outcome, Failure>) {
    match result {
        Ok(Outcome::Replaced) => {
            log::info!("updated to {}; restarting", update.version);
            request_restart(app::restart_args());
            app::quit();
            return;
        }
        Ok(Outcome::InstallerStarted) => {
            log::info!("installer for {} started; exiting", update.version);
            app::quit();
            return;
        }
        Ok(Outcome::ReleasePageOpened) => set_status(Status::PageOpened(update)),
        Err(e) => {
            log::warn!("update failed: {e}");
            set_status(Status::Failed {
                applying: true,
                checksum: matches!(e, Failure::Checksum),
                message: e.to_string(),
                update: Some(update),
            });
        }
    }
    render();
}

/// "Skip this version": remembered in appsettings.json, forgotten by the next newer release.
pub fn skip() {
    let Some(update) = available() else { return };
    if let Some(store) = store() {
        if let Ok(mut s) = store.load::<AppSettings>() {
            s.skipped_update_version = update.version;
            if let Err(e) = store.save(&s) {
                log::warn!("could not save the skipped version: {e}");
            }
        }
        save_cache(&store, None);
    }
    set_status(Status::Idle);
    render();
}

/// "Later": hides the banner until the next check or restart.
pub fn later() {
    STATE.with(|s| s.borrow_mut().dismissed = true);
    render();
}

// ---------------------------------------------------------------- view

/// Pushes the state into the windows that are open. Also called when one opens.
pub fn render() {
    app::with_windows(|picker, settings_win| {
        let Some(dir) = app::data_dir() else { return };
        let store = SettingsStore::new(dir);
        let app_settings = settings(&store);
        let i18n = I18n::new(&app_settings.language);
        if let Some(ui) = picker {
            render_picker(ui, &i18n);
        }
        if let Some(ui) = settings_win {
            render_settings(ui, &i18n, &app_settings);
        }
    });
}

fn failure_text(i18n: &I18n, applying: bool, checksum: bool, message: &str) -> String {
    if checksum {
        i18n.get("Update.Error.ChecksumMismatch").to_owned()
    } else {
        let head = i18n.get(if applying {
            "Update.Error.DownloadFailed"
        } else {
            "Settings.App.CheckFailed"
        });
        format!("{head} ({message})")
    }
}

fn render_picker(ui: &Picker, i18n: &I18n) {
    STATE.with(|s| {
        let s = s.borrow();
        let (show, busy, text) = match &s.status {
            _ if s.dismissed => (false, false, String::new()),
            Status::Available(u) | Status::PageOpened(u) | Status::Checking(Some(u)) => (
                true,
                false,
                i18n.format("Update.Notification.Message", &[&format!("v{}", u.version)]),
            ),
            Status::Applying => (true, true, i18n.get("Update.Progress.Downloading").into()),
            Status::Failed {
                applying,
                checksum,
                message,
                update: Some(u),
            } => (
                true,
                false,
                if *applying {
                    failure_text(i18n, true, *checksum, message)
                } else {
                    i18n.format("Update.Notification.Message", &[&format!("v{}", u.version)])
                },
            ),
            _ => (false, false, String::new()),
        };
        ui.set_show_update(show);
        ui.set_update_busy(busy);
        ui.set_update_text(text.into());
        ui.set_update_apply_text(i18n.get("Update.Notification.UpdateNow").into());
        ui.set_update_skip_text(i18n.get("Update.Notification.Skip").into());
        ui.set_update_later_text(i18n.get("Update.Notification.Later").into());
    });
}

fn render_settings(ui: &SettingsWindow, i18n: &I18n, app_settings: &AppSettings) {
    let d = ui.global::<UpdateData>();
    let last = app_settings
        .last_update_check_utc
        .as_deref()
        .and_then(bs_core::update::parse_iso8601)
        .map_or_else(
            || i18n.get("Settings.App.LastUpdateCheckNever").to_owned(),
            |secs| {
                let t = time::from_unix(secs, 0);
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02} UTC",
                    t.year, t.month, t.day, t.hour, t.minute
                )
            },
        );
    d.set_version_text(
        format!(
            "{}: v{}",
            i18n.get("Settings.App.CurrentVersion"),
            bs_core::version()
        )
        .into(),
    );
    d.set_last_check_text(format!("{}: {last}", i18n.get("Settings.App.LastUpdateCheck")).into());
    STATE.with(|s| {
        let s = s.borrow();
        let (text, busy, can_apply) = match &s.status {
            Status::Idle => (String::new(), false, false),
            Status::Checking(_) => (i18n.get("Settings.App.Checking").into(), true, false),
            Status::UpToDate => (i18n.get("Settings.App.UpToDate").into(), false, false),
            Status::Available(u) => (
                i18n.format("Settings.App.UpdateFound", &[&format!("v{}", u.version)]),
                false,
                true,
            ),
            Status::Applying => (i18n.get("Update.Progress.Downloading").into(), true, false),
            Status::PageOpened(u) => (
                format!(
                    "{} {}",
                    i18n.format("Settings.App.UpdateFound", &[&format!("v{}", u.version)]),
                    i18n.get("Update.Status.ReleasePageOpened")
                ),
                false,
                true,
            ),
            Status::Failed {
                applying,
                checksum,
                message,
                update,
            } => (
                failure_text(i18n, *applying, *checksum, message),
                false,
                update.is_some(),
            ),
        };
        d.set_status_text(text.into());
        d.set_busy(busy);
        d.set_can_apply(can_apply);
    });
}

/// Connects the Update tab buttons.
pub fn hook_settings(ui: &SettingsWindow) {
    let d = ui.global::<UpdateData>();
    let weak = ui.as_weak();
    d.on_check_now(move || {
        if let Some(ui) = weak.upgrade() {
            check_now(ui.global::<UpdateData>().get_prereleases());
        }
    });
    d.on_apply(apply);
    d.on_skip(skip);
}

// ---------------------------------------------------------------- headless

/// `--update-now`: check (ignoring the interval), install, and ask for a restart with
/// `restart_args`. For tests and diagnostics; returns false on failure.
pub fn run_now(dir: &Path, restart_args: Vec<OsString>) -> bool {
    let store = SettingsStore::new(dir);
    let ep = Endpoint::from_env();
    match upd::check(&ep, &settings(&store), false) {
        Ok(None) => {
            log::info!("update: up to date");
            true
        }
        Ok(Some(u)) => {
            log::info!("update: {} available", u.version);
            match upd::apply(&ep, &u, &upd::updates_dir()) {
                Ok(Outcome::Replaced) => {
                    log::info!("update: replaced the exe with {}", u.version);
                    request_restart(restart_args);
                    true
                }
                Ok(other) => {
                    log::info!("update: {other:?}");
                    true
                }
                Err(e) => {
                    log::error!("update failed: {e}");
                    false
                }
            }
        }
        Err(e) => {
            log::error!("update check failed: {e}");
            false
        }
    }
}
