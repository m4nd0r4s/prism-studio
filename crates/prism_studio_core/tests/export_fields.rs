//! The Export form's fields (S14 polish): checked while typed, written to `[export]`, undone as
//! one project step each.
#![cfg(target_os = "macos")]

use std::fs;
use std::path::Path;
use std::time::Duration;

use prism_studio_core::export::fields::{Field, apply, check, read};
use prism_studio_core::scaffold::{NewProject, create_project};
use prism_studio_core::session::{LibraryStatus, Session};
use prism_studio_core::{ManifestDoc, Project};

fn project(dir: &Path) -> Project {
    let root = dir.join("demo");
    create_project(&root, &NewProject::new("demo").with_main_scene()).unwrap();
    image::RgbaImage::new(64, 64)
        .save(root.join("small.png"))
        .unwrap();
    image::RgbaImage::new(600, 512)
        .save(root.join("wide.png"))
        .unwrap();
    image::RgbaImage::new(512, 512)
        .save(root.join("icon.png"))
        .unwrap();
    fs::write(root.join("x.icns"), b"icns").unwrap();
    fs::write(root.join("notes.txt"), b"hi").unwrap();
    Project::open(&root).unwrap()
}

#[test]
fn every_field_says_what_is_wrong_while_you_type() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path());
    let err = |f: Field, t: &str| check(&p, &f, t).error;
    let warn = |f: Field, t: &str| check(&p, &f, t).warning;
    // an empty text clears the key: always fine
    for f in [
        Field::Title,
        Field::Identifier,
        Field::Version,
        Field::Icon,
        Field::MinMacos,
    ] {
        assert!(check(&p, &f, "  ").ok());
    }
    assert!(err(Field::Title, "a/b").is_some());
    assert!(err(Field::Title, ".hidden").is_some());
    assert!(err(Field::Title, "My Game").is_none());
    assert!(err(Field::Identifier, "game").is_some());
    assert!(err(Field::Identifier, "com..game").is_some());
    assert!(err(Field::Identifier, "com.my game").is_some());
    assert!(err(Field::Identifier, "com.apple.thing").is_some());
    assert!(err(Field::Identifier, "com.studio.game-2").is_none());
    assert!(warn(Field::Identifier, "dev.prism.demo").is_some());
    assert!(err(Field::Version, "1.2.3.4").is_some());
    assert!(err(Field::Version, "v1").is_some());
    assert!(err(Field::Version, "1.2").is_none());
    assert!(err(Field::Build, "-1").is_some());
    assert!(err(Field::Build, "x").is_some());
    assert!(err(Field::Build, "1000000").is_some());
    assert!(err(Field::Build, "7").is_none());
    assert!(err(Field::MinMacos, "9").is_some());
    assert!(err(Field::MinMacos, "10.12").is_some());
    assert!(err(Field::MinMacos, "13.3").is_none());
    assert!(err(Field::Category, "games").is_some());
    assert!(err(Field::Category, "public.app-category.games").is_none());
    assert!(err(Field::Description, &"x".repeat(501)).is_some());
    // the icon: exists, png or icns, square, big enough
    assert!(err(Field::Icon, "nope.png").is_some());
    assert!(err(Field::Icon, "notes.txt").is_some());
    assert!(err(Field::Icon, "wide.png").unwrap().contains("square"));
    assert!(err(Field::Icon, "small.png").is_none());
    assert!(warn(Field::Icon, "small.png").unwrap().contains("64"));
    assert!(check(&p, &Field::Icon, "icon.png").error.is_none());
    assert!(check(&p, &Field::Icon, "icon.png").warning.is_none());
    assert!(check(&p, &Field::Icon, "x.icns").ok());
    // the output folder
    assert!(err(Field::Out, "notes.txt").is_some());
    assert!(warn(Field::Out, "assets/out").is_some());
    assert!(check(&p, &Field::Out, "builds/mac").ok());
    // features: never the Studio's link
    assert!(err(Field::Features("release".into()), "fast-audio, studio").is_some());
    assert!(err(Field::Features("release".into()), "fast audio").is_none());
    assert!(err(Field::Features("release".into()), "bad!name").is_some());
    assert!(err(Field::Target, "nope").is_some());
    assert!(err(Field::Target, "debug").is_none());
}

