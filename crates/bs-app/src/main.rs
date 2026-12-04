// No console window in release builds; keep it in debug so println!/panics are visible.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod integration;
mod ipc;
mod logging;
mod picker;
mod settings;
mod time;
mod tray;
mod ui;
mod update;
mod update_ui;

fn main() -> std::process::ExitCode {
    app::run()
}
