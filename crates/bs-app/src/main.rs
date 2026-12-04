// No console window in release builds; keep it in debug so println!/panics are visible.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let m = bs_win::memory::current();
    println!(
        "private={} working_set={}",
        m.private_bytes, m.working_set_bytes
    );
    println!("browser-selector {}", bs_core::version());
}
