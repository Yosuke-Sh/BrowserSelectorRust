//! UTC wall-clock time without a date/time dependency (only formatting is needed).

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub nanos: u32,
}

pub fn utc_now() -> DateTime {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    from_unix(d.as_secs() as i64, d.subsec_nanos())
}

/// Seconds since 1970-01-01 to calendar fields (Howard Hinnant's `civil_from_days`).
pub fn from_unix(secs: i64, nanos: u32) -> DateTime {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // day of era
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    DateTime {
        year,
        month,
        day,
        hour: rem / 3600,
        minute: rem % 3600 / 60,
        second: rem % 60,
        nanos,
    }
}

impl DateTime {
    /// `2026-10-25T04:43:45.5104933+00:00`, the format .NET wrote into the JSON files.
    pub fn iso8601(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:07}+00:00",
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            self.nanos / 100
        )
    }

    /// `2026-10-25 04:43:45.510` (log line prefix).
    pub fn log_stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            self.nanos / 1_000_000
        )
    }

    /// `20261025`, for log file names.
    pub fn date_stamp(&self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_known_instants() {
        assert_eq!(
            from_unix(0, 0).iso8601(),
            "1970-01-01T00:00:00.0000000+00:00"
        );
        assert_eq!(
            from_unix(1_700_000_000, 123_456_700).iso8601(),
            "2023-11-14T22:13:20.1234567+00:00"
        );
        // Leap day, and a date before 1970.
        assert_eq!(from_unix(1_709_164_800, 0).date_stamp(), "20240229");
        assert_eq!(from_unix(-86_400, 0).date_stamp(), "19691231");
    }

    #[test]
    fn formats_for_logs() {
        let t = from_unix(1_700_000_000, 5_000_000);
        assert_eq!(t.log_stamp(), "2023-11-14 22:13:20.005");
        assert!(utc_now().year >= 2026);
    }
}
