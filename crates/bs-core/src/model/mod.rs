//! Settings models. JSON layout is compatible with the WPF version
//! (PascalCase keys, enums as numbers, colors as `{"A","R","G","B"}`).

mod app_settings;
mod browser;
mod color;
mod log_settings;
mod url_rule;
mod visual_settings;

pub use app_settings::{AppSettings, BackdropMode, ThemeMode};
pub use browser::{Browser, BrowserType};
pub use color::Color;
pub use log_settings::{LogLevel, LogSettings};
pub use url_rule::UrlRule;
pub use visual_settings::{GradientDirection, TileElevationStyle, VisualSettings};

/// C# `DateTime.MinValue` as written by System.Text.Json.
pub(crate) const DATE_MIN: &str = "0001-01-01T00:00:00";

/// Current UTC time as an ISO-8601 string (dates are kept as strings; no date math is needed).
pub fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_utc(secs)
}

/// Formats Unix seconds as `YYYY-MM-DDTHH:MM:SSZ` (civil-from-days algorithm).
fn format_utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s) = (rem / 3_600, rem % 3_600 / 60, rem % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_instants() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(951_782_400 + 86_399), "2000-02-29T23:59:59Z");
        assert_eq!(format_utc(1_796_346_123), "2026-12-04T01:02:03Z");
    }
}
