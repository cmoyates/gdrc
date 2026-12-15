//! Port of gdpc `tests/test_interface.py`: replays each recorded case against a mockito server
//! with the same canned response, then compares the request gdrc sent and its result with gdpc's.

#![cfg(test)]

pub mod common;

use std::net::TcpListener;
use std::sync::{Arc, LazyLock, Mutex};

use common::{int, iv2, iv3, j3, load_fixture, rotation_mod_4};
use gdrc::block::{Block, BlockStates};
use gdrc::interface::{BlockUpdates, Client, HeightmapRequest, InterfaceError, StructurePlacement};
use gdrc::vector_tools::Rotation;
use glam::{BVec2, IVec3};
use mockito::{Matcher, Mock, Server};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("interface"));

/// Functions whose JSON body gdrc writes with `serde_json` (compact, sorted keys) instead of
/// Python's `json.dumps`: compare those bodies as parsed JSON.
const JSON_BODY_FUNCTIONS: &[&str] = &["placeEntities", "updateEntities", "removeEntities"];

#[derive(Debug)]
struct Captured {
    method: String,
    path: String,
    accept: String,
    accept_encoding: String,
    body: Vec<u8>,
}

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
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

fn opt_str<'a>(a: &'a Value, key: &str) -> Option<&'a str> {
    a.get(key).and_then(Value::as_str)
}

fn opt_bool(a: &Value, key: &str) -> Option<bool> {
    a.get(key).and_then(Value::as_bool)
}

fn opt_iv3(a: &Value, key: &str) -> Option<IVec3> {
    a.get(key).filter(|v| !v.is_null()).map(iv3)
}

fn updates(a: &Value) -> BlockUpdates {
    opt_str(a, "customFlags")
        .filter(|flags| !flags.is_empty())
        .map_or_else(
            || BlockUpdates::Flags {
                do_block_updates: opt_bool(a, "doBlockUpdates").unwrap_or(true),
                spawn_drops: opt_bool(a, "spawnDrops").unwrap_or(false),
            },
            |flags| BlockUpdates::Custom(flags.to_owned()),
        )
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
                        pair[0].as_str().unwrap().to_owned(),
                        pair[1].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Block {
        id: Some(spec["id"].as_str().unwrap().into()),
        states,
        data: opt_str(spec, "data").map(Into::into),
    }
}

fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id.as_deref(), "states": states, "data": block.data.as_deref()})
}

