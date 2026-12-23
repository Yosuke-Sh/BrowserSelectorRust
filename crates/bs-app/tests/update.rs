//! Updater tests against a fake release server on 127.0.0.1 (never the real GitHub: the
//! exe only accepts plain HTTP for a loopback `BS_UPDATE_API`). The "new" exe is a copy of the
//! real one with its version string patched to 9.9.9 (`NEW`); the "old" exe is another copy, replaced
//! in a temp dir by `--update-now`. Run: `cargo test --release -p bs-app --test update`.

mod common;

use common::*;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const REAL: &str = env!("CARGO_PKG_VERSION");
/// "9.9.9", or longer: as long as `REAL` (so a release candidate can be patched too).
const NEW: &str = "9.9.99999999999999".split_at(REAL.len()).0;

struct Fixture {
    new_exe: Vec<u8>,
    zip: Vec<u8>,
    zip_hash: String,
}

/// Built once: the patched exe and its zip (compressing 14 MB takes a moment).
fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        assert_eq!(REAL.len(), NEW.len(), "patching needs equal lengths");
        let mut exe = std::fs::read(env!("CARGO_BIN_EXE_browser-selector")).unwrap();
        let (from, to) = (REAL.as_bytes(), NEW.as_bytes());
        let mut n = 0;
        for i in 0..exe.len().saturating_sub(from.len()) {
            if &exe[i..i + from.len()] == from {
                exe[i..i + from.len()].copy_from_slice(to);
                n += 1;
            }
        }
        assert!(n > 0, "version string not found in the exe");
        let mut zip = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut zip));
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            // Like the real zip: files beside the exe, which the updater must leave alone.
            for extra in ["LICENSE", "THIRD-PARTY-LICENSES.txt"] {
                w.start_file(extra, opts).unwrap();
                w.write_all(b"licence text").unwrap();
            }
            w.start_file(bs_core::update::EXE_NAME, opts).unwrap();
            w.write_all(&exe).unwrap();
            w.finish().unwrap();
        }
        let tmp = std::env::temp_dir().join(format!("bs-upd-fixture-{}.zip", std::process::id()));
        std::fs::write(&tmp, &zip).unwrap();
        let zip_hash = bs_core::update::sha256_file(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        Fixture {
            new_exe: exe,
            zip,
            zip_hash,
        }
    })
}

#[derive(Clone, Copy)]
enum Sums {
    Good,
    Wrong,
    /// The release has no SHA256SUMS.txt asset.
    Absent,
}

struct Fake {
    url: String,
    stop: Arc<AtomicBool>,
    /// "<path> UA=<user agent>" per request.
    hits: Arc<Mutex<Vec<String>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Fake {
    fn start(sums: Sums) -> Self {
        let f = fixture();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let zip_name = bs_core::update::zip_name(NEW);
        let mut assets = vec![json!({
            "name": zip_name, "size": f.zip.len(),
            "browser_download_url": format!("{url}/dl/{zip_name}"),
        })];
        let hash = match sums {
            Sums::Good => f.zip_hash.clone(),
            _ => "0".repeat(64),
        };
        if !matches!(sums, Sums::Absent) {
            assets.push(json!({
                "name": "SHA256SUMS.txt", "size": 100,
                "browser_download_url": format!("{url}/dl/SHA256SUMS.txt"),
            }));
        }
        let releases = json!([
            {"tag_name": "v0.0.1", "draft": false, "prerelease": false, "html_url": "x", "assets": []},
            {"tag_name": format!("v{NEW}"), "draft": false, "prerelease": false,
             "html_url": format!("{url}/release"), "assets": assets},
            {"tag_name": "v99.0.0", "draft": true, "prerelease": false, "html_url": "x", "assets": []},
        ]);
        let sums_text = format!("{hash}  {zip_name}\n");
        let stop = Arc::new(AtomicBool::new(false));
        let hits = Arc::new(Mutex::new(Vec::new()));
        let (stop2, hits2) = (stop.clone(), hits.clone());
        let thread = std::thread::spawn(move || {
            while !stop2.load(Ordering::SeqCst) {
                let Ok((mut conn, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                conn.set_nonblocking(false).unwrap();
                let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 8192];
                let n = conn.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = text.split_whitespace().nth(1).unwrap_or("").to_owned();
                let ua = text
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("user-agent:")
                            .map(|v| v.trim().to_owned())
                    })
                    .unwrap_or_default();
                hits2.lock().unwrap().push(format!("{path} UA={ua}"));
                let body: Option<Vec<u8>> = if path.starts_with("/repos/o/r/releases") {
                    Some(releases.to_string().into_bytes())
                } else if path.ends_with("/SHA256SUMS.txt") {
                    Some(sums_text.clone().into_bytes())
                } else if path.ends_with(".zip") {
                    Some(fixture().zip.clone())
                } else {
                    None
                };
                let head = match &body {
                    Some(b) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b.len()
                    ),
                    None => {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .into()
                    }
                };
                let _ = conn.write_all(head.as_bytes());
                let _ = conn.write_all(&body.unwrap_or_default());
            }
        });
        Self {
            url,
            stop,
            hits,
            thread: Some(thread),
        }
    }

    fn hits(&self) -> Vec<String> {
        self.hits.lock().unwrap().clone()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A copy of the real exe in `<sandbox>/app/`.
fn exe_copy(sb: &Sandbox) -> PathBuf {
    let dir = sb.root.join("app");
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("browser-selector.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_browser-selector"), &exe).unwrap();
    exe
}

