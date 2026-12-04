use super::Color;
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize_repr, Deserialize_repr)]
#[repr(u8)]
pub enum GradientDirection {
    #[default]
    Vertical = 0,
    Horizontal = 1,
    Diagonal = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize_repr, Deserialize_repr)]
#[repr(u8)]
pub enum TileElevationStyle {
    None = 0,
    #[default]
    Shadow = 1,
    Bevel = 2,
    Outline = 3,
}

/// `visualsettings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct VisualSettings {
    pub background_color: Color,
    pub use_background_gradient: bool,
    pub gradient_start_color: Color,
    pub gradient_end_color: Color,
    pub gradient_direction: GradientDirection,
    pub icon_scale: f64,
    pub show_focus_indicator: bool,
    pub focus_color: Color,
    pub focus_thickness: f64,
    pub focus_width: f64,
    pub initial_window_width: f64,
    pub initial_window_height: f64,
    pub show_logo: bool,
    pub show_url_input: bool,
    pub browser_button_width: f64,
    pub browser_button_height: f64,
    pub browser_button_background_color: Color,
    pub browser_button_foreground_color: Color,
    pub browser_button_opacity: f64,
    pub browser_button_corner_radius: f64,
    pub tile_elevation_style: TileElevationStyle,
    pub show_browser_name: bool,
    pub browser_icon_size: f64,
    pub message_text_color: Color,
}

impl Default for VisualSettings {
    fn default() -> Self {
        Self {
            background_color: Color::WHITE,
            use_background_gradient: false,
            gradient_start_color: Color::TRANSPARENT,
            gradient_end_color: Color::TRANSPARENT,
            gradient_direction: GradientDirection::Vertical,
            icon_scale: 1.0,
            show_focus_indicator: true,
            focus_color: Color::BLUE,
            focus_thickness: 2.0,
            focus_width: 100.0,
            initial_window_width: 800.0,
            initial_window_height: 600.0,
            show_logo: false,
            show_url_input: true,
            browser_button_width: 120.0,
            browser_button_height: 90.0,
            browser_button_background_color: Color::TRANSPARENT,
            browser_button_foreground_color: Color::BLACK,
            browser_button_opacity: 1.0,
            browser_button_corner_radius: 8.0,
            tile_elevation_style: TileElevationStyle::Shadow,
            show_browser_name: true,
            browser_icon_size: 32.0,
            message_text_color: Color::BLACK,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_fills_defaults() {
        let s: VisualSettings =
            serde_json::from_str(r##"{"BackgroundColor":"#112233","IconScale":2}"##).unwrap();
        assert_eq!(s.background_color, Color::argb(255, 0x11, 0x22, 0x33));
        assert_eq!(s.icon_scale, 2.0);
        assert_eq!(s.browser_button_width, 120.0);
        assert_eq!(s.focus_color, Color::BLUE);
    }
}
