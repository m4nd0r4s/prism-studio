//! `StudioLink`: the plugin that lets Prism Studio play this game (proposal §2.3, session S7).
//!
//! A game adds it **behind a cargo feature**, so a normal `cargo run` and a shipped build do not
//! have it:
//!
//! ```toml
//! # Cargo.toml
//! [features]
//! studio = ["dep:prism_studio_link"]
//! [dependencies]
//! prism_studio_link = { path = "…/prism-studio/crates/prism_studio_link", optional = true }
//! ```
//!
//! ```ignore
//! let mut app = App::new();
//! app.add_plugins(DefaultPlugins.set(LogPlugin {
//!     // the structured log stream (level, target, file and line, a script's place)
//!     #[cfg(feature = "studio")]
//!     custom_layer: prism_studio_link::log_layer,
//!     ..default()
//! }));
//! #[cfg(feature = "studio")]
//! app.add_plugins(prism_studio_link::StudioLink::default());
//! ```
//!
//! **Nothing happens unless the Studio launched the game**: with no `PRISM_LINK_PORT` in the
//! environment the plugin adds nothing at all. When it did, the plugin
//!
//! * serves SLP on that port with the session token ([`prism_slp`]): `prism.hello` at once (the
//!   server runs on its own threads, so it answers while the game still loads), the event stream
//!   (logs, profiler samples, asset reloads) and BRP behind the token;
//! * answers `prism.world.snapshot` and `prism.world.entity` on the main thread, in the `Last`
//!   schedule;
//! * samples the frame time (only while a Studio watches);
//! * reports the second and later loads of a file of the watched asset types (`Image`, `Mesh` and `Shader`,
//!   plus [`StudioLinkExt::studio_watch_asset`] for the game's own) as hot-reload confirmations;
//! * ends the process when the Studio is gone;
//! * with `PRISM_DUMP_SCHEMA=<file>`: writes the type registry as BRP's `registry.schema`, and beside it
//!   the game's component types as Details reads them (`prism_scene::game_types`), and
//!   exits instead of running (the Studio's schema tool is a mode of the game binary).

mod embed;
mod headless;
mod stream;

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use bevy::ecs::component::ComponentId;
use bevy::ecs::system::If;
use bevy::log::BoxedLayer;
use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::{Event, Level as TLevel, Subscriber};
use bevy::log::tracing_subscriber::Layer;
use bevy::log::tracing_subscriber::layer::Context;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::reflect::serde::TypedReflectSerializer;
use bevy::remote::RemotePlugin;
use bevy::remote::http::{DEFAULT_ADDR, RemoteHttpPlugin};
use prism_slp::{
    AssetReloaded, ComponentValue, EntityRow, EntityValues, Hello, Level, LinkEnv, LogEvent,
    Origin, RpcError, Sample, WorldSnapshot, hub, unix_ms,
};
use serde_json::Value;

pub use prism_profiler as profiler;

/// The Bevy minor this build of the plugin targets (the Studio reads it from `prism.hello`).
pub const BEVY_MINOR: &str = "0.20";

/// The plugin. See the crate's docs.
#[derive(Default)]
pub struct StudioLink {
    prism: Option<String>,
}

impl StudioLink {
    /// Tells the Studio which Prism minor the game was built with.
    pub fn prism_version(mut self, v: impl Into<String>) -> Self {
        self.prism = Some(v.into());
        self
    }
}

type Request = (String, Value, Sender<Result<Value, RpcError>>);

#[derive(Resource)]
struct Inbox(Mutex<Receiver<Request>>);

#[derive(Resource)]
#[allow(dead_code)] // held so the server lives as long as the app
struct LinkServer(prism_slp::Server);

#[derive(Resource, Default)]
struct Frames {
    ms: std::collections::VecDeque<f32>,
    count: u64,
    last_sample: Option<Instant>,
}

