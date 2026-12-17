//! Replays gdpc editor scenarios (`tests/cases_editor.py` in the gdpc fork).
//!
//! Scenarios are scripts of operations that gdpc ran against a fake GDMC HTTP server. The recorded responses are replayed in
//! order from a mock server; the operation results and the requests must match gdpc's.

use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use gdrc::block::{Block, BlockStates};
use gdrc::editor::{
    BlockOrPalette, Editor, EditorError, EditorOptions, FlushMethod, Palette, ReplaceReads,
};
use gdrc::transform::Transform;
use gdrc::vector_tools::{Box, Rect, Rotation};
use gdrc::world_slice::WorldSlice;
use glam::IVec3;
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::{Value, json};

use super::{bv3, iv2, iv3, j2, j3, rotation};

/// Decodes a hex string.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
#[must_use]
pub fn hex_to_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i.checked_add(2).unwrap()).unwrap(), 16).unwrap())
        .collect()
}

/// Sets `object[key] = value`.
///
/// # Panics
///
/// Panics if `object` is not a JSON object.
pub fn insert(object: &mut Value, key: &str, value: Value) {
    object
        .as_object_mut()
        .unwrap()
        .insert(key.to_owned(), value);
}

/// Encodes bytes as lowercase hex.
#[must_use]
pub fn bytes_to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap();
        hex
    })
}

/// A fixture request or response body as bytes.
pub fn body_of(spec: &Value) -> Vec<u8> {
    spec.get("bodyHex").and_then(Value::as_str).map_or_else(
        || {
            spec.get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .as_bytes()
                .to_vec()
        },
        hex_to_bytes,
    )
}

/// A mock GDMC server answering every request with the next queued response, recording the
/// requests as fixture-style JSON.
pub struct ReplayServer {
    server: ServerGuard,
    requests: Arc<Mutex<Vec<Value>>>,
    _mocks: Vec<Mock>,
}

/// `OPTIONS /` as GDMC HTTP Interface 1.8.4 answers it. Served outside the replay queue and not
/// recorded: gdpc never sends it, gdrc does once to pick the build area command.
pub const SERVER_INFO: &str =
    r#"{"minecraftVersion":"1.21.11","DataVersion":4671,"interfaceVersion":"1.8.4-1.21.11"}"#;

/// A queued response. Within a run of `unordered` entries, a request gets the response recorded
/// for the same request (up to block order), wherever it is in the run.
struct QueuedResponse {
    unordered_request: Option<String>,
    body: Vec<u8>,
}

fn next_response(queue: &mut VecDeque<QueuedResponse>, request: &Value) -> Vec<u8> {
    let key = normalized_request(request);
    let position = queue
        .iter()
        .take_while(|entry| entry.unordered_request.is_some())
        .position(|entry| entry.unordered_request.as_deref() == Some(key.as_str()))
        .unwrap_or(0);
    queue
        .remove(position)
        .map(|entry| entry.body)
        .unwrap_or_default()
}

impl std::fmt::Debug for ReplayServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplayServer")
            .field("host", &self.host())
            .finish_non_exhaustive()
    }
}

impl ReplayServer {
    /// Serves `responses` in order.
    pub(crate) fn new(responses: Vec<Vec<u8>>) -> Self {
        Self::with_queue(
            responses
                .into_iter()
                .map(|body| QueuedResponse {
                    unordered_request: None,
                    body,
                })
                .collect(),
        )
    }

    fn with_queue(queue: VecDeque<QueuedResponse>) -> Self {
        let mut server = Server::new();
        let queue = Arc::new(Mutex::new(queue));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let info = server.mock("OPTIONS", "/").with_body(SERVER_INFO).create();
        let mut mocks: Vec<Mock> = ["GET", "PUT", "POST"]
            .into_iter()
            .map(|method| {
                let queue = Arc::clone(&queue);
                let sink = Arc::clone(&requests);
                server
                    .mock(method, Matcher::Any)
                    .match_query(Matcher::Any)
                    .with_body_from_request(move |request| {
                        let header = |name: &str| {
                            request
                                .header(name)
                                .first()
                                .and_then(|v| v.to_str().ok())
                                .map(ToOwned::to_owned)
                        };
                        let body = request.body().map_or(&[][..], Vec::as_slice);
                        let mut recorded = json!({
                            "method": request.method(),
                            "path": request.path_and_query(),
                            "headers": {
                                "Accept": header("accept"),
                                "Accept-Encoding": header("accept-encoding"),
                            },
                        });
                        match std::str::from_utf8(body) {
                            Ok(text) => insert(&mut recorded, "body", json!(text)),
                            Err(_) => insert(&mut recorded, "bodyHex", json!(bytes_to_hex(body))),
                        }
                        let response = next_response(&mut queue.lock().unwrap(), &recorded);
                        sink.lock().unwrap().push(recorded);
                        response
                    })
                    .create()
            })
            .collect();
        mocks.push(info);
        Self {
            server,
            requests,
            _mocks: mocks,
        }
    }

