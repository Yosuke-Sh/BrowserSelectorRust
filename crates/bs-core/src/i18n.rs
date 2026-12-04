//! UI strings. Locale JSON files are embedded in the exe (`assets/locales`).
//! Lookup order: selected locale, then en-US, then the key itself.

use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashMap;

/// Default and fallback locale.
pub const FALLBACK: &str = "en-US";

/// Embedded locales: (culture code, JSON text).
const LOCALES: [(&str, &str); 3] = [
    ("en-US", include_str!("../../../assets/locales/en-US.json")),
    ("ja-JP", include_str!("../../../assets/locales/ja-JP.json")),
    ("zh-CN", include_str!("../../../assets/locales/zh-CN.json")),
];

type Resources = HashMap<Cow<'static, str>, Cow<'static, str>>;

#[derive(Deserialize)]
struct LocaleFile<'a> {
    // Borrow from the embedded text where possible (no copy unless a string has escapes).
    #[serde(rename = "Resources", borrow)]
    resources: HashMap<Cow<'a, str>, Cow<'a, str>>,
}

fn load(json: &'static str) -> Resources {
    // The files are compiled in; a parse failure is a build-time bug, caught by tests.
    serde_json::from_str::<LocaleFile<'static>>(json)
        .map_or_else(|_| Resources::new(), |f| f.resources)
}

/// Looks up the embedded JSON for a culture: exact (case-insensitive), then same language.
fn find_locale(culture: &str) -> Option<&'static str> {
    let lang = culture.split('-').next().unwrap_or(culture);
    let exact = LOCALES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(culture));
    let same_lang = || {
        LOCALES.iter().find(|(c, _)| {
            c.split('-')
                .next()
                .is_some_and(|l| l.eq_ignore_ascii_case(lang))
        })
    };
    exact.or_else(same_lang).map(|(_, json)| *json)
}

/// Culture codes that ship with the app.
pub fn supported_cultures() -> impl Iterator<Item = &'static str> {
    LOCALES.iter().map(|(c, _)| *c)
}

pub struct I18n {
    /// `None` when the selected locale is en-US itself.
    primary: Option<Resources>,
    fallback: Resources,
}

impl I18n {
    /// Loads `culture` (e.g. `"ja-JP"`, or just `"ja"`); unknown cultures use en-US.
    pub fn new(culture: &str) -> Self {
        let fallback_json = LOCALES[0].1;
        let primary = find_locale(culture)
            .filter(|json| !std::ptr::eq(*json, fallback_json))
            .map(load);
        Self {
            primary,
            fallback: load(fallback_json),
        }
    }

    /// Text for `key`; falls back to en-US, then to the key.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.primary
            .as_ref()
            .and_then(|p| p.get(key))
            .or_else(|| self.fallback.get(key))
            .map_or(key, |v| &**v)
    }

    /// Like [`get`](Self::get), replacing `{0}`, `{1}`... with `args`.
    pub fn format(&self, key: &str, args: &[&dyn std::fmt::Display]) -> String {
        let mut text = self.get(key).to_owned();
        for (i, arg) in args.iter().enumerate() {
            text = text.replace(&format!("{{{i}}}"), &arg.to_string());
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_locales_parse_and_have_keys() {
        for (code, json) in LOCALES {
            assert!(load(json).len() > 100, "{code}");
        }
    }

    #[test]
    fn selects_locale_with_fallbacks() {
        let en = I18n::new("en-US");
        let ja = I18n::new("ja-JP");
        assert_eq!(en.get("MainWindow.BrowsersLoaded"), "Loaded {0} browsers");
        assert_ne!(
            ja.get("MainWindow.BrowsersLoaded"),
            en.get("MainWindow.BrowsersLoaded")
        );
        assert_eq!(
            I18n::new("ja").get("MainWindow.BrowsersLoaded"),
            ja.get("MainWindow.BrowsersLoaded")
        );
        assert_eq!(
            I18n::new("xx-XX").get("MainWindow.BrowsersLoaded"),
            en.get("MainWindow.BrowsersLoaded")
        );
    }

    #[test]
    fn missing_key_returns_key_and_primary_misses_use_english() {
        let ja = I18n::new("ja-JP");
        assert_eq!(ja.get("No.Such.Key"), "No.Such.Key");
        // A key present only in en-US still resolves.
        let mut ja = ja;
        ja.primary
            .as_mut()
            .unwrap()
            .remove("MainWindow.BrowsersLoaded");
        assert_eq!(ja.get("MainWindow.BrowsersLoaded"), "Loaded {0} browsers");
    }

    #[test]
    fn format_replaces_placeholders() {
        assert_eq!(
            I18n::new("en-US").format("MainWindow.BrowsersLoaded", &[&3]),
            "Loaded 3 browsers"
        );
    }

    #[test]
    fn lists_cultures() {
        assert_eq!(
            supported_cultures().collect::<Vec<_>>(),
            ["en-US", "ja-JP", "zh-CN"]
        );
    }
}
