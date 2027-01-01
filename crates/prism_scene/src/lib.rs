//! Prism scenes (Studio session S4).
//!
//! ```text
//!   .scene.ron text ──parse──▶ SDM (Scene, Entity, Component, Value) ──spawn──▶ entities in a World
//!        ▲                          │ (no format-specific logic above this line)
//!        └──── serializer ◀─────────┘
//! ```
//!
//! | Module | What | Needs Bevy |
//! |---|---|---|
//! | [`value`] | [`Value`]: a component's value as data (the RON subset of a reflected value), with a parser and a printer | no |
//! | [`patch`] | the **patch algebra**: [`Address`], [`Patch`], exposed parameters, setting a field inside a [`Value`] | no |
//! | [`resolve`] | the **chain**: a prefab, its variants and an instance resolved to a flat scene, with the source of every field | no |
//! | [`data`] | **data assets** (S9): `.data.ron`, a typed sparse struct with a `parent:` chain, merged and tagged with the same layers an instance uses | no |
//! | [`ui`] | **UI documents** (G3+U1): `.ui.ron` widgets, `.style.ron` classes and tokens, text bindings, the declarative builder | no |
//! | [`sdm`] | the **scene data model**: [`Scene`], [`SceneEntity`], [`ComponentData`], the hierarchy, ids, problems | no |
//! | [`format`] | the `.scene.ron` **serializer**: reading a file into the SDM and writing entities and values as text | no |
//! | `reflect` | the bridge between [`Value`] and reflected values (defaults, apply) | yes |
//! | `schema` | the Studio's **own reader of the `TypeRegistry`**: field order, docs, ranges, handles (bead `prism-studio-nq1.29`) | yes |
//! | `validate` | checks the values of a data asset against the schema: unknown fields, wrong shapes, ranges | yes |
//! | `spawn` | resolves a scene and spawns it under a root, through reflection | yes |
//!
//! **The document is the truth** (proposal §2.4): the Studio edits the lossless text of a
//! `.scene.ron` file and derives the SDM from it, never the other way round. The SDM carries no
//! format-specific logic (decision of 2026-12-07), so a `.bsn` serializer can sit beside the RON one.

pub mod data;
pub mod format;
pub mod patch;
pub mod resolve;
pub mod sdm;
pub mod ui;
pub mod value;

#[cfg(feature = "bevy")]
pub mod game_types;
#[cfg(feature = "bevy")]
pub mod reflect;
#[cfg(feature = "bevy")]
pub mod schema;
#[cfg(feature = "bevy")]
pub mod spawn;
#[cfg(feature = "bevy")]
pub mod ui_components;
#[cfg(feature = "bevy")]
pub mod validate;

pub use patch::{Address, Param, Patch};
pub use sdm::{ComponentData, Instance, Problem, Role, Row, Scene, SceneEntity};
pub use value::Value;