/// `PRISM_FPS_LOG=1`: once a second the game prints its own frame rate and frame time to stderr
/// (`[fps] game 60.0 fps, frame p50 16.7 p95 17.1 max 18.0 ms`), with or without the Studio: the
/// same number in a standalone run and in Play, for comparing them (I9).
#[derive(Resource, Default)]
struct FpsLog {
    ms: Vec<f32>,
    since: Option<Instant>,
}

/// The longest the Studio's requests held the main thread this second, microseconds (what a
/// `prism.world.watch` costs the game: `PRISM_FPS_LOG` prints it).
static REQUEST_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static REQUEST_TOTAL_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn fps_log(time: Res<Time<Real>>, mut log: ResMut<FpsLog>) {
    log.ms.push(time.delta_secs() * 1000.0);
    let since = *log.since.get_or_insert_with(Instant::now);
    if since.elapsed() < Duration::from_secs(1) {
        return;
    }
    let secs = since.elapsed().as_secs_f32();
    let mut v = std::mem::take(&mut log.ms);
    log.since = Some(Instant::now());
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() {
        return;
    }
    let at = |p: f32| v[((v.len() as f32 * p) as usize).min(v.len() - 1)];
    use std::sync::atomic::Ordering::Relaxed;
    eprintln!(
        "[fps] game {:.1} fps, frame p50 {:.1} p95 {:.1} max {:.1} ms; Studio requests: longest {:.2} ms, {:.1} ms a second",
        v.len() as f32 / secs,
        at(0.5),
        at(0.95),
        v.last().copied().unwrap_or(0.0),
        REQUEST_US.swap(0, Relaxed) as f32 / 1000.0,
        REQUEST_TOTAL_US.swap(0, Relaxed) as f32 / 1000.0 / secs,
    );
}

impl Plugin for StudioLink {
    fn build(&self, app: &mut App) {
        if std::env::var_os("PRISM_FPS_LOG").is_some_and(|v| v != "0") {
            app.init_resource::<FpsLog>().add_systems(Last, fps_log);
        }
        if let Some(path) = std::env::var_os(prism_slp::ENV_DUMP_SCHEMA) {
            // the registry export reads the plugin's schema metadata: it is part of the dump
            if !app.is_plugin_added::<RemotePlugin>() {
                app.add_plugins(RemotePlugin::default());
            }
            app.set_runner(move |app| dump_schema_and_exit(app, path.into()));
            return;
        }
        let Some(_env) = LinkEnv::from_env() else {
            return; // not launched by the Studio: nothing is added, nothing is paid
        };
        let brp_port = prism_slp::free_port();
        app.add_plugins((
            RemotePlugin::default(),
            RemoteHttpPlugin::default()
                .with_address(DEFAULT_ADDR)
                .with_port(brp_port),
        ));
        let (tx, rx) = mpsc::channel::<Request>();
        let handler: prism_slp::Handler =
            std::sync::Arc::new(move |method, params| match method {
                "prism.world.snapshot"
                | "prism.world.entity"
                | "prism.world.watch"
                | "prism.world.entity.watch"
                | "prism.play.control"
                | "prism.profile.config"
                | "prism.profile.poll"
                | "prism.frame.subscribe"
                | "prism.frame.unsubscribe" => {
                    let (reply, wait) = mpsc::channel();
                    tx.send((method.to_string(), params.clone(), reply)).ok()?;
                    Some(wait.recv_timeout(Duration::from_secs(2)).unwrap_or_else(|_| {
                    Err(RpcError::new(
                        -32002,
                        "the game did not answer in time (is it paused or still loading?)",
                    ))
                }))
                }
                "prism.input" => Some(embed::push_input(params)),
                _ => None,
            });
        let hello = Hello {
            slp: prism_slp::PROTOCOL,
            game: std::env::current_exe()
                .ok()
                .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "game".into()),
            pid: std::process::id(),
            bevy: BEVY_MINOR.into(),
            prism: self.prism.clone(),
            project_path: std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            capabilities: [
                "logs",
                "profile",
                "world",
                "world.watch",
                "assets",
                "brp",
                "play.control",
                "profile.detail",
                "frame.stream",
                "input",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            schema_hash: None,
            started_ms: unix_ms(),
        };
        if let Some(server) = prism_slp::start_from_env(hello, handler, Some(brp_port)) {
            app.insert_resource(LinkServer(server))
                .insert_resource(Inbox(Mutex::new(rx)))
                .init_resource::<Frames>()
                .init_resource::<Mirror>()
                .init_resource::<Stepping>()
                .init_resource::<embed::Embed>()
                .add_plugins(profiler::ProfilerPlugin)
                .add_systems(First, embed::apply_input)
                .add_systems(
                    Last,
                    (finish_step, serve_requests, embed::capture, sample_frames).chain(),
                );
            // `PRISM_EMBED=1` (the Studio's Play): the game has no OS window (see `headless`)
            if std::env::var_os("PRISM_EMBED").is_some_and(|v| v != "0") {
                headless::install(app);
            }
            // so BRP can read what input the game holds (the registry has only the gamepad's)
            app.register_type::<ButtonInput<KeyCode>>()
                .register_type::<ButtonInput<MouseButton>>();
            app.studio_watch_asset::<Image>()
                .studio_watch_asset::<Mesh>()
                .studio_watch_asset::<Shader>();
        }
    }
}

