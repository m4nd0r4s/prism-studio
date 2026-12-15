//! What an asset looks like in the browser (session I5): which way each kind is previewed, the
//! cache key of a preview, and the parts that need no GPU (cards, waveforms).
//!
//! * [`plan`] says, for one asset, **how** it is previewed ([`How`]) and under which **key**. The
//!   key is a hash of the file's own content hash *and the content hashes of everything it
//!   depends on* (the dependency index), so a prefab's thumbnail is stale when its material, its
//!   texture or its shader changes, and only then. Renaming or moving a file keeps its key.
//! * The images a GPU makes (materials, prefabs, scenes, models, UI documents) are drawn by the
//!   Studio, which owns the renderer; the worker threads of [`crate::thumbs`] read them back from
//!   `.prism/thumbs/<key>.png` when they exist.
//! * Everything else is made here, on the workers: a [`Card`] (an icon and a few lines: the key
//!   fields of a data asset, the first lines of a script, the action count of an input map) and
//!   the waveform of a `.wav`.
//!
//! Nothing in `.prism/` is ever committed.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::kind::{KindId, kinds};
use crate::library::Library;
use crate::thumbs::{self, Thumb};

/// Bump it when previews are made differently: every cached one is then stale.
pub const VERSION: u32 = 3;
/// The width of a UI document's thumbnail, px (the height follows the 16:9 of the canvas).
pub const UI_W: u32 = 192;

/// How an asset is previewed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The image itself, scaled down (a worker decodes it).
    Image,
    /// A card of the key fields of a data asset (a worker).
    Data,
    /// A mini code card (a worker).
    Script,
    /// A card of an input map: the action count (a worker).
    Input,
    /// A card of a shader graph: kind, nodes and wires (a worker).
    Graph,
    /// A waveform (a worker).
    Wave,
    /// A lit sphere with the material (the Studio renders it).
    Material,
    /// A prefab or a scene, with a camera framed on it (the Studio renders it).
    Scene,
    /// A model, with a camera framed on it (the Studio renders it).
    Model,
    /// A UI document at a small resolution (the Studio renders it).
    Ui,
    /// Nothing to draw: the kind's icon, and why.
    Icon(String),
}

impl How {
    /// Whether the Studio's renderer makes it (the rest is the workers' or an icon).
    pub fn is_gpu(&self) -> bool {
        matches!(self, How::Material | How::Scene | How::Model | How::Ui)
    }

    /// Whether the result is a [`Card`] (a `.json` in the cache) and not a picture.
    pub fn is_card(&self) -> bool {
        matches!(self, How::Data | How::Script | How::Input | How::Graph)
    }

    fn tag(&self) -> &'static str {
        match self {
            How::Image => "image",
            How::Data => "data",
            How::Script => "script",
            How::Input => "input",
            How::Graph => "graph",
            How::Wave => "wave",
            How::Material => "material",
            How::Scene => "scene",
            How::Model => "model",
            How::Ui => "ui",
            How::Icon(_) => "icon",
        }
    }
}

/// What one asset needs to be previewed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The cache key (`<key>.png` or `<key>.json` in `.prism/thumbs`); empty for an icon.
    pub key: String,
    /// The way.
    pub how: How,
    /// The asset the preview draws: the asset itself, except a shader, which is drawn on a
    /// material that uses it.
    pub render: String,
}

