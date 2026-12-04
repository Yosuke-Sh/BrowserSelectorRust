//! Pure logic (no Windows dependencies). Filled in from Phase 1.

/// Placeholder so the crate has one test.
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
