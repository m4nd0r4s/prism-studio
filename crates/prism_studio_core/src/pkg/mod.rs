//! Packages (K1): the one unit of plugins, asset packs, material packs, UI kits and script
//! libraries (`docs/plugins-and-marketplace.md`).
//!
//! | Module | What |
//! |---|---|
//! | [`semver`] | versions and requirements (`^1.2`, `~1.2.3`, `>=1, <2`) |
//! | [`package`] | `package.toml`, the package folder, the content hash, the errors |
//! | [`resolve`] | the dependency resolver: one version per id, no conflicts |
//! | [`zip`] | `.prismpkg`: a zip with stored entries, byte-for-byte reproducible |
//! | [`registry`] | `~/.prism`: the cache, `registry/index.json`, publish |
//! | [`lock`] | a project's `[packages]` and `prism.lock`, and what they mount |
//! | [`install`] | install, remove, update and link as plans; the script links; restore |

pub mod create;
pub mod install;
pub mod lock;
pub mod package;
pub mod registry;
pub mod resolve;
pub mod semver;
pub mod zip;

pub use lock::{Lock, LockedPackage, PackageDep, PkgMount};
pub use package::{Kind, Package, PackageManifest, Permission, PkgError};
pub use registry::{IndexEntry, Registry};
pub use semver::{Version, VersionReq};
