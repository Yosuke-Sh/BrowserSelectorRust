//! Startup flow (port of `App.xaml.cs`): CLI -> settings -> rules -> direct launch or picker.

use crate::{logging, picker, time};
use bs_core::cli::{self, Options};
use bs_core::i18n::I18n;
use bs_core::model::{AppSettings, Browser, LogSettings, UrlRule, VisualSettings};
use bs_core::settings_store::SettingsStore;
use bs_core::{rules, url};
use bs_win::message_box;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use uuid::Uuid;

const APP_NAME: &str = "BrowserSelector";
const DEBUG_MEM_FLAG: &str = "--debug-mem";

/// What to do after the command line and settings are known.
#[derive(Debug, PartialEq, Eq)]
pub enum Startup {
    Help,
    Version,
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

/// Pure decision, in the order of the WPF startup: help, version, `--silent`, URL rule,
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
    let url = opts.url.as_deref().filter(|u| !u.trim().is_empty());
    let mut enabled = browsers.iter().filter(|b| b.is_enabled);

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

/// Launches `browsers[index]` and records the usage (`UseCount`, `LastUsed`) in browsers.json.
/// A failed save is only logged: the browser did start.
pub fn launch_browser(
    store: &SettingsStore,
    browsers: &mut Vec<Browser>,
    index: usize,
    url: &str,
) -> io::Result<()> {
    let b = &mut browsers[index];
    log::info!("launching {} ({}) with {url}", b.name, b.executable_path);
    bs_win::launch::launch(&b.executable_path, &b.arguments, url)?;
    b.use_count += 1;
    b.last_used = time::utc_now().iso8601();
    if let Err(e) = store.save(browsers) {
        log::warn!("could not save browsers.json: {e}");
    }
    Ok(())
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

pub fn run() -> ExitCode {
    let started = bs_win::memory::ms_since_process_start().unwrap_or_default();
    let debug_mem =
        std::env::var_os("BS_DEBUG_MEM").is_some() || std::env::args().any(|a| a == DEBUG_MEM_FLAG);
    let args = std::env::args_os()
        .skip(1)
        .filter(|a| a != &OsString::from(DEBUG_MEM_FLAG));
    let opts = cli::parse(args);

    // No settings needed for these two.
    if opts.show_help {
        message_box::info(APP_NAME, cli::HELP_TEXT);
        return ExitCode::SUCCESS;
    }
    if opts.show_version {
        message_box::info(APP_NAME, &format!("{APP_NAME} v{}", bs_core::version()));
        return ExitCode::SUCCESS;
    }

    let appdata = appdata();
    let store = SettingsStore::new(appdata.join("BrowserSelectorRust"));
    let imported = bs_core::settings_store::import_legacy(&appdata.join(APP_NAME), store.dir());

    let app_loaded = store.load::<AppSettings>();
    let log_loaded = store.load::<LogSettings>();
    logging::init(
        app_loaded.as_ref().unwrap_or(&AppSettings::default()),
        log_loaded.as_ref().unwrap_or(&LogSettings::default()),
        &store.dir().join("logs"),
        debug_mem,
    );
    log::info!("start: {:?}", opts);
    log::info!("process was created {started:.0} ms before main");
    log_mem(debug_mem, "main start");
    match imported {
        Ok(0) => {}
        Ok(n) => log::info!("imported {n} settings files from the WPF version"),
        Err(e) => log::warn!("legacy import failed: {e}"),
    }
    let app_settings = app_loaded.unwrap_or_else(|e| {
        log::warn!("appsettings.json: {e}");
        AppSettings::default()
    });

    let rules: Vec<UrlRule> = store.load().unwrap_or_else(|e| {
        log::warn!("urlrules.json: {e}");
        Vec::new()
    });
    let browsers = load_or_detect_browsers(&store);
    let i18n = I18n::new(&app_settings.language);

    let startup = decide(&opts, &app_settings, &rules, &browsers);
    log::info!("startup decision: {startup:?}");
    match startup {
        Startup::Help | Startup::Version | Startup::Nothing => ExitCode::SUCCESS,
        Startup::Direct(id) => {
            let mut browsers = browsers;
            let url = url::add_protocol_if_needed(opts.url.as_deref().unwrap_or_default());
            let result = browsers
                .iter()
                .position(|b| b.id == id)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "browser not found"))
                .and_then(|i| launch_browser(&store, &mut browsers, i, &url));
            log_mem(debug_mem, "before exit");
            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    log::error!("launch failed: {e}");
                    message_box::error(
                        i18n.get("MessageBox.Error"),
                        &i18n.format("Log.BrowserLaunchError", &[&e]),
                    );
                    ExitCode::FAILURE
                }
            }
        }
        Startup::Picker { focus, delay } => {
            let visual = store.load::<VisualSettings>().unwrap_or_else(|e| {
                log::warn!("visualsettings.json: {e}");
                VisualSettings::default()
            });
            let result = picker::run(picker::Config {
                store,
                browsers,
                i18n,
                app: app_settings,
                visual,
                url: opts.url.unwrap_or_default(),
                focus,
                delay,
                debug_mem,
            });
            log_mem(debug_mem, "before exit");
            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    log::error!("picker failed: {e}");
                    message_box::error(APP_NAME, &e.to_string());
                    ExitCode::FAILURE
                }
            }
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
