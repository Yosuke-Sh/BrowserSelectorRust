//! Windows API wrappers. All `unsafe` code lives in this crate; the public API is safe.

pub mod autostart;
pub mod browser_registration;
pub mod default_apps;
pub mod dwm;
pub mod file_dialog;
pub mod icon;
pub mod launch;
pub mod memory;
pub mod message_box;
pub mod monitor;
pub mod protocol;
mod reg;
pub mod registry;
pub mod shell;
pub mod single_instance;
pub mod theme;
pub mod uninstall;
pub mod window;
