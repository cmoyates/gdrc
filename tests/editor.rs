//! Port of gdpc `tests/test_editor.py`.
//!
//! Each fixture scenario is a script of editor operations that gdpc ran against a fake GDMC HTTP
//! server. Here the recorded responses are replayed in order from a mock server; the operation
//! results and the requests the editor sends must match gdpc's.

mod common;

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock, Mutex};

use common::{bv3, int, iv2, iv3, j2, j3, load_fixture};
use gdrc::block::{Block, BlockStates};
use gdrc::editor::{Editor, EditorError, EditorOptions};
use gdrc::transform::Transform;
use gdrc::vector_tools::{Box, Rect};
use gdrc::world_slice::WorldSlice;
use glam::IVec3;
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("editor"));

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").expect("write to string");
        hex
    })
}

fn body_of(spec: &Value) -> Vec<u8> {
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
struct ReplayServer {
    server: ServerGuard,
    requests: Arc<Mutex<Vec<Value>>>,
    _mocks: Vec<Mock>,
}

impl ReplayServer {
    fn new(responses: Vec<Vec<u8>>) -> Self {
        let mut server = Server::new();
        let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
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
                        sink.lock().expect("lock").push(recorded);
                        queue.lock().expect("lock").pop_front().unwrap_or_default()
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

    fn from_transcript(transcript: &[Value]) -> Self {
        for entry in transcript {
            assert_eq!(entry["response"]["status"], 200, "replay serves only 200s");
        }
        Self::new(
            transcript
                .iter()
                .map(|entry| body_of(&entry["response"]))
                .collect(),
        )
    }

    fn host(&self) -> String {
        self.server.url()
    }

    fn requests(&self) -> Vec<Value> {
        self.requests.lock().expect("lock").clone()
    }

    /// Requests as `"METHOD path body"` lines.
    fn request_lines(&self) -> Vec<String> {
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

fn transform_from(spec: &Value) -> Transform {
    Transform::new(
        spec.get("translation").map_or(IVec3::ZERO, iv3),
        spec.get("rotation").map_or(0, int),
        spec.get("flip").map_or(glam::BVec3::FALSE, bv3),
    )
}

fn transform_json(transform: &Transform) -> Value {
    let flip = transform.flip();
    json!({
        "translation": j3(transform.translation()),
        "rotation": transform.rotation(),
        "flip": [flip.x, flip.y, flip.z],
    })
}

fn block_from(spec: &Value) -> Block {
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

fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id, "states": states, "data": block.data})
}

fn box_json(build_area: &Box) -> Value {
    json!({"offset": j3(build_area.offset), "size": j3(build_area.size)})
}

fn slice_json(slice: &WorldSlice) -> Value {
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

fn usize_of(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("unsigned")).expect("fits in usize")
}

/// Builds an editor like `cases_editor._Runner`: 0 retries, the `n % len` palette picker.
fn editor_for(settings: &Value, host: String) -> Editor {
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

/// Runs one operation; `Err` holds the gdpc exception name.
fn run_op(editor: &mut Editor, op: &str, args: &Value) -> Result<Value, String> {
    let outcome = catch_unwind(AssertUnwindSafe(|| run_editor_op(editor, op, args)));
    match outcome {
        Ok(result) => result,
        Err(_) => Err("IndexError".to_owned()),
    }
}

fn place(editor: &mut Editor, op: &str, args: &Value) -> Result<Value, EditorError> {
    let replace: Option<Vec<&str>> = args.get("replace").map(|r| match r {
        Value::String(id) => vec![id.as_str()],
        other => other
            .as_array()
            .expect("replace list")
            .iter()
            .map(|id| id.as_str().expect("id"))
            .collect(),
    });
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

#[expect(
    clippy::panic_in_result_fn,
    reason = "unknown fixture ops are a test bug"
)]
fn run_editor_op(editor: &mut Editor, op: &str, args: &Value) -> Result<Value, String> {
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
                    Value::Array(ops.iter().map(|o| record(editor, &o[0], &o[1])).collect())
                })
            }
            other => panic!("unknown op {other}"),
        })
    })();
    result.map_err(|error| match error {
        EditorError::NoWorldSliceCached => "RuntimeError".to_owned(),
        other => format!("{other:?}"),
    })
}

