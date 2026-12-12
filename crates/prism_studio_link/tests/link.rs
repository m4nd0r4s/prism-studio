//! The plugin in a real Bevy app (headless), spoken to over the real protocol.
//!
//! One test, because the environment and the log subscriber are process-wide.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use prism_slp::{Client, Next, WatchItem};
use prism_studio_link::{StudioLink, log_layer};
use serde_json::{Value, json};

static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Component, Reflect, Default)]
#[reflect(Component)]
struct Health {
    current: f32,
}

fn spawn(mut commands: Commands) {
    let root = commands
        .spawn((Name::new("World root"), Transform::default()))
        .id();
    commands.spawn((
        Name::new("Player"),
        Transform::from_xyz(1.0, 2.0, 3.0),
        Health { current: 80.0 },
        ChildOf(root),
    ));
    info!("the game says hello");
    warn!(target: "volley::logic", "low on fuel");
}

fn quit(mut exit: MessageWriter<AppExit>) {
    if STOP.load(Ordering::Relaxed) {
        exit.write(AppExit::Success);
    }
}

#[test]
fn the_plugin_serves_hello_logs_the_world_and_brp_behind_the_token() {
    let port = prism_slp::free_port();
    let token = prism_slp::new_token();
    // SAFETY: the only test of this binary, set before any thread of the app exists.
    unsafe {
        std::env::set_var(prism_slp::ENV_PORT, port.to_string());
        std::env::set_var(prism_slp::ENV_TOKEN, &token);
    }
    let game = std::thread::spawn(|| {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(8))),
            LogPlugin {
                custom_layer: log_layer,
                ..default()
            },
            StudioLink::default().prism_version("0.9"),
        ))
        .register_type::<Health>()
        .register_type::<Transform>()
        .add_systems(Startup, spawn)
        .add_systems(Update, quit);
        app.run()
    });
    let client = Client::new(port, token.clone());
    let t = Duration::from_secs(5);
    // hello answers as soon as the server is up
    let started = Instant::now();
    let hello = loop {
        match client.hello(t) {
            Ok(h) => break h,
            Err(e) => assert!(started.elapsed() < Duration::from_secs(30), "no hello: {e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(
        (hello.slp, hello.bevy.as_str(), hello.prism.as_deref()),
        (1, "0.20", Some("0.9"))
    );
    assert_eq!(hello.pid, std::process::id());
    assert!(hello.capabilities.iter().any(|c| c == "world"));

    // logs: structured, with the target and the place; profiler samples
    let mut w = client.watch("topics=log,profile").unwrap();
    let (mut said, mut warned, mut sample) = (None, None, None);
    let t0 = Instant::now();
    while (said.is_none() || warned.is_none() || sample.is_none())
        && t0.elapsed() < Duration::from_secs(20)
    {
        match w.read_next().unwrap() {
            Next::Item(WatchItem::Log(_, e)) if e.message == "the game says hello" => {
                said = Some(e)
            }
            Next::Item(WatchItem::Log(_, e)) if e.message == "low on fuel" => warned = Some(e),
            Next::Item(WatchItem::Profile(s)) => sample = Some(s),
            Next::Closed => panic!("closed"),
            _ => {}
        }
    }
    let said = said.expect("the info event");
    assert_eq!(said.level, prism_slp::Level::Info);
    assert!(
        said.file.as_deref().is_some_and(|f| f.ends_with("link.rs")),
        "{:?}",
        said.file
    );
    assert!(said.line.is_some());
    let warned = warned.expect("the warn event");
    assert_eq!(
        (warned.level, warned.target.as_str()),
        (prism_slp::Level::Warn, "volley::logic")
    );
    let sample = sample.expect("a profiler sample");
    assert!(
        sample.fps > 0.0 && sample.mean_ms > 0.0 && sample.entities >= 2,
        "{sample:?}"
    );

    // the world, read on the main thread
    let snap = client
        .call("prism.world.snapshot", json!({"limit": 100}), t)
        .unwrap();
    let snap = prism_slp::WorldSnapshot::from_json(&snap).unwrap();
    let player = snap
        .rows
        .iter()
        .find(|r| r.name.as_deref() == Some("Player"))
        .expect("Player in the snapshot");
    let root = snap
        .rows
        .iter()
        .find(|r| r.name.as_deref() == Some("World root"))
        .unwrap();
    assert_eq!(player.parent, Some(root.id));
    assert!(
        player.components.iter().any(|c| c == "Health"),
        "{:?}",
        player.components
    );
    let values = client
        .call("prism.world.entity", json!({"id": player.id}), t)
        .unwrap();
    let values = prism_slp::EntityValues::from_json(&values).unwrap();
    let transform = values
        .components
        .iter()
        .find(|c| c.name == "Transform")
        .expect("Transform");
    assert_eq!(
        transform.value.as_ref().unwrap()["translation"],
        json!([1.0, 2.0, 3.0])
    );
    let health = values
        .components
        .iter()
        .find(|c| c.name == "Health")
        .unwrap();
    assert_eq!(health.value.as_ref().unwrap()["current"], json!(80.0));
    // an entity that is not there is an error, not a hang
    assert!(
        client
            .call("prism.world.entity", json!({"id": 123456789u64}), t)
            .is_err()
    );

    // BRP goes through the same door, behind the token
    let components = client
        .call("world.list_components", Value::Null, t)
        .unwrap();
    assert!(components.as_array().is_some_and(|c| !c.is_empty()));
    assert!(
        Client::new(port, "wrong")
            .call("world.list_components", Value::Null, t)
            .is_err()
    );

    STOP.store(true, Ordering::Relaxed);
    game.join().unwrap();
}
