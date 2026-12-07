//! Spike (f): what Bevy 0.20.1's BSN gives an editor. Run: `cargo run -p spike_f_bsn --release`.
//!
//! Findings printed here (the rest are read from the sources, see docs/spikes.md):
//! 1. `bsn!` builds a `Scene`, an opaque trait object; spawning works.
//! 2. A resolved scene is a list of `ErasedTemplate`s: Debug shows only their `TypeId`s; the values
//!    are readable only by downcasting to a type you already know.
//! 3. A partial patch (`Health { current: 80.0 }`) is merged into a template at resolve time: the
//!    "which fields did this scene set" information is gone.
//! 4. There is no `.bsn` loader: loading a path with that extension fails.
use std::any::{Any, TypeId};

use bevy::prelude::*;
use bevy::scene::{ScenePatch, ScenePlugin};

#[derive(Component, Default, Clone, Debug, PartialEq)]
struct Health {
    current: f32,
    max: f32,
}

#[derive(Component, Default, Clone, Debug)]
struct Faction(u8);

fn main() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), ScenePlugin));
    app.finish();
    app.cleanup();
    let server = app.world().resource::<AssetServer>().clone();

    // (1) + (2) + (3)
    let scene = bsn! {
        #Hero
        Health { current: 80.0 }
        Faction(2)
        Children [ ( #Sword Faction(9) ) ]
    };
    let mut patch = ScenePatch::load(&server, scene);
    let patches = app.world().resource::<Assets<ScenePatch>>();
    patch.resolve(&server, patches).expect("resolves (no dependencies)");
    let resolved = patch.resolved.as_ref().expect("resolved root");
    println!("SPIKE_F Debug of the resolved scene: {:?}", resolved.scene);
    let t = resolved.scene.get_direct_erased_template(TypeId::of::<<Health as bevy::ecs::template::FromTemplate>::Template>());
    println!("SPIKE_F template for Health present: {}", t.is_some());
    if let Some(t) = t {
        let any: &dyn Any = t;
        match any.downcast_ref::<Health>() {
            Some(h) => println!("SPIKE_F downcast to the known type: {h:?} (max = 0.0 is the type default: was `max` set by the scene? the value cannot tell)"),
            None => println!("SPIKE_F downcast failed (the template is not Health itself)"),
        }
    }
    // spawn it
    let e = patch.spawn(app.world_mut()).expect("spawns").id();
    println!("SPIKE_F spawned entity has Health {:?}, Name {:?}", app.world().get::<Health>(e), app.world().get::<Name>(e));

    // (4) a `.bsn` path
    let h: Handle<ScenePatch> = server.load("scenes/level.bsn");
    for _ in 0..30 {
        app.update();
    }
    println!("SPIKE_F load(\"scenes/level.bsn\") -> {:?}", server.load_state(&h));
}