    pub(crate) fn from_transcript(transcript: &[Value]) -> Self {
        for entry in transcript {
            assert_eq!(
                entry.pointer("/response/status"),
                Some(&json!(200)),
                "replay serves only 200s"
            );
        }
        Self::with_queue(
            transcript
                .iter()
                .map(|entry| QueuedResponse {
                    unordered_request: entry
                        .get("unordered")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        .then(|| normalized_request(&entry["request"])),
                    body: body_of(&entry["response"]),
                })
                .collect(),
        )
    }

    pub(crate) fn host(&self) -> String {
        self.server.url()
    }

    pub(crate) fn requests(&self) -> Vec<Value> {
        self.requests.lock().unwrap().clone()
    }

    /// Requests as `"METHOD path body"` lines.
    pub(crate) fn request_lines(&self) -> Vec<String> {
        self.requests()
            .iter()
            .map(|r| {
                let body = r.get("body").and_then(Value::as_str).unwrap_or_default();
                format!(
                    "{} {} {body}",
                    r["method"].as_str().unwrap(),
                    r["path"].as_str().unwrap()
                )
                .trim_end()
                .to_owned()
            })
            .collect()
    }
}

/// A fixture transform.
pub fn transform_from(spec: &Value) -> Transform {
    Transform::new(
        spec.get("translation").map_or(IVec3::ZERO, iv3),
        spec.get("rotation").map_or(Rotation::Zero, rotation),
        spec.get("flip").map_or(glam::BVec3::FALSE, bv3),
    )
}

/// A transform as fixture JSON.
#[must_use]
pub fn transform_json(transform: &Transform) -> Value {
    let flip = transform.flip();
    json!({
        "translation": j3(transform.translation()),
        "rotation": transform.rotation().quarter_turns(),
        "flip": [flip.x, flip.y, flip.z],
    })
}

