//! Packages declare asset kinds (`[[asset_kinds]]` in `package.toml`): once installed, the Studio
//! classifies their files, links them to the images they name and previews them (bead
//! prism-studio-4ha: prism.sprites' `.sheet.ron`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use prism_studio_core::kind::{KindId, KindRegistry, kinds};
use prism_studio_core::pkg::Registry;
use prism_studio_core::pkg::install::Op;
use prism_studio_core::pkg::package::PackageManifest;
use prism_studio_core::previews::How;
use prism_studio_core::session::{LibraryStatus, Session};

const KIND: &str = r#"
[[asset_kinds]]
id = "SpriteSheet"
ext = ".sheet.ron"
name = "Sprite sheet"
label = "Sprite sheets"
icon = "grid"
refs = "relative"
refs_base = "dir"
preview = "first-image"
preview_cell = "cell"
"#;

const SHEET: &str = "(\n  cell: (4, 2),\n  dir: \"hero/\",\n  clips: [\n    (name: \"idle\", image: \"idle.png\", fps: 8),\n    (name: \"run\", image: \"run.png\"),\n  ],\n)\n";

fn manifest(extra: &str) -> Result<PackageManifest, String> {
    let text = format!(
        "[package]\nid = \"t.sprites\"\nversion = \"1.0.0\"\nkinds = [\"asset-pack\"]\n[contents]\nassets = \"assets/\"\n{extra}"
    );
    PackageManifest::parse(Path::new("package.toml"), &text).map_err(|e| e.to_string())
}

#[test]
fn a_package_toml_declares_asset_kinds_and_bad_entries_are_refused() {
    let m = manifest(KIND).unwrap();
    assert_eq!(m.asset_kinds.len(), 1);
    assert_eq!(m.asset_kinds[0].ext, ".sheet.ron");
    // it survives the round trip through the text `prism pkg new` writes
    let again = PackageManifest::parse(Path::new("p"), &m.to_toml()).unwrap();
    assert_eq!(again.asset_kinds, m.asset_kinds);

    let bad =
        manifest("[[asset_kinds]]\nid = \"a b\"\next = \"sheet\"\nrefs = \"maybe\"\n").unwrap_err();
    assert!(bad.contains("`id` must be"), "{bad}");
    assert!(bad.contains("`refs` is one of"), "{bad}");
    let twice = manifest(&format!("{KIND}{KIND}")).unwrap_err();
    assert!(twice.contains("declared twice"), "{twice}");
}

#[test]
fn the_registry_adds_package_kinds_but_never_replaces_prisms_own() {
    let m = manifest(&format!(
        "{KIND}\n[[asset_kinds]]\nid = \"Material\"\next = \".foo.ron\"\n\n[[asset_kinds]]\nid = \"Steal\"\next = \".mat.ron\"\n"
    ))
    .unwrap();
    let mut reg = KindRegistry::builtin();
    reg.register_package_kinds([&m]);
    let sheet = KindId::new("SpriteSheet");
    assert_eq!(reg.kind_of("sprites/hero.sheet.ron"), Some(sheet.clone()));
    let spec = reg.get(&sheet).unwrap();
    assert_eq!(spec.meta.name.as_deref(), Some("Sprite sheet"));
    assert_eq!(spec.meta.label.as_deref(), Some("Sprite sheets"));
    assert_eq!(spec.meta.package.as_deref(), Some("t.sprites"));
    // `Material` and `.mat.ron` are Prism's
    assert_eq!(reg.kind_of("a.mat.ron"), Some(kinds::MATERIAL));
    assert_eq!(reg.kind_of("a.foo.ron"), None);
    assert!(reg.get(&KindId::new("Steal")).is_none());
}

fn png(path: &Path, w: u32, h: u32, color: [u8; 4]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    for y in 0..2.min(h) {
        for x in 0..4.min(w) {
            img.put_pixel(x, y, image::Rgba(color));
        }
    }
    img.save(path).unwrap();
}

