//! The Studio's end of the link: JSON-RPC calls and the event stream.

use std::io::{self, BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};

use crate::http;
use crate::model::{AssetReloaded, Hello, LogEvent, Sample};

/// Why a call failed.
#[derive(Debug)]
pub enum ClientError {
    /// The socket: refused, reset, timed out. A refused connection means the game ended.
    Io(io::Error),
    /// The server answered with a status that is not 200 (401: the token is wrong).
    Status(u16),
    /// The server answered with a JSON-RPC error.
    Rpc { code: i64, message: String },
    /// The answer was not what the protocol says.
    Protocol(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Io(e) => write!(f, "{e}"),
            ClientError::Status(s) => write!(f, "HTTP {s}"),
            ClientError::Rpc { code, message } => write!(f, "{message} ({code})"),
            ClientError::Protocol(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<io::Error> for ClientError {
    fn from(e: io::Error) -> Self {
        ClientError::Io(e)
    }
}

/// A connection target: the port and the token the Studio passed to the game.
#[derive(Clone, Debug)]
pub struct Client {
    pub port: u16,
    pub token: String,
}

impl Client {
    pub fn new(port: u16, token: impl Into<String>) -> Self {
        Self {
            port,
            token: token.into(),
        }
    }

    /// One JSON-RPC call.
    pub fn call(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ClientError> {
        let mut req = json!({"jsonrpc": "2.0", "id": 1, "method": method});
        if !params.is_null() {
            req["params"] = params;
        }
        let auth = format!("Bearer {}", self.token);
        let resp = http::post(
            self.port,
            &[("Authorization", &auth)],
            req.to_string().as_bytes(),
            timeout,
        )?;
        if resp.status != 200 {
            return Err(ClientError::Status(resp.status));
        }
        let v: Value =
            serde_json::from_slice(&resp.body).map_err(|e| ClientError::Protocol(e.to_string()))?;
        if let Some(err) = v.get("error") {
            return Err(ClientError::Rpc {
                code: err.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            });
        }
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    }

    /// `prism.hello`.
    pub fn hello(&self, timeout: Duration) -> Result<Hello, ClientError> {
        let v = self.call("prism.hello", Value::Null, timeout)?;
        Hello::from_json(&v).ok_or_else(|| ClientError::Protocol(format!("not a hello: {v}")))
    }

    /// Opens the event stream. `query` is the part after `?` (`topics=log,profile&tail=1`).
    pub fn watch(&self, query: &str) -> Result<Watch, ClientError> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
        s.set_nodelay(true).ok();
        io::Write::write_all(
            &mut s,
            format!(
                "GET /watch?{query} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nAccept: text/event-stream\r\n\r\n",
                self.port, self.token
            )
            .as_bytes(),
        )?;
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut r = BufReader::new(s);
        let (status, _) = http::read_response_head(&mut r)?;
        if status != 200 {
            return Err(ClientError::Status(status));
        }
        r.get_ref()
            .set_read_timeout(Some(Duration::from_millis(1500)))?;
        Ok(Watch {
            r,
            line: String::new(),
            event: String::new(),
            data: String::new(),
        })
    }
}

/// An event of the stream.
#[derive(Clone, Debug, PartialEq)]
pub enum WatchItem {
    /// The sequence number and the event.
    Log(u64, LogEvent),
    Profile(Sample),
    Asset(AssetReloaded),
}

/// What [`Watch::next`] found.
#[derive(Debug, PartialEq)]
pub enum Next {
    Item(WatchItem),
    /// Nothing for 1.5 s (the server sends a heartbeat every 0.7 s, so a few of these in a row mean
    /// it is gone).
    Idle,
    /// The server closed the stream.
    Closed,
}

/// An open event stream.
pub struct Watch {
    r: BufReader<TcpStream>,
    line: String,
    event: String,
    data: String,
}

impl Watch {
    pub fn read_next(&mut self) -> io::Result<Next> {
        loop {
            match self.r.read_line(&mut self.line) {
                Ok(0) => return Ok(Next::Closed),
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(Next::Idle);
                }
                Err(e) => return Err(e),
            }
            if !self.line.ends_with('\n') {
                continue; // a partial line: the rest comes next
            }
            let line = std::mem::take(&mut self.line);
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                let (event, data) = (
                    std::mem::take(&mut self.event),
                    std::mem::take(&mut self.data),
                );
                if event.is_empty() {
                    continue;
                }
                if let Some(item) = decode(&event, &data) {
                    return Ok(Next::Item(item));
                }
            } else if let Some(rest) = line.strip_prefix("event:") {
                self.event = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("data:") {
                self.data.push_str(rest.trim_start());
            }
            // comments (": ping") fall through
        }
    }
}

fn decode(event: &str, data: &str) -> Option<WatchItem> {
    let v: Value = serde_json::from_str(data).ok()?;
    match event {
        "log" => Some(WatchItem::Log(
            v.get("seq").and_then(Value::as_u64).unwrap_or(0),
            LogEvent::from_json(&v)?,
        )),
        "profile" => Some(WatchItem::Profile(Sample::from_json(&v)?)),
        "asset" => Some(WatchItem::Asset(AssetReloaded::from_json(&v)?)),
        _ => None,
    }
}

impl Read for Watch {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.r.read(buf)
    }
}
