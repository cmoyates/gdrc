//! Direct wrappers for the endpoints of the GDMC HTTP interface (port of `gdpc.interface`).
//!
//! These are low-level; the higher-level `Editor` is usually more convenient. GDPC's module-level
//! functions take `retries`, `timeout` and `host` on every call; here those live in a [`Client`].
//!
//! Requests match GDPC's on the wire: the same query parameters in the same order (booleans
//! spelled `True`/`False`, as Python's `requests` sends them), the same headers that matter
//! (`Accept`, `Accept-Encoding`) and the same bodies. Like `requests`, responses with
//! `Content-Encoding: gzip` or `deflate` are decompressed.

use std::fmt::{Display, Write as _};
use std::io::Read as _;
use std::thread;
use std::time::Duration;

use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use glam::{BVec2, IVec2, IVec3};
use ndarray::Array2;
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use crate::block::{Block, BlockStates};
use crate::error::OverflowError;
use crate::minecraft_tools::python_json_string;
use crate::nbt_tools::python_str_repr;
use crate::utils::with_retries;
use crate::vector_tools::{Box, Rotation};

/// The default host of the GDMC HTTP interface.
pub const DEFAULT_HOST: &str = "http://localhost:9000";

/// GDPC's project URL, used in the connection error message.
const GDPC_URL: &str = "https://github.com/avdstaaij/gdpc";

/// Delay before retrying a request that failed to connect.
const RETRY_DELAY: Duration = Duration::from_secs(3);

/// An error communicating with the GDMC HTTP interface (GDPC: `InterfaceError` and its
/// subclasses).
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum InterfaceError {
    /// Could not connect to the interface (GDPC: `InterfaceConnectionError`).
    #[error(
        "Could not connect to the GDMC HTTP interface at {host}.\nTo use GDPC, you need to use a \
         \"backend\" that provides the GDMC HTTP interface.\nFor example, by running Minecraft \
         with the GDMC HTTP mod installed.\nSee {GDPC_URL}/README.md for more information."
    )]
    Connection {
        /// The scheme and authority of the host, such as `http://localhost:9000`.
        host: String,
        /// The underlying error.
        #[source]
        source: ureq::Error,
    },
    /// The interface reported an internal server error, status 500 (GDPC:
    /// `InterfaceInternalError`).
    #[error("The GDMC HTTP interface reported an internal server error (500)")]
    Internal,
    /// The build area is not set (GDPC: `BuildAreaNotSetError`).
    #[error(
        "Failed to get the build area.\nMake sure to set the build area with /buildarea set \
         in-game (/setbuildarea before GDMC HTTP Interface 1.8).\nFor example: /buildarea set \
         ~0 0 ~0 ~128 255 ~128"
    )]
    BuildAreaNotSet,
    /// The response could not be decoded or did not have the expected shape (in GDPC, a
    /// `JSONDecodeError`, `KeyError` or `TypeError`).
    #[error("unexpected response from the GDMC HTTP interface: {0}")]
    InvalidResponse(String),
    /// Any other HTTP error, such as a timeout (in GDPC, a `requests` exception).
    #[error(transparent)]
    Http(ureq::Error),
    /// A coordinate computation overflowed.
    #[error(transparent)]
    Overflow(#[from] OverflowError),
}

/// How placing blocks or structures triggers block updates.
///
/// See the [GDMC HTTP API documentation](https://github.com/Niels-NTG/gdmc_http_interface/blob/master/docs/Endpoints.md#-place-blocks-put-blocks).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BlockUpdates {
    /// GDPC: `doBlockUpdates` and `spawnDrops`.
    Flags {
        /// Whether to update neighboring blocks.
        do_block_updates: bool,
        /// Whether blocks that are replaced drop items.
        spawn_drops: bool,
    },
    /// GDPC: `customFlags`, a string of bits such as `"0100011"`.
    Custom(String),
}

impl Default for BlockUpdates {
    /// GDPC's default: block updates on, no drops.
    fn default() -> Self {
        Self::Flags {
            do_block_updates: true,
            spawn_drops: false,
        }
    }
}

