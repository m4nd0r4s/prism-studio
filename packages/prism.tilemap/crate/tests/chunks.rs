//! The plugin end to end: a palette file on disk, a map with two layers, the chunks that appear
//! and the rebuild when the cells change.

use std::path::Path;

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use prism_tilemap::{PrismPackagePlugin, TileChunk, TileLayer, TileMap};

fn app(dir: &Path) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: dir.to_string_lossy().into_owned(),
            ..default()
        },
    ))
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    .add_plugins(PrismPackagePlugin);
    app
}

fn chunks(app: &mut App, layer: Entity) -> Vec<(i32, i32, u16)> {
    let mut q = app.world_mut().query::<(&TileChunk, &ChildOf)>();
    let mut v: Vec<_> = q
        .iter(app.world())
        .filter(|(_, p)| p.parent() == layer)
        .map(|(c, _)| (c.chunk.0, c.chunk.1, c.tile))
        .collect();
    v.sort();
    v
}

fn run(app: &mut App, n: usize) {
    for _ in 0..n {
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_map_draws_its_layers_and_rebuilds_when_the_cells_change() {
    let dir = std::env::temp_dir().join(format!("prism_tilemap_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("d.tilepalette.ron"),
        "(name: \"D\", tiles: [\n(name: \"Floor\", size: (1.0, 0.2, 1.0)),\n(name: \"Wall\", size: (1.0, 2.0, 1.0)),\n])",
    )
    .unwrap();
    let mut app = app(&dir);
    let map = app
        .world_mut()
        .spawn(TileMap {
            palette: "d.tilepalette.ron".into(),
            ..default()
        })
        .id();
    let layer = app
        .world_mut()
        .spawn((
            TileLayer {
                cells: "0,0,0;1,0,0;0,1,1".into(),
            },
            ChildOf(map),
        ))
        .id();
    run(&mut app, 40);
    assert_eq!(chunks(&mut app, layer), vec![(0, 0, 0), (0, 0, 1)]);

    // A change to the cells replaces the chunks, not adds to them.
    app.world_mut().get_mut::<TileLayer>(layer).unwrap().cells = "40,0,1".into();
    run(&mut app, 4);
    assert_eq!(chunks(&mut app, layer), vec![(2, 0, 1)]);

    // Emptied: no chunks left.
    app.world_mut().get_mut::<TileLayer>(layer).unwrap().cells = String::new();
    run(&mut app, 4);
    assert!(chunks(&mut app, layer).is_empty());
    std::fs::remove_dir_all(&dir).ok();
}
