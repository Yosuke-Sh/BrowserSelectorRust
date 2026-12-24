//! The dummy browser of the tests, compiled by `common::recorder_exe`: writes its last argument
//! (the URL) into `BS_RECORD_DIR`. GUI subsystem, so launching it never opens a terminal
//! window. cmd.exe would do both of that and mangle `%` and `&`.
#![windows_subsystem = "windows"]

use std::time::{Duration, Instant, UNIX_EPOCH};

fn main() {
    let dir = std::env::var_os("BS_RECORD_DIR").map(std::path::PathBuf::from);
    let (Some(dir), Some(url)) = (dir, std::env::args().skip(1).last()) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let id = std::process::id();
    let tmp = dir.join(format!("{id}.tmp"));
    std::fs::write(&tmp, url).unwrap();
    let nanos = UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let done = dir.join(format!("{nanos}-{id}.url"));
    // A virus scanner may hold the new file for a moment.
    let start = Instant::now();
    while std::fs::rename(&tmp, &done).is_err() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
}
