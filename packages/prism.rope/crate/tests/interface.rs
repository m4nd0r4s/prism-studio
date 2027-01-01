//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_rope::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

#[test]
fn a_rope_finds_its_ends_by_name() {
    use bevy::prelude::*;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy_gobo::GoboPlugin, prism_rope::PrismPackagePlugin));
    let (a, b) = (app.world_mut().spawn(Name::new("Cleat")).id(), app.world_mut().spawn(Name::new("Ring")).id());
    let rope = app.world_mut().spawn(prism_rope::Rope { from: "Cleat".into(), to: "Ring".into(), ..default() }).id();
    app.update();
    assert_eq!(app.world().get::<prism_rope::Ends>(rope).unwrap().0, Some((a, b)));
}
