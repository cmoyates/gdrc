//! Port of gdpc `tests/test_nbt_tools.py`, plus round-trip tests for the in-house NBT module
//! (which replaces the Python `nbt` package).

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::load_fixture;
use gdrc::nbt::{Compound, List, NbtFile, Tag};
use gdrc::nbt_tools::{nbt_file_to_snbt, nbt_to_snbt, parse_nbt_file, save_nbt_file};
use serde_json::Value;

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("nbt_tools"));

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn fixture_files() -> impl Iterator<Item = (&'static str, Vec<u8>, &'static Value)> {
    FIXTURE
        .get("files")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            (
                file["name"].as_str().unwrap(),
                hex_to_bytes(file["hex"].as_str().unwrap()),
                file,
            )
        })
}

#[test]
fn test_fixtures_up_to_date() {
    // Parsing the Python package's bytes gives gdpc's SNBT and root name.
    for (name, bytes, file) in fixture_files() {
        let parsed = NbtFile::from_bytes(&bytes)
            .map_err(|error| format!("{name}: {error}"))
            .unwrap();
        assert_eq!(parsed.name, file["rootName"].as_str().unwrap(), "{name}");
        assert_eq!(
            nbt_file_to_snbt(&parsed),
            file["snbt"].as_str().unwrap(),
            "{name}"
        );
    }
}

#[test]
fn test_serialization_matches_python_bytes() {
    // Writing a parsed file reproduces the Python package's bytes exactly.
    for (name, bytes, _) in fixture_files() {
        let parsed = NbtFile::from_bytes(&bytes).unwrap();
        assert_eq!(parsed.to_bytes(), bytes, "{name}");
    }
}

#[test]
fn test_gzip_file_round_trip() {
    let (_, bytes, _) = fixture_files().next().unwrap();
    let file = NbtFile::from_bytes(&bytes).unwrap();
    let path = std::env::temp_dir().join(format!("gdrc-nbt-{}.nbt", std::process::id()));
    save_nbt_file(&path, &file).unwrap();
    assert_eq!(
        parse_nbt_file(&path).unwrap(),
        file,
        "saved file parses back identically"
    );
}

#[test]
fn test_byte_array_values_are_unsigned() {
    assert_eq!(
        nbt_to_snbt(&Tag::ByteArray(vec![255, 128])),
        "[B;255b,128b]",
        "byte array values print unsigned"
    );
}

#[test]
fn test_strings_use_python_repr() {
    assert_eq!(
        nbt_to_snbt(&Tag::String("it's".to_owned())),
        "\"it's\"",
        "string with single quote uses double quotes"
    );
    assert_eq!(
        nbt_to_snbt(&Tag::String("plain".to_owned())),
        "'plain'",
        "plain string uses single quotes"
    );
}

#[test]
fn test_floats_use_python_float_repr_of_the_f32_value() {
    // Rust `Tag::Float` always holds an f32, so it matches gdpc after a binary round trip.
    assert_eq!(
        nbt_to_snbt(&Tag::Float(0.1)),
        "0.10000000149011612f",
        "float repr of the f32 value"
    );
    assert_eq!(
        nbt_to_snbt(&Tag::Double(1e16)),
        "1e+16d",
        "double uses Python float repr"
    );
}

#[test]
fn test_compound_keys_are_unquoted() {
    let mut compound = Compound::new();
    compound.push("has space", Tag::Int(1));
    assert_eq!(
        nbt_to_snbt(&Tag::Compound(compound)),
        "{has space:1}",
        "compound keys are unquoted"
    );
    let list = Tag::List(List {
        element_type: 3,
        items: vec![Tag::Int(1), Tag::Int(2)],
    });
    assert_eq!(nbt_to_snbt(&list), "[1,2]", "list of ints");
}

#[test]
fn test_truncated_data_is_an_error() {
    let (_, bytes, _) = fixture_files().next().unwrap();
    let truncated = bytes.get(..bytes.len().checked_sub(3).unwrap()).unwrap();
    assert!(
        NbtFile::from_bytes(truncated).is_err(),
        "truncated fixture is an error"
    );
    assert!(
        NbtFile::from_bytes(&[1, 0, 0]).is_err(),
        "truncated byte tag is an error"
    );
}

#[test]
fn test_deeply_nested_data_is_rejected() {
    // A root compound holding a list of lists ... nested 600 deep (more than MAX_DEPTH).
    let mut bytes = vec![10, 0, 0, 9, 0, 0];
    for _ in 0..600 {
        bytes.extend([9, 0, 0, 0, 1]);
    }
    assert!(
        matches!(
            NbtFile::from_bytes(&bytes),
            Err(gdrc::nbt::NbtError::TooDeep)
        ),
        "nesting beyond MAX_DEPTH is rejected"
    );
}
