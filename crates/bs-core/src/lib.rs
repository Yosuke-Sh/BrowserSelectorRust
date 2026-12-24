//! Pure logic for BrowserSelector (no Windows dependencies).

pub mod appearance;
pub mod bundle;
pub mod cli;
pub mod i18n;
pub mod layout;
pub mod model;
pub mod rules;
pub mod settings_edit;
pub mod settings_store;
pub mod update;
pub mod url;

/// Crate version, for `--version` output.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::version().is_empty());
    }
}