/// The result of one command from [`Client::run_command`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    /// Whether the command succeeded.
    pub success: bool,
    /// The command's return value on success (if any), or the error message on failure.
    pub message: Option<String>,
}

/// Options for [`Client::place_structure`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StructurePlacement<'a> {
    /// Mirror the structure along the x and/or z axis. Mirroring along both is a rotation by 2.
    pub mirror: Option<BVec2>,
    /// Rotation.
    pub rotate: Option<Rotation>,
    /// The pivot point for the rotation.
    pub pivot: Option<IVec3>,
    /// Whether to place the entities stored in the structure.
    pub include_entities: Option<bool>,
    /// `"overworld"`, `"the_nether"` or `"the_end"` (default overworld).
    pub dimension: Option<&'a str>,
    /// Block update behavior.
    pub updates: BlockUpdates,
}

/// Options for [`Client::get_heightmap`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HeightmapRequest<'a> {
    /// Start of the area (default: the build area).
    pub position: Option<IVec3>,
    /// Size of the area.
    pub size: Option<IVec3>,
    /// A heightmap type, such as `"WORLD_SURFACE"` (the default if `blocks` is also `None`),
    /// `"OCEAN_FLOOR"`, `"MOTION_BLOCKING"`, `"MOTION_BLOCKING_NO_LEAVES"`,
    /// `"MOTION_BLOCKING_NO_PLANTS"` or `"OCEAN_FLOOR_NO_PLANTS"`.
    pub heightmap_type: Option<&'a str>,
    /// Block IDs (or block tags) to treat as transparent, instead of a heightmap type. Air is
    /// not included by default.
    pub blocks: Option<&'a [&'a str]>,
    /// Lower limit of the calculation (only with `blocks`).
    pub y_min: Option<i32>,
    /// Upper limit of the calculation (only with `blocks`).
    pub y_max: Option<i32>,
    /// `"overworld"`, `"the_nether"` or `"the_end"` (default overworld).
    pub dimension: Option<&'a str>,
}

