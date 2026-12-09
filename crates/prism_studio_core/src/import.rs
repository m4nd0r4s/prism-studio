//! Import settings (S3): the loader settings of a texture, in the Bevy `.meta` file beside it.
//!
//! The `.meta` is Bevy's own format (`meta_format_version`, `asset: Load(loader, settings)`), so
//! the Studio only edits values Bevy already knows and never adds keys of its own (§1.3.4). It is
//! read and written through [`prism_doc::RonDoc`], so an edit changes one line and keeps the rest
//! of the file as it is, and it is **one group on the project stack** like the other asset
//! operations, so it is undone with the same key. A texture without a `.meta` shows the defaults;
//! the first edit creates the file from [`TEXTURE_META`].
//!
//! Only textures (`is_srgb` and the sampler) are covered in S3; meshes, audio and the rest of the
//! image settings (format, array layout, usage) are a follow-up. The sampler is one of three
//! presets (`Default`, nearest, linear): a hand-written descriptor shows as `Custom` and is left
//! alone.

use std::fs;

use prism_doc::{Path as DocPath, RonDoc};

use crate::kind::kinds;
use crate::ops::{Applied, Assets, Change, OpError, name_of};

/// What a new texture `.meta` contains: the loader's defaults (sRGB, the default sampler).
pub const TEXTURE_META: &str = "(\n    meta_format_version: \"1.0\",\n    asset: Load(\n        loader: \"bevy_image::image_loader::ImageLoader\",\n        settings: (\n            format: FromExtension,\n            is_srgb: true,\n            sampler: Default,\n            asset_usage: (\"MAIN_WORLD | RENDER_WORLD\"),\n        ),\n    ),\n)\n";

/// `Descriptor(..)` with every filter nearest (Bevy's `ImageSampler::nearest()`).
pub const SAMPLER_NEAREST: &str = "Descriptor((label: None, address_mode_u: ClampToEdge, address_mode_v: ClampToEdge, address_mode_w: ClampToEdge, mag_filter: Nearest, min_filter: Nearest, mipmap_filter: Nearest, lod_min_clamp: 0.0, lod_max_clamp: 32.0, compare: None, anisotropy_clamp: 1, border_color: None))";

/// `Descriptor(..)` with every filter linear (Bevy's `ImageSampler::linear()`).
pub const SAMPLER_LINEAR: &str = "Descriptor((label: None, address_mode_u: ClampToEdge, address_mode_v: ClampToEdge, address_mode_w: ClampToEdge, mag_filter: Linear, min_filter: Linear, mipmap_filter: Linear, lod_min_clamp: 0.0, lod_max_clamp: 32.0, compare: None, anisotropy_clamp: 1, border_color: None))";

/// The sampler of a texture, as far as the Studio edits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampler {
    /// The project's default sampler.
    Default,
    /// Nearest filtering.
    Nearest,
    /// Linear filtering.
    Linear,
    /// Something else, written by hand: shown, not changed by the presets.
    Custom,
}

impl Sampler {
    /// The three presets, in the order a dropdown shows them.
    pub const PRESETS: [Sampler; 3] = [Sampler::Default, Sampler::Nearest, Sampler::Linear];

    /// What a dropdown calls it.
    pub fn label(self) -> &'static str {
        match self {
            Sampler::Default => "Default",
            Sampler::Nearest => "Nearest",
            Sampler::Linear => "Linear",
            Sampler::Custom => "Custom",
        }
    }

    fn ron(self) -> Option<&'static str> {
        match self {
            Sampler::Default => Some("Default"),
            Sampler::Nearest => Some(SAMPLER_NEAREST),
            Sampler::Linear => Some(SAMPLER_LINEAR),
            Sampler::Custom => None,
        }
    }

    fn of(text: &str) -> Sampler {
        let t: String = text.split_whitespace().collect();
        if t == "Default" {
            Sampler::Default
        } else if t.contains("mag_filter:Nearest")
            && t.contains("min_filter:Nearest")
            && t.contains("mipmap_filter:Nearest")
        {
            Sampler::Nearest
        } else if t.contains("mag_filter:Linear")
            && t.contains("min_filter:Linear")
            && t.contains("mipmap_filter:Linear")
        {
            Sampler::Linear
        } else {
            Sampler::Custom
        }
    }
}

