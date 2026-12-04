//! Logic behind the settings window that has no UI in it: reordering, merging re-detected
//! browsers, duplicating and validating entries. The window edits copies of the lists and
//! writes them back on Save.

use crate::model::{Browser, UrlRule};
use uuid::Uuid;

/// Moves item `index` up (`delta` = -1) or down (`+1`); returns its new index, or `None` at
/// the ends. The caller renumbers with [`renumber`].
pub fn move_item<T>(list: &mut [T], index: usize, delta: isize) -> Option<usize> {
    let target = index
        .checked_add_signed(delta)
        .filter(|&t| t < list.len())?;
    if index >= list.len() {
        return None;
    }
    list.swap(index, target);
    Some(target)
}

/// `DisplayOrder` = position + 1, so the saved order is the order on screen.
pub fn renumber(browsers: &mut [Browser]) {
    for (i, b) in browsers.iter_mut().enumerate() {
        b.display_order = i as i32 + 1;
    }
}

fn same_exe(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Appends detected browsers whose executable is not in the list yet. Existing entries (even
/// edited or disabled ones) are untouched. Returns how many were added.
/// (The WPF version replaced the whole list, which dropped user edits.)
pub fn merge_detected(browsers: &mut Vec<Browser>, detected: Vec<Browser>) -> usize {
    let before = browsers.len();
    for d in detected {
        if !browsers
            .iter()
            .any(|b| same_exe(&b.executable_path, &d.executable_path))
        {
            browsers.push(d);
        }
    }
    renumber(browsers);
    browsers.len() - before
}

/// A copy with a new id, fresh usage counters, and no default flag.
pub fn duplicate(b: &Browser) -> Browser {
    Browser {
        id: Uuid::new_v4(),
        name: format!("{} (copy)", b.name),
        is_default: false,
        use_count: 0,
        last_used: Browser::default().last_used,
        ..b.clone()
    }
}

/// Makes `browsers[index]` the only default browser.
pub fn set_default(browsers: &mut [Browser], index: usize) {
    for (i, b) in browsers.iter_mut().enumerate() {
        b.is_default = i == index;
    }
}

/// Which input is wrong; the UI maps these to localized messages (`Dialog.*` keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    NameEmpty,
    PathEmpty,
    PathMissing,
    HotkeyLength,
    PatternEmpty,
    BrowserNotSelected,
    PriorityRange,
    Color,
    ProtocolName,
    DuplicateBrowser,
}

impl Invalid {
    pub const ALL: [Self; 10] = [
        Self::NameEmpty,
        Self::PathEmpty,
        Self::PathMissing,
        Self::HotkeyLength,
        Self::PatternEmpty,
        Self::BrowserNotSelected,
        Self::PriorityRange,
        Self::Color,
        Self::ProtocolName,
        Self::DuplicateBrowser,
    ];

    /// Locale key of the message.
    pub fn key(self) -> &'static str {
        match self {
            Self::NameEmpty => "Dialog.BrowserEdit.EnterBrowserName",
            Self::PathEmpty => "Dialog.BrowserEdit.SelectExecutableFile",
            Self::PathMissing => "Dialog.BrowserEdit.ExecutableFileNotFound",
            Self::HotkeyLength => "Settings.Error.HotkeyLength",
            Self::PatternEmpty => "Dialog.UrlRuleEdit.EnterPattern",
            Self::BrowserNotSelected => "Dialog.UrlRuleEdit.SelectBrowser",
            Self::PriorityRange => "Settings.Error.PriorityRange",
            Self::Color => "Settings.Error.Color",
            Self::ProtocolName => "Settings.Error.ProtocolName",
            Self::DuplicateBrowser => "Settings.Error.DuplicateBrowser",
        }
    }
}

