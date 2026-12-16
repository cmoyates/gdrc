//! A minimal in-process stub of the GDMC HTTP interface for benchmarks.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Requests served so far, by every stub server in the process.
static REQUESTS: AtomicUsize = AtomicUsize::new(0);

/// The number of requests served so far in this process.
#[must_use]
pub fn request_count() -> usize {
    REQUESTS.load(Ordering::Relaxed)
}

/// A minimal GDMC HTTP interface on `127.0.0.1`.
///
/// `GET /chunks` serves the given chunk data, `GET /blocks` stone for the box asked and `POST /command`
/// one success per command line (so `fill` commands succeed, as on a real server); every other
/// request gets `[]` (an empty result list, which the editor accepts for `PUT /blocks`). Keep-alive, one thread per
/// connection. Runs until the process exits.
#[derive(Debug)]
pub struct StubServer {
    host: String,
}

impl StubServer {
    /// Starts the server on a free port, serving `chunks` for `GET /chunks`.
    ///
    /// # Panics
    ///
    /// If it can't bind a local port.
    #[must_use]
    pub fn start(chunks: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", listener.local_addr().unwrap());
        let chunks = Arc::new(chunks);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let chunks = Arc::clone(&chunks);
                thread::spawn(move || serve(stream, &chunks));
            }
        });
        Self { host }
    }

    /// The server's URL, such as `http://127.0.0.1:1234`.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }
}

/// Serves requests on one keep-alive connection until it closes or errs.
fn serve(stream: TcpStream, chunks: &[u8]) {
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = writer;
    let mut command_results = Vec::new();
    while let Some((request_line, request_body)) = read_request(&mut reader) {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        let body: &[u8] = if request_line.starts_with("GET /chunks") {
            chunks
        } else if request_line.starts_with("OPTIONS / ") {
            br#"{"minecraftVersion": "1.21.11", "DataVersion": 4671}"#
        } else if request_line.starts_with("POST /structure") {
            br#"{"status": 1}"#
        } else if request_line.starts_with("POST /command") {
            let lines = request_body.split(|&byte| byte == b'\n').count();
            command_results.clear();
            command_results.push(b'[');
            for index in 0..lines {
                if index > 0 {
                    command_results.push(b',');
                }
                command_results.extend_from_slice(br#"{"status": 1}"#);
            }
            command_results.push(b']');
            &command_results
        } else if request_line.starts_with("GET /blocks") {
            command_results.clear();
            stone_box(&request_line, &mut command_results);
            &command_results
        } else {
            b"[]"
        };
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\n\r\n",
            body.len()
        );
        if writer.write_all(header.as_bytes()).is_err() || writer.write_all(body).is_err() {
            return;
        }
    }
}

/// Writes the `GET /blocks` answer for `request_line`: stone at every position of the box it
/// asks for (`x`, `y`, `z`, and `dx`, `dy`, `dz` counted from there, 1 by default), with state
/// and data when it asks for them, as the interface lists them (x, then y, then z).
fn stone_box(request_line: &str, out: &mut Vec<u8>) {
    let query = request_line
        .split_whitespace()
        .nth(1)
        .and_then(|target| target.split_once('?'))
        .map_or("", |(_, query)| query);
    let param = |key: &str, default: i32| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(name, _)| *name == key)
            .and_then(|(_, value)| value.parse().ok())
            .unwrap_or(default)
    };
    let axis = |origin: i32, size: i32| {
        if size >= 0 {
            origin..origin.saturating_add(size)
        } else {
            origin.saturating_add(size)..origin
        }
    };
    let extras: &[u8] = if query.contains("includeState=True") {
        br#", "state": {}, "data": "{}"}"#
    } else {
        b"}"
    };
    out.push(b'[');
    for x in axis(param("x", 0), param("dx", 1)) {
        for y in axis(param("y", 0), param("dy", 1)) {
            for z in axis(param("z", 0), param("dz", 1)) {
                if out.len() > 1 {
                    out.push(b',');
                }
                write!(
                    out,
                    r#"{{"x": {x}, "y": {y}, "z": {z}, "id": "minecraft:stone""#
                )
                .ok();
                out.extend_from_slice(extras);
            }
        }
    }
    out.push(b']');
}

/// Reads one request; returns its request line and body.
fn read_request(reader: &mut BufReader<TcpStream>) -> Option<(String, Vec<u8>)> {
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).ok()? == 0 {
        return None;
    }
    let mut content_length: u64 = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse().ok()?;
        }
    }
    let mut body = Vec::new();
    reader
        .by_ref()
        .take(content_length)
        .read_to_end(&mut body)
        .ok()?;
    Some((request_line, body))
}
