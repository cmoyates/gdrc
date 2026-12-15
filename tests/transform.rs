//! Port of gdpc `tests/test_transform.py`.

#![cfg(test)]

pub mod common;

use std::sync::LazyLock;

use common::{bv3, check_cases, iv3, j3, load_fixture, rotation, rotation_mod_4};
use gdrc::transform::{
    Transform, flipped_box_transform, rotated_box_transform, rotated_box_transform_and_size,
    to_transform,
};
use gdrc::vector_tools::{Box, InvalidRotationError, Rotation};
use glam::{BVec3, IVec3};
use serde_json::{Value, json};

static FIXTURE: LazyLock<Value> = LazyLock::new(|| load_fixture("transform"));

fn transform(a: &Value, prefix: &str) -> Transform {
    Transform::new(
        iv3(&a[format!("{prefix}translation")]),
        rotation(&a[format!("{prefix}rotation")]),
        bv3(&a[format!("{prefix}flip")]),
    )
}

fn transform_json(t: &Transform) -> Value {
    let flip = t.flip();
    json!({"translation": j3(t.translation()), "rotation": t.rotation().quarter_turns(), "flip": [flip.x, flip.y, flip.z]})
}

fn run_case(name: &str, a: &Value) -> Value {
    assert!(
        COVERED.contains(&name),
        "no Rust dispatch for fixture function {name}"
    );
    let this = || transform(a, "");
    let other = || transform(a, "other_");
    let box_ = || Box::new(iv3(&a["offset"]), iv3(&a["size"]));
    match name {
        "Transform.repr" => json!(this().to_string()),
        "Transform.inverted" => transform_json(&this().inverted().unwrap()),
        "Transform.invert" => {
            let mut t = this();
            t.invert().unwrap();
            transform_json(&t)
        }
        "Transform.apply" => j3(this().apply(iv3(&a["vec"])).unwrap()),
        "Transform.invApply" => j3(this().inv_apply(iv3(&a["vec"])).unwrap()),
        "Transform.compose" => transform_json(&this().compose(&other()).unwrap()),
        "Transform.invCompose" => transform_json(&this().inv_compose(&other()).unwrap()),
        "Transform.composeInv" => transform_json(&this().compose_inv(&other()).unwrap()),
        "Transform.push" => {
            let mut t = this();
            t.push(&other()).unwrap();
            transform_json(&t)
        }
        "Transform.pop" => {
            let mut t = this();
            t.pop(&other()).unwrap();
            transform_json(&t)
        }
        "Transform.setRotation" => {
            let mut t = Transform::default();
            t.set_rotation(rotation_mod_4(&a["value"]));
            transform_json(&t)
        }
        "toTransform" => transform_json(&to_transform(iv3(&a["value"]))),
        "rotatedBoxTransform" => {
            transform_json(&rotated_box_transform(box_(), rotation(&a["rotation"])).unwrap())
        }
        "rotatedBoxTransformAndSize" => {
            let (t, size) =
                rotated_box_transform_and_size(box_(), rotation(&a["rotation"])).unwrap();
            json!([transform_json(&t), j3(size)])
        }
        _ => transform_json(&flipped_box_transform(box_(), bv3(&a["flip"])).unwrap()),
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
    fixture_transform_repr => "Transform.repr",
    fixture_transform_inverted => "Transform.inverted",
    fixture_transform_invert => "Transform.invert",
    fixture_transform_apply => "Transform.apply",
    fixture_transform_inv_apply => "Transform.invApply",
    fixture_transform_compose => "Transform.compose",
    fixture_transform_inv_compose => "Transform.invCompose",
    fixture_transform_compose_inv => "Transform.composeInv",
    fixture_transform_push => "Transform.push",
    fixture_transform_pop => "Transform.pop",
    fixture_transform_set_rotation => "Transform.setRotation",
    fixture_to_transform => "toTransform",
    fixture_rotated_box_transform => "rotatedBoxTransform",
    fixture_rotated_box_transform_and_size => "rotatedBoxTransformAndSize",
    // Last `run_case` arm (`_`).
    fixture_flipped_box_transform => "flippedBoxTransform",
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
fn test_constructor_does_not_normalize_rotation() {
    // Divergence: gdpc's constructor keeps rotation 5 and `apply` then raises; in gdrc such a
    // rotation cannot be represented. The strict conversion rejects it, the wrapping one reduces it.
    assert_eq!(
        Rotation::try_from(5),
        Err(InvalidRotationError(5)),
        "out-of-range rotation is rejected"
    );
    let mut t = Transform::default();
    t.set_rotation(Rotation::from_quarter_turns(5));
    assert_eq!(
        t.rotation(),
        Rotation::Quarter,
        "wrapping conversion normalizes"
    );
}

#[test]
fn test_apply_flips_then_rotates_then_translates() {
    let t = Transform::new(
        IVec3::new(10, 0, 0),
        Rotation::Quarter,
        BVec3::new(true, false, false),
    );
    assert_eq!(
        t.apply(IVec3::X).unwrap(),
        IVec3::new(10, 0, -1),
        "flip, rotate, translate order"
    );
}

#[test]
fn test_operators_match_methods() {
    let a = Transform::new(
        IVec3::new(1, 2, 3),
        Rotation::Quarter,
        BVec3::new(false, false, true),
    );
    let b = Transform::new(
        IVec3::new(-4, 0, 2),
        Rotation::ThreeQuarters,
        BVec3::new(true, false, false),
    );
    assert_eq!(
        (a * b).unwrap(),
        a.compose(&b).unwrap(),
        "Transform * Transform matches compose"
    );
    assert_eq!(
        (a * IVec3::new(5, 6, 7)).unwrap(),
        a.apply(IVec3::new(5, 6, 7)).unwrap(),
        "Transform * IVec3 matches apply"
    );
    assert_eq!(
        (!a).unwrap(),
        a.inverted().unwrap(),
        "!Transform matches inverted"
    );
    let mut c = a;
    c = (c * b).unwrap();
    assert_eq!(
        c,
        a.compose(&b).unwrap(),
        "composed product matches compose"
    );
}

#[test]
fn test_inverse_round_trips() {
    let a = Transform::new(
        IVec3::new(1, 2, 3),
        Rotation::ThreeQuarters,
        BVec3::new(true, true, false),
    );
    let v = IVec3::new(5, -6, 7);
    assert_eq!(
        a.inv_apply(a.apply(v).unwrap()).unwrap(),
        v,
        "inv_apply undoes apply"
    );
    assert_eq!(
        (a * (!a).unwrap()).unwrap(),
        Transform::default(),
        "a * !a is identity"
    );
}