/// Query parameters in insertion order, encoded like Python's `urlencode` (as used by
/// `requests`). `None` values are left out, as `requests` does.
#[derive(Default)]
struct Query(Vec<(&'static str, String)>);

impl Query {
    fn push(&mut self, key: &'static str, value: impl Display) -> &mut Self {
        self.0.push((key, value.to_string()));
        self
    }

    fn push_opt(&mut self, key: &'static str, value: Option<impl Display>) -> &mut Self {
        if let Some(value) = value {
            self.push(key, value);
        }
        self
    }

    fn push_bool(&mut self, key: &'static str, value: bool) -> &mut Self {
        self.push(key, if value { "True" } else { "False" })
    }

    fn push_opt_bool(&mut self, key: &'static str, value: Option<bool>) -> &mut Self {
        if let Some(value) = value {
            self.push_bool(key, value);
        }
        self
    }

    fn push_vec3(&mut self, keys: [&'static str; 3], value: Option<IVec3>) -> &mut Self {
        if let Some(value) = value {
            self.push(keys[0], value.x)
                .push(keys[1], value.y)
                .push(keys[2], value.z);
        }
        self
    }

    fn push_updates(&mut self, updates: &BlockUpdates) -> &mut Self {
        match updates {
            BlockUpdates::Flags {
                do_block_updates,
                spawn_drops,
            } => self
                .push_bool("doBlockUpdates", *do_block_updates)
                .push_bool("spawnDrops", *spawn_drops),
            BlockUpdates::Custom(flags) => self.push("customFlags", flags),
        }
    }

    fn encode(&self) -> String {
        let pairs: Vec<String> = self
            .0
            .iter()
            .map(|(key, value)| format!("{}={}", quote_plus(key), quote_plus(value)))
            .collect();
        pairs.join("&")
    }
}

/// Python's `urllib.parse.quote_plus` with no extra safe characters.
fn quote_plus(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            byte => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// The HTTP methods the interface uses.
#[derive(Debug, Clone, Copy)]
enum Method {
    Get,
    Put,
    Post,
    Patch,
    Delete,
    Options,
}

/// A response with its body read and decompressed.
struct Response {
    status: u16,
    body: Vec<u8>,
}

impl Response {
    fn json<T: for<'de> Deserialize<'de>>(&self) -> Result<T, InterfaceError> {
        serde_json::from_slice(&self.body)
            .map_err(|error| InterfaceError::InvalidResponse(error.to_string()))
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// A connection to the GDMC HTTP interface.
#[derive(Debug, Clone)]
pub struct Client {
    host: String,
    retries: u32,
    timeout: Option<Duration>,
    agent: ureq::Agent,
}

impl Default for Client {
    /// A client for [`DEFAULT_HOST`], without retries or timeout.
    fn default() -> Self {
        Self::new(DEFAULT_HOST)
    }
}

impl Client {
    /// Creates a client for `host`, such as `"http://localhost:9000"`.
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            retries: 0,
            timeout: None,
            agent: build_agent(None),
        }
    }

    /// Sets how many times a request that fails to connect is retried (3 seconds apart).
    #[must_use]
    pub const fn with_retries(mut self, retries: u32) -> Self {
        self.retries = retries;
        self
    }

    /// Sets the timeout for each request, including reading the response.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.timeout = timeout;
        self.agent = build_agent(timeout);
        self
    }

    /// The host.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The number of retries.
    #[must_use]
    pub const fn retries(&self) -> u32 {
        self.retries
    }

    /// The timeout.
    #[must_use]
    pub const fn timeout(&self) -> Option<Duration> {
        self.timeout
    }

    fn request(
        &self,
        method: Method,
        path: &str,
        query: &Query,
        body: Option<&[u8]>,
        headers: &[(&str, &str)],
    ) -> Result<Response, InterfaceError> {
        let mut url = format!("{}{path}", self.host);
        if !query.0.is_empty() {
            url.push('?');
            url.push_str(&query.encode());
        }
        let send = || self.send(method, &url, body, headers);
        let result = with_retries(
            send,
            is_connection_error,
            self.retries,
            |_, retries_left| {
                log::warn!(
                    "HTTP request failed! I'll retry in a bit ({retries_left} retries left)."
                );
                thread::sleep(RETRY_DELAY);
            },
        );
        let mut response = result.map_err(|error| {
            if is_connection_error(&error) {
                InterfaceError::Connection {
                    host: host_root(&self.host),
                    source: error,
                }
            } else {
                InterfaceError::Http(error)
            }
        })?;

        let status = response.status().as_u16();
        if status == 500 {
            return Err(InterfaceError::Internal);
        }
        let encoding = response
            .headers()
            .get("content-encoding")
            .and_then(|value| value.to_str().ok())
            .map(str::to_ascii_lowercase);
        let raw = response
            .body_mut()
            .with_config()
            .read_to_vec()
            .map_err(InterfaceError::Http)?;
        let body = decompress(raw, encoding.as_deref())?;
        Ok(Response { status, body })
    }

    fn send(
        &self,
        method: Method,
        url: &str,
        body: Option<&[u8]>,
        headers: &[(&str, &str)],
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut accept = "*/*";
        let mut accept_encoding = "gzip, deflate";
        for &(name, value) in headers {
            match name {
                "Accept" => accept = value,
                "Accept-Encoding" => accept_encoding = value,
                _ => {}
            }
        }
        let body = body.unwrap_or_default();
        macro_rules! with_headers {
            ($builder:expr) => {
                $builder
                    .header("Accept", accept)
                    .header("Accept-Encoding", accept_encoding)
            };
        }
        match method {
            Method::Get => with_headers!(self.agent.get(url)).call(),
            Method::Put => with_headers!(self.agent.put(url)).send(body),
            Method::Post => with_headers!(self.agent.post(url)).send(body),
            Method::Patch => with_headers!(self.agent.patch(url)).send(body),
            Method::Delete => with_headers!(self.agent.delete(url))
                .force_send_body()
                .send(body),
            Method::Options => with_headers!(self.agent.options(url)).call(),
        }
    }

    /// Returns the blocks in a region, as `(position, block)` pairs.
    ///
    /// Without `size`, returns the block at `position`. Positions outside the vertical world
    /// limit have ID `"minecraft:void_air"`.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is malformed.
    pub fn get_blocks(
        &self,
        position: IVec3,
        size: Option<IVec3>,
        dimension: Option<&str>,
        include_state: bool,
        include_data: bool,
    ) -> Result<Vec<(IVec3, Block)>, InterfaceError> {
        #[derive(Deserialize)]
        struct Entry {
            x: i32,
            y: i32,
            z: i32,
            id: String,
            #[serde(default)]
            state: BlockStates,
            data: Option<String>,
        }
        let mut query = Query::default();
        query
            .push_vec3(["x", "y", "z"], Some(position))
            .push_vec3(["dx", "dy", "dz"], size);
        query.push_opt("includeState", include_state.then_some("True"));
        query.push_opt("includeData", include_data.then_some("True"));
        query.push_opt("dimension", dimension);
        let entries: Vec<Entry> = self
            .request(Method::Get, "/blocks", &query, None, &[])?
            .json()?;
        Ok(entries
            .into_iter()
            .map(|entry| {
                let data = entry.data.filter(|data| data != "{}");
                let block = Block {
                    id: Some(entry.id.into()),
                    states: entry.state,
                    data: data.map(Into::into),
                };
                (IVec3::new(entry.x, entry.y, entry.z), block)
            })
            .collect())
    }

    /// Returns the biomes in a region, as `(position, biome ID)` pairs.
    ///
    /// Positions outside the vertical world limit have an empty biome ID.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is malformed.
    pub fn get_biomes(
        &self,
        position: IVec3,
        size: Option<IVec3>,
        dimension: Option<&str>,
    ) -> Result<Vec<(IVec3, String)>, InterfaceError> {
        #[derive(Deserialize)]
        struct Entry {
            x: i32,
            y: i32,
            z: i32,
            id: String,
        }
        let mut query = Query::default();
        query
            .push_vec3(["x", "y", "z"], Some(position))
            .push_vec3(["dx", "dy", "dz"], size);
        query.push_opt("dimension", dimension);
        let entries: Vec<Entry> = self
            .request(Method::Get, "/biomes", &query, None, &[])?
            .json()?;
        Ok(entries
            .into_iter()
            .map(|e| (IVec3::new(e.x, e.y, e.z), e.id))
            .collect())
    }

    /// Places blocks. Returns one result per block: `Ok(1)` if the block changed, `Ok(0)` if it
    /// already was that block, or `Err(message)` if placement failed.
    ///
    /// Blocks without an ID ("nothing" blocks) are not allowed. Block data is sent the way GDPC
    /// sends it: as a Python `repr` string, which the interface accepts.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is malformed.
    pub fn place_blocks<'b>(
        &self,
        blocks: impl IntoIterator<Item = (IVec3, &'b Block)>,
        dimension: Option<&str>,
        updates: &BlockUpdates,
    ) -> Result<Vec<Result<i64, String>>, InterfaceError> {
        let body = place_blocks_body(blocks);
        let mut query = Query::default();
        query.push_opt("dimension", dimension).push_updates(updates);
        let results: Vec<Value> = self
            .request(Method::Put, "/blocks", &query, Some(body.as_bytes()), &[])?
            .json()?;
        results
            .iter()
            .map(|entry| {
                entry.get("message").map_or_else(
                    || python_int(entry.get("status")).map(Ok),
                    |message| Ok(Err(python_str(message))),
                )
            })
            .collect()
    }

    /// Runs one or more Minecraft commands (separated by newlines), without the leading `/`.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is malformed.
    pub fn run_command(
        &self,
        command: &str,
        dimension: Option<&str>,
    ) -> Result<Vec<CommandResult>, InterfaceError> {
        let mut query = Query::default();
        query.push_opt("dimension", dimension);
        let response = self.request(
            Method::Post,
            "/command",
            &query,
            Some(command.as_bytes()),
            &[],
        )?;
        let results: Vec<Value> = response.json()?;
        results
            .iter()
            .map(|entry| {
                let status = entry.get("status").ok_or_else(|| missing_key("status"))?;
                let message = entry
                    .get("message")
                    .filter(|m| !m.is_null())
                    .map(python_str);
                Ok(CommandResult {
                    success: python_truthy(status),
                    message,
                })
            })
            .collect()
    }

    /// Returns the build area set with `/buildarea set` (`/setbuildarea` before GDMC HTTP
    /// Interface 1.8) in-game.
    ///
    /// # Errors
    ///
    /// Returns [`InterfaceError::BuildAreaNotSet`] if no build area is set, or another error if
    /// the request fails or the response is malformed.
    pub fn get_build_area(&self) -> Result<Box, InterfaceError> {
        let response = self.request(Method::Get, "/buildarea", &Query::default(), None, &[])?;
        if response.status >= 400 {
            return Err(InterfaceError::BuildAreaNotSet);
        }
        let json: Value = response.json()?;
        if json.as_f64() == Some(-1.0) {
            return Err(InterfaceError::BuildAreaNotSet);
        }
        let coordinate = |key: &str| -> Result<i32, InterfaceError> {
            let value = json.get(key).ok_or_else(|| missing_key(key))?;
            value
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| InterfaceError::InvalidResponse(format!("{key} is not an integer")))
        };
        let from = IVec3::new(
            coordinate("xFrom")?,
            coordinate("yFrom")?,
            coordinate("zFrom")?,
        );
        let to = IVec3::new(coordinate("xTo")?, coordinate("yTo")?, coordinate("zTo")?);
        Ok(Box::between(from, to)?)
    }

    fn get_chunks(
        &self,
        position: IVec2,
        size: Option<IVec2>,
        dimension: Option<&str>,
        accept: &str,
    ) -> Result<Response, InterfaceError> {
        let mut query = Query::default();
        query.push("x", position.x).push("z", position.y);
        query
            .push_opt("dx", size.map(|size| size.x))
            .push_opt("dz", size.map(|size| size.y));
        query.push_opt("dimension", dimension);
        self.request(Method::Get, "/chunks", &query, None, &[("Accept", accept)])
    }

    /// Returns chunk data in a human-readable (SNBT) form.
    ///
    /// `position` is in chunk coordinates; `size` is the number of chunks along x and z
    /// (default 1). On an error the interface reports, returns its error message instead.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails.
    pub fn get_chunks_text(
        &self,
        position: IVec2,
        size: Option<IVec2>,
        dimension: Option<&str>,
    ) -> Result<String, InterfaceError> {
        Ok(self
            .get_chunks(position, size, dimension, "text/plain")?
            .text())
    }

    /// Returns raw chunk data (gzip-compressed NBT, GDPC: `getChunks(asBytes=True)`).
    ///
    /// `position` is in chunk coordinates; `size` is the number of chunks along x and z
    /// (default 1). On an error the interface reports, returns its error message instead.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails.
    pub fn get_chunks_bytes(
        &self,
        position: IVec2,
        size: Option<IVec2>,
        dimension: Option<&str>,
    ) -> Result<Vec<u8>, InterfaceError> {
        Ok(self
            .get_chunks(position, size, dimension, "application/octet-stream")?
            .body)
    }

    /// Places a structure in the Minecraft structure file format (NBT bytes, as from
    /// [`get_structure`](Self::get_structure) or [`NbtFile::to_bytes`](crate::nbt::NbtFile::to_bytes)).
    /// Returns the interface's JSON response.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is not JSON.
    pub fn place_structure(
        &self,
        structure_data: &[u8],
        position: IVec3,
        options: &StructurePlacement<'_>,
    ) -> Result<Value, InterfaceError> {
        let mut rotate = options.rotate.unwrap_or_default();
        let mirror = match options.mirror {
            Some(BVec2 { x: true, y: true }) => {
                rotate = rotate.then(Rotation::Half);
                None
            }
            Some(BVec2 { x: true, y: false }) => Some("x"),
            Some(BVec2 { x: false, y: true }) => Some("z"),
            _ => None,
        };
        let mut query = Query::default();
        query.push_vec3(["x", "y", "z"], Some(position));
        query
            .push_opt("mirror", mirror)
            .push("rotate", rotate.quarter_turns());
        query.push_vec3(["pivotx", "pivoty", "pivotz"], options.pivot);
        query.push_opt("dimension", options.dimension);
        query.push_opt_bool("entities", options.include_entities);
        query.push_updates(&options.updates);
        self.request(
            Method::Post,
            "/structure",
            &query,
            Some(structure_data),
            &[],
        )?
        .json()
    }

    /// Returns a region in the Minecraft structure file format (NBT bytes).
    ///
    /// If `compressed`, asks for gzip-compressed data. Like GDPC, other requests also accept
    /// gzip, and a response the server marks as compressed is decompressed.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails.
    pub fn get_structure(
        &self,
        position: IVec3,
        size: IVec3,
        dimension: Option<&str>,
        include_entities: Option<bool>,
        compressed: bool,
    ) -> Result<Vec<u8>, InterfaceError> {
        let mut query = Query::default();
        query.push_vec3(["x", "y", "z"], Some(position));
        query.push_vec3(["dx", "dy", "dz"], Some(size));
        query.push_opt("dimension", dimension);
        query.push_opt_bool("entities", include_entities);
        let headers: &[(&str, &str)] = if compressed {
            &[("Accept-Encoding", "gzip")]
        } else {
            &[]
        };
        Ok(self
            .request(Method::Get, "/structure", &query, None, headers)?
            .body)
    }

    /// Returns a heightmap, indexed `[x, z]`.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is not a rectangular array of
    /// integers.
    pub fn get_heightmap(
        &self,
        request: &HeightmapRequest<'_>,
    ) -> Result<Array2<i32>, InterfaceError> {
        let heightmap_type = if request.blocks.is_some() {
            request.heightmap_type
        } else {
            request.heightmap_type.or(Some("WORLD_SURFACE"))
        };
        let (blocks, y_bounds) = request.blocks.map_or_else(
            || (String::new(), String::new()),
            |blocks| {
                let bound = |bound: Option<i32>| bound.map_or_else(String::new, |b| b.to_string());
                (
                    blocks.join(","),
                    format!("{}..{}", bound(request.y_min), bound(request.y_max)),
                )
            },
        );
        let mut query = Query::default();
        query
            .push_opt("type", heightmap_type)
            .push_opt("dimension", request.dimension);
        query.push("blocks", blocks).push("yBounds", y_bounds);
        query.push_vec3(["x", "y", "z"], request.position);
        query.push_vec3(["dx", "dy", "dz"], request.size);
        let rows: Vec<Vec<i32>> = self
            .request(Method::Get, "/heightmap", &query, None, &[])?
            .json()?;
        let columns = rows.first().map_or(0, Vec::len);
        let shape = (rows.len(), columns);
        Array2::from_shape_vec(shape, rows.into_iter().flatten().collect())
            .map_err(|_| InterfaceError::InvalidResponse("heightmap rows differ in length".into()))
    }

    /// Places entities. `entities` is a JSON array of objects with an `id`, the spawn position
    /// `x`, `y`, `z` (which may be relative to `position`, like `"~2"`) and optionally `data`
    /// (SNBT). Returns the interface's JSON response.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is not JSON.
    pub fn place_entities(
        &self,
        entities: &Value,
        position: IVec3,
        dimension: Option<&str>,
    ) -> Result<Value, InterfaceError> {
        let mut query = Query::default();
        query
            .push_vec3(["x", "y", "z"], Some(position))
            .push_opt("dimension", dimension);
        let body = entities.to_string();
        self.request(Method::Put, "/entities", &query, Some(body.as_bytes()), &[])?
            .json()
    }

    /// Updates entities. `entities` is a JSON array of objects with the entity's `uuid` and the
    /// SNBT `data` to merge. Returns the interface's JSON response.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is not JSON.
    pub fn update_entities(
        &self,
        entities: &Value,
        dimension: Option<&str>,
    ) -> Result<Value, InterfaceError> {
        let mut query = Query::default();
        query.push_opt("dimension", dimension);
        let body = entities.to_string();
        self.request(
            Method::Patch,
            "/entities",
            &query,
            Some(body.as_bytes()),
            &[],
        )?
        .json()
    }

    /// Removes the entities with the given UUIDs. Returns the interface's JSON response.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is not JSON.
    pub fn remove_entities(
        &self,
        uuids: &[&str],
        dimension: Option<&str>,
    ) -> Result<Value, InterfaceError> {
        let mut query = Query::default();
        query.push_opt("dimension", dimension);
        let body = Value::from(uuids.to_vec()).to_string();
        self.request(
            Method::Delete,
            "/entities",
            &query,
            Some(body.as_bytes()),
            &[],
        )?
        .json()
    }

    fn get_entities_at(
        &self,
        path: &str,
        selector: Option<&str>,
        include_data: bool,
        dimension: Option<&str>,
    ) -> Result<Value, InterfaceError> {
        let mut query = Query::default();
        query
            .push_opt("selector", selector)
            .push_opt("dimension", dimension);
        query.push_bool("includeData", include_data);
        self.request(Method::Get, path, &query, None, &[])?.json()
    }

    /// Returns the entities matching a
    /// [target selector](https://minecraft.wiki/w/Target_selectors) as JSON.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is not JSON.
    pub fn get_entities(
        &self,
        selector: Option<&str>,
        include_data: bool,
        dimension: Option<&str>,
    ) -> Result<Value, InterfaceError> {
        self.get_entities_at("/entities", selector, include_data, dimension)
    }

    /// Returns the players matching a
    /// [target selector](https://minecraft.wiki/w/Target_selectors) as JSON.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response is not JSON.
    pub fn get_players(
        &self,
        selector: Option<&str>,
        include_data: bool,
        dimension: Option<&str>,
    ) -> Result<Value, InterfaceError> {
        self.get_entities_at("/players", selector, include_data, dimension)
    }

    /// Returns the Minecraft version.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails.
    pub fn get_version(&self) -> Result<String, InterfaceError> {
        Ok(self
            .request(Method::Get, "/version", &Query::default(), None, &[])?
            .text())
    }

    /// Returns the Minecraft data version of the server (`OPTIONS /`), as needed in structure
    /// files. GDRC addition.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response has no `DataVersion`.
    pub fn get_data_version(&self) -> Result<i32, InterfaceError> {
        self.server_info()?
            .get("DataVersion")
            .and_then(Value::as_i64)
            .and_then(|version| i32::try_from(version).ok())
            .ok_or_else(|| InterfaceError::InvalidResponse("no DataVersion".to_owned()))
    }

    /// Returns the GDMC HTTP Interface version (`OPTIONS /`'s `interfaceVersion`, such as
    /// `"1.8.4-1.21.11"`), or `None` if the server does not report one (older interfaces).
    /// GDRC addition.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails, or the response is an error status or not JSON.
    pub fn get_interface_version(&self) -> Result<Option<String>, InterfaceError> {
        Ok(self
            .server_info()?
            .get("interfaceVersion")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned))
    }

    /// `OPTIONS /`: the server's Minecraft, data and interface versions.
    fn server_info(&self) -> Result<Value, InterfaceError> {
        let response = self.request(Method::Options, "/", &Query::default(), None, &[])?;
        if response.status >= 400 {
            return Err(InterfaceError::InvalidResponse(format!(
                "OPTIONS / returned status {}",
                response.status
            )));
        }
        response.json()
    }
}

fn build_agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(timeout)
        .build()
        .new_agent()
}

