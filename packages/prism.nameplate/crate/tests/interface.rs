//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_nameplate::interface();
    if std::env::var_os("UPDATE_GOBOI").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(have, want, "scripts/host.goboi is stale: UPDATE_GOBOI=1 cargo test --test interface");
}

#[test]
fn the_plugin_registers_the_component_and_the_module() {
    use bevy::prelude::*;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy_gobo::GoboPlugin, prism_nameplate::PrismPackagePlugin));
    app.update();
    let id = app.world().resource::<bevy_gobo::GoboRuntime>().component_id("Nameplate");
    assert!(id.is_some(), "Nameplate is a component scripts can use");
}

#[test]
fn status_icons_keep_their_order_and_renew_in_place() {
    use bevy::prelude::*;
    let mut statuses = prism_nameplate::NameplateStatuses::default();
    statuses.set("a.png", 1.0, Vec3::ONE);
    statuses.set("b.png", 0.5, Vec3::ONE);
    statuses.set("a.png", 0.2, Vec3::ONE);
    assert_eq!(statuses.icons(), vec!["a.png", "b.png"]);
}

#[test]
fn a_plate_with_status_icons_runs_without_assets_loaded() {
    use bevy::prelude::*;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy_gobo::GoboPlugin, prism_nameplate::PrismPackagePlugin));
    let mut statuses = prism_nameplate::NameplateStatuses::default();
    statuses.set("a.png", 0.7, Vec3::ONE);
    app.world_mut().spawn((prism_nameplate::Nameplate::default(), statuses));
    app.update();
    app.update();
}
