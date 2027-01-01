//! SLP, the Studio Link Protocol (`slp/1`): how Prism Studio and a running game talk
//! (proposal §2.3).
//!
//! It is BRP plus a namespace. **The game** runs a [`Server`] on a loopback port the Studio picked,
//! protected by a session token the Studio passes in the environment ([`ENV_PORT`],
//! [`ENV_TOKEN`]):
//!
//! | | |
//! |---|---|
//! | `prism.hello` | who the game is: protocol, game, pid, Bevy and Prism versions, capabilities ([`Hello`]) |
//! | `prism.ping`, `prism.log.recent` | liveness, the last log events |
//! | `prism.world.snapshot`, `prism.world.entity` | answered by the game's main thread (the Bevy plugin) |
//! | `prism.world.watch`, `prism.world.entity.watch` | the same as changes since the last call ([`watch`]): the Hierarchy's diff and Details' live values (PM1) |
//! | `prism.frame.subscribe`, `prism.frame.unsubscribe` | S13: the game writes its picture into a shared-memory ring the Studio made ([`frames`]) and hides its window |
//! | `prism.input` | S13: key, mouse and wheel events the game applies as if its window had received them ([`input`]) |
//! | anything else | BRP (`world.query`, `registry.schema`, …), forwarded to the game's BRP server |
//! | `GET /watch?topics=log,profile,asset` | server-sent events: log events, profiler samples, asset reloads |
//!
//! **The Studio** uses a [`Client`]. The game writes to the process-wide [`hub()`]; a watcher
//! reads it with cursors, so a Studio that attaches late still gets the last 5,000 log events.
//!
//! Everything is std and `serde_json`: the crate builds in about a second, which is what lets a
//! test fixture game link it.

pub mod client;
pub mod frames;
pub mod http;
pub mod hub;
pub mod input;
pub mod model;
pub mod profile;
pub mod server;
pub mod watch;

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Write as _;
use std::net::TcpListener;
use std::sync::Arc;

pub use client::{Client, ClientError, Next, Watch, WatchItem};
pub use hub::{Cursor, Hub, hub};
pub use model::{
    AssetReloaded, ComponentValue, EntityRow, EntityValues, Hello, Level, LogEvent, Origin, Sample,
    WorldSnapshot, unix_ms,
};
pub use server::{Handler, RpcError, Server, ServerConfig};

/// The protocol version.
pub const PROTOCOL: u32 = 1;
/// The port the game listens on, set by the Studio.
pub const ENV_PORT: &str = "PRISM_LINK_PORT";
/// The session token a request must carry.
pub const ENV_TOKEN: &str = "PRISM_LINK_TOKEN";
/// The Studio's process id: a game whose parent is not that process ends itself.
pub const ENV_PARENT: &str = "PRISM_LINK_PARENT";
/// Set (to a file) to make the game write its type schema and exit instead of running.
pub const ENV_DUMP_SCHEMA: &str = "PRISM_DUMP_SCHEMA";

/// Where a schema dump to `file` puts the game's component types (`prism_scene::game_types`): beside it.
pub fn types_file(file: &std::path::Path) -> std::path::PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".types");
    name.into()
}

/// What the Studio passed to the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkEnv {
    pub port: u16,
    pub token: String,
    pub parent: Option<u32>,
}

impl LinkEnv {
    /// `Some` if the game was launched with a link.
    pub fn from_env() -> Option<LinkEnv> {
        let port = std::env::var(ENV_PORT).ok()?.parse().ok()?;
        let token = std::env::var(ENV_TOKEN).ok().filter(|t| !t.is_empty())?;
        Some(LinkEnv {
            port,
            token,
            parent: std::env::var(ENV_PARENT).ok().and_then(|p| p.parse().ok()),
        })
    }
}

/// A fresh session token (128 random bits as hex). The seed is the standard library's own
/// per-process random keys: enough for a loopback session, no dependency.
pub fn new_token() -> String {
    let mut out = String::new();
    for _ in 0..2 {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(unix_ms() as u128 ^ ((std::process::id() as u128) << 64));
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// A free loopback port (it can be taken again before it is used: callers retry).
pub fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(0)
}

/// Starts the link for a game from the environment: sets the hello, enables the hub and serves.
/// `None` when the Studio did not launch this process (nothing happens, nothing is paid).
pub fn start_from_env(hello: Hello, handler: Handler, proxy_port: Option<u16>) -> Option<Server> {
    let env = LinkEnv::from_env()?;
    let hub = hub().clone();
    hub.set_hello(hello);
    hub.set_enabled(true);
    let server = Server::start(
        ServerConfig {
            port: env.port,
            token: env.token.clone(),
            proxy_port,
        },
        Arc::clone(&hub),
        handler,
    )
    .map_err(|e| eprintln!("prism link: cannot listen on port {}: {e}", env.port))
    .ok()?;
    if let Some(parent) = env.parent {
        watch_parent(parent);
    }
    Some(server)
}

/// Ends the process when the Studio is gone (its pid is no longer this process's parent), so a
/// Studio that crashed does not leave a game running.
pub fn watch_parent(parent: u32) {
    #[cfg(unix)]
    {
        let _ = std::thread::Builder::new()
            .name("slp-parent".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    if std::os::unix::process::parent_id() != parent {
                        // not `eprintln!`: the Studio held the other end of stderr, so the write
                        // fails, and its panic would end this thread instead of the game
                        let _ = writeln!(
                            std::io::stderr(),
                            "prism link: the Studio is gone, ending the game"
                        );
                        std::process::exit(0);
                    }
                }
            });
    }
    #[cfg(not(unix))]
    let _ = parent;
}