#[test]
fn fields_are_written_to_the_manifest_and_read_back() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path());
    let mut doc = ManifestDoc::load(p.manifest_path()).unwrap();
    let all = [
        (Field::Title, "My Game"),
        (Field::Identifier, "com.studio.game"),
        (Field::Version, "2.1.0"),
        (Field::Build, "12"),
        (Field::Author, "Studio"),
        (Field::Copyright, "© 2026 Studio"),
        (Field::Description, "A game."),
        (Field::Category, "public.app-category.games"),
        (Field::MinMacos, "13.0"),
        (Field::Icon, "icon.png"),
        (Field::Out, "builds/mac"),
        (Field::Target, "debug"),
        (Field::Strip, "false"),
        (Field::Zip, "true"),
        (Field::Prune, "false"),
        (Field::AutoBump, "true"),
        (Field::Features("release".into()), "fast-audio, hdr"),
    ];
    for (f, t) in &all {
        apply(&mut doc, f, t).unwrap_or_else(|e| panic!("{f:?}: {e}"));
    }
    doc.save().unwrap();
    let p = Project::open(p.root()).unwrap();
    for (f, t) in &all {
        let got = read(&p, f);
        let want = if matches!(f, Field::Features(_)) {
            "fast-audio, hdr"
        } else {
            t
        };
        assert_eq!(&got, want, "{f:?}");
    }
    let e = &p.manifest().export;
    assert_eq!(
        (e.build, e.strip, e.zip, e.prune, e.auto_bump),
        (Some(12), Some(false), Some(true), Some(false), Some(true))
    );
    let release = prism_studio_core::export::profiles(p.manifest())
        .into_iter()
        .find(|b| b.name == "release")
        .unwrap();
    assert_eq!(release.features, ["fast-audio", "hdr"]);
    assert_eq!(release.cargo_profile, "release");
    // an empty text removes the key (and the profile's features)
    let mut doc = ManifestDoc::load(p.manifest_path()).unwrap();
    apply(&mut doc, &Field::Title, "").unwrap();
    apply(&mut doc, &Field::Features("release".into()), "").unwrap();
    doc.save().unwrap();
    let p = Project::open(p.root()).unwrap();
    assert_eq!(read(&p, &Field::Title), "");
    assert_eq!(read(&p, &Field::Features("release".into())), "");
}

#[test]
fn an_edit_is_one_project_step_and_a_bad_text_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path());
    let mut s = Session::open(p.root(), None).unwrap();
    assert_eq!(
        s.wait_library(Duration::from_secs(30)),
        LibraryStatus::Ready
    );
    let path = p.manifest_path();
    let before = fs::read_to_string(&path).unwrap();
    assert!(
        s.set_export_fields("Set the name", &[(Field::Title, "Mine".into())])
            .unwrap()
    );
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("title = \"Mine\"")
    );
    assert_eq!(s.project().manifest().export.title.as_deref(), Some("Mine"));
    // a bad text is refused and nothing changes
    let at = fs::read_to_string(&path).unwrap();
    let bad = s.set_export_fields(
        "x",
        &[
            (Field::Version, "2.0".into()),
            (Field::Identifier, "nodots".into()),
        ],
    );
    assert!(bad.unwrap_err().contains("Bundle id"));
    assert_eq!(fs::read_to_string(&path).unwrap(), at);
    // the same text again is no step
    assert!(
        !s.set_export_fields("Set the name", &[(Field::Title, "Mine".into())])
            .unwrap()
    );
    // two fields at once are one step
    s.set_export_fields(
        "Edit the version",
        &[(Field::Version, "3.0".into()), (Field::Build, "9".into())],
    )
    .unwrap();
    s.undo_assets().unwrap();
    let t = fs::read_to_string(&path).unwrap();
    assert!(
        t.contains("title = \"Mine\"") && !t.contains("3.0") && !t.contains("build"),
        "{t}"
    );
    assert_eq!(
        s.project().manifest().export.build,
        None,
        "the session follows the file"
    );
    s.undo_assets().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    s.redo_assets().unwrap();
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("title = \"Mine\"")
    );
}

#[test]
fn an_icns_is_made_from_a_png_and_previewed() {
    use prism_studio_core::export::fields::{generate_icns, icon_preview};
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path());
    let made = generate_icns(&p, "icon.png").unwrap();
    assert_eq!(made, "icon.icns");
    let bytes = fs::read(p.root().join(&made)).unwrap();
    assert_eq!(&bytes[..4], b"icns");
    assert!(generate_icns(&p, "x.icns").unwrap_err().contains("PNG"));
    assert!(
        generate_icns(&p, "wide.png")
            .unwrap_err()
            .contains("square")
    );
    // a PNG previews as itself, an icns as a picture of it
    assert_eq!(
        icon_preview(&p, "icon.png"),
        Some(p.root().join("icon.png"))
    );
    let pic = icon_preview(&p, &made).unwrap();
    assert!(image::image_dimensions(&pic).is_ok());
    assert_eq!(icon_preview(&p, "notes.txt"), None);
}
