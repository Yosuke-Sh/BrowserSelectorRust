//! Rule evaluation from `UrlRuleService.FindMatchingBrowserAsync`.

use crate::model::{Browser, UrlRule};
use crate::url::ParsedUrl;
use std::cmp::Reverse;

/// Returns the browser of the first enabled rule (highest priority first, ties in list order)
/// that matches `url` and names an existing browser (case-insensitive).
/// A rule whose browser is missing is skipped. An unparsable URL matches nothing
/// (C# throws `UriFormatException` there).
pub fn find_matching_browser<'a>(
    url: &str,
    rules: &[UrlRule],
    browsers: &'a [Browser],
) -> Option<&'a Browser> {
    find_matching(url, rules, browsers).map(|(_, b)| b)
}

/// Like [`find_matching_browser`], but also returns the rule that decided (for the settings
/// window's "test URL" box).
pub fn find_matching<'r, 'b>(
    url: &str,
    rules: &'r [UrlRule],
    browsers: &'b [Browser],
) -> Option<(&'r UrlRule, &'b Browser)> {
    let url = ParsedUrl::parse(url)?;
    let mut enabled: Vec<&'r UrlRule> = rules.iter().filter(|r| r.is_enabled).collect();
    enabled.sort_by_key(|r| Reverse(r.priority)); // stable, like LINQ OrderByDescending
    enabled
        .into_iter()
        .filter(|r| r.is_match_url(&url))
        .find_map(|r| {
            let wanted = r.browser_name.to_uppercase();
            let browser = browsers.iter().find(|b| b.name.to_uppercase() == wanted)?;
            Some((r, browser))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(pattern: &str, browser: &str, priority: i32) -> UrlRule {
        UrlRule {
            pattern: pattern.into(),
            browser_name: browser.into(),
            priority,
            ..UrlRule::default()
        }
    }

    fn browsers() -> Vec<Browser> {
        ["Chrome", "Firefox"]
            .map(|n| Browser {
                name: n.into(),
                ..Browser::default()
            })
            .into()
    }

    fn pick(url: &str, rules: &[UrlRule]) -> Option<String> {
        find_matching_browser(url, rules, &browsers()).map(|b| b.name.clone())
    }

    #[test]
    fn highest_priority_wins() {
        let rules = [
            rule("*.example.com", "Chrome", 10),
            rule("*.example.com", "Firefox", 90),
        ];
        assert_eq!(
            pick("https://www.example.com", &rules).as_deref(),
            Some("Firefox")
        );
    }

    #[test]
    fn ties_keep_list_order() {
        let rules = [
            rule("*.example.com", "Chrome", 50),
            rule("*.example.com", "Firefox", 50),
        ];
        assert_eq!(
            pick("https://a.example.com", &rules).as_deref(),
            Some("Chrome")
        );
    }

    #[test]
    fn disabled_rules_are_ignored() {
        let mut r = rule("*.example.com", "Chrome", 50);
        r.is_enabled = false;
        assert_eq!(pick("https://a.example.com", &[r]), None);
    }

    #[test]
    fn browser_name_is_case_insensitive_and_missing_browser_falls_through() {
        let rules = [
            rule("*.example.com", "Nope", 90),
            rule("*.example.com", "chrome", 10),
        ];
        assert_eq!(
            pick("https://a.example.com", &rules).as_deref(),
            Some("Chrome")
        );
    }

    #[test]
    fn no_match_and_bad_url() {
        let rules = [rule("*.example.com", "Chrome", 50)];
        assert_eq!(pick("https://other.org", &rules), None);
        assert_eq!(pick("not a url", &rules), None);
    }
}