fn run(client: &Client, function: &str, a: &Value) -> Result<Value, InterfaceError> {
    match function {
        "getBlocks" | "getBiomes" | "placeBlocks" | "runCommand" | "getBuildArea" => {
            run_blocks(client, function, a)
        }
        "getChunks" | "placeStructure" | "getStructure" | "getHeightmap" => {
            run_world(client, function, a)
        }
        _ => run_entities(client, function, a),
    }
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "unknown fixture functions are a test bug"
)]
fn run_blocks(client: &Client, function: &str, a: &Value) -> Result<Value, InterfaceError> {
    let dimension = opt_str(a, "dimension");
    Ok(match function {
        "getBlocks" => {
            let blocks = client.get_blocks(
                iv3(&a["position"]),
                opt_iv3(a, "size"),
                dimension,
                opt_bool(a, "includeState").unwrap_or(true),
                opt_bool(a, "includeData").unwrap_or(true),
            )?;
            blocks
                .iter()
                .map(|(pos, block)| json!([j3(*pos), block_json(block)]))
                .collect()
        }
        "getBiomes" => {
            let biomes = client.get_biomes(iv3(&a["position"]), opt_iv3(a, "size"), dimension)?;
            biomes
                .iter()
                .map(|(pos, id)| json!([j3(*pos), id]))
                .collect()
        }
        "placeBlocks" => {
            let blocks: Vec<(IVec3, Block)> = a["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| (iv3(&entry[0]), block_from(&entry[1])))
                .collect();
            let results =
                client.place_blocks(blocks.iter().map(|(p, b)| (*p, b)), dimension, &updates(a))?;
            results
                .iter()
                .map(|result| match result {
                    Ok(status) => json!([true, status]),
                    Err(message) => json!([false, message]),
                })
                .collect()
        }
        "runCommand" => {
            let results = client.run_command(a["command"].as_str().unwrap(), dimension)?;
            results
                .iter()
                .map(|r| json!([r.success, r.message]))
                .collect()
        }
        // "getBuildArea", the last function `run` routes here.
        _ => {
            assert_eq!(
                function, "getBuildArea",
                "no Rust dispatch for fixture function {function}"
            );
            let area = client.get_build_area()?;
            json!({"offset": j3(area.offset), "size": j3(area.size)})
        }
    })
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "unknown fixture functions are a test bug"
)]
fn run_world(client: &Client, function: &str, a: &Value) -> Result<Value, InterfaceError> {
    let dimension = opt_str(a, "dimension");
    Ok(match function {
        "getChunks" => {
            let position = iv2(&a["position"]);
            let size = a.get("size").map(iv2);
            if opt_bool(a, "asBytes").unwrap_or(false) {
                json!({"hex": bytes_to_hex(&client.get_chunks_bytes(position, size, dimension)?)})
            } else {
                json!(client.get_chunks_text(position, size, dimension)?)
            }
        }
        "placeStructure" => {
            let mirror = a
                .get("mirror")
                .map(|m| BVec2::new(int(&m[0]) != 0, int(&m[1]) != 0));
            let options = StructurePlacement {
                mirror,
                rotate: a.get("rotate").filter(|v| !v.is_null()).map(rotation_mod_4),
                pivot: opt_iv3(a, "pivot"),
                include_entities: opt_bool(a, "includeEntities"),
                dimension,
                updates: updates(a),
            };
            let data = hex_to_bytes(a["structureData"].as_str().unwrap());
            client.place_structure(&data, iv3(&a["position"]), &options)?
        }
        "getStructure" => {
            let compressed = a
                .get("returnCompressed")
                .is_none_or(|v| v.as_bool() == Some(true));
            let data = client.get_structure(
                iv3(&a["position"]),
                iv3(&a["size"]),
                dimension,
                opt_bool(a, "includeEntities"),
                compressed,
            )?;
            json!({"hex": bytes_to_hex(&data)})
        }
        // "getHeightmap", the last function `run` routes here.
        _ => {
            assert_eq!(
                function, "getHeightmap",
                "no Rust dispatch for fixture function {function}"
            );
            let blocks: Option<Vec<&str>> = a
                .get("blocks")
                .and_then(Value::as_array)
                .map(|blocks| blocks.iter().map(|b| b.as_str().unwrap()).collect());
            let request = HeightmapRequest {
                position: opt_iv3(a, "position"),
                size: opt_iv3(a, "size"),
                heightmap_type: opt_str(a, "heightmapType"),
                blocks: blocks.as_deref(),
                y_min: a.get("yMin").map(int),
                y_max: a.get("yMax").map(int),
                dimension,
            };
            let heightmap = client.get_heightmap(&request)?;
            heightmap
                .rows()
                .into_iter()
                .map(|row| row.to_vec())
                .collect::<Vec<_>>()
                .into()
        }
    })
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "unknown fixture functions are a test bug"
)]
fn run_entities(client: &Client, function: &str, a: &Value) -> Result<Value, InterfaceError> {
    let dimension = opt_str(a, "dimension");
    Ok(match function {
        "placeEntities" => client.place_entities(&a["entities"], iv3(&a["position"]), dimension)?,
        "updateEntities" => client.update_entities(&a["entities"], dimension)?,
        "removeEntities" => {
            let uuids: Vec<&str> = a["entities"]
                .as_array()
                .unwrap()
                .iter()
                .map(|u| u.as_str().unwrap())
                .collect();
            client.remove_entities(&uuids, dimension)?
        }
        "getEntities" => client.get_entities(
            opt_str(a, "selector"),
            opt_bool(a, "includeData").unwrap_or(true),
            dimension,
        )?,
        "getPlayers" => client.get_players(
            opt_str(a, "selector"),
            opt_bool(a, "includeData").unwrap_or(true),
            dimension,
        )?,
        // "getVersion", the last of `COVERED`.
        _ => {
            assert_eq!(
                function, "getVersion",
                "no Rust dispatch for fixture function {function}"
            );
            json!(client.get_version()?)
        }
    })
}

fn error_matches(expected: &str, error: &InterfaceError) -> bool {
    match expected {
        "InterfaceConnectionError" => matches!(error, InterfaceError::Connection { .. }),
        "InterfaceInternalError" => matches!(error, InterfaceError::Internal),
        "BuildAreaNotSetError" => matches!(error, InterfaceError::BuildAreaNotSet),
        "JSONDecodeError" | "KeyError" | "TypeError" => {
            matches!(error, InterfaceError::InvalidResponse(_))
        }
        _ => false,
    }
}

