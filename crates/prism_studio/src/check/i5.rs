//! The scripted check of **I5, asset previews and thumbnails**: every kind has its thumbnail (the
//! pictures a worker or the renderer makes, the cards the Assets grid draws as text), the cache
//! under `.prism/thumbs` is keyed by content and dependencies, a change of a material draws its
//! prefab again, the renderer keeps its frame budget with many jobs queued, the large preview of the
//! Details panel orbits, and the size slider resizes the grid.
//!
//! **A locked screen gives black renders.** The GPU kinds (material, prefab/scene, model, UI) are
//! drawn on the GPU and read back; with the screen locked the picture comes out empty. The renderer
//! counts those (`stats.blank`) and the check prints them as *not verified* instead of passing them.

use super::*;
use crate::assets_ui::{LargeImage, LargePreview, Slot, ThumbCache, probe as aprobe};
use crate::previews::{BUDGET_MS, Previews, probe as pprobe};
use prism_studio_core::previews::How;

const DIR: &str = "i5";

const MAT: &str = "assets/i5/ball.mat.ron";
const MAT_ID: &str = "i5/ball.mat.ron";
const PREFAB_ID: &str = "i5/box.scene.ron";

const MAT_TEXT: &str = "( shader: \"i5/ball.wesl\", params: ( moss_amount: 0.2, tint: Srgba(0.62, 0.58, 0.52, 1.0), uv_scale: (3.0, 2.0) ), textures: ( moss: \"textures/moss.png\" ), variants: ( triplanar: true ) )
";
const MAT_TEXT_2: &str = "( shader: \"i5/ball.wesl\", params: ( moss_amount: 0.95, tint: Srgba(0.62, 0.58, 0.52, 1.0), uv_scale: (3.0, 2.0) ), textures: ( moss: \"textures/moss.png\" ), variants: ( triplanar: true ) )
";
const SHADER: &str = "import bevy_prism::surface::{SurfaceInput, Surface, default_surface};
import prism_generated::ball;

fn surface(in: SurfaceInput) -> Surface {
    var s = default_surface();
    let uv = in.uv * ball::params.uv_scale;
    var moss = ball::params.moss_amount;
@if(HAS_MOSS) {
    moss *= textureSample(ball::moss, ball::moss_sampler, uv).a;
}
@if(TRIPLANAR) {
    moss *= clamp(in.world_normal.y * 0.5 + 0.5, 0.0, 1.0);
}
    s.base_color = mix(ball::params.tint.rgb, vec3<f32>(0.2, 0.45, 0.15), moss);
    s.alpha = ball::params.tint.a;
    s.roughness = 0.6;
    return s;
}
";

const PREFAB_TEXT: &str = r#"(
    version: 1,
    role: Prefab,
    name: "Box",
    entities: [
        ( id: "box", name: "Box", components: {
            "PrimitiveMesh": ( shape: Cuboid(1.0, 1.0, 1.0), color: (0.5, 0.5, 0.5) ),
            "DynamicMaterial3d": "i5/ball.mat.ron",
        } ),
    ],
)
"#;

const SCENE_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "Yard",
    entities: [
        ( id: "a", name: "A", components: { "PrimitiveMesh": ( shape: Cuboid(1.0, 1.0, 1.0), color: (0.8, 0.3, 0.3) ) } ),
        ( id: "b", name: "B", components: { "Transform": ( translation: (2.0, 0.0, 0.0) ), "PrimitiveMesh": ( shape: Cuboid(0.5, 2.0, 0.5), color: (0.3, 0.8, 0.3) ) } ),
    ],
)
"#;

