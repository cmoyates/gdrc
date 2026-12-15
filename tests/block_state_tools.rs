//! Port of gdpc `tests/test_block_state_tools.py`.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::{bv3, check_cases, iv3, j3, load_fixture, rotation_mod_4};
use gdrc::block_state_tools as bst;
use gdrc::vector_tools::Rotation;
use glam::{BVec3, IVec3};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("block_state_tools"));

/// gdpc lookups raise `KeyError`/`ValueError`; the Rust lookups return `None`. Turn `None` back
/// into a panic so the recorded errors line up.
const fn found<T>(value: Option<T>) -> T {
    value.unwrap()
}

fn run_case(name: &str, a: &Value) -> Value {
    assert!(
        COVERED.contains(&name),
        "no Rust dispatch for fixture function {name}"
    );
    let s = |k: &str| a[k].as_str().unwrap().to_owned();
    let flip = || bv3(&a["flip"]);
    match name {
        "facingToRotation" => json!(found(bst::facing_to_rotation(&s("facing")))),
        "facingToVector" => j3(found(bst::facing_to_vector(&s("facing")))),
        "invertFacing" => json!(found(bst::invert_facing(&s("facing")))),
        "rotateFacing" => json!(bst::rotate_facing(
            &s("facing"),
            rotation_mod_4(&a["rotation"])
        )),
        "flipFacing" => json!(bst::flip_facing(&s("facing"), flip())),
        "transformFacing" => {
            json!(bst::transform_facing(
                &s("facing"),
                rotation_mod_4(&a["rotation"]),
                flip()
            ))
        }
        "rotationToFacing" => json!(found(bst::rotation_to_facing(&s("rotation")))),
        "rotationToVector" => j3(found(bst::rotation_to_vector(&s("rotation")))),
        "rotateRotation" => {
            json!(
                bst::rotate_rotation(&s("blockStateRotation"), rotation_mod_4(&a["rotation"]))
                    .unwrap()
            )
        }
        "flipRotation" => json!(bst::flip_rotation(&s("rotation"), flip()).unwrap()),
        "transformRotation" => json!(
            bst::transform_rotation(
                &s("blockStateRotation"),
                rotation_mod_4(&a["rotation"]),
                flip()
            )
            .unwrap()
        ),
        "axisToVector" => j3(found(bst::axis_to_vector(&s("axis")))),
        "rotateAxis" => json!(bst::rotate_axis(&s("axis"), rotation_mod_4(&a["rotation"]))),
        "transformAxis" => json!(bst::transform_axis(
            &s("axis"),
            rotation_mod_4(&a["rotation"])
        )),
        "vectorToAxis" => json!(found(bst::vector_to_axis(iv3(&a["vec"])))),
        "vectorToFacing" => json!(found(bst::vector_to_facing(iv3(&a["vec"])))),
        "invertHalf" => json!(bst::invert_half(&s("half"))),
        "flipHalf" => json!(bst::flip_half(&s("half"), flip())),
        _ => json!(bst::transform_half(&s("half"), flip())),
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
    fixture_facing_to_rotation => "facingToRotation",
    fixture_facing_to_vector => "facingToVector",
    fixture_invert_facing => "invertFacing",
    fixture_rotate_facing => "rotateFacing",
    fixture_flip_facing => "flipFacing",
    fixture_transform_facing => "transformFacing",
    fixture_rotation_to_facing => "rotationToFacing",
    fixture_rotation_to_vector => "rotationToVector",
    fixture_rotate_rotation => "rotateRotation",
    fixture_flip_rotation => "flipRotation",
    fixture_transform_rotation => "transformRotation",
    fixture_axis_to_vector => "axisToVector",
    fixture_rotate_axis => "rotateAxis",
    fixture_transform_axis => "transformAxis",
    fixture_vector_to_axis => "vectorToAxis",
    fixture_vector_to_facing => "vectorToFacing",
    fixture_invert_half => "invertHalf",
    fixture_flip_half => "flipHalf",
    // Last `run_case` arm (`_`).
    fixture_transform_half => "transformHalf",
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
    let constants = FIXTURE.get("constants").unwrap();
    assert_eq!(
        constants["AXIS_VALUES"],
        json!(bst::AXIS_VALUES),
        "AXIS_VALUES"
    );
    assert_eq!(
        constants["FACING_VALUES"],
        json!(bst::FACING_VALUES),
        "FACING_VALUES"
    );
    assert_eq!(
        constants["ROTATION_VALUES"],
        json!(bst::ROTATION_VALUES),
        "ROTATION_VALUES"
    );
}

#[test]
fn test_unknown_strings_pass_through_transforms() {
    assert_eq!(
        bst::rotate_facing("sideways", Rotation::Quarter),
        "sideways",
        "unknown facing"
    );
    assert_eq!(
        bst::rotate_axis("w", Rotation::Quarter),
        "w",
        "unknown axis"
    );
    assert_eq!(bst::invert_half("lower"), "lower", "unknown half");
}

#[test]
fn test_lookups_raise_on_unknown_strings() {
    assert_eq!(
        bst::facing_to_vector("sideways"),
        None,
        "unknown facing has no vector"
    );
    assert_eq!(
        bst::vector_to_facing(IVec3::new(1, 1, 0)),
        None,
        "diagonal has no facing"
    );
}

#[test]
fn test_rotation_state_parsing_is_lenient_like_int() {
    assert_eq!(
        bst::rotate_rotation(" 7 ", Rotation::Zero).unwrap(),
        "7",
        "whitespace stripped"
    );
    assert_eq!(
        bst::rotate_rotation("-1", Rotation::Zero).unwrap(),
        "15",
        "negative wraps"
    );
    assert_eq!(
        bst::rotate_rotation("16", Rotation::Quarter).unwrap(),
        "4",
        "out of range wraps"
    );
    assert!(
        bst::rotate_rotation("abc", Rotation::Zero).is_err(),
        "non-integer rotation state is rejected"
    );
}

#[test]
fn test_vector_to_facing_uses_signs_only() {
    assert_eq!(
        bst::vector_to_facing(IVec3::new(0, -7, 0)),
        Some("down"),
        "signs only"
    );
    assert_eq!(
        bst::vector_to_axis(IVec3::new(5, 0, 0)),
        Some("x"),
        "signs only"
    );
    assert_eq!(
        bst::flip_facing("up", BVec3::new(false, true, false)),
        "down",
        "flip y"
    );
}
