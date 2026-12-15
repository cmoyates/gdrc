//! Utilities for orientation-related block states (port of `gdpc.block_state_tools`).
//!
//! Block states stay strings, as in gdpc. Lookups that gdpc does with a dict (and that raise
//! `KeyError`/`ValueError` on unknown input) return `Option`. Transform functions pass strings
//! they don't recognize through unchanged, like gdpc.

use glam::{BVec3, IVec3};

use crate::vector_tools::python_mod;

/// The possible values for the "axis" block state.
pub const AXIS_VALUES: [&str; 3] = ["x", "y", "z"];

/// The possible values for the "facing" block state.
pub const FACING_VALUES: [&str; 6] = ["up", "down", "north", "east", "south", "west"];

/// The possible values for the "rotation" block state.
pub const ROTATION_VALUES: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
];

const HORIZONTAL_FACINGS: [&str; 4] = ["north", "east", "south", "west"];

// =================================================================================================
// Conversions between different block states
// =================================================================================================

/// Converts `facing` to the corresponding "rotation" block state string.
#[must_use]
pub fn facing_to_rotation(facing: &str) -> Option<&'static str> {
    match facing {
        "south" => Some("0"),
        "west" => Some("4"),
        "north" => Some("8"),
        "east" => Some("12"),
        _ => None,
    }
}

/// Converts `rotation` to the nearest corresponding "facing" block state string.
///
/// Like gdpc, only the exact strings `"0"`..`"15"` are recognized.
#[must_use]
pub fn rotation_to_facing(rotation: &str) -> Option<&'static str> {
    match rotation {
        "0" | "1" | "2" | "15" => Some("south"),
        "3" | "4" | "5" | "6" => Some("west"),
        "7" | "8" | "9" | "10" => Some("north"),
        "11" | "12" | "13" | "14" => Some("east"),
        _ => None,
    }
}

// =================================================================================================
// String <-> vector conversion functions
// =================================================================================================

/// Returns the "axis" block state string for the direction vector `vec`, or `None` unless exactly
/// one component is non-zero.
#[must_use]
pub const fn vector_to_axis(vec: IVec3) -> Option<&'static str> {
    match (vec.x != 0, vec.y != 0, vec.z != 0) {
        (true, false, false) => Some("x"),
        (false, true, false) => Some("y"),
        (false, false, true) => Some("z"),
        _ => None,
    }
}

/// Returns the direction vector for the "axis" block state string `axis`.
#[must_use]
pub fn axis_to_vector(axis: &str) -> Option<IVec3> {
    match axis {
        "x" => Some(IVec3::X),
        "y" => Some(IVec3::Y),
        "z" => Some(IVec3::Z),
        _ => None,
    }
}

/// Returns the "facing" block state string for the direction vector `vec` (only the signs
/// matter), or `None` unless exactly one component is non-zero.
#[must_use]
pub const fn vector_to_facing(vec: IVec3) -> Option<&'static str> {
    match (vec.x.signum(), vec.y.signum(), vec.z.signum()) {
        (0, 0, -1) => Some("north"),
        (0, 0, 1) => Some("south"),
        (0, -1, 0) => Some("down"),
        (0, 1, 0) => Some("up"),
        (-1, 0, 0) => Some("west"),
        (1, 0, 0) => Some("east"),
        _ => None,
    }
}

/// Returns the direction vector for the "facing" block state string `facing`.
#[must_use]
pub fn facing_to_vector(facing: &str) -> Option<IVec3> {
    match facing {
        "north" => Some(IVec3::NEG_Z),
        "south" => Some(IVec3::Z),
        "down" => Some(IVec3::NEG_Y),
        "up" => Some(IVec3::Y),
        "west" => Some(IVec3::NEG_X),
        "east" => Some(IVec3::X),
        _ => None,
    }
}

/// Returns the axis-aligned direction vector for the "rotation" block state `rotation`.
pub fn rotation_to_vector(rotation: &str) -> Option<IVec3> {
    rotation_to_facing(rotation).and_then(facing_to_vector)
}

// =================================================================================================
// String transformation functions
// =================================================================================================

/// Returns the rotated "axis" block state string. Strings other than `"x"`/`"z"` are returned
/// unchanged.
#[must_use]
pub fn rotate_axis(axis: &str, rotation: i32) -> String {
    let strings = ["x", "z"];
    match strings.iter().position(|&s| s == axis) {
        Some(index) => {
            let index = i32::try_from(index).unwrap_or(0);
            strings[usize::try_from(python_mod(index + rotation, 2)).unwrap_or(0)].to_owned()
        }
        None => axis.to_owned(),
    }
}

