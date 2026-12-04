//! Settings -> picker colors. The Slint software renderer has no alpha channel (translucent
//! colors blend with black, see PLAN.md Phase 0), so every color is resolved here to an
//! opaque one by blending against what is behind it. Plain functions, no UI types.

use crate::model::{Color, GradientDirection, TileElevationStyle, VisualSettings};

/// Theme colors (the WPF `Tokens.Light/Dark.xaml` values). `ui/theme.slint` repeats the ones the
/// picker draws by itself; a test in bs-app keeps the two in sync.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Window fill without a backdrop; also what the backdrop is assumed to look like.
    pub window: Color,
    pub tile: Color,
    pub text: Color,
    pub border: Color,
    pub accent: Color,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::argb(255, r, g, b)
}

pub const LIGHT: Palette = Palette {
    window: rgb(0xFA, 0xFA, 0xFA),
    tile: rgb(0xFF, 0xFF, 0xFF),
    text: rgb(0x21, 0x21, 0x21),
    border: rgb(0xE0, 0xE0, 0xE0),
    accent: rgb(0x21, 0x96, 0xF3),
};

pub const DARK: Palette = Palette {
    window: rgb(0x20, 0x20, 0x26),
    tile: rgb(0x2A, 0x2A, 0x31),
    text: rgb(0xF0, 0xF0, 0xF0),
    border: rgb(0x3C, 0x3C, 0x44),
    accent: rgb(0x4D, 0xA3, 0xFF),
};

/// `bg + (fg - bg) * alpha`, always opaque. `alpha` is clamped to 0..=1.
pub fn blend(fg: Color, bg: Color, alpha: f64) -> Color {
    let a = if alpha.is_nan() {
        1.0
    } else {
        alpha.clamp(0.0, 1.0)
    };
    let mix = |f: u8, b: u8| (f64::from(b) + (f64::from(f) - f64::from(b)) * a).round() as u8;
    Color::argb(255, mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b))
}

/// Paints `c` (with its own alpha) onto the opaque color `behind`.
pub fn flatten(c: Color, behind: Color) -> Color {
    blend(c, behind, f64::from(c.a) / 255.0)
}

/// A setting color the user left at its WPF default, or made fully transparent, means "use the
/// theme color"; partly transparent colors are flattened onto `behind`.
fn themed(c: Color, wpf_default: Color, theme: Color, behind: Color) -> Color {
    if c.a == 0 || c == wpf_default {
        theme
    } else {
        flatten(c, behind)
    }
}

/// Everything the picker needs, opaque.
#[derive(Debug, Clone, PartialEq)]
pub struct Appearance {
    /// Window fill. Only painted over a DWM backdrop when `bg_custom`.
    pub bg: Color,
    pub bg_custom: bool,
    /// Start, end, direction. Present only when the gradient is on and usable.
    pub gradient: Option<(Color, Color, GradientDirection)>,
    pub tile_bg: Color,
    pub tile_hover: Color,
    pub tile_fg: Color,
    /// Secondary text on the tile (hotkey badge).
    pub tile_dim: Color,
    pub border: Color,
    pub accent: Color,
    pub focus: Color,
    pub message: Color,
    /// Fake drop shadow (an offset rounded rectangle, like WPF), already blended.
    pub shadow: Color,
    pub bevel_light: Color,
    pub bevel_dark: Color,
    pub elevation: TileElevationStyle,
}

pub fn resolve(v: &VisualSettings, dark: bool) -> Appearance {
    let pal = if dark { DARK } else { LIGHT };

    // Window background. WPF always paints it; its default (white) would hide Mica and clash
    // with dark text colors, so white / transparent mean "follow the theme / backdrop".
    let gradient =
        (v.use_background_gradient && v.gradient_start_color.a > 0 && v.gradient_end_color.a > 0)
            .then(|| {
                (
                    flatten(v.gradient_start_color, pal.window),
                    flatten(v.gradient_end_color, pal.window),
                    v.gradient_direction,
                )
            });
    let solid_custom = v.background_color.a > 0 && v.background_color != Color::WHITE;
    let bg_custom = gradient.is_some() || solid_custom;
    let bg = match gradient {
        Some((s, e, _)) => blend(e, s, 0.5),
        None if solid_custom => flatten(v.background_color, pal.window),
        None => pal.window,
    };

    // Tile: its own color (transparent = theme), then "opacity" by blending toward the window.
    let raw = v.browser_button_background_color;
    let base = if raw.a == 0 {
        pal.tile
    } else {
        flatten(raw, bg)
    };
    let tile_bg = blend(base, bg, v.browser_button_opacity);
    let tile_fg = themed(
        v.browser_button_foreground_color,
        Color::BLACK,
        pal.text,
        tile_bg,
    );

    // WPF: shadow = tile color * 0.55 at alpha 0x66; black at 0x33 when the tile is transparent.
    let shadow = if raw.a == 0 {
        blend(Color::BLACK, bg, 0x33 as f64 / 255.0)
    } else {
        let dim = |c: u8| (f64::from(c) * 0.55) as u8;
        blend(
            Color::argb(255, dim(raw.r), dim(raw.g), dim(raw.b)),
            bg,
            0x66 as f64 / 255.0,
        )
    };

    Appearance {
        bg,
        bg_custom,
        gradient,
        tile_bg,
        tile_hover: blend(pal.accent, tile_bg, 0.12),
        tile_fg,
        tile_dim: blend(tile_fg, tile_bg, 0.65),
        border: pal.border,
        accent: pal.accent,
        focus: themed(v.focus_color, Color::BLUE, pal.accent, tile_bg),
        message: themed(v.message_text_color, Color::BLACK, pal.text, bg),
        shadow,
        bevel_light: blend(Color::WHITE, tile_bg, 0.4),
        bevel_dark: blend(Color::BLACK, tile_bg, 0.4),
        elevation: v.tile_elevation_style,
    }
}

