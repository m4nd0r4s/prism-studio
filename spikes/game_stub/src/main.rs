//! The stub game: windowless by default (`STUDIO_STUB_WINDOW=1` opens one), serves BRP on
//! `127.0.0.1:$PRISM_LINK_PORT` (default 15702) and answers `prism.hello`.
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::remote::http::{RemoteHttpPlugin, DEFAULT_ADDR};
use bevy::remote::{BrpResult, RemotePlugin};
use serde_json::json;
use spike_game_stub::*;

fn main() -> AppExit {
    let port: u16 = std::env::var("PRISM_LINK_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(15702);
    let mut app = App::new();
    if std::env::var("STUDIO_STUB_WINDOW").is_ok() {
        app.add_plugins((DefaultPlugins, bevy_prism::prelude::PrismPlugins));
    } else {
        app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(16))))
            .add_plugins((AssetPlugin::default(), bevy::mesh::MeshPlugin));
        app.init_asset::<Mesh>();
    }
    app.add_plugins((
        StubTypesPlugin,
        RemotePlugin::default().with_method_main("prism.hello", hello),
        RemoteHttpPlugin::default().with_address(DEFAULT_ADDR).with_port(port),
    ))
    .add_systems(Startup, spawn);
    let started = std::time::Instant::now();
    app.insert_resource(Started(started));
    if let Some(secs) = std::env::var("STUDIO_EXIT_AFTER_SECS").ok().and_then(|s| s.parse::<f32>().ok()) {
        app.add_systems(Update, move |t: Res<Started>, mut exit: MessageWriter<AppExit>| {
            if t.0.elapsed().as_secs_f32() > secs {
                exit.write(AppExit::Success);
            }
        });
    }
    // `PRISM_DUMP_SCHEMA=<file>`: what `cargo prism schema` would be: finish the plugins (no window
    // is created: that is the runner's job), write the registry as BRP's `registry.schema` and exit.
    if let Some(path) = std::env::var_os("PRISM_DUMP_SCHEMA") {
        use bevy::app::PluginsState;
        while app.plugins_state() == PluginsState::Adding {
            bevy::tasks::tick_global_task_pools_on_main_thread();
        }
        app.finish();
        app.cleanup();
        let t = std::time::Instant::now();
        let schema = spike_game_stub::dump_schema(app.world_mut());
        std::fs::write(&path, serde_json::to_string_pretty(&schema).unwrap()).unwrap();
        eprintln!("SCHEMA_DUMP types={} ms={:.1}", schema.as_object().map_or(0, |o| o.len()), t.elapsed().as_secs_f32() * 1000.0);
        return AppExit::Success;
    }
    app.run()
}

#[derive(Resource)]
struct Started(std::time::Instant);

fn spawn(mut commands: Commands) {
    commands.spawn((Name::new("hero"), Health { current: 80.0, max: 100.0 }, Faction::Player, Tagged::<f32> { value: 1.5 }));
    commands.spawn((
        Name::new("chest"),
        Chest::default(),
        Faction::Neutral("loot".into()),
        NotReflected(7),
        Forgotten { v: 3 },
    ));
    commands.spawn((Name::new("orc"), Health { current: 30.0, max: 30.0 }, Faction::Enemy { radius: 6.0 }));
}

/// `prism.hello`: the handshake the Studio sends first. A real one reads Prism's version,
/// the schema hash and the capability list from resources.
fn hello(_: In<Option<serde_json::Value>>, world: &mut World) -> BrpResult {
    let started = world.resource::<Started>().0.elapsed().as_secs_f32();
    Ok(json!({
        "protocol": "slp/1",
        "bevy": "0.20.1",
        "prism": env!("CARGO_PKG_VERSION"),
        "project": std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default(),
        "pid": std::process::id(),
        "schema_hash": "stub",
        "capabilities": ["brp", "prism.hello"],
        "uptime_s": started,
    }))
}