/// Errors that `requests` reports as `ConnectionError`, which GDPC retries.
const fn is_connection_error(error: &ureq::Error) -> bool {
    matches!(
        error,
        ureq::Error::ConnectionFailed | ureq::Error::HostNotFound | ureq::Error::Io(_)
    )
}

/// The scheme and authority of `host`, like GDPC's `f"{u.scheme}://{u.netloc}"`.
fn host_root(host: &str) -> String {
    let (scheme, rest) = host.split_once("://").unwrap_or(("", host));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    format!("{scheme}://{authority}")
}

fn decompress(raw: Vec<u8>, encoding: Option<&str>) -> Result<Vec<u8>, InterfaceError> {
    let mut out = Vec::new();
    let result = match encoding {
        Some("gzip" | "x-gzip") => GzDecoder::new(raw.as_slice()).read_to_end(&mut out),
        // Like urllib3: zlib-wrapped deflate, falling back to raw deflate.
        Some("deflate") => ZlibDecoder::new(raw.as_slice())
            .read_to_end(&mut out)
            .or_else(|_| {
                out.clear();
                DeflateDecoder::new(raw.as_slice()).read_to_end(&mut out)
            }),
        _ => return Ok(raw),
    };
    result
        .map(|_| out)
        .map_err(|error| InterfaceError::InvalidResponse(format!("failed to decompress: {error}")))
}

