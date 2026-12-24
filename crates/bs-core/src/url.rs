//! Minimal absolute-URL parser plus the normalization/validation from `UrlService.cs`.
//!
//! shortcut: only `scheme://host...` forms are parsed (no percent-unescaping, IDN, dot-segment
//! or userinfo handling like .NET `Uri`); upgrade to the `url` crate if that ever matters.

/// A parsed absolute URL. Scheme and host are lowercased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    pub scheme: String,
    pub host: String,
    /// Explicit port, if one was written.
    pub port: Option<u16>,
    /// Always starts with `/`.
    pub path: String,
    /// Includes the leading `?`, or empty.
    pub query: String,
    /// Includes the leading `#`, or empty.
    pub fragment: String,
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" => Some(80),
        "https" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

impl ParsedUrl {
    /// Parses `scheme://[userinfo@]host[:port][/path][?query][#fragment]`.
    pub fn parse(input: &str) -> Option<Self> {
        let (scheme, rest) = input.trim().split_once("://")?;
        let mut chars = scheme.chars();
        let valid_scheme = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        if !valid_scheme {
            return None;
        }
        let scheme = scheme.to_ascii_lowercase();

        let (authority, tail) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let (host, port) = split_host_port(host_port)?;
        if (host.is_empty() && scheme != "file") || host.contains(char::is_whitespace) {
            return None;
        }

        let (tail, fragment) = tail.split_at(tail.find('#').unwrap_or(tail.len()));
        let (path, query) = tail.split_at(tail.find('?').unwrap_or(tail.len()));
        Some(Self {
            host: host.to_ascii_lowercase(),
            scheme,
            port,
            path: if path.is_empty() {
                "/".into()
            } else {
                path.into()
            },
            query: query.into(),
            fragment: fragment.into(),
        })
    }

    /// Like .NET `Uri.PathAndQuery`.
    pub fn path_and_query(&self) -> String {
        format!("{}{}", self.path, self.query)
    }

    /// Like .NET `Uri.ToString()`: default port omitted, empty path shown as `/`.
    pub fn full(&self) -> String {
        let port = self
            .port
            .filter(|p| Some(*p) != default_port(&self.scheme))
            .map_or(String::new(), |p| format!(":{p}"));
        format!(
            "{}://{}{port}{}{}{}",
            self.scheme, self.host, self.path, self.query, self.fragment
        )
    }

    /// `UrlService.AddProtocolIfNeeded(Uri)`: root path dropped, and ports 80/443 hidden.
    /// Quirk kept: the check uses the scheme's default port, so `ftp://h` becomes `ftp://h:21`.
    pub fn canonical(&self) -> String {
        let port = self
            .port
            .or_else(|| default_port(&self.scheme))
            .filter(|p| *p != 80 && *p != 443)
            .map_or(String::new(), |p| format!(":{p}"));
        let path = if self.path == "/" { "" } else { &self.path };
        format!(
            "{}://{}{port}{path}{}{}",
            self.scheme, self.host, self.query, self.fragment
        )
    }
}

fn split_host_port(s: &str) -> Option<(&str, Option<u16>)> {
    let (host, port) = if s.starts_with('[') {
        let (host, rest) = s.split_at(s.find(']')? + 1);
        (
            host,
            if rest.is_empty() {
                ""
            } else {
                rest.strip_prefix(':')?
            },
        )
    } else {
        s.rsplit_once(':').unwrap_or((s, ""))
    };
    let port = if port.is_empty() {
        None
    } else {
        Some(port.parse().ok()?)
    };
    Some((host, port))
}

fn has_known_scheme(url: &str) -> bool {
    ["http://", "https://", "ftp://", "file://"]
        .iter()
        .any(|p| {
            url.get(..p.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(p))
        })
}