/// Reports reloads of asset type `A` to the Studio.
pub trait StudioLinkExt {
    /// A file of `A` that is loaded again becomes a hot-reload confirmation (`prism.asset` event).
    fn studio_watch_asset<A: Asset>(&mut self) -> &mut Self;
}

impl StudioLinkExt for App {
    fn studio_watch_asset<A: Asset>(&mut self) -> &mut Self {
        if hub().enabled() {
            self.add_systems(Last, report_reloads::<A>);
        }
        self
    }
}

/// Which file-backed assets of a type have been loaded once, so that only a second load counts.
///
/// `AssetEvent::Modified` is not it: the event also comes when the game or a plugin touches an asset after
/// its first load (opening a big project told of thousands of "reloads").
struct Loaded<A: Asset>(HashSet<AssetId<A>>);

impl<A: Asset> Default for Loaded<A> {
    fn default() -> Self {
        Self(HashSet::default())
    }
}

impl<A: Asset> Loaded<A> {
    /// The asset `e` says was loaded again, if it does.
    fn reloaded(&mut self, e: &AssetEvent<A>) -> Option<AssetId<A>> {
        match e {
            AssetEvent::LoadedWithDependencies { id } => (!self.0.insert(*id)).then_some(*id),
            AssetEvent::Removed { id } | AssetEvent::Unused { id } => {
                self.0.remove(id);
                None
            }
            AssetEvent::Added { .. } | AssetEvent::Modified { .. } => None,
        }
    }
}

/// (`If`: an app that never added the asset type has no events for it, and that is not an error)
fn report_reloads<A: Asset>(
    mut events: If<MessageReader<AssetEvent<A>>>,
    mut loaded: Local<Loaded<A>>,
    server: Res<AssetServer>,
) {
    for e in events.read() {
        if let Some(id) = loaded.reloaded(e)
            && let Some(path) = server.get_path(id)
        {
            hub().asset_reloaded(AssetReloaded {
                ts_ms: unix_ms(),
                path: path.path().to_string_lossy().replace('\\', "/"),
                kind: bevy::utils::prelude::DebugName::type_name::<A>()
                    .shortname()
                    .to_string(),
            });
        }
    }
}

// ---- the profiler ------------------------------------------------------------------------------

/// The components that mark an entity as the world's own bookkeeping (resources and observers are
/// entities in Bevy 0.20): they are not the game's, so the Live page and the profiler leave them out.
const BOOKKEEPING: [&str; 4] = ["IsResource", "Observer", "ObserverState", "Resource"];