fn closed_port_host() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

/// Starts a mock that records the request and replies with the case's canned response.
/// Returns the host to call and the mock; a case without a response gets a closed port.
fn start_mock(
    server: &mut Server,
    record: &Value,
    captured: &Arc<Mutex<Vec<Captured>>>,
) -> (String, Option<Mock>) {
    let Some(response) = record.get("response").filter(|r| !r.is_null()) else {
        return (closed_port_host(), None);
    };
    let method = record["requests"].get(0).unwrap()["method"]
        .as_str()
        .unwrap();
    let body = body_of(response);
    let status = usize::try_from(response["status"].as_u64().unwrap()).unwrap();
    let mut mock = server
        .mock(method, Matcher::Any)
        .match_query(Matcher::Any)
        .with_status(status)
        .with_header("content-length", &body.len().to_string());
    if let Some(headers) = response.get("headers").and_then(Value::as_object) {
        for (name, value) in headers {
            mock = mock.with_header(name, value.as_str().unwrap());
        }
    }
    let sink = Arc::clone(captured);
    let mock = mock
        .with_body_from_request(move |request| {
            let header = |name: &str| {
                request
                    .header(name)
                    .first()
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned()
            };
            sink.lock().unwrap().push(Captured {
                method: request.method().to_owned(),
                path: request.path_and_query().to_owned(),
                accept: header("accept"),
                accept_encoding: header("accept-encoding"),
                body: request.body().cloned().unwrap_or_default(),
            });
            body.clone()
        })
        .create();
    (server.url(), Some(mock))
}

/// Compares the requests gdrc sent with the ones gdpc sent.
fn compare_requests(
    function: &str,
    record: &Value,
    captured: &[Captured],
    failures: &mut Vec<String>,
) {
    let args = &record["args"];
    let expected_requests = record["requests"].as_array().unwrap();
    if captured.len() != expected_requests.len() {
        failures.push(format!(
            "{args}: {} requests, expected {}",
            captured.len(),
            expected_requests.len()
        ));
    }
    for (actual, expected) in captured.iter().zip(expected_requests) {
        let expected_body = body_of(expected);
        let body_matches = if JSON_BODY_FUNCTIONS.contains(&function) {
            serde_json::from_slice::<Value>(&actual.body).ok()
                == serde_json::from_slice::<Value>(&expected_body).ok()
        } else {
            actual.body == expected_body
        };
        let headers = &expected["headers"];
        let matches = actual.method == expected["method"]
            && actual.path == expected["path"]
            && actual.accept == headers["Accept"]
            && actual.accept_encoding == headers["Accept-Encoding"]
            && body_matches;
        if !matches {
            failures.push(format!(
                "{args}: request differs\n  expected {expected}\n  actual   {actual:?} body={}",
                String::from_utf8_lossy(&actual.body)
            ));
        }
    }
}

/// Replays every recorded case of `function`, collecting differences.
fn check_function(function: &str) {
    let records = FIXTURE
        .get("cases")
        .and_then(|cases| cases.get(function))
        .and_then(Value::as_array)
        .unwrap();
    let mut server = Server::new();
    let mut failures = Vec::new();
    for record in records {
        let args = &record["args"];
        let captured = Arc::new(Mutex::new(Vec::<Captured>::new()));
        let (host, mock) = start_mock(&mut server, record, &captured);
        let outcome = run(&Client::new(host), function, args);
        match (record.get("error").and_then(Value::as_str), &outcome) {
            (Some(expected), Err(error)) if error_matches(expected, error) => {}
            (Some(expected), _) => {
                failures.push(format!("{args}: expected {expected}, got {outcome:?}"));
            }
            (None, Err(error)) => failures.push(format!("{args}: unexpected error {error:?}")),
            (None, Ok(actual)) if actual != &record["result"] => failures.push(format!(
                "{args}:\n  expected {}\n  actual   {actual}",
                record["result"]
            )),
            (None, Ok(_)) => {}
        }
        compare_requests(function, record, &captured.lock().unwrap(), &mut failures);
        if let Some(mock) = mock {
            mock.remove();
        }
    }
    assert!(
        failures.is_empty(),
        "{function}: {} of {} cases differ:\n{}",
        failures.len(),
        records.len(),
        failures.join("\n")
    );
}

