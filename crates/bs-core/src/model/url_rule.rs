use super::now_utc;
use crate::url::ParsedUrl;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Routes matching URLs to a browser (`urlrules.json` is an array of these).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct UrlRule {
    pub id: Uuid,
    pub pattern: String,
    pub browser_name: String,
    pub priority: i32,
    pub is_enabled: bool,
    pub description: String,
    /// ISO-8601 text, kept as-is.
    pub created_at: String,
    pub updated_at: String,
}

impl Default for UrlRule {
    fn default() -> Self {
        let now = now_utc();
        Self {
            id: Uuid::new_v4(),
            pattern: String::new(),
            browser_name: String::new(),
            priority: 50,
            is_enabled: true,
            description: String::new(),
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

impl UrlRule {
    /// Case-insensitive match of the whole text; `*` enables wildcard mode (see [`wildcard_match`]).
    pub fn is_match(&self, text: &str) -> bool {
        if text.trim().is_empty() || self.pattern.trim().is_empty() {
            return false;
        }
        let pattern = self.pattern.to_uppercase();
        let text = text.to_uppercase();
        if pattern.contains('*') {
            wildcard_match(&pattern, &text)
        } else {
            text == pattern
        }
    }

    /// Tries the full URL, then the host, then host + path/query (scheme removed).
    pub fn is_match_url(&self, url: &ParsedUrl) -> bool {
        self.is_match(url.full().trim_end_matches('/'))
            || self.is_match(&url.host)
            || self.is_match(&format!(
                "{}{}",
                url.host,
                url.path_and_query().trim_end_matches('/')
            ))
    }
}

/// Anchored glob: `*` matches any sequence (including empty), everything else literally.
/// Intentionally differs from the C# matcher, whose `*` handling was inconsistent.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut pi, mut ti) = (0, 0);
    // Last `*` seen and the text position it currently covers up to (for backtracking).
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(pattern: &str) -> UrlRule {
        UrlRule {
            pattern: pattern.into(),
            browser_name: "Test Browser".into(),
            ..UrlRule::default()
        }
    }

    fn url(s: &str) -> ParsedUrl {
        ParsedUrl::parse(s).unwrap()
    }

    // Ported from CoreModelsTests / SimpleCoverageTests.
    #[test]
    fn subdomain_wildcard_matches_host() {
        let r = rule("*.example.com");
        assert!(r.is_match_url(&url("https://www.example.com")));
        assert!(r.is_match_url(&url("https://sub.example.com")));
        assert!(!r.is_match_url(&url("https://www.different.com")));
        assert!(!r.is_match_url(&url("https://www.other.com")));
    }

    #[test]
    fn blank_inputs_never_match() {
        assert!(!rule("").is_match("x"));
        assert!(!rule("*").is_match("  "));
    }

    #[test]
    fn exact_match_is_case_insensitive() {
        assert!(rule("Example.COM").is_match("example.com"));
        assert!(!rule("example.com").is_match("www.example.com"));
    }

    #[test]
    fn wildcards_are_anchored_globs() {
        assert!(rule("*").is_match("anything"));
        assert!(rule("**").is_match("anything"));
        assert!(rule("*.com").is_match("a.com"));
        assert!(rule("github.com/*").is_match("github.com/foo"));
        assert!(rule("github.com/*").is_match("github.com/"));
        assert!(rule("*google*").is_match("https://www.google.com/search"));
        assert!(rule("*foo*").is_match("barfoo"));
        assert!(rule("*foo*").is_match("foobar"));
        assert!(!rule("*foo*").is_match("bar"));
        assert!(rule("a*b*").is_match("axxbyy"));
        assert!(rule("a*b*").is_match("ab"));
        assert!(!rule("a*b*").is_match("bxxa"));
        assert!(rule("a*b").is_match("axxb"));
        assert!(!rule("a*b").is_match("xxaxxbxx"));
        assert!(!rule("a*b").is_match("axxbc"));
        assert!(rule("a*b*c").is_match("a-b-c"));
        assert!(rule("a*a*a").is_match("aaa"));
        assert!(!rule("a*a*a").is_match("aa"));
    }

    #[test]
    fn subdomain_wildcard_is_not_fooled() {
        let r = rule("*.example.com");
        assert!(r.is_match_url(&url("https://www.example.com")));
        assert!(!r.is_match_url(&url("https://example.com")));
        assert!(!r.is_match_url(&url("https://example.com.evil.net")));
        assert!(rule("example.com").is_match_url(&url("https://example.com/x")));
        assert!(!rule("example.com").is_match_url(&url("https://www.example.com")));
    }

    #[test]
    fn matches_host_and_path_forms() {
        let u = url("https://github.com/org/repo?tab=1");
        assert!(rule("github.com/org/*").is_match_url(&u));
        assert!(rule("github.com").is_match_url(&u));
        assert!(rule("https://github.com/*").is_match_url(&u));
        assert!(rule("github.com/org/repo?tab=1").is_match_url(&u));
        assert!(!rule("gitlab.com/*").is_match_url(&u));
    }

    #[test]
    fn trailing_slash_is_ignored() {
        assert!(rule("example.com").is_match_url(&url("http://example.com/")));
        assert!(rule("http://example.com").is_match_url(&url("http://example.com/")));
    }

    #[test]
    fn json_defaults_and_compat() {
        let r: UrlRule = serde_json::from_str(r#"{"Pattern":"a","DisplayName":"x"}"#).unwrap();
        assert_eq!((r.priority, r.is_enabled), (50, true));
        assert!(!r.created_at.is_empty());
    }
}
