//! A minimal in-process stub of the GDMC HTTP interface for benchmarks.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;

/// A minimal GDMC HTTP interface on `127.0.0.1`.
///
/// `GET /chunks` serves the given chunk data and `GET /blocks` one stone block; every other
/// request gets `[]` (an empty result list, which the editor accepts for `PUT /blocks` and
/// commands). Keep-alive, one thread per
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
    while let Some(request_line) = read_request(&mut reader) {
        let body: &[u8] = if request_line.starts_with("GET /chunks") {
            chunks
        } else if request_line.starts_with("OPTIONS / ") {
            br#"{"minecraftVersion": "1.21.11", "DataVersion": 4671}"#
        } else if request_line.starts_with("POST /structure") {
            br#"{"status": 1}"#
        } else if request_line.starts_with("GET /blocks") {
            br#"[{"x": 0, "y": 0, "z": 0, "id": "minecraft:stone", "state": {}, "data": "{}"}]"#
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

/// Reads one request (discarding its body); returns its request line.
fn read_request(reader: &mut BufReader<TcpStream>) -> Option<String> {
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
    std::io::copy(
        &mut reader.by_ref().take(content_length),
        &mut std::io::sink(),
    )
    .ok()?;
    Some(request_line)
}
