//! Port of `src/version.ts`.

/// Single source of truth: the `version` in `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_semver_from_cargo() {
        assert_eq!(super::VERSION, env!("CARGO_PKG_VERSION"));
        assert_eq!(super::VERSION.split('.').count(), 3);
    }
}