/// A fixture block.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
pub fn block_from(spec: &Value) -> Block {
    let states: BlockStates = spec
        .get("states")
        .and_then(Value::as_array)
        .map(|pairs| {
            pairs
                .iter()
                .map(|pair| {
                    (
                        pair[0].as_str().unwrap().to_owned(),
                        pair[1].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Block {
        id: spec["id"].as_str().map(Into::into),
        states,
        data: spec.get("data").and_then(Value::as_str).map(Into::into),
    }
}

/// A block as fixture JSON.
#[must_use]
pub fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id.as_deref(), "states": states, "data": block.data.as_deref()})
}

/// A box as fixture JSON.
#[must_use]
pub fn box_json(build_area: &Box) -> Value {
    json!({"offset": j3(build_area.offset), "size": j3(build_area.size)})
}

/// A world slice summary as fixture JSON.
#[must_use]
pub fn slice_json(slice: &WorldSlice) -> Value {
    let names: Vec<&str> = slice.heightmaps().iter().map(|(n, _)| n.as_str()).collect();
    json!({
        "rect": {"offset": j2(slice.rect().offset), "size": j2(slice.rect().size)},
        "yBegin": slice.y_begin(),
        "yEnd": slice.y_end(),
        "heightmaps": names,
    })
}

fn positions(args: &Value) -> Vec<IVec3> {
    args["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(iv3)
        .collect()
}

/// A fixture unsigned integer as `usize`.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
#[must_use]
pub fn usize_of(value: &Value) -> usize {
    usize::try_from(value.as_u64().unwrap()).unwrap()
}

/// A fixture's positive integer as a [`NonZeroUsize`].
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
#[must_use]
pub fn non_zero_usize_of(value: &Value) -> NonZeroUsize {
    NonZeroUsize::new(usize_of(value)).unwrap()
}

/// Builds an editor like `cases_editor._Runner`: 0 retries, the `n % len` palette picker.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
pub fn editor_for(settings: &Value, host: String) -> Editor {
    let flag = |key: &str| settings.get(key).and_then(Value::as_bool).unwrap_or(false);
    let defaults = EditorOptions::default();
    let mut editor = Editor::new(EditorOptions {
        // gdpc flushes with PUT /blocks, and reads each block a `replace` filter checks on its own.
        flush_method: FlushMethod::Blocks,
        replace_reads: ReplaceReads::PerBlock,
        transform: settings
            .get("transform")
            .map_or_else(Transform::default, transform_from),
        buffering: flag("buffering"),
        buffer_limit: settings
            .get("bufferLimit")
            .map_or(defaults.buffer_limit, usize_of),
        caching: flag("caching"),
        cache_limit: settings
            .get("cacheLimit")
            .map_or(defaults.cache_limit, usize_of),
        multithreading: flag("multithreading"),
        multithreading_workers: settings
            .get("multithreadingWorkers")
            .map_or(defaults.multithreading_workers, non_zero_usize_of),
        retries: 0,
        host,
        ..defaults
    });
    let mut calls = 0_usize;
    editor.set_palette_picker(move |palette| {
        let index = calls.checked_rem(palette.len().get()).unwrap();
        calls = calls.checked_add(1).unwrap();
        palette.get(index).unwrap()
    });
    editor
}

/// Runs an operation of another module (gdpc: `_Runner.runExtra`); `Err` holds the gdpc exception
/// name. The scenario runner flushes the buffer after it, like `runModuleFunction`.
pub type ModuleOp = dyn Fn(&mut Editor, &str, &Value) -> Result<Value, String>;

/// A [`ModuleOp`] for scenarios with editor operations only.
///
/// # Errors
///
/// Always: any op reaching it is unknown (a test bug, which the runner records as a failure).
pub fn no_module_ops(_: &mut Editor, op: &str, _: &Value) -> Result<Value, String> {
    Err(format!("unknown op {op}"))
}

/// Runs one operation; `Err` holds the gdpc exception name, or `"panic"`.
fn run_op(
    editor: &mut Editor,
    op: &str,
    args: &Value,
    module_op: &ModuleOp,
) -> Result<Value, String> {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_editor_op(editor, op, args, module_op).unwrap_or_else(|| {
            let result = module_op(editor, op, args)?;
            editor
                .flush_buffer()
                .map_err(|error| format!("{error:?}"))?;
            Ok(result)
        })
    }));
    outcome.unwrap_or_else(|_| Err(PANIC.to_owned()))
}

/// What a panic is recorded as; gdpc's argument errors compare equal to it.
const PANIC: &str = "panic";

/// gdpc exceptions that gdrc raises as panics.
const PANICKING_ERRORS: [&str; 4] = ["IndexError", "ValueError", "KeyError", "TypeError"];

/// The `replace` argument: one ID or a list.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
#[must_use]
pub fn replace_of(args: &Value) -> Option<Vec<&str>> {
    args.get("replace").map(|r| match r {
        Value::String(id) => vec![id.as_str()],
        other => other
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect(),
    })
}

/// A block or palette argument (`{"palette": [...]}`), owned so it can be borrowed as a
/// [`BlockOrPalette`].
#[derive(Debug)]
#[non_exhaustive]
pub enum BlockArg {
    /// One block.
    Block(Block),
    /// A palette.
    Palette(Vec<Block>),
}

impl BlockArg {
    pub(crate) fn from_spec(spec: &Value) -> Self {
        spec.get("palette").map_or_else(
            || Self::Block(block_from(spec)),
            |palette| Self::Palette(palette.as_array().unwrap().iter().map(block_from).collect()),
        )
    }

    pub(crate) fn as_arg(&self) -> BlockOrPalette<'_> {
        match self {
            Self::Block(block) => BlockOrPalette::Block(block),
            Self::Palette(palette) => Palette::try_from(palette).unwrap().into(),
        }
    }
}

