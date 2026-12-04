//! Update I/O: ask GitHub for releases, download + verify, replace the running exe.
//! No async runtime and nothing resident: callers run these on a short-lived thread, and the
//! HTTP agent (with its TLS state) lives only for one call.
//!
//! The updater installs `browser-selector.exe` from the release zip. Trust anchor: the
//! SHA-256 in `SHA256SUMS.txt` of the same release (the exe is not code-signed). A missing
//! sums file or a mismatch deletes the download and aborts.

use bs_core::model::AppSettings;
use bs_core::update::{self, Asset, Release, Update, Version};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Largest exe accepted from the zip.
const MAX_EXE_BYTES: u64 = 200 << 20;

/// Where releases come from (env `BS_UPDATE_REPO` / `BS_UPDATE_API`, for tests and forks).
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub api: String,
    pub repo: String,
}

impl Endpoint {
    pub fn from_env() -> Self {
        let var = |name: &str, default: &str| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().trim_end_matches('/').to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.to_owned())
        };
        Self {
            api: var("BS_UPDATE_API", update::DEFAULT_API),
            repo: var("BS_UPDATE_REPO", update::DEFAULT_REPO),
        }
    }
}

#[derive(Debug)]
pub enum Failure {
    /// Hash mismatch or no hash to compare with: the download was deleted.
    Checksum,
    Other(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Checksum => f.write_str("checksum verification failed"),
            Self::Other(e) => f.write_str(e),
        }
    }
}

impl<E: std::error::Error> From<E> for Failure {
    fn from(e: E) -> Self {
        Self::Other(e.to_string())
    }
}

fn other(msg: impl Into<String>) -> Failure {
    Failure::Other(msg.into())
}

/// `%LOCALAPPDATA%\BrowserSelectorRust\updates`.
pub fn updates_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("BrowserSelectorRust")
        .join("updates")
}

fn agent(ep: &Endpoint) -> ureq::Agent {
    // Plain http is only possible for a loopback API (`url_allowed` checks every URL).
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .https_only(!ep.api.starts_with("http://"))
        .user_agent("BrowserSelectorRust-Updater")
        .build()
        .into()
}

/// GET with the URL policy applied; the body is read by the caller with a size limit.
fn get(ep: &Endpoint, agent: &ureq::Agent, url: &str, json: bool) -> Result<ureq::Body, Failure> {
    if !update::url_allowed(url, &ep.api) {
        return Err(other(format!("URL not allowed: {url}")));
    }
    let mut req = agent.get(url);
    if json {
        req = req.header("Accept", "application/vnd.github+json");
    }
    // A 403/429 (rate limit) or any other status is an error here; the caller only logs it.
    Ok(req.call()?.into_body())
}

/// The release newer than this exe, if any. `honor_skip`: the automatic check does not
/// report the version the user skipped; "check now" does.
pub fn check(ep: &Endpoint, s: &AppSettings, honor_skip: bool) -> Result<Option<Update>, Failure> {
    let url = format!("{}/repos/{}/releases?per_page=20", ep.api, ep.repo);
    let body = get(ep, &agent(ep), &url, true)?
        .into_with_config()
        .limit(update::MAX_API_BYTES)
        .read_to_vec()?;
    let releases: Vec<Release> = serde_json::from_slice(&body)?;
    let current = Version::parse(bs_core::version()).ok_or_else(|| other("bad own version"))?;
    let skipped = if honor_skip {
        s.skipped_update_version.as_str()
    } else {
        ""
    };
    Ok(update::select_update(
        &releases,
        &current,
        s.include_prereleases,
        skipped,
    ))
}