macro_rules! fixture_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        const COVERED: &[&str] = &[$($name),*];
        $(
            #[test]
            fn $test() {
                check_function($name);
            }
        )*
    };
}

fixture_tests! {
    fixture_get_blocks => "getBlocks",
    fixture_get_biomes => "getBiomes",
    fixture_place_blocks => "placeBlocks",
    fixture_run_command => "runCommand",
    fixture_get_build_area => "getBuildArea",
    fixture_get_chunks => "getChunks",
    fixture_place_structure => "placeStructure",
    fixture_get_structure => "getStructure",
    fixture_get_heightmap => "getHeightmap",
    fixture_place_entities => "placeEntities",
    fixture_update_entities => "updateEntities",
    fixture_remove_entities => "removeEntities",
    fixture_get_entities => "getEntities",
    fixture_get_players => "getPlayers",
    fixture_get_version => "getVersion",
}

#[test]
fn test_fixtures_up_to_date() {
    let recorded: Vec<&String> = FIXTURE
        .get("cases")
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .collect();
    let missing: Vec<_> = recorded
        .iter()
        .filter(|name| !COVERED.contains(&name.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "fixture functions without a Rust test: {missing:?}"
    );
}

/// Sends one request to a mock that accepts anything, returning the path and headers it saw.
fn capture(
    method: &str,
    response_body: &str,
    call: impl FnOnce(&Client),
) -> (String, String, String) {
    let mut server = Server::new();
    let seen = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&seen);
    let body = response_body.to_owned();
    let _mock = server
        .mock(method, Matcher::Any)
        .match_query(Matcher::Any)
        .with_body_from_request(move |request| {
            let text =
                String::from_utf8_lossy(request.body().map_or(&[][..], Vec::as_slice)).into_owned();
            let encoding = request
                .header("accept-encoding")
                .first()
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            *sink.lock().unwrap() = Some((request.path_and_query().to_owned(), encoding, text));
            body.clone().into()
        })
        .create();
    call(&Client::new(server.url()));
    drop(server);
    let seen = seen.lock().unwrap().take();
    seen.unwrap()
}

#[test]
fn test_bool_query_parameters_use_python_spelling() {
    let (path, _, _) = capture("GET", "[]", |client| {
        client.get_entities(None, false, None).unwrap();
    });
    assert_eq!(path, "/entities?includeData=False");
}

#[test]
fn test_return_compressed_false_still_accepts_gzip() {
    let (_, encoding, _) = capture("GET", "", |client| {
        client
            .get_structure(IVec3::ZERO, IVec3::ONE, None, None, false)
            .unwrap();
    });
    assert_eq!(encoding, "gzip, deflate");
}

#[test]
fn test_place_blocks_data_is_python_repr() {
    let chest = Block {
        data: Some("{Items:[]}".into()),
        ..Block::new("minecraft:chest")
    };
    let (_, _, body) = capture("PUT", "[]", |client| {
        client
            .place_blocks([(IVec3::ZERO, &chest)], None, &BlockUpdates::default())
            .unwrap();
    });
    assert_eq!(
        body,
        "[{\"x\":0,\"y\":0,\"z\":0,\"id\":\"minecraft:chest\",\"data\":'{Items:[]}'}]"
    );
}

#[test]
fn test_mirror_on_both_axes_becomes_rotation() {
    let options = StructurePlacement {
        mirror: Some(BVec2::TRUE),
        rotate: Some(Rotation::Quarter),
        ..StructurePlacement::default()
    };
    let (path, _, _) = capture("POST", "{}", |client| {
        client.place_structure(&[], IVec3::ZERO, &options).unwrap();
    });
    assert!(
        path.contains("rotate=3") && !path.contains("mirror"),
        "{path}"
    );
}

#[test]
fn test_place_blocks_escapes_block_ids() {
    // gdrc difference: gdpc writes the ID unescaped, which lets `"` inject JSON.
    let weird = Block::new("minecraft:x\",\"data\":\"{}");
    let (_, _, body) = capture("PUT", "[]", |client| {
        client
            .place_blocks([(IVec3::ZERO, &weird)], None, &BlockUpdates::default())
            .unwrap();
    });
    assert_eq!(
        body,
        r#"[{"x":0,"y":0,"z":0,"id":"minecraft:x\",\"data\":\"{}"}]"#
    );
}
