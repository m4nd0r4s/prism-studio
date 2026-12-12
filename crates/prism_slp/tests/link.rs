//! The server and the client against each other, over real loopback sockets.

use std::sync::Arc;
use std::time::Duration;

use prism_slp::*;
use serde_json::{Value, json};

const T: Duration = Duration::from_secs(5);

fn hello() -> Hello {
    Hello {
        slp: PROTOCOL,
        game: "fixture".into(),
        pid: std::process::id(),
        bevy: "0.20".into(),
        prism: None,
        project_path: "/p".into(),
        capabilities: vec!["logs".into()],
        schema_hash: None,
        started_ms: unix_ms(),
    }
}

fn start(hub: &Arc<Hub>, proxy: Option<u16>) -> (Server, Client) {
    hub.set_hello(hello());
    let handler: Handler = Arc::new(|m, p| match m {
        "prism.echo" => Some(Ok(p.clone())),
        "prism.fail" => Some(Err(RpcError::invalid_params("nope"))),
        _ => None,
    });
    let token = new_token();
    let server = Server::start(
        ServerConfig {
            port: 0,
            token: token.clone(),
            proxy_port: proxy,
        },
        hub.clone(),
        handler,
    )
    .unwrap();
    let client = Client::new(server.port(), token);
    (server, client)
}

