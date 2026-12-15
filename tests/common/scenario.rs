//! Replays gdpc editor scenarios (`tests/cases_editor.py` in the gdpc fork): scripts of
//! operations that gdpc ran against a fake GDMC HTTP server. The recorded responses are replayed in
//! order from a mock server; the operation results and the requests must match gdpc's.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use gdrc::block::{Block, BlockStates};
use gdrc::editor::{BlockOrPalette, Editor, EditorError, EditorOptions};
use gdrc::transform::Transform;
use gdrc::vector_tools::{Box, Rect};
use gdrc::world_slice::WorldSlice;
use glam::IVec3;
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::{Value, json};

use super::{bv3, int, iv2, iv3, j2, j3};

pub(crate) fn hex_to_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

pub(crate) fn bytes_to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").expect("write to string");
        hex
    })
}

pub(crate) fn body_of(spec: &Value) -> Vec<u8> {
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
pub(crate) struct ReplayServer {
    server: ServerGuard,
    requests: Arc<Mutex<Vec<Value>>>,
    _mocks: Vec<Mock>,
}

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
        let mocks = ["GET", "PUT", "POST"]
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
                            Ok(text) => recorded["body"] = json!(text),
                            Err(_) => recorded["bodyHex"] = json!(bytes_to_hex(body)),
                        }
                        let response = next_response(&mut queue.lock().expect("lock"), &recorded);
                        sink.lock().expect("lock").push(recorded);
                        response
                    })
                    .create()
            })
            .collect();
        Self {
            server,
            requests,
            _mocks: mocks,
        }
    }

    pub(crate) fn from_transcript(transcript: &[Value]) -> Self {
        for entry in transcript {
            assert_eq!(entry["response"]["status"], 200, "replay serves only 200s");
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
        self.requests.lock().expect("lock").clone()
    }

    /// Requests as `"METHOD path body"` lines.
    pub(crate) fn request_lines(&self) -> Vec<String> {
        self.requests()
            .iter()
            .map(|r| {
                let body = r.get("body").and_then(Value::as_str).unwrap_or_default();
                format!(
                    "{} {} {body}",
                    r["method"].as_str().expect("method"),
                    r["path"].as_str().expect("path")
                )
                .trim_end()
                .to_owned()
            })
            .collect()
    }
}

pub(crate) fn transform_from(spec: &Value) -> Transform {
    Transform::new(
        spec.get("translation").map_or(IVec3::ZERO, iv3),
        spec.get("rotation").map_or(0, int),
        spec.get("flip").map_or(glam::BVec3::FALSE, bv3),
    )
}

pub(crate) fn transform_json(transform: &Transform) -> Value {
    let flip = transform.flip();
    json!({
        "translation": j3(transform.translation()),
        "rotation": transform.rotation(),
        "flip": [flip.x, flip.y, flip.z],
    })
}

pub(crate) fn block_from(spec: &Value) -> Block {
    let states: BlockStates = spec
        .get("states")
        .and_then(Value::as_array)
        .map(|pairs| {
            pairs
                .iter()
                .map(|pair| {
                    (
                        pair[0].as_str().expect("key").to_owned(),
                        pair[1].as_str().expect("value").to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Block {
        id: spec["id"].as_str().map(ToOwned::to_owned),
        states,
        data: spec
            .get("data")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
    }
}

pub(crate) fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id, "states": states, "data": block.data})
}

pub(crate) fn box_json(build_area: &Box) -> Value {
    json!({"offset": j3(build_area.offset), "size": j3(build_area.size)})
}

pub(crate) fn slice_json(slice: &WorldSlice) -> Value {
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
        .expect("positions")
        .iter()
        .map(iv3)
        .collect()
}

pub(crate) fn usize_of(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("unsigned")).expect("fits in usize")
}

/// Builds an editor like `cases_editor._Runner`: 0 retries, the `n % len` palette picker.
pub(crate) fn editor_for(settings: &Value, host: String) -> Editor {
    let flag = |key: &str| settings.get(key).and_then(Value::as_bool).unwrap_or(false);
    let defaults = EditorOptions::default();
    let mut editor = Editor::new(EditorOptions {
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
            .map_or(defaults.multithreading_workers, usize_of),
        retries: 0,
        host,
        ..defaults
    });
    let mut calls = 0_usize;
    editor.set_palette_picker(move |len| {
        let index = calls % len;
        calls += 1;
        index
    });
    editor
}

/// Runs an operation of another module (gdpc: `_Runner.runExtra`); `Err` holds the gdpc exception
/// name. The scenario runner flushes the buffer after it, like `runModuleFunction`.
pub(crate) type ModuleOp = dyn Fn(&mut Editor, &str, &Value) -> Result<Value, String>;

/// A [`ModuleOp`] for scenarios with editor operations only.
#[expect(
    clippy::panic_in_result_fn,
    reason = "unknown fixture ops are a test bug"
)]
pub(crate) fn no_module_ops(_: &mut Editor, op: &str, _: &Value) -> Result<Value, String> {
    panic!("unknown op {op}")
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
pub(crate) fn replace_of(args: &Value) -> Option<Vec<&str>> {
    args.get("replace").map(|r| match r {
        Value::String(id) => vec![id.as_str()],
        other => other
            .as_array()
            .expect("replace list")
            .iter()
            .map(|id| id.as_str().expect("id"))
            .collect(),
    })
}

/// A block or palette argument (`{"palette": [...]}`), owned so it can be borrowed as a
/// [`BlockOrPalette`].
pub(crate) enum BlockArg {
    Block(Block),
    Palette(Vec<Block>),
}

impl BlockArg {
    pub(crate) fn from_spec(spec: &Value) -> Self {
        match spec.get("palette") {
            Some(palette) => Self::Palette(
                palette
                    .as_array()
                    .expect("palette")
                    .iter()
                    .map(block_from)
                    .collect(),
            ),
            None => Self::Block(block_from(spec)),
        }
    }

    pub(crate) fn as_arg(&self) -> BlockOrPalette<'_> {
        match self {
            Self::Block(block) => BlockOrPalette::Block(block),
            Self::Palette(palette) => BlockOrPalette::Palette(palette),
        }
    }
}