fn game_entities(world: &World) -> u64 {
    // the ids of the bookkeeping components: found once per set of registered components (every
    // sample used to name every component of the world)
    thread_local! {
        static SKIP: std::cell::RefCell<(usize, Vec<ComponentId>)> =
            const { std::cell::RefCell::new((usize::MAX, Vec::new())) };
    }
    let registered = world.components().len();
    let skip: Vec<ComponentId> = SKIP.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != registered {
            c.1 = world
                .components()
                .iter_registered()
                .filter(|(_, i)| BOOKKEEPING.contains(&i.name().shortname().to_string().as_str()))
                .map(|(id, _)| id)
                .collect();
            c.0 = registered;
        }
        c.1.clone()
    });
    world
        .archetypes()
        .iter()
        .filter(|a| !skip.iter().any(|c| a.contains(*c)))
        .map(|a| a.len() as u64)
        .sum()
}

fn sample_frames(world: &mut World) {
    let h = hub();
    let mut frames = world.remove_resource::<Frames>().unwrap_or_default();
    let delta = world.resource::<Time<Real>>().delta_secs();
    sample(world, &mut frames, delta, h);
    world.insert_resource(frames);
}

fn sample(world: &World, frames: &mut Frames, delta_secs: f32, h: &prism_slp::Hub) {
    frames.count += 1;
    if h.watchers() == 0 {
        frames.ms.clear();
        return;
    }
    let ms = delta_secs * 1000.0;
    if frames.ms.len() == 120 {
        frames.ms.pop_front();
    }
    frames.ms.push_back(ms);
    let due = frames
        .last_sample
        .is_none_or(|t| t.elapsed() >= Duration::from_millis(250));
    if !due || frames.ms.is_empty() {
        return;
    }
    frames.last_sample = Some(Instant::now());
    let mut sorted: Vec<f32> = frames.ms.iter().copied().collect();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mean = sorted.iter().sum::<f32>() / sorted.len() as f32;
    let p95 = sorted[((sorted.len() as f32 * 0.95) as usize).min(sorted.len() - 1)];
    h.profile(Sample {
        ts_ms: unix_ms(),
        frame: frames.count,
        fps: if mean > 0.0 { 1000.0 / mean } else { 0.0 },
        mean_ms: mean,
        p95_ms: p95,
        max_ms: *sorted.last().unwrap_or(&0.0),
        entities: game_entities(world),
    });
}

// ---- the world ---------------------------------------------------------------------------------

fn serve_requests(world: &mut World) {
    let pending: Vec<Request> = match world.get_resource::<Inbox>() {
        Some(i) => {
            i.0.lock()
                .unwrap_or_else(|e| e.into_inner())
                .try_iter()
                .collect()
        }
        None => return,
    };
    for (method, params, reply) in pending {
        let began = Instant::now();
        let answer = match method.as_str() {
            "prism.world.snapshot" => {
                let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(3000) as usize;
                Ok(snapshot(world, limit).to_json())
            }
            "prism.world.entity" => match params.get("id").and_then(Value::as_u64) {
                Some(id) => entity_values(world, id).map(|e| e.to_json()),
                None => Err(RpcError::invalid_params("prism.world.entity needs an `id`")),
            },
            "prism.world.watch" => {
                let limit = params.get("limit").and_then(Value::as_u64).unwrap_or(3000) as usize;
                let cursor = params.get("cursor").and_then(Value::as_u64);
                let snap = snapshot(world, limit);
                let answer = world
                    .resource_mut::<Mirror>()
                    .0
                    .advance(cursor, snap.rows, snap.total, snap.ts_ms);
                Ok(answer)
            }
            "prism.world.entity.watch" => entity_watch(world, &params),
            "prism.play.control" => play_control(world, &params),
            "prism.profile.config" => {
                profiler::apply(world, prism_slp::profile::ProfileConfig::from_json(&params));
                Ok(serde_json::json!({"ok": true}))
            }
            "prism.profile.poll" => {
                let since = params.get("since").and_then(Value::as_u64).unwrap_or(0);
                let capture = params
                    .get("capture")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                Ok(profiler::poll(world, since, capture).to_json())
            }
            "prism.frame.subscribe" => embed::subscribe(world, &params),
            "prism.frame.unsubscribe" => embed::unsubscribe(world),
            _ => Err(RpcError::new(-32601, "unknown method")),
        };
        let took = began.elapsed().as_micros() as u64;
        REQUEST_US.fetch_max(took, std::sync::atomic::Ordering::Relaxed);
        REQUEST_TOTAL_US.fetch_add(took, std::sync::atomic::Ordering::Relaxed);
        let _ = reply.send(answer);
    }
}

