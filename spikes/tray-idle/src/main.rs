// Spike 3a: tray icon + Slint event loop with NO window. Prints memory after 3 s, then quits.
use std::time::Duration;
use tray_icon::{Icon, TrayIconBuilder};

fn report(label: &str) {
    let (private, ws) = bs_win::memory::usage();
    println!(
        "{label}: private={:.1}MB workingset={:.1}MB pid={}",
        private as f64 / 1048576.0,
        ws as f64 / 1048576.0,
        std::process::id()
    );
}

fn main() {
    report("start");
    // 32x32 solid blue icon, RGBA
    let rgba: Vec<u8> = (0..32 * 32).flat_map(|_| [30, 120, 255, 255]).collect();
    let icon = Icon::from_rgba(rgba, 32, 32).unwrap();
    let _tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("spike")
        .build()
        .unwrap();
    report("tray created");

    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(3));
        report("idle after 3s (with window-less event loop)");
        bs_win::memory::trim_working_set();
        std::thread::sleep(Duration::from_secs(1));
        report("idle after trim +1s");
        // 10 more seconds so Get-Process can be sampled from outside
        std::thread::sleep(Duration::from_secs(5));
        slint::quit_event_loop().ok();
    });
    // Keeps running with no windows, until quit_event_loop().
    slint::run_event_loop_until_quit().unwrap();
}
