//! `prism_doc`: a generic, path-addressed, **lossless** RON document.
//!
//! The Studio never re-serializes a file it edits. It keeps the text, asks `ron` where every value
//! is, and splices only the span that changes: **one edit changes one line**, comments, key order,
//! spacing and trailing commas survive, an edit that would leave the file unparseable is refused
//! and changes nothing, and every edit returns the [`Edit`] (`at`, `old`, `new`) that undo is made
//! of. It works on any RON file (`.mat.ron`, `.scene.ron`, `.vfx.ron`, `.data.ron`, `catalog.ron`),
//! at any depth; the format-specific knowledge lives with the callers, as paths.
//!
//! ```
//! use prism_doc::{RonDoc, Path};
//!
//! let mut doc = RonDoc::parse("// a rock\n(\n    params: ( moss: 0.5 ), // wet\n)\n").unwrap();
//! let moss: Path = "params/moss".parse().unwrap();
//! assert_eq!(doc.get(&moss), Some("0.5"));
//! let edit = doc.set(&moss, "0.9").unwrap();            // one line changes
//! assert_eq!(doc.text(), "// a rock\n(\n    params: ( moss: 0.9 ), // wet\n)\n");
//! doc.apply_edit(&edit.invert()).unwrap();              // undo
//! assert_eq!(doc.get(&moss), Some("0.5"));
//! ```
//!
//! | Call | Does |
//! |---|---|
//! | [`RonDoc::get`], [`RonDoc::get_as`], [`RonDoc::entries`] | read the text of a value, a typed value, the rows of a tree view |
//! | [`RonDoc::set`], [`RonDoc::set_value`] | replace one value |
//! | [`RonDoc::set_entry`] | replace or add a struct field / map entry (a new line, with its sibling's indent) |
//! | [`RonDoc::push_item`], [`RonDoc::insert_item`] | add a list item |
//! | [`RonDoc::remove`] | remove a field, entry or item with its line and trailing comment |
//! | [`RonDoc::apply_edit`], [`Edit::invert`] | redo and undo |
//! | [`RonDoc::replace_all`] | take the text from disk again |
//!
//! Limits, each pinned by a test: a comment *above* an entry stays when the entry is removed; a
//! tuple's length is part of its type so only `set` edits it; `Some(..)` is a value, replaced
//! whole; the text is parsed again after each edit, which is linear in the file (fine up to
//! megabytes, not meant for a file edited per keystroke at 50 MB).

mod doc;
mod lex;
mod path;

pub use doc::{Child, Container, DocError, Edit, Entry, Kind, RonDoc, diff_lines, float};
pub use path::{Path, PathError, Seg};