/// Returns the transformed "axis" block state string (flipping does not affect axes).
#[must_use]
pub fn transform_axis(axis: &str, rotation: i32) -> String {
    rotate_axis(axis, rotation)
}

/// Returns the rotated "facing" block state string. Non-horizontal and unknown strings are
/// returned unchanged.
#[must_use]
pub fn rotate_facing(facing: &str, rotation: i32) -> String {
    match HORIZONTAL_FACINGS.iter().position(|&s| s == facing) {
        Some(index) => {
            let index = i32::try_from(index).unwrap_or(0);
            HORIZONTAL_FACINGS[usize::try_from(python_mod(index + rotation, 4)).unwrap_or(0)]
                .to_owned()
        }
        None => facing.to_owned(),
    }
}

/// Returns the flipped "facing" block state string.
#[must_use]
pub fn flip_facing(facing: &str, flip: BVec3) -> String {
    let flipped = match facing {
        "east" if flip.x => "west",
        "west" if flip.x => "east",
        "down" if flip.y => "up",
        "up" if flip.y => "down",
        "north" if flip.z => "south",
        "south" if flip.z => "north",
        other => other,
    };
    flipped.to_owned()
}

/// Returns the transformed "facing" block state string. Flips first, rotates second.
#[must_use]
pub fn transform_facing(facing: &str, rotation: i32, flip: BVec3) -> String {
    rotate_facing(&flip_facing(facing, flip), rotation)
}

/// Returns the inverted "facing" block state string.
#[must_use]
pub fn invert_facing(facing: &str) -> Option<&'static str> {
    match facing {
        "north" => Some("south"),
        "south" => Some("north"),
        "down" => Some("up"),
        "up" => Some("down"),
        "west" => Some("east"),
        "east" => Some("west"),
        _ => None,
    }
}

/// Parses a "rotation" block state like Python's `int()` (surrounding whitespace and a sign are
/// allowed).
///
/// # Panics
///
/// Panics (gdpc: `ValueError`) if `value` is not an integer.
fn parse_rotation_state(value: &str) -> i64 {
    value
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("invalid literal for int() with base 10: {value:?}"))
}

/// Returns the rotated "rotation" block state string.
///
/// `block_state_rotation` is a value of the "rotation" block state (as used by e.g. signs);
/// `rotation` is a gdpc transformation rotation (quarter turns).
///
/// # Panics
///
/// Panics (gdpc: `ValueError`) if `block_state_rotation` is not an integer.
#[must_use]
pub fn rotate_rotation(block_state_rotation: &str, rotation: i32) -> String {
    (parse_rotation_state(block_state_rotation) + 4 * i64::from(rotation))
        .rem_euclid(16)
        .to_string()
}

/// Returns the flipped "rotation" block state string.
///
/// # Panics
///
/// Panics (gdpc: `ValueError`) if `rotation` is not an integer.
#[must_use]
pub fn flip_rotation(rotation: &str, flip: BVec3) -> String {
    let mut value = parse_rotation_state(rotation);
    if flip.x {
        value = (16 - value).rem_euclid(16);
    }
    if flip.z {
        value = (8 - value).rem_euclid(16);
    }
    value.to_string()
}

/// Returns the transformed "rotation" block state string. Flips first, rotates second.
///
/// # Panics
///
/// Panics (gdpc: `ValueError`) if `block_state_rotation` is not an integer.
#[must_use]
pub fn transform_rotation(block_state_rotation: &str, rotation: i32, flip: BVec3) -> String {
    rotate_rotation(&flip_rotation(block_state_rotation, flip), rotation)
}

/// Returns the inverted "half" block state string. Only `"bottom"`/`"top"` are inverted (doors
/// use `"lower"`/`"upper"`, which are left unchanged).
#[must_use]
pub fn invert_half(half: &str) -> String {
    match half {
        "bottom" => "top",
        "top" => "bottom",
        other => other,
    }
    .to_owned()
}

/// Returns the flipped "half" block state string.
#[must_use]
pub fn flip_half(half: &str, flip: BVec3) -> String {
    if flip.y {
        invert_half(half)
    } else {
        half.to_owned()
    }
}

/// Returns the transformed "half" block state string.
#[must_use]
pub fn transform_half(half: &str, flip: BVec3) -> String {
    flip_half(half, flip)
}
