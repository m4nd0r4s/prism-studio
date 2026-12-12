//! The little HTTP/1.1 that SLP needs: one request per connection, a JSON body, and a server-sent
//! event stream. Not a general HTTP library: it reads what the protocol sends and nothing else.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// The biggest body or header block read from a peer.
pub const MAX_BODY: usize = 16 * 1024 * 1024;

/// A request as the server reads it.
#[derive(Debug)]
pub struct Request {
    pub method: String,
    /// The path without the query.
    pub path: String,
    pub query: HashMap<String, String>,
    /// Header names in lower case.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

/// A response as the client reads it.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

fn read_line(r: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed"));
    }
    if line.len() > 64 * 1024 {
        return Err(bad("header line too long"));
    }
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn read_headers(r: &mut impl BufRead) -> io::Result<HashMap<String, String>> {
    let mut headers = HashMap::new();
    for _ in 0..100 {
        let line = read_line(r)?;
        if line.is_empty() {
            return Ok(headers);
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    Err(bad("too many headers"))
}

fn decode_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (p.to_string(), String::new()),
        })
        .collect()
}

/// Reads one request.
pub fn read_request(r: &mut impl BufRead) -> io::Result<Request> {
    let line = read_line(r)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or_else(|| bad("no method"))?.to_string();
    let target = parts.next().ok_or_else(|| bad("no target"))?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), decode_query(q)),
        None => (target.to_string(), HashMap::new()),
    };
    let headers = read_headers(r)?;
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return Err(bad("body too long"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok(Request {
        method,
        path,
        query,
        headers,
        body,
    })
}

/// Writes a complete response and asks the peer to close.
pub fn write_response(
    w: &mut impl Write,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    write!(
        w,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    )?;
    w.write_all(body)?;
    w.flush()
}

/// The head of an event stream.
pub fn write_stream_head(w: &mut impl Write) -> io::Result<()> {
    w.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
    )?;
    w.flush()
}

/// One server-sent event.
pub fn write_event(w: &mut impl Write, topic: &str, data: &str) -> io::Result<()> {
    write!(w, "event: {topic}\ndata: {data}\n\n")?;
    w.flush()
}

/// A comment line: keeps the stream alive and shows the reader the writer is.
pub fn write_heartbeat(w: &mut impl Write) -> io::Result<()> {
    w.write_all(b": ping\n\n")?;
    w.flush()
}

/// Reads the status line and the headers of a response (a stream's body is read by the caller).
pub fn read_response_head(r: &mut impl BufRead) -> io::Result<(u16, HashMap<String, String>)> {
    let line = read_line(r)?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| bad("bad status line"))?;
    Ok((status, read_headers(r)?))
}

/// Reads a complete response: a `Content-Length` body, a chunked one, or everything until the peer
/// closes.
pub fn read_response(r: &mut impl BufRead) -> io::Result<Response> {
    let (status, headers) = read_response_head(r)?;
    let mut body = Vec::new();
    if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.eq_ignore_ascii_case("chunked"))
    {
        loop {
            let size_line = read_line(r)?;
            let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16)
                .map_err(|_| bad("bad chunk size"))?;
            if size == 0 {
                // the trailer, if any, ends with an empty line
                while !read_line(r).unwrap_or_default().is_empty() {}
                break;
            }
            if body.len() + size > MAX_BODY {
                return Err(bad("body too long"));
            }
            let start = body.len();
            body.resize(start + size, 0);
            r.read_exact(&mut body[start..])?;
            read_line(r)?; // the CRLF after the chunk
        }
    } else if let Some(len) = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
    {
        if len > MAX_BODY {
            return Err(bad("body too long"));
        }
        body.resize(len, 0);
        r.read_exact(&mut body)?;
    } else {
        r.take(MAX_BODY as u64).read_to_end(&mut body)?;
    }
    Ok(Response {
        status,
        headers,
        body,
    })
}

/// POSTs `body` to `127.0.0.1:port` and reads the answer. One connection per call.
pub fn post(
    port: u16,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> io::Result<Response> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, timeout)?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    s.set_nodelay(true).ok();
    let mut head = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes())?;
    s.write_all(body)?;
    s.flush()?;
    read_response(&mut BufReader::new(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_request_with_a_query_and_a_body() {
        let raw = b"POST /watch?topics=log,profile&log=4 HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer t\r\nContent-Length: 2\r\n\r\n{}";
        let r = read_request(&mut BufReader::new(&raw[..])).unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/watch");
        assert_eq!(r.query["topics"], "log,profile");
        assert_eq!(r.headers["authorization"], "Bearer t");
        assert_eq!(r.body, b"{}");
    }

    #[test]
    fn reads_a_chunked_response() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let r = read_response(&mut BufReader::new(&raw[..])).unwrap();
        assert_eq!((r.status, r.body.as_slice()), (200, &b"hello world"[..]));
    }

    #[test]
    fn reads_a_response_until_the_peer_closes() {
        let raw = b"HTTP/1.1 200 OK\r\n\r\nbody";
        let r = read_response(&mut BufReader::new(&raw[..])).unwrap();
        assert_eq!(r.body, b"body");
    }

    #[test]
    fn refuses_a_body_that_is_too_long() {
        let raw = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        assert!(read_request(&mut BufReader::new(raw.as_bytes())).is_err());
    }
}
