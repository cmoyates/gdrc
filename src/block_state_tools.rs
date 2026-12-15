//! Utilities for orientation-related block states (port of `gdpc.block_state_tools`).
//!
//! Block states stay strings, as in gdpc. Lookups that gdpc does with a dict (and that raise
//! `KeyError`/`ValueError` on unknown input) return `Option`. Transform functions pass strings
//! they don't recognize through unchanged, like gdpc.

use glam::{BVec3, IVec3};

use thiserror::Error;

use crate::vector_tools::Rotation;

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

/// Returns `values[(index + rotation) % values.len()]` with Python's modulo, computed without
/// overflow: `rotation` is reduced modulo the (small) length first.
fn rotated_value(values: &[&'static str], index: usize, rotation: Rotation) -> &'static str {
    let len = values.len();
    let shift = i32::try_from(len)
        .ok()
        .and_then(|len_i32| rotation.quarter_turns().checked_rem_euclid(len_i32))
        .and_then(|shift| usize::try_from(shift).ok())
        .unwrap_or(0);
    // Exact: `index` and `shift` are both below `len`, so the sum cannot saturate.
    let position = index.saturating_add(shift).checked_rem(len).unwrap_or(0);
    values.get(position).copied().unwrap_or_default()
}

/// Returns the rotated "axis" block state string. Strings other than `"x"`/`"z"` are returned
/// unchanged.
#[must_use]
pub fn rotate_axis(axis: &str, rotation: Rotation) -> String {
    rotated_axis(axis, rotation).unwrap_or(axis).to_owned()
}

/// [`rotate_axis`] without allocating: `None` means `axis` is returned unchanged.
pub(crate) fn rotated_axis(axis: &str, rotation: Rotation) -> Option<&'static str> {
    const STRINGS: [&str; 2] = ["x", "z"];
    STRINGS
        .iter()
        .position(|&s| s == axis)
        .map(|index| rotated_value(&STRINGS, index, rotation))
}

/// Returns the transformed "axis" block state string (flipping does not affect axes).
#[must_use]
pub fn transform_axis(axis: &str, rotation: Rotation) -> String {
    rotate_axis(axis, rotation)
}

/// Returns the rotated "facing" block state string. Non-horizontal and unknown strings are
/// returned unchanged.
#[must_use]
pub fn rotate_facing(facing: &str, rotation: Rotation) -> String {
    rotated_facing(facing, rotation)
        .unwrap_or(facing)
        .to_owned()
}

/// [`rotate_facing`] without allocating: `None` means `facing` is returned unchanged.
fn rotated_facing(facing: &str, rotation: Rotation) -> Option<&'static str> {
    HORIZONTAL_FACINGS
        .iter()
        .position(|&s| s == facing)
        .map(|index| rotated_value(&HORIZONTAL_FACINGS, index, rotation))
}

/// Returns the flipped "facing" block state string.
#[must_use]
pub fn flip_facing(facing: &str, flip: BVec3) -> String {
    flipped_facing(facing, flip).unwrap_or(facing).to_owned()
}

/// [`flip_facing`] without allocating: `None` means `facing` is returned unchanged.
const fn flipped_facing(facing: &str, flip: BVec3) -> Option<&'static str> {
    match facing.as_bytes() {
        b"east" if flip.x => Some("west"),
        b"west" if flip.x => Some("east"),
        b"down" if flip.y => Some("up"),
        b"up" if flip.y => Some("down"),
        b"north" if flip.z => Some("south"),
        b"south" if flip.z => Some("north"),
        _ => None,
    }
}

/// Returns the transformed "facing" block state string. Flips first, rotates second.
#[must_use]
pub fn transform_facing(facing: &str, rotation: Rotation, flip: BVec3) -> String {
    transformed_facing(facing, rotation, flip)
        .unwrap_or(facing)
        .to_owned()
}

/// [`transform_facing`] without allocating: `None` means `facing` is returned unchanged.
pub(crate) fn transformed_facing(
    facing: &str,
    rotation: Rotation,
    flip: BVec3,
) -> Option<&'static str> {
    let flipped = flipped_facing(facing, flip);
    rotated_facing(flipped.unwrap_or(facing), rotation).or(flipped)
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

/// A "rotation" block state that Python's `int()` cannot parse (gdpc: `ValueError`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid literal for int() with base 10: {0:?}")]
pub struct InvalidRotationStateError(pub String);

