//! Exit Account wallet operations and dossier verification logic.
//!
//! Placeholder: the wallet lands in Phase 1 and verification in Phase 3.

/// Version of this library, shown by the binaries that use it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
