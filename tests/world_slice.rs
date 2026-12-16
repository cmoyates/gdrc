//! Port of gdpc `tests/test_world_slice.py`, on the same synthetic chunk data.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::{iv2, iv3, j3, load_fixture};
use gdrc::block::Block;
use gdrc::interface::Client;
use gdrc::nbt::{NbtFile, Tag};
use gdrc::nbt_tools::nbt_to_snbt;
use gdrc::vector_tools::Rect;
use gdrc::world_slice::{WorldSlice, WorldSliceError};
use glam::{IVec2, IVec3};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("world_slice"));

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn rect_from(value: &Value) -> Rect {
    Rect::new(iv2(&value["offset"]), iv2(&value["size"]))
}

fn rect_json(rect: Rect) -> Value {
    json!({"offset": [rect.offset.x, rect.offset.y], "size": [rect.size.x, rect.size.y]})
}

fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id.as_deref(), "states": states, "data": block.data.as_deref()})
}

fn heightmap_types(scenario: &Value) -> Option<Vec<&str>> {
    scenario["heightmapTypes"]
        .as_array()
        .map(|types| types.iter().map(|t| t.as_str().unwrap()).collect())
}

fn load(scenario: &Value) -> Result<WorldSlice, WorldSliceError> {
    let bytes = hex_to_bytes(scenario["chunksHex"].as_str().unwrap());
    let types = heightmap_types(scenario);
    WorldSlice::from_nbt(
        rect_from(&scenario["rect"]),
        NbtFile::from_bytes(&bytes)?,
        types.as_deref(),
    )
}

fn scenarios() -> &'static [Value] {
    FIXTURE.get("scenarios").unwrap().as_array().unwrap()
}

/// Collects mismatches for one scenario, so a failure lists everything that differs.
fn compare(label: &str, expected: &Value, actual: &Value, failures: &mut Vec<String>) {
    if expected != actual {
        failures.push(format!(
            "{label}:\n  expected {expected}\n  actual   {actual}"
        ));
    }
}