#[test]
fn hello_ping_and_a_handler_method_answer() {
    let hub = Arc::new(Hub::new());
    let (_s, c) = start(&hub, None);
    let h = c.hello(T).unwrap();
    assert_eq!((h.slp, h.game.as_str()), (1, "fixture"));
    assert_eq!(
        c.call("prism.ping", Value::Null, T).unwrap()["ok"],
        json!(true)
    );
    assert_eq!(
        c.call("prism.echo", json!({"a": 1}), T).unwrap(),
        json!({"a": 1})
    );
    match c.call("prism.fail", Value::Null, T) {
        Err(ClientError::Rpc { code, message }) => {
            assert_eq!((code, message.as_str()), (-32602, "nope"))
        }
        other => panic!("{other:?}"),
    }
    match c.call("prism.nothing", Value::Null, T) {
        Err(ClientError::Rpc { code, .. }) => assert_eq!(code, -32601),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_wrong_or_missing_token_is_refused_and_nothing_is_answered() {
    let hub = Arc::new(Hub::new());
    let (s, c) = start(&hub, None);
    let bad = Client::new(s.port(), "wrong");
    assert!(matches!(bad.hello(T), Err(ClientError::Status(401))));
    assert!(matches!(
        bad.watch("topics=log"),
        Err(ClientError::Status(401))
    ));
    // no header at all
    let r = prism_slp::http::post(
        s.port(),
        &[],
        br#"{"jsonrpc":"2.0","id":1,"method":"prism.hello"}"#,
        T,
    )
    .unwrap();
    assert_eq!(r.status, 401);
    // the right token still works, and the X-Prism-Token form too
    assert!(c.hello(T).is_ok());
    let r = prism_slp::http::post(
        s.port(),
        &[("X-Prism-Token", &c.token)],
        br#"{"jsonrpc":"2.0","id":1,"method":"prism.ping"}"#,
        T,
    )
    .unwrap();
    assert_eq!(r.status, 200);
}

#[test]
fn the_stream_delivers_the_backlog_then_what_comes_next() {
    let hub = Arc::new(Hub::new());
    hub.log(LogEvent::new(Level::Info, "game", "before the Studio came"));
    let (_s, c) = start(&hub, None);
    let mut w = c.watch("topics=log,profile,asset").unwrap();
    let mut next = || loop {
        match w.read_next().unwrap() {
            Next::Item(i) => return i,
            Next::Idle => continue,
            Next::Closed => panic!("closed"),
        }
    };
    let WatchItem::Log(_, e) = next() else {
        panic!()
    };
    assert_eq!(e.message, "before the Studio came");
    let mut e2 = LogEvent::new(Level::Error, "game::x", "boom");
    e2.file = Some("src/x.rs".into());
    e2.line = Some(9);
    hub.log(e2.clone());
    hub.profile(Sample {
        frame: 3,
        fps: 59.0,
        ..Default::default()
    });
    hub.asset_reloaded(AssetReloaded {
        ts_ms: 1,
        path: "a.ron".into(),
        kind: "Mat".into(),
    });
    let mut got = [next(), next(), next()];
    got.sort_by_key(|i| match i {
        WatchItem::Log(..) => 0,
        WatchItem::Profile(_) => 1,
        WatchItem::Asset(_) => 2,
    });
    assert!(matches!(&got[0], WatchItem::Log(_, e) if *e == e2));
    assert!(matches!(&got[1], WatchItem::Profile(s) if s.frame == 3));
    assert!(matches!(&got[2], WatchItem::Asset(a) if a.path == "a.ron"));
    assert_eq!(hub.watchers(), 1);
}

#[test]
fn tail_skips_the_backlog_and_an_idle_stream_says_so() {
    let hub = Arc::new(Hub::new());
    hub.log(LogEvent::new(Level::Info, "game", "old"));
    let (_s, c) = start(&hub, None);
    let mut w = c.watch("topics=log&tail=1").unwrap();
    // the heartbeat comes every 0.7 s and is not an item: with the read timeout at 1.5 s the first
    // call may be Idle or may already see the next event
    hub.log(LogEvent::new(Level::Info, "game", "new"));
    loop {
        match w.read_next().unwrap() {
            Next::Item(WatchItem::Log(_, e)) => {
                assert_eq!(e.message, "new");
                break;
            }
            Next::Item(_) => {}
            Next::Idle => {}
            Next::Closed => panic!("closed"),
        }
    }
}

#[test]
fn a_stopped_server_refuses_connections_quickly() {
    let hub = Arc::new(Hub::new());
    let (mut s, c) = start(&hub, None);
    assert!(c.hello(T).is_ok());
    s.stop();
    let t = std::time::Instant::now();
    assert!(matches!(c.hello(T), Err(ClientError::Io(_))));
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[test]
fn methods_that_are_not_prism_go_to_the_brp_port_through_the_token() {
    // a fake BRP server: answers every POST with its own body
    let brp = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let brp_port = brp.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in brp.incoming().flatten() {
            let mut r = std::io::BufReader::new(conn.try_clone().unwrap());
            let req = prism_slp::http::read_request(&mut r).unwrap();
            let v: Value = serde_json::from_slice(&req.body).unwrap();
            let body = json!({"jsonrpc": "2.0", "id": v["id"], "result": {"brp_saw": v["method"]}});
            let mut w = conn;
            prism_slp::http::write_response(
                &mut w,
                200,
                "application/json",
                body.to_string().as_bytes(),
            )
            .unwrap();
        }
    });
    let hub = Arc::new(Hub::new());
    let (s, c) = start(&hub, Some(brp_port));
    assert_eq!(
        c.call("world.query", json!({}), T).unwrap(),
        json!({"brp_saw": "world.query"})
    );
    // without the token the BRP port stays closed to the caller
    let bad = Client::new(s.port(), "no");
    assert!(matches!(
        bad.call("world.query", json!({}), T),
        Err(ClientError::Status(401))
    ));
}

#[test]
fn recent_logs_are_a_method_too() {
    let hub = Arc::new(Hub::new());
    for i in 0..5 {
        hub.log(LogEvent::new(Level::Info, "g", format!("m{i}")));
    }
    let (_s, c) = start(&hub, None);
    let v = c.call("prism.log.recent", json!({"n": 2}), T).unwrap();
    let msgs: Vec<_> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["message"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(msgs, ["m3", "m4"]);
}

#[test]
fn tokens_differ_and_the_env_reads_back() {
    assert_ne!(new_token(), new_token());
    assert_eq!(new_token().len(), 32);
    assert_ne!(free_port(), 0);
}
