//! Update logic without I/O: release selection, version order, asset names, `SHA256SUMS.txt`,
//! the "is a check due" rule and the download URL policy. The network and the file
//! replacement live in `bs-app`.
//!
//! Release layout (see `.github/workflows/release.yml`), for tag `vX.Y.Z`:
//! - `browser-selector-X.Y.Z-x64.zip`: `browser-selector.exe` (what the updater installs; the
//!   licence files beside it are ignored)
//! - `BrowserSelectorRust-Setup-X.Y.Z.exe`: installer (fallback when the exe is not writable)
//! - `SHA256SUMS.txt`: `<hex>  <file name>` lines for the files above

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::Path;

/// `owner/repo` of the releases (override: env `BS_UPDATE_REPO`).
pub const DEFAULT_REPO: &str = "Yosuke-Sh/BrowserSelectorRust";
/// GitHub REST base (override: env `BS_UPDATE_API`, used by the tests).
pub const DEFAULT_API: &str = "https://api.github.com";
pub const SUMS_NAME: &str = "SHA256SUMS.txt";
pub const EXE_NAME: &str = "browser-selector.exe";
/// Upper bounds for what is read from the network.
pub const MAX_API_BYTES: u64 = 2 << 20;
pub const MAX_SUMS_BYTES: u64 = 64 << 10;
pub const MAX_ZIP_BYTES: u64 = 64 << 20;
pub const MAX_INSTALLER_BYTES: u64 = 128 << 20;

pub fn zip_name(version: &str) -> String {
    format!("browser-selector-{version}-x64.zip")
}

pub fn installer_name(version: &str) -> String {
    format!("BrowserSelectorRust-Setup-{version}.exe")
}

// ---------------------------------------------------------------- versions

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Ident {
    Num(u64), // numeric identifiers sort before alphanumeric ones (semver 2.0 rule 11)
    Alpha(String),
}

/// `MAJOR.MINOR.PATCH[-pre.release][+build]` with the SemVer 2.0 order. Written here instead of
/// pulling the `semver` crate: the order is about 30 lines and nothing else of it is needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<Ident>,
}

impl Version {
    /// Accepts a leading `v`/`V`; build metadata is ignored.
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim();
        let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
        let t = t.split('+').next()?;
        let (core, pre) = match t.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (t, None),
        };
        let mut nums = core.split('.').map(|n| n.parse::<u64>().ok());
        let core = [nums.next()??, nums.next()??, nums.next()??];
        if nums.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => p
                .split('.')
                .map(|id| match id.parse::<u64>() {
                    Ok(n) => Some(Ident::Num(n)),
                    Err(_) if !id.is_empty() => Some(Ident::Alpha(id.to_owned())),
                    Err(_) => None,
                })
                .collect::<Option<_>>()?,
        };
        Some(Self { core, pre })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater, // 1.0.0 > 1.0.0-rc.1
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre), // element-wise, shorter prefix first
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ---------------------------------------------------------------- releases

/// One release asset of the GitHub API (`/repos/{repo}/releases`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    pub size: u64,
}

/// The fields of a GitHub release that are used.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Release {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
    pub html_url: String,
    pub assets: Vec<Asset>,
}

/// A newer release and its assets (`None` when the release lacks them).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
    /// Tag without the `v` (`1.2.0`, `1.3.0-beta.1`).
    pub version: String,
    pub html_url: String,
    pub zip: Option<Asset>,
    pub installer: Option<Asset>,
    pub sums: Option<Asset>,
}

/// The newest release that is newer than `current`, not a draft, a prerelease only if
/// `include_prereleases`, and not the `skipped` version.
pub fn select_update(
    releases: &[Release],
    current: &Version,
    include_prereleases: bool,
    skipped: &str,
) -> Option<Update> {
    let skipped = Version::parse(skipped);
    let (_, release) = releases
        .iter()
        .filter(|r| !r.draft && (include_prereleases || !r.prerelease))
        .filter_map(|r| Some((Version::parse(&r.tag_name)?, r)))
        .filter(|(v, _)| v > current && (include_prereleases || !v.is_prerelease()))
        .filter(|(v, _)| skipped.as_ref() != Some(v))
        .max_by(|a, b| a.0.cmp(&b.0))?;
    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned();
    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .cloned()
    };
    Some(Update {
        zip: find(&zip_name(&version)),
        installer: find(&installer_name(&version)),
        sums: find(SUMS_NAME),
        html_url: release.html_url.clone(),
        version,
    })
}