fn place(editor: &mut Editor, op: &str, args: &Value) -> Result<Value, EditorError> {
    let replace = replace_of(args);
    let replace = replace.as_deref();
    let spec = &args["block"];
    let palette: Option<Vec<Block>> = spec
        .get("palette")
        .map(|p| p.as_array().unwrap().iter().map(block_from).collect());
    let single = block_from(spec);
    let block: BlockOrPalette<'_> = palette.as_ref().map_or_else(
        || (&single).into(),
        |p| Palette::try_from(p).unwrap().into(),
    );
    let success = match op {
        "placeBlock" => editor.place_block(iv3(&args["position"]), block, replace),
        "placeBlocks" => editor.place_blocks(positions(args), block, replace),
        "placeBlockGlobal" => editor.place_block_global(iv3(&args["position"]), block, replace),
        _ => editor.place_blocks_global(positions(args), block, replace),
    }?;
    Ok(json!(success))
}

/// The fixture's `property` argument, asserted to be one of `known`.
fn property<'a>(args: &'a Value, known: &[&str]) -> &'a str {
    let property = args["property"].as_str().unwrap();
    assert!(known.contains(&property), "unknown property {property}");
    property
}

fn set_property(editor: &mut Editor, args: &Value) -> Result<(), EditorError> {
    let value = &args["value"];
    let known = [
        "transform",
        "dimension",
        "doBlockUpdates",
        "spawnDrops",
        "bufferLimit",
        "buffering",
        "caching",
        "cacheLimit",
        "multithreading",
    ];
    match property(args, &known) {
        "transform" => editor.set_transform(transform_from(value)),
        "dimension" => editor.set_dimension(value.as_str())?,
        "doBlockUpdates" => editor.set_do_block_updates(value.as_bool().unwrap())?,
        "spawnDrops" => editor.set_spawn_drops(value.as_bool().unwrap())?,
        "bufferLimit" => editor.set_buffer_limit(usize_of(value))?,
        "buffering" => editor.set_buffering(value.as_bool().unwrap())?,
        "caching" => editor.set_caching(value.as_bool().unwrap()),
        "cacheLimit" => editor.set_cache_limit(usize_of(value)),
        // "multithreading"
        _ => editor.set_multithreading(value.as_bool().unwrap()),
    }
    Ok(())
}

fn get_property(editor: &Editor, args: &Value) -> Value {
    let known = [
        "transform",
        "bufferLimit",
        "buffering",
        "cacheLimit",
        "multithreading",
    ];
    match property(args, &known) {
        "transform" => transform_json(editor.transform()),
        "bufferLimit" => json!(editor.buffer_limit()),
        "buffering" => json!(editor.buffering()),
        "cacheLimit" => json!(editor.cache_limit()),
        // "multithreading"
        _ => json!(editor.multithreading()),
    }
}

/// The operations `cases_editor._Runner.run` handles itself.
const EDITOR_OPS: [&str; 22] = [
    "placeBlock",
    "placeBlocks",
    "placeBlockGlobal",
    "placeBlocksGlobal",
    "getBlock",
    "getBlockGlobal",
    "getBiome",
    "getBiomeGlobal",
    "runCommand",
    "runCommandGlobal",
    "getBuildArea",
    "setBuildArea",
    "getMinecraftVersion",
    "checkConnection",
    "flushBuffer",
    "awaitBufferFlushes",
    "set",
    "get",
    "loadWorldSlice",
    "updateWorldSlice",
    "worldSliceDecay",
    "pushTransform",
];

/// The `loadWorldSlice` operation.
fn load_world_slice(editor: &mut Editor, args: &Value) -> Result<Value, EditorError> {
    let rect = args
        .get("rect")
        .map(|r| Rect::new(iv2(&r["offset"]), iv2(&r["size"])));
    let names: Option<Vec<&str>> = args.get("heightmapTypes").map(|types| {
        types
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap())
            .collect()
    });
    Ok(
        if args.get("cache").and_then(Value::as_bool).unwrap_or(false) {
            slice_json(editor.cache_world_slice(rect, names.as_deref())?)
        } else {
            slice_json(&editor.load_world_slice(rect, names.as_deref())?)
        },
    )
}