/// What the game last told the Studio about its world (`prism.world.watch`).
#[derive(Resource, Default)]
struct Mirror(prism_slp::watch::WorldMirror);

/// `prism.world.entity.watch { id, components?, known? }`: [`prism_slp::watch::entity_delta`].
fn entity_watch(world: &World, params: &Value) -> Result<Value, RpcError> {
    let id = params
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| RpcError::invalid_params("prism.world.entity.watch needs an `id`"))?;
    let wanted: Option<std::collections::HashSet<String>> =
        params.get("components").and_then(Value::as_array).map(|a| {
            a.iter()
                .filter_map(|c| c.as_str().map(str::to_string))
                .collect()
        });
    let known: std::collections::HashMap<String, u64> = params
        .get("known")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.parse().ok()?)))
                .collect()
        })
        .unwrap_or_default();
    let values = entity_values(world, id)?;
    Ok(prism_slp::watch::entity_delta(
        &values,
        wanted.as_ref(),
        &known,
    ))
}

/// One frame still to run before a Step pauses the game again.
#[derive(Resource, Default)]
struct Stepping(bool);

/// `prism.play.control { action: "pause" | "resume" | "step" }`: the game's virtual time. The app
/// keeps rendering and the link keeps answering while it is paused. A step runs exactly one frame.
fn play_control(world: &mut World, params: &Value) -> Result<Value, RpcError> {
    let action = params.get("action").and_then(Value::as_str);
    let mut time = world.resource_mut::<Time<Virtual>>();
    match action {
        Some("pause") => time.pause(),
        Some("resume") => time.unpause(),
        Some("step") => {
            time.unpause();
            world.resource_mut::<Stepping>().0 = true;
        }
        _ => {
            return Err(RpcError::invalid_params(
                "prism.play.control needs an `action`: pause, resume or step",
            ));
        }
    }
    let paused = world.resource::<Time<Virtual>>().is_paused() || action == Some("step");
    Ok(serde_json::json!({ "paused": paused }))
}

/// The frame after a step: pause again.
fn finish_step(mut step: ResMut<Stepping>, mut time: ResMut<Time<Virtual>>) {
    if std::mem::take(&mut step.0) {
        time.pause();
    }
}