// ---------------------------------------------------------------- checksums

/// `<64 hex>  <name>` lines (also `*name` binary-mode marks). Names are matched
/// case-insensitively, hashes lower-cased; the first line for a name wins.
pub fn parse_sums(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let Some((hash, name)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let name = name.trim().trim_start_matches('*');
        if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && !name.is_empty() {
            map.entry(name.to_ascii_lowercase())
                .or_insert_with(|| hash.to_ascii_lowercase());
        }
    }
    map
}

#[derive(Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// The sums file has no line for the file.
    Missing,
    Mismatch,
}

pub fn verify(
    sums: &HashMap<String, String>,
    name: &str,
    actual_hex: &str,
) -> Result<(), VerifyError> {
    match sums.get(&name.to_ascii_lowercase()) {
        None => Err(VerifyError::Missing),
        Some(h) if h.eq_ignore_ascii_case(actual_hex) => Ok(()),
        Some(_) => Err(VerifyError::Mismatch),
    }
}

/// Lower-case hex SHA-256 of a file (streamed).
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 << 10];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

// ---------------------------------------------------------------- schedule

/// Seconds since the epoch of `2026-10-25T04:43:45.5104933+00:00` (also `Z`, no fraction).
pub fn parse_iso8601(text: &str) -> Option<i64> {
    let t = text.trim();
    let (date, rest) = t.split_once(['T', ' '])?;
    let mut d = date.split('-').map(|n| n.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    let split = rest.find(['Z', 'z', '+']).or_else(|| rest.rfind('-'));
    let (time, zone) = split.map_or((rest, ""), |i| rest.split_at(i));
    let mut hms = time.split(':');
    let h: i64 = hms.next()?.parse().ok()?;
    let min: i64 = hms.next()?.parse().ok()?;
    let sec: i64 = hms.next().unwrap_or("0").split('.').next()?.parse().ok()?;
    let offset = match zone.as_bytes().first() {
        Some(&sign @ (b'+' | b'-')) => {
            let (oh, om) = zone[1..].split_once(':').unwrap_or((&zone[1..], "0"));
            let secs = oh.parse::<i64>().ok()? * 3600 + om.parse::<i64>().ok()? * 60;
            if sign == b'+' { secs } else { -secs }
        }
        _ => 0,
    };
    // days_from_civil (Howard Hinnant)
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + min * 60 + sec - offset)
}

/// True when the last check is older than `interval_hours` (at least 1), unknown, or in the
/// future (a clock that was set back must not stop the checks).
pub fn is_due(last_check: Option<&str>, interval_hours: i32, now_unix: i64) -> bool {
    let Some(last) = last_check.and_then(parse_iso8601) else {
        return true;
    };
    let interval = i64::from(interval_hours.max(1)) * 3600;
    last > now_unix || now_unix - last >= interval
}

// ---------------------------------------------------------------- URL policy

fn split_url(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None; // user:pass@host tricks
    }
    // `host:port`, `[::1]:port`
    let host = match authority.strip_prefix('[') {
        Some(v6) => &authority[..=v6.find(']')? + 1],
        None => authority.split(':').next()?,
    };
    Some((scheme, host))
}

fn is_loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