/// `exists` tells whether the executable is on disk (injected so tests need no files).
pub fn validate_browser(b: &Browser, exists: impl Fn(&str) -> bool) -> Result<(), Invalid> {
    if b.name.trim().is_empty() {
        Err(Invalid::NameEmpty)
    } else if b.executable_path.trim().is_empty() {
        Err(Invalid::PathEmpty)
    } else if !exists(b.executable_path.trim()) {
        Err(Invalid::PathMissing)
    } else if b.hotkey.trim().chars().count() > 1 {
        Err(Invalid::HotkeyLength)
    } else {
        Ok(())
    }
}

/// Same executable and arguments as another entry (the WPF version refused those on add).
/// `skip` is the index being edited, which may of course equal itself.
pub fn is_duplicate(list: &[Browser], candidate: &Browser, skip: Option<usize>) -> bool {
    list.iter().enumerate().any(|(i, b)| {
        Some(i) != skip
            && same_exe(&b.executable_path, &candidate.executable_path)
            && b.arguments == candidate.arguments
    })
}

pub const PRIORITY_RANGE: std::ops::RangeInclusive<i32> = 1..=100;

pub fn validate_rule(r: &UrlRule) -> Result<(), Invalid> {
    if r.pattern.trim().is_empty() {
        Err(Invalid::PatternEmpty)
    } else if r.browser_name.trim().is_empty() {
        Err(Invalid::BrowserNotSelected)
    } else if !PRIORITY_RANGE.contains(&r.priority) {
        Err(Invalid::PriorityRange)
    } else {
        Ok(())
    }
}

/// Schemes the user must not hijack by registering them as "our" protocol.
const RESERVED_SCHEMES: [&str; 9] = [
    "http",
    "https",
    "file",
    "ftp",
    "mailto",
    "javascript",
    "data",
    "about",
    "ms-settings",
];

/// A custom protocol name: URL-scheme characters only and not a well-known scheme.
pub fn validate_protocol(name: &str) -> Result<(), Invalid> {
    let ok = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && !RESERVED_SCHEMES
            .iter()
            .any(|r| r.eq_ignore_ascii_case(name));
    if ok {
        Ok(())
    } else {
        Err(Invalid::ProtocolName)
    }
}

/// The picker updates `UseCount` / `LastUsed` on disk while the settings window is open;
/// copy those back so saving the window's list does not roll them back.
pub fn carry_usage(working: &mut [Browser], on_disk: &[Browser]) {
    for b in working {
        if let Some(d) = on_disk.iter().find(|d| d.id == b.id) {
            b.use_count = d.use_count;
            b.last_used.clone_from(&d.last_used);
        }
    }
}

