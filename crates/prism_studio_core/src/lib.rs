//! Prism Studio's UI-less core (proposal §4.1).
//!
//! The guide is `docs/project.md`. Pure Rust on purpose: no bevy, no `bevy_prism`, no UI. It builds in seconds, is testable
//! headlessly, is shared by the `prism` CLI and the Studio, and keeps working while the game's own
//! code does not compile (§4.5).
//!
//! | Module | What |
//! |---|---|
//! | [`project`] | [`Project`]: open (find `Prism.toml` upward), create, layout, `.prism/` |
//! | [`manifest`] | `Prism.toml`: typed [`Manifest`] plus a lossless, comment-preserving [`ManifestDoc`] |
//! | [`kind`] | asset kinds (§1.3.1): the [`KindRegistry`], classification, reference readers |
//! | [`scan`] | the asset tree with content hashes |
//! | [`catalog`] | `assets/catalog.ron`: path ↔ GUID for repair (§1.3.2) |
//! | [`index`] | the dependency index: who references whom |
//! | [`repair`] | detect and repair assets moved outside the Studio |
//! | [`check`] | `prism check`: manifest, catalog and references, as typed problems |
//! | [`build`] | the Cargo runner and the Build panel's data model |
//! | [`watch`] | the debounced, classifying file watcher |
//! | [`session`] | one open project: documents, watcher, build, polled by the UI |
//! | [`config`] | per-user state outside any project (recent projects) |
//! | [`document`], [`undo`] | open documents: lossless text, dirty state, per-document undo, external changes |
//! | [`data`] | data assets (S9): edits of a `.data.ron` document, the cached loader, its problems |
//! | [`scaffold`] | `prism new` |
//!
//! ```ignore
//! use prism_studio_core::{build::{BuildRunner, CargoOptions, BuildEvent}, Project};
//!
//! let project = Project::open(".")?;
//! println!("{} ({} asset root(s))", project.manifest().project.name, project.asset_roots().len());
//! let build = BuildRunner::spawn(&project, CargoOptions::build())?;
//! for event in build.events() {
//!     if let BuildEvent::Finished(done) = event {
//!         println!("{:?} in {:?}", done.outcome, done.duration);
//!     }
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

// the `#[gobo_host::module]` macro names the crate `gobo` (extension API, K2)
extern crate gobo_host as gobo;

pub mod ansi;
pub mod bench;
pub mod build;
mod build_total;
pub mod catalog;
pub mod check;
pub mod check_sound;
pub mod config;
pub mod console;
pub mod data;
pub mod debug;
pub mod diff;
pub mod dock;
pub mod document;
pub mod editor;
pub mod embed;
pub mod engine;
pub mod error;
pub mod export;
pub mod ext;
pub mod fields;
pub mod graph_edit;
pub mod highlight;
pub mod history;
pub mod import;
pub mod index;
pub mod input_map;
pub mod installed;
pub mod instance;
pub mod kind;
pub mod library;
pub mod links;
pub mod manifest;
pub mod matfields;
pub mod onboarding;
pub mod ops;
pub mod pkg;
pub mod play;
pub mod prefab;
pub mod previews;
pub mod project;
pub mod reload;
pub mod repair;
pub mod samples;
pub mod scaffold;
pub mod scan;
pub mod scene;
pub mod script;
pub mod script_lsp;
pub mod script_service;
pub mod session;
pub mod show;
pub mod sound;
pub mod templates;
pub mod testrun;
pub mod text_lang;
pub mod thumbs;
pub mod ui_edit;
pub mod undo;
mod util;
pub mod versions;
pub mod wake;
pub mod watch;
pub mod wesl_lang;
pub mod worker;

pub use catalog::{Catalog, CatalogEntry, Guid};
pub use error::{Error, Result, SourceError};
pub use index::Index;
pub use kind::{KindId, KindRegistry, KindSpec};
pub use library::Library;
pub use manifest::{Manifest, ManifestDoc};
pub use project::{AssetRoot, Layout, Project};
pub use scan::Scan;
pub use wake::Waker;