/// Download policy: HTTPS from GitHub (or the host of `api_base`); plain HTTP only when
/// `api_base` itself is a loopback `http://` address (the tests' fake server) and `url` is
/// on that same host.
pub fn url_allowed(url: &str, api_base: &str) -> bool {
    let Some((scheme, host)) = split_url(url) else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    let api = split_url(api_base).map(|(s, h)| (s, h.to_ascii_lowercase()));
    match scheme.to_ascii_lowercase().as_str() {
        "https" => {
            host == "github.com"
                || host == "api.github.com"
                || host.ends_with(".githubusercontent.com")
                || api.is_some_and(|(s, h)| s == "https" && h == host)
        }
        "http" => api.is_some_and(|(s, h)| s == "http" && is_loopback(&h) && h == host),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn version_order_follows_semver() {
        let order = [
            "0.9.9",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.2.0",
            "1.10.0",
            "2.0.0",
        ];
        for pair in order.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        assert_eq!(v("v1.2.3+build5"), v("1.2.3"));
        assert_eq!(v("1.0.0").cmp(&v("1.0.0")), Ordering::Equal);
    }

    #[test]
    fn bad_versions_are_rejected() {
        for bad in [
            "", "v", "1.2", "1.2.3.4", "a.b.c", "1.2.3-", "1.2.-1", "1..3",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    fn release(tag: &str, pre: bool, draft: bool) -> Release {
        let ver = tag.trim_start_matches('v');
        let asset = |n: String| Asset {
            name: n,
            url: "https://github.com/x".into(),
            size: 1,
        };
        Release {
            tag_name: tag.into(),
            prerelease: pre,
            draft,
            html_url: format!("https://github.com/o/r/releases/tag/{tag}"),
            assets: vec![
                asset(zip_name(ver)),
                asset(installer_name(ver)),
                asset(SUMS_NAME.into()),
            ],
        }
    }

    #[test]
    fn selection_picks_newest_allowed_release() {
        let rels = [
            release("v1.0.0", false, false),
            release("v1.3.0", false, true), // draft
            release("v1.2.0", false, false),
            release("v1.4.0-beta.1", true, false),
            release("garbage", false, false),
        ];
        let cur = v("1.0.0");
        let pick = |pre, skip: &str| select_update(&rels, &cur, pre, skip).map(|u| u.version);
        assert_eq!(pick(false, ""), Some("1.2.0".into()));
        assert_eq!(pick(true, ""), Some("1.4.0-beta.1".into()));
        assert_eq!(pick(false, "v1.2.0"), None);
        assert_eq!(pick(false, "1.2.0"), None);
        assert_eq!(pick(true, "1.4.0-beta.1"), Some("1.2.0".into()));
        assert_eq!(select_update(&rels, &v("1.2.0"), false, ""), None);
        assert_eq!(select_update(&[], &cur, true, ""), None);
    }

    #[test]
    fn unflagged_prerelease_tag_needs_opt_in() {
        let rels = [release("v2.0.0-rc.1", false, false)];
        assert!(select_update(&rels, &v("1.0.0"), false, "").is_none());
        assert!(select_update(&rels, &v("1.0.0"), true, "").is_some());
    }

    #[test]
    fn release_candidate_updates_to_the_final_version() {
        let rels = [
            release("v1.0.0-rc.1", true, false),
            release("v1.0.0", false, false),
        ];
        let u = select_update(&rels, &v("1.0.0-rc.1"), false, "").unwrap();
        assert_eq!(u.version, "1.0.0");
        assert_eq!(u.zip.unwrap().name, "browser-selector-1.0.0-x64.zip");
        // Never back to the candidate, even with prereleases on.
        assert_eq!(select_update(&rels, &v("1.0.0"), true, ""), None);
    }

    #[test]
    fn update_finds_assets_by_name() {
        let u = select_update(&[release("v1.2.0", false, false)], &v("1.0.0"), false, "").unwrap();
        assert_eq!(u.zip.unwrap().name, "browser-selector-1.2.0-x64.zip");
        assert_eq!(
            u.installer.unwrap().name,
            "BrowserSelectorRust-Setup-1.2.0.exe"
        );
        assert_eq!(u.sums.unwrap().name, SUMS_NAME);
        let mut bare = release("v1.2.0", false, false);
        bare.assets.clear();
        let u = select_update(&[bare], &v("1.0.0"), false, "").unwrap();
        assert!(u.zip.is_none() && u.sums.is_none());
    }

    #[test]
    fn github_json_parses() {
        let json = r#"[{"tag_name":"v1.2.0","draft":false,"prerelease":false,"html_url":"h",
            "assets":[{"name":"a.zip","browser_download_url":"https://github.com/a.zip","size":5,"x":1}],"other":2}]"#;
        let rels: Vec<Release> = serde_json::from_str(json).unwrap();
        assert_eq!(rels[0].assets[0].url, "https://github.com/a.zip");
        assert_eq!(rels[0].assets[0].size, 5);
    }

    const H1: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const H2: &str = "ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789";

    #[test]
    fn sums_parse_and_verify() {
        let text = format!(
            "{H1}  browser-selector-1.2.0-x64.zip\r\n{H2} *Setup.exe\nnot a line\n{H1}\nzz  x\n\
             {H2}  browser-selector-1.2.0-x64.zip\n"
        );
        let sums = parse_sums(&text);
        assert_eq!(sums.len(), 2);
        let zip = "Browser-Selector-1.2.0-x64.ZIP";
        assert_eq!(verify(&sums, zip, H1), Ok(())); // first line wins, case-insensitive
        assert_eq!(verify(&sums, zip, &H1.to_uppercase()), Ok(()));
        assert_eq!(verify(&sums, zip, H2), Err(VerifyError::Mismatch));
        assert_eq!(verify(&sums, "Setup.exe", &H2.to_lowercase()), Ok(()));
        assert_eq!(verify(&sums, "other.zip", H1), Err(VerifyError::Missing));
        assert_eq!(verify(&parse_sums(""), "a", H1), Err(VerifyError::Missing));
    }

    #[test]
    fn sha256_of_a_file() {
        let path = std::env::temp_dir().join(format!("bs-sha-{}", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let got = sha256_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            got,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn iso8601_parsing() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601("2026-10-25T04:43:45.5104933+00:00"),
            Some(1_792_903_425)
        );
        assert_eq!(
            parse_iso8601("2026-10-25T13:43:45+09:00"),
            Some(1_792_903_425)
        );
        assert_eq!(
            parse_iso8601("2026-10-24T23:43:45-05:00"),
            Some(1_792_903_425)
        );
        assert_eq!(parse_iso8601("nonsense"), None);
        assert_eq!(parse_iso8601("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn due_rule() {
        let now = parse_iso8601("2026-10-26T00:00:00Z").unwrap();
        let last = Some("2026-10-25T04:43:45.5104933+00:00"); // 19.3 h ago
        assert!(!is_due(last, 24, now));
        assert!(is_due(last, 19, now));
        assert!(is_due(last, 0, now), "interval is at least 1 hour");
        assert!(is_due(None, 24, now));
        assert!(is_due(Some("garbage"), 24, now));
        assert!(
            is_due(Some("2030-01-01T00:00:00Z"), 24, now),
            "future stamp"
        );
        assert!(!is_due(Some("2026-10-25T23:30:00Z"), 1, now));
    }

    #[test]
    fn url_policy() {
        let api = "https://api.github.com";
        for ok in [
            "https://github.com/o/r/releases/download/v1/a.zip",
            "https://objects.githubusercontent.com/x",
            "HTTPS://GitHub.com/x",
        ] {
            assert!(url_allowed(ok, api), "{ok}");
        }
        for bad in [
            "http://github.com/x",
            "https://evil.com/x",
            "https://github.com.evil.com/x",
            "https://evilgithubusercontent.com/x",
            "https://user@github.com/x",
            "ftp://github.com/x",
            "http://127.0.0.1:1/x",
            "file:///c:/x",
            "github.com/x",
        ] {
            assert!(!url_allowed(bad, api), "{bad}");
        }
        let local = "http://127.0.0.1:8080";
        assert!(url_allowed("http://127.0.0.1:8080/dl/a.zip", local));
        assert!(url_allowed("http://127.0.0.1:9/dl/a.zip", local)); // same host, other port
        assert!(!url_allowed("http://localhost:8080/x", local));
        assert!(!url_allowed("http://example.com/x", local));
        assert!(!url_allowed("http://example.com/x", "http://example.com"));
        assert!(!url_allowed(
            "http://127.0.0.1:8080/x",
            "https://api.github.com"
        ));
    }
}
