//! The export pipeline (S14) against small projects written to a temp dir: pruning, the bundle's
//! layout, Info.plist, scripts without the editor's files, blocked exports, and the Studio's link
//! stripped from a game that makes it a default feature. No Bevy: the "game" is a
//! dependency-free crate (or the fixture binary the Play tests use).
#![cfg(target_os = "macos")]

use std::fs;
use std::path::{Path, PathBuf};

use prism_studio_core::Project;
use prism_studio_core::export::{self, ExportOptions, ExportOutcome, ExportState, Stage};
use prism_studio_core::scaffold::{NewProject, create_project};

const FIXTURE_BIN: &str = env!("CARGO_BIN_EXE_slp_fixture_game");

/// A project with a main scene, a used and an unused sound, scripts and an icon.
fn project(dir: &Path) -> Project {
    let root = dir.join("demo");
    create_project(&root, &NewProject::new("demo").with_main_scene()).unwrap();
    let write = |rel: &str, bytes: &[u8]| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    write("assets/audio/shot.wav", &[1; 100]);
    write("assets/audio/unused.wav", &[2; 5000]);
    write("assets/textures/dlc/bonus.png", &[3; 700]);
    write("assets/fonts/ui.ttf", &[4; 300]);
    write("scripts/game.gobo", b"// game\n");
    write("scripts/host.goboi", b"// interface for the editor\n");
    write("scripts/.DS_Store", b"x");
    write(
        "src/main.rs",
        b"fn main() { let _ = (\"audio/shot.wav\", concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/x\"), std::env::current_exe()); }\n",
    );
    image::RgbaImage::new(64, 64)
        .save(root.join("icon.png"))
        .unwrap();
    let mut project = Project::open(&root).unwrap();
    project
        .manifest_doc_mut()
        .set(&["scripts", "root"], "scripts")
        .unwrap();
    project
        .manifest_doc_mut()
        .set(
            &["export", "include"],
            toml_edit::Array::from_iter(["textures/dlc/**"]),
        )
        .unwrap();
    project
        .manifest_doc_mut()
        .set(&["export", "version"], "1.2.3")
        .unwrap();
    project
        .manifest_doc_mut()
        .set(&["export", "build"], 41_i64)
        .unwrap();
    project
        .manifest_doc_mut()
        .set(&["export", "title"], "Demo Game")
        .unwrap();
    project.save_manifest().unwrap();
    Project::open(&root).unwrap()
}

fn run(project: &Project, o: ExportOptions) -> ExportState {
    export::start(project.clone(), o).wait()
}

fn prebuilt(out: &Path) -> ExportOptions {
    let mut o = ExportOptions::new("release");
    o.out = Some(out.to_path_buf());
    o.prebuilt = Some(PathBuf::from(FIXTURE_BIN));
    o
}

