//! Shared helpers for golden-fixture tests. Fixtures are generated from gdpc by
//! `tests/generate_fixtures.py` in the gdpc fork; see `tests/fixtures/SOURCE`.

#![cfg(test)]
#![allow(
    dead_code,
    reason = "each test crate uses a different subset of these helpers"
)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use gdrc::vector_tools::Rotation;
use glam::{BVec2, BVec3, IVec2, IVec3};
use serde_json::{Value, json};

pub mod scenario;
pub mod world_server;

/// Loads `tests/fixtures/<module>.json`.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
#[must_use]
pub fn load_fixture(module: &str) -> Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{module}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}: {e}", path.display()))
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// A fixture integer as `i32`.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
#[must_use]
pub fn int(value: &Value) -> i32 {
    i32::try_from(value.as_i64().unwrap()).unwrap()
}

/// A fixture rotation, which must be in `0..=3` (gdpc's `rotate2D` and `Transform.apply` reject
/// others).
///
/// # Panics
///
/// Panics if the value is not an integer in `0..=3`.
#[must_use]
pub fn rotation(value: &Value) -> Rotation {
    Rotation::try_from(int(value)).unwrap()
}

/// A fixture rotation reduced modulo 4, as gdpc's block-state helpers do.
///
/// # Panics
///
/// Panics if the value is not an `i32`.
#[must_use]
pub fn rotation_mod_4(value: &Value) -> Rotation {
    Rotation::from_quarter_turns(int(value))
}

/// A fixture bool.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
#[must_use]
pub fn boolean(value: &Value) -> bool {
    value.as_bool().unwrap()
}

/// A fixture `[x, y]` as [`IVec2`].
#[must_use]
pub fn iv2(value: &Value) -> IVec2 {
    IVec2::new(int(&value[0]), int(&value[1]))
}

/// A fixture `[x, y, z]` as [`IVec3`].
#[must_use]
pub fn iv3(value: &Value) -> IVec3 {
    IVec3::new(int(&value[0]), int(&value[1]), int(&value[2]))
}

/// A fixture `[x, y]` of bools as [`BVec2`].
#[must_use]
pub fn bv2(value: &Value) -> BVec2 {
    BVec2::new(boolean(&value[0]), boolean(&value[1]))
}

/// A fixture `[x, y, z]` of bools as [`BVec3`].
#[must_use]
pub fn bv3(value: &Value) -> BVec3 {
    BVec3::new(boolean(&value[0]), boolean(&value[1]), boolean(&value[2]))
}

/// A fixture list of `[x, y]`.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
pub fn iv2_list(value: &Value) -> Vec<IVec2> {
    value.as_array().unwrap().iter().map(iv2).collect()
}

/// A fixture list of `[x, y, z]`.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
pub fn iv3_list(value: &Value) -> Vec<IVec3> {
    value.as_array().unwrap().iter().map(iv3).collect()
}

/// [`IVec2`] as JSON `[x, y]`.
#[must_use]
pub fn j2(vec: IVec2) -> Value {
    json!([vec.x, vec.y])
}

/// [`IVec3`] as JSON `[x, y, z]`.
#[must_use]
pub fn j3(vec: IVec3) -> Value {
    json!([vec.x, vec.y, vec.z])
}

/// Points as a JSON list of `[x, y]`.
pub fn j2_list(points: impl IntoIterator<Item = IVec2>) -> Value {
    Value::Array(points.into_iter().map(j2).collect())
}

/// Points as a JSON list of `[x, y, z]`.
pub fn j3_list(points: impl IntoIterator<Item = IVec3>) -> Value {
    Value::Array(points.into_iter().map(j3).collect())
}

/// Compares JSON values, treating numbers as equal when their f64 values are equal (so `3`
/// equals `3.0`).
#[must_use]
pub fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| json_eq(v, w)))
        }
        _ => a == b,
    }
}

fn sort_json(value: Value) -> Value {
    let Value::Array(mut items) = value else {
        return value;
    };
    items.sort_by_key(ToString::to_string);
    Value::Array(items)
}

fn sort_points(value: Value) -> Value {
    // Python sorts lists of ints lexicographically by value.
    let Value::Array(mut items) = value else {
        return value;
    };
    let key = |v: &Value| -> Vec<i64> {
        v.as_array()
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default()
    };
    if items.iter().all(Value::is_array) {
        items.sort_by_key(key);
        Value::Array(items)
    } else {
        sort_json(Value::Array(items))
    }
}

/// Replays every recorded case of `name` in `cases` through `run_case` and asserts identical
/// results. Recorded errors must panic.
///
/// # Panics
///
/// Panics if the fixture value does not have the expected shape.
pub fn check_cases(cases: &Value, name: &str, run_case: impl Fn(&str, &Value) -> Value) {
    let records = cases
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("no fixture cases for {name}"))
        .unwrap();
    let mut failures = Vec::new();
    for record in records {
        let args = &record["args"];
        let outcome = catch_unwind(AssertUnwindSafe(|| run_case(name, args)));
        match (record.get("error"), outcome) {
            (Some(_), Err(_)) => {}
            (Some(error), Ok(actual)) => {
                failures.push(format!("{args}: expected {error}, got {actual}"));
            }
            (None, Err(panic)) => {
                let message = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(ToString::to_string))
                    .unwrap_or_default();
                failures.push(format!("{args}: panicked: {message}"));
            }
            (None, Ok(actual)) => {
                let expected = &record["result"];
                let actual = if record["order"] == "unordered" {
                    sort_points(actual)
                } else {
                    actual
                };
                if !json_eq(expected, &actual) {
                    failures.push(format!(
                        "{args}:\n  expected {expected}\n  actual   {actual}"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{name}: {} of {} cases differ:\n{}",
        failures.len(),
        records.len(),
        failures.join("\n")
    );
}
