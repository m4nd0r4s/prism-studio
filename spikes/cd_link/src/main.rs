//! Spikes (c) and (d): attach to a game process over BRP, read the schema online and offline, and
//! launch the process and wait for `prism.hello`.
//!
//! `cargo run -p spike_cd_link --release` (needs `spike_game_stub` built in release).
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn rpc(port: u16, method: &str, params: Value) -> Result<Value, String> {
    let mut req = json!({"jsonrpc": "2.0", "id": 1, "method": method});
    if !params.is_null() {
        req["params"] = params;
    }
    let body = req.to_string();
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    write!(s, "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body)
        .map_err(|e| e.to_string())?;
    // The server answers with `transfer-encoding: chunked` and keeps the connection alive: read the
    // headers, then chunks until the zero-length one.
    let mut buf = Vec::new();
    let mut chunk = [0u8; 65536];
    let mut body = Vec::new();
    let mut pos = None;
    loop {
        if pos.is_none() {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                pos = Some(i + 4);
            }
        }
        if let Some(mut p) = pos {
            // Decode as many complete chunks as are in the buffer.
            loop {
                let Some(le) = buf[p..].windows(2).position(|w| w == b"\r\n") else { break };
                let size = usize::from_str_radix(std::str::from_utf8(&buf[p..p + le]).unwrap_or("").trim(), 16).map_err(|e| e.to_string())?;
                if size == 0 {
                    let v: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
                    if let Some(err) = v.get("error") {
                        return Err(err.to_string());
                    }
                    return Ok(v["result"].clone());
                }
                if buf.len() < p + le + 2 + size + 2 {
                    break;
                }
                body.extend_from_slice(&buf[p + le + 2..p + le + 2 + size]);
                p += le + 2 + size + 2;
                pos = Some(p);
            }
        }
        let n = s.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("closed before the last chunk".into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
}

fn game_bin() -> String {
    let exe = std::env::current_exe().unwrap();
    exe.parent().unwrap().join("spike_game_stub").display().to_string()
}

fn launch(port: u16, window: bool) -> Child {
    let mut c = Command::new(game_bin());
    c.env("PRISM_LINK_PORT", port.to_string()).env("STUDIO_EXIT_AFTER_SECS", "45").stdout(Stdio::null()).stderr(Stdio::null());
    if window {
        c.env("STUDIO_STUB_WINDOW", "1");
    }
    c.spawn().expect("spawn the stub game (build spike_game_stub --release first)")
}

fn wait_hello(port: u16, child: &mut Child) -> (Value, f32) {
    let t0 = Instant::now();
    loop {
        match rpc(port, "prism.hello", Value::Null) {
            Ok(h) => return (h, t0.elapsed().as_secs_f32() * 1000.0),
            Err(e) if t0.elapsed() > Duration::from_secs(3) => eprintln!("hello attempt: {e}"),
            Err(_) => {}
        }
        if let Ok(Some(st)) = child.try_wait() {
            panic!("the game exited early: {st}");
        }
        assert!(t0.elapsed() < Duration::from_secs(30), "no hello in 30 s");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn main() {
    // ---- (c) offline schema: run the game binary in dump mode, no window, no server ----------
    let dump = std::env::temp_dir().join(format!("studio_schema_{}.json", std::process::id()));
    let t = Instant::now();
    let st = Command::new(game_bin()).env("PRISM_DUMP_SCHEMA", &dump).stderr(Stdio::piped()).output().expect("dump");
    let offline_ms = t.elapsed().as_secs_f32() * 1000.0;
    let offline: Value = serde_json::from_slice(&std::fs::read(&dump).expect("dump file")).unwrap();
    let _ = std::fs::remove_file(&dump);
    println!("SPIKE_C offline dump: {} types, {:.1} MiB json, {:.0} ms wall (process start included), stderr: {}", offline.as_object().unwrap().len(), std::fs::metadata(&dump).map(|m| m.len()).unwrap_or(0) as f32 / 1048576.0, offline_ms, String::from_utf8_lossy(&st.stderr).lines().find(|l| l.contains("SCHEMA_DUMP")).unwrap_or(""));

    // ---- (d) launch + hello ------------------------------------------------------------------
    for (label, window) in [("windowless stub", false), ("windowed stub (DefaultPlugins + PrismPlugins)", true)] {
        let port = free_port();
        let t = Instant::now();
        let mut child = launch(port, window);
        let (hello, hello_ms) = wait_hello(port, &mut child);
        println!("SPIKE_D {label}: spawn to prism.hello in {hello_ms:.0} ms ({:.0} ms since spawn); hello = {hello}", t.elapsed().as_secs_f32() * 1000.0);
        if window {
            let _ = child.kill();
            let _ = child.wait();
            // The Studio notices a dead game on its next request (a closed socket, not a hang).
            let t = Instant::now();
            let r = rpc(port, "prism.hello", Value::Null);
            println!("SPIKE_D after kill: request fails in {:.1} ms: {:?}", t.elapsed().as_secs_f32() * 1000.0, r.err());
            continue;
        }

        // ---- (c) attach: methods, schema online, queries, an edit ---------------------------
        let t = Instant::now();
        let methods = rpc(port, "rpc.discover", Value::Null).unwrap();
        let names: Vec<_> = methods["methods"].as_array().map(|a| a.iter().filter_map(|m| m["name"].as_str().map(str::to_string)).collect()).unwrap_or_default();
        println!("SPIKE_C rpc.discover: {} methods in {:.1} ms; has registry.schema: {}, world.mutate_components: {}", names.len(), t.elapsed().as_secs_f32() * 1000.0, names.iter().any(|n| n == "registry.schema"), names.iter().any(|n| n == "world.mutate_components"));

        let t = Instant::now();
        let online = rpc(port, "registry.schema", json!({"with_crates": ["spike_game_stub"]})).unwrap();
        println!("SPIKE_C registry.schema (user crate only): {} types, {:.1} ms", online.as_object().unwrap().len(), t.elapsed().as_secs_f32() * 1000.0);
        let t = Instant::now();
        let all = rpc(port, "registry.schema", Value::Null).unwrap();
        println!("SPIKE_C registry.schema (everything): {} types, {} bytes, {:.1} ms", all.as_object().unwrap().len(), all.to_string().len(), t.elapsed().as_secs_f32() * 1000.0);
        // Offline == online for the user types.
        let mut same = 0;
        let mut diff = vec![];
        for (k, v) in online.as_object().unwrap() {
            if offline.get(k) == Some(v) {
                same += 1;
            } else {
                diff.push(k.clone());
            }
        }
        println!("SPIKE_C offline vs online user types: {same} identical, {} differ {diff:?}", diff.len());

        let q = rpc(port, "world.query", json!({"data": {"components": ["bevy_ecs::name::Name", "spike_game_stub::Health"]}})).unwrap();
        println!("SPIKE_C world.query Name+Health: {} entities: {}", q.as_array().unwrap().len(), q.to_string().chars().take(220).collect::<String>());
        let hero = q.as_array().unwrap().iter().find(|r| r["components"]["bevy_ecs::name::Name"] == "hero").unwrap()["entity"].clone();
        let m = rpc(port, "world.mutate_components", json!({"entity": hero, "component": "spike_game_stub::Health", "path": ".current", "value": 10.0}));
        let g = rpc(port, "world.get_components", json!({"entity": hero, "components": ["spike_game_stub::Health", "spike_game_stub::Faction"]})).unwrap();
        println!("SPIKE_C mutate Health.current=10: {m:?}; get -> {g}");
        // The chest has a non-reflected component and an auto-registered one.
        let chest = rpc(port, "world.query", json!({"data": {"components": ["bevy_ecs::name::Name"]}, "filter": {"with": ["spike_game_stub::Chest"]}})).unwrap()[0]["entity"].clone();
        let lc = rpc(port, "world.list_components", json!({"entity": chest})).unwrap();
        println!("SPIKE_C chest components listed by BRP: {lc}");
        let gc = rpc(port, "world.get_components", json!({"entity": chest, "components": ["spike_game_stub::Chest", "spike_game_stub::Forgotten", "spike_game_stub::NotReflected"]}));
        println!("SPIKE_C get_components(Chest, Forgotten, NotReflected): {}", gc.map(|v| v.to_string()).unwrap_or_else(|e| format!("ERROR {e}")));
        let sp = rpc(port, "world.spawn_entity", json!({"components": {"spike_game_stub::Faction": {"Enemy": {"radius": 2.5}}, "spike_game_stub::Health": {"current": 1.0, "max": 2.0}}}));
        println!("SPIKE_C spawn_entity with an enum value: {sp:?}");
        let _ = child.kill();
        let _ = child.wait();
    }
}