#[test]
fn exports_a_pruned_bundle_with_the_plist_scripts_and_report() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    let out = d.path().join("out");
    let mut o = prebuilt(&out);
    o.zip = true;
    o.build = Some(42);
    let state = run(&project, o);
    let output = state.output().unwrap_or_else(|| {
        panic!(
            "{:?}\n{:#?}",
            state.outcome,
            state.log.iter().map(|l| &l.text).collect::<Vec<_>>()
        )
    });
    let app = &output.app;
    assert_eq!(app.file_name().unwrap(), "Demo Game.app");
    let res = app.join("Contents/Resources");
    // kept: the main scene, the sound the code names, the included glob; dropped: the rest
    assert!(res.join("assets/scenes/levels/main.scene.ron").is_file());
    assert!(res.join("assets/audio/shot.wav").is_file());
    assert!(res.join("assets/textures/dlc/bonus.png").is_file());
    // a file the Studio gives no kind to is not judged by references: it ships
    assert!(res.join("assets/fonts/ui.ttf").is_file());
    assert!(!res.join("assets/audio/unused.wav").exists());
    assert!(!res.join("assets/catalog.ron").exists());
    let dropped: Vec<_> = output
        .report
        .dropped
        .iter()
        .map(|i| i.path.as_str())
        .collect();
    assert!(dropped.contains(&"audio/unused.wav"), "{dropped:?}");
    // scripts ship as source, without the editor's files
    assert!(res.join("scripts/game.gobo").is_file());
    assert!(!res.join("scripts/host.goboi").exists());
    assert!(!res.join("scripts/.DS_Store").exists());
    // the plist, the icon, the binary
    let plist = fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
    assert!(plist.contains("<string>1.2.3</string>"));
    assert!(plist.contains("<key>CFBundleVersion</key>\n\t<string>42</string>"));
    assert!(plist.contains("CFBundleIconFile"));
    assert!(res.join("AppIcon.icns").is_file());
    assert!(app.join("Contents/MacOS/demo").is_file());
    // the zip and the report
    assert!(output.zip.as_ref().unwrap().is_file());
    let json = fs::read_to_string(&output.report_json).unwrap();
    assert!(json.contains("\"studio_free\": true"));
    assert!(output.report.render().contains("dropped 1 files"));
    assert_eq!(output.build, 42);
    // stages ran in order
    let stages: Vec<Stage> = state.done.iter().map(|(s, _)| *s).collect();
    assert_eq!(stages, Stage::ALL);
    // a second export replaces the bundle and leaves no partial one
    let state = run(&project, prebuilt(&out));
    assert!(state.succeeded());
    let leftovers: Vec<_> = fs::read_dir(&out)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains("partial"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn without_pruning_everything_but_the_catalog_ships() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    let mut o = prebuilt(&d.path().join("out"));
    o.prune = false;
    let state = run(&project, o);
    let app = &state.output().unwrap().app;
    assert!(
        app.join("Contents/Resources/assets/audio/unused.wav")
            .is_file()
    );
    assert!(!app.join("Contents/Resources/assets/catalog.ron").exists());
}

#[test]
fn a_dry_run_reports_the_plan_and_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    let out = d.path().join("out");
    let mut o = prebuilt(&out);
    o.dry_run = true;
    let state = run(&project, o);
    let Some(ExportOutcome::Planned(report)) = &state.outcome else {
        panic!("{:?}", state.outcome)
    };
    assert_eq!(report.dropped.len(), 1);
    assert!(!out.exists());
    // the unreferenced asset is a warning, not an error
    let codes: Vec<_> = state.problems.iter().map(|p| p.code.as_str()).collect();
    assert!(codes.contains(&"export/unreferenced"), "{codes:?}");
}

#[test]
fn errors_of_the_check_block_the_export() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    // a scene that names a file that is not there
    fs::write(
        project.root().join("assets/materials.mat.ron"),
        "(parent: \"gone.mat.ron\")",
    )
    .unwrap();
    let out = d.path().join("out");
    let state = run(&project, prebuilt(&out));
    assert_eq!(
        state.outcome,
        Some(ExportOutcome::Blocked),
        "{:?}",
        state.problems
    );
    assert!(state.problems.iter().any(|p| p.code == "refs/dangling"));
    assert!(!out.exists(), "nothing is written when blocked");
}

#[test]
fn the_studio_feature_in_a_profile_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    let mut project = project(d.path());
    project
        .manifest_doc_mut()
        .set(
            &["targets", "shipping", "features"],
            toml_edit::Array::from_iter(["studio"]),
        )
        .unwrap();
    project.save_manifest().unwrap();
    let project = Project::open(project.root()).unwrap();
    let state = run(&project, {
        let mut o = prebuilt(&d.path().join("out"));
        o.target = "shipping".into();
        o
    });
    assert_eq!(state.outcome, Some(ExportOutcome::Blocked));
    assert!(
        state
            .problems
            .iter()
            .any(|p| p.code == "export/studio-feature")
    );
}

