//! Port of gdpc `tests/test_lookup.py`.

#![cfg(test)]

pub mod common;
pub mod lookup_generated;

use std::sync::LazyLock;

use common::{check_cases, load_fixture};
use gdrc::lookup::{self, Extensions, variate};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("lookup"));

fn optional_strings(value: &Value) -> Vec<Option<&str>> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(Value::as_str)
        .collect()
}

fn run_case(name: &str, a: &Value) -> Value {
    assert_eq!(
        name, "variate",
        "no Rust dispatch for fixture function {name}"
    );
    let variations = optional_strings(&a["variations"]);
    let many;
    let extensions = match a.get("extensions") {
        None | Some(Value::Null) => Extensions::None,
        Some(Value::String(extension)) => Extensions::One(extension),
        Some(list) => {
            many = optional_strings(list);
            Extensions::Many(&many)
        }
    };
    let namespace = a.get("namespace").map_or(Some("minecraft"), Value::as_str);
    json!(
        variate(
            variations,
            extensions,
            a.get("isPrefix").and_then(Value::as_bool).unwrap_or(false),
            a.get("separator").and_then(Value::as_str).unwrap_or("_"),
            namespace,
        )
        .unwrap()
    )
}

#[test]
fn fixture_variate() {
    check_cases(FIXTURE.get("cases").unwrap(), "variate", run_case);
}

#[test]
fn test_fixtures_up_to_date() {
    let recorded = FIXTURE.get("constants").unwrap().as_object().unwrap();
    let rust = lookup_generated::RUST_CONSTANTS;
    assert_eq!(rust.len(), recorded.len(), "constant count");
    for (name, to_json) in rust {
        assert_eq!(
            to_json(),
            recorded.get(*name).unwrap()["value"],
            "lookup::{name}"
        );
    }
    let cases: Vec<&String> = FIXTURE
        .get("cases")
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(cases, ["variate"]);
}

#[test]
fn test_variate_none_variation_without_extension_becomes_none_string() {
    let result = variate(
        [Some("oak"), None],
        Extensions::None,
        false,
        "_",
        Some("minecraft"),
    )
    .unwrap();
    assert!(result.contains("minecraft:None"));
}

#[test]
fn test_sets_are_used_as_variate_input() {
    let sands = variate(
        lookup::SAND_TYPES.iter().copied(),
        Extensions::One("sand"),
        false,
        "_",
        None,
    )
    .unwrap();
    assert_eq!(sands.into_iter().collect::<Vec<_>>(), ["red_sand", "sand"]);
}