/// Parses a "rotation" block state like Python's `int()` (surrounding whitespace and a sign are
/// allowed). Not reduced: an unflipped value keeps its text (gdpc quirk).
fn parse_rotation_state(value: &str) -> Result<i64, InvalidRotationStateError> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| InvalidRotationStateError(value.to_owned()))
}

/// Returns the rotated "rotation" block state string.
///
/// `block_state_rotation` is a value of the "rotation" block state (as used by e.g. signs);
/// `rotation` is a gdpc transformation rotation (quarter turns).
///
/// # Errors
///
/// Returns [`InvalidRotationStateError`] if `block_state_rotation` is not an integer.
pub fn rotate_rotation(
    block_state_rotation: &str,
    rotation: Rotation,
) -> Result<String, InvalidRotationStateError> {
    // (value + 4 * rotation) % 16, with the value reduced first so nothing can overflow.
    let value = parse_rotation_state(block_state_rotation)?.rem_euclid(16);
    let shift = i64::from(rotation.quarter_turns()).saturating_mul(4);
    Ok(value.saturating_add(shift).rem_euclid(16).to_string())
}

/// Returns the flipped "rotation" block state string.
///
/// # Errors
///
/// Returns [`InvalidRotationStateError`] if `rotation` is not an integer.
pub fn flip_rotation(rotation: &str, flip: BVec3) -> Result<String, InvalidRotationStateError> {
    // Like gdpc, the value is reduced modulo 16 only when flipped. Reducing it before the
    // subtraction gives the same result and keeps it in 0..16, so nothing can saturate.
    let mut value = parse_rotation_state(rotation)?;
    if flip.x {
        value = 16_i64.saturating_sub(value.rem_euclid(16)).rem_euclid(16);
    }
    if flip.z {
        value = 8_i64.saturating_sub(value.rem_euclid(16)).rem_euclid(16);
    }
    Ok(value.to_string())
}

/// Returns the transformed "rotation" block state string. Flips first, rotates second.
///
/// # Errors
///
/// Returns [`InvalidRotationStateError`] if `block_state_rotation` is not an integer.
pub fn transform_rotation(
    block_state_rotation: &str,
    rotation: Rotation,
    flip: BVec3,
) -> Result<String, InvalidRotationStateError> {
    transformed_rotation(block_state_rotation, rotation, flip).map(str::to_owned)
}

/// [`transform_rotation`] without the intermediate strings: [`flip_rotation`]'s text is parsed
/// back to the same integer, and [`rotate_rotation`] always returns one of [`ROTATION_VALUES`].
pub(crate) fn transformed_rotation(
    block_state_rotation: &str,
    rotation: Rotation,
    flip: BVec3,
) -> Result<&'static str, InvalidRotationStateError> {
    let mut value = parse_rotation_state(block_state_rotation)?;
    if flip.x {
        value = 16_i64.saturating_sub(value.rem_euclid(16)).rem_euclid(16);
    }
    if flip.z {
        value = 8_i64.saturating_sub(value.rem_euclid(16)).rem_euclid(16);
    }
    let shift = i64::from(rotation.quarter_turns()).saturating_mul(4);
    let rotated = value.rem_euclid(16).saturating_add(shift).rem_euclid(16);
    Ok(usize::try_from(rotated)
        .ok()
        .and_then(|index| ROTATION_VALUES.get(index))
        .copied()
        .unwrap_or_default())
}

/// Returns the inverted "half" block state string. Only `"bottom"`/`"top"` are inverted (doors
/// use `"lower"`/`"upper"`, which are left unchanged).
#[must_use]
pub fn invert_half(half: &str) -> String {
    inverted_half(half).unwrap_or(half).to_owned()
}

/// [`invert_half`] without allocating: `None` means `half` is returned unchanged.
const fn inverted_half(half: &str) -> Option<&'static str> {
    match half.as_bytes() {
        b"bottom" => Some("top"),
        b"top" => Some("bottom"),
        _ => None,
    }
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

/// [`transform_half`] without allocating: `None` means `half` is returned unchanged.
pub(crate) const fn transformed_half(half: &str, flip: BVec3) -> Option<&'static str> {
    if flip.y { inverted_half(half) } else { None }
}
