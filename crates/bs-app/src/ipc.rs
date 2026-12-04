//! Forwarding a command line from a second process to the resident one.
//!
//! The wire format is the argument list joined with NUL (which cannot occur in an argument),
//! so spaces and quotes inside arguments survive without any escaping. An empty message is
//! an empty argument list (= a plain launch).

use std::ffi::OsString;

pub fn encode(args: &[OsString]) -> String {
    args.iter()
        .map(|a| a.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\0")
}

pub fn decode(message: &str) -> Vec<String> {
    if message.is_empty() {
        Vec::new()
    } else {
        message.split('\0').map(String::from).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn round_trip_keeps_spaces_and_unicode() {
        let args = ["-d", "3", "https://example.com/a b?q=日本語"];
        assert_eq!(decode(&encode(&os(&args))), args);
    }

    #[test]
    fn no_arguments_is_an_empty_message() {
        assert_eq!(encode(&[]), "");
        assert!(decode("").is_empty());
    }

    #[test]
    fn decoded_arguments_parse_like_a_fresh_launch() {
        let opts = bs_core::cli::parse(decode(&encode(&os(&["--silent", "https://example.com"]))));
        assert!(opts.silent);
        assert_eq!(opts.url.as_deref(), Some("https://example.com"));
    }
}
