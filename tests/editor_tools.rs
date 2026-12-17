//! Port of gdpc `tests/test_editor_tools.py`. See `common/scenario.rs` for how scenarios are
//! replayed.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::scenario::{
    ReplayServer, block_from, box_json, check_scenario, editor_error_name, editor_for,
};
use common::{int, iv2, iv3, load_fixture};
use gdrc::editor::Editor;
use gdrc::editor_tools::{
    ContainerBlock, EditorToolsError, center_build_area_on_player, flood_search_3d,
    place_container_block, place_lectern, place_sign, set_container_item,
};
use gdrc::minecraft_tools::{LecternBook, SignData, SignMount, SignSide, TextFormat};
use gdrc::vector_tools::Box;
use glam::{IVec2, IVec3};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("editor_tools"));

fn text<'a>(a: &'a Value, key: &str, default: &'a str) -> &'a str {
    a.get(key).and_then(Value::as_str).unwrap_or(default)
}

fn flag(a: &Value, key: &str) -> bool {
    a.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn sign_side<'a>(a: &'a Value, side: &str) -> SignSide<'a> {
    SignSide {
        lines: [1, 2, 3, 4].map(|n| text(a, &format!("{side}Line{n}"), "")),
        color: text(a, &format!("{side}Color"), ""),
        is_glowing: flag(a, &format!("{side}IsGlowing")),
    }
}

/// The recorded name of an editor tools error (gdpc raises `ValueError` for the non-editor ones).
fn error_name(error: EditorToolsError) -> String {
    match error {
        EditorToolsError::Editor(error) => editor_error_name(error),
        EditorToolsError::NotAContainer { .. } | EditorToolsError::InventoryPosition(_) => {
            "ValueError".to_owned()
        }
        other => format!("{other:?}"),
    }
}

fn place_sign_op(editor: &mut Editor, a: &Value) -> Result<(), String> {
    let rotation = match a.get("rotation") {
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.as_str().unwrap().to_owned(),
        None => "0".to_owned(),
    };
    let sign = SignData {
        front: sign_side(a, "front"),
        back: sign_side(a, "back"),
        is_waxed: flag(a, "isWaxed"),
        format: TextFormat::Json,
    };
    place_sign(
        editor,
        iv3(&a["position"]),
        text(a, "wood", "oak"),
        if flag(a, "wall") {
            SignMount::Wall {
                facing: text(a, "facing", "north"),
            }
        } else {
            SignMount::Standing {
                rotation: &rotation,
            }
        },
        &sign,
    )
    .map_err(editor_error_name)
}

fn place_container_op(editor: &mut Editor, a: &Value) -> Result<(), String> {
    let block = a.get("block").map(block_from);
    let items: Vec<(IVec2, &str, i32)> = a.get("items").map_or_else(Vec::new, |items| {
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                let amount = item.get(2).map_or(1, int);
                (iv2(&item[0]), item[1].as_str().unwrap(), amount)
            })
            .collect()
    });
    let replace = a.get("replace").and_then(Value::as_bool).unwrap_or(true);
    // gdpc validates the block before any request: a `ValueError` here.
    let container = block
        .as_ref()
        .map(ContainerBlock::new)
        .transpose()
        .map_err(|_| "ValueError".to_owned())?;
    place_container_block(editor, iv3(&a["position"]), container, &items, replace)
        .map_err(error_name)
}

fn editor_tools_op(editor: &mut Editor, op: &str, a: &Value) -> Result<Value, String> {
    let debug = |error: gdrc::interface::InterfaceError| format!("{error:?}");
    Ok(match op {
        "centerBuildAreaOnPlayer" => {
            box_json(&center_build_area_on_player(editor, iv3(&a["size"])).map_err(debug)?)
        }
        "flood_search_3D" => {
            let ids: Vec<&str> = a["search_block_ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| id.as_str().unwrap())
                .collect();
            let spec = &a["boundingBox"];
            let bounds = Box::new(iv3(&spec["offset"]), iv3(&spec["size"]));
            let depth = a.get("depth").map_or(256, int);
            let found = flood_search_3d(
                editor,
                iv3(&a["origin"]),
                bounds,
                &ids,
                flag(a, "diagonal"),
                depth,
            )
            .map_err(editor_error_name)?;
            let mut points: Vec<[i32; 3]> = found.iter().map(IVec3::to_array).collect();
            points.sort_unstable();
            json!(points)
        }
        "placeSign" => {
            place_sign_op(editor, a)?;
            Value::Null
        }
        "placeLectern" => {
            let page = a.get("page").map_or(0, int);
            let book = a
                .get("bookData")
                .and_then(Value::as_str)
                .map(|data| LecternBook {
                    data,
                    page,
                    format: TextFormat::Json,
                });
            place_lectern(
                editor,
                iv3(&a["position"]),
                text(a, "facing", "north"),
                book,
            )
            .map_err(editor_error_name)?;
            Value::Null
        }
        "placeContainerBlock" => {
            place_container_op(editor, a)?;
            Value::Null
        }
        "setContainerItem" => {
            let amount = a.get("amount").map_or(1, int);
            set_container_item(
                editor,
                iv3(&a["position"]),
                iv2(&a["itemPosition"]),
                text(a, "item", ""),
                amount,
            )
            .map_err(error_name)?;
            Value::Null
        }
        "getOptimalFacingDirection" => {
            #[expect(deprecated, reason = "testing the deprecated port")]
            let directions =
                gdrc::editor_tools::get_optimal_facing_direction(editor, iv3(&a["pos"]));
            json!(directions.map_err(editor_error_name)?)
        }
        other => return Err(format!("unknown editor_tools op {other}")),
    })
}

#[test]
fn test_fixtures_up_to_date() {
    let scenarios = FIXTURE.get("scenarios").unwrap().as_object().unwrap();
    let names: Vec<&str> = scenarios.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["buffered", "identity", "transformed"],
        "every scenario has a fixture test"
    );
}