/// The short name of a component: `bevy_transform::components::transform::Transform` → `Transform`.
///
/// Cached by id: a snapshot names every component of every entity, and building each name is an
/// allocation (a 1.3 ms pass on Volley, ten times a second, on the game's main thread).
fn short(world: &World, id: ComponentId) -> String {
    thread_local! {
        static NAMES: std::cell::RefCell<std::collections::HashMap<ComponentId, String>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    NAMES.with(|n| {
        n.borrow_mut()
            .entry(id)
            .or_insert_with(|| {
                world
                    .components()
                    .get_info(id)
                    .map(|i| i.name().shortname().to_string())
                    .unwrap_or_default()
            })
            .clone()
    })
}

fn snapshot(world: &mut World, limit: usize) -> WorldSnapshot {
    let mut all: Vec<Entity> = world.iter_entities().map(|e| e.id()).collect();
    all.sort_by_key(|e| e.to_bits());
    let mut rows = Vec::new();
    let mut total = 0u64;
    for e in all {
        let Ok(er) = world.get_entity(e) else {
            continue;
        };
        let names: Vec<String> = er
            .archetype()
            .components()
            .iter()
            .map(|c| short(world, *c))
            .collect();
        // the entities that are the world's own bookkeeping (resources, observers) are not shown
        if names.iter().any(|n| {
            matches!(
                n.as_str(),
                "IsResource" | "Observer" | "ObserverState" | "Resource"
            )
        }) {
            continue;
        }
        total += 1;
        if rows.len() >= limit {
            continue;
        }
        let origin = origin_of(world, e);
        rows.push(EntityRow {
            id: e.to_bits(),
            name: er.get::<Name>().map(|n| n.as_str().to_string()),
            parent: er.get::<ChildOf>().map(|p| p.parent().to_bits()),
            components: names,
            origin,
        });
    }
    WorldSnapshot {
        total,
        rows,
        ts_ms: unix_ms(),
    }
}

/// A reflected component of `entity` by its short type name, as JSON (`None`: not there, or not
/// reflected). The game's own copy of `prism_scene` defines the markers, so the link finds them by
/// name rather than by type.
fn reflected_by_name(world: &World, entity: Entity, short_name: &str) -> Option<Value> {
    let er = world.get_entity(entity).ok()?;
    let registry = world.resource::<AppTypeRegistry>().read();
    let reg = registry.get_with_short_type_path(short_name)?;
    let rc = reg.data::<ReflectComponent>()?;
    let v = rc.reflect(er)?;
    serde_json::to_value(TypedReflectSerializer::new(
        v.as_partial_reflect(),
        &registry,
    ))
    .ok()
}

/// Where an entity came from: `prism_scene::spawn` wrote a `SceneEntityId`, and the scene's root
/// (an ancestor) carries `SpawnedScene { rel }`. No marker: it was spawned by code.
fn origin_of(world: &World, entity: Entity) -> Option<Origin> {
    let id = reflected_by_name(world, entity, "SceneEntityId")?;
    let id = id.as_str().or_else(|| id.get(0)?.as_str())?.to_string();
    let mut at = Some(entity);
    let mut scene = None;
    for _ in 0..64 {
        let Some(e) = at else { break };
        if let Some(s) = reflected_by_name(world, e, "SpawnedScene") {
            scene = s.get("rel").and_then(Value::as_str).map(str::to_string);
            break;
        }
        at = world.get::<ChildOf>(e).map(ChildOf::parent);
    }
    Some(Origin { scene, id })
}

fn entity_values(world: &World, id: u64) -> Result<EntityValues, RpcError> {
    let entity =
        Entity::try_from_bits(id).ok_or_else(|| RpcError::invalid_params("not an entity id"))?;
    let er = world
        .get_entity(entity)
        .map_err(|_| RpcError::new(-32000, "that entity is gone"))?;
    let registry = world.resource::<AppTypeRegistry>().read();
    let mut components = Vec::new();
    for cid in er.archetype().components().iter().copied() {
        let Some(info) = world.components().get_info(cid) else {
            continue;
        };
        let path = info.name().to_string();
        let value = info
            .type_id()
            .and_then(|t| registry.get(t))
            .and_then(|r| r.data::<ReflectComponent>())
            .and_then(|rc| rc.reflect(er))
            .and_then(|v| {
                serde_json::to_value(TypedReflectSerializer::new(
                    v.as_partial_reflect(),
                    &registry,
                ))
                .ok()
            });
        components.push(ComponentValue {
            name: info.name().shortname().to_string(),
            path,
            value,
        });
    }
    Ok(EntityValues {
        id,
        name: er.get::<Name>().map(|n| n.as_str().to_string()),
        components,
    })
}

// ---- logs --------------------------------------------------------------------------------------

/// The structured log stream: pass it as `LogPlugin::custom_layer`. `None` (nothing is added)
/// unless the Studio launched the game.
pub fn log_layer(_app: &mut App) -> Option<BoxedLayer> {
    LinkEnv::from_env()?;
    hub().set_enabled(true);
    Some(Box::new(HubLayer))
}

struct HubLayer;

#[derive(Default)]
struct Fields {
    message: String,
    rest: Vec<(String, String)>,
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let text = format!("{value:?}");
        if field.name() == "message" {
            self.message = text;
        } else {
            self.rest.push((field.name().to_string(), text));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.rest
                .push((field.name().to_string(), value.to_string()));
        }
    }
}