/// The way and the key of the preview of `path`, from the library (its kinds, content hashes and
/// dependency index). `None` for a path the library does not have.
pub fn plan(lib: &Library, path: &str) -> Option<Plan> {
    let info = lib.get(path)?;
    let mut render = path.to_string();
    let how = match &info.kind {
        k if *k == kinds::TEXTURE => {
            if thumbs::supported(path) {
                How::Image
            } else {
                How::Icon(thumbs::unsupported_reason(path))
            }
        }
        k if *k == kinds::MATERIAL => {
            // only a dynamic material (it names a shader) can be drawn without its Rust type
            let dynamic = lib
                .index()
                .transitive_dependencies(path)
                .iter()
                .any(|d| lib.get(d).is_some_and(|f| f.kind == kinds::SHADER));
            if dynamic {
                How::Material
            } else {
                How::Icon("a typed material: drawn by its game, not here".into())
            }
        }
        k if *k == kinds::SCENE || *k == kinds::PREFAB => How::Scene,
        k if *k == kinds::MODEL => How::Model,
        k if *k == kinds::UI => How::Ui,
        k if *k == kinds::DATA => How::Data,
        k if *k == kinds::SCRIPT => How::Script,
        k if *k == kinds::INPUT_MAP => How::Input,
        k if *k == kinds::SHADER_GRAPH => How::Graph,
        k if *k == kinds::AUDIO => {
            if path.to_ascii_lowercase().ends_with(".wav") {
                How::Wave
            } else {
                let ext = path.rsplit('.').next().unwrap_or("this format");
                How::Icon(format!("no waveform for .{ext} yet"))
            }
        }
        k if *k == kinds::SHADER => {
            // a shader is shown on a material that uses it
            let user = lib
                .index()
                .referrers_of(path)
                .into_iter()
                .find(|r| lib.get(r).is_some_and(|f| f.kind == kinds::MATERIAL))
                .map(str::to_string);
            match user {
                Some(m) => {
                    render = m;
                    How::Material
                }
                None => How::Icon("no material uses this shader yet".into()),
            }
        }
        _ => How::Icon(String::new()),
    };
    if matches!(how, How::Icon(_)) {
        return Some(Plan {
            key: String::new(),
            how,
            render,
        });
    }
    let key = key_of(lib, &render, &how);
    Some(Plan { key, how, render })
}

/// The key: version, way, the file's own hash and the hashes of everything it depends on.
fn key_of(lib: &Library, render: &str, how: &How) -> String {
    let mut h = Sha256::new();
    h.update(format!("v{VERSION}|{}|", how.tag()));
    h.update(lib.get(render).map_or("", |f| f.hash.as_str()));
    let mut deps: Vec<String> = lib
        .index()
        .transitive_dependencies(render)
        .iter()
        .map(|d| lib.get(d).map_or(String::new(), |f| f.hash.clone()))
        .collect();
    if *how == How::Ui {
        // a UI document is drawn with the project's style sheets: any of them may restyle it
        deps.extend(
            lib.files()
                .values()
                .filter(|f| f.kind == kinds::STYLE)
                .map(|f| f.hash.clone()),
        );
    }
    deps.sort();
    for d in deps {
        h.update(b"|");
        h.update(d.as_bytes());
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    hex[..24].to_string()
}

// ---- cards ---------------------------------------------------------------------------------------

/// An icon and a few lines: what a thumbnail is for a kind that has nothing to draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// The kind's name (`Data`, `Script`, `InputMap`): the icon is picked by the Studio.
    pub icon: String,
    /// The first line, in the body font (the type of a data asset, the file's name).
    pub title: String,
    /// The lines under it.
    pub lines: Vec<String>,
    /// The lines are code (monospace, left aligned).
    pub mono: bool,
}

fn clip(s: &str, n: usize) -> String {
    let s = s.trim_end();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n.saturating_sub(1)).collect();
        t.push('\u{2026}');
        t
    }
}

fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{n:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn plural(n: usize, word: &str) -> String {
    let w = word.replace('_', " ");
    if n == 1 {
        format!("{n} {}", w.trim_end_matches('s'))
    } else if w.ends_with('s') {
        format!("{n} {w}")
    } else {
        format!("{n} {w}s")
    }
}

/// The card of a data asset: its type, then up to three key fields, lists first (`3 waves`),
/// then numbers and strings (`speed 1.5`), in the file's order.
pub fn data_card(text: &str) -> Card {
    let mut card = Card {
        icon: kinds::DATA.as_str().into(),
        title: "Data".into(),
        lines: vec![],
        mono: false,
    };
    let Ok(v) = ron::from_str::<serde_json::Value>(text) else {
        card.lines.push("cannot be read".into());
        return card;
    };
    if let Some(t) = v.get("type").and_then(|t| t.as_str()) {
        card.title = clip(t, 22);
    } else if let Some(p) = v.get("parent").and_then(|t| t.as_str()) {
        card.title = clip(
            &format!("child of {}", p.rsplit('/').next().unwrap_or(p)),
            22,
        );
    }
    let Some(values) = v.get("values").and_then(|x| x.as_object()) else {
        return card;
    };
    let at = |name: &str| text.find(&format!("{name}:")).unwrap_or(usize::MAX);
    let mut fields: Vec<(&String, &serde_json::Value)> = values.iter().collect();
    fields.sort_by_key(|(n, _)| at(n));
    let mut lists = Vec::new();
    let mut scalars = Vec::new();
    for (name, val) in fields {
        let label = name.replace('_', " ");
        match val {
            serde_json::Value::Array(a) => lists.push(plural(a.len(), name)),
            serde_json::Value::Number(n) => {
                scalars.push(format!("{label} {}", number(n.as_f64().unwrap_or(0.0))))
            }
            serde_json::Value::String(s) if !s.contains('/') => {
                scalars.push(format!("{label} {}", clip(s, 14)))
            }
            serde_json::Value::Bool(b) => scalars.push(format!("{label} {b}")),
            _ => {}
        }
    }
    card.lines = lists
        .into_iter()
        .chain(scalars)
        .take(3)
        .map(|l| clip(&l, 24))
        .collect();
    if card.lines.is_empty() {
        card.lines.push(plural(values.len(), "field"));
    }
    card
}

/// The first lines of a script, as a mini code card (leading blank lines skipped).
pub fn script_card(text: &str, name: &str) -> Card {
    let lines: Vec<String> = text
        .lines()
        .skip_while(|l| l.trim().is_empty())
        .take(7)
        .map(|l| clip(&l.replace('\t', "  "), 34))
        .collect();
    Card {
        icon: kinds::SCRIPT.as_str().into(),
        title: name.to_string(),
        lines,
        mono: true,
    }
}

/// The card of a shader graph: its kind, how many nodes, and the first ones that matter.
pub fn graph_card(text: &str) -> Card {
    let mut card = Card {
        icon: kinds::SHADER_GRAPH.as_str().into(),
        title: "Graph".into(),
        lines: vec![],
        mono: false,
    };
    match crate::graph_edit::read(text) {
        Ok(g) => {
            card.title = clip(&format!("{} graph", g.kind.name()), 22);
            let wires: usize = g
                .nodes
                .iter()
                .map(|n| {
                    n.inputs
                        .0
                        .iter()
                        .filter(|p| matches!(p.wire, prism_nodes::Wire::From(..)))
                        .count()
                })
                .sum();
            card.lines.push(clip(&plural(g.nodes.len(), "node"), 24));
            card.lines.push(clip(&plural(wires, "wire"), 24));
            if !g.properties.is_empty() {
                card.lines
                    .push(clip(&plural(g.properties.len(), "property"), 24));
            }
        }
        Err(_) => card.lines.push("cannot be read".into()),
    }
    card
}

/// The card of an input map: how many actions and contexts, and the first names.
pub fn input_card(text: &str) -> Card {
    let mut card = Card {
        icon: kinds::INPUT_MAP.as_str().into(),
        title: "Input map".into(),
        lines: vec![],
        mono: false,
    };
    match crate::input_map::InputMap::read(text) {
        Ok(m) => {
            card.title = plural(m.actions.len(), "action");
            let ctx = crate::input_map::contexts(&m);
            if !ctx.is_empty() {
                card.lines.push(clip(&plural(ctx.len(), "context"), 24));
                card.lines.push(clip(&ctx.join(", "), 24));
            }
            let names: Vec<&str> = m.actions.iter().take(3).map(|a| a.name.as_str()).collect();
            if !names.is_empty() {
                card.lines.push(clip(&names.join(", "), 24));
            }
        }
        Err(_) => card.lines.push("cannot be read".into()),
    }
    card
}

/// Reads a card from its cache file's text.
pub fn card_from_json(text: &str) -> Option<Card> {
    serde_json::from_str(text).ok()
}

// ---- waveforms -----------------------------------------------------------------------------------

/// Peaks per column of a WAV file's samples (0..1), and its length in seconds. PCM 8/16/24/32 and
/// float 32, any number of channels; anything else says so.
pub fn wav_peaks(src: &Path, columns: usize) -> Result<(Vec<f32>, f32), String> {
    let meta = std::fs::metadata(src).map_err(|e| format!("cannot read the file: {e}"))?;
    if meta.len() > 64 * 1024 * 1024 {
        return Err(format!(
            "too large for a waveform ({} MB)",
            meta.len() / (1024 * 1024)
        ));
    }
    let b = std::fs::read(src).map_err(|e| format!("cannot read the file: {e}"))?;
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a RIFF WAVE file".into());
    }
    let (mut fmt, mut data) = (None, None);
    let mut at = 12;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        let body = at + 8..(at + 8 + len).min(b.len());
        match id {
            b"fmt " if body.len() >= 16 => {
                let f = &b[body.clone()];
                let tag = u16::from_le_bytes([f[0], f[1]]);
                let ch = u16::from_le_bytes([f[2], f[3]]) as usize;
                let rate = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
                let bits = u16::from_le_bytes([f[14], f[15]]) as usize;
                // 0xFFFE is "extensible": the sub-format's first two bytes are the real tag
                let tag = if tag == 0xFFFE && f.len() >= 26 {
                    u16::from_le_bytes([f[24], f[25]])
                } else {
                    tag
                };
                fmt = Some((tag, ch.max(1), rate.max(1), bits));
            }
            b"data" => data = Some(body.clone()),
            _ => {}
        }
        at = at + 8 + len + (len & 1);
    }
    let (Some((tag, ch, rate, bits)), Some(data)) = (fmt, data) else {
        return Err("the file has no samples".into());
    };
    let bytes = &b[data];
    let width = bits / 8;
    if width == 0 || !(tag == 1 || tag == 3) || (tag == 3 && width != 4) {
        return Err(format!("format {tag} with {bits} bits has no waveform yet"));
    }
    let frames = bytes.len() / (width * ch);
    if frames == 0 {
        return Err("the file has no samples".into());
    }
    let sample = |i: usize| -> f32 {
        let o = i * width;
        match (tag, width) {
            (1, 1) => (bytes[o] as f32 - 128.0) / 128.0,
            (1, 2) => i16::from_le_bytes([bytes[o], bytes[o + 1]]) as f32 / 32768.0,
            (1, 3) => {
                let v = i32::from_le_bytes([0, bytes[o], bytes[o + 1], bytes[o + 2]]) >> 8;
                v as f32 / 8_388_608.0
            }
            (1, 4) => {
                i32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as f32
                    / 2_147_483_648.0
            }
            _ => f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]),
        }
    };
    let cols = columns.max(1);
    let mut peaks = vec![0.0f32; cols];
    for (c, p) in peaks.iter_mut().enumerate() {
        let from = c * frames / cols;
        let to = (((c + 1) * frames) / cols).max(from + 1).min(frames);
        let step = ((to - from) / 64).max(1);
        let mut f = from;
        while f < to {
            for k in 0..ch {
                *p = p.max(sample(f * ch + k).abs());
            }
            f += step;
        }
    }
    Ok((peaks, frames as f32 / rate as f32))
}