/// The `PUT /blocks` body: a JSON array of entries, each written as GDPC writes it, except that
/// the ID is escaped: GDPC writes it raw, which lets an ID containing `"` inject JSON. Escaping
/// gives the same bytes for every valid ID.
///
/// Consecutive equal blocks share their text after the position, so it is formatted once.
fn place_blocks_body<'b>(blocks: impl IntoIterator<Item = (IVec3, &'b Block)>) -> String {
    let mut body = String::from("[");
    let mut previous: Option<&Block> = None;
    let mut fields = String::new();
    for (position, block) in blocks {
        if previous.is_some() {
            body.push(',');
        }
        if previous != Some(block) {
            fields.clear();
            write_block_fields(&mut fields, block);
            previous = Some(block);
        }
        body.push_str("{\"x\":");
        push_decimal(&mut body, position.x);
        body.push_str(",\"y\":");
        push_decimal(&mut body, position.y);
        body.push_str(",\"z\":");
        push_decimal(&mut body, position.z);
        body.push(',');
        body.push_str(&fields);
    }
    body.push(']');
    body
}

/// Appends `value` in decimal, as `Display` writes it, without the formatting machinery.
fn push_decimal(out: &mut String, value: i32) {
    if value < 0 {
        out.push('-');
    }
    let mut remaining = value.unsigned_abs();
    // `u32::MAX` has 10 digits.
    let mut digits = ['0'; 10];
    let mut last = 0;
    for (index, digit) in digits.iter_mut().enumerate() {
        *digit = char::from_digit(remaining % 10, 10).unwrap_or('0');
        remaining /= 10;
        if remaining == 0 {
            last = index;
            break;
        }
    }
    for digit in digits.iter().take(last.saturating_add(1)).rev() {
        out.push(*digit);
    }
}