fn place(editor: &mut Editor, op: &str, args: &Value) -> Result<Value, EditorError> {
    let replace = replace_of(args);
    let replace = replace.as_deref();
    let spec = &args["block"];
    let palette: Option<Vec<Block>> = spec.get("palette").map(|p| {
        p.as_array()
            .expect("palette")
            .iter()
            .map(block_from)
            .collect()
    });
    let single = block_from(spec);
    let success = match (op, &palette) {
        ("placeBlock", None) => editor.place_block(iv3(&args["position"]), &single, replace),
        ("placeBlock", Some(p)) => editor.place_block(iv3(&args["position"]), p, replace),
        ("placeBlocks", None) => editor.place_blocks(positions(args), &single, replace),
        ("placeBlocks", Some(p)) => editor.place_blocks(positions(args), p, replace),
        ("placeBlockGlobal", None) => {
            editor.place_block_global(iv3(&args["position"]), &single, replace)
        }
        ("placeBlockGlobal", Some(p)) => {
            editor.place_block_global(iv3(&args["position"]), p, replace)
        }
        ("placeBlocksGlobal", None) => {
            editor.place_blocks_global(positions(args), &single, replace)
        }
        ("placeBlocksGlobal", Some(p)) => editor.place_blocks_global(positions(args), p, replace),
        _ => unreachable!("not a placement op: {op}"),
    }?;
    Ok(json!(success))
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "unknown fixture properties are a test bug"
)]
fn set_property(editor: &mut Editor, args: &Value) -> Result<(), EditorError> {
    let value = &args["value"];
    match args["property"].as_str().expect("property") {
        "transform" => editor.set_transform(transform_from(value)),
        "dimension" => editor.set_dimension(value.as_str())?,
        "doBlockUpdates" => editor.set_do_block_updates(value.as_bool().expect("bool"))?,
        "spawnDrops" => editor.set_spawn_drops(value.as_bool().expect("bool"))?,
        "bufferLimit" => editor.set_buffer_limit(usize_of(value))?,
        "buffering" => editor.set_buffering(value.as_bool().expect("bool"))?,
        "caching" => editor.set_caching(value.as_bool().expect("bool")),
        "cacheLimit" => editor.set_cache_limit(usize_of(value)),
        "multithreading" => editor.set_multithreading(value.as_bool().expect("bool")),
        other => panic!("unknown property {other}"),
    }
    Ok(())
}

