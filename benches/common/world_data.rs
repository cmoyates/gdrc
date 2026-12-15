//! Synthetic world data for benchmarks.

use gdrc::nbt::{Compound, List, NbtFile, Tag};
use serde_json::Value;

/// The synthetic chunk data recorded by gdpc's `test_world_slice.py` (first scenario).
const WORLD_SLICE_FIXTURE: &str = include_str!("../../tests/fixtures/world_slice.json");

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

/// GDMC-format chunk data: `chunks_x * chunks_z` copies of the fixture's first chunk, x fastest.
/// Covers the rect `(0, 0)..(16 chunks_x, 16 chunks_z)`.
///
/// # Panics
///
/// If the fixture is malformed or the chunk count overflows.
pub fn world_nbt(chunks_x: usize, chunks_z: usize) -> NbtFile {
    let fixture: Value = serde_json::from_str(WORLD_SLICE_FIXTURE).unwrap();
    let hex = fixture
        .pointer("/scenarios/0/chunksHex")
        .and_then(Value::as_str)
        .unwrap();
    let template = NbtFile::from_bytes(&hex_to_bytes(hex)).unwrap();
    let Some(Tag::List(chunks)) = template.root.get("Chunks") else {
        return template;
    };
    let chunk = chunks.items.first().cloned().unwrap();
    let mut root = Compound::new();
    root.push(
        "Chunks",
        Tag::List(List {
            element_type: chunks.element_type,
            items: vec![chunk; chunks_x.checked_mul(chunks_z).unwrap()],
        }),
    );
    NbtFile {
        name: template.name.clone(),
        root,
    }
}