fn record(editor: &mut Editor, op: &Value, args: &Value) -> Value {
    match run_op(editor, op.as_str().expect("op"), args) {
        Ok(result) => json!({"op": op, "args": args, "result": result}),
        Err(error) => json!({"op": op, "args": args, "error": error}),
    }
}

fn check_scenario(name: &str) {
    let scenario = &FIXTURE["scenarios"][name];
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
            )
        };
        if actual != *expected {
            failures.push(format!("expected {expected}\n     got {actual}"));
        }
    }
    if let Some(mut editor) = editor.take() {
        editor.flush_buffer().expect("final flush");
        editor.await_buffer_flushes(None);
    }
    let actual_requests = server.requests();
    for (index, entry) in transcript.iter().enumerate() {
        let expected = &entry["request"];
        match actual_requests.get(index) {
            Some(actual) if actual == expected => {}
            Some(actual) => failures.push(format!(
                "request {index}: expected {expected}\n     got {actual}"
            )),
            None => failures.push(format!("request {index} missing: {expected}")),
        }
    }
    for extra in actual_requests.iter().skip(transcript.len()) {
        failures.push(format!("unexpected request {extra}"));
    }
    assert!(failures.is_empty(), "{name}:\n{}", failures.join("\n"));
}

#[test]
fn test_fixtures_up_to_date() {
    let scenarios = FIXTURE["scenarios"].as_object().expect("scenarios");
    let names: Vec<&str> = scenarios.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "buffering",
            "caching",
            "direct",
            "drop",
            "multithreading",
            "world_slice"
        ],
        "every scenario has a fixture test"
    );
}

#[test]
fn fixture_direct() {
    check_scenario("direct");
}

#[test]
fn fixture_buffering() {
    check_scenario("buffering");
}

#[test]
fn fixture_caching() {
    check_scenario("caching");
}

#[test]
fn fixture_world_slice() {
    check_scenario("world_slice");
}

#[test]
fn fixture_multithreading() {
    check_scenario("multithreading");
}

#[test]
fn fixture_drop() {
    check_scenario("drop");
}

const STAIRS_RESPONSE: &str =
    r#"[{"x":4,"y":0,"z":0,"id":"minecraft:oak_stairs","state":{"facing":"north","half":"top"}}]"#;

fn stairs() -> Block {
    Block {
        id: Some("minecraft:oak_stairs".to_owned()),
        states: [("facing", "north"), ("half", "bottom")].into(),
        data: None,
    }
}

fn facing(block: &Block) -> &str {
    block.states.get("facing").expect("facing")
}

/// Deliberate difference: gdpc rotates the cached block in place on every `getBlock`.
#[test]
fn test_get_block_leaves_cached_block_unchanged() {
    let server = ReplayServer::new(vec![STAIRS_RESPONSE.into()]);
    let mut editor = editor_for(
        &json!({"caching": true, "transform": {"translation": [4, 0, 0], "rotation": 1}}),
        server.host(),
    );
    let facings: Vec<String> = (0..4)
        .map(|_| facing(&editor.get_block(IVec3::ZERO).expect("get_block")).to_owned())
        .collect();
    assert_eq!(facings, ["west"; 4]);
    assert_eq!(server.requests().len(), 1);
}