/// Runs an editor operation, or returns `None` for other modules' operations.
fn run_editor_op(
    editor: &mut Editor,
    op: &str,
    args: &Value,
    module_op: &ModuleOp,
) -> Option<Result<Value, String>> {
    if !EDITOR_OPS.contains(&op) {
        return None;
    }
    let position = || iv3(&args["position"]);
    let result: Result<Value, EditorError> = (|| {
        Ok(match op {
            "placeBlock" | "placeBlocks" | "placeBlockGlobal" | "placeBlocksGlobal" => {
                place(editor, op, args)?
            }
            "getBlock" => block_json(&editor.get_block(position())?),
            "getBlockGlobal" => block_json(&editor.get_block_global(position())?),
            "getBiome" => json!(editor.get_biome(position())?),
            "getBiomeGlobal" => json!(editor.get_biome_global(position())?),
            "runCommand" | "runCommandGlobal" => {
                let command = args["command"].as_str().unwrap();
                let position = args.get("position").map(iv3);
                let sync = args
                    .get("syncWithBuffer")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if op == "runCommand" {
                    editor.run_command(command, position, sync)?;
                } else {
                    editor.run_command_global(command, position, sync)?;
                }
                Value::Null
            }
            "getBuildArea" => box_json(&editor.get_build_area()?),
            "setBuildArea" => {
                let spec = &args["box"];
                box_json(
                    &editor.set_build_area(&Box::new(iv3(&spec["offset"]), iv3(&spec["size"])))?,
                )
            }
            "getMinecraftVersion" => json!(editor.get_minecraft_version()?),
            "checkConnection" => {
                editor.check_connection()?;
                Value::Null
            }
            "flushBuffer" => {
                editor.flush_buffer()?;
                Value::Null
            }
            "awaitBufferFlushes" => {
                editor.await_buffer_flushes(None);
                Value::Null
            }
            "set" => {
                set_property(editor, args)?;
                Value::Null
            }
            "get" => get_property(editor, args),
            "loadWorldSlice" => load_world_slice(editor, args)?,
            "updateWorldSlice" => slice_json(editor.update_world_slice()?),
            "worldSliceDecay" => editor.world_slice_decay().map_or(Value::Null, |decay| {
                let (x, y, z) = decay.dim();
                let set: Vec<Value> = decay
                    .indexed_iter()
                    .filter(|(_, decayed)| **decayed)
                    .map(|((x, y, z), _)| json!([x, y, z]))
                    .collect();
                json!({"shape": [x, y, z], "set": set})
            }),
            // "pushTransform", the last of `EDITOR_OPS`.
            _ => {
                let ops = args["ops"].as_array().unwrap();
                editor.push_transform(transform_from(&args["transform"]), |editor| {
                    Value::Array(
                        ops.iter()
                            .map(|o| record(editor, &o[0], &o[1], module_op))
                            .collect(),
                    )
                })?
            }
        })
    })();
    Some(result.map_err(editor_error_name))
}

/// The recorded name of an editor error: gdpc's exception name, or [`PANIC`] for errors that
/// were panics before gdrc diverged from gdpc's exceptions.
#[must_use]
pub fn editor_error_name(error: EditorError) -> String {
    match error {
        EditorError::NoWorldSliceCached => "RuntimeError".to_owned(),
        // Errors that were panics before gdrc diverged from gdpc's exceptions.
        EditorError::Transform(_)
        | EditorError::InvalidRotationState(_)
        | EditorError::Overflow(_)
        | EditorError::DecayIndexOutOfBounds { .. } => PANIC.to_owned(),
        other => format!("{other:?}"),
    }
}

/// Runs one operation and records it as fixture JSON.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
pub fn record(editor: &mut Editor, op: &Value, args: &Value, module_op: &ModuleOp) -> Value {
    match run_op(editor, op.as_str().unwrap(), args, module_op) {
        Ok(result) => json!({"op": op, "args": args, "result": result}),
        Err(error) => json!({"op": op, "args": args, "error": error}),
    }
}

