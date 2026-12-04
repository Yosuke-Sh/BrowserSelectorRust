use serde::{Deserialize, Serialize};

/// ARGB color. Writes `{"A","R","G","B"}`; reads that or `"#AARRGGBB"` / `"#RRGGBB"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Repr")]
pub struct Color {
    #[serde(rename = "A")]
    pub a: u8,
    #[serde(rename = "R")]
    pub r: u8,
    #[serde(rename = "G")]
    pub g: u8,
    #[serde(rename = "B")]
    pub b: u8,
}

impl Color {
    pub const WHITE: Self = Self::argb(255, 255, 255, 255);
    pub const BLACK: Self = Self::argb(255, 0, 0, 0);
    pub const BLUE: Self = Self::argb(255, 0, 0, 255);
    /// WPF `Colors.Transparent` is white with alpha 0.
    pub const TRANSPARENT: Self = Self::argb(0, 255, 255, 255);

    pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> Self {
        Self { a, r, g, b }
    }

    /// Parses `#AARRGGBB` or `#RRGGBB` (what the settings window edits).
    pub fn parse_hex(s: &str) -> Option<Self> {
        let hex = s.trim().strip_prefix('#')?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(hex, 16).ok()?;
        let [a, r, g, b] = v.to_be_bytes();
        match hex.len() {
            8 => Some(Self::argb(a, r, g, b)),
            6 => Some(Self::argb(255, r, g, b)),
            _ => None,
        }
    }

    /// `#RRGGBB` when opaque, else `#AARRGGBB`; round-trips through [`parse_hex`](Self::parse_hex).
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.a, self.r, self.g, self.b)
        }
    }
}

/// Wire forms accepted on read. Anything else becomes transparent, like the C# converter.
#[derive(Deserialize)]
#[serde(untagged)]
enum Repr {
    Object(Parts),
    Text(String),
    Other(serde::de::IgnoredAny),
}

/// Object form; keys are case-insensitive in C#, missing alpha means opaque.
#[derive(Deserialize)]
struct Parts {
    #[serde(rename = "A", alias = "a", default = "opaque")]
    a: u8,
    #[serde(rename = "R", alias = "r", default)]
    r: u8,
    #[serde(rename = "G", alias = "g", default)]
    g: u8,
    #[serde(rename = "B", alias = "b", default)]
    b: u8,
}

fn opaque() -> u8 {
    255
}

impl From<Repr> for Color {
    fn from(repr: Repr) -> Self {
        match repr {
            Repr::Object(p) => Self::argb(p.a, p.r, p.g, p.b),
            Repr::Text(s) => Self::parse_hex(&s).unwrap_or(Self::TRANSPARENT),
            Repr::Other(_) => Self::TRANSPARENT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Color {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn writes_object_form() {
        let json = serde_json::to_string(&Color::argb(1, 2, 3, 4)).unwrap();
        assert_eq!(json, r#"{"A":1,"R":2,"G":3,"B":4}"#);
    }

    #[test]
    fn reads_object_with_extra_sc_keys() {
        let c = parse(r#"{"A":0,"R":255,"G":255,"B":255,"ScA":0,"ScR":1,"ScG":1,"ScB":1}"#);
        assert_eq!(c, Color::TRANSPARENT);
    }

    #[test]
    fn missing_alpha_is_opaque() {
        assert_eq!(parse(r#"{"R":9}"#), Color::argb(255, 9, 0, 0));
    }

    #[test]
    fn reads_hex_strings() {
        assert_eq!(
            parse(r##""#80102030""##),
            Color::argb(0x80, 0x10, 0x20, 0x30)
        );
        assert_eq!(parse(r##""#102030""##), Color::argb(255, 0x10, 0x20, 0x30));
    }

    #[test]
    fn hex_roundtrip() {
        for c in [Color::WHITE, Color::argb(0x80, 1, 2, 3), Color::BLUE] {
            assert_eq!(Color::parse_hex(&c.to_hex()), Some(c));
        }
        assert_eq!(Color::WHITE.to_hex(), "#FFFFFF");
        assert_eq!(Color::parse_hex("red"), None);
    }

    #[test]
    fn bad_input_is_transparent() {
        for json in [r#""""#, r##""#12""##, r#""red""#, "null", "5"] {
            assert_eq!(parse(json), Color::TRANSPARENT, "{json}");
        }
    }
}