fn updater(sb: &Sandbox, exe: &Path, fake: &Fake, args: &[&str]) -> Proc {
    let mut c = sb.command_for(exe, args);
    c.env("BS_UPDATE_API", &fake.url)
        .env("BS_UPDATE_REPO", "o/r");
    Proc::from_command(c)
}

/// `exe --print-version <file>` and the text it wrote.
fn printed_version(sb: &Sandbox, exe: &Path, tag: &str) -> String {
    let out = sb.root.join(format!("version-{tag}.txt"));
    let _ = std::fs::remove_file(&out);
    let mut p =
        Proc::from_command(sb.command_for(exe, &["--print-version", out.to_str().unwrap()]));
    assert_eq!(p.wait_exit(20), 0);
    std::fs::read_to_string(out).unwrap()
}

fn updates_dir_is_clean(sb: &Sandbox) {
    let dir = sb.root.join("BrowserSelectorRust").join("updates");
    let left = std::fs::read_dir(&dir).map_or(0, Iterator::count);
    assert_eq!(left, 0, "download leftovers in {dir:?}");
}

#[test]
fn update_replaces_the_exe_and_restarts_it() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let exe = exe_copy(&sb);
    assert_eq!(printed_version(&sb, &exe, "before"), REAL);
    let fake = Fake::start(Sums::Good);

    // Restart arguments after `--update-now`: the new exe writes its version to a file.
    let marker = sb.root.join("restarted.txt");
    let mut p = updater(
        &sb,
        &exe,
        &fake,
        &["--update-now", "--print-version", marker.to_str().unwrap()],
    );
    assert_eq!(p.wait_exit(90), 0, "log:\n{}", sb.log_text());
    wait_for("restarted exe writes its version", 30, || {
        std::fs::read_to_string(&marker)
            .ok()
            .filter(|t| !t.is_empty())
    });
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), NEW);

    assert_eq!(printed_version(&sb, &exe, "after"), NEW);
    assert_eq!(std::fs::read(&exe).unwrap(), fixture().new_exe);
    updates_dir_is_clean(&sb);
    let log = sb.log_text();
    assert!(
        log.contains(&format!("replaced the exe with {NEW}")),
        "{log}"
    );

    let hits = fake.hits();
    assert!(
        hits.iter().any(|h| h.starts_with("/repos/o/r/releases")),
        "{hits:?}"
    );
    assert!(
        hits.iter().any(|h| h.contains("/dl/SHA256SUMS.txt")),
        "{hits:?}"
    );
    assert!(
        hits.iter()
            .all(|h| h.ends_with("UA=browserselectorrust-updater")
                || h.ends_with("UA=BrowserSelectorRust-Updater")),
        "{hits:?}"
    );
    // The helper that deletes the old file may still be running; let it finish.
    wait_for("self-delete helper gone", 20, || {
        let left = std::fs::read_dir(exe.parent().unwrap())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("__"));
        (!left).then_some(())
    });
}