/// Deliberate difference: gdpc rotates the buffered block in place on every `getBlock`.
#[test]
fn test_get_block_leaves_buffered_block_unchanged() {
    let server = ReplayServer::new(vec![br#"[{"status":1}]"#.to_vec()]);
    let mut editor = editor_for(
        &json!({"buffering": true, "transform": {"rotation": 1}}),
        server.host(),
    );
    editor
        .place_block(IVec3::ZERO, &stairs(), None)
        .expect("place_block");
    for _ in 0..2 {
        assert_eq!(
            facing(&editor.get_block(IVec3::ZERO).expect("get_block")),
            "north"
        );
    }
    editor.flush_buffer().expect("flush");
    assert!(server.request_lines()[0].contains(r#""facing":"east""#));
}

#[test]
fn test_cache_lookups_do_not_refresh_recency() {
    let server = ReplayServer::new(vec![STAIRS_RESPONSE.into(); 5]);
    let mut editor = editor_for(&json!({"caching": true, "cacheLimit": 2}), server.host());
    for x in [0, 1, 0, 2, 0, 1] {
        editor
            .get_block_global(IVec3::new(x, 0, 0))
            .expect("get_block_global");
    }
    let xs: Vec<String> = server
        .request_lines()
        .iter()
        .map(|line| line.split('&').next().expect("query").to_owned())
        .collect();
    assert_eq!(
        xs,
        [
            "GET /blocks?x=0",
            "GET /blocks?x=1",
            "GET /blocks?x=2",
            "GET /blocks?x=0",
            "GET /blocks?x=1"
        ]
    );
}

#[test]
fn test_buffered_flushes_always_send_initial_do_block_updates() {
    let server = ReplayServer::new(vec![br#"[{"status":1}]"#.to_vec()]);
    let mut editor = editor_for(&json!({"buffering": true}), server.host());
    editor.set_do_block_updates(false).expect("set");
    editor
        .place_block(IVec3::ZERO, &Block::default(), None)
        .expect("place_block");
    editor.flush_buffer().expect("flush");
    assert!(
        server.request_lines()[0].starts_with("PUT /blocks?doBlockUpdates=True&spawnDrops=False ")
    );
}

#[test]
fn test_set_build_area_sends_exclusive_end() {
    let server = ReplayServer::new(vec![
        br#"[{"status":1,"message":"ok"}]"#.to_vec(),
        br#"{"xFrom":0,"yFrom":0,"zFrom":0,"xTo":4,"yTo":5,"zTo":6}"#.to_vec(),
    ]);
    let mut editor = editor_for(&json!({}), server.host());
    let area = editor
        .set_build_area(&Box::new(IVec3::ZERO, IVec3::new(4, 5, 6)))
        .expect("set_build_area");
    assert_eq!(
        server.request_lines()[0],
        "POST /command setbuildarea 0 0 0 4 5 6"
    );
    assert_eq!(
        area.size,
        IVec3::new(5, 6, 7),
        "the round trip grows the area"
    );
}

fn chunk_response() -> Vec<u8> {
    let transcript = FIXTURE["scenarios"]["world_slice"]["transcript"]
        .as_array()
        .expect("transcript");
    body_of(&transcript[0]["response"])
}

fn decay_editor(server: &ReplayServer, settings: &Value) -> Editor {
    let mut editor = editor_for(settings, server.host());
    editor
        .cache_world_slice(
            Some(Rect::new(glam::IVec2::ZERO, glam::IVec2::new(20, 20))),
            None,
        )
        .expect("cache_world_slice");
    editor
}

#[test]
fn test_placing_above_cached_world_slice_raises_after_placing() {
    let server = ReplayServer::new(vec![chunk_response(), br#"[{"status":1}]"#.to_vec()]);
    let mut editor = decay_editor(&server, &json!({"caching": true}));
    let top = IVec3::new(0, 32, 0);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        editor.place_blocks_global([top, IVec3::new(1, 0, 0)], &Block::default(), None)
    }));
    assert!(outcome.is_err(), "gdpc raises IndexError");
    assert!(editor.buffering(), "buffering is left on");
    assert_eq!(
        editor.get_block_global(top).expect("cached").id.as_deref(),
        Some("minecraft:stone")
    );
    editor.flush_buffer().expect("flush");
    assert_eq!(
        server.request_lines()[1..],
        [
            r#"PUT /blocks?doBlockUpdates=True&spawnDrops=False [{"x":0,"y":32,"z":0,"id":"minecraft:stone"}]"#
        ]
    );
}

#[test]
fn test_placing_below_cached_world_slice_marks_top_layer() {
    let server = ReplayServer::new(vec![chunk_response(), br#"[{"status":1}]"#.to_vec()]);
    let mut editor = decay_editor(&server, &json!({}));
    editor
        .place_block_global(IVec3::new(1, -17, 2), &Block::default(), None)
        .expect("place");
    let decay = editor.world_slice_decay().expect("decay");
    let set: Vec<_> = decay
        .indexed_iter()
        .filter(|(_, decayed)| **decayed)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(set, [(1, 47, 2)]);
}

#[test]
fn test_update_world_slice_without_cached_slice_fails() {
    let mut editor = editor_for(&json!({}), "http://127.0.0.1:9".to_owned());
    assert!(matches!(
        editor.update_world_slice(),
        Err(EditorError::NoWorldSliceCached)
    ));
}
