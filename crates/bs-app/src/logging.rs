//! Minimal file logger behind the `log` facade. One file per UTC day, appended line by line.

use crate::time::{self, DateTime};
use bs_core::model::{AppSettings, LogLevel, LogSettings};
use log::{LevelFilter, Log, Metadata, Record};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct FileLogger {
    level: LevelFilter,
    file: Mutex<File>,
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_line(&time::utc_now(), record.level(), &record.args().to_string());
        if let Ok(mut file) = self.file.lock() {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {}
}

fn format_line(now: &DateTime, level: log::Level, message: &str) -> String {
    format!("[{}] [{level}] {message}\n", now.log_stamp())
}

fn level_filter(level: LogLevel) -> LevelFilter {
    match level {
        LogLevel::Trace => LevelFilter::Trace,
        LogLevel::Debug => LevelFilter::Debug,
        LogLevel::Information => LevelFilter::Info,
        LogLevel::Warning => LevelFilter::Warn,
        LogLevel::Error | LogLevel::Critical => LevelFilter::Error,
    }
}

/// `<dir>\<prefix>_<yyyyMMdd>.<suffix>`. `LogOutputFolder` is deliberately ignored: imported
/// legacy settings point at the WPF app's folder, and the two apps must not share log files.
fn log_path(settings: &LogSettings, dir: &Path, now: &DateTime) -> PathBuf {
    dir.join(format!(
        "{}_{}.{}",
        settings.log_file_prefix,
        now.date_stamp(),
        settings.log_file_suffix
    ))
}

/// Starts logging if both `EnableLogging` flags (appsettings and logsettings) allow it, or if
/// `force` is set (`--debug-mem` must be able to write its numbers). Failures are silent:
/// logging must never stop the picker from starting.
pub fn init(app: &AppSettings, settings: &LogSettings, dir: &Path, force: bool) {
    let enabled = force || (app.enable_logging && settings.enable_logging);
    if !enabled || !settings.enable_file_logging && !force {
        return;
    }
    let mut level = level_filter(settings.log_level);
    if force {
        level = level.max(LevelFilter::Info);
    }
    let path = log_path(settings, dir, &time::utc_now());
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let logger = FileLogger {
        level,
        file: Mutex::new(file),
    };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(level);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_format() {
        let t = time::from_unix(1_700_000_000, 0);
        assert_eq!(
            format_line(&t, log::Level::Warn, "hi"),
            "[2023-11-14 22:13:20.000] [WARN] hi\n"
        );
    }

    #[test]
    fn levels_map() {
        assert_eq!(level_filter(LogLevel::Information), LevelFilter::Info);
        assert_eq!(level_filter(LogLevel::Critical), LevelFilter::Error);
    }

    #[test]
    fn path_ignores_configured_folder() {
        let t = time::from_unix(1_700_000_000, 0);
        let s = LogSettings {
            log_output_folder: r"D:\x".into(),
            ..LogSettings::default()
        };
        assert_eq!(
            log_path(&s, Path::new(r"C:\logs"), &t),
            Path::new(r"C:\logs\BrowserSelector_20231114.log")
        );
    }
}
