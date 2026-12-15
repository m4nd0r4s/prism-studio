//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_physics_rapier::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        have, want,
        "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface"
    );
}

#[test]
fn the_plugin_registers_the_module_the_types_and_the_layer_enum() {
    use bevy::prelude::*;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        bevy_gobo::GoboPlugin,
        prism_physics_rapier::PrismPackagePlugin,
    ));
    app.update();
    let text = app.world().resource::<bevy_gobo::GoboRuntime>().interface();
    for needle in [
        "struct Hit",
        "struct Filter",
        "enum Layer",
        "struct EnterSensor",
    ] {
        assert!(
            text.contains(needle),
            "the interface has `{needle}`:\n{text}"
        );
    }
}

#[test]
fn every_function_has_documentation_for_hover() {
    let text = prism_physics_rapier::interface();
    // a `///` line comes before each `fn` of the module section
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if l.trim_start().starts_with("fn ") {
            assert!(
                i > 0 && lines[i - 1].trim_start().starts_with("///"),
                "`{l}` has no doc comment"
            );
        }
    }
}
