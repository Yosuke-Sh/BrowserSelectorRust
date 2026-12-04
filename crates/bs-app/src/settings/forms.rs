//! General / Visual / Log / Update tabs: copying settings into the Slint globals and back.
//! The index <-> enum mappings and the color handling are plain functions with tests.

use super::{Shared, State, open_log_folder, with};
use crate::ui::{ColorEntry, GeneralData, LogData, SettingsWindow, UpdateData, VisualData};
use bs_core::i18n::{I18n, supported_cultures};
use bs_core::model::{
    AppSettings, BackdropMode, Color, GradientDirection, LogLevel, LogSettings, ThemeMode,
    TileElevationStyle, VisualSettings,
};
use bs_core::settings_edit::{self, Invalid};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

// ---------------------------------------------------------------- pure helpers

fn theme_from(i: i32) -> ThemeMode {
    match i {
        0 => ThemeMode::Light,
        1 => ThemeMode::Dark,
        _ => ThemeMode::System,
    }
}

fn backdrop_from(i: i32) -> BackdropMode {
    match i {
        1 => BackdropMode::Acrylic,
        2 => BackdropMode::MicaAlt,
        3 => BackdropMode::SolidTranslucent,
        4 => BackdropMode::Opaque,
        _ => BackdropMode::Mica,
    }
}

fn elevation_from(i: i32) -> TileElevationStyle {
    match i {
        0 => TileElevationStyle::None,
        2 => TileElevationStyle::Bevel,
        3 => TileElevationStyle::Outline,
        _ => TileElevationStyle::Shadow,
    }
}

fn direction_from(i: i32) -> GradientDirection {
    match i {
        1 => GradientDirection::Horizontal,
        2 => GradientDirection::Diagonal,
        _ => GradientDirection::Vertical,
    }
}

fn level_from(i: i32) -> LogLevel {
    match i {
        0 => LogLevel::Trace,
        1 => LogLevel::Debug,
        3 => LogLevel::Warning,
        4 => LogLevel::Error,
        5 => LogLevel::Critical,
        _ => LogLevel::Information,
    }
}

/// Name stored in `appsettings.json`'s `LogLevel` string.
fn level_name(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Trace => "Trace",
        LogLevel::Debug => "Debug",
        LogLevel::Information => "Information",
        LogLevel::Warning => "Warning",
        LogLevel::Error => "Error",
        LogLevel::Critical => "Critical",
    }
}

/// Writes `value` into `field` only if it differs after rounding, so values the spin box
/// cannot show (like 491.5) survive a Save unchanged.
fn set_number(field: &mut f64, value: i32) {
    if field.round() as i32 != value {
        *field = f64::from(value);
    }
}

/// Same for fractions stored as 0..1 but edited as percent.
fn set_percent(field: &mut f64, percent: i32) {
    if (*field * 100.0).round() as i32 != percent {
        *field = f64::from(percent) / 100.0;
    }
}

/// The color fields, in the order shown. The indices match `color_slots`.
const COLOR_LABELS: [&str; 7] = [
    "Settings.Display.BackgroundColor",
    "Settings.Display.GradientStartColor",
    "Settings.Display.GradientEndColor",
    "Settings.Display.ButtonBackgroundColor",
    "Settings.Display.ButtonTextColor",
    "Settings.Display.FocusColor",
    "Settings.Display.MessageTextColor",
];

fn color_slots(v: &mut VisualSettings) -> [&mut Color; 7] {
    [
        &mut v.background_color,
        &mut v.gradient_start_color,
        &mut v.gradient_end_color,
        &mut v.browser_button_background_color,
        &mut v.browser_button_foreground_color,
        &mut v.focus_color,
        &mut v.message_text_color,
    ]
}