impl<S: Subscriber> Layer<S> for HubLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let mut f = Fields::default();
        event.record(&mut f);
        let level = match *meta.level() {
            TLevel::ERROR => Level::Error,
            TLevel::WARN => Level::Warn,
            TLevel::INFO => Level::Info,
            TLevel::DEBUG => Level::Debug,
            TLevel::TRACE => Level::Trace,
        };
        let mut e = LogEvent::new(level, meta.target(), f.message);
        e.file = meta.file().map(str::to_string);
        e.line = meta.line();
        // a record that came through the `log` crate (wgpu, naga, most dependencies) carries its
        // own place as `log.*` fields: that is the real target and place, not "log"
        let mut rest = Vec::new();
        for (k, v) in f.rest {
            match k.as_str() {
                "log.target" => e.target = v,
                "log.file" => e.file = Some(v),
                "log.line" => e.line = v.parse().ok(),
                "log.module_path" => {}
                _ => rest.push((k, v)),
            }
        }
        e.fields = rest;
        hub().log(e);
    }
}

// ---- the schema hook ---------------------------------------------------------------------------

/// `PRISM_DUMP_SCHEMA=<file>`: finish the plugins (no window is created, that is the runner's
/// job), write what `registry.schema` would answer, exit.
fn dump_schema_and_exit(mut app: App, path: std::path::PathBuf) -> AppExit {
    use bevy::app::PluginsState;
    while app.plugins_state() == PluginsState::Adding {
        bevy::tasks::tick_global_task_pools_on_main_thread();
    }
    app.finish();
    app.cleanup();
    let world = app.world_mut();
    // a running game registers a component's id when it first spawns one; register them all so the
    // dump is a superset of what the running game answers
    let registry = world.resource::<AppTypeRegistry>().clone();
    let comps: Vec<ReflectComponent> = registry
        .read()
        .iter_with_data::<ReflectComponent>()
        .map(|(_, rc)| rc.clone())
        .collect();
    for rc in comps {
        rc.register_component(world);
    }
    // and the same types as the Studio's own reader has them (field order, docs, ranges, defaults)
    let types = prism_scene::game_types::GameTypes::read(&registry.read()).to_text();
    let beside = prism_slp::types_file(&path);
    if let Err(e) = types.and_then(|t| std::fs::write(&beside, t).map_err(|e| e.to_string())) {
        eprintln!("prism link: cannot write {}: {e}", beside.display());
    }
    let started = Instant::now();
    match bevy::remote::builtin_methods::export_registry_types(In(None), world) {
        Ok(schema) => {
            let text = serde_json::to_string_pretty(&schema).unwrap_or_default();
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("prism link: cannot write {}: {e}", path.display());
                return AppExit::error();
            }
            eprintln!(
                "SCHEMA_DUMP types={} ms={:.1} file={}",
                schema.as_object().map_or(0, |o| o.len()),
                started.elapsed().as_secs_f32() * 1000.0,
                path.display()
            );
            AppExit::Success
        }
        Err(e) => {
            eprintln!("prism link: the schema could not be made: {e:?}");
            AppExit::error()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The game's copy of prism_scene defines these; the link finds them by their short name.
    #[derive(Component, Reflect)]
    #[reflect(Component)]
    struct SceneEntityId(String);
    #[derive(Component, Reflect)]
    #[reflect(Component)]
    struct SpawnedScene {
        rel: String,
    }

    /// A file loads, the game touches it, the file changes on disk: one reload.
    #[test]
    fn only_a_second_load_is_a_reload() {
        use bevy::asset::io::Reader;
        use bevy::asset::io::memory::{Dir, MemoryAssetReader};
        use bevy::asset::io::{AssetSourceBuilder, AssetSourceId};
        use bevy::asset::{AssetLoader, LoadContext};

        #[derive(Asset, TypePath)]
        struct Note(#[allow(dead_code)] String);
        #[derive(Default, TypePath)]
        struct NoteLoader;
        impl AssetLoader for NoteLoader {
            type Asset = Note;
            type Settings = ();
            type Error = std::io::Error;
            async fn load(
                &self,
                reader: &mut dyn Reader,
                _: &(),
                _: &mut LoadContext<'_>,
            ) -> Result<Note, std::io::Error> {
                let mut b = Vec::new();
                reader.read_to_end(&mut b).await?;
                Ok(Note(String::from_utf8_lossy(&b).into_owned()))
            }
            fn extensions(&self) -> &[&str] {
                &["note"]
            }
        }
        #[derive(Resource, Default)]
        struct Seen(usize);

        let dir = Dir::default();
        dir.insert_asset_text(std::path::Path::new("a.note"), "one");
        let files = dir.clone();
        let mut app = App::new();
        app.register_asset_source(
            AssetSourceId::Default,
            AssetSourceBuilder::new(move || {
                Box::new(MemoryAssetReader {
                    root: files.clone(),
                })
            }),
        )
        .add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Note>()
        .init_asset_loader::<NoteLoader>()
        .init_resource::<Seen>()
        .add_systems(
            Last,
            |mut events: MessageReader<AssetEvent<Note>>,
             mut loaded: Local<Loaded<Note>>,
             mut seen: ResMut<Seen>| {
                seen.0 += events.read().filter_map(|e| loaded.reloaded(e)).count();
            },
        );
        fn run(app: &mut App, until: impl Fn(&App) -> bool) {
            for _ in 0..2000 {
                app.update();
                if until(app) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            for _ in 0..5 {
                app.update();
            }
        }
        let note: Handle<Note> = app.world().resource::<AssetServer>().load("a.note");
        let text = |app: &App| {
            app.world()
                .resource::<Assets<Note>>()
                .get(&note)
                .map(|n| n.0.clone())
        };
        run(&mut app, |a| text(a).is_some());
        assert_eq!(text(&app).as_deref(), Some("one"));
        app.world_mut()
            .resource_mut::<Assets<Note>>()
            .get_mut(&note)
            .unwrap()
            .0 = "touched".into();
        run(&mut app, |_| true);
        assert_eq!(app.world().resource::<Seen>().0, 0, "a touch is no reload");

        dir.insert_asset_text(std::path::Path::new("a.note"), "two");
        app.world().resource::<AssetServer>().reload("a.note");
        run(&mut app, |a| text(a).as_deref() == Some("two"));
        assert_eq!(text(&app).as_deref(), Some("two"));
        assert_eq!(app.world().resource::<Seen>().0, 1);
    }

    #[test]
    fn an_entity_spawned_from_a_scene_says_which_one_and_code_spawned_ones_say_nothing() {
        let mut w = World::new();
        w.init_resource::<AppTypeRegistry>();
        {
            let reg = w.resource::<AppTypeRegistry>();
            let mut r = reg.write();
            r.register::<SceneEntityId>();
            r.register::<SpawnedScene>();
        }
        let root = w
            .spawn(SpawnedScene {
                rel: "scenes/arena.scene.ron".into(),
            })
            .id();
        let ship = w.spawn((SceneEntityId("ship".into()), ChildOf(root))).id();
        let bullet = w.spawn(Name::new("Bullet 1")).id();
        assert_eq!(
            origin_of(&w, ship),
            Some(Origin {
                scene: Some("scenes/arena.scene.ron".into()),
                id: "ship".into()
            })
        );
        assert_eq!(origin_of(&w, bullet), None);
    }

    #[test]
    fn the_watch_answers_a_full_list_and_then_differences() {
        let mut w = World::new();
        w.init_resource::<AppTypeRegistry>();
        w.init_resource::<Mirror>();
        w.spawn(Name::new("A"));
        let s = snapshot(&mut w, 100);
        let first = w
            .resource_mut::<Mirror>()
            .0
            .advance(None, s.rows, s.total, 1);
        assert_eq!(first["full"], true);
        let seq = first["seq"].as_u64();
        w.spawn(Name::new("B"));
        let s = snapshot(&mut w, 100);
        let next = w
            .resource_mut::<Mirror>()
            .0
            .advance(seq, s.rows, s.total, 2);
        assert_eq!(next["full"], false);
        assert_eq!(next["spawn"].as_array().map(Vec::len), Some(1));
    }
}