/// The picture of a waveform: bars mirrored about the middle on a transparent ground.
pub fn waveform_image(peaks: &[f32], w: u32, h: u32) -> Thumb {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let max = peaks.iter().copied().fold(0.0f32, f32::max).max(1e-4);
    for x in 0..w {
        let p = peaks[(x as usize * peaks.len() / w as usize).min(peaks.len() - 1)] / max;
        let half = (p * (h as f32 / 2.0 - 2.0)).max(1.0) as i32;
        let mid = (h / 2) as i32;
        for y in (mid - half).max(0)..(mid + half).min(h as i32) {
            let o = ((y as u32 * w + x) * 4) as usize;
            // brighter towards the middle of the column
            let t = 1.0 - (y - mid).unsigned_abs() as f32 / half as f32 * 0.45;
            px[o] = (90.0 * t) as u8;
            px[o + 1] = (190.0 * t) as u8;
            px[o + 2] = (255.0 * t) as u8;
            px[o + 3] = 255;
        }
    }
    Thumb {
        width: w,
        height: h,
        rgba: std::sync::Arc::new(px),
    }
}

/// Whether a kind is one the previews draw something for (the rest shows its icon).
pub fn is_previewable(kind: &KindId) -> bool {
    [
        kinds::TEXTURE,
        kinds::MATERIAL,
        kinds::SCENE,
        kinds::PREFAB,
        kinds::MODEL,
        kinds::UI,
        kinds::DATA,
        kinds::SCRIPT,
        kinds::INPUT_MAP,
        kinds::AUDIO,
        kinds::SHADER,
    ]
    .contains(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_card_has_the_type_and_three_key_fields() {
        let c = data_card(
            r#"
// a comment
( version: 1, type: "Wave", values: ( march_speed: 1.0, rows: [1, 2, 3], name: "alpha", gain: 3.5, ok: true ) )"#,
        );
        assert_eq!(c.title, "Wave");
        // lists first, then the scalars in the file's order
        assert_eq!(c.lines, vec!["3 rows", "march speed 1", "name alpha"]);
        let c = data_card(
            "( version: 1, type: \"Campaign\", values: ( levels: 3, level_1: \"levels/a.scene.ron\" ) )",
        );
        assert_eq!(c.lines, vec!["levels 3"]);
        assert_eq!(data_card("not ron at all {{").lines, vec!["cannot be read"]);
    }

    #[test]
    fn a_script_card_is_its_first_lines() {
        let c = script_card("\n\n// hello\nfn main() {\n}\n", "ship.gobo");
        assert_eq!(c.lines[0], "// hello");
        assert!(c.mono && c.title == "ship.gobo");
        let long = script_card(&"x".repeat(80), "a");
        assert!(long.lines[0].ends_with('\u{2026}') && long.lines[0].chars().count() == 34);
    }

    #[test]
    fn an_input_card_counts_actions() {
        let c = input_card(
            "(actions: [(name: \"a\", kind: Button, context: \"menu\"), (name: \"b\", kind: Button)])",
        );
        assert_eq!(c.title, "2 actions");
        assert!(c.lines.iter().any(|l| l.contains("1 context")));
    }

    fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + samples.len() as u32 * 2).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 2).to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(samples.len() as u32 * 2).to_le_bytes());
        for s in samples {
            v.extend_from_slice(&s.to_le_bytes());
        }
        v
    }

    #[test]
    fn a_wav_has_peaks_and_a_length() {
        let dir = std::env::temp_dir().join(format!("prism-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.wav");
        // a quiet half then a loud half
        let mut s = vec![1000i16; 500];
        s.extend(vec![30000i16; 500]);
        std::fs::write(&f, wav(&s, 1000)).unwrap();
        let (p, secs) = wav_peaks(&f, 4).unwrap();
        assert!((secs - 1.0).abs() < 1e-3, "{secs}");
        assert!(p[0] < 0.05 && p[3] > 0.9, "{p:?}");
        let img = waveform_image(&p, 32, 16);
        assert_eq!(img.rgba.len(), 32 * 16 * 4);
        assert!(img.rgba.iter().any(|b| *b != 0));
        std::fs::write(dir.join("b.wav"), b"nope").unwrap();
        assert!(wav_peaks(&dir.join("b.wav"), 4).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_key_follows_the_content_of_the_file_and_of_what_it_uses() {
        use crate::library::tests::lib_of;
        let prefab = |m: &str| {
            format!(
                "(version: 1, role: Prefab, name: \"p\", entities: [(id: \"root\", name: \"R\", components: {{ \"DynamicMaterial3d\": \"{m}\" }})])"
            )
        };
        let files = |mat: &str, tex: &[u8]| {
            let mut v: Vec<(&'static str, String)> = vec![
                ("prefabs/p.prefab.ron", prefab("materials/m.mat.ron")),
                ("materials/m.mat.ron", mat.to_string()),
                ("materials/s.wesl", "// a shader".to_string()),
                ("textures/t.png", String::from_utf8_lossy(tex).to_string()),
            ];
            v.sort();
            v
        };
        let build = |mat: &str, tex: &[u8]| {
            let f = files(mat, tex);
            let refs: Vec<(&str, &str)> = f.iter().map(|(a, b)| (*a, b.as_str())).collect();
            lib_of(&refs)
        };
        let mat = "( shader: \"materials/s.wesl\", params: ( map: \"textures/t.png\" ) )";
        let (_g, _p, a) = build(mat, b"one");
        let pa = plan(&a, "prefabs/p.prefab.ron").unwrap();
        assert_eq!(pa.how, How::Scene);
        assert_eq!(pa.key.len(), 24);
        // the same files: the same key
        let (_g2, _p2, a2) = build(mat, b"one");
        assert_eq!(plan(&a2, "prefabs/p.prefab.ron").unwrap().key, pa.key);
        // the material's text changes: the prefab's key changes with it
        let (_g3, _p3, b) = build(&format!("{mat} "), b"one");
        assert_ne!(plan(&b, "prefabs/p.prefab.ron").unwrap().key, pa.key);
        assert_ne!(
            plan(&b, "materials/m.mat.ron").unwrap().key,
            plan(&a, "materials/m.mat.ron").unwrap().key
        );
        // so does the texture's
        let (_g4, _p4, c) = build(mat, b"two");
        assert_ne!(plan(&c, "prefabs/p.prefab.ron").unwrap().key, pa.key);
        // a texture's key depends on its own content only; a kind with nothing to draw has none
        assert_eq!(plan(&c, "textures/t.png").unwrap().how, How::Image);
        assert_eq!(plan(&a, "nothing").map(|p| p.key), None);
        // a material of a Rust type (no shader) is not drawn here
        let (_g5, _p5, d) = build("( type: \"rock\", params: () )", b"one");
        assert!(matches!(
            plan(&d, "materials/m.mat.ron").unwrap().how,
            How::Icon(_)
        ));
    }
}
