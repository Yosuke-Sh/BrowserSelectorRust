// No console window in release builds; keep it in debug so println!/panics are visible.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod ipc;
mod logging;
mod picker;
mod time;
mod tray;

fn main() -> std::process::ExitCode {
    app::run()
}
