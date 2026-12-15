//! Port of gdpc `tests/test_block.py`.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::{bv3, check_cases, load_fixture, rotation_mod_4};
use gdrc::block::{Block, BlockStates};
use gdrc::nbt::NbtFile;
use gdrc::vector_tools::Rotation;
use glam::BVec3;
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("block"));

fn block_from(a: &Value) -> Block {
    let states: BlockStates = a["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| {
            (
                pair[0].as_str().unwrap().to_owned(),
                pair[1].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    Block {
        id: a["id"].as_str().map(Into::into),
        states,
        data: a["data"].as_str().map(Into::into),
    }
}

fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id.as_deref(), "states": states, "data": block.data.as_deref()})
}

fn compound_from_hex(hex: &str) -> NbtFile {
    let bytes: Vec<u8> = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    NbtFile::from_bytes(&bytes).unwrap()
}

fn run_case(name: &str, a: &Value) -> Value {
    assert!(
        COVERED.contains(&name),
        "no Rust dispatch for fixture function {name}"
    );
    match name {
        "Block.str" => json!(block_from(a).to_string()),
        "Block.stateString" => json!(block_from(a).state_string()),
        "Block.transformed" => block_json(
            &block_from(a)
                .transformed(rotation_mod_4(&a["rotation"]), bv3(&a["flip"]))
                .unwrap(),
        ),
        _ => {
            let state = compound_from_hex(a["stateTag"].as_str().unwrap());
            let entity = a["entityTag"].as_str().map(compound_from_hex);
            let block =
                Block::from_block_state_tag(&state.root, entity.as_ref().map(|f| &f.root)).unwrap();
            block_json(&block)
        }
    }
}

macro_rules! fixture_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        const COVERED: &[&str] = &[$($name),*];
        $(
            #[test]
            fn $test() {
                check_cases(&FIXTURE.get("cases").unwrap(), $name, run_case);
            }
        )*
    };
}

fixture_tests! {
    fixture_block_str => "Block.str",
    fixture_block_state_string => "Block.stateString",
    fixture_block_transformed => "Block.transformed",
    // Last `run_case` arm (`_`).
    fixture_block_from_block_state_tag => "Block.fromBlockStateTag",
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

#[test]
fn test_nothing_block_renders_empty() {
    let mut nothing = Block {
        id: None,
        states: [("facing", "north")].into(),
        data: Some("{Items:[]}".into()),
    };
    assert_eq!(nothing.to_string(), "", "no id renders empty");
    nothing.id = Some("".into());
    assert_eq!(nothing.to_string(), "", "empty id renders empty");
}

#[test]
fn test_str_appends_data_without_separator() {
    let chest = Block {
        id: Some("minecraft:chest".into()),
        states: [("facing", "south")].into(),
        data: Some("{Items:[]}".into()),
    };
    assert_eq!(
        chest.to_string(),
        "minecraft:chest[facing=south]{Items:[]}",
        "data follows states directly"
    );
}

#[test]
fn test_transform_flips_before_rotating() {
    let mut stairs = Block::new("minecraft:oak_stairs");
    stairs.states.insert("facing", "east");
    let transformed = stairs
        .transformed(Rotation::Quarter, BVec3::new(true, false, false))
        .unwrap();
    assert_eq!(
        transformed.states.get("facing"),
        Some("north"),
        "east flipped to west, then rotated to north"
    );
}

#[test]
fn test_half_is_flipped_only_for_bottom_and_top() {
    let flip_y = BVec3::new(false, true, false);
    let door = Block {
        states: [("half", "lower")].into(),
        ..Block::new("x")
    };
    assert_eq!(
        door.transformed(Rotation::Zero, flip_y)
            .unwrap()
            .states
            .get("half"),
        Some("lower"),
        "door half is not flipped"
    );
    let stairs = Block {
        states: [("half", "top")].into(),
        ..Block::new("x")
    };
    assert_eq!(
        stairs
            .transformed(Rotation::Zero, flip_y)
            .unwrap()
            .states
            .get("half"),
        Some("bottom"),
        "top flips to bottom"
    );
}

/// gdrc check (gdpc's dataclass equality compares states as a `dict`): state order does not
/// matter for equality or hashing.
#[test]
fn test_block_equality_ignores_state_order() {
    use std::collections::HashSet;

    let ordered = Block {
        states: [("facing", "north"), ("half", "top")].into(),
        ..Block::new("minecraft:oak_stairs")
    };
    let reversed = Block {
        states: [("half", "top"), ("facing", "north")].into(),
        ..Block::new("minecraft:oak_stairs")
    };
    let other = Block {
        states: [("half", "bottom"), ("facing", "north")].into(),
        ..Block::new("minecraft:oak_stairs")
    };
    assert_eq!(ordered, reversed);
    assert_ne!(ordered, other);
    assert_ne!(ordered, Block::new("minecraft:oak_stairs"));
    let set: HashSet<Block> = [ordered.clone(), reversed].into_iter().collect();
    assert_eq!(set.len(), 1);
    // Display keeps each block's own order.
    assert_eq!(
        ordered.to_string(),
        "minecraft:oak_stairs[facing=north,half=top]"
    );
}