/// Parses all texts first, then writes; nothing changes if any is invalid.
fn apply_colors(v: &mut VisualSettings, texts: &[String]) -> Result<(), Invalid> {
    let parsed: Vec<Color> = texts
        .iter()
        .map(|t| Color::parse_hex(t).ok_or(Invalid::Color))
        .collect::<Result<_, _>>()?;
    for (slot, color) in color_slots(v).into_iter().zip(parsed) {
        // Keep the stored value when the text still means the same color.
        if *slot != color {
            *slot = color;
        }
    }
    Ok(())
}

fn to_slint(c: Color) -> slint::Color {
    slint::Color::from_argb_u8(c.a, c.r, c.g, c.b)
}

fn color_entry(label: &str, text: &str) -> ColorEntry {
    let parsed = Color::parse_hex(text);
    ColorEntry {
        label: label.into(),
        text: text.into(),
        swatch: parsed.map_or(slint::Color::from_argb_u8(0, 0, 0, 0), to_slint),
        valid: parsed.is_some(),
    }
}

fn color_entries(v: &VisualSettings, i18n: &I18n) -> Vec<ColorEntry> {
    let mut v = v.clone();
    color_slots(&mut v)
        .into_iter()
        .zip(COLOR_LABELS)
        .map(|(c, label)| color_entry(i18n.get(label), &c.to_hex()))
        .collect()
}

// ---------------------------------------------------------------- window <-> settings

pub fn load(ui: &SettingsWindow, st: &State) {
    let (a, v, l) = (&st.app, &st.visual, &st.log);

    let g = ui.global::<GeneralData>();
    g.set_language_index(
        supported_cultures()
            .position(|c| c.eq_ignore_ascii_case(&a.language))
            .unwrap_or(0) as i32,
    );
    g.set_theme_index(a.theme_mode as i32);
    g.set_always_resident(a.always_resident_in_tray);
    g.set_close_after_rule(a.close_after_url_rule_match);
    g.set_default_delay(a.default_delay);
    g.set_always_on_top(a.always_on_top);
    g.set_show_title_bar(a.show_title_bar);
    g.set_enable_glass(a.enable_glass_effect);
    g.set_backdrop_index(a.backdrop_mode as i32);
    g.set_window_opacity((a.window_opacity * 100.0).round() as i32);
    g.set_corner_radius(a.window_corner_radius.round() as i32);
    g.set_protocol_name(a.custom_protocol.as_str().into());
    g.set_register_protocol(a.register_protocol);
    // The registry is the truth (the user or another tool may have changed it).
    g.set_start_with_windows(bs_win::autostart::is_registered(
        &crate::integration::reg_name(),
    ));

    let d = ui.global::<VisualData>();
    d.set_window_width(v.initial_window_width.round() as i32);
    d.set_window_height(v.initial_window_height.round() as i32);
    d.set_tile_width(v.browser_button_width.round() as i32);
    d.set_tile_height(v.browser_button_height.round() as i32);
    d.set_icon_size(v.browser_icon_size.round() as i32);
    d.set_icon_scale((v.icon_scale * 100.0).round() as i32);
    d.set_corner_radius(v.browser_button_corner_radius.round() as i32);
    d.set_button_opacity((v.browser_button_opacity * 100.0).round() as i32);
    d.set_elevation_index(v.tile_elevation_style as i32);
    d.set_show_name(v.show_browser_name);
    d.set_show_url(v.show_url_input);
    d.set_show_logo(v.show_logo);
    d.set_show_focus(v.show_focus_indicator);
    d.set_use_gradient(v.use_background_gradient);
    d.set_gradient_index(v.gradient_direction as i32);
    d.set_focus_thickness(v.focus_thickness.round() as i32);
    d.set_colors(ModelRc::new(VecModel::from(color_entries(v, &st.i18n))));

    let g = ui.global::<LogData>();
    g.set_enabled(l.enable_logging);
    g.set_level_index(l.log_level as i32);

    let u = ui.global::<UpdateData>();
    u.set_check(a.check_for_updates);
    u.set_interval_hours(a.update_check_interval);
    u.set_prereleases(a.include_prereleases);
}