#[test]
fn wrong_hash_aborts_and_keeps_the_old_exe() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let exe = exe_copy(&sb);
    let before = std::fs::read(&exe).unwrap();
    let fake = Fake::start(Sums::Wrong);
    let mut p = updater(&sb, &exe, &fake, &["--update-now"]);
    assert_eq!(p.wait_exit(90), 1, "log:\n{}", sb.log_text());
    assert_eq!(
        std::fs::read(&exe).unwrap(),
        before,
        "old exe must be untouched"
    );
    updates_dir_is_clean(&sb);
    assert!(sb.log_text().contains("update failed"), "{}", sb.log_text());
    assert!(
        fake.hits().iter().any(|h| h.contains(".zip")),
        "the zip was fetched, then dropped"
    );
}

#[test]
fn missing_sums_aborts_before_downloading() {
    let _g = serial();
    let sb = Sandbox::new(|_| {});
    let exe = exe_copy(&sb);
    let before = std::fs::read(&exe).unwrap();
    let fake = Fake::start(Sums::Absent);
    let mut p = updater(&sb, &exe, &fake, &["--update-now"]);
    assert_eq!(p.wait_exit(60), 1);
    assert_eq!(std::fs::read(&exe).unwrap(), before);
    updates_dir_is_clean(&sb);
    assert!(
        !fake.hits().iter().any(|h| h.contains(".zip")),
        "{:?}",
        fake.hits()
    );
}

