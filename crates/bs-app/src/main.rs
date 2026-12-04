// No console window in release builds; keep it in debug so println!/panics are visible.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let (private, working_set) = bs_win::memory::usage();
    println!("private={private} working_set={working_set}");
    println!("browser-selector {}", bs_core::version());
}