/// The import settings of a texture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureImport {
    /// There is a `.meta` file (otherwise these are the loader's defaults).
    pub exists: bool,
    /// The image is colour data in sRGB (off: linear data, a normal map).
    pub srgb: bool,
    /// The sampler.
    pub sampler: Sampler,
    /// The `.meta` could not be read: why.
    pub problem: Option<String>,
}

/// One edit of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportEdit {
    /// `is_srgb`.
    Srgb(bool),
    /// `sampler`, to one of the presets.
    Sampler(Sampler),
}

fn settings(key: &str) -> DocPath {
    format!("asset/settings/{key}")
        .parse()
        .expect("a valid path")
}

impl Assets<'_> {
    /// Whether `asset` is a kind whose import settings the Studio edits (a texture).
    pub fn has_import_settings(&self, asset: &str) -> bool {
        self.lib
            .get(asset)
            .is_some_and(|i| i.kind == kinds::TEXTURE)
    }

    /// The import settings of a texture, from its `.meta` (the defaults without one).
    pub fn texture_import(&self, asset: &str) -> Result<TextureImport, OpError> {
        let info = self
            .lib
            .get(asset)
            .ok_or_else(|| OpError::NotFound(asset.into()))?;
        let meta = self.project.asset_roots()[info.root]
            .path
            .join(format!("{asset}.meta"));
        let Ok(text) = fs::read_to_string(&meta) else {
            return Ok(TextureImport {
                exists: false,
                srgb: true,
                sampler: Sampler::Default,
                problem: None,
            });
        };
        Ok(match read_settings(&text) {
            Ok((srgb, sampler)) => TextureImport {
                exists: true,
                srgb,
                sampler,
                problem: None,
            },
            Err(why) => TextureImport {
                exists: true,
                srgb: true,
                sampler: Sampler::Default,
                problem: Some(why),
            },
        })
    }

    /// Edits one setting of a texture's `.meta` (creating it from [`TEXTURE_META`] if there is
    /// none). One line changes; the edit is a group on the project stack.
    pub fn edit_texture_import(
        &mut self,
        asset: &str,
        edit: ImportEdit,
    ) -> Result<Applied, OpError> {
        let info = self
            .lib
            .get(asset)
            .ok_or_else(|| OpError::NotFound(asset.into()))?;
        if info.kind != kinds::TEXTURE {
            return Err(OpError::Io(format!(
                "{asset} has no import settings the Studio edits"
            )));
        }
        let meta = self.project.asset_roots()[info.root]
            .path
            .join(format!("{asset}.meta"));
        let before = fs::read(&meta).ok();
        let text = match &before {
            Some(b) => String::from_utf8(b.clone())
                .map_err(|_| OpError::Io(format!("{asset}.meta is not text")))?,
            None => TEXTURE_META.to_string(),
        };
        let mut doc =
            RonDoc::parse(&text).map_err(|e| OpError::Io(format!("{asset}.meta: {e}")))?;
        let (key, value, what) = match edit {
            ImportEdit::Srgb(on) => ("is_srgb", on.to_string(), format!("sRGB {}", on_off(on))),
            ImportEdit::Sampler(s) => {
                let Some(ron) = s.ron() else {
                    return Err(OpError::NothingToDo);
                };
                ("sampler", ron.to_string(), format!("sampler {}", s.label()))
            }
        };
        doc.set(&settings(key), &value)
            .map_err(|e| OpError::Io(format!("{asset}.meta: {e}")))?;
        let after = doc.text().as_bytes().to_vec();
        if before.as_deref() == Some(after.as_slice()) {
            return Err(OpError::NothingToDo);
        }
        self.commit_writes(
            format!("Set {what} of {}", name_of(asset)),
            vec![Change::Write {
                path: meta,
                before,
                after: Some(after),
            }],
        )
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn read_settings(text: &str) -> Result<(bool, Sampler), String> {
    let doc = RonDoc::parse(text).map_err(|e| e.to_string())?;
    let srgb = doc
        .get_as::<bool>(&settings("is_srgb"))
        .ok_or("no `is_srgb` under asset/settings")?;
    let sampler = doc
        .get(&settings("sampler"))
        .map(Sampler::of)
        .unwrap_or(Sampler::Default);
    Ok((srgb, sampler))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::KindRegistry;
    use crate::library::tests::lib_of;
    use crate::ops::ProjectUndo;
    use crate::project::Project;

    fn setup(meta: Option<&str>) -> (tempfile::TempDir, Project, crate::library::Library) {
        let mut files = vec![("textures/moss.png", "png")];
        if let Some(m) = meta {
            files.push(("textures/moss.png.meta", m));
        }
        lib_of(&files)
    }

    #[test]
    fn without_a_meta_the_defaults_show_and_the_first_edit_creates_it() {
        let (_g, project, mut lib) = setup(None);
        let reg = KindRegistry::builtin();
        let mut undo = ProjectUndo::default();
        let mut a = Assets {
            project: &project,
            registry: &reg,
            lib: &mut lib,
            undo: &mut undo,
        };
        let t = a.texture_import("textures/moss.png").unwrap();
        assert!(!t.exists && t.srgb && t.sampler == Sampler::Default);
        let done = a
            .edit_texture_import("textures/moss.png", ImportEdit::Srgb(false))
            .unwrap();
        assert_eq!(done.label, "Set sRGB off of moss.png");
        let meta = project.root().join("assets/textures/moss.png.meta");
        let text = fs::read_to_string(&meta).unwrap();
        assert!(text.contains("is_srgb: false,"), "{text}");
        let t = a.texture_import("textures/moss.png").unwrap();
        assert!(t.exists && !t.srgb);
        // undo removes the file it created
        a.undo_last().unwrap();
        assert!(!meta.exists());
    }

    #[test]
    fn an_edit_is_one_line_and_keeps_comments_and_undoes() {
        let with_comment = TEXTURE_META.replace(
            "            is_srgb: true,",
            "            is_srgb: true, // colour data\n",
        );
        let (_g, project, mut lib) = setup(Some(&with_comment));
        let reg = KindRegistry::builtin();
        let mut undo = ProjectUndo::default();
        let mut a = Assets {
            project: &project,
            registry: &reg,
            lib: &mut lib,
            undo: &mut undo,
        };
        let meta = project.root().join("assets/textures/moss.png.meta");
        let before = fs::read_to_string(&meta).unwrap();
        a.edit_texture_import("textures/moss.png", ImportEdit::Sampler(Sampler::Linear))
            .unwrap();
        let after = fs::read_to_string(&meta).unwrap();
        assert_eq!(
            before.lines().count(),
            after.lines().count(),
            "one line changes: {after}"
        );
        assert!(after.contains("// colour data"), "{after}");
        assert_eq!(
            a.texture_import("textures/moss.png").unwrap().sampler,
            Sampler::Linear
        );
        a.edit_texture_import("textures/moss.png", ImportEdit::Sampler(Sampler::Nearest))
            .unwrap();
        assert_eq!(
            a.texture_import("textures/moss.png").unwrap().sampler,
            Sampler::Nearest
        );
        // setting what it already is, is nothing to do
        assert!(matches!(
            a.edit_texture_import("textures/moss.png", ImportEdit::Sampler(Sampler::Nearest)),
            Err(OpError::NothingToDo)
        ));
        a.undo_last().unwrap();
        a.undo_last().unwrap();
        assert_eq!(fs::read_to_string(&meta).unwrap(), before);
    }

    #[test]
    fn a_meta_that_does_not_read_is_reported_not_overwritten() {
        let (_g, project, mut lib) = setup(Some("not ron at all ((("));
        let reg = KindRegistry::builtin();
        let mut undo = ProjectUndo::default();
        let mut a = Assets {
            project: &project,
            registry: &reg,
            lib: &mut lib,
            undo: &mut undo,
        };
        let t = a.texture_import("textures/moss.png").unwrap();
        assert!(t.problem.is_some());
        assert!(
            a.edit_texture_import("textures/moss.png", ImportEdit::Srgb(false))
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(project.root().join("assets/textures/moss.png.meta")).unwrap(),
            "not ron at all ((("
        );
    }

    #[test]
    fn the_sampler_presets_read_back_as_themselves() {
        for s in Sampler::PRESETS {
            assert_eq!(Sampler::of(s.ron().unwrap()), s);
        }
        assert_eq!(
            Sampler::of("Descriptor((mag_filter: Linear, min_filter: Nearest))"),
            Sampler::Custom
        );
    }
}