/// Copies the form values into the settings structs. Fails (touching nothing) on bad colors
/// or a bad protocol name.
pub fn read(
    ui: &SettingsWindow,
    a: &mut AppSettings,
    v: &mut VisualSettings,
    l: &mut LogSettings,
) -> Result<(), Invalid> {
    let d = ui.global::<VisualData>();
    let texts: Vec<String> = d.get_colors().iter().map(|c| c.text.to_string()).collect();
    apply_colors(v, &texts)?;

    let g = ui.global::<GeneralData>();
    let protocol = g.get_protocol_name().trim().to_owned();
    if g.get_register_protocol() {
        settings_edit::validate_protocol(&protocol)?;
    }

    a.language = supported_cultures()
        .nth(g.get_language_index().max(0) as usize)
        .unwrap_or("en-US")
        .to_owned();
    a.theme_mode = theme_from(g.get_theme_index());
    a.always_resident_in_tray = g.get_always_resident();
    a.close_after_url_rule_match = g.get_close_after_rule();
    a.default_delay = g.get_default_delay();
    a.always_on_top = g.get_always_on_top();
    a.show_title_bar = g.get_show_title_bar();
    a.enable_glass_effect = g.get_enable_glass();
    a.backdrop_mode = backdrop_from(g.get_backdrop_index());
    set_percent(&mut a.window_opacity, g.get_window_opacity());
    set_number(&mut a.window_corner_radius, g.get_corner_radius());
    a.register_protocol = g.get_register_protocol();
    a.start_with_windows = g.get_start_with_windows();
    if !protocol.is_empty() {
        a.custom_protocol = protocol;
    }

    set_number(&mut v.initial_window_width, d.get_window_width());
    set_number(&mut v.initial_window_height, d.get_window_height());
    set_number(&mut v.browser_button_width, d.get_tile_width());
    set_number(&mut v.browser_button_height, d.get_tile_height());
    set_number(&mut v.browser_icon_size, d.get_icon_size());
    set_percent(&mut v.icon_scale, d.get_icon_scale());
    set_number(&mut v.browser_button_corner_radius, d.get_corner_radius());
    set_percent(&mut v.browser_button_opacity, d.get_button_opacity());
    v.tile_elevation_style = elevation_from(d.get_elevation_index());
    v.show_browser_name = d.get_show_name();
    v.show_url_input = d.get_show_url();
    v.show_logo = d.get_show_logo();
    v.show_focus_indicator = d.get_show_focus();
    v.use_background_gradient = d.get_use_gradient();
    v.gradient_direction = direction_from(d.get_gradient_index());
    set_number(&mut v.focus_thickness, d.get_focus_thickness());

    let g = ui.global::<LogData>();
    l.enable_logging = g.get_enabled();
    l.log_level = level_from(g.get_level_index());
    // The WPF app keeps both flags in sync (appsettings.json mirrors them).
    a.enable_logging = l.enable_logging;
    a.log_level = level_name(l.log_level).to_owned();

    let u = ui.global::<UpdateData>();
    a.check_for_updates = u.get_check();
    a.update_check_interval = u.get_interval_hours();
    a.include_prereleases = u.get_prereleases();
    Ok(())
}

