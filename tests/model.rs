//! Port of gdpc `tests/test_model.py`. See `common/scenario.rs` for how scenarios are replayed.

#![cfg(test)]

pub mod common;

use std::collections::HashMap;
use std::sync::LazyLock;

use common::scenario::{
    ReplayServer, block_from, block_json, check_scenario, editor_error_name, editor_for,
    replace_of, transform_from,
};
use common::{iv3, load_fixture};
use gdrc::block::Block;
use gdrc::editor::Editor;
use gdrc::model::{Model, ModelError};
use gdrc::transform::Transform;
use glam::IVec3;
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("model"));

fn optional_block(spec: &Value) -> Option<Block> {
    (!spec.is_null()).then(|| block_from(spec))
}

fn optional_block_json(block: Option<&Block>) -> Value {
    block.map_or(Value::Null, block_json)
}

/// The recorded name of a model error, mapped like the scenario harness maps editor errors.
fn error_name(error: ModelError) -> String {
    match error {
        ModelError::BlockCountMismatch { .. } => "ValueError".to_owned(),
        ModelError::IndexOutOfRange(_) => "IndexError".to_owned(),
        ModelError::Overflow(_) => "panic".to_owned(),
        ModelError::Editor(error) => editor_error_name(error),
        other => format!("{other:?}"),
    }
}

fn build(model: &Model, editor: &mut Editor, spec: &Value) -> Result<Value, String> {
    let transform = spec
        .get("transform")
        .map_or_else(Transform::default, transform_from);
    let substitutions: HashMap<Option<&str>, &str> = spec
        .get("substitutions")
        .and_then(Value::as_array)
        .map(|pairs| {
            pairs
                .iter()
                .map(|pair| (pair[0].as_str(), pair[1].as_str().unwrap()))
                .collect()
        })
        .unwrap_or_default();
    let replace = replace_of(spec);
    model
        .build(editor, transform, &substitutions, replace.as_deref())
        .map(|()| Value::Null)
        .map_err(error_name)
}

fn model_op(editor: &mut Editor, op: &str, a: &Value) -> Result<Value, String> {
    if op != "model" {
        return Err(format!("unknown model op {op}"));
    }
    let blocks = a
        .get("blocks")
        .and_then(Value::as_array)
        .map(|blocks| blocks.iter().map(optional_block).collect());
    let mut model = Model::new(iv3(&a["size"]), blocks).map_err(error_name)?;
    let mut results = Vec::new();
    for action in a["actions"].as_array().unwrap() {
        results.push(match action[0].as_str().unwrap() {
            "get" => optional_block_json(model.get_block(iv3(&action[1])).map_err(error_name)?),
            "set" => {
                model
                    .set_block(iv3(&action[1]), optional_block(&action[2]))
                    .map_err(error_name)?;
                Value::Null
            }
            "blocks" => Value::Array(
                model
                    .blocks()
                    .iter()
                    .map(|b| optional_block_json(b.as_ref()))
                    .collect(),
            ),
            "size" => json!(model.size().to_array()),
            "build" => build(&model, editor, &action[1])?,
            other => return Err(format!("unknown model action {other}")),
        });
    }
    Ok(Value::Array(results))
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
    check_scenario(&FIXTURE, "identity", &model_op);
}

#[test]
fn fixture_transformed() {
    check_scenario(&FIXTURE, "transformed", &model_op);
}

#[test]
fn fixture_buffered() {
    check_scenario(&FIXTURE, "buffered", &model_op);
}

#[test]
fn test_positions_are_not_bounds_checked_per_axis() {
    let blocks = (0..6).map(|i| Some(Block::new(i.to_string()))).collect();
    let model = Model::new(IVec3::new(3, 1, 2), Some(blocks)).unwrap();
    let id = |position: IVec3| {
        model
            .get_block(position)
            .unwrap()
            .and_then(|b| b.id.clone())
    };
    assert_eq!(id(IVec3::new(0, 0, 2)).as_deref(), Some("2"));
    assert_eq!(id(IVec3::new(0, 0, -1)).as_deref(), Some("5"));
    let outside = model.get_block(IVec3::new(3, 0, 0));
    assert!(
        matches!(outside, Err(ModelError::IndexOutOfRange(_))),
        "IndexError, got {outside:?}"
    );
}

#[test]
fn test_negative_size_model_is_empty_and_rejects_blocks() {
    assert!(
        Model::new(IVec3::new(-1, 2, 1), None)
            .unwrap()
            .blocks()
            .is_empty(),
        "empty model"
    );
    let with_blocks = Model::new(IVec3::new(-1, 2, 1), Some(Vec::new()));
    assert!(
        matches!(with_blocks, Err(ModelError::BlockCountMismatch { .. })),
        "ValueError, got {with_blocks:?}"
    );
}

#[test]
fn test_substitutions_can_fill_nothing_blocks() {
    let server = ReplayServer::new(vec![br#"[{"status":1}]"#.to_vec()]);
    let mut editor = editor_for(&json!({}), server.host());
    let nothing = Block {
        id: None,
        ..Block::default()
    };
    let model = Model::new(IVec3::new(1, 1, 2), Some(vec![None, Some(nothing)])).unwrap();
    let substitutions = HashMap::from([(None, "minecraft:glass")]);
    model
        .build(&mut editor, Transform::default(), &substitutions, None)
        .unwrap();
    assert_eq!(
        server.request_lines(),
        [
            r#"PUT /blocks?doBlockUpdates=True&spawnDrops=False [{"x":0,"y":0,"z":1,"id":"minecraft:glass"}]"#
        ]
    );
}