#[test]
fn up_to_date_does_nothing() {
    let _g = serial();
    // Nothing newer than 9.9.9 is offered: patch which version the server calls "current" by
    // asking the patched exe to update against the same release.
    let sb = Sandbox::new(|_| {});
    let exe = sb.root.join("app").join("browser-selector.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, &fixture().new_exe).unwrap();
    let fake = Fake::start(Sums::Good);
    let mut p = updater(&sb, &exe, &fake, &["--update-now"]);
    assert_eq!(p.wait_exit(30), 0);
    assert!(sb.log_text().contains("up to date"), "{}", sb.log_text());
    assert!(
        !fake.hits().iter().any(|h| h.contains("/dl/")),
        "{:?}",
        fake.hits()
    );
}

#[test]
fn resident_check_finds_the_update_and_memory_returns_to_baseline() {
    let _g = serial();
    let sb = Sandbox::new(|a| {
        a["CheckForUpdates"] = json!(true);
        a["LastUpdateCheckUtc"] = json!(null);
        a["AlwaysResidentInTray"] = json!(true);
    });
    let fake = Fake::start(Sums::Good);
    let mut c = sb.command(&["--tray"]);
    c.env("BS_UPDATE_API", &fake.url)
        .env("BS_UPDATE_REPO", "o/r");
    let mut p = Proc::from_command(c);
    sleep_ms(5000);
    let before = p.private_bytes() as f64 / 1_048_576.0;
    assert!(fake.hits().is_empty(), "the first check comes after ~8 s");

    // Automatic check after the start delay: finds 9.9.9, records the time, caches the result.
    let cache = sb.dir().join("update.json");
    wait_for("update check", 30, || cache.exists().then_some(()));
    sleep_ms(3000);
    let after = p.private_bytes() as f64 / 1_048_576.0;
    eprintln!("resident private MB: before check {before:.2}, after check {after:.2}");

    let settings: serde_json::Value = serde_json::from_slice(&sb.file("appsettings.json")).unwrap();
    assert!(settings["LastUpdateCheckUtc"].is_string(), "{settings}");
    assert!(std::fs::read_to_string(&cache).unwrap().contains(NEW));
    assert_eq!(
        fake.hits().len(),
        1,
        "one API call, no download: {:?}",
        fake.hits()
    );
    assert!(p.running());
    if !cfg!(debug_assertions) {
        assert!(after < 8.0, "resident after the check: {after:.2} MB");
        assert!(
            after - before < 1.5,
            "check left {:.2} MB behind",
            after - before
        );
    }
}

#[test]
fn a_future_dated_stamp_counts_as_due() {
    let _g = serial();
    let sb = Sandbox::new(|a| {
        a["CheckForUpdates"] = json!(true);
        a["AlwaysResidentInTray"] = json!(true);
        a["UpdateCheckInterval"] = json!(24);
        a["LastUpdateCheckUtc"] = json!("2999-01-01T00:00:00+00:00"); // future: due
    });
    let fake = Fake::start(Sums::Good);
    let mut c = sb.command(&["--tray"]);
    c.env("BS_UPDATE_API", &fake.url)
        .env("BS_UPDATE_REPO", "o/r");
    let mut p = Proc::from_command(c);
    wait_for("check of a future-dated stamp", 30, || {
        (!fake.hits().is_empty()).then_some(())
    });
    assert!(p.running());
}

// ---------------------------------------------------------------- banner

/// A hash of the bottom strip of the picker, where the update banner is drawn.
fn banner_strip(win: &Win) -> u64 {
    use std::hash::{Hash, Hasher};
    let shot = win.capture();
    let (cw, ch) = win.client_size();
    let s = win.scale();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for y in (ch - (42.0 * s) as i32)..(ch - (8.0 * s) as i32) {
        for x in ((20.0 * s) as i32)..(cw - (60.0 * s) as i32) {
            win.pixel(&shot, x, y).hash(&mut h);
        }
    }
    h.finish()
}

fn cached_update(sb: &Sandbox) {
    let u = json!({"version": NEW, "html_url": "x", "zip": null, "installer": null, "sums": null});
    std::fs::write(sb.dir().join("update.json"), u.to_string()).unwrap();
}

/// Click on the banner, `from_right` logical px left of its right edge.
fn click_banner(win: &Win, from_right: f64) {
    let (cw, ch) = win.client_size();
    let s = win.scale();
    win.click(
        cw - ((56.0 + from_right) * s) as i32,
        ch - (25.0 * s) as i32,
    );
}

#[test]
fn picker_banner_shows_the_cached_update_and_later_hides_it() {
    let _g = serial();
    let plain = {
        let sb = Sandbox::new(|a| a["CheckForUpdates"] = json!(true));
        let mut p = sb.spawn(&["https://example.com"]);
        let win = p.wait_main_window();
        sleep_ms(500); // not before the first frame
        banner_strip(&win)
    };
    let sb = Sandbox::new(|a| a["CheckForUpdates"] = json!(true));
    cached_update(&sb);
    let mut p = sb.spawn(&["https://example.com"]);
    let win = p.wait_main_window();
    sleep_ms(500);
    assert_ne!(banner_strip(&win), plain, "banner is drawn");
    // Re-click until hidden: an early click can land before the banner is interactive.
    let mut last_click = None;
    wait_for("banner hidden", 20, || {
        if banner_strip(&win) == plain {
            return Some(());
        }
        if last_click.is_none_or(|t: std::time::Instant| t.elapsed().as_millis() >= 1000) {
            click_banner(&win, 24.0); // "Later"
            last_click = Some(std::time::Instant::now());
        }
        None
    });
    assert!(
        sb.dir().join("update.json").exists(),
        "later keeps the cache"
    );
}

#[test]
fn picker_banner_skip_remembers_the_version() {
    let _g = serial();
    let sb = Sandbox::new(|a| a["CheckForUpdates"] = json!(true));
    cached_update(&sb);
    let mut p = sb.spawn(&["https://example.com"]);
    let win = p.wait_main_window();
    sleep_ms(500);
    let mut last_click = None;
    wait_for("skipped version saved", 20, || {
        let s: serde_json::Value = serde_json::from_slice(&sb.file("appsettings.json")).unwrap();
        if s["SkippedUpdateVersion"] == NEW {
            return Some(());
        }
        if last_click.is_none_or(|t: std::time::Instant| t.elapsed().as_millis() >= 1000) {
            click_banner(&win, 100.0); // "Skip this version"
            last_click = Some(std::time::Instant::now());
        }
        None
    });
    assert!(!sb.dir().join("update.json").exists());
}