pub fn hook(ui: &SettingsWindow, shared: &Shared) {
    let weak = ui.as_weak();

    for (register, done_key) in [
        (true, "Settings.App.RegisterDone"),
        (false, "Settings.App.UnregisterDone"),
    ] {
        let (s, w) = (shared.clone(), weak.clone());
        let handler = move || {
            with(&s, &w, |st, ui| {
                let result = if register {
                    crate::integration::register_browser()
                } else {
                    crate::integration::unregister_browser()
                };
                let message = match result {
                    Ok(()) => st.i18n.get(done_key).to_owned(),
                    Err(e) => st.i18n.format("Settings.App.RegisterFailed", &[&e]),
                };
                ui.global::<GeneralData>().set_status(message.into());
            });
        };
        if register {
            ui.global::<GeneralData>().on_register_browser(handler);
        } else {
            ui.global::<GeneralData>().on_unregister_browser(handler);
        }
    }

    let (s, w) = (shared.clone(), weak.clone());
    ui.global::<GeneralData>().on_set_default_browser(move || {
        with(&s, &w, |st, ui| {
            let message = match bs_win::default_apps::open() {
                Ok(()) => String::new(),
                Err(e) => {
                    log::warn!("default apps: {e}");
                    st.i18n.get("Settings.App.OpenDefaultAppsFailed").to_owned()
                }
            };
            ui.global::<GeneralData>().set_status(message.into());
        });
    });

    let (s, w) = (shared.clone(), weak.clone());
    ui.global::<VisualData>().on_color_edited(move |i, text| {
        with(&s, &w, |_, ui| {
            let model = ui.global::<VisualData>().get_colors();
            if let Some(old) = model.row_data(i as usize) {
                model.set_row_data(i as usize, color_entry(&old.label, &text));
            }
        });
    });

    ui.global::<VisualData>().on_capture_size({
        let w = weak.clone();
        move || {
            let (Some(ui), Some((width, height))) = (w.upgrade(), crate::app::picker_size()) else {
                return;
            };
            let d = ui.global::<VisualData>();
            d.set_window_width(width.round() as i32);
            d.set_window_height(height.round() as i32);
        }
    });

    let s = shared.clone();
    ui.global::<LogData>()
        .on_open_folder(move || open_log_folder(s.borrow().store.dir()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_indices_round_trip() {
        for i in 0..3 {
            assert_eq!(theme_from(i) as i32, i);
        }
        for i in 0..5 {
            assert_eq!(backdrop_from(i) as i32, i);
        }
        for i in 0..4 {
            assert_eq!(elevation_from(i) as i32, i);
        }
        for i in 0..3 {
            assert_eq!(direction_from(i) as i32, i);
        }
        for i in 0..6 {
            assert_eq!(level_from(i) as i32, i);
        }
        assert_eq!(level_name(level_from(3)), "Warning");
    }

    #[test]
    fn numbers_keep_unrepresentable_values() {
        let mut width = 491.5;
        set_number(&mut width, 492); // what the spin box shows for 491.5
        assert_eq!(width, 491.5);
        set_number(&mut width, 600);
        assert_eq!(width, 600.0);

        let mut opacity = 0.955;
        set_percent(&mut opacity, 96);
        assert_eq!(opacity, 0.955);
        set_percent(&mut opacity, 50);
        assert_eq!(opacity, 0.5);
    }

    #[test]
    fn colors_apply_all_or_nothing() {
        let mut v = VisualSettings::default();
        let good = [
            "#112233",
            "#FF0000",
            "#00FF00",
            "#80FFFFFF",
            "#000000",
            "#0000FF",
            "#FFFFFF",
        ]
        .map(String::from);
        apply_colors(&mut v, &good).unwrap();
        assert_eq!(v.background_color, Color::argb(255, 0x11, 0x22, 0x33));
        assert_eq!(
            v.browser_button_background_color,
            Color::argb(0x80, 255, 255, 255)
        );

        let before = v.clone();
        let mut bad = good.clone();
        bad[5] = "blue".into();
        assert_eq!(apply_colors(&mut v, &bad), Err(Invalid::Color));
        assert_eq!(v, before);
    }

    #[test]
    fn color_entry_reports_validity() {
        assert!(color_entry("x", "#102030").valid);
        assert!(!color_entry("x", "#12").valid);
        assert_eq!(
            color_entry("x", "#102030").swatch,
            slint::Color::from_rgb_u8(0x10, 0x20, 0x30)
        );
    }
}
