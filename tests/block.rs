//! Port of gdpc `tests/test_block.py`.

pub mod common;

use std::sync::LazyLock;

use common::{bv3, check_cases, int, load_fixture};
use gdrc::block::{Block, BlockStates};
use gdrc::nbt::NbtFile;
use glam::BVec3;
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("block"));

fn block_from(a: &Value) -> Block {
    let states: BlockStates = a["states"]
        .as_array()
        .expect("states")
        .iter()
        .map(|pair| {
            (
                pair[0].as_str().expect("key").to_owned(),
                pair[1].as_str().expect("value").to_owned(),
            )
        })
        .collect();
    Block {
        id: a["id"].as_str().map(ToOwned::to_owned),
        states,
        data: a["data"].as_str().map(ToOwned::to_owned),
    }
}

fn block_json(block: &Block) -> Value {
    let states: Vec<Value> = block.states.iter().map(|(k, v)| json!([k, v])).collect();
    json!({"id": block.id, "states": states, "data": block.data})
}

fn compound_from_hex(hex: &str) -> NbtFile {
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect();
    NbtFile::from_bytes(&bytes).expect("valid NBT")
}

fn run_case(name: &str, a: &Value) -> Value {
    match name {
        "Block.str" => json!(block_from(a).to_string()),
        "Block.stateString" => json!(block_from(a).state_string()),
        "Block.transformed" => {
            block_json(&block_from(a).transformed(int(&a["rotation"]), bv3(&a["flip"])))
        }
        "Block.fromBlockStateTag" => {
            let state = compound_from_hex(a["stateTag"].as_str().expect("hex"));
            let entity = a["entityTag"].as_str().map(compound_from_hex);
            let block = Block::from_block_state_tag(&state.root, entity.as_ref().map(|f| &f.root))
                .expect("Name tag");
            block_json(&block)
        }
        _ => panic!("no Rust dispatch for fixture function {name}"),
    }
}

macro_rules! fixture_tests {
    ($($test:ident => $name:literal),* $(,)?) => {
        const COVERED: &[&str] = &[$($name),*];
        $(
            #[test]
            fn $test() {
                check_cases(&FIXTURE["cases"], $name, run_case);
            }
        )*
    };
}

fixture_tests! {
    fixture_block_str => "Block.str",
    fixture_block_state_string => "Block.stateString",
    fixture_block_transformed => "Block.transformed",
    fixture_block_from_block_state_tag => "Block.fromBlockStateTag",
}

#[test]
fn test_fixtures_up_to_date() {
    let recorded: Vec<&String> = FIXTURE["cases"]
        .as_object()
        .expect("cases")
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
        data: Some("{x:1}".into()),
    };
    assert_eq!(nothing.to_string(), "");
    nothing.id = Some(String::new());
    assert_eq!(nothing.to_string(), "");
}

#[test]
fn test_str_appends_data_without_separator() {
    let chest = Block {
        id: Some("minecraft:chest".into()),
        states: [("facing", "south")].into(),
        data: Some("{Items:[]}".into()),
    };
    assert_eq!(chest.to_string(), "minecraft:chest[facing=south]{Items:[]}");
}

#[test]
fn test_transform_flips_before_rotating() {
    let mut stairs = Block::new("minecraft:oak_stairs");
    stairs.states.insert("facing", "east");
    let transformed = stairs.transformed(1, BVec3::new(true, false, false));
    assert_eq!(transformed.states.get("facing"), Some("north"));
}

#[test]
fn test_half_is_flipped_only_for_bottom_and_top() {
    let flip_y = BVec3::new(false, true, false);
    let door = Block {
        states: [("half", "lower")].into(),
        ..Block::new("x")
    };
    assert_eq!(
        door.transformed(0, flip_y).states.get("half"),
        Some("lower")
    );
    let stairs = Block {
        states: [("half", "top")].into(),
        ..Block::new("x")
    };
    assert_eq!(
        stairs.transformed(0, flip_y).states.get("half"),
        Some("bottom")
    );
}
