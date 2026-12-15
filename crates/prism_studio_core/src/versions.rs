//! The versions this build of the Studio targets (proposal §1.2 "Versioning": one Bevy per Prism
//! minor, decision D1).

/// The Studio's own version, for what a package `requires`.
pub const STUDIO_VERSION: &str = "0.1.0";
/// The Prism minor this Studio edits.
pub const PRISM_MINOR: &str = "0.9";
/// The Bevy minor that goes with it.
pub const BEVY_MINOR: &str = "0.20";
/// The exact Bevy version `prism new` writes into `Cargo.toml`.
pub const BEVY_DEPENDENCY: &str = "0.20.1";
/// The Gobo language level this Studio is built with, for `requires.gobo`. (The Gobo workspace is
/// versioned `0.0.0`; this is the number a package's requirement is checked against, bumped by
/// hand when Gobo changes what packages can rely on: follow-up gobo version, nq1.1qe.)
pub const GOBO_VERSION: &str = "0.1.0";
/// The newest `Prism.toml` `format` this build reads and writes.
pub const MANIFEST_FORMAT: u32 = 1;
/// The newest `catalog.ron` `version` this build reads and writes.
pub const CATALOG_VERSION: u32 = 1;

/// `"0.9.2"` → `"0.9"`, `"0.9"` → `"0.9"`.
pub fn minor_of(version: &str) -> &str {
    let mut dots = version.match_indices('.');
    dots.next();
    match dots.next() {
        Some((i, _)) => &version[..i],
        None => version,
    }
}