#[test]
fn an_unknown_profile_and_another_platform_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    let mut o = prebuilt(&d.path().join("out"));
    o.target = "nope".into();
    let state = run(&project, o);
    assert_eq!(state.outcome, Some(ExportOutcome::Blocked));
    assert!(
        state
            .problems
            .iter()
            .any(|p| p.code == "export/unknown-target")
    );
    // another platform with no binary to package: Cargo does not cross-compile here
    let mut o = ExportOptions::new("release");
    o.out = Some(d.path().join("out"));
    o.platform = Some("windows-x86_64".into());
    let state = run(&project, o);
    let Some(ExportOutcome::Failed(why)) = &state.outcome else {
        panic!("{:?}", state.outcome)
    };
    assert!(
        why.contains("not supported yet") && why.contains("cargo-xwin"),
        "{why}"
    );
    let mut o = prebuilt(&d.path().join("out"));
    o.platform = Some("plan9-mips".into());
    let state = run(&project, o);
    assert!(
        matches!(&state.outcome, Some(ExportOutcome::Failed(w)) if w.contains("unknown platform"))
    );
}

#[test]
fn a_windows_and_a_linux_folder_are_packaged_from_a_binary_built_elsewhere() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    for (platform, exe, ext, has_icon) in [
        ("windows-x86_64", "demo.exe", "zip", "Demo Game.ico"),
        ("linux-x86_64", "demo", "tar.gz", "Demo Game.png"),
    ] {
        let out = d.path().join(format!("out-{platform}"));
        let mut o = prebuilt(&out);
        o.platform = Some(platform.into());
        o.zip = true;
        o.build = Some(7);
        let state = run(&project, o);
        let output = state.output().unwrap_or_else(|| {
            panic!(
                "{platform}: {:?}\n{:#?}",
                state.outcome,
                state.log.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
        let dir = &output.app;
        assert_eq!(
            dir.file_name().unwrap(),
            "Demo Game",
            "a folder, not an .app"
        );
        assert_eq!(output.binary, dir.join(exe));
        assert!(output.binary.is_file());
        // assets/ and scripts/ sit beside the executable, as the game looks for them
        assert!(dir.join("assets/audio/shot.wav").is_file());
        assert!(!dir.join("assets/audio/unused.wav").exists());
        assert!(dir.join("scripts/game.gobo").is_file());
        assert!(!dir.join("scripts/host.goboi").exists());
        assert!(dir.join("prism-export.json").is_file());
        assert!(!dir.join("Contents").exists() && !dir.join("Info.plist").exists());
        assert!(dir.join(has_icon).is_file(), "{has_icon}");
        assert_eq!(output.report.platform, platform);
        let zip = output.zip.as_ref().expect("an archive");
        let name = zip.file_name().unwrap().to_string_lossy();
        assert!(name.ends_with(&format!("-7-{platform}.{ext}")), "{name}");
        assert!(zip.is_file());
    }
}

#[test]
fn a_binary_that_carries_the_studio_link_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    let mut bytes = fs::read(FIXTURE_BIN).unwrap();
    bytes.extend_from_slice(b"\0prism_studio_link::StudioLink\0");
    let fake = d.path().join("linked");
    fs::write(&fake, bytes).unwrap();
    let mut o = prebuilt(&d.path().join("out"));
    o.prebuilt = Some(fake);
    let state = run(&project, o);
    let Some(ExportOutcome::Failed(why)) = &state.outcome else {
        panic!("{:?}", state.outcome)
    };
    assert!(why.contains("Studio's link"), "{why}");
    assert!(!d.path().join("out/Demo Game.app").exists());
}

/// The game makes `studio` a default feature; the export builds without it. This one runs Cargo.
#[test]
fn a_default_studio_feature_is_stripped_from_the_build() {
    let d = tempfile::tempdir().unwrap();
    let project = project(d.path());
    let root = project.root();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.3.0\"\nedition = \"2021\"\n\n[features]\ndefault = [\"studio\", \"extra\"]\nstudio = []\nextra = []\n",
    )
    .unwrap();
    // a literal only the `studio` feature compiles in; `extra` prints something else
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    #[cfg(feature = \"studio\")]\n    println!(\"{}\", [\"prism_studio\", \"_link\"].concat());\n    #[cfg(feature = \"studio\")]\n    println!(\"prism_studio_link\");\n    #[cfg(feature = \"extra\")]\n    println!(\"extra\");\n    let _ = std::env::current_exe();\n}\n",
    )
    .unwrap();
    let mut o = ExportOptions::new("release");
    o.out = Some(d.path().join("out"));
    o.target_dir = Some(d.path().join("target"));
    o.version = Some("9.9.9".into());
    let state = run(&Project::open(root).unwrap(), o);
    let output = state.output().unwrap_or_else(|| {
        panic!(
            "{:?}\n{:?}",
            state.outcome,
            state.log.iter().map(|l| &l.text).collect::<Vec<_>>()
        )
    });
    assert!(output.report.studio_free);
    assert_eq!(output.version, "9.9.9");
    let args: Vec<_> = state.build.command_line.clone();
    assert!(
        args.iter().any(|a| a == "--no-default-features"),
        "{args:?}"
    );
    assert!(args.iter().any(|a| a == "extra"), "{args:?}");
    let run = std::process::Command::new(&output.binary).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "extra");
}