fn assert_no_failures(failures: &[String]) {
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn fixture_properties() {
    let mut failures = Vec::new();
    for scenario in scenarios() {
        let slice = load(scenario).unwrap();
        let name = slice.to_string();
        compare("repr", &scenario["repr"], &json!(name), &mut failures);
        compare(
            "chunkRect",
            &scenario["chunkRect"],
            &rect_json(slice.chunk_rect()),
            &mut failures,
        );
        compare(
            "yBegin",
            &scenario["yBegin"],
            &json!(slice.y_begin()),
            &mut failures,
        );
        compare(
            "yEnd",
            &scenario["yEnd"],
            &json!(slice.y_end()),
            &mut failures,
        );
        compare(
            "ySize",
            &scenario["ySize"],
            &json!(slice.y_size()),
            &mut failures,
        );
        let area = slice.bounding_box();
        compare(
            "box",
            &scenario["box"],
            &json!({"offset": j3(area.offset), "size": j3(area.size)}),
            &mut failures,
        );
    }
    assert_no_failures(&failures);
}

#[test]
fn fixture_heightmaps() {
    let mut failures = Vec::new();
    for scenario in scenarios() {
        let slice = load(scenario).unwrap();
        let actual: Vec<Value> = slice
            .heightmaps()
            .iter()
            .map(|(name, heightmap)| {
                let rows: Vec<Vec<i32>> = heightmap
                    .rows()
                    .into_iter()
                    .map(|row| row.to_vec())
                    .collect();
                json!([name, rows])
            })
            .collect();
        compare(
            &format!("{} heightmaps", scenario["repr"]),
            &scenario["heightmaps"],
            &json!(actual),
            &mut failures,
        );
    }
    assert_no_failures(&failures);
}

#[test]
fn fixture_local_lookups() {
    let mut failures = Vec::new();
    for scenario in scenarios() {
        let slice = load(scenario).unwrap();
        for expected in scenario["positions"].as_array().unwrap() {
            let position = iv3(&expected["position"]);
            let state_tag = slice
                .get_block_state_tag(position)
                .unwrap()
                .map(|tag| nbt_to_snbt(&Tag::Compound(tag.clone())));
            let actual = json!({
                "position": expected["position"],
                "block": block_json(&slice.get_block(position).unwrap()),
                "biome": slice.get_biome(position).unwrap(),
                "stateTag": state_tag,
                "sectionPosition": j3(slice.get_chunk_section_position(position).unwrap()),
            });
            compare(
                &format!("{} {position}", scenario["repr"]),
                expected,
                &actual,
                &mut failures,
            );
        }
    }
    assert_no_failures(&failures);
}

#[test]
fn fixture_global_lookups() {
    let mut failures = Vec::new();
    for scenario in scenarios() {
        let slice = load(scenario).unwrap();
        for expected in scenario["globalPositions"].as_array().unwrap() {
            let position = iv3(&expected["position"]);
            let actual = json!({
                "position": expected["position"],
                "block": block_json(&slice.get_block_global(position).unwrap()),
                "biome": slice.get_biome_global(position).unwrap(),
                "sectionPosition": j3(slice.get_chunk_section_position_global(position).unwrap()),
            });
            compare(
                &format!("{} {position}", scenario["repr"]),
                expected,
                &actual,
                &mut failures,
            );
        }
    }
    assert_no_failures(&failures);
}

#[test]
fn fixture_chunk_biomes() {
    let mut failures = Vec::new();
    for scenario in scenarios() {
        let slice = load(scenario).unwrap();
        for expected in scenario["chunkBiomes"].as_array().unwrap() {
            let position = iv3(&expected["position"]);
            let actual = json!({
                "position": expected["position"],
                "counts": slice.get_biome_counts_in_chunk(position).unwrap(),
                "primary": slice.get_primary_biome_in_chunk(position).unwrap(),
            });
            compare(
                &format!("{} {position}", scenario["repr"]),
                expected,
                &actual,
                &mut failures,
            );
        }
    }
    assert_no_failures(&failures);
}

#[test]
fn fixture_errors() {
    for case in FIXTURE.get("errors").unwrap().as_array().unwrap() {
        let bytes = hex_to_bytes(case["chunksHex"].as_str().unwrap());
        let result = NbtFile::from_bytes(&bytes)
            .map_err(WorldSliceError::from)
            .and_then(|nbt| WorldSlice::from_nbt(rect_from(&case["rect"]), nbt, None));
        let error = case["error"].as_str().unwrap();
        let matches = if error == "MalformedFileError" {
            matches!(result, Err(WorldSliceError::Nbt(_)))
        } else {
            assert!(
                matches!(error, "ValueError" | "IndexError" | "KeyError"),
                "unmapped gdpc error {error}"
            );
            matches!(result, Err(WorldSliceError::InvalidChunkData(_)))
        };
        assert!(
            matches,
            "{}: expected {}, got {result:?}",
            case["rect"], case["error"]
        );
    }
}

#[test]
fn fixture_chunk_request() {
    // `WorldSlice::new` asks the interface for the chunks the rect overlaps, as raw bytes.
    for scenario in scenarios() {
        let requested = &scenario["requested"];
        let position = iv2(&requested["position"]);
        let size = iv2(&requested["size"]);
        let mut query = format!(
            "x={}&z={}&dx={}&dz={}",
            position.x, position.y, size.x, size.y
        );
        if let Some(dimension) = requested["dimension"].as_str() {
            query = format!("{query}&dimension={dimension}");
        }
        let mut server = mockito::Server::new();
        let mock = server
            .mock("GET", "/chunks")
            .match_query(mockito::Matcher::Exact(query))
            .match_header("accept", "application/octet-stream")
            .with_body(hex_to_bytes(scenario["chunksHex"].as_str().unwrap()))
            .create();
        let types = heightmap_types(scenario);
        let slice = WorldSlice::new(
            &Client::new(server.url()),
            rect_from(&scenario["rect"]),
            scenario["dimension"].as_str(),
            types.as_deref(),
        )
        .unwrap();
        mock.assert();
        drop(server);
        assert_eq!(
            json!(slice.to_string()),
            scenario["repr"],
            "slice from requested chunks"
        );
    }
}

fn single_palette_slice(rect: Rect) -> WorldSlice {
    // Scenario 3 has one chunk at (1, 1) with a single-palette section and a full section.
    let scenario = scenarios().get(2).unwrap();
    let bytes = hex_to_bytes(scenario["chunksHex"].as_str().unwrap());
    WorldSlice::from_nbt(
        rect,
        NbtFile::from_bytes(&bytes).unwrap(),
        Some(&["OCEAN_FLOOR"]),
    )
    .unwrap()
}

#[test]
fn test_positions_outside_rect_but_inside_loaded_chunks_return_blocks() {
    let slice = single_palette_slice(Rect::new(IVec2::new(20, 20), IVec2::new(2, 2)));
    let y = slice.y_begin();
    assert_ne!(
        slice
            .get_block(IVec3::new(-4, y, -4))
            .unwrap()
            .id
            .as_deref(),
        Some("minecraft:void_air"),
        "inside a loaded chunk"
    );
    assert_eq!(
        slice.get_block(IVec3::new(-5, y, 0)).unwrap().id.as_deref(),
        Some("minecraft:void_air"),
        "outside loaded chunks"
    );
}

#[test]
fn test_positions_outside_world_height_return_void_air() {
    let slice = single_palette_slice(Rect::new(IVec2::splat(16), IVec2::splat(16)));
    assert_eq!(
        slice
            .get_block(IVec3::new(0, slice.y_end(), 0))
            .unwrap()
            .id
            .as_deref(),
        Some("minecraft:void_air"),
        "above world height"
    );
    assert_eq!(
        slice
            .get_biome(IVec3::new(0, slice.y_begin().checked_sub(1).unwrap(), 0))
            .unwrap(),
        "",
        "below world height"
    );
}

#[test]
fn test_skipped_sections_have_no_blocks() {
    // Scenario 2's chunk has an empty or missing block_states section somewhere: find one.
    let scenario = scenarios().get(1).unwrap();
    let slice = load(scenario).unwrap();
    let skipped = (slice.y_begin()..slice.y_end()).step_by(16).find(|&y| {
        slice
            .get_block_state_tag(IVec3::new(0, y, 0))
            .unwrap()
            .is_none()
            && slice
                .get_chunk_section_position(IVec3::new(0, y, 0))
                .unwrap()
                .x
                == 0
    });
    let y = skipped.unwrap();
    assert_eq!(
        slice
            .get_biome_counts_in_chunk(IVec3::new(0, y, 0))
            .unwrap(),
        None,
        "skipped section has no biome counts"
    );
}

/// `biome_str` / `biome_str_global` (GDRC-only, borrowed) agree with `get_biome` /
/// `get_biome_global` everywhere: across and just outside every scenario's loaded chunks and
/// height range, and at the fixture positions.
#[test]
fn biome_str_matches_get_biome() {
    for scenario in scenarios() {
        let slice = load(scenario).unwrap();
        let chunks = slice.chunk_rect();
        let begin = chunks.offset.checked_mul(IVec2::splat(16)).unwrap() - IVec2::ONE;
        let end = chunks
            .offset
            .checked_add(chunks.size)
            .unwrap()
            .checked_mul(IVec2::splat(16))
            .unwrap()
            + IVec2::ONE;
        let ys = slice.y_begin().checked_sub(1).unwrap()..=slice.y_end();
        for x in (begin.x..=end.x).step_by(3) {
            for z in (begin.y..=end.y).step_by(3) {
                for y in ys.clone().step_by(5) {
                    let position = IVec3::new(x, y, z);
                    assert_eq!(
                        format!("{:?}", slice.biome_str_global(position)),
                        format!("{:?}", slice.get_biome_global(position)),
                        "{} global {position}",
                        scenario["repr"]
                    );
                }
            }
        }
        for expected in scenario["positions"].as_array().unwrap() {
            let position = iv3(&expected["position"]);
            assert_eq!(
                format!("{:?}", slice.biome_str(position)),
                format!("{:?}", slice.get_biome(position)),
                "{} local {position}",
                scenario["repr"]
            );
        }
    }
}
