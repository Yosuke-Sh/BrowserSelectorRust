//! Browser launch (C# `BrowserService.LaunchBrowserAsync`: `CreateProcess`, no shell).
//!
//! Unlike the C# version, which passes the bare URL, the browser's configured `Arguments`
//! are placed before the quoted URL.

use std::io;
use std::os::windows::process::CommandExt;
use std::process::Command;

/// Quotes one argument for `CommandLineToArgvW` / MSVCRT parsing: always wrapped in quotes,
/// `"` becomes `\"`, and backslashes directly before a quote (or the closing quote) are doubled.
pub fn quote_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// The command line (without the exe): `<extra_args> "<url>"`. Rejects URLs that a browser
/// could still read as an option (leading `-`) or that contain control characters.
pub fn build_arguments(extra_args: &str, url: &str) -> io::Result<String> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsafe or empty URL",
        ));
    }
    let extra = extra_args.trim();
    Ok(if extra.is_empty() {
        quote_arg(url)
    } else {
        format!("{extra} {}", quote_arg(url))
    })
}

/// Starts `exe` with the arguments and returns without waiting for it.
pub fn launch(exe: &str, extra_args: &str, url: &str) -> io::Result<()> {
    let args = build_arguments(extra_args, url)?;
    // The child handle is closed when `Child` is dropped; the browser keeps running.
    Command::new(exe).raw_arg(args).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(
            quote_arg("https://a.com/?q=1&r=2"),
            r#""https://a.com/?q=1&r=2""#
        );
        assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_arg(r"a\"), r#""a\\""#);
        assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote_arg(r"a\b"), r#""a\b""#);
        assert_eq!(quote_arg(""), r#""""#);
    }

    #[test]
    fn url_cannot_add_arguments() {
        let args = build_arguments("--new-window", r#"https://a.com" --evil "x"#).unwrap();
        assert_eq!(args, r#"--new-window "https://a.com\" --evil \"x""#);
        assert!(build_arguments("", "--gpu-launcher=calc").is_err());
        assert!(build_arguments("", "https://a.com\r\nb").is_err());
        assert!(build_arguments("", "  ").is_err());
        assert_eq!(
            build_arguments(" ", "https://a.com").unwrap(),
            r#""https://a.com""#
        );
    }

    #[test]
    fn launches_a_process() {
        launch(
            r"C:\Windows\System32\cmd.exe",
            "/c exit",
            "https://example.com",
        )
        .unwrap();
        assert!(launch(r"C:\no\such.exe", "", "https://example.com").is_err());
    }
}