/// Icon edge in logical px: size x scale, 1.5x larger without the name (WPF `IconSizeConverter`),
/// kept inside the tile.
pub fn icon_px(size: f64, scale: f64, show_name: bool, tile_height: f64) -> f64 {
    let wanted = size * scale * if show_name { 1.0 } else { 1.5 };
    let room = tile_height - if show_name { 34.0 } else { 16.0 };
    wanted.min(room).max(16.0)
}

/// Slint gradient angle in degrees (0 = bottom to top, 90 = left to right, 180 = top to bottom).
pub fn gradient_angle(d: GradientDirection) -> f32 {
    match d {
        GradientDirection::Vertical => 180.0,
        GradientDirection::Horizontal => 90.0,
        GradientDirection::Diagonal => 135.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(r: u8, g: u8, b: u8) -> Color {
        Color::argb(255, r, g, b)
    }

    #[test]
    fn blend_endpoints_and_clamping() {
        let (a, b) = (c(200, 100, 0), c(0, 0, 100));
        assert_eq!(blend(a, b, 1.0), a);
        assert_eq!(blend(a, b, 0.0), b);
        assert_eq!(blend(a, b, 0.5), c(100, 50, 50));
        assert_eq!(blend(a, b, 7.0), a);
        assert_eq!(blend(a, b, f64::NAN), a);
    }

    #[test]
    fn defaults_follow_the_theme() {
        let v = VisualSettings::default();
        for (dark, pal) in [(false, LIGHT), (true, DARK)] {
            let a = resolve(&v, dark);
            assert!(!a.bg_custom && a.gradient.is_none());
            assert_eq!(a.bg, pal.window);
            assert_eq!(a.tile_bg, pal.tile); // transparent tile color -> theme tile
            assert_eq!(a.tile_fg, pal.text); // WPF default black -> theme text
            assert_eq!(a.focus, pal.accent);
            assert_eq!(a.message, pal.text);
        }
    }

    #[test]
    fn partly_transparent_tile_is_flattened_not_blackened() {
        let v = VisualSettings {
            browser_button_background_color: Color::argb(128, 255, 0, 0),
            ..Default::default()
        };
        let a = resolve(&v, false);
        // Half red over the light window color; never mixed with black.
        assert_eq!(a.tile_bg, blend(c(255, 0, 0), LIGHT.window, 128.0 / 255.0));
        assert!(a.tile_bg.g > 100);
    }

    #[test]
    fn tile_opacity_blends_toward_the_window() {
        let v = VisualSettings {
            browser_button_background_color: c(0, 0, 0),
            browser_button_opacity: 0.5,
            ..Default::default()
        };
        let a = resolve(&v, false);
        assert_eq!(a.tile_bg, blend(c(0, 0, 0), LIGHT.window, 0.5));
        let off = VisualSettings {
            browser_button_opacity: 0.0,
            ..v
        };
        assert_eq!(resolve(&off, false).tile_bg, LIGHT.window);
    }

    #[test]
    fn custom_background_and_gradient() {
        let mut v = VisualSettings {
            background_color: c(10, 20, 30),
            ..Default::default()
        };
        let a = resolve(&v, true);
        assert!(a.bg_custom);
        assert_eq!(a.bg, c(10, 20, 30));

        // Gradient on but with the default transparent stops: ignored.
        v.use_background_gradient = true;
        assert!(resolve(&v, true).gradient.is_none());
        v.gradient_start_color = c(0, 0, 0);
        v.gradient_end_color = c(200, 200, 200);
        v.gradient_direction = GradientDirection::Horizontal;
        let a = resolve(&v, true);
        assert_eq!(
            a.gradient,
            Some((c(0, 0, 0), c(200, 200, 200), GradientDirection::Horizontal))
        );
        assert_eq!(a.bg, c(100, 100, 100));
        // White background alone means "no custom background".
        let white = VisualSettings::default();
        assert!(!resolve(&white, false).bg_custom);
    }

    #[test]
    fn shadow_follows_the_tile_color() {
        let none = resolve(&VisualSettings::default(), false);
        assert_eq!(none.shadow, blend(Color::BLACK, LIGHT.window, 0.2));
        let v = VisualSettings {
            browser_button_background_color: c(200, 100, 0),
            ..Default::default()
        };
        let a = resolve(&v, false);
        assert_eq!(a.shadow, blend(c(110, 55, 0), LIGHT.window, 0.4));
        assert!(a.shadow.r < LIGHT.window.r);
    }

    #[test]
    fn explicit_colors_are_kept() {
        let v = VisualSettings {
            browser_button_foreground_color: c(1, 2, 3),
            focus_color: c(9, 9, 9),
            message_text_color: Color::argb(0, 1, 1, 1),
            ..Default::default()
        };
        let a = resolve(&v, false);
        assert_eq!(a.tile_fg, c(1, 2, 3));
        assert_eq!(a.focus, c(9, 9, 9));
        assert_eq!(a.message, LIGHT.text);
    }

    #[test]
    fn icon_size_rules() {
        assert_eq!(icon_px(32.0, 1.0, true, 90.0), 32.0);
        assert_eq!(icon_px(32.0, 1.0, false, 90.0), 48.0);
        assert_eq!(icon_px(32.0, 3.0, true, 90.0), 56.0); // clamped to the tile
        assert_eq!(icon_px(8.0, 1.0, true, 30.0), 16.0); // never below 16, never panics
    }

    #[test]
    fn gradient_angles() {
        assert_eq!(gradient_angle(GradientDirection::Vertical), 180.0);
        assert_eq!(gradient_angle(GradientDirection::Horizontal), 90.0);
    }
}
