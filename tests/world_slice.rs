//! Port of gdpc `tests/test_world_slice.py`, on the same synthetic chunk data.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::{iv2, iv3, j3, load_fixture};
use gdrc::block::Block;
use gdrc::interface::Client;
use gdrc::nbt::{Compound, NbtFile, Tag};
use gdrc::nbt_tools::nbt_to_snbt;
use gdrc::vector_tools::Rect;
use gdrc::world_slice::{SECTION_VOLUME, WorldSlice, WorldSliceError};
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

/// Checks `sections()` (GDRC-only) against per-block lookups: every section's indices give the
/// palette entry `get_block_state_tag_global` returns at that block, and the sections cover
/// exactly the loaded sections (with one section of margin around the chunk rect and height).
#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "test code: section-local coordinates and in-range palette indices"
)]
fn check_sections_match_lookups(slice: &WorldSlice, label: &str) {
    let mut indices = [0_u16; SECTION_VOLUME];
    let mut covered = std::collections::HashSet::new();
    for section in slice.sections() {
        let origin = section.origin();
        assert_eq!(origin % 16, IVec3::ZERO, "{label}: origin {origin}");
        assert!(covered.insert(origin), "{label}: section {origin} repeated");
        let palette = section.palette();
        section.block_indices(&mut indices).unwrap();
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let storage = usize::try_from(y * 256 + z * 16 + x).unwrap();
                    let entry = &palette[usize::from(indices[storage])];
                    let position = origin + IVec3::new(x, y, z);
                    assert_eq!(
                        slice.get_block_state_tag_global(position).unwrap(),
                        entry.as_compound(),
                        "{label}: block at {position}"
                    );
                }
            }
        }
    }
    // Coverage, section by section, one section of margin around the chunk rect and height.
    let chunks = slice.chunk_rect();
    for x in chunks.offset.x - 1..=chunks.offset.x + chunks.size.x {
        for z in chunks.offset.y - 1..=chunks.offset.y + chunks.size.y {
            for y in slice.y_begin() / 16 - 1..=slice.y_end() / 16 {
                let origin = IVec3::new(x, y, z) * 16;
                // Biome counts exist exactly for loaded sections.
                let loaded = slice
                    .get_biome_counts_in_chunk_global(origin)
                    .unwrap()
                    .is_some();
                assert_eq!(
                    covered.contains(&origin),
                    loaded,
                    "{label}: coverage of section {origin}"
                );
            }
        }
    }
}

#[test]
fn sections_match_per_block_lookups() {
    for scenario in scenarios() {
        let slice = load(scenario).unwrap();
        check_sections_match_lookups(&slice, &scenario["repr"].to_string());
    }
}

#[test]
fn sections_match_per_block_lookups_on_a_live_dump() {
    let bytes = include_bytes!("../benches/fixtures/live_chunks_4x4.nbt.gz");
    let nbt = NbtFile::from_gzip_bytes(bytes).unwrap();
    let slice = WorldSlice::from_nbt(Rect::new(IVec2::ZERO, IVec2::splat(64)), nbt, None).unwrap();
    assert_eq!(
        slice.sections().count(),
        16 * 24,
        "every section of 4×4 chunks"
    );
    check_sections_match_lookups(&slice, "live dump");
}

/// One chunk with one section whose first block state index (5) is past its 2-entry palette.
fn corrupt_index_slice() -> WorldSlice {
    let list = |element_type: u8, items: Vec<Tag>| {
        Tag::List(gdrc::nbt::List {
            element_type,
            items,
        })
    };
    let state = |name: &str| {
        let mut state = Compound::new();
        state.push("Name", Tag::String(name.to_owned()));
        Tag::Compound(state)
    };
    // 2 entries pack at 4 bits (16 per long); the first entry is 5.
    let mut data = vec![0_i64; 256];
    *data.first_mut().unwrap() = 5;
    let mut block_states = Compound::new();
    block_states.push(
        "palette",
        list(10, vec![state("minecraft:air"), state("minecraft:stone")]),
    );
    block_states.push("data", Tag::LongArray(data));
    let mut biomes = Compound::new();
    biomes.push(
        "palette",
        list(8, vec![Tag::String("minecraft:plains".to_owned())]),
    );
    let mut section = Compound::new();
    section.push("Y", Tag::Byte(0));
    section.push("block_states", Tag::Compound(block_states));
    section.push("biomes", Tag::Compound(biomes));
    let mut chunk = Compound::new();
    chunk.push("yPos", Tag::Int(0));
    chunk.push("Heightmaps", Tag::Compound(Compound::new()));
    chunk.push("sections", list(10, vec![Tag::Compound(section)]));
    let mut root = Compound::new();
    root.push("Chunks", list(10, vec![Tag::Compound(chunk)]));
    let nbt = NbtFile {
        name: String::new(),
        root,
    };
    WorldSlice::from_nbt(Rect::new(IVec2::ZERO, IVec2::splat(16)), nbt, Some(&[])).unwrap()
}

#[test]
fn section_block_indices_out_of_palette_range_are_an_error() {
    let slice = corrupt_index_slice();
    assert!(matches!(
        slice.get_block_state_tag_global(IVec3::ZERO),
        Err(WorldSliceError::InvalidChunkData(_))
    ));
    let section = slice.sections().next().unwrap();
    let mut indices = [0_u16; SECTION_VOLUME];
    assert!(matches!(
        section.block_indices(&mut indices),
        Err(WorldSliceError::InvalidChunkData(_))
    ));
}
