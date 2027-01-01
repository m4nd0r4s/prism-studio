//! `scripts/host.goboi` is what the language server reads: it must match the crate. Run with
//! `UPDATE_GOBOI=1` to rewrite it.
use std::path::Path;

#[test]
fn host_goboi_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/host.goboi");
    let want = prism_sprites::interface();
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
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), bevy_gobo::GoboPlugin, prism_sprites::PrismPackagePlugin));
    // in a game these come from Bevy's image and sprite plugins
    app.init_asset::<Image>().init_asset::<TextureAtlasLayout>();
    app.update();
    let id = app.world().resource::<bevy_gobo::GoboRuntime>().component_id("Flipbook");
    assert!(id.is_some(), "Flipbook crosses into Gobo (its strings as `Str`)");
    assert!(app.world().resource::<AppTypeRegistry>().read().get(std::any::TypeId::of::<prism_sprites::Flipbook>()).is_some(), "Flipbook is reflected for scenes");
    for name in ["PixelCamera", "Pixelated", "Parallax"] {
        assert!(app.world().resource::<bevy_gobo::GoboRuntime>().component_id(name).is_some(), "{name}");
    }
}