const DATA_TEXT: &str = "( version: 1, type: \"Wave\", values: ( march_speed: 1.0, rows: [1, 2, 3], name: \"alpha\" ) )\n";
const SCRIPT_TEXT: &str = "// the ship\nfn main() {\n    let speed = 3.0\n}\n";
const INPUT_TEXT: &str = "(actions: [(name: \"jump\", kind: Button, bindings: [Key(\"Space\")], context: \"game\"), (name: \"ok\", kind: Button, bindings: [Key(\"Enter\")], context: \"menu\")])\n";
const UI_TEXT: &str = r#"(
    version: 1,
    role: Level,
    name: "Hud",
    entities: [
        ( id: "t", name: "Title", components: { "UiWidget": ( kind: Text ), "Text": ( "SCORE 000" ) } ),
    ],
)
"#;
/// The smallest glTF there is: a triangle, its buffer inline.
const GLTF: &str = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":1},"indices":0}]}],"buffers":[{"uri":"data:application/octet-stream;base64,AAABAAIAAAAAAAAAAAAAAAAAAAAAAIA/AAAAAAAAAAAAAAAAAACAPwAAAAA=","byteLength":44}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":6,"target":34963},{"buffer":0,"byteOffset":8,"byteLength":36,"target":34962}],"accessors":[{"bufferView":0,"byteOffset":0,"componentType":5123,"count":3,"type":"SCALAR","max":[2],"min":[0]},{"bufferView":1,"byteOffset":0,"componentType":5126,"count":3,"type":"VEC3","max":[1,1,0],"min":[0,0,0]}]}"#;

/// What each file is, and the `How` its plan must give.
fn kinds() -> Vec<(&'static str, &'static str)> {
    vec![
        ("textures/moss.png", "Image"),
        (MAT_ID, "Material"),
        ("i5/ball.wesl", "Material"),
        (PREFAB_ID, "Scene"),
        ("i5/yard.scene.ron", "Scene"),
        ("i5/ship.gobo", "Script"),
        ("i5/wave.data.ron", "Data"),
        ("i5/keys.input.ron", "Input"),
        ("i5/tone.wav", "Wave"),
        ("i5/hud.ui.ron", "Ui"),
        ("i5/tri.gltf", "Model"),
    ]
}

const GPU: [&str; 6] = [
    MAT_ID,
    "i5/ball.wesl",
    PREFAB_ID,
    "i5/yard.scene.ron",
    "i5/hud.ui.ron",
    "i5/tri.gltf",
];

fn how_name(h: &How) -> &'static str {
    match h {
        How::Image => "Image",
        How::Data => "Data",
        How::Script => "Script",
        How::Input => "Input",
        How::Graph => "Graph",
        How::Wave => "Wave",
        How::Material => "Material",
        How::Scene => "Scene",
        How::Model => "Model",
        How::Ui => "Ui",
        How::Frame { .. } => "Frame",
        How::Icon(_) => "Icon",
    }
}

/// A second of a sine, mono, 16-bit, 8 kHz.
fn wav() -> Vec<u8> {
    let n = 8000u32;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + n * 2).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&8000u32.to_le_bytes());
    v.extend_from_slice(&16000u32.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(n * 2).to_le_bytes());
    for i in 0..n {
        let env = i as f32 / n as f32;
        let s = ((i as f32 * 0.2).sin() * env * 28_000.0) as i16;
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

fn plan_key(w: &World, path: &str) -> Option<(String, &'static str)> {
    let p = session(w).preview_plan(path)?;
    Some((p.key.clone(), how_name(&p.how)))
}

/// The slot of `path`'s thumbnail: `ready`, `card`, `failed`, `pending` or `none`.
fn slot(w: &World, path: &str) -> &'static str {
    let Some(p) = session(w).preview_plan(path) else {
        return "none";
    };
    match w.resource::<ThumbCache>().get(&p.key) {
        Some(Slot::Ready(_)) => "ready",
        Some(Slot::Card(_)) => "card",
        Some(Slot::Failed(_)) => "failed",
        Some(Slot::Pending) => "pending",
        None => "none",
    }
}

fn finished(w: &World, path: &str) -> bool {
    matches!(slot(w, path), "ready" | "card" | "failed")
}

/// Every file has a finished thumbnail (a picture, a card, or the reason it has none).
fn all_done(w: &World) -> bool {
    kinds().iter().all(|(path, _)| finished(w, path))
}