/// Downloads `asset` into `dir` and checks it against the release's `SHA256SUMS.txt`.
/// On any failure the file is deleted.
fn fetch_verified(
    ep: &Endpoint,
    agent: &ureq::Agent,
    update: &Update,
    asset: &Asset,
    max: u64,
    dir: &Path,
) -> Result<PathBuf, Failure> {
    let sums_asset = update.sums.as_ref().ok_or(Failure::Checksum)?;
    let sums_text = get(ep, agent, &sums_asset.url, false)?
        .into_with_config()
        .limit(update::MAX_SUMS_BYTES)
        .read_to_string()?;
    let sums = update::parse_sums(&sums_text);
    // Only the last component: the name comes from the network.
    let name = Path::new(&asset.name)
        .file_name()
        .ok_or_else(|| other("bad asset name"))?;
    fs::create_dir_all(dir)?;
    let path = dir.join(name);
    let result = (|| -> Result<(), Failure> {
        let mut reader = get(ep, agent, &asset.url, false)?
            .into_with_config()
            .limit(max)
            .reader();
        io::copy(&mut reader, &mut File::create(&path)?)?;
        let hash = update::sha256_file(&path)?;
        update::verify(&sums, &asset.name, &hash).map_err(|e| {
            log::warn!("{}: {e:?}", asset.name);
            Failure::Checksum
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result.map(|()| path)
}

/// Copies `browser-selector.exe` out of the verified zip.
fn extract_exe(zip_path: &Path, dest: &Path) -> Result<(), Failure> {
    let mut archive = zip::ZipArchive::new(File::open(zip_path)?)?;
    let entry = archive.by_name(update::EXE_NAME)?;
    let mut out = File::create(dest)?;
    // The declared size can lie; the cap is on what is actually written.
    let written = io::copy(&mut entry.take(MAX_EXE_BYTES + 1), &mut out)?;
    drop(out);
    let mut magic = [0u8; 2];
    File::open(dest)?.read_exact(&mut magic)?;
    if written > MAX_EXE_BYTES || &magic != b"MZ" {
        return Err(other("the zip does not contain a valid exe"));
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The running exe was replaced: restart it.
    Replaced,
    /// The installer was started; the app should exit so it can replace the files.
    InstallerStarted,
    /// Nothing could be installed automatically; the release page was opened.
    ReleasePageOpened,
}

/// Downloads, verifies and installs `update`. When the exe cannot be replaced (typically
/// Program Files without write access) it runs the verified installer with `/SILENT`, or
/// else opens the release page. The old exe is untouched unless the replacement succeeded.
pub fn apply(ep: &Endpoint, update: &Update, dir: &Path) -> Result<Outcome, Failure> {
    let _ = fs::remove_dir_all(dir); // leftovers of earlier attempts
    let agent = agent(ep);
    let result = install(ep, &agent, update, dir);
    let _ = fs::remove_dir_all(dir);
    result
}

fn install(
    ep: &Endpoint,
    agent: &ureq::Agent,
    update: &Update,
    dir: &Path,
) -> Result<Outcome, Failure> {
    if let Some(zip) = &update.zip {
        let zip_path = fetch_verified(ep, agent, update, zip, update::MAX_ZIP_BYTES, dir)?;
        let new_exe = dir.join("new-browser-selector.exe");
        extract_exe(&zip_path, &new_exe)?;
        match self_replace::self_replace(&new_exe) {
            Ok(()) => return Ok(Outcome::Replaced),
            Err(e) => log::warn!("could not replace the running exe ({e}); trying the installer"),
        }
    }
    if let Some(installer) = &update.installer {
        let path = fetch_verified(
            ep,
            agent,
            update,
            installer,
            update::MAX_INSTALLER_BYTES,
            dir,
        )?;
        // Per-machine installers need elevation: a plain spawn then fails (error 740) and
        // the shell asks for it instead. The installer must outlive `dir`, so it is copied.
        let keep = std::env::temp_dir().join(path.file_name().unwrap_or_default());
        fs::copy(&path, &keep)?;
        let started = std::process::Command::new(&keep)
            .arg("/SILENT")
            .spawn()
            .map(drop)
            .or_else(|_| bs_win::shell::open(&keep.to_string_lossy()));
        if started.is_ok() {
            return Ok(Outcome::InstallerStarted);
        }
    }
    if !update::url_allowed(&update.html_url, &ep.api) {
        return Err(other("release page URL not allowed"));
    }
    bs_win::shell::open(&update.html_url)?;
    Ok(Outcome::ReleasePageOpened)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_dir_is_under_localappdata_name() {
        assert!(updates_dir().ends_with(r"BrowserSelectorRust\updates"));
    }
}