#[test]
fn metadata_strip_and_the_builds_list() {
    let d = tempfile::tempdir().unwrap();
    let mut project = project(d.path());
    for (k, v) in [
        ("author", "Half & Co"),
        ("description", "A small game."),
        ("min_macos", "13.1"),
    ] {
        project.manifest_doc_mut().set(&["export", k], v).unwrap();
    }
    project.save_manifest().unwrap();
    let project = Project::open(project.root()).unwrap();
    let out = d.path().join("out");
    // stripped (the default): the bundled binary is smaller than the one Cargo built
    let state = run(&project, prebuilt(&out));
    let o = state.output().unwrap();
    assert!(
        o.report.stripped,
        "{:?}",
        state.log.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    assert!(
        o.report.binary_bytes < o.report.binary_bytes_built,
        "{:?}",
        o.report
    );
    assert_eq!(
        o.report.binary_bytes,
        fs::metadata(&o.binary).unwrap().len()
    );
    assert!(o.report.render().contains("stripped from"));
    let plist = fs::read_to_string(o.app.join("Contents/Info.plist")).unwrap();
    assert!(plist.contains("<key>LSMinimumSystemVersion</key>\n\t<string>13.1</string>"));
    assert!(plist.contains("NSHumanReadableDescription"));
    // no copyright of its own: the author makes the line
    assert!(
        plist.contains("<string>© Half &amp; Co</string>"),
        "{plist}"
    );
    let meta = fs::read_to_string(o.app.join("Contents/Resources/prism-export.json")).unwrap();
    assert!(meta.contains("\"author\": \"Half & Co\""), "{meta}");
    // not stripped on request
    let mut keep = prebuilt(&out);
    keep.strip = Some(false);
    let state = run(&project, keep);
    let o2 = state.output().unwrap();
    assert!(!o2.report.stripped);
    assert_eq!(o2.report.binary_bytes_built, o.report.binary_bytes_built);
    assert!(o2.report.binary_bytes >= o2.report.binary_bytes_built);
    // `[export] strip = false` is the same
    let mut p2 = project.clone();
    p2.manifest_doc_mut()
        .set(&["export", "strip"], false)
        .unwrap();
    p2.save_manifest().unwrap();
    let state = run(&Project::open(p2.root()).unwrap(), prebuilt(&out));
    assert!(!state.output().unwrap().report.stripped);
    // the builds list: one line per export, the same build replaced
    let builds = export::builds::list(&out);
    assert_eq!(builds.len(), 1, "{builds:?}");
    assert_eq!(builds[0].record.version, "1.2.3");
    assert!(builds[0].app_exists);
    // another output folder from the manifest
    let mut p3 = project.clone();
    p3.manifest_doc_mut()
        .set(&["export", "out"], "builds/mac")
        .unwrap();
    p3.save_manifest().unwrap();
    let p3 = Project::open(p3.root()).unwrap();
    assert_eq!(
        export::default_out(&p3, "release"),
        p3.root().join("builds/mac")
    );
}
