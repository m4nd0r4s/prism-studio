//! The game's end of the link: a loopback HTTP server on its own threads.
//!
//! * `POST /` is JSON-RPC 2.0 (BRP's wire format). `prism.hello`, `prism.ping` and
//!   `prism.log.recent` are answered here; the other `prism.*` methods go to the [`Handler`] (the
//!   game's main thread answers those); everything else is handed to the BRP server on the
//!   `proxy_port`, so any tool that speaks BRP can attach **through the token**.
//! * `GET /watch?topics=log,profile,asset` is a server-sent event stream of the hub.
//! * Every request must carry the session token (`Authorization: Bearer …` or `X-Prism-Token`).
//!
//! It only listens on `127.0.0.1`. A dead Studio is a closed socket: the game never waits for it.

use std::io::{self, BufReader};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};

use crate::http;
use crate::hub::{Cursor, Hub};

/// A JSON-RPC error.
#[derive(Clone, Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, message)
    }
}

/// Answers the methods the server does not: `Some` if it knows the method.
pub type Handler = Arc<dyn Fn(&str, &Value) -> Option<Result<Value, RpcError>> + Send + Sync>;

/// How to start a [`Server`].
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// The port to listen on (`0`: any free one, see [`Server::port`]).
    pub port: u16,
    /// The session token a request must carry.
    pub token: String,
    /// The port of the BRP server that gets every method that is not `prism.*`.
    pub proxy_port: Option<u16>,
}

/// A running server. Dropping it stops it.
pub struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(config: ServerConfig, hub: Arc<Hub>, handler: Handler) -> io::Result<Server> {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.port)))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = stop.clone();
            let config = Arc::new(config);
            thread::Builder::new()
                .name("slp-server".into())
                .spawn(move || {
                    for conn in listener.incoming() {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        let Ok(conn) = conn else { continue };
                        let (config, hub, handler, stop) =
                            (config.clone(), hub.clone(), handler.clone(), stop.clone());
                        let _ = thread::Builder::new()
                            .name("slp-conn".into())
                            .spawn(move || {
                                let _ = serve(conn, &config, &hub, &handler, &stop);
                            });
                    }
                })?
        };
        Ok(Server {
            port,
            stop,
            thread: Some(thread),
        })
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Stops accepting and ends the event streams.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // wake the accept loop
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], self.port)),
            Duration::from_millis(500),
        );
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn authorized(req: &http::Request, token: &str) -> bool {
    let bearer = req
        .headers
        .get("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim);
    let custom = req.headers.get("x-prism-token").map(|v| v.trim());
    [bearer, custom]
        .into_iter()
        .flatten()
        .any(|t| same(t, token))
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
        .to_string()
        .into_bytes()
}

fn rpc_result(id: &Value, result: Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
        .to_string()
        .into_bytes()
}

fn serve(
    conn: TcpStream,
    config: &ServerConfig,
    hub: &Arc<Hub>,
    handler: &Handler,
    stop: &AtomicBool,
) -> io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(5)))?;
    conn.set_write_timeout(Some(Duration::from_secs(5)))?;
    conn.set_nodelay(true).ok();
    let mut reader = BufReader::new(conn.try_clone()?);
    let mut w = conn;
    let req = http::read_request(&mut reader)?;
    if !authorized(&req, &config.token) {
        return http::write_response(
            &mut w,
            401,
            "application/json",
            &rpc_error(&Value::Null, -32001, "missing or wrong session token"),
        );
    }
    if req.method == "GET" && req.path == "/watch" {
        return watch(&mut w, &req, hub, stop);
    }
    if req.method != "POST" {
        return http::write_response(&mut w, 404, "text/plain", b"not found");
    }
    let Ok(body) = serde_json::from_slice::<Value>(&req.body) else {
        return http::write_response(
            &mut w,
            200,
            "application/json",
            &rpc_error(&Value::Null, -32700, "parse error"),
        );
    };
    let id = body.get("id").cloned().unwrap_or(Value::Null);
    let method = body.get("method").and_then(Value::as_str).unwrap_or("");
    let params = body.get("params").cloned().unwrap_or(Value::Null);
    let answer = match method {
        "prism.ping" => rpc_result(&id, json!({"ok": true, "now_ms": crate::model::unix_ms()})),
        "prism.hello" => match hub.hello() {
            Some(h) => rpc_result(&id, h.to_json()),
            None => rpc_error(&id, -32000, "the game is not ready"),
        },
        "prism.log.recent" => {
            let n = params
                .get("n")
                .and_then(Value::as_u64)
                .unwrap_or(50)
                .min(1000) as usize;
            let logs: Vec<Value> = hub.recent_logs(n).iter().map(|e| e.to_json(0)).collect();
            rpc_result(&id, Value::Array(logs))
        }
        m if m.starts_with("prism.") => match handler(m, &params) {
            Some(Ok(v)) => rpc_result(&id, v),
            Some(Err(e)) => rpc_error(&id, e.code, &e.message),
            None => rpc_error(&id, -32601, &format!("unknown method {m}")),
        },
        _ => match config.proxy_port {
            Some(p) => match http::post(p, &[], &req.body, Duration::from_secs(5)) {
                Ok(r) => r.body,
                Err(e) => rpc_error(&id, -32003, &format!("the BRP server did not answer: {e}")),
            },
            None => rpc_error(&id, -32601, &format!("unknown method {method}")),
        },
    };
    http::write_response(&mut w, 200, "application/json", &answer)
}

struct Joined<'a>(&'a Hub);

impl<'a> Joined<'a> {
    fn new(hub: &'a Hub) -> Self {
        hub.watcher_joined();
        Joined(hub)
    }
}

impl Drop for Joined<'_> {
    fn drop(&mut self) {
        self.0.watcher_left();
    }
}

fn watch(
    w: &mut TcpStream,
    req: &http::Request,
    hub: &Arc<Hub>,
    stop: &AtomicBool,
) -> io::Result<()> {
    let topics: Vec<&str> = req
        .query
        .get("topics")
        .map(|t| t.split(',').collect())
        .unwrap_or_else(|| vec!["log", "profile", "asset"]);
    let mut cursor = Cursor::default();
    // `tail=1`: only what happens from now on.
    if req.query.get("tail").is_some_and(|v| v == "1") {
        cursor = hub.head();
    }
    for (key, slot) in [("log", &mut cursor.log), ("asset", &mut cursor.asset)] {
        if let Some(n) = req.query.get(key).and_then(|v| v.parse().ok()) {
            *slot = n;
        }
    }
    let _joined = Joined::new(hub);
    w.set_read_timeout(None)?;
    http::write_stream_head(w)?;
    http::write_heartbeat(w)?;
    let want = |t: &str| topics.contains(&t);
    while !stop.load(Ordering::SeqCst) {
        let batch = hub.wait(&mut cursor, Duration::from_millis(700));
        if batch.is_empty() {
            http::write_heartbeat(w)?;
            continue;
        }
        if want("log") {
            for (seq, e) in &batch.logs {
                http::write_event(w, "log", &e.to_json(*seq).to_string())?;
            }
        }
        if want("asset") {
            for (seq, e) in &batch.assets {
                http::write_event(w, "asset", &e.to_json(*seq).to_string())?;
            }
        }
        if want("profile")
            && let Some((seq, s)) = batch.profile
        {
            http::write_event(w, "profile", &s.to_json(seq).to_string())?;
        }
    }
    let _ = w.shutdown(Shutdown::Both);
    Ok(())
}
