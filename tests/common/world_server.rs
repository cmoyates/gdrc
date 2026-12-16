//! A stateful fake GDMC HTTP interface for editor tests: a world model that answers
//! `GET /blocks` for any box and applies `PUT /blocks`, recording every request.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use glam::IVec3;
use serde_json::{Value, json};

/// The block ID at a position the server has not been told about.
pub type Terrain = fn(IVec3) -> &'static str;

#[derive(Debug, Default)]
struct World {
    /// Blocks placed with `PUT /blocks`, by position.
    placed: HashMap<IVec3, String>,
    /// Every request: method and path (with query).
    requests: Vec<String>,
    /// Blocks sent with `PUT /blocks`, counting repeats.
    blocks_put: usize,
}

/// A fake interface on `127.0.0.1` over a world of `terrain` plus the blocks placed so far.
///
/// - `GET /blocks?x&y&z[&dx&dy&dz]`: every position in the box (sizes count from the origin,
///   negative sizes count down from it, excluding it), with `"state": {}` when asked.
/// - `PUT /blocks`: applies the blocks, answers one success each.
/// - anything else: `[]`.
#[derive(Debug, Clone)]
pub struct WorldServer {
    host: String,
    world: Arc<Mutex<World>>,
}

impl WorldServer {
    /// Starts a server on a free port.
    ///
    /// # Panics
    ///
    /// If it can't bind a local port.
    #[must_use]
    pub fn start(terrain: Terrain) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", listener.local_addr().unwrap());
        let world = Arc::new(Mutex::new(World::default()));
        let shared = Arc::clone(&world);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let world = Arc::clone(&shared);
                thread::spawn(move || serve(stream, terrain, &world));
            }
        });
        Self { host, world }
    }

    /// The server's URL.
    #[must_use]
    pub fn host(&self) -> String {
        self.host.clone()
    }

    /// The blocks placed so far, sorted by position.
    #[must_use]
    pub fn placed(&self) -> Vec<(IVec3, String)> {
        let mut placed: Vec<(IVec3, String)> = self
            .world
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .placed
            .iter()
            .map(|(p, id)| (*p, id.clone()))
            .collect();
        placed.sort_by_key(|(p, _)| p.to_array());
        placed
    }

    /// The requests so far (`"GET /blocks?..."`).
    #[must_use]
    pub fn requests(&self) -> Vec<String> {
        self.world
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .requests
            .clone()
    }

    /// The blocks sent with `PUT /blocks` so far, counting repeats.
    #[must_use]
    pub fn blocks_put(&self) -> usize {
        self.world
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .blocks_put
    }

    /// The number of `GET /blocks` requests so far.
    #[must_use]
    pub fn block_reads(&self) -> usize {
        self.requests()
            .iter()
            .filter(|request| request.starts_with("GET /blocks"))
            .count()
    }
}

/// The positions of a `GET /blocks` box along one axis.
fn axis(origin: i32, size: i32) -> std::ops::Range<i32> {
    if size >= 0 {
        origin..origin.checked_add(size).unwrap()
    } else {
        origin.checked_add(size).unwrap()..origin
    }
}

fn get_blocks(
    query: &HashMap<&str, i32>,
    with_state: bool,
    terrain: Terrain,
    world: &World,
) -> Value {
    let get = |key: &str, default: i32| query.get(key).copied().unwrap_or(default);
    let origin = IVec3::new(get("x", 0), get("y", 0), get("z", 0));
    let mut entries = Vec::new();
    for x in axis(origin.x, get("dx", 1)) {
        for y in axis(origin.y, get("dy", 1)) {
            for z in axis(origin.z, get("dz", 1)) {
                let position = IVec3::new(x, y, z);
                let id = world
                    .placed
                    .get(&position)
                    .cloned()
                    .unwrap_or_else(|| terrain(position).to_owned());
                entries.push(if with_state {
                    json!({"x": x, "y": y, "z": z, "id": id, "state": {}})
                } else {
                    json!({"x": x, "y": y, "z": z, "id": id})
                });
            }
        }
    }
    Value::Array(entries)
}

fn put_blocks(body: &[u8], world: &mut World) -> Value {
    let blocks: Vec<Value> = serde_json::from_slice(body).unwrap_or_default();
    let int = |block: &Value, key: &str| {
        block[key]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or_default()
    };
    for block in &blocks {
        let position = IVec3::new(int(block, "x"), int(block, "y"), int(block, "z"));
        let id = block["id"].as_str().unwrap_or_default().to_owned();
        world.placed.insert(position, id);
        world.blocks_put = world.blocks_put.saturating_add(1);
    }
    Value::Array(blocks.iter().map(|_| json!({"status": 1})).collect())
}

/// Records the request and answers it.
fn respond(
    method: &str,
    target: &str,
    body: &[u8],
    terrain: Terrain,
    world: &Mutex<World>,
) -> Value {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut world = world.lock().unwrap_or_else(PoisonError::into_inner);
    world.requests.push(format!("{method} {target}"));
    let response = match (method, path) {
        ("GET", "/blocks") => {
            let pairs: Vec<(&str, &str)> = query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .collect();
            let ints = pairs
                .iter()
                .filter_map(|(key, value)| Some((*key, value.parse().ok()?)))
                .collect();
            let with_state = pairs.contains(&("includeState", "True"));
            get_blocks(&ints, with_state, terrain, &world)
        }
        ("PUT", "/blocks") => put_blocks(body, &mut world),
        _ => json!([]),
    };
    drop(world);
    response
}

fn serve(stream: TcpStream, terrain: Terrain, world: &Mutex<World>) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    while let Some((request_line, body)) = read_request(&mut reader) {
        let mut parts = request_line.split_whitespace();
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let response = respond(method, target, &body, terrain, world);
        let body = response.to_string();
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n",
            body.len()
        );
        if writer.write_all(header.as_bytes()).is_err()
            || writer.write_all(body.as_bytes()).is_err()
        {
            return;
        }
    }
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
    Some((request_line.trim_end().to_owned(), body))
}