fn get_property(editor: &Editor, args: &Value) -> Value {
    match args["property"].as_str().expect("property") {
        "transform" => transform_json(editor.transform()),
        "bufferLimit" => json!(editor.buffer_limit()),
        "buffering" => json!(editor.buffering()),
        "cacheLimit" => json!(editor.cache_limit()),
        "multithreading" => json!(editor.multithreading()),
        other => panic!("unknown property {other}"),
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
                let command = args["command"].as_str().expect("command");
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
            "loadWorldSlice" => {
                let rect = args
                    .get("rect")
                    .map(|r| Rect::new(iv2(&r["offset"]), iv2(&r["size"])));
                let names: Option<Vec<&str>> = args.get("heightmapTypes").map(|types| {
                    types
                        .as_array()
                        .expect("types")
                        .iter()
                        .map(|t| t.as_str().expect("type"))
                        .collect()
                });
                if args.get("cache").and_then(Value::as_bool).unwrap_or(false) {
                    slice_json(editor.cache_world_slice(rect, names.as_deref())?)
                } else {
                    slice_json(&editor.load_world_slice(rect, names.as_deref())?)
                }
            }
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
            "pushTransform" => {
                let ops = args["ops"].as_array().expect("ops");
                editor.push_transform(transform_from(&args["transform"]), |editor| {
                    Value::Array(
                        ops.iter()
                            .map(|o| record(editor, &o[0], &o[1], module_op))
                            .collect(),
                    )
                })
            }
            other => unreachable!("{other} is not in EDITOR_OPS"),
        })
    })();
    Some(result.map_err(|error| match error {
        EditorError::NoWorldSliceCached => "RuntimeError".to_owned(),
        other => format!("{other:?}"),
    }))
}

pub(crate) fn record(editor: &mut Editor, op: &Value, args: &Value, module_op: &ModuleOp) -> Value {
    match run_op(editor, op.as_str().expect("op"), args, module_op) {
        Ok(result) => json!({"op": op, "args": args, "result": result}),
        Err(error) => json!({"op": op, "args": args, "error": error}),
    }
}

/// Replays fixture scenario `name` and asserts gdrc's results and requests match gdpc's.
pub(crate) fn check_scenario(fixture: &Value, name: &str, module_op: &ModuleOp) {
    let scenario = &fixture["scenarios"][name];
    let transcript = scenario["transcript"].as_array().expect("transcript");
    let server = ReplayServer::from_transcript(transcript);
    let mut editor = Some(editor_for(&scenario["settings"], server.host()));
    let mut failures = Vec::new();
    for expected in scenario["ops"].as_array().expect("ops") {
        let actual = if expected["op"] == "delete" {
            editor = None;
            json!({"op": "delete", "args": {}, "result": null})
        } else {
            record(
                editor.as_mut().expect("editor"),
                &expected["op"],
                &expected["args"],
                module_op,
            )
        };
        if normalized_errors(&actual) != normalized_errors(expected) {
            failures.push(format!("expected {expected}\n     got {actual}"));
        }
    }
    if let Some(mut editor) = editor.take() {
        editor.flush_buffer().expect("final flush");
        editor.await_buffer_flushes(None);
    }
    let actual_requests = server.requests();
    compare_requests(transcript, &actual_requests, &mut failures);
    for extra in actual_requests.iter().skip(transcript.len()) {
        failures.push(format!("unexpected request {extra}"));
    }
    assert!(failures.is_empty(), "{name}:\n{}", failures.join("\n"));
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
    let mut index = 0;
    while index < transcript.len() {
        let run = if is_unordered(&transcript[index]) {
            transcript[index..]
                .iter()
                .take_while(|entry| is_unordered(entry))
                .count()
        } else {
            1
        };
        let expected: Vec<&Value> = transcript[index..index + run]
            .iter()
            .map(|entry| &entry["request"])
            .collect();
        let got: Vec<&Value> = actual.iter().skip(index).take(run).collect();
        let matches = if run == 1 && !is_unordered(&transcript[index]) {
            got.first() == expected.first()
        } else {
            sorted_requests(&got) == sorted_requests(&expected)
        };
        if !matches {
            failures.push(format!(
                "requests {index}..{}: expected {}\n     got {}",
                index + run,
                Value::Array(expected.into_iter().cloned().collect()),
                Value::Array(got.into_iter().cloned().collect()),
            ));
        }
        index += run;
    }
}

/// `request` as a string, with the blocks in its body sorted.
fn normalized_request(request: &Value) -> String {
    let mut request = request.clone();
    if let Some(body) = request.get("body").and_then(Value::as_str) {
        let mut entries: Vec<&str> = body
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(r#",{"x":"#)
            .map(|entry| entry.trim_start_matches(r#"{"x":"#))
            .collect();
        entries.sort_unstable();
        request["body"] = json!(entries.join("|"));
    }
    request.to_string()
}

/// Requests normalized by [`normalized_request`], sorted.
fn sorted_requests(requests: &[&Value]) -> Vec<String> {
    let mut normalized: Vec<String> = requests.iter().map(|r| normalized_request(r)).collect();
    normalized.sort();
    normalized
}