/// The part of a `PUT /blocks` entry after the position: ID, states, data and the closing `}`.
fn write_block_fields(entry: &mut String, block: &Block) {
    let _ = write!(
        entry,
        "\"id\":{}",
        python_json_string(block.id.as_deref().unwrap_or("None"))
    );
    if !block.states.is_empty() {
        entry.push_str(",\"state\":{");
        for (index, (key, value)) in block.states.iter().enumerate() {
            if index > 0 {
                entry.push(',');
            }
            let _ = write!(
                entry,
                "{}:{}",
                python_json_string(key),
                python_json_string(value)
            );
        }
        entry.push('}');
    }
    if let Some(data) = &block.data {
        let _ = write!(entry, ",\"data\":{}", python_str_repr(data));
    }
    entry.push('}');
}

fn missing_key(key: &str) -> InterfaceError {
    InterfaceError::InvalidResponse(format!("missing key {key:?}"))
}

/// Python's `int(value)` for the JSON values the interface returns as statuses.
fn python_int(value: Option<&Value>) -> Result<i64, InterfaceError> {
    match value {
        None => Err(missing_key("status")),
        Some(Value::Bool(value)) => Ok(i64::from(*value)),
        Some(Value::Number(number)) => number
            .as_i64()
            .ok_or_else(|| InterfaceError::InvalidResponse(format!("invalid status {number}"))),
        Some(Value::String(text)) => text
            .trim()
            .parse()
            .map_err(|_| InterfaceError::InvalidResponse(format!("invalid status {text:?}"))),
        Some(other) => Err(InterfaceError::InvalidResponse(format!(
            "invalid status {other}"
        ))),
    }
}

/// Python's truthiness of a JSON value.
fn python_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// A JSON message as a string: strings as they are, anything else as JSON.
fn python_str(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), ToOwned::to_owned)
}
