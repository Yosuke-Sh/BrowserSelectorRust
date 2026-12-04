//! Command-line parsing, ported from `CommandLineParser.cs` (uses `lexopt`).

use lexopt::prelude::*;
use std::ffi::OsString;
use uuid::Uuid;

/// Longest URL kept; longer arguments are truncated.
pub const MAX_URL_LENGTH: usize = 8191;

pub const HELP_TEXT: &str = "\
BrowserSelector - 複数ブラウザ選択・起動ツール

使用法: browser-selector.exe [オプション] [URL]

オプション:
  -d, --delay <秒>       既定ブラウザへ自動起動するまでの秒数を指定します（0で無効）
  -b, --browser <GUID>   起動時に選択するブラウザをGUIDで指定します
  --silent                UIを表示せず既定ブラウザへ直接遷移します
  --auto-launch           遅延0で即時に既定ブラウザを自動起動します
  -t, --tray              トレイ常駐で起動します（URL指定がなければピッカーは表示しません）
  --settings              設定画面だけを開きます
  --register              既定のブラウザ候補として現在のユーザーに登録します
  --unregister            その登録を解除します
  --enable-autostart      Windows 起動時に自動起動（--tray）するよう登録します
  --disable-autostart     その自動起動を解除します
  --quit                  実行中のインスタンスを終了します
  --test-mode             テストモードで起動します
  -h, --help              このヘルプを表示します
  -v, --version           バージョン情報を表示します";

/// Parsed command line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub delay: Option<u32>,
    pub browser_id: Option<Uuid>,
    pub silent: bool,
    /// Force tray-resident mode for this run (no picker unless a URL is given).
    pub tray: bool,
    pub auto_launch: bool,
    /// Open only the settings window.
    pub settings: bool,
    /// Register / unregister as a per-user browser, then exit.
    pub register: bool,
    pub unregister: bool,
    /// Add / remove the Run value, then exit.
    pub enable_autostart: bool,
    pub disable_autostart: bool,
    /// Ask the running instance to exit (used by the installer).
    pub quit: bool,
    pub show_help: bool,
    pub show_version: bool,
    pub test_mode: bool,
    /// Last positional argument, truncated and percent-decoded; not validated here.
    pub url: Option<String>,
    pub unrecognized: Vec<String>,
}

impl Options {
    pub fn has_errors(&self) -> bool {
        !self.unrecognized.is_empty()
    }
}

/// Parses arguments (without the program name). Never fails: problems land in `unrecognized`.
///
/// Like the C# version, an option value is only consumed when it is valid
/// (`-d` needs an integer >= 0, `-b` a GUID); otherwise the option itself is reported
/// and the next argument is parsed normally. `--auto-launch` sets the delay to 0, and
/// the last of `--auto-launch` / `-d` wins.
pub fn parse<I>(args: I) -> Options
where
    I: IntoIterator,
    I::Item: Into<OsString>,
{
    let mut opts = Options::default();
    let mut parser = lexopt::Parser::from_args(args);
    // Parser errors can only be a non-UTF-8 option name; there is nothing sensible to keep.
    while let Ok(Some(arg)) = parser.next() {
        match arg {
            Short('h') | Long("help") => opts.show_help = true,
            Short('v') | Long("version") => opts.show_version = true,
            Long("silent") => opts.silent = true,
            Short('t') | Long("tray") => opts.tray = true,
            Long("settings") => opts.settings = true,
            Long("register") => opts.register = true,
            Long("unregister") => opts.unregister = true,
            Long("enable-autostart") => opts.enable_autostart = true,
            Long("disable-autostart") => opts.disable_autostart = true,
            Long("quit") => opts.quit = true,
            Long("test-mode") => opts.test_mode = true,
            Long("auto-launch") => {
                opts.auto_launch = true;
                opts.delay = Some(0);
            }
            Short('d') | Long("delay") => {
                let flag = flag_text(&arg); // `arg` borrows the parser
                match next_value(&mut parser, |v| v.parse::<i32>().ok().filter(|d| *d >= 0)) {
                    Some(d) => opts.delay = Some(d.unsigned_abs()),
                    None => opts.unrecognized.push(flag),
                }
            }
            Short('b') | Long("browser") => {
                let flag = flag_text(&arg);
                match next_value(&mut parser, |v| Uuid::try_parse(v).ok()) {
                    Some(id) => opts.browser_id = Some(id),
                    None => opts.unrecognized.push(flag),
                }
            }
            Short(_) | Long(_) => {
                let mut text = flag_text(&arg);
                if let Some(v) = parser.optional_value() {
                    text = format!("{text}={}", v.to_string_lossy());
                }
                opts.unrecognized.push(text);
            }
            Value(v) => {
                let v = v.to_string_lossy().into_owned();
                if v.starts_with('-') {
                    opts.unrecognized.push(v); // e.g. "-" or anything after "--"
                } else {
                    opts.url = Some(normalize_url(&v));
                }
            }
        }
    }
    opts
}