/// Decodes `%XX` escapes; `None` if the result is not valid UTF-8. Only for matching rules
/// against readable text: the URL that is opened is never decoded.
pub fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// `C:\...` or `\\server\...` (not the `\\?\` and `\\.\` device forms).
fn is_local_path(s: &str) -> bool {
    matches!(s.as_bytes(), [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic())
        || s.strip_prefix(r"\\")
            .is_some_and(|rest| !rest.starts_with(['?', '.', '\\']))
}

/// The `file:` URL of an absolute Windows path, `None` for anything else.
fn file_url(path: &str) -> Option<String> {
    if !is_local_path(path) {
        return None;
    }
    let mut url = String::from(if path.starts_with('\\') {
        "file:"
    } else {
        "file:///"
    });
    for b in path.bytes() {
        match b {
            b'\\' => url.push('/'),
            _ if b.is_ascii_alphanumeric() || b"-._~/:!$&'()*+,;=@".contains(&b) => {
                url.push(char::from(b));
            }
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    Some(url)
}

/// What follows `<protocol>://` if `url` uses our custom protocol (C# `ExtractUrlFromProtocol`).
/// Browsers read the inner `https:` as a host with an empty port and drop its colon, so
/// `https//` is repaired.
pub fn strip_protocol(url: &str, protocol: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    if !scheme.eq_ignore_ascii_case(protocol) {
        return None;
    }
    let rest = rest.trim();
    Some(match rest.split_once("//") {
        Some((s @ ("http" | "https"), tail)) => format!("{s}://{tail}"),
        _ => rest.into(),
    })
}

/// A URL as it may appear in the log: scheme and host only. No path, query, user name or
/// password, and nothing at all about local files.
pub fn for_log(url: &str) -> String {
    if is_local(url.trim()) {
        return "(local file)".into();
    }
    ParsedUrl::parse(&add_protocol_if_needed(url)).map_or_else(
        || "(unparsed URL)".into(),
        |u| format!("{}://{}", u.scheme, u.host),
    )
}

/// A local file or network share, as a path or a `file:` URL.
pub fn is_local(url: &str) -> bool {
    is_local_path(url)
        || url
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
}

/// `UrlService.AddProtocolIfNeeded(string)`: prefixes `https://` unless a known scheme is present.
/// Absolute Windows paths (how `.html` files arrive) become `file:` URLs.
pub fn add_protocol_if_needed(url: &str) -> String {
    let url = url.trim();
    if let Some(file) = file_url(url) {
        file
    } else if url.is_empty() || has_known_scheme(url) {
        url.into()
    } else {
        format!("https://{url}")
    }
}

/// `UrlService.NormalizeUrlAsync`: trims, adds `https://` when needed and canonicalizes.
/// Empty input gives an empty string; unparsable input is returned with the prefix only.
pub fn normalize(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() {
        return String::new();
    }
    let candidate = if ParsedUrl::parse(url).is_some() {
        url.into()
    } else {
        add_protocol_if_needed(url)
    };
    ParsedUrl::parse(&candidate).map_or(candidate, |u| u.canonical())
}

/// `UrlService.ValidateUrlAsync`: absolute http, https or ftp URL, plus `file:` (for `.html`
/// files; the C# version rejected it).
pub fn is_valid(url: &str) -> bool {
    ParsedUrl::parse(url)
        .is_some_and(|u| matches!(u.scheme.as_str(), "http" | "https" | "ftp" | "file"))
}

/// `UrlService.ExtractDomain`: host of the normalized URL, or empty.
pub fn extract_domain(url: &str) -> String {
    ParsedUrl::parse(&normalize(url)).map_or_else(String::new, |u| u.host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn for_log_keeps_scheme_and_host_only() {
        for (url, want) in [
            ("https://u:p@Host.test:8443/a?b#c", "https://host.test"),
            ("host.test/a?token=1", "https://host.test"),
            ("u:p@host.test", "https://host.test"),
            (r"C:\Users\me\a.html", "(local file)"),
            (r"\\server\share\a.html", "(local file)"),
            ("FILE:///c:/a.html", "(local file)"),
            ("https://u:pa/ss@host.test", "(unparsed URL)"),
        ] {
            assert_eq!(for_log(url), want, "{url}");
        }
    }

    #[test]
    fn normalize_adds_https() {
        assert_eq!(normalize("example.com"), "https://example.com");
        assert_eq!(
            normalize("  example.com/a?b=1#c "),
            "https://example.com/a?b=1#c"
        );
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("   "), "");
    }

    #[test]
    fn normalize_keeps_existing_urls() {
        assert_eq!(normalize("http://example.com"), "http://example.com");
        assert_eq!(normalize("https://example.com/"), "https://example.com");
        assert_eq!(
            normalize("HTTPS://Example.COM/Path"),
            "https://example.com/Path"
        );
        assert_eq!(
            normalize("https://example.com:8443/x"),
            "https://example.com:8443/x"
        );
        assert_eq!(normalize("http://example.com:80/x"), "http://example.com/x");
    }

    #[test]
    fn ftp_default_port_quirk() {
        assert_eq!(normalize("ftp://example.com"), "ftp://example.com:21");
    }

    #[test]
    fn validate() {
        assert!(is_valid("https://example.com"));
        assert!(is_valid("http://example.com/x"));
        assert!(is_valid("ftp://example.com"));
        assert!(!is_valid("invalid-url"));
        assert!(!is_valid(""));
        assert!(is_valid("file:///C:/a.html"));
        assert!(is_valid("file://server/share/a.html"));
        assert!(!is_valid("javascript:alert(1)"));
    }

    #[test]
    fn domain() {
        assert_eq!(extract_domain("https://example.com/path"), "example.com");
        assert_eq!(extract_domain("example.com/path"), "example.com");
        assert_eq!(extract_domain(""), "");
    }

    #[test]
    fn add_protocol() {
        assert_eq!(add_protocol_if_needed("example.com"), "https://example.com");
        assert_eq!(add_protocol_if_needed("http://a.com"), "http://a.com");
        assert_eq!(add_protocol_if_needed(""), "");
        assert_eq!(add_protocol_if_needed("HTTPS://a.com"), "HTTPS://a.com");
    }

    #[test]
    fn local_paths_become_file_urls() {
        for (path, url) in [
            (
                r"C:\a b\#1 100%?.html",
                "file:///C:/a%20b/%231%20100%25%3F.html",
            ),
            ("d:/x/é.htm", "file:///d:/x/%C3%A9.htm"),
            (r"\\server\share\a.html", "file://server/share/a.html"),
        ] {
            assert_eq!(add_protocol_if_needed(path), url);
            assert_eq!(add_protocol_if_needed(url), url); // converted only once
            assert!(is_valid(url), "{url}");
        }
        for not_a_path in ["c:8080", "//example.com/x", r"\\?\C:\a"] {
            assert!(add_protocol_if_needed(not_a_path).starts_with("https://"));
        }
    }

    #[test]
    fn custom_protocol() {
        let strip = |u| strip_protocol(u, "browserselector");
        for (url, inner) in [
            ("BrowserSelector://https://a.com/", "https://a.com/"),
            ("browserselector://https//a.com//b", "https://a.com//b"),
            ("browserselector://http//a.com", "http://a.com"),
            ("browserselector://a.com//b", "a.com//b"),
        ] {
            assert_eq!(strip(url).as_deref(), Some(inner));
        }
        assert_eq!(strip("https://a.com/?u=browserselector://x"), None);
        assert!(is_local(r"C:\a") && is_local("FILE:///C:/a") && is_local(r"\\host\x"));
        assert!(!is_local("https://a.com") && !is_local("a.com"));
    }

    #[test]
    fn decoding() {
        assert_eq!(percent_decode("a%E3%81%82%20b").as_deref(), Some("aあ b"));
        assert_eq!(percent_decode("a%zzb%").as_deref(), Some("a%zzb%"));
        assert_eq!(percent_decode("a%FFb"), None);
    }

    #[test]
    fn parse_details() {
        let u = ParsedUrl::parse("http://user:pw@Host.Com:8080/a/b?q=1#f").unwrap();
        assert_eq!(
            (
                u.host.as_str(),
                u.port,
                u.path.as_str(),
                u.query.as_str(),
                u.fragment.as_str()
            ),
            ("host.com", Some(8080), "/a/b", "?q=1", "#f")
        );
        assert_eq!(u.full(), "http://host.com:8080/a/b?q=1#f");
        assert_eq!(
            ParsedUrl::parse("http://a.com?x=1")
                .unwrap()
                .path_and_query(),
            "/?x=1"
        );
        assert_eq!(ParsedUrl::parse("http://[::1]:81/").unwrap().host, "[::1]");
        assert!(ParsedUrl::parse("http:///x").is_none());
        assert!(ParsedUrl::parse("http://a b/").is_none());
        assert!(ParsedUrl::parse("http://a.com:xx/").is_none());
        assert!(ParsedUrl::parse("1http://a.com").is_none());
    }
}