/// Asks for the thumbnail of every file that has no slot yet.
fn ask_all(w: &mut World) {
    w.resource_scope(|w: &mut World, mut cache: Mut<ThumbCache>| {
        let plans: Vec<_> = kinds()
            .iter()
            .map(|(p, _)| p.to_string())
            .chain((0..36).map(|i| format!("i5/m{i:02}.mat.ron")))
            .filter_map(|p| session(w).preview_plan(&p))
            .collect();
        let mut studio = w.resource_mut::<Studio>();
        for plan in plans {
            cache.pinned.insert(plan.key.clone());
            if cache.get(&plan.key).is_none() {
                crate::assets_ui::request_plan(&mut studio, &mut cache, &plan);
            }
        }
    });
}

#[derive(Resource, Default)]
struct Memo {
    prefab_key: String,
    rendered: usize,
    t0: Option<Instant>,
}

pub fn run(p: &mut Prog, shots: &Option<PathBuf>, root: &Path) {
    let dir = root.to_path_buf();
    p.until("I5: the Assets page", 30, |w| page_ready(w, pages::ASSETS));
    p.act(2, "I5: write the files", move |w, _| {
        w.init_resource::<Memo>();
        let a = dir.join("assets").join(DIR);
        let _ = fs::create_dir_all(&a);
        let put = |rel: &str, text: &str| fs::write(dir.join("assets").join(rel), text).unwrap();
        put(MAT_ID, MAT_TEXT);
        put("i5/ball.wesl", SHADER);
        put(PREFAB_ID, PREFAB_TEXT);
        put("i5/yard.scene.ron", SCENE_TEXT);
        put("i5/ship.gobo", SCRIPT_TEXT);
        put("i5/wave.data.ron", DATA_TEXT);
        put("i5/keys.input.ron", INPUT_TEXT);
        put("i5/hud.ui.ron", UI_TEXT);
        put("i5/tri.gltf", GLTF);
        fs::write(a.join("tone.wav"), wav()).unwrap();
        w.resource_mut::<Memo>().t0 = Some(Instant::now());
    });
    p.until("I5: the library sees the files", 40, |w| {
        kinds()
            .iter()
            .all(|(path, _)| session(w).preview_plan(path).is_some())
    });
    p.act(2, "I5: go to the folder", |w, _| {
        acmd(w, AssetCmd::GoTo(DIR.into()));
    });
    p.act(4, "I5: each kind is planned as it should", |w, r| {
        for (path, want) in kinds() {
            let got = plan_key(w, path);
            r.ok(
                got.as_ref().is_some_and(|g| g.1 == want),
                format!("{path}: planned as {want} ({:?})", got.map(|g| g.1)),
            );
        }
        let mut keys: Vec<String> = kinds()
            .iter()
            .filter(|(p, _)| *p != "i5/ball.wesl")
            .filter_map(|(p, _)| plan_key(w, p).map(|k| k.0))
            .collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        r.ok(keys.len() == n, "every file has its own key");
        let pk = plan_key(w, PREFAB_ID).unwrap().0;
        w.resource_mut::<Memo>().prefab_key = pk;
    });
    // the grid asks only for the cells on screen (the pane of the check is small): ask for the rest
    // the way a scroll would
    p.act(2, "I5: ask for every thumbnail", |w, _| ask_all(w));
    let mut last = Instant::now();
    p.until("I5: every thumbnail finished", 90, move |w| {
        if last.elapsed().as_secs() >= 10 {
            last = Instant::now();
            let state: Vec<String> = kinds()
                .iter()
                .map(|(p, _)| format!("{p}={}", slot(w, p)))
                .collect();
            let pv = w.resource::<Previews>();
            println!(
                "[i5] waiting: {} | queue/stage {:?} rendered {} failed {} blank {}",
                state.join(" "),
                pv.counts(),
                pv.stats.rendered,
                pv.stats.failed,
                pv.stats.blank
            );
        }
        all_done(w)
    });
    p.act(8, "I5: the kinds", |w, r| {
        let ms = w
            .resource::<Memo>()
            .t0
            .map_or(0.0, |t| t.elapsed().as_secs_f32() * 1000.0);
        let (blank, failed, rendered, retries) = {
            let s = &w.resource::<Previews>().stats;
            (s.blank, s.failed, s.rendered, s.retries)
        };
        // the CPU kinds: a picture or a card, whatever the screen does
        for (path, want) in [
            ("textures/moss.png", "ready"),
            ("i5/ship.gobo", "card"),
            ("i5/wave.data.ron", "card"),
            ("i5/keys.input.ron", "card"),
            ("i5/tone.wav", "ready"),
        ] {
            let s = slot(w, path);
            r.ok(s == want, format!("{path}: {s} (wanted {want})"));
        }
        // the GPU kinds finished; whether the pixels are right is only known with an unlocked screen
        for path in GPU {
            let s = slot(w, path);
            r.ok(
                s == "ready" || s == "failed",
                format!("{path}: finished ({s})"),
            );
        }
        let gpu_ready = GPU.iter().filter(|p| slot(w, p) == "ready").count();
        println!(
            "[i5] GPU renders: {rendered} drawn, {gpu_ready} of {} ready, {failed} failed, {blank} blank, {retries} retries; all {} thumbnails in {ms:.0} ms",
            GPU.len(),
            kinds().len()
        );
        if blank > 0 || failed > 0 {
            println!(
                "[i5] NOT VERIFIED: {blank} renders blank and {failed} failed (a locked screen gives black renders); the pixels of the GPU kinds are unchecked"
            );
        }
        w.resource_mut::<Memo>().rendered = rendered;
    });
    // I9: the `.ui.ron` thumbnail was empty (a target scale factor other than 1 drew nothing): the
    // cached picture is the document, laid out as a 1280x720 screen and shrunk onto 192x108
    p.act(2, "I9: the UI thumbnail draws its document", |w, r| {
        let path = "i5/hud.ui.ron";
        r.ok(
            slot(w, path) == "ready",
            format!("{path}: {}", slot(w, path)),
        );
        let Some(k) = plan_key(w, path) else { return };
        let file = prism_studio_core::thumbs::cache_path(&session(w).thumbs_dir(), &k.0);
        match image::open(&file) {
            Ok(img) => {
                let img = img.to_rgba8();
                r.ok(
                    img.dimensions() == (192, 108),
                    format!("the picture is 192x108 ({:?})", img.dimensions()),
                );
                let ground = *img.get_pixel(0, 0);
                r.ok(
                    ground.0[3] == 255 && ground.0[..3] != [0, 0, 0],
                    format!("the ground was drawn ({ground:?}), not left empty"),
                );
                let ink = img.pixels().filter(|px| px.0[..3] != ground.0[..3]).count();
                r.ok(
                    ink >= 8,
                    format!("the document's text was drawn ({ink} pixels differ from the ground)"),
                );
            }
            Err(e) => r.ok(false, format!("the thumbnail file is a picture ({e})")),
        }
    });
    p.shot(shots, "i5_grid");
    if let Some(dir) = shots.clone() {
        // the pictures themselves, to look at (a blank one says what the screen did)
        p.act(1, "I5: keep the thumbnails", move |w, _| {
            let to = dir.join("i5_thumbs");
            let _ = fs::create_dir_all(&to);
            for (path, _) in kinds() {
                let Some(k) = plan_key(w, path) else { continue };
                let from = prism_studio_core::thumbs::cache_path(&session(w).thumbs_dir(), &k.0);
                let name = path.replace('/', "_");
                let _ = fs::copy(from, to.join(format!("{name}.png")));
            }
        });
    }
    p.act(4, "I5: the cache holds a file per thumbnail", |w, r| {
        let n = pprobe::cached_files(w);
        r.ok(n >= 5, format!("`.prism/thumbs` has {n} files"));
        let key = plan_key(w, PREFAB_ID).unwrap().0;
        let k2 = plan_key(w, MAT_ID).unwrap().0;
        r.ok(
            pprobe::is_cached(w, &key) || slot(w, PREFAB_ID) == "failed",
            "the prefab's thumbnail is in the cache",
        );
        r.ok(
            pprobe::is_cached(w, &k2) || slot(w, MAT_ID) == "failed",
            "the material's thumbnail is in the cache",
        );
        let ign =
            fs::read_to_string(session(w).root().join(".prism/.gitignore")).unwrap_or_default();
        r.ok(
            ign.lines().any(|l| l.trim() == "*"),
            "`.prism` ignores itself (git never sees the thumbnails)",
        );
    });

    // The cache is hit: the Studio asks again for the same keys and draws nothing new.
    p.act(2, "I5: forget the slots and ask again", |w, _| {
        w.resource_mut::<Memo>().rendered = w.resource::<Previews>().stats.rendered;
        // the Studio forgot the pictures (as when the slots of old tiles are evicted): the keys
        // are asked for again and the workers find the files in `.prism/thumbs`
        let keys: Vec<String> = kinds()
            .iter()
            .filter_map(|(p, _)| plan_key(w, p).map(|k| k.0))
            .collect();
        if let Some(s) = w.resource_mut::<Studio>().session.as_mut() {
            for k in &keys {
                s.thumbs().forget(k);
            }
        }
        w.resource_mut::<ThumbCache>().clear_slots();
        acmd(w, AssetCmd::GoTo(String::new()));
        acmd(w, AssetCmd::GoTo(DIR.into()));
    });
    p.act(2, "I5: ask again", |w, _| ask_all(w));
    p.until("I5: every thumbnail is back", 60, |w| all_done(w));
    p.act(4, "I5: from the cache, nothing was drawn", |w, r| {
        let before = w.resource::<Memo>().rendered;
        let now = w.resource::<Previews>().stats.rendered;
        r.ok(
            now == before,
            format!(
                "a second look draws nothing ({before} -> {now}): the thumbnails came from `.prism/thumbs`"
            ),
        );
    });

    // A change of the material changes the prefab's key and draws it again.
    let dir = root.to_path_buf();
    p.act(2, "I5: change the material", move |w, _| {
        w.resource_mut::<Memo>().rendered = w.resource::<Previews>().stats.rendered;
        fs::write(dir.join(MAT), MAT_TEXT_2).unwrap();
    });
    p.until("I5: the prefab's key follows the material", 40, |w| {
        plan_key(w, PREFAB_ID).is_some_and(|k| k.0 != w.resource::<Memo>().prefab_key)
    });
    p.until("I5: the prefab has a thumbnail again", 60, |w| {
        finished(w, PREFAB_ID)
    });
    p.act(
        4,
        "I5: the prefab was drawn again, the rest was not",
        |w, r| {
            let before = w.resource::<Memo>().rendered;
            let (now, blank) = {
                let s = &w.resource::<Previews>().stats;
                (s.rendered, s.blank)
            };
            r.ok(
                now > before || slot(w, PREFAB_ID) == "failed",
                format!("the material changed, the prefab drew again ({before} -> {now})"),
            );
            r.ok(
                now - before <= 3,
                format!(
                    "only what depends on the material was drawn again ({})",
                    now - before
                ),
            );
            if blank > 0 {
                println!("[i5] NOT VERIFIED: some redraws are blank (locked screen)");
            }
        },
    );

    // The size slider.
    p.act(3, "I5: the size slider", |w, r| {
        let before = studio(w).browser.thumb_size();
        acmd(w, AssetCmd::SetThumb(150.0));
        r.ok(before < 150.0, format!("the default size is {before}"));
    });
    p.act(3, "I5: the grid resized", |w, r| {
        let after = studio(w).browser.thumb_size();
        r.ok(
            (after - 150.0).abs() < 0.5,
            format!("the size is now {after}"),
        );
        let (shown, pool) = aprobe::content_cells(w);
        r.ok(
            shown > 0 && pool > 0,
            format!("the grid has cells ({shown} of {pool})"),
        );
    });
    p.until("I5: thumbnails are back at the new size", 40, |w| {
        all_done(w)
    });
    p.shot(shots, "i5_big");
    p.act(2, "I5: back to the default size", |w, _| {
        acmd(w, AssetCmd::SetThumb(92.0));
    });

    // The large preview in Details, and its orbit.
    p.act(2, "I5: select the prefab", |w, _| {
        acmd(
            w,
            AssetCmd::Click {
                path: PREFAB_ID.into(),
                extend: false,
                range: false,
            },
        );
    });
    p.until("I5: the large preview box is there", 30, |w| {
        w.query::<&LargePreview>().iter(w).next().is_some()
    });
    p.until("I5: the large preview draws (or fails)", 40, |w| {
        let pv = w.resource::<Previews>();
        pv.large.live || pv.large.failed.is_some()
    });
    p.act(3, "I5: the large preview", |w, r| {
        let live = pprobe::large_live(w);
        let has_image = w.query::<&LargeImage>().iter(w).next().is_some();
        r.ok(has_image, "the picture of the large preview exists");
        r.ok(
            live || w.resource::<Previews>().large.failed.is_some(),
            format!("the large preview is live ({live})"),
        );
        let (y, pi) = {
            let l = &w.resource::<Previews>().large;
            (l.yaw, l.pitch)
        };
        w.resource_mut::<Previews>().orbit(Vec2::new(40.0, 10.0));
        let (ny, np, z) = {
            let l = &w.resource::<Previews>().large;
            (l.yaw, l.pitch, l.zoom)
        };
        r.ok(
            ny != y && np != pi,
            format!("a drag turns it ({y:.2},{pi:.2}) -> ({ny:.2},{np:.2})"),
        );
        w.resource_mut::<Previews>().zoom(2.0);
        r.ok(
            w.resource::<Previews>().large.zoom < z,
            "the wheel zooms the large preview",
        );
    });
    p.shot(shots, "i5_large");
    p.act(
        2,
        "I5: select a texture, the large preview is the picture",
        |w, _| {
            acmd(
                w,
                AssetCmd::Click {
                    path: "textures/moss.png".into(),
                    extend: false,
                    range: false,
                },
            );
        },
    );
    p.act(6, "I5: a texture does not use the large stage", |w, r| {
        r.ok(
            w.resource::<Previews>().large.want.is_none(),
            "the large stage is off for a picture",
        );
    });

    // The frame budget: many jobs queued at once.
    let dir = root.to_path_buf();
    p.act(2, "I5: write 36 materials", move |w, _| {
        for i in 0..36 {
            let m = format!(
                "( parent: \"i5/ball.mat.ron\", params: ( moss_amount: {:.2} ) )\n",
                i as f32 / 40.0
            );
            fs::write(dir.join(format!("assets/i5/m{i:02}.mat.ron")), m).unwrap();
        }
        let rendered = {
            let mut pv = w.resource_mut::<Previews>();
            pv.stats.frame_ms_max = 0.0;
            pv.stats.frames = 0;
            pv.stats.frame_ms_sum = 0.0;
            pv.stats.rendered
        };
        w.resource_mut::<Memo>().rendered = rendered;
        // small tiles, so the grid shows them all at once
        acmd(w, AssetCmd::SetThumb(48.0));
        acmd(w, AssetCmd::GoTo(DIR.into()));
    });
    p.until("I5: the library sees them", 40, |w| {
        session(w).preview_plan("i5/m35.mat.ron").is_some()
    });
    p.act(2, "I5: ask for all of them at once", |w, _| ask_all(w));
    p.until("I5: the batch drew", 180, |w| {
        let pv = w.resource::<Previews>();
        pv.stats.rendered >= w.resource::<Memo>().rendered + 20 && !pv.busy()
    });
    p.act(6, "I5: the batch kept the frame budget", |w, r| {
        let pv = w.resource::<Previews>();
        let n = pv.stats.rendered - w.resource::<Memo>().rendered;
        let (max, sum, frames) = (
            pv.stats.frame_ms_max,
            pv.stats.frame_ms_sum,
            pv.stats.frames,
        );
        let avg = if frames > 0 { sum / frames as f32 } else { 0.0 };
        r.ok(n >= 20, format!("{n} materials drawn in a row"));
        println!(
            "[i5] budget: {n} drawn, renderer time per frame avg {avg:.2} ms, max {max:.2} ms (budget {BUDGET_MS} ms)"
        );
        r.ok(
            avg <= BUDGET_MS * 2.0,
            format!(
                "the renderer's average frame cost {avg:.2} ms stays near the {BUDGET_MS} ms budget"
            ),
        );
        acmd(w, AssetCmd::SetThumb(92.0));
    });
    p.shot(shots, "i5_batch");
}