/// Replays fixture scenario `name` and asserts gdrc's results and requests match gdpc's.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
pub fn check_scenario(fixture: &Value, name: &str, module_op: &ModuleOp) {
    let scenario = fixture.get("scenarios").and_then(|s| s.get(name)).unwrap();
    let transcript: Vec<Value> = scenario["transcript"]
        .as_array()
        .unwrap()
        .iter()
        .map(with_modern_build_area_command)
        .collect();
    let transcript = transcript.as_slice();
    let server = ReplayServer::from_transcript(transcript);
    let mut editor = Some(editor_for(&scenario["settings"], server.host()));
    let mut failures = Vec::new();
    for expected in scenario["ops"].as_array().unwrap() {
        let actual = if expected["op"] == "delete" {
            editor = None;
            json!({"op": "delete", "args": {}, "result": null})
        } else {
            record(
                editor.as_mut().unwrap(),
                &expected["op"],
                &expected["args"],
                module_op,
            )
        };
        if normalized_errors(&actual) != normalized_errors(expected) {
            failures.push(format!("expected {expected}\n     got {actual}"));
        }
    }
    if let Some(mut editor) = editor {
        editor.flush_buffer().unwrap();
        editor.await_buffer_flushes(None);
    }
    let actual_requests = server.requests();
    drop(server);
    compare_requests(transcript, &actual_requests, &mut failures);
    for extra in actual_requests.iter().skip(transcript.len()) {
        failures.push(format!("unexpected request {extra}"));
    }
    assert!(failures.is_empty(), "{name}:\n{}", failures.join("\n"));
}

/// `entry` with gdpc's `setbuildarea` command renamed to `buildarea set`, which gdrc sends to
/// GDMC HTTP Interface 1.8+ ([`SERVER_INFO`]).
fn with_modern_build_area_command(entry: &Value) -> Value {
    let mut entry = entry.clone();
    if let Some(body) = entry.pointer_mut("/request/body")
        && let Some(text) = body.as_str()
    {
        *body = json!(text.replace("setbuildarea ", "buildarea set "));
    }
    entry
}

/// `record` with gdpc's argument errors renamed to [`PANIC`].
fn normalized_errors(record: &Value) -> Value {
    let mut record = record.clone();
    if let Some(error) = record.get_mut("error") {
        if error
            .as_str()
            .is_some_and(|name| PANICKING_ERRORS.contains(&name))
        {
            *error = json!(PANIC);
        }
    }
    record
}

/// Compares requests in order, except that each run of consecutive `unordered` transcript entries
/// is compared as a multiset of requests, with the blocks in their bodies sorted.
fn compare_requests(transcript: &[Value], actual: &[Value], failures: &mut Vec<String>) {
    let is_unordered = |entry: &Value| {
        entry
            .get("unordered")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let mut index = 0_usize;
    while let Some(rest) = transcript.get(index..).filter(|rest| !rest.is_empty()) {
        let unordered = rest.first().is_some_and(is_unordered);
        let run = if unordered {
            rest.iter().take_while(|entry| is_unordered(entry)).count()
        } else {
            1
        };
        let expected: Vec<&Value> = rest
            .iter()
            .take(run)
            .map(|entry| &entry["request"])
            .collect();
        let got: Vec<&Value> = actual.iter().skip(index).take(run).collect();
        let matches = if unordered {
            sorted_requests(&got) == sorted_requests(&expected)
        } else {
            got.first() == expected.first()
        };
        let end = index.checked_add(run).unwrap();
        if !matches {
            failures.push(format!(
                "requests {index}..{end}: expected {}\n     got {}",
                Value::Array(expected.into_iter().cloned().collect()),
                Value::Array(got.into_iter().cloned().collect()),
            ));
        }
        index = end;
    }
}

/// `request` as a string, with the blocks in its body sorted.
fn normalized_request(request: &Value) -> String {
    let mut request = request.clone();
    let sorted_body = request.get("body").and_then(Value::as_str).map(|body| {
        let mut entries: Vec<&str> = body
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(r#",{"x":"#)
            .map(|entry| entry.trim_start_matches(r#"{"x":"#))
            .collect();
        entries.sort_unstable();
        entries.join("|")
    });
    if let Some(body) = sorted_body {
        insert(&mut request, "body", json!(body));
    }
    request.to_string()
}

/// Requests normalized by [`normalized_request`], sorted.
fn sorted_requests(requests: &[&Value]) -> Vec<String> {
    let mut normalized: Vec<String> = requests.iter().map(|r| normalized_request(r)).collect();
    normalized.sort();
    normalized
}