fn package(root: &Path) -> PathBuf {
    let dir = root.join("src-sprites");
    fs::create_dir_all(dir.join("assets/sprites")).unwrap();
    fs::write(
        dir.join("package.toml"),
        format!(
            "[package]\nid = \"t.sprites\"\nversion = \"1.0.0\"\nname = \"Sprites\"\ndescription = \"test\"\nkinds = [\"asset-pack\"]\n[contents]\nassets = \"assets/\"\n{KIND}"
        ),
    )
    .unwrap();
    fs::write(dir.join("assets/sprites/hero.sheet.ron"), SHEET).unwrap();
    png(
        &dir.join("assets/sprites/hero/idle.png"),
        16,
        2,
        [255, 0, 0, 255],
    );
    png(
        &dir.join("assets/sprites/hero/run.png"),
        16,
        2,
        [0, 255, 0, 255],
    );
    dir
}

fn project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets/scenes")).unwrap();
    fs::write(
        dir.join("Prism.toml"),
        "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(dir.join("assets/scenes/main.scene.ron"), "(entities: [])\n").unwrap();
}

#[test]
fn an_installed_package_kind_is_classified_linked_and_previewed_as_its_first_frame() {
    let t = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(t.path()).unwrap();
    let (proj, home) = (root.join("proj"), root.join("home"));
    project(&proj);
    Registry::open(&home)
        .unwrap()
        .publish_local(&package(&root))
        .unwrap();
    let mut s = Session::open_in(&proj, None, Some(home.clone())).unwrap();
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );
    let plan = s
        .pkg_plan(&Op::Install {
            id: "t.sprites".into(),
            req: None,
        })
        .unwrap();
    s.pkg_apply(&plan).unwrap();
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );

    let sheet = "packages/t_sprites/sprites/hero.sheet.ron";
    let sheet_kind = KindId::new("SpriteSheet");
    assert_eq!(s.registry().kind_of(sheet), Some(sheet_kind.clone()));
    let (kind, deps, counted) = s
        .with_library(|l| {
            (
                l.get(sheet).map(|f| f.kind.clone()),
                l.index()
                    .dependencies_of(sheet)
                    .iter()
                    .map(|r| (r.target.clone(), r.resolved))
                    .collect::<Vec<_>>(),
                l.kind_counts().get(&sheet_kind).copied(),
            )
        })
        .unwrap();
    assert_eq!(kind, Some(sheet_kind), "the browser counts the sheet");
    assert_eq!(counted, Some(1));
    assert_eq!(
        deps,
        [
            ("packages/t_sprites/sprites/hero/idle.png".to_string(), true),
            ("packages/t_sprites/sprites/hero/run.png".to_string(), true),
        ],
        "the clip images, relative to the sheet's folder and its `dir`"
    );

    // the thumbnail: the first clip's image, cropped to one cell
    let plan = s.preview_plan(sheet).unwrap();
    assert_eq!(plan.render, "packages/t_sprites/sprites/hero/idle.png");
    assert!(
        matches!(&plan.how, How::Frame { of, cell } if of == sheet && cell.as_deref() == Some("cell"))
    );
    let src = s.asset_abs(&plan.render).unwrap();
    let of = s.asset_abs(sheet).unwrap();
    let cache = root.join("thumbs");
    let mut th = prism_studio_core::thumbs::Thumbnailer::new(cache, None);
    th.request_make(
        &plan.key,
        src,
        prism_studio_core::thumbs::Make::Frame {
            of,
            cell: Some("cell".into()),
        },
    );
    let start = std::time::Instant::now();
    let done = loop {
        let d = th.poll();
        if let Some(d) = d.into_iter().next() {
            break d;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no thumbnail");
        std::thread::sleep(Duration::from_millis(20));
    };
    let Ok(prism_studio_core::thumbs::Preview::Image(t)) = done.result else {
        panic!("{:?}", done.result);
    };
    assert_eq!((t.width, t.height), (4, 2), "one cell");
    assert_eq!(&t.rgba[..4], &[255, 0, 0, 255], "of the first clip");
}

#[test]
fn prism_sprites_declares_the_sheet_kind() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/prism.sprites/package.toml");
    let m = PackageManifest::parse(&dir, &fs::read_to_string(&dir).unwrap()).unwrap();
    let mut reg = KindRegistry::builtin();
    reg.register_package_kinds([&m]);
    assert_eq!(
        reg.kind_of("sprites/soldier.sheet.ron"),
        Some(KindId::new("SpriteSheet"))
    );
}
