//! Tray icon: Slint's built-in `SystemTrayIcon` (see `ui/tray.slint`). Dropping the value
//! removes the icon.

use crate::app;
use bs_core::i18n::I18n;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::ui::Tray;

/// The icon is read from the exe's own resources (the same one Explorer shows).
fn app_icon() -> Image {
    let exe = std::env::current_exe().unwrap_or_default();
    bs_win::icon::extract(&exe.to_string_lossy(), 0)
        .map(|i| {
            Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &i.pixels, i.width, i.height,
            ))
        })
        .unwrap_or_default()
}

pub fn create(i18n: &I18n) -> Result<Tray, slint::PlatformError> {
    let tray = Tray::new()?;
    tray.set_tray_icon(app_icon());
    tray.set_tray_tooltip("BrowserSelector".into());
    tray.set_open_text(i18n.get("TrayMenu.Show").into());
    tray.set_settings_text(i18n.get("TrayMenu.Settings").into());
    tray.set_exit_text(i18n.get("TrayMenu.Exit").into());
    tray.on_open(app::open_from_tray);
    tray.on_settings(app::open_settings);
    tray.on_exit(|| {
        let _ = slint::quit_event_loop();
    });
    Ok(tray)
}
