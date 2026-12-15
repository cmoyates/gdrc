//! Port of gdpc `tests/test_lookup.py`.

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
        .expect("array")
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
    let namespace = match a.get("namespace") {
        None => Some("minecraft"),
        Some(namespace) => namespace.as_str(),
    };
    json!(variate(
        variations,
        extensions,
        a.get("isPrefix").and_then(Value::as_bool).unwrap_or(false),
        a.get("separator").and_then(Value::as_str).unwrap_or("_"),
        namespace,
    ))
}

#[test]
fn fixture_variate() {
    check_cases(&FIXTURE["cases"], "variate", run_case);
}

#[test]
fn test_fixtures_up_to_date() {
    let recorded = FIXTURE["constants"].as_object().expect("constants");
    let rust = lookup_generated::RUST_CONSTANTS;
    assert_eq!(rust.len(), recorded.len(), "constant count");
    for (name, to_json) in rust {
        assert_eq!(to_json(), recorded[*name]["value"], "lookup::{name}");
    }
    let cases: Vec<&String> = FIXTURE["cases"]
        .as_object()
        .expect("cases")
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
    );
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
    );
    assert_eq!(sands.into_iter().collect::<Vec<_>>(), ["red_sand", "sand"]);
}
