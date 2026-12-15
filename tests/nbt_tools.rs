//! Port of gdpc `tests/test_nbt_tools.py`, plus round-trip tests for the in-house NBT module
//! (which replaces the Python `nbt` package).

pub mod common;

use std::sync::LazyLock;

use common::load_fixture;
use gdrc::nbt::{Compound, List, NbtFile, Tag};
use gdrc::nbt_tools::{nbt_file_to_snbt, nbt_to_snbt, parse_nbt_file, save_nbt_file};
use serde_json::Value;

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("nbt_tools"));

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

fn fixture_files() -> impl Iterator<Item = (&'static str, Vec<u8>, &'static Value)> {
    FIXTURE["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| {
            (
                file["name"].as_str().expect("name"),
                hex_to_bytes(file["hex"].as_str().expect("hex")),
                file,
            )
        })
}

#[test]
fn test_fixtures_up_to_date() {
    // Parsing the Python package's bytes gives gdpc's SNBT and root name.
    for (name, bytes, file) in fixture_files() {
        let parsed = NbtFile::from_bytes(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            parsed.name,
            file["rootName"].as_str().expect("rootName"),
            "{name}"
        );
        assert_eq!(
            nbt_file_to_snbt(&parsed),
            file["snbt"].as_str().expect("snbt"),
            "{name}"
        );
    }
}

#[test]
fn test_serialization_matches_python_bytes() {
    // Writing a parsed file reproduces the Python package's bytes exactly.
    for (name, bytes, _) in fixture_files() {
        let parsed = NbtFile::from_bytes(&bytes).expect("parse");
        assert_eq!(parsed.to_bytes(), bytes, "{name}");
    }
}

#[test]
fn test_gzip_file_round_trip() {
    let (_, bytes, _) = fixture_files().next().expect("a fixture file");
    let file = NbtFile::from_bytes(&bytes).expect("parse");
    let path = std::env::temp_dir().join(format!("gdrc-nbt-{}.nbt", std::process::id()));
    save_nbt_file(&path, &file).expect("save");
    assert_eq!(parse_nbt_file(&path).expect("parse file"), file);
}

#[test]
fn test_byte_array_values_are_unsigned() {
    assert_eq!(
        nbt_to_snbt(&Tag::ByteArray(vec![255, 128])),
        "[B;255b,128b]"
    );
}

#[test]
fn test_strings_use_python_repr() {
    assert_eq!(nbt_to_snbt(&Tag::String("it's".to_owned())), "\"it's\"");
    assert_eq!(nbt_to_snbt(&Tag::String("plain".to_owned())), "'plain'");
}

#[test]
fn test_floats_use_python_float_repr_of_the_f32_value() {
    // Rust `Tag::Float` always holds an f32, so it matches gdpc after a binary round trip.
    assert_eq!(nbt_to_snbt(&Tag::Float(0.1)), "0.10000000149011612f");
    assert_eq!(nbt_to_snbt(&Tag::Double(1e16)), "1e+16d");
}

#[test]
fn test_compound_keys_are_unquoted() {
    let mut compound = Compound::new();
    compound.push("has space", Tag::Int(1));
    assert_eq!(nbt_to_snbt(&Tag::Compound(compound)), "{has space:1}");
    let list = Tag::List(List {
        element_type: 3,
        items: vec![Tag::Int(1), Tag::Int(2)],
    });
    assert_eq!(nbt_to_snbt(&list), "[1,2]");
}

#[test]
fn test_truncated_data_is_an_error() {
    let (_, bytes, _) = fixture_files().next().expect("a fixture file");
    assert!(NbtFile::from_bytes(&bytes[..bytes.len() - 3]).is_err());
    assert!(NbtFile::from_bytes(&[1, 0, 0]).is_err());
}

#[test]
fn test_deeply_nested_data_is_rejected() {
    // A root compound holding a list of lists ... nested 600 deep (more than MAX_DEPTH).
    let mut bytes = vec![10, 0, 0, 9, 0, 0];
    for _ in 0..600 {
        bytes.extend([9, 0, 0, 0, 1]);
    }
    assert!(matches!(
        NbtFile::from_bytes(&bytes),
        Err(gdrc::nbt::NbtError::TooDeep)
    ));
}