/// Browser names a rule can point at, in list order.
pub fn rule_targets(browsers: &[Browser]) -> Vec<&str> {
    browsers.iter().map(|b| b.name.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser(name: &str, exe: &str) -> Browser {
        Browser {
            name: name.into(),
            executable_path: exe.into(),
            ..Browser::default()
        }
    }

    #[test]
    fn move_item_stops_at_the_ends() {
        let mut v = [1, 2, 3];
        assert_eq!(move_item(&mut v, 0, -1), None);
        assert_eq!(move_item(&mut v, 2, 1), None);
        assert_eq!(move_item(&mut v, 1, 1), Some(2));
        assert_eq!(v, [1, 3, 2]);
        assert_eq!(move_item(&mut v, 5, -1), None);
        assert_eq!(move_item(&mut v, 2, -1), Some(1));
        assert_eq!(v, [1, 2, 3]);
    }

    #[test]
    fn renumber_follows_list_order() {
        let mut v = vec![browser("a", "a"), browser("b", "b")];
        v[0].display_order = 9;
        renumber(&mut v);
        assert_eq!((v[0].display_order, v[1].display_order), (1, 2));
    }

    #[test]
    fn merge_keeps_user_edits_and_adds_only_new_exes() {
        let mut mine = vec![browser("My Chrome", r"C:\Chrome\chrome.exe")];
        mine[0].is_enabled = false;
        let detected = vec![
            browser("Google Chrome", r"c:\chrome\CHROME.exe"),
            browser("Edge", r"C:\Edge\msedge.exe"),
        ];
        assert_eq!(merge_detected(&mut mine, detected), 1);
        assert_eq!(mine.len(), 2);
        assert_eq!(mine[0].name, "My Chrome");
        assert!(!mine[0].is_enabled);
        assert_eq!((mine[1].name.as_str(), mine[1].display_order), ("Edge", 2));
    }

    #[test]
    fn duplicate_is_a_fresh_non_default_copy() {
        let mut b = browser("Edge", "e.exe");
        b.is_default = true;
        b.use_count = 7;
        let d = duplicate(&b);
        assert_ne!(d.id, b.id);
        assert_eq!(
            (d.name.as_str(), d.is_default, d.use_count),
            ("Edge (copy)", false, 0)
        );
        assert_eq!(d.executable_path, "e.exe");
    }

    #[test]
    fn set_default_is_exclusive() {
        let mut v = vec![browser("a", "a"), browser("b", "b")];
        v[0].is_default = true;
        set_default(&mut v, 1);
        assert_eq!((v[0].is_default, v[1].is_default), (false, true));
    }

    #[test]
    fn browser_validation_order() {
        let ok = |_: &str| true;
        assert_eq!(
            validate_browser(&browser(" ", "x"), ok),
            Err(Invalid::NameEmpty)
        );
        assert_eq!(
            validate_browser(&browser("n", " "), ok),
            Err(Invalid::PathEmpty)
        );
        assert_eq!(
            validate_browser(&browser("n", "x"), |_| false),
            Err(Invalid::PathMissing)
        );
        let mut b = browser("n", "x");
        b.hotkey = "ab".into();
        assert_eq!(validate_browser(&b, ok), Err(Invalid::HotkeyLength));
        b.hotkey = "a".into();
        assert_eq!(validate_browser(&b, ok), Ok(()));
    }

    #[test]
    fn duplicates_compare_exe_and_arguments() {
        let mut a = browser("a", r"C:\x\a.exe");
        a.arguments = "--incognito".into();
        let list = vec![a.clone()];
        let mut same = browser("other", r"c:\X\A.EXE");
        same.arguments = "--incognito".into();
        assert!(is_duplicate(&list, &same, None));
        assert!(!is_duplicate(&list, &same, Some(0)));
        same.arguments.clear();
        assert!(!is_duplicate(&list, &same, None));
    }

    #[test]
    fn protocol_names() {
        for ok in ["browserselector", "bs+x.y-1"] {
            assert_eq!(validate_protocol(ok), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "1abc",
            "a b",
            "HTTP",
            "https",
            "a/b",
            "..",
            "ms-settings",
        ] {
            assert_eq!(validate_protocol(bad), Err(Invalid::ProtocolName), "{bad}");
        }
    }

    #[test]
    fn usage_counters_come_from_disk() {
        let mut work = vec![browser("a", "a"), browser("b", "b")];
        let mut disk = vec![work[0].clone()];
        disk[0].use_count = 5;
        disk[0].last_used = "2026-01-01T00:00:00Z".into();
        work[0].name = "renamed".into();
        carry_usage(&mut work, &disk);
        assert_eq!((work[0].name.as_str(), work[0].use_count), ("renamed", 5));
        assert_eq!(work[0].last_used, "2026-01-01T00:00:00Z");
        assert_eq!(work[1].use_count, 0);
    }

    #[test]
    fn rule_validation() {
        let mut r = UrlRule::default();
        assert_eq!(validate_rule(&r), Err(Invalid::PatternEmpty));
        r.pattern = "*.x.com".into();
        assert_eq!(validate_rule(&r), Err(Invalid::BrowserNotSelected));
        r.browser_name = "Edge".into();
        assert_eq!(validate_rule(&r), Ok(()));
        for bad in [0, 101, -3] {
            r.priority = bad;
            assert_eq!(validate_rule(&r), Err(Invalid::PriorityRange));
        }
    }
}