#[test]
fn fixture_identity() {
    check_scenario(&FIXTURE, "identity", &editor_tools_op);
}

#[test]
fn fixture_transformed() {
    check_scenario(&FIXTURE, "transformed", &editor_tools_op);
}

#[test]
fn fixture_buffered() {
    check_scenario(&FIXTURE, "buffered", &editor_tools_op);
}

const BUILD_AREA: &[u8] = br#"{"xFrom":0,"yFrom":0,"zFrom":0,"xTo":1,"yTo":1,"zTo":1}"#;
const OK: &[u8] = br#"[{"status":1,"message":"ok"}]"#;

#[test]
fn test_center_build_area_floors_negative_radius() {
    let server = ReplayServer::new(vec![OK.to_vec(), BUILD_AREA.to_vec()]);
    let mut editor = editor_for(&json!({}), server.host());
    center_build_area_on_player(&mut editor, IVec3::new(0, 1, 2)).unwrap();
    assert_eq!(
        server.request_lines().first().unwrap(),
        "POST /command execute at @p run buildarea set ~1 ~0 ~0 ~-1 ~0 ~0"
    );
}

fn block_response(id: &str) -> Vec<u8> {
    format!(r#"[{{"x":0,"y":0,"z":0,"id":"{id}"}}]"#).into_bytes()
}

#[test]
fn test_flood_search_ignores_depth() {
    let search = |depth: i32| {
        let server = ReplayServer::new(vec![block_response("minecraft:stone"); 27]);
        let mut editor = editor_for(&json!({}), server.host());
        let bounds = Box::new(IVec3::ZERO, IVec3::splat(3));
        let found = flood_search_3d(
            &mut editor,
            IVec3::ONE,
            bounds,
            &["minecraft:stone"],
            false,
            depth,
        )
        .unwrap();
        drop(server);
        found.len()
    };
    assert_eq!(search(0), 27);
    assert_eq!(search(256), 27);
}

#[test]
fn test_place_container_block_without_replace_only_places_over_same_block() {
    let server = ReplayServer::new(vec![
        block_response("minecraft:stone"),
        block_response("minecraft:chest"),
        br#"[{"status":1}]"#.to_vec(),
    ]);
    let mut editor = editor_for(&json!({}), server.host());
    for x in [0, 1] {
        place_container_block(&mut editor, IVec3::new(x, 0, 0), None, &[], false).unwrap();
    }
    let methods: Vec<String> = server
        .request_lines()
        .iter()
        .map(|line| line.split(' ').next().unwrap().to_owned())
        .collect();
    drop(server);
    assert_eq!(methods, ["GET", "GET", "PUT"]);
}

#[test]
fn test_invalid_container_item_raises_after_placing() {
    let server = ReplayServer::new(vec![br#"[{"status":1}]"#.to_vec(), OK.to_vec()]);
    let mut editor = editor_for(&json!({}), server.host());
    let items = [
        (IVec2::ZERO, "minecraft:apple", 1),
        (IVec2::new(9, 0), "minecraft:apple", 1),
    ];
    let outcome = place_container_block(&mut editor, IVec3::ZERO, None, &items, true);
    assert!(
        matches!(outcome, Err(EditorToolsError::InventoryPosition(_))),
        "gdpc raises ValueError, got {outcome:?}"
    );
    let methods: Vec<String> = server
        .request_lines()
        .iter()
        .map(|line| line.split(' ').next().unwrap().to_owned())
        .collect();
    drop(server);
    assert_eq!(methods, ["PUT", "POST"]);
}

#[test]
fn test_set_container_item_on_non_container_is_an_error() {
    let server = ReplayServer::new(vec![block_response("minecraft:stone")]);
    let mut editor = editor_for(&json!({}), server.host());
    let error = set_container_item(
        &mut editor,
        IVec3::new(1, 0, 0),
        IVec2::ZERO,
        "minecraft:apple",
        1,
    )
    .unwrap_err();
    drop(server);
    assert_eq!(
        error.to_string(),
        r#"The block at (1, 0, 0) is "minecraft:stone", which is not a known container block."#
    );
}