/// Consumes the next raw argument only if `convert` accepts it (the C# `Peek` + `Dequeue`).
fn next_value<T>(parser: &mut lexopt::Parser, convert: impl Fn(&str) -> Option<T>) -> Option<T> {
    let mut raw = parser.try_raw_args()?;
    let value = convert(raw.peek()?.to_str()?)?;
    raw.next();
    Some(value)
}

fn flag_text(arg: &lexopt::Arg) -> String {
    match arg {
        Short(c) => format!("-{c}"),
        Long(name) => format!("--{name}"),
        Value(v) => v.to_string_lossy().into_owned(),
    }
}

/// Truncates to [`MAX_URL_LENGTH`] chars, then percent-decodes (`Uri.UnescapeDataString`).
fn normalize_url(url: &str) -> String {
    let truncated: String = url.chars().take(MAX_URL_LENGTH).collect();
    percent_decode(&truncated).unwrap_or(truncated)
}

/// Decodes `%XX` escapes; `None` if the result is not valid UTF-8.
/// (.NET leaves only the invalid sequences escaped; here the whole string stays as given.)
fn percent_decode(s: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Options {
        parse(args.iter().copied())
    }

    #[test]
    fn no_args_gives_defaults() {
        assert_eq!(p(&[]), Options::default());
        assert!(!p(&[]).has_errors());
    }

    #[test]
    fn delay_forms() {
        for flag in ["-d", "--delay"] {
            let o = p(&[flag, "10"]);
            assert_eq!((o.delay, o.has_errors()), (Some(10), false));
        }
        assert_eq!(p(&["-d", "0"]).delay, Some(0));
    }

    #[test]
    fn bad_delay_is_reported_and_next_arg_parsed_normally() {
        let o = p(&["-d", "abc"]);
        assert_eq!(
            (o.delay, o.unrecognized.as_slice()),
            (None, ["-d".to_string()].as_slice())
        );
        assert_eq!(o.url.as_deref(), Some("abc")); // C# quirk: the bad value becomes the URL

        let o = p(&["-d", "-5"]);
        assert_eq!(o.delay, None);
        assert_eq!(o.unrecognized, ["-d", "-5"]);

        assert!(p(&["-d"]).has_errors());
    }

    #[test]
    fn browser_guid() {
        let id = Uuid::new_v4();
        for flag in ["-b", "--browser"] {
            let o = p(&[flag, &id.to_string()]);
            assert_eq!((o.browser_id, o.has_errors()), (Some(id), false));
        }
        let o = p(&["-b", "not-a-guid"]);
        assert_eq!((o.browser_id, o.has_errors()), (None, true));
        // N-format GUIDs are accepted by .NET too.
        assert_eq!(p(&["-b", &id.simple().to_string()]).browser_id, Some(id));
    }

    #[test]
    fn flags() {
        assert!(p(&["--silent"]).silent);
        assert!(p(&["--test-mode"]).test_mode);
        assert!(p(&["--tray"]).tray);
        assert!(p(&["-t"]).tray);
        assert!(p(&["--settings"]).settings);
        assert!(p(&["--register"]).register && p(&["--unregister"]).unregister);
        assert!(p(&["--enable-autostart"]).enable_autostart && p(&["--quit"]).quit);
        assert!(p(&["-h"]).show_help && p(&["--help"]).show_help);
        assert!(p(&["-v"]).show_version && p(&["--version"]).show_version);
    }

    #[test]
    fn auto_launch_sets_delay_zero_and_order_matters() {
        let o = p(&["--auto-launch"]);
        assert_eq!((o.auto_launch, o.delay), (true, Some(0)));
        assert_eq!(p(&["--auto-launch", "-d", "5"]).delay, Some(5));
        assert_eq!(p(&["-d", "5", "--auto-launch"]).delay, Some(0));
    }

    #[test]
    fn unknown_options_are_collected() {
        let o = p(&["--nope", "-x", "--foo=bar", "-"]);
        assert_eq!(o.unrecognized, ["--nope", "-x", "--foo=bar", "-"]);
        assert_eq!(o.url, None);
    }

    #[test]
    fn url_handling() {
        assert_eq!(
            p(&["https://example.com/path"]).url.as_deref(),
            Some("https://example.com/path")
        );
        assert_eq!(
            p(&["https://example.com/%E3%81%82"]).url.as_deref(),
            Some("https://example.com/あ")
        );
        assert_eq!(
            p(&["https://a.com", "https://b.com"]).url.as_deref(),
            Some("https://b.com")
        );
        let long = format!("https://example.com/{}", "a".repeat(9000));
        assert_eq!(p(&[&long]).url.unwrap().chars().count(), MAX_URL_LENGTH);
    }

    #[test]
    fn invalid_escapes_stay() {
        assert_eq!(normalize_url("a%zzb%"), "a%zzb%");
        assert_eq!(normalize_url("a%FFb"), "a%FFb"); // not UTF-8: left untouched
    }

    #[test]
    fn combined() {
        let o = p(&["-d", "3", "--silent", "https://example.com"]);
        assert_eq!((o.delay, o.silent), (Some(3), true));
        assert_eq!(o.url.as_deref(), Some("https://example.com"));
        assert!(!o.has_errors());
    }

    #[test]
    fn help_text_is_not_empty() {
        assert!(!HELP_TEXT.trim().is_empty());
    }
}
