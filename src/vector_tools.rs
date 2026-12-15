//! Vector tools: direction constants, [`Rect`] and [`Box`], and point-generation functions
//! (port of `gdpc.vector_tools`).
//!
//! gdpc's `Vec2iLike`/`Vec3iLike` parameters become [`IVec2`]/[`IVec3`]; convert arrays with
//! `IVec3::from([x, y, z])`. Where gdpc raises `ValueError`, `IndexError` or `ZeroDivisionError`
//! on invalid arguments, this returns a [`VectorToolsError`]. Integer arithmetic is checked:
//! where Python's unbounded integers would give a result that does not fit, this returns
//! [`OverflowError`]. Shapes that gdpc builds in a `set` are returned sorted (by x, then y, then
//! z).

use std::fmt;
use std::num::{NonZeroI32, TryFromIntError};

use glam::{BVec2, BVec3, IVec2, IVec3};
use ndarray::{ArrayBase, ArrayView2, ArrayView3, Data, DataMut, Ix2, Ix3, s};
use thiserror::Error;

pub use crate::error::OverflowError;
use crate::error::{OrOverflow, TryArith};
use crate::utils::non_zero_sign;

// =================================================================================================
// Constants
// =================================================================================================

/// `ZERO_2D`.
pub const ZERO_2D: IVec2 = IVec2::new(0, 0);
/// `X_2D`.
pub const X_2D: IVec2 = IVec2::new(1, 0);
/// `Y_2D`.
pub const Y_2D: IVec2 = IVec2::new(0, 1);
/// `XY_2D`.
pub const XY_2D: IVec2 = IVec2::new(1, 1);
/// `EAST_2D`.
pub const EAST_2D: IVec2 = IVec2::new(1, 0);
/// `WEST_2D`.
pub const WEST_2D: IVec2 = IVec2::new(-1, 0);
/// `SOUTH_2D`.
pub const SOUTH_2D: IVec2 = IVec2::new(0, 1);
/// `NORTH_2D`.
pub const NORTH_2D: IVec2 = IVec2::new(0, -1);
/// `NORTHWEST_2D`.
pub const NORTHWEST_2D: IVec2 = IVec2::new(-1, -1);
/// `NORTHEAST_2D`.
pub const NORTHEAST_2D: IVec2 = IVec2::new(1, -1);
/// `SOUTHEAST_2D`.
pub const SOUTHEAST_2D: IVec2 = IVec2::new(1, 1);
/// `SOUTHWEST_2D`.
pub const SOUTHWEST_2D: IVec2 = IVec2::new(-1, 1);
/// `CARDINALS_2D` as a set (order not meaningful).
pub const CARDINALS_2D: [IVec2; 4] = [
    IVec2::new(-1, 0),
    IVec2::new(0, -1),
    IVec2::new(0, 1),
    IVec2::new(1, 0),
];
/// `INTERCARDINALS_2D` as a set (order not meaningful).
pub const INTERCARDINALS_2D: [IVec2; 4] = [
    IVec2::new(-1, -1),
    IVec2::new(-1, 1),
    IVec2::new(1, -1),
    IVec2::new(1, 1),
];
/// `CARDINALS_AND_DIAGONALS_2D` as a set (order not meaningful).
pub const CARDINALS_AND_DIAGONALS_2D: [IVec2; 8] = [
    IVec2::new(-1, -1),
    IVec2::new(-1, 0),
    IVec2::new(-1, 1),
    IVec2::new(0, -1),
    IVec2::new(0, 1),
    IVec2::new(1, -1),
    IVec2::new(1, 0),
    IVec2::new(1, 1),
];
/// `DIAGONALS_2D` as a set (order not meaningful).
pub const DIAGONALS_2D: [IVec2; 4] = [
    IVec2::new(-1, -1),
    IVec2::new(-1, 1),
    IVec2::new(1, -1),
    IVec2::new(1, 1),
];
/// `ORDERED_CARDINALS_2D` in order.
pub const ORDERED_CARDINALS_2D: [IVec2; 4] = [
    IVec2::new(1, 0),
    IVec2::new(0, 1),
    IVec2::new(-1, 0),
    IVec2::new(0, -1),
];
/// `ORDERED_INTERCARDINALS_2D` in order.
pub const ORDERED_INTERCARDINALS_2D: [IVec2; 4] = [
    IVec2::new(1, 1),
    IVec2::new(-1, 1),
    IVec2::new(-1, -1),
    IVec2::new(1, -1),
];
/// `ORDERED_CARDINALS_AND_DIAGONALS_2D` in order.
pub const ORDERED_CARDINALS_AND_DIAGONALS_2D: [IVec2; 8] = [
    IVec2::new(1, 0),
    IVec2::new(1, 1),
    IVec2::new(0, 1),
    IVec2::new(-1, 1),
    IVec2::new(-1, 0),
    IVec2::new(-1, -1),
    IVec2::new(0, -1),
    IVec2::new(1, -1),
];
/// `ZERO_3D`.
pub const ZERO_3D: IVec3 = IVec3::new(0, 0, 0);
/// `X_3D`.
pub const X_3D: IVec3 = IVec3::new(1, 0, 0);
/// `Y_3D`.
pub const Y_3D: IVec3 = IVec3::new(0, 1, 0);
/// `Z_3D`.
pub const Z_3D: IVec3 = IVec3::new(0, 0, 1);
/// `XY_3D`.
pub const XY_3D: IVec3 = IVec3::new(1, 1, 0);
/// `XZ_3D`.
pub const XZ_3D: IVec3 = IVec3::new(1, 0, 1);
/// `YZ_3D`.
pub const YZ_3D: IVec3 = IVec3::new(0, 1, 1);
/// `XYZ_3D`.
pub const XYZ_3D: IVec3 = IVec3::new(1, 1, 1);
/// `UP_3D`.
pub const UP_3D: IVec3 = IVec3::new(0, 1, 0);
/// `DOWN_3D`.
pub const DOWN_3D: IVec3 = IVec3::new(0, -1, 0);
/// `EAST_3D`.
pub const EAST_3D: IVec3 = IVec3::new(1, 0, 0);
/// `WEST_3D`.
pub const WEST_3D: IVec3 = IVec3::new(-1, 0, 0);
/// `SOUTH_3D`.
pub const SOUTH_3D: IVec3 = IVec3::new(0, 0, 1);
/// `NORTH_3D`.
pub const NORTH_3D: IVec3 = IVec3::new(0, 0, -1);
/// `NORTHEAST_3D`.
pub const NORTHEAST_3D: IVec3 = IVec3::new(1, 0, -1);
/// `NORTHWEST_3D`.
pub const NORTHWEST_3D: IVec3 = IVec3::new(-1, 0, -1);
/// `SOUTHWEST_3D`.
pub const SOUTHWEST_3D: IVec3 = IVec3::new(-1, 0, 1);
/// `SOUTHEAST_3D`.
pub const SOUTHEAST_3D: IVec3 = IVec3::new(1, 0, 1);
/// `CARDINALS_3D` as a set (order not meaningful).
pub const CARDINALS_3D: [IVec3; 4] = [
    IVec3::new(-1, 0, 0),
    IVec3::new(0, 0, -1),
    IVec3::new(0, 0, 1),
    IVec3::new(1, 0, 0),
];
/// `INTERCARDINALS_3D` as a set (order not meaningful).
pub const INTERCARDINALS_3D: [IVec3; 4] = [
    IVec3::new(-1, 0, -1),
    IVec3::new(-1, 0, 1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, 0, 1),
];
/// `CARDINALS_AND_DIAGONALS_3D` as a set (order not meaningful).
pub const CARDINALS_AND_DIAGONALS_3D: [IVec3; 8] = [
    IVec3::new(-1, 0, -1),
    IVec3::new(-1, 0, 0),
    IVec3::new(-1, 0, 1),
    IVec3::new(0, 0, -1),
    IVec3::new(0, 0, 1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, 0, 0),
    IVec3::new(1, 0, 1),
];
/// `ORDERED_CARDINALS_3D` in order.
pub const ORDERED_CARDINALS_3D: [IVec3; 4] = [
    IVec3::new(1, 0, 0),
    IVec3::new(0, 0, 1),
    IVec3::new(-1, 0, 0),
    IVec3::new(0, 0, -1),
];
/// `ORDERED_INTERCARDINALS_3D` in order.
pub const ORDERED_INTERCARDINALS_3D: [IVec3; 4] = [
    IVec3::new(1, 0, 1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 0, -1),
    IVec3::new(1, 0, -1),
];
/// `ORDERED_CARDINALS_AND_DIAGONALS_3D` in order.
pub const ORDERED_CARDINALS_AND_DIAGONALS_3D: [IVec3; 8] = [
    IVec3::new(1, 0, 0),
    IVec3::new(1, 0, 1),
    IVec3::new(0, 0, 1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 0, 0),
    IVec3::new(-1, 0, -1),
    IVec3::new(0, 0, -1),
    IVec3::new(1, 0, -1),
];
/// `DIRECTIONS_3D` as a set (order not meaningful).
pub const DIRECTIONS_3D: [IVec3; 6] = [
    IVec3::new(-1, 0, 0),
    IVec3::new(0, -1, 0),
    IVec3::new(0, 0, -1),
    IVec3::new(0, 0, 1),
    IVec3::new(0, 1, 0),
    IVec3::new(1, 0, 0),
];
/// `EDGE_DIAGONALS_3D` as a set (order not meaningful).
pub const EDGE_DIAGONALS_3D: [IVec3; 12] = [
    IVec3::new(-1, -1, 0),
    IVec3::new(-1, 0, -1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 1, 0),
    IVec3::new(0, -1, -1),
    IVec3::new(0, -1, 1),
    IVec3::new(0, 1, -1),
    IVec3::new(0, 1, 1),
    IVec3::new(1, -1, 0),
    IVec3::new(1, 0, -1),
    IVec3::new(1, 0, 1),
    IVec3::new(1, 1, 0),
];
/// `DIRECTIONS_AND_EDGE_DIAGONALS_3D` as a set (order not meaningful).
pub const DIRECTIONS_AND_EDGE_DIAGONALS_3D: [IVec3; 18] = [
    IVec3::new(-1, -1, 0),
    IVec3::new(-1, 0, -1),
    IVec3::new(-1, 0, 0),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 1, 0),
    IVec3::new(0, -1, -1),
    IVec3::new(0, -1, 0),
    IVec3::new(0, -1, 1),
    IVec3::new(0, 0, -1),
    IVec3::new(0, 0, 1),
    IVec3::new(0, 1, -1),
    IVec3::new(0, 1, 0),
    IVec3::new(0, 1, 1),
    IVec3::new(1, -1, 0),
    IVec3::new(1, 0, -1),
    IVec3::new(1, 0, 0),
    IVec3::new(1, 0, 1),
    IVec3::new(1, 1, 0),
];
/// `CORNER_DIAGONALS_3D` as a set (order not meaningful).
pub const CORNER_DIAGONALS_3D: [IVec3; 8] = [
    IVec3::new(-1, -1, -1),
    IVec3::new(-1, -1, 1),
    IVec3::new(-1, 1, -1),
    IVec3::new(-1, 1, 1),
    IVec3::new(1, -1, -1),
    IVec3::new(1, -1, 1),
    IVec3::new(1, 1, -1),
    IVec3::new(1, 1, 1),
];
/// `DIRECTIONS_AND_ALL_DIAGONALS_3D` as a set (order not meaningful).
pub const DIRECTIONS_AND_ALL_DIAGONALS_3D: [IVec3; 26] = [
    IVec3::new(-1, -1, -1),
    IVec3::new(-1, -1, 0),
    IVec3::new(-1, -1, 1),
    IVec3::new(-1, 0, -1),
    IVec3::new(-1, 0, 0),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 1, -1),
    IVec3::new(-1, 1, 0),
    IVec3::new(-1, 1, 1),
    IVec3::new(0, -1, -1),
    IVec3::new(0, -1, 0),
    IVec3::new(0, -1, 1),
    IVec3::new(0, 0, -1),
    IVec3::new(0, 0, 1),
    IVec3::new(0, 1, -1),
    IVec3::new(0, 1, 0),
    IVec3::new(0, 1, 1),
    IVec3::new(1, -1, -1),
    IVec3::new(1, -1, 0),
    IVec3::new(1, -1, 1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, 0, 0),
    IVec3::new(1, 0, 1),
    IVec3::new(1, 1, -1),
    IVec3::new(1, 1, 0),
    IVec3::new(1, 1, 1),
];
/// `DIAGONALS_3D` as a set (order not meaningful).
pub const DIAGONALS_3D: [IVec3; 20] = [
    IVec3::new(-1, -1, -1),
    IVec3::new(-1, -1, 0),
    IVec3::new(-1, -1, 1),
    IVec3::new(-1, 0, -1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 1, -1),
    IVec3::new(-1, 1, 0),
    IVec3::new(-1, 1, 1),
    IVec3::new(0, -1, -1),
    IVec3::new(0, -1, 1),
    IVec3::new(0, 1, -1),
    IVec3::new(0, 1, 1),
    IVec3::new(1, -1, -1),
    IVec3::new(1, -1, 0),
    IVec3::new(1, -1, 1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, 0, 1),
    IVec3::new(1, 1, -1),
    IVec3::new(1, 1, 0),
    IVec3::new(1, 1, 1),
];
/// `ORDERED_DIRECTIONS_3D` in order.
pub const ORDERED_DIRECTIONS_3D: [IVec3; 6] = [
    IVec3::new(0, 1, 0),
    IVec3::new(1, 0, 0),
    IVec3::new(0, 0, 1),
    IVec3::new(-1, 0, 0),
    IVec3::new(0, 0, -1),
    IVec3::new(0, -1, 0),
];
/// `ORDERED_EDGE_DIAGONALS_3D` in order.
pub const ORDERED_EDGE_DIAGONALS_3D: [IVec3; 12] = [
    IVec3::new(1, 1, 0),
    IVec3::new(0, 1, 1),
    IVec3::new(-1, 1, 0),
    IVec3::new(0, 1, -1),
    IVec3::new(1, 0, 1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 0, -1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, -1, 0),
    IVec3::new(0, -1, 1),
    IVec3::new(-1, -1, 0),
    IVec3::new(0, -1, -1),
];
/// `ORDERED_DIRECTIONS_AND_EDGE_DIAGONALS_3D` in order.
pub const ORDERED_DIRECTIONS_AND_EDGE_DIAGONALS_3D: [IVec3; 18] = [
    IVec3::new(0, 1, 0),
    IVec3::new(1, 1, 0),
    IVec3::new(0, 1, 1),
    IVec3::new(-1, 1, 0),
    IVec3::new(0, 1, -1),
    IVec3::new(1, 0, 0),
    IVec3::new(1, 0, 1),
    IVec3::new(0, 0, 1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 0, 0),
    IVec3::new(-1, 0, -1),
    IVec3::new(0, 0, -1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, -1, 0),
    IVec3::new(0, -1, 1),
    IVec3::new(-1, -1, 0),
    IVec3::new(0, -1, -1),
    IVec3::new(0, -1, 0),
];
/// `ORDERED_CORNER_DIAGONALS_3D` in order.
pub const ORDERED_CORNER_DIAGONALS_3D: [IVec3; 8] = [
    IVec3::new(1, 1, 1),
    IVec3::new(-1, 1, 1),
    IVec3::new(-1, 1, -1),
    IVec3::new(1, 1, -1),
    IVec3::new(1, -1, 1),
    IVec3::new(-1, -1, 1),
    IVec3::new(-1, -1, -1),
    IVec3::new(1, -1, -1),
];
/// `ORDERED_DIRECTIONS_AND_ALL_DIAGONALS_3D` in order.
pub const ORDERED_DIRECTIONS_AND_ALL_DIAGONALS_3D: [IVec3; 26] = [
    IVec3::new(0, 1, 0),
    IVec3::new(1, 1, 0),
    IVec3::new(1, 1, 1),
    IVec3::new(0, 1, 1),
    IVec3::new(-1, 1, 1),
    IVec3::new(-1, 1, 0),
    IVec3::new(-1, 1, -1),
    IVec3::new(0, 1, -1),
    IVec3::new(1, 1, -1),
    IVec3::new(1, 0, 0),
    IVec3::new(1, 0, 1),
    IVec3::new(0, 0, 1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 0, 0),
    IVec3::new(-1, 0, -1),
    IVec3::new(0, 0, -1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, -1, 0),
    IVec3::new(1, -1, 1),
    IVec3::new(0, -1, 1),
    IVec3::new(-1, -1, 1),
    IVec3::new(-1, -1, 0),
    IVec3::new(-1, -1, -1),
    IVec3::new(0, -1, -1),
    IVec3::new(1, -1, -1),
    IVec3::new(0, -1, 0),
];
/// `ORDERED_DIAGONALS` in order.
pub const ORDERED_DIAGONALS: [IVec3; 20] = [
    IVec3::new(1, 1, 0),
    IVec3::new(1, 1, 1),
    IVec3::new(0, 1, 1),
    IVec3::new(-1, 1, 1),
    IVec3::new(-1, 1, 0),
    IVec3::new(-1, 1, -1),
    IVec3::new(0, 1, -1),
    IVec3::new(1, 1, -1),
    IVec3::new(1, 0, 1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 0, -1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, -1, 0),
    IVec3::new(1, -1, 1),
    IVec3::new(0, -1, 1),
    IVec3::new(-1, -1, 1),
    IVec3::new(-1, -1, 0),
    IVec3::new(-1, -1, -1),
    IVec3::new(0, -1, -1),
    IVec3::new(1, -1, -1),
];

// ==== aliases ====

/// Alias of [`ZERO_3D`].
pub const ZERO: IVec3 = ZERO_3D;
/// Alias of [`X_3D`].
pub const X: IVec3 = X_3D;
/// Alias of [`Y_3D`].
pub const Y: IVec3 = Y_3D;
/// Alias of [`Z_3D`].
pub const Z: IVec3 = Z_3D;
/// Alias of [`XY_3D`].
pub const XY: IVec3 = XY_3D;
/// Alias of [`XZ_3D`].
pub const XZ: IVec3 = XZ_3D;
/// Alias of [`YZ_3D`].
pub const YZ: IVec3 = YZ_3D;
/// Alias of [`XYZ_3D`].
pub const XYZ: IVec3 = XYZ_3D;
/// Alias of [`UP_3D`].
pub const UP: IVec3 = UP_3D;
/// Alias of [`DOWN_3D`].
pub const DOWN: IVec3 = DOWN_3D;
/// Alias of [`EAST_3D`].
pub const EAST: IVec3 = EAST_3D;
/// Alias of [`WEST_3D`].
pub const WEST: IVec3 = WEST_3D;
/// Alias of [`SOUTH_3D`].
pub const SOUTH: IVec3 = SOUTH_3D;
/// Alias of [`NORTH_3D`].
pub const NORTH: IVec3 = NORTH_3D;
/// Alias of [`NORTHEAST_3D`].
pub const NORTHEAST: IVec3 = NORTHEAST_3D;
/// Alias of [`NORTHWEST_3D`].
pub const NORTHWEST: IVec3 = NORTHWEST_3D;
/// Alias of [`SOUTHWEST_3D`].
pub const SOUTHWEST: IVec3 = SOUTHWEST_3D;
/// Alias of [`SOUTHEAST_3D`].
pub const SOUTHEAST: IVec3 = SOUTHEAST_3D;
/// Alias of [`CARDINALS_3D`].
pub const CARDINALS: [IVec3; 4] = CARDINALS_3D;
/// Alias of [`INTERCARDINALS_3D`].
pub const INTERCARDINALS: [IVec3; 4] = INTERCARDINALS_3D;
/// Alias of [`CARDINALS_AND_DIAGONALS_3D`].
pub const CARDINALS_AND_DIAGONALS: [IVec3; 8] = CARDINALS_AND_DIAGONALS_3D;
/// Alias of [`EDGE_DIAGONALS_3D`].
pub const EDGE_DIAGONALS: [IVec3; 12] = EDGE_DIAGONALS_3D;
/// Alias of [`CORNER_DIAGONALS_3D`].
pub const CORNER_DIAGONALS: [IVec3; 8] = CORNER_DIAGONALS_3D;
/// Alias of [`DIRECTIONS_3D`].
pub const DIRECTIONS: [IVec3; 6] = DIRECTIONS_3D;
/// Alias of [`DIRECTIONS_AND_EDGE_DIAGONALS_3D`].
pub const DIRECTIONS_AND_EDGE_DIAGONALS: [IVec3; 18] = DIRECTIONS_AND_EDGE_DIAGONALS_3D;
/// Alias of [`DIRECTIONS_AND_ALL_DIAGONALS_3D`].
pub const DIRECTIONS_AND_ALL_DIAGONALS: [IVec3; 26] = DIRECTIONS_AND_ALL_DIAGONALS_3D;
/// Alias of [`ORDERED_CARDINALS_3D`].
pub const ORDERED_CARDINALS: [IVec3; 4] = ORDERED_CARDINALS_3D;
/// Alias of [`ORDERED_INTERCARDINALS_3D`].
pub const ORDERED_INTERCARDINALS: [IVec3; 4] = ORDERED_INTERCARDINALS_3D;
/// Alias of [`ORDERED_CARDINALS_AND_DIAGONALS_3D`].
pub const ORDERED_CARDINALS_AND_DIAGONALS: [IVec3; 8] = ORDERED_CARDINALS_AND_DIAGONALS_3D;
/// Alias of [`ORDERED_EDGE_DIAGONALS_3D`].
pub const ORDERED_EDGE_DIAGONALS: [IVec3; 12] = ORDERED_EDGE_DIAGONALS_3D;
/// Alias of [`ORDERED_CORNER_DIAGONALS_3D`].
pub const ORDERED_CORNER_DIAGONALS: [IVec3; 8] = ORDERED_CORNER_DIAGONALS_3D;
/// Alias of [`ORDERED_DIRECTIONS_3D`].
pub const ORDERED_DIRECTIONS: [IVec3; 6] = ORDERED_DIRECTIONS_3D;
/// Alias of [`ORDERED_DIRECTIONS_AND_EDGE_DIAGONALS_3D`].
pub const ORDERED_DIRECTIONS_AND_EDGE_DIAGONALS: [IVec3; 18] =
    ORDERED_DIRECTIONS_AND_EDGE_DIAGONALS_3D;
/// Alias of [`ORDERED_DIRECTIONS_AND_ALL_DIAGONALS_3D`].
pub const ORDERED_DIRECTIONS_AND_ALL_DIAGONALS: [IVec3; 26] =
    ORDERED_DIRECTIONS_AND_ALL_DIAGONALS_3D;
/// Alias of [`DIAGONALS_3D`].
pub const DIAGONALS: [IVec3; 20] = DIAGONALS_3D;

// =================================================================================================
// Errors
// =================================================================================================

/// Errors of the vector tools: invalid arguments (gdpc's `ValueError`, `IndexError` and
/// `ZeroDivisionError`) and integer overflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum VectorToolsError {
    /// An integer operation overflowed.
    #[error(transparent)]
    Overflow(#[from] OverflowError),
    /// An ellipsoid diameter was 0 (gdpc: `ZeroDivisionError`).
    #[error("division by zero: ellipsoid diameter is 0")]
    ZeroDiameter,
    /// A grid index was out of bounds (gdpc: numpy's `IndexError`).
    #[error("index {index} is out of bounds for axis with size {size}")]
    IndexOutOfBounds {
        /// The index, before wrapping negative values.
        index: i64,
        /// The size of the axis.
        size: usize,
    },
    /// A fill was asked for an empty point set without a bounding area.
    #[error("cannot fill an empty point set")]
    EmptyPointSet,
}

impl From<TryFromIntError> for VectorToolsError {
    fn from(error: TryFromIntError) -> Self {
        Self::Overflow(error.into())
    }
}

// =================================================================================================
// Axis
// =================================================================================================

/// One of the three axes (gdpc: a dimension index `0`, `1` or `2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a closed set: space has exactly three axes"
)]
pub enum Axis {
    /// The x-axis (gdpc: 0).
    X,
    /// The y-axis (gdpc: 1).
    Y,
    /// The z-axis (gdpc: 2).
    Z,
}

/// A dimension index other than 0, 1 or 2 (gdpc: `ValueError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("invalid dimension \"{0}\"")]
pub struct InvalidAxisError(pub usize);

impl Axis {
    /// All axes, in index order.
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    /// The dimension index: 0, 1 or 2.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }

    /// `vec`'s component along this axis.
    #[must_use]
    pub const fn component(self, vec: IVec3) -> i32 {
        match self {
            Self::X => vec.x,
            Self::Y => vec.y,
            Self::Z => vec.z,
        }
    }
}

impl TryFrom<usize> for Axis {
    type Error = InvalidAxisError;

    fn try_from(index: usize) -> Result<Self, Self::Error> {
        match index {
            0 => Ok(Self::X),
            1 => Ok(Self::Y),
            2 => Ok(Self::Z),
            _ => Err(InvalidAxisError(index)),
        }
    }
}

impl From<Axis> for usize {
    fn from(axis: Axis) -> Self {
        axis.index()
    }
}

// =================================================================================================
// Rotation
// =================================================================================================

/// A rotation in the XZ-plane by a whole number of quarter turns (gdpc: an `int` in `0..=3`).
///
/// A quarter turn rotates (1,0,0) to (0,0,1), which is clockwise in Minecraft's coordinate
/// system. Being a closed set of four values, it cannot hold gdpc's out-of-range rotations: build
/// one with [`from_quarter_turns`](Self::from_quarter_turns) (any integer, reduced modulo 4, as
/// gdpc's block-state helpers do), [`TryFrom<i32>`] (only `0..=3`, as gdpc's `rotate2D` and
/// `Transform.apply` accept) or [`from_degrees`](Self::from_degrees).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a closed set: there are exactly four quarter-turn rotations"
)]
pub enum Rotation {
    /// No rotation (gdpc: 0).
    #[default]
    Zero,
    /// One quarter turn (gdpc: 1).
    Quarter,
    /// Two quarter turns (gdpc: 2).
    Half,
    /// Three quarter turns (gdpc: 3).
    ThreeQuarters,
}

/// A rotation integer outside `0..=3` (gdpc: `ValueError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("rotation must be in {{0,1,2,3}}, got {0}")]
pub struct InvalidRotationError(pub i32);

/// A rotation in degrees that is not a multiple of 90 (gdpc: `ValueError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("only ±90°-rotations and their multiples are valid, got {0}")]
pub struct InvalidDegreesError(pub i32);

impl Rotation {
    /// All rotations, in order of quarter turns.
    pub const ALL: [Self; 4] = [Self::Zero, Self::Quarter, Self::Half, Self::ThreeQuarters];

    /// The rotation by `turns` quarter turns, reduced modulo 4 (so -1 is three quarter turns).
    #[must_use]
    pub const fn from_quarter_turns(turns: i32) -> Self {
        match turns.rem_euclid(4) {
            0 => Self::Zero,
            1 => Self::Quarter,
            2 => Self::Half,
            _ => Self::ThreeQuarters,
        }
    }

    /// The rotation by `degrees`, reduced modulo 360.
    ///
    /// # Errors
    ///
    /// [`InvalidDegreesError`] if `degrees` is not a multiple of 90.
    pub const fn from_degrees(degrees: i32) -> Result<Self, InvalidDegreesError> {
        if degrees.rem_euclid(90) == 0 {
            Ok(Self::from_quarter_turns(degrees.div_euclid(90)))
        } else {
            Err(InvalidDegreesError(degrees))
        }
    }

    /// The number of quarter turns, in `0..=3` (gdpc's integer rotation).
    #[must_use]
    pub const fn quarter_turns(self) -> i32 {
        match self {
            Self::Zero => 0,
            Self::Quarter => 1,
            Self::Half => 2,
            Self::ThreeQuarters => 3,
        }
    }

    /// This rotation followed by `other` (gdpc: `(a + b) % 4`).
    #[must_use]
    pub const fn then(self, other: Self) -> Self {
        // Exact: both are in 0..=3.
        Self::from_quarter_turns(self.quarter_turns().saturating_add(other.quarter_turns()))
    }

    /// The rotation that undoes this one (gdpc: `(4 - r) % 4`).
    #[must_use]
    pub const fn inverse(self) -> Self {
        // Exact: the operand is in 0..=3.
        Self::from_quarter_turns(4_i32.saturating_sub(self.quarter_turns()))
    }

    /// This rotation followed by the inverse of `other` (gdpc: `(a - b + 4) % 4`).
    #[must_use]
    pub const fn minus(self, other: Self) -> Self {
        self.then(other.inverse())
    }

    /// Whether this rotation swaps the X and Z axes (an odd number of quarter turns).
    #[must_use]
    pub const fn swaps_axes(self) -> bool {
        matches!(self, Self::Quarter | Self::ThreeQuarters)
    }
}

impl TryFrom<i32> for Rotation {
    type Error = InvalidRotationError;

    /// Only `0..=3`, like gdpc's `rotate2D`.
    fn try_from(turns: i32) -> Result<Self, Self::Error> {
        if (0..4).contains(&turns) {
            Ok(Self::from_quarter_turns(turns))
        } else {
            Err(InvalidRotationError(turns))
        }
    }
}

impl From<Rotation> for i32 {
    fn from(rotation: Rotation) -> Self {
        rotation.quarter_turns()
    }
}

impl fmt::Display for Rotation {
    /// gdpc's integer rotation.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.quarter_turns())
    }
}

// =================================================================================================
// Integer helpers with Python semantics
// =================================================================================================

/// Python's `a // 2` (floor division), which pyGLM's `//` also uses. Exact for every `a`.
const fn floor_half(a: i32) -> i32 {
    a.div_euclid(2)
}

/// Python's `a % b` (the result has the sign of `b`). Exact for every `a` and non-zero `b`.
const fn python_mod(a: i32, b: NonZeroI32) -> i32 {
    let b = b.get();
    // `checked_rem` only fails (b != 0) for `i32::MIN % -1`, whose remainder is 0.
    let remainder = match a.checked_rem(b) {
        Some(remainder) => remainder,
        None => 0,
    };
    if remainder != 0 && ((remainder < 0) != (b < 0)) {
        // `remainder` and `b` have opposite signs, so the sum can't overflow.
        remainder.saturating_add(b)
    } else {
        remainder
    }
}

const fn floor_half_2d(vec: IVec2) -> IVec2 {
    IVec2::new(floor_half(vec.x), floor_half(vec.y))
}

const fn floor_half_3d(vec: IVec3) -> IVec3 {
    IVec3::new(floor_half(vec.x), floor_half(vec.y), floor_half(vec.z))
}

/// Python's `range(start, stop, step)`.
fn python_range(first: i32, end: i32, step: i32) -> impl Iterator<Item = i32> + Clone {
    std::iter::successors(Some(first), move |value| value.checked_add(step)).take_while(
        move |value| {
            if step > 0 { *value < end } else { *value > end }
        },
    )
}

/// The step towards `end` from `begin`: gdpc's `nonZeroSign(end - begin)`.
const fn step_towards(begin: i32, end: i32) -> i32 {
    if end >= begin { 1 } else { -1 }
}

/// `offset + size` in `i64`. Exact: the sum of two `i32` always fits.
fn wide_end(offset: i32, size: i32) -> i64 {
    i64::from(offset).saturating_add(i64::from(size))
}

fn sorted_2d(mut points: Vec<IVec2>) -> Vec<IVec2> {
    points.sort_unstable_by_key(IVec2::to_array);
    points.dedup();
    points
}

// =================================================================================================
// General
// =================================================================================================

/// Integer vectors that the generic length and distance functions accept: [`IVec2`] and
/// [`IVec3`].
pub trait IntVector: Copy {
    /// Number of components.
    const DIMENSIONS: usize;

    /// The components, as an array.
    type Components: AsRef<[i32]>;

    /// Returns the components.
    fn components(self) -> Self::Components;

    /// `self - other`, or `None` on overflow.
    fn checked_difference(self, other: Self) -> Option<Self>;

    /// The length, computed in `f32` like pyGLM.
    fn length(self) -> f32;

    /// The squared length, computed in `f32` and truncated like gdpc's `int(glm.length2(...))`.
    fn length2(self) -> i64;
}

impl IntVector for IVec2 {
    const DIMENSIONS: usize = 2;
    type Components = [i32; 2];

    fn components(self) -> [i32; 2] {
        self.to_array()
    }

    fn checked_difference(self, other: Self) -> Option<Self> {
        self.checked_sub(other)
    }

    fn length(self) -> f32 {
        self.as_vec2().length()
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "mirrors gdpc's int() of a float"
    )]
    fn length2(self) -> i64 {
        self.as_vec2().length_squared() as i64
    }
}

impl IntVector for IVec3 {
    const DIMENSIONS: usize = 3;
    type Components = [i32; 3];

    fn components(self) -> [i32; 3] {
        self.to_array()
    }

    fn checked_difference(self, other: Self) -> Option<Self> {
        self.checked_sub(other)
    }

    fn length(self) -> f32 {
        self.as_vec3().length()
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "mirrors gdpc's int() of a float"
    )]
    fn length2(self) -> i64 {
        self.as_vec3().length_squared() as i64
    }
}

/// Returns `vec` without its `axis` component.
#[must_use]
pub const fn drop_dimension(vec: IVec3, axis: Axis) -> IVec2 {
    match axis {
        Axis::X => IVec2::new(vec.y, vec.z),
        Axis::Y => IVec2::new(vec.x, vec.z),
        Axis::Z => IVec2::new(vec.x, vec.y),
    }
}

/// Inserts `value` into `vec` as its `axis` component and returns the resulting 3D vector.
#[must_use]
pub const fn add_dimension(vec: IVec2, axis: Axis, value: i32) -> IVec3 {
    match axis {
        Axis::X => IVec3::new(value, vec.x, vec.y),
        Axis::Y => IVec3::new(vec.x, value, vec.y),
        Axis::Z => IVec3::new(vec.x, vec.y, value),
    }
}

/// Returns `vec` without its y-component (i.e., projected on the XZ-plane).
#[must_use]
pub const fn drop_y(vec: IVec3) -> IVec2 {
    IVec2::new(vec.x, vec.z)
}

/// Returns the 3D vector `(vec.x, y, vec.y)`.
#[must_use]
pub const fn add_y(vec: IVec2, y: i32) -> IVec3 {
    IVec3::new(vec.x, y, vec.y)
}

/// Returns `vec` with its y-component set to `y`.
#[must_use]
pub const fn set_y(vec: IVec3, y: i32) -> IVec3 {
    IVec3::new(vec.x, y, vec.z)
}

/// Returns `vec` modulo `modulus` with Python's modulo semantics (the result has the sign of
/// `modulus`), unlike glam's `%`.
#[must_use]
pub const fn true_mod_2d(vec: IVec2, modulus: NonZeroI32) -> IVec2 {
    IVec2::new(python_mod(vec.x, modulus), python_mod(vec.y, modulus))
}

/// Returns `vec` modulo `modulus` with Python's modulo semantics (the result has the sign of
/// `modulus`), unlike glam's `%`.
#[must_use]
pub const fn true_mod_3d(vec: IVec3, modulus: NonZeroI32) -> IVec3 {
    IVec3::new(
        python_mod(vec.x, modulus),
        python_mod(vec.y, modulus),
        python_mod(vec.z, modulus),
    )
}

/// Returns the vector perpendicular to `vec` that points to its right and has the same length.
///
/// # Errors
///
/// Overflow if `vec.x == i32::MIN`.
pub fn perpendicular(vec: IVec2) -> Result<IVec2, OverflowError> {
    Ok(IVec2::new(vec.y, vec.x.try_neg()?))
}

/// Returns `vec`, rotated by `rotation`.
///
/// # Errors
///
/// Overflow if a negated component is `i32::MIN`.
pub fn rotate_2d(vec: IVec2, rotation: Rotation) -> Result<IVec2, OverflowError> {
    Ok(match rotation {
        Rotation::Zero => vec,
        Rotation::Quarter => IVec2::new(vec.y.try_neg()?, vec.x),
        Rotation::Half => vec.try_neg()?,
        Rotation::ThreeQuarters => IVec2::new(vec.y, vec.x.try_neg()?),
    })
}

/// Returns `vec`, rotated in the XZ-plane by `rotation`.
///
/// # Errors
///
/// See [`rotate_2d`].
pub fn rotate_3d(vec: IVec3, rotation: Rotation) -> Result<IVec3, OverflowError> {
    Ok(add_y(rotate_2d(drop_y(vec), rotation)?, vec.y))
}

/// Returns the rotation such that applying it after `flip` is equivalent to applying `flip`
/// after `rotation`.
#[must_use]
pub const fn flip_rotation_2d(rotation: Rotation, flip: BVec2) -> Rotation {
    // gdpc: (rotation * scale.x * scale.y + 4) % 4, with each scale ±1.
    if flip.x == flip.y {
        rotation
    } else {
        rotation.inverse()
    }
}

/// Returns the rotation such that applying it after `flip` is equivalent to applying `flip`
/// after `rotation`.
#[must_use]
pub const fn flip_rotation_3d(rotation: Rotation, flip: BVec3) -> Rotation {
    flip_rotation_2d(rotation, BVec2::new(flip.x, flip.z))
}

/// Componentwise `v / 2`, truncating toward zero like glam's `/` (exact: halving cannot
/// overflow).
trait Halve {
    fn halved(self) -> Self;
}

impl Halve for IVec2 {
    fn halved(self) -> Self {
        Self::new(self.x / 2, self.y / 2)
    }
}

impl Halve for IVec3 {
    fn halved(self) -> Self {
        Self::new(self.x / 2, self.y / 2, self.z / 2)
    }
}

/// See [`Halve`].
fn halve<V: Halve>(vector: V) -> V {
    vector.halved()
}

/// Returns the effective size of a rect of size `size` rotated by `rotation`.
#[must_use]
pub const fn rotate_size_2d(size: IVec2, rotation: Rotation) -> IVec2 {
    if rotation.swaps_axes() {
        IVec2::new(size.y, size.x)
    } else {
        size
    }
}

/// Returns the effective size of a box of size `size` rotated in the XZ-plane by `rotation`.
#[must_use]
pub const fn rotate_size_3d(size: IVec3, rotation: Rotation) -> IVec3 {
    add_y(rotate_size_2d(drop_y(size), rotation), size.y)
}

/// Returns a vector with 1 where `flip` is false and -1 where it is true.
#[must_use]
pub fn flip_to_scale_2d(flip: BVec2) -> IVec2 {
    IVec2::select(flip, IVec2::NEG_ONE, IVec2::ONE)
}

/// Returns a vector with 1 where `flip` is false and -1 where it is true.
#[must_use]
pub fn flip_to_scale_3d(flip: BVec3) -> IVec3 {
    IVec3::select(flip, IVec3::NEG_ONE, IVec3::ONE)
}

/// Returns whether `scale` flips space in each axis.
#[must_use]
pub fn scale_to_flip_2d(scale: IVec2) -> BVec2 {
    scale.cmplt(IVec2::ZERO)
}

/// Returns whether `scale` flips space in each axis.
#[must_use]
pub fn scale_to_flip_3d(scale: IVec3) -> BVec3 {
    scale.cmplt(IVec3::ZERO)
}

/// Returns the axis-aligned unit vector closest to `vec`.
#[must_use]
pub fn to_axis_vector_2d(vec: IVec2) -> IVec2 {
    if vec.x.unsigned_abs() > vec.y.unsigned_abs() {
        IVec2::new(non_zero_sign(vec.x), 0)
    } else {
        IVec2::new(0, non_zero_sign(vec.y))
    }
}

/// Returns the rotation that rotates (0,-1) closest to `direction`.
#[must_use]
pub fn direction_to_rotation(direction: IVec2) -> Rotation {
    let vec = to_axis_vector_2d(direction);
    if vec.y < 0 {
        Rotation::Zero
    } else if vec.x > 0 {
        Rotation::Quarter
    } else if vec.y > 0 {
        Rotation::Half
    } else {
        Rotation::ThreeQuarters
    }
}

/// Returns the length of `vec`, computed in `f32` like pyGLM.
pub fn length<V: IntVector>(vec: V) -> f32 {
    vec.length()
}

/// Returns the squared length of `vec`.
pub fn length2<V: IntVector>(vec: V) -> i64 {
    vec.length2()
}

/// Returns the distance between `vec_a` and `vec_b`, computed in `f32` like pyGLM.
///
/// # Errors
///
/// Overflow if `vec_a - vec_b` overflows.
pub fn distance<V: IntVector>(vec_a: V, vec_b: V) -> Result<f32, OverflowError> {
    Ok(vec_a.checked_difference(vec_b).or_overflow()?.length())
}

/// Returns the squared distance between `vec_a` and `vec_b`.
///
/// # Errors
///
/// Overflow if `vec_a - vec_b` overflows.
pub fn distance2<V: IntVector>(vec_a: V, vec_b: V) -> Result<i64, OverflowError> {
    Ok(vec_a.checked_difference(vec_b).or_overflow()?.length2())
}

/// Returns the L1 norm of `vec`.
pub fn l1_norm<V: IntVector>(vec: V) -> i64 {
    // Exact: at most three `i32` magnitudes, which always fit in an `i64`.
    vec.components()
        .as_ref()
        .iter()
        .map(|&c| i64::from(c.unsigned_abs()))
        .fold(0, i64::saturating_add)
}

/// Returns the L1 distance between `vec_a` and `vec_b`.
///
/// # Errors
///
/// Overflow if `vec_a - vec_b` overflows.
pub fn l1_distance<V: IntVector>(vec_a: V, vec_b: V) -> Result<i64, OverflowError> {
    Ok(l1_norm(vec_a.checked_difference(vec_b).or_overflow()?))
}

/// Returns the corners of the rect between `corner1` and `corner2`, ordered so that the first is
/// smaller in each axis.
#[must_use]
pub fn ordered_corners_2d(corner1: IVec2, corner2: IVec2) -> (IVec2, IVec2) {
    (corner1.min(corner2), corner1.max(corner2))
}

/// Returns the corners of the box between `corner1` and `corner2`, ordered so that the first is
/// smaller in each axis.
#[must_use]
pub fn ordered_corners_3d(corner1: IVec3, corner2: IVec3) -> (IVec3, IVec3) {
    (corner1.min(corner2), corner1.max(corner2))
}

/// Returns `(dimensionality, flat dimension indices)` of the volume between `corner1` and
/// `corner2`.
///
/// Preserved gdpc bug: the dimensionality is the number of dimensions minus the *sum* of the flat
/// indices, not minus their count.
pub fn get_dimensionality<V: IntVector>(corner1: V, corner2: V) -> (i32, Vec<usize>) {
    let flat_sides: Vec<usize> = corner1
        .components()
        .as_ref()
        .iter()
        .zip(corner2.components().as_ref())
        .enumerate()
        .filter(|(_, (a, b))| a == b)
        .map(|(i, _)| i)
        .collect();
    let index_sum = flat_sides.iter().copied().fold(0, usize::saturating_add);
    // Exact: the indices are distinct and below DIMENSIONS (at most 3), so their sum is at most
    // 0 + 1 + 2 = 3 and never exceeds DIMENSIONS.
    let dimensionality = V::DIMENSIONS.saturating_sub(index_sum);
    (i32::try_from(dimensionality).unwrap_or(0), flat_sides)
}

// =================================================================================================
// Rect and Box
// =================================================================================================

/// A rectangle, defined by an offset and a size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rect {
    /// This rect's offset (its first corner).
    pub offset: IVec2,
    /// This rect's size.
    pub size: IVec2,
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Rect(({}, {}), ({}, {}))",
            self.offset.x, self.offset.y, self.size.x, self.size.y
        )
    }
}

impl Rect {
    /// Creates a rect with the given `offset` and `size`.
    #[must_use]
    pub const fn new(offset: IVec2, size: IVec2) -> Self {
        Self { offset, size }
    }

    /// Iterates over all points in this rect, x-major.
    ///
    /// # Errors
    ///
    /// Overflow if [`end`](Self::end) overflows.
    pub fn points(&self) -> Result<impl Iterator<Item = IVec2> + use<>, OverflowError> {
        let (begin, end) = (self.begin(), self.end()?);
        Ok((begin.x..end.x).flat_map(move |x| (begin.y..end.y).map(move |y| IVec2::new(x, y))))
    }

    /// Equivalent to `offset`.
    #[must_use]
    pub const fn begin(&self) -> IVec2 {
        self.offset
    }

    /// Sets `offset`.
    pub const fn set_begin(&mut self, begin: IVec2) {
        self.offset = begin;
    }

    /// Equivalent to `offset + size`.
    ///
    /// # Errors
    ///
    /// Overflow if the sum overflows.
    pub fn end(&self) -> Result<IVec2, OverflowError> {
        self.offset.try_add(self.size)
    }

    /// Sets `size` so that `end() == end`.
    ///
    /// # Errors
    ///
    /// Overflow if the new size overflows; `self` is then unchanged.
    pub fn set_end(&mut self, end: IVec2) -> Result<(), OverflowError> {
        self.size = end.try_sub(self.offset)?;
        Ok(())
    }

    /// Equivalent to `offset + size - 1`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn last(&self) -> Result<IVec2, OverflowError> {
        self.end()?.try_sub(IVec2::ONE)
    }

    /// Sets `size` so that `last() == last`.
    ///
    /// # Errors
    ///
    /// Overflow if the new size overflows; `self` is then unchanged.
    pub fn set_last(&mut self, last: IVec2) -> Result<(), OverflowError> {
        self.size = last.try_sub(self.offset)?.try_add(IVec2::ONE)?;
        Ok(())
    }

    /// This rect's middle point, rounded down.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn middle(&self) -> Result<IVec2, VectorToolsError> {
        Ok(self.offset.try_add(floor_half_2d(self.size))?)
    }

    /// Equivalent to [`middle`](Self::middle).
    ///
    /// # Errors
    ///
    /// See [`middle`](Self::middle).
    pub fn center(&self) -> Result<IVec2, VectorToolsError> {
        self.middle()
    }

    /// This rect's surface area.
    #[must_use]
    pub fn area(&self) -> i64 {
        // Exact: the product of two `i32` always fits in an `i64`.
        i64::from(self.size.x).saturating_mul(i64::from(self.size.y))
    }

    /// This rect's corner points.
    ///
    /// # Errors
    ///
    /// Overflow if a corner overflows.
    pub fn corners(&self) -> Result<[IVec2; 4], OverflowError> {
        let a = IVec2::new(self.size.x.try_sub(1)?, 0);
        let b = IVec2::new(0, self.size.y.try_sub(1)?);
        let o = self.offset;
        Ok([o, o.try_add(a)?, o.try_add(b)?, o.try_add(a)?.try_add(b)?])
    }

    /// Returns whether this rect contains `vec`.
    #[must_use]
    pub fn contains(&self, vec: IVec2) -> bool {
        let (o, s) = (self.offset, self.size);
        o.x <= vec.x
            && i64::from(vec.x) < wide_end(o.x, s.x)
            && o.y <= vec.y
            && i64::from(vec.y) < wide_end(o.y, s.y)
    }

    /// Returns whether this rect and `other` have any overlap.
    ///
    /// Like gdpc, this compares with `<=`, so rects that only touch also collide.
    #[must_use]
    pub fn collides(&self, other: &Self) -> bool {
        let (o, s) = (self.offset, self.size);
        let (oo, os) = (other.offset, other.size);
        i64::from(o.x) <= wide_end(oo.x, os.x)
            && wide_end(o.x, s.x) >= i64::from(oo.x)
            && i64::from(o.y) <= wide_end(oo.y, os.y)
            && wide_end(o.y, s.y) >= i64::from(oo.y)
    }

    /// Returns the squared distance between this rect and `vec`.
    ///
    /// # Errors
    ///
    /// Overflow if the result does not fit in an `i64`.
    pub fn squared_distance_to_vec(&self, vec: IVec2) -> Result<i64, OverflowError> {
        let dx = axis_distance(self.offset.x, self.size.x, vec.x);
        let dy = axis_distance(self.offset.y, self.size.y, vec.y);
        dx.try_mul(dx)?.try_add(dy.try_mul(dy)?)
    }

    /// Returns the distance between this rect and `vec`.
    ///
    /// # Errors
    ///
    /// See [`squared_distance_to_vec`](Self::squared_distance_to_vec).
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "matches gdpc's math.sqrt of an int"
    )]
    pub fn distance_to_vec(&self, vec: IVec2) -> Result<f64, OverflowError> {
        Ok((self.squared_distance_to_vec(vec)? as f64).sqrt())
    }

    /// Returns a copy of this rect, translated by `translation`.
    ///
    /// # Errors
    ///
    /// Overflow if the new offset overflows.
    pub fn translated(&self, translation: IVec2) -> Result<Self, OverflowError> {
        Ok(Self::new(self.offset.try_add(translation)?, self.size))
    }

    /// Morphologically dilates this rect by `dilation`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows; `self` is then unchanged.
    pub fn dilate(&mut self, dilation: i32) -> Result<(), OverflowError> {
        *self = self.dilated(dilation)?;
        Ok(())
    }

    /// Returns a copy of this rect, morphologically dilated by `dilation`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn dilated(&self, dilation: i32) -> Result<Self, OverflowError> {
        let dilation = IVec2::splat(dilation);
        Ok(Self::new(
            self.offset.try_sub(dilation)?,
            self.size.try_add(dilation.try_mul(IVec2::splat(2))?)?,
        ))
    }

    /// Morphologically erodes this rect by `erosion`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows; `self` is then unchanged.
    pub fn erode(&mut self, erosion: i32) -> Result<(), OverflowError> {
        self.dilate(erosion.try_neg()?)
    }

    /// Returns a copy of this rect, morphologically eroded by `erosion`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn eroded(&self, erosion: i32) -> Result<Self, OverflowError> {
        self.dilated(erosion.try_neg()?)
    }

    /// Returns an offset such that `Rect::new(offset, size).middle() == self.middle()`.
    ///
    /// Like gdpc, this divides with truncation, while [`middle`](Self::middle) floors, so the
    /// two can disagree for negative sizes.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn centered_sub_rect_offset(&self, size: IVec2) -> Result<IVec2, OverflowError> {
        let half = halve(self.size.try_sub(size)?);
        self.offset.try_add(half)
    }

    /// Returns a rect of size `size` with the same middle as this rect.
    ///
    /// # Errors
    ///
    /// See [`centered_sub_rect_offset`](Self::centered_sub_rect_offset).
    pub fn centered_sub_rect(&self, size: IVec2) -> Result<Self, OverflowError> {
        Ok(Self::new(self.centered_sub_rect_offset(size)?, size))
    }

    /// Returns the rect between `corner_a` and `corner_b` (inclusive), which may be any opposing
    /// corners.
    ///
    /// # Errors
    ///
    /// Overflow if the size overflows.
    pub fn between(corner_a: IVec2, corner_b: IVec2) -> Result<Self, OverflowError> {
        let (first, last) = ordered_corners_2d(corner_a, corner_b);
        Ok(Self::new(first, last.try_sub(first)?.try_add(IVec2::ONE)?))
    }

    /// Returns the smallest rect containing all `points`, or `None` if there are none.
    ///
    /// # Errors
    ///
    /// Overflow if the size overflows.
    pub fn bounding(
        points: impl IntoIterator<Item = IVec2>,
    ) -> Result<Option<Self>, OverflowError> {
        let mut points = points.into_iter();
        let Some(first) = points.next() else {
            return Ok(None);
        };
        let (min, max) = points.fold((first, first), |(min, max), p| (min.min(p), max.max(p)));
        Ok(Some(Self::between(min, max)?))
    }

    /// Returns the corresponding box.
    #[must_use]
    pub const fn to_box(&self, offset_y: i32, size_y: i32) -> Box {
        Box::new(add_y(self.offset, offset_y), add_y(self.size, size_y))
    }

    /// Iterates over this rect's outline points.
    ///
    /// # Errors
    ///
    /// Overflow if a corner of the outline overflows.
    pub fn outline(&self) -> Result<impl Iterator<Item = IVec2> + use<>, OverflowError> {
        let first = self.begin();
        let last = self.last()?;
        Ok(loop_2d(first, IVec2::new(last.x, first.y.try_add(1)?))
            .chain(loop_2d(
                IVec2::new(last.x, first.y),
                IVec2::new(last.x.try_add(1)?, last.y),
            ))
            .chain(loop_2d(last, IVec2::new(first.x, last.y.try_sub(1)?)))
            .chain(loop_2d(
                IVec2::new(first.x, last.y),
                IVec2::new(first.x.try_sub(1)?, first.y),
            )))
    }
}

/// The distance from the range `[offset, offset + size)` to `value` along one axis:
/// `max(offset - value, 0, value - (offset + size - 1))`. Exact: computed in `i64`, where sums of
/// a few `i32` always fit.
fn axis_distance(offset: i32, size: i32, value: i32) -> i64 {
    let (offset, size, value) = (i64::from(offset), i64::from(size), i64::from(value));
    let last = offset.saturating_add(size).saturating_sub(1);
    offset
        .saturating_sub(value)
        .max(0)
        .max(value.saturating_sub(last))
}

/// A box, defined by an offset and a size.
///
/// Named after gdpc's `Box`; it shadows `std::boxed::Box` where imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Box {
    /// This box's offset (its first corner).
    pub offset: IVec3,
    /// This box's size.
    pub size: IVec3,
}

impl fmt::Display for Box {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (o, s) = (self.offset, self.size);
        write!(
            f,
            "Box(({}, {}, {}), ({}, {}, {}))",
            o.x, o.y, o.z, s.x, s.y, s.z
        )
    }
}

impl Box {
    /// Creates a box with the given `offset` and `size`.
    #[must_use]
    pub const fn new(offset: IVec3, size: IVec3) -> Self {
        Self { offset, size }
    }

    /// Iterates over all points in this box, x-major, then y, then z.
    ///
    /// # Errors
    ///
    /// Overflow if [`end`](Self::end) overflows.
    pub fn points(&self) -> Result<impl Iterator<Item = IVec3> + use<>, OverflowError> {
        let (begin, end) = (self.begin(), self.end()?);
        Ok((begin.x..end.x).flat_map(move |x| {
            (begin.y..end.y).flat_map(move |y| (begin.z..end.z).map(move |z| IVec3::new(x, y, z)))
        }))
    }

    /// Equivalent to `offset`.
    #[must_use]
    pub const fn begin(&self) -> IVec3 {
        self.offset
    }

    /// Sets `offset`.
    pub const fn set_begin(&mut self, begin: IVec3) {
        self.offset = begin;
    }

    /// Equivalent to `offset + size`.
    ///
    /// # Errors
    ///
    /// Overflow if the sum overflows.
    pub fn end(&self) -> Result<IVec3, OverflowError> {
        self.offset.try_add(self.size)
    }

    /// Sets `size` so that `end() == end`.
    ///
    /// # Errors
    ///
    /// Overflow if the new size overflows; `self` is then unchanged.
    pub fn set_end(&mut self, end: IVec3) -> Result<(), OverflowError> {
        self.size = end.try_sub(self.offset)?;
        Ok(())
    }

    /// Equivalent to `offset + size - 1`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn last(&self) -> Result<IVec3, OverflowError> {
        self.end()?.try_sub(IVec3::ONE)
    }

    /// Sets `size` so that `last() == last`.
    ///
    /// # Errors
    ///
    /// Overflow if the new size overflows; `self` is then unchanged.
    pub fn set_last(&mut self, last: IVec3) -> Result<(), OverflowError> {
        self.size = last.try_sub(self.offset)?.try_add(IVec3::ONE)?;
        Ok(())
    }

    /// This box's middle point, rounded down.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn middle(&self) -> Result<IVec3, VectorToolsError> {
        Ok(self.offset.try_add(floor_half_3d(self.size))?)
    }

    /// Equivalent to [`middle`](Self::middle).
    ///
    /// # Errors
    ///
    /// See [`middle`](Self::middle).
    pub fn center(&self) -> Result<IVec3, VectorToolsError> {
        self.middle()
    }

    /// This box's volume.
    ///
    /// # Errors
    ///
    /// Overflow if the volume does not fit in an `i64`.
    pub fn volume(&self) -> Result<i64, OverflowError> {
        i64::from(self.size.x)
            .try_mul(i64::from(self.size.y))?
            .try_mul(i64::from(self.size.z))
    }

    /// This box's corner points.
    ///
    /// # Errors
    ///
    /// Overflow if a corner overflows.
    pub fn corners(&self) -> Result<[IVec3; 8], OverflowError> {
        let a = IVec3::new(self.size.x.try_sub(1)?, 0, 0);
        let b = IVec3::new(0, self.size.y.try_sub(1)?, 0);
        let c = IVec3::new(0, 0, self.size.z.try_sub(1)?);
        let o = self.offset;
        let ab = a.try_add(b)?;
        Ok([
            o,
            o.try_add(a)?,
            o.try_add(b)?,
            o.try_add(c)?,
            o.try_add(ab)?,
            o.try_add(a.try_add(c)?)?,
            o.try_add(b.try_add(c)?)?,
            o.try_add(ab.try_add(c)?)?,
        ])
    }

    /// Returns whether this box contains `vec`.
    #[must_use]
    pub fn contains(&self, vec: IVec3) -> bool {
        self.to_rect().contains(drop_y(vec))
            && self.offset.y <= vec.y
            && i64::from(vec.y) < wide_end(self.offset.y, self.size.y)
    }

    /// Returns whether this box and `other` have any overlap.
    ///
    /// Like gdpc, this compares with `<=`, so boxes that only touch also collide.
    #[must_use]
    pub fn collides(&self, other: &Self) -> bool {
        let (o, s) = (self.offset, self.size);
        let (oo, os) = (other.offset, other.size);
        self.to_rect().collides(&other.to_rect())
            && i64::from(o.y) <= wide_end(oo.y, os.y)
            && wide_end(o.y, s.y) >= i64::from(oo.y)
    }

    /// Returns the squared distance between this box and `vec`.
    ///
    /// # Errors
    ///
    /// Overflow if the result does not fit in an `i64`.
    pub fn squared_distance_to_vec(&self, vec: IVec3) -> Result<i64, OverflowError> {
        let dx = axis_distance(self.offset.x, self.size.x, vec.x);
        let dy = axis_distance(self.offset.y, self.size.y, vec.y);
        let dz = axis_distance(self.offset.z, self.size.z, vec.z);
        dx.try_mul(dx)?
            .try_add(dy.try_mul(dy)?)?
            .try_add(dz.try_mul(dz)?)
    }

    /// Returns the distance between this box and `vec`.
    ///
    /// # Errors
    ///
    /// See [`squared_distance_to_vec`](Self::squared_distance_to_vec).
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "matches gdpc's math.sqrt of an int"
    )]
    pub fn distance_to_vec(&self, vec: IVec3) -> Result<f64, OverflowError> {
        Ok((self.squared_distance_to_vec(vec)? as f64).sqrt())
    }

    /// Returns a copy of this box, translated by `translation`.
    ///
    /// # Errors
    ///
    /// Overflow if the new offset overflows.
    pub fn translated(&self, translation: IVec3) -> Result<Self, OverflowError> {
        Ok(Self::new(self.offset.try_add(translation)?, self.size))
    }

    /// Morphologically dilates this box by `dilation`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows; `self` is then unchanged.
    pub fn dilate(&mut self, dilation: i32) -> Result<(), OverflowError> {
        *self = self.dilated(dilation)?;
        Ok(())
    }

    /// Returns a copy of this box, morphologically dilated by `dilation`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn dilated(&self, dilation: i32) -> Result<Self, OverflowError> {
        let dilation = IVec3::splat(dilation);
        Ok(Self::new(
            self.offset.try_sub(dilation)?,
            self.size.try_add(dilation.try_mul(IVec3::splat(2))?)?,
        ))
    }

    /// Morphologically erodes this box by `erosion`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows; `self` is then unchanged.
    pub fn erode(&mut self, erosion: i32) -> Result<(), OverflowError> {
        self.dilate(erosion.try_neg()?)
    }

    /// Returns a copy of this box, morphologically eroded by `erosion`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn eroded(&self, erosion: i32) -> Result<Self, OverflowError> {
        self.dilated(erosion.try_neg()?)
    }

    /// Returns an offset such that `Box::new(offset, size).middle() == self.middle()`.
    ///
    /// Like gdpc, this divides with truncation, while [`middle`](Self::middle) floors.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn centered_sub_box_offset(&self, size: IVec3) -> Result<IVec3, OverflowError> {
        let half = halve(self.size.try_sub(size)?);
        self.offset.try_add(half)
    }

    /// Returns a box of size `size` with the same middle as this box.
    ///
    /// # Errors
    ///
    /// See [`centered_sub_box_offset`](Self::centered_sub_box_offset).
    pub fn centered_sub_box(&self, size: IVec3) -> Result<Self, OverflowError> {
        Ok(Self::new(self.centered_sub_box_offset(size)?, size))
    }

    /// Returns the box between `corner_a` and `corner_b` (inclusive), which may be any opposing
    /// corners.
    ///
    /// # Errors
    ///
    /// Overflow if the size overflows.
    pub fn between(corner_a: IVec3, corner_b: IVec3) -> Result<Self, OverflowError> {
        let (first, last) = ordered_corners_3d(corner_a, corner_b);
        Ok(Self::new(first, last.try_sub(first)?.try_add(IVec3::ONE)?))
    }

    /// Returns the smallest box containing all `points`, or `None` if there are none.
    ///
    /// # Errors
    ///
    /// Overflow if the size overflows.
    pub fn bounding(
        points: impl IntoIterator<Item = IVec3>,
    ) -> Result<Option<Self>, OverflowError> {
        let mut points = points.into_iter();
        let Some(first) = points.next() else {
            return Ok(None);
        };
        let (min, max) = points.fold((first, first), |(min, max), p| (min.min(p), max.max(p)));
        Ok(Some(Self::between(min, max)?))
    }

    /// Returns this box's XZ-plane as a rect.
    #[must_use]
    pub const fn to_rect(&self) -> Rect {
        Rect::new(drop_y(self.offset), drop_y(self.size))
    }

    /// Iterates over all points on this box's surface.
    ///
    /// Like gdpc, a box with `size.y == 1` yields its single layer twice.
    ///
    /// # Errors
    ///
    /// Overflow if a corner of the surface overflows.
    pub fn shell(&self) -> Result<impl Iterator<Item = IVec3> + use<>, OverflowError> {
        let (f, l) = (self.begin(), self.last()?);
        let bottom = loop_3d(
            f,
            IVec3::new(l.x.try_add(1)?, f.y.try_add(1)?, l.z.try_add(1)?),
        );
        let top = loop_3d(IVec3::new(f.x, l.y, f.z), l.try_add(IVec3::ONE)?);
        let sides = if self.size.y >= 3 {
            let y = f.y.try_add(1)?;
            Some(
                loop_3d(
                    IVec3::new(f.x, y, f.z),
                    IVec3::new(l.x, l.y, f.z.try_add(1)?),
                )
                .chain(loop_3d(
                    IVec3::new(l.x, y, f.z),
                    IVec3::new(l.x.try_add(1)?, l.y, l.z),
                ))
                .chain(loop_3d(
                    IVec3::new(l.x, y, l.z),
                    IVec3::new(f.x, l.y, l.z.try_sub(1)?),
                ))
                .chain(loop_3d(
                    IVec3::new(f.x, y, l.z),
                    IVec3::new(f.x.try_sub(1)?, l.y, f.z),
                )),
            )
        } else {
            None
        };
        Ok(bottom.chain(top).chain(sides.into_iter().flatten()))
    }

    /// Iterates over all points on this box's edges.
    ///
    /// Like gdpc, a box with `size.y == 1` yields its single layer's edges twice.
    ///
    /// # Errors
    ///
    /// Overflow if a corner of the edges overflows.
    pub fn wireframe(&self) -> Result<impl Iterator<Item = IVec3> + use<>, OverflowError> {
        let (f, l) = (self.begin(), self.last()?);
        let face = |y: i32| -> Result<_, OverflowError> {
            let (y_up, y_down) = (y.try_add(1)?, y.try_sub(1)?);
            Ok(loop_3d(
                IVec3::new(f.x, y, f.z),
                IVec3::new(l.x, y_up, f.z.try_add(1)?),
            )
            .chain(loop_3d(
                IVec3::new(l.x, y, f.z),
                IVec3::new(l.x.try_add(1)?, y_up, l.z),
            ))
            .chain(loop_3d(
                IVec3::new(l.x, y, l.z),
                IVec3::new(f.x, y_down, l.z.try_sub(1)?),
            ))
            .chain(loop_3d(
                IVec3::new(f.x, y, l.z),
                IVec3::new(f.x.try_sub(1)?, y_down, f.z),
            )))
        };
        let pillar = |x: i32, z: i32| -> Result<_, OverflowError> {
            Ok(loop_3d(
                IVec3::new(x, f.y.try_add(1)?, z),
                IVec3::new(x.try_add(1)?, l.y, z.try_add(1)?),
            ))
        };
        let sides = if self.size.y >= 3 {
            Some(
                pillar(f.x, f.z)?
                    .chain(pillar(l.x, f.z)?)
                    .chain(pillar(l.x, l.z)?)
                    .chain(pillar(f.x, l.z)?),
            )
        } else {
            None
        };
        Ok(face(f.y)?
            .chain(face(l.y)?)
            .chain(sides.into_iter().flatten()))
    }
}

/// Resolves a Python slice `[begin:end]` against a length.
fn python_slice(begin: i64, end: i64, len: usize) -> (usize, usize) {
    let len_i64 = i64::try_from(len).unwrap_or(i64::MAX);
    let resolve = |index: i64| -> usize {
        // Saturation cannot change the result: it is clamped to `0..=len` either way.
        let resolved = if index < 0 {
            index.saturating_add(len_i64).max(0)
        } else {
            index.min(len_i64)
        };
        usize::try_from(resolved).unwrap_or(0)
    };
    let (start, stop) = (resolve(begin), resolve(end));
    (start, stop.max(start))
}

/// `python_slice` of one axis of a rect or box.
fn axis_slice(offset: i32, size: i32, len: usize) -> (usize, usize) {
    python_slice(i64::from(offset), wide_end(offset, size), len)
}

/// Returns the slice of `array` defined by `rect`, with numpy's slice semantics (negative indices
/// count from the end; out-of-range bounds are clamped).
pub fn rect_slice<A, S: Data<Elem = A>>(
    array: &ArrayBase<S, Ix2>,
    rect: Rect,
) -> ArrayView2<'_, A> {
    let (x0, x1) = axis_slice(rect.offset.x, rect.size.x, array.dim().0);
    let (y0, y1) = axis_slice(rect.offset.y, rect.size.y, array.dim().1);
    array.slice(s![x0..x1, y0..y1])
}

/// Sets the slice of `array` defined by `rect` (see [`rect_slice`]) to `value`.
pub fn set_rect_slice<A: Clone, S: DataMut<Elem = A>>(
    array: &mut ArrayBase<S, Ix2>,
    rect: Rect,
    value: A,
) {
    let (x0, x1) = axis_slice(rect.offset.x, rect.size.x, array.dim().0);
    let (y0, y1) = axis_slice(rect.offset.y, rect.size.y, array.dim().1);
    array.slice_mut(s![x0..x1, y0..y1]).fill(value);
}

/// Returns the slice of `array` defined by `box_`, with numpy's slice semantics.
pub fn box_slice<A, S: Data<Elem = A>>(array: &ArrayBase<S, Ix3>, box_: Box) -> ArrayView3<'_, A> {
    let (o, s) = (box_.offset, box_.size);
    let (x0, x1) = axis_slice(o.x, s.x, array.dim().0);
    let (y0, y1) = axis_slice(o.y, s.y, array.dim().1);
    let (z0, z1) = axis_slice(o.z, s.z, array.dim().2);
    array.slice(s![x0..x1, y0..y1, z0..z1])
}

/// Sets the slice of `array` defined by `box_` (see [`box_slice`]) to `value`.
pub fn set_box_slice<A: Clone, S: DataMut<Elem = A>>(
    array: &mut ArrayBase<S, Ix3>,
    box_: Box,
    value: A,
) {
    let (o, s) = (box_.offset, box_.size);
    let (x0, x1) = axis_slice(o.x, s.x, array.dim().0);
    let (y0, y1) = axis_slice(o.y, s.y, array.dim().1);
    let (z0, z1) = axis_slice(o.z, s.z, array.dim().2);
    array.slice_mut(s![x0..x1, y0..y1, z0..z1]).fill(value);
}

// =================================================================================================
// Point generation
// =================================================================================================

/// Iterates over all points between `begin` and `end` (end-exclusive), stepping towards `end` in
/// each axis. gdpc's one-argument form is `loop_2d(IVec2::ZERO, end)`.
pub fn loop_2d(begin: IVec2, end: IVec2) -> impl Iterator<Item = IVec2> + use<> {
    let ys = python_range(begin.y, end.y, step_towards(begin.y, end.y));
    python_range(begin.x, end.x, step_towards(begin.x, end.x))
        .flat_map(move |x| ys.clone().map(move |y| IVec2::new(x, y)))
}

/// Iterates over all points between `begin` and `end` (end-exclusive), stepping towards `end` in
/// each axis. gdpc's one-argument form is `loop_3d(IVec3::ZERO, end)`.
pub fn loop_3d(begin: IVec3, end: IVec3) -> impl Iterator<Item = IVec3> + use<> {
    Loop3d::new(begin, end)
}

/// Whether `value` is still inside a Python `range(.., end, step)`.
const fn in_python_range(value: i32, end: i32, step: i32) -> bool {
    if step > 0 { value < end } else { value > end }
}

/// The values a Python `range(value, end, step)` with `step` ±1 has left.
fn python_range_len(value: i32, end: i32, step: i32) -> u64 {
    if in_python_range(value, end, step) {
        i64::from(end).abs_diff(i64::from(value))
    } else {
        0
    }
}

/// [`loop_3d`]'s iterator: an odometer over x (slowest), y, z (fastest), each a Python range
/// with step ±1 towards its end. The same points as three nested `python_range`s.
#[derive(Debug, Clone)]
struct Loop3d {
    begin: IVec3,
    end: IVec3,
    step: IVec3,
    next: Option<IVec3>,
}

impl Loop3d {
    fn new(begin: IVec3, end: IVec3) -> Self {
        let step = IVec3::new(
            step_towards(begin.x, end.x),
            step_towards(begin.y, end.y),
            step_towards(begin.z, end.z),
        );
        let nonempty = in_python_range(begin.x, end.x, step.x)
            && in_python_range(begin.y, end.y, step.y)
            && in_python_range(begin.z, end.z, step.z);
        Self {
            begin,
            end,
            step,
            next: nonempty.then_some(begin),
        }
    }

    /// The next value of one axis' range after `value`, if any.
    fn advance(value: i32, end: i32, step: i32) -> Option<i32> {
        value
            .checked_add(step)
            .filter(|&next| in_python_range(next, end, step))
    }
}

impl Iterator for Loop3d {
    type Item = IVec3;

    #[inline]
    fn next(&mut self) -> Option<IVec3> {
        let current = self.next?;
        self.next = if let Some(z) = Self::advance(current.z, self.end.z, self.step.z) {
            Some(IVec3::new(current.x, current.y, z))
        } else if let Some(y) = Self::advance(current.y, self.end.y, self.step.y) {
            Some(IVec3::new(current.x, y, self.begin.z))
        } else {
            Self::advance(current.x, self.end.x, self.step.x)
                .map(|x| IVec3::new(x, self.begin.y, self.begin.z))
        };
        Some(current)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let Some(current) = self.next else {
            return (0, Some(0));
        };
        let rows = python_range_len(self.begin.y, self.end.y, self.step.y);
        let columns = python_range_len(self.begin.z, self.end.z, self.step.z);
        let x_left = python_range_len(current.x, self.end.x, self.step.x);
        let y_left = python_range_len(current.y, self.end.y, self.step.y);
        let z_left = python_range_len(current.z, self.end.z, self.step.z);
        // Points in the full x-planes after this one, the full rows after this one, and this row.
        let remaining = u128::from(x_left.saturating_sub(1))
            .saturating_mul(u128::from(rows))
            .saturating_mul(u128::from(columns))
            .saturating_add(
                u128::from(y_left.saturating_sub(1)).saturating_mul(u128::from(columns)),
            )
            .saturating_add(u128::from(z_left));
        let remaining = usize::try_from(remaining).ok();
        (remaining.unwrap_or(usize::MAX), remaining)
    }
}

impl std::iter::FusedIterator for Loop3d {}

/// Iterates over all points in the rect between `corner1` and `corner2` (inclusive).
///
/// # Errors
///
/// Overflow if the rect's size or end overflows.
pub fn cuboid_2d(
    corner1: IVec2,
    corner2: IVec2,
) -> Result<impl Iterator<Item = IVec2> + use<>, OverflowError> {
    Rect::between(corner1, corner2)?.points()
}

/// Iterates over all points in the box between `corner1` and `corner2` (inclusive).
///
/// # Errors
///
/// Overflow if the box's size or end overflows.
pub fn cuboid_3d(
    corner1: IVec3,
    corner2: IVec3,
) -> Result<impl Iterator<Item = IVec3> + use<>, OverflowError> {
    Box::between(corner1, corner2)?.points()
}

/// A dense `N`-dimensional grid of cells, indexed like a C-ordered numpy array.
struct Grid<const N: usize> {
    dims: [usize; N],
    strides: [usize; N],
    cells: Vec<u8>,
}

impl<const N: usize> Grid<N> {
    fn new(dims: [usize; N]) -> Result<Self, OverflowError> {
        let mut strides = [0; N];
        let mut len = 1_usize;
        for (stride, &dim) in strides.iter_mut().zip(&dims).rev() {
            *stride = len;
            len = len.try_mul(dim)?;
        }
        Ok(Self {
            dims,
            strides,
            cells: vec![0; len],
        })
    }

    /// Flat index of `coords`, with numpy's indexing rules: negative indices count from the end.
    fn numpy_index(&self, coords: [i64; N]) -> Result<usize, VectorToolsError> {
        let mut flat = 0_usize;
        for ((&coord, &dim), &stride) in coords.iter().zip(&self.dims).zip(&self.strides) {
            let dim_i64 = i64::try_from(dim)?;
            let wrapped = if coord < 0 {
                coord.try_add(dim_i64)?
            } else {
                coord
            };
            if !(0..dim_i64).contains(&wrapped) {
                return Err(VectorToolsError::IndexOutOfBounds {
                    index: coord,
                    size: dim,
                });
            }
            flat = flat.try_add(usize::try_from(wrapped)?.try_mul(stride)?)?;
        }
        Ok(flat)
    }

    fn set(&mut self, coords: [i64; N]) -> Result<(), VectorToolsError> {
        let index = self.numpy_index(coords)?;
        if let Some(cell) = self.cells.get_mut(index) {
            *cell = 1;
        }
        Ok(())
    }

    fn is_set(&self, coords: [i64; N]) -> Result<bool, VectorToolsError> {
        let index = self.numpy_index(coords)?;
        Ok(self.cells.get(index).is_some_and(|&cell| cell != 0))
    }

    fn unravel(&self, flat: usize) -> Result<[i64; N], OverflowError> {
        let mut coords = [0; N];
        for ((coord, &dim), &stride) in coords.iter_mut().zip(&self.dims).zip(&self.strides) {
            let index = flat
                .checked_div(stride)
                .and_then(|quotient| quotient.checked_rem(dim))
                .or_overflow()?;
            *coord = i64::try_from(index)?;
        }
        Ok(coords)
    }

    /// numpy's `argwhere` plus `offset`: the coordinates of the nonzero cells, in C order,
    /// translated by `offset` and converted to `i32` (overflow if a nonzero cell's does not fit).
    fn argwhere_global(&self, offset: [i64; N]) -> Result<Vec<[i32; N]>, OverflowError> {
        let mut found = Vec::new();
        let (Some(&row_len), Some(&offset_last)) = (self.dims.last(), offset.last()) else {
            return Ok(found);
        };
        if row_len == 0 {
            return Ok(found);
        }
        // Walk the rows along the last axis, advancing the outer coordinates like an odometer.
        let mut coords = [0_i64; N];
        let mut dims = [0_i64; N];
        for (dim_i64, &dim) in dims.iter_mut().zip(&self.dims) {
            *dim_i64 = i64::try_from(dim)?;
        }
        for row in self.cells.chunks_exact(row_len) {
            // A cheap scan skips empty rows (most of a thickened line's grid).
            if row.iter().any(|&cell| cell != 0) {
                // The outer coordinates; the last one is set per cell.
                let mut row_global = [0_i32; N];
                for ((global, &coord), &o) in row_global
                    .iter_mut()
                    .zip(&coords)
                    .zip(&offset)
                    .take(N.saturating_sub(1))
                {
                    *global = i32::try_from(coord.try_add(o)?)?;
                }
                for (index, _) in (0_i64..).zip(row).filter(|&(_, &cell)| cell != 0) {
                    let mut point = row_global;
                    if let Some(last) = point.last_mut() {
                        *last = i32::try_from(offset_last.try_add(index)?)?;
                    }
                    found.push(point);
                }
            }
            for (coord, &dim) in coords.iter_mut().zip(&dims).rev().skip(1) {
                *coord = coord.try_add(1)?;
                if *coord < dim {
                    break;
                }
                *coord = 0;
            }
        }
        Ok(found)
    }

    /// skimage's `flood_fill(grid, seed, 1, connectivity=1)`.
    ///
    /// A scanline fill: the filled region (the unset cells connected to `seed`) does not depend
    /// on the visit order. Each popped seed fills its run along the last axis, then queues one
    /// seed per unset run in the neighboring rows next to it.
    fn flood_fill(&mut self, seed: usize) -> Result<(), OverflowError> {
        // Filling a region of set cells with 1 changes nothing.
        if self.cells.get(seed) != Some(&0) {
            return Ok(());
        }
        let Some(&row_len) = self.dims.last() else {
            return Ok(());
        };
        let mut seed_coords = [0_usize; N];
        for (coord, local) in seed_coords.iter_mut().zip(self.unravel(seed)?) {
            *coord = usize::try_from(local)?;
        }
        let mut stack = vec![(seed, seed_coords)];
        while let Some((flat, coords)) = stack.pop() {
            let Some(&z) = coords.last() else {
                continue;
            };
            let row_start = flat.try_sub(z)?;
            let Some(row) = self.cells.get_mut(row_start..row_start.try_add(row_len)?) else {
                continue;
            };
            // Already filled from another seed.
            if row.get(z) != Some(&0) {
                continue;
            }
            let (before, from_z) = row.split_at(z);
            let left = before
                .iter()
                .rposition(|&cell| cell != 0)
                .map_or(Ok(0), |set| set.try_add(1))?;
            let right = z.try_add(
                from_z
                    .iter()
                    .position(|&cell| cell != 0)
                    .unwrap_or(from_z.len()),
            )?;
            if let Some(run) = row.get_mut(left..right) {
                run.fill(1);
            }
            let outer_axes = N.saturating_sub(1);
            for (axis, ((&coord, &dim), &stride)) in coords
                .iter()
                .zip(&self.dims)
                .zip(&self.strides)
                .enumerate()
                .take(outer_axes)
            {
                let below = coord
                    .checked_sub(1)
                    .map(|neighbor| (row_start.checked_sub(stride), neighbor));
                let above = coord
                    .checked_add(1)
                    .filter(|&neighbor| neighbor < dim)
                    .map(|neighbor| (row_start.checked_add(stride), neighbor));
                for (neighbor_start, neighbor_coord) in [below, above].into_iter().flatten() {
                    let neighbor_start = neighbor_start.or_overflow()?;
                    let Some(neighbor_run) = self
                        .cells
                        .get(neighbor_start.try_add(left)?..neighbor_start.try_add(right)?)
                    else {
                        continue;
                    };
                    let mut in_unset_run = false;
                    for (index, &cell) in (left..).zip(neighbor_run) {
                        if cell == 0 && !in_unset_run {
                            let mut neighbor_coords = coords;
                            if let Some(c) = neighbor_coords.get_mut(axis) {
                                *c = neighbor_coord;
                            }
                            if let Some(c) = neighbor_coords.last_mut() {
                                *c = index;
                            }
                            stack.push((neighbor_start.try_add(index)?, neighbor_coords));
                        }
                        in_unset_run = cell == 0;
                    }
                }
            }
        }
        Ok(())
    }

    /// Sets every in-bounds cell within L1 distance `radius` of `center`: one `center`'s share of
    /// scipy's `binary_dilation(grid, iterations=radius)` with the default cross structure (`radius`
    /// cross dilations reach exactly the L1 ball, and a monotone path between two in-bounds cells
    /// stays in bounds, so the per-iteration clipping drops nothing extra).
    fn set_l1_ball(&mut self, center: [i64; N], ball: &[[i64; N]]) -> Result<(), OverflowError> {
        'cells: for offset in ball {
            let mut flat = 0_usize;
            for (((&c, &o), &dim), &stride) in
                center.iter().zip(offset).zip(&self.dims).zip(&self.strides)
            {
                let Ok(coord) = usize::try_from(c.try_add(o)?) else {
                    continue 'cells;
                };
                if coord >= dim {
                    continue 'cells;
                }
                flat = flat.try_add(coord.try_mul(stride)?)?;
            }
            if let Some(cell) = self.cells.get_mut(flat) {
                *cell = 1;
            }
        }
        Ok(())
    }
}

/// The offsets within L1 distance `radius` of the origin, in `N` dimensions.
fn l1_ball<const N: usize>(radius: i64) -> Result<Vec<[i64; N]>, OverflowError> {
    let mut ball = Vec::new();
    let mut offset = [radius.try_neg()?; N];
    loop {
        if offset.iter().map(|o| o.saturating_abs()).sum::<i64>() <= radius {
            ball.push(offset);
        }
        // Odometer over [-radius, radius]^N.
        let mut axis = N;
        loop {
            let Some(next) = axis.checked_sub(1) else {
                return Ok(ball);
            };
            axis = next;
            let Some(o) = offset.get_mut(axis) else {
                return Ok(ball);
            };
            if *o < radius {
                *o = o.try_add(1)?;
                break;
            }
            *o = radius.try_neg()?;
        }
    }
}

/// `point - offset` in `i64`. Exact: the difference of two `i32` always fits.
fn local_coords<const N: usize>(point: [i32; N], offset: [i32; N]) -> [i64; N] {
    let mut local = [0; N];
    for ((l, &p), &o) in local.iter_mut().zip(&point).zip(&offset) {
        *l = i64::from(p).saturating_sub(i64::from(o));
    }
    local
}

/// The shared body of [`filled_2d`] and [`filled_3d`].
fn filled_points<const N: usize>(
    points: &[[i32; N]],
    seed: [i32; N],
    offset: [i32; N],
    size: [i32; N],
    include_input_points: bool,
) -> Result<Vec<[i32; N]>, VectorToolsError> {
    let mut point_map = Grid::new(size.map(|s| usize::try_from(s).unwrap_or(0)))?;
    for &point in points {
        point_map.set(local_coords(point, offset))?;
    }
    let mut filled = Grid {
        dims: point_map.dims,
        strides: point_map.strides,
        cells: point_map.cells.clone(),
    };
    let seed_index = filled.numpy_index(local_coords(seed, offset))?;
    filled.flood_fill(seed_index)?;
    if !include_input_points {
        for (cell, &point) in filled.cells.iter_mut().zip(&point_map.cells) {
            // Exact: every input point is also set in `filled`.
            *cell = cell.saturating_sub(point);
        }
    }
    Ok(filled.argwhere_global(offset.map(i64::from))?)
}

/// Fills the shape outlined by `points`, starting at `seed_point`, and returns the resulting
/// points in x-major order.
///
/// `bounding_rect` should contain all `points`; if `None`, it is calculated. Like gdpc, the fill
/// is 4-connected, and if `seed_point` is itself on the outline, only the outline is returned.
///
/// # Errors
///
/// [`VectorToolsError::EmptyPointSet`] if `points` is empty and there is no `bounding_rect`;
/// [`VectorToolsError::IndexOutOfBounds`] (gdpc: `IndexError`) if a point or `seed_point` lies
/// outside `bounding_rect` (by more than one rect size on the negative side: numpy wraps negative
/// indices around, and so does this port).
pub fn filled_2d(
    points: &[IVec2],
    seed_point: IVec2,
    bounding_rect: Option<Rect>,
    include_input_points: bool,
) -> Result<Vec<IVec2>, VectorToolsError> {
    let rect = match bounding_rect {
        Some(rect) => rect,
        None => Rect::bounding(points.iter().copied())?.ok_or(VectorToolsError::EmptyPointSet)?,
    };
    let points: Vec<[i32; 2]> = points.iter().map(IVec2::to_array).collect();
    Ok(filled_points(
        &points,
        seed_point.to_array(),
        rect.offset.to_array(),
        rect.size.to_array(),
        include_input_points,
    )?
    .into_iter()
    .map(IVec2::from_array)
    .collect())
}

/// Fills the shape outlined by `points`, starting at `seed_point`, and returns the resulting
/// points in x-major order. See [`filled_2d`].
///
/// # Errors
///
/// See [`filled_2d`].
pub fn filled_3d(
    points: &[IVec3],
    seed_point: IVec3,
    bounding_box: Option<Box>,
    include_input_points: bool,
) -> Result<Vec<IVec3>, VectorToolsError> {
    let box_ = match bounding_box {
        Some(box_) => box_,
        None => Box::bounding(points.iter().copied())?.ok_or(VectorToolsError::EmptyPointSet)?,
    };
    let points: Vec<[i32; 3]> = points.iter().map(IVec3::to_array).collect();
    Ok(filled_points(
        &points,
        seed_point.to_array(),
        box_.offset.to_array(),
        box_.size.to_array(),
        include_input_points,
    )?
    .into_iter()
    .map(IVec3::from_array)
    .collect())
}

/// Appends the points of gdpc's unthickened `_lineArray` from `begin` to `end` to `points`
/// (nothing if `begin == end`).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "mirrors numpy's float interpolation and rint"
)]
fn push_line_points<const N: usize>(
    begin: [i32; N],
    end: [i32; N],
    points: &mut Vec<[i32; N]>,
) -> Result<(), VectorToolsError> {
    let delta = local_coords(end, begin);
    let max_delta = delta.iter().map(|d| d.saturating_abs()).max().unwrap_or(0);
    if max_delta == 0 {
        return Ok(());
    }
    // Exact when `max_delta^2` fits: then no `d * step` below overflows, so every point is pushed.
    if max_delta.checked_mul(max_delta).is_some() {
        points.reserve(usize::try_from(max_delta)?.saturating_add(1));
    }
    for step in 0..=max_delta {
        let mut point = [0; N];
        for ((p, &d), &b) in point.iter_mut().zip(&delta).zip(&begin) {
            let interpolated = d.try_mul(step)? as f64 / max_delta as f64 + f64::from(b);
            *p = i32::try_from(interpolated.round_ties_even() as i64)?;
        }
        points.push(point);
    }
    Ok(())
}

/// gdpc's `_lineArray`: points on the line from `begin` to `end`, optionally thickened.
fn line_points<const N: usize>(
    begin: [i32; N],
    end: [i32; N],
    width: i32,
) -> Result<Vec<[i32; N]>, VectorToolsError> {
    let mut points = Vec::new();
    push_line_points(begin, end, &mut points)?;
    if points.is_empty() || width <= 1 {
        return Ok(points);
    }
    // `points` holds `max_delta + 1` points.
    let max_delta = i64::try_from(points.len())?.try_sub(1)?;
    let mut min_point = [0_i32; N];
    for ((m, &b), &e) in min_point.iter_mut().zip(&begin).zip(&end) {
        *m = b.min(e);
    }
    let width = i64::from(width);
    let array_width = usize::try_from(max_delta.try_add(width.try_mul(2)?)?).unwrap_or(0);
    let mut grid = Grid::new([array_width; N])?;
    let ball = l1_ball::<N>(width.try_sub(1)?)?;
    for &point in &points {
        let mut local = local_coords(point, min_point);
        for coord in &mut local {
            *coord = coord.try_add(width)?;
        }
        grid.set(local)?;
        grid.set_l1_ball(local, &ball)?;
    }
    let mut offset = [0_i64; N];
    for (o, &m) in offset.iter_mut().zip(&min_point) {
        *o = i64::from(m).try_sub(width)?;
    }
    Ok(grid.argwhere_global(offset)?)
}

/// Returns the points on the line between `begin` and `end` (inclusive).
///
/// Like gdpc, the line between two equal points is empty, coordinates are rounded half to even,
/// and a `width > 1` line is returned in x-major order instead of line order.
///
/// # Errors
///
/// Overflow if a point of the (thickened) line overflows.
pub fn line_2d(begin: IVec2, end: IVec2, width: i32) -> Result<Vec<IVec2>, VectorToolsError> {
    Ok(line_points(begin.to_array(), end.to_array(), width)?
        .into_iter()
        .map(IVec2::from_array)
        .collect())
}

/// Returns the points on the line between `begin` and `end` (inclusive). See [`line_2d`].
///
/// # Errors
///
/// See [`line_2d`].
pub fn line_3d(begin: IVec3, end: IVec3, width: i32) -> Result<Vec<IVec3>, VectorToolsError> {
    Ok(line_points(begin.to_array(), end.to_array(), width)?
        .into_iter()
        .map(IVec3::from_array)
        .collect())
}

/// The segments `(points[i], points[i+1])`, preceded by `(last, first)` if `closed`.
fn segments<T: Copy>(points: &[T], closed: bool) -> impl Iterator<Item = (T, T)> + '_ {
    let closing = points.last().zip(points.first()).filter(|_| closed);
    closing
        .into_iter()
        .chain(points.iter().zip(points.iter().skip(1)))
        .map(|(&a, &b)| (a, b))
}

/// Returns all points on the lines that connect `points` (and the last to the first if `closed`).
///
/// # Errors
///
/// See [`line_2d`].
pub fn line_sequence_2d(points: &[IVec2], closed: bool) -> Result<Vec<IVec2>, VectorToolsError> {
    let mut out = Vec::new();
    for (a, b) in segments(points, closed) {
        push_line_points(a.to_array(), b.to_array(), &mut out)?;
    }
    Ok(out.into_iter().map(IVec2::from_array).collect())
}

/// Returns all points on the lines that connect `points` (and the last to the first if `closed`).
///
/// # Errors
///
/// See [`line_2d`].
pub fn line_sequence_3d(points: &[IVec3], closed: bool) -> Result<Vec<IVec3>, VectorToolsError> {
    let mut out = Vec::new();
    for (a, b) in segments(points, closed) {
        push_line_points(a.to_array(), b.to_array(), &mut out)?;
    }
    Ok(out.into_iter().map(IVec3::from_array).collect())
}

/// `center + (x, y)`.
fn offset_2d(center: IVec2, x: i32, y: i32) -> Result<IVec2, OverflowError> {
    center.try_add(IVec2::new(x, y))
}

/// Returns the points of the specified circle, sorted.
///
/// If `diameter` is even, `center` is the bottom-left center point.
///
/// # Errors
///
/// Like gdpc (`IndexError`), [`VectorToolsError::IndexOutOfBounds`] for a filled circle of
/// diameter 1 or 2; overflow if a point overflows.
pub fn circle(center: IVec2, diameter: i32, filled: bool) -> Result<Vec<IVec2>, VectorToolsError> {
    if diameter == 0 {
        return Ok(Vec::new());
    }
    let e = 1_i32.try_sub(diameter.rem_euclid(2))?;
    let mut points = Vec::new();
    let mut eight_points = |x: i32, y: i32| -> Result<(), OverflowError> {
        let (ex, ey, nx, ny) = (e.try_add(x)?, e.try_add(y)?, x.try_neg()?, y.try_neg()?);
        points.extend([
            offset_2d(center, ex, ey)?,
            offset_2d(center, nx, ey)?,
            offset_2d(center, ex, ny)?,
            offset_2d(center, nx, ny)?,
            offset_2d(center, ey, ex)?,
            offset_2d(center, ny, ex)?,
            offset_2d(center, ey, nx)?,
            offset_2d(center, ny, nx)?,
        ]);
        Ok(())
    };
    let radius = floor_half(diameter.try_sub(1)?);
    let (mut x, mut y) = (0, radius);
    let mut d = 3_i32.try_sub(radius.try_mul(2)?)?;
    eight_points(x, y)?;
    while y >= x {
        x = x.try_add(1)?;
        if d > 0 {
            y = y.try_sub(1)?;
            d = d.try_add(x.try_sub(y)?.try_mul(4)?.try_add(10)?)?;
        } else {
            d = d.try_add(x.try_mul(4)?.try_add(6)?)?;
        }
        eight_points(x, y)?;
    }
    let points = sorted_2d(points);
    if filled {
        return filled_2d(
            &points,
            center,
            Some(Rect::new(
                center.try_sub(IVec2::splat(radius))?,
                IVec2::splat(diameter),
            )),
            true,
        );
    }
    Ok(points)
}

/// The center and inclusive size of the volume between `corner1` and `corner2` (ordered).
fn fitting_2d(corner1: IVec2, corner2: IVec2) -> Result<(IVec2, IVec2), VectorToolsError> {
    let (corner1, corner2) = ordered_corners_2d(corner1, corner2);
    let center = floor_half_2d(corner1.try_add(corner2)?);
    let size = corner2.try_sub(corner1)?.try_add(IVec2::ONE)?;
    Ok((center, size))
}

/// The center and inclusive size of the volume between `corner1` and `corner2` (ordered).
fn fitting_3d(corner1: IVec3, corner2: IVec3) -> Result<(IVec3, IVec3), VectorToolsError> {
    let (corner1, corner2) = ordered_corners_3d(corner1, corner2);
    let center = floor_half_3d(corner1.try_add(corner2)?);
    let size = corner2.try_sub(corner1)?.try_add(IVec3::ONE)?;
    Ok((center, size))
}

/// Returns the points of the largest circle that fits between `corner1` and `corner2`, sorted.
///
/// # Errors
///
/// See [`circle`].
pub fn fitting_circle(
    corner1: IVec2,
    corner2: IVec2,
    filled: bool,
) -> Result<Vec<IVec2>, VectorToolsError> {
    let (center, size) = fitting_2d(corner1, corner2)?;
    circle(center, size.min_element(), filled)
}

/// Returns the points of the specified ellipse, sorted.
///
/// If `diameters[axis]` is even, `center[axis]` is the lower center point in that axis.
///
/// # Errors
///
/// See [`circle`], which this uses when both diameters are equal.
#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "mirrors gdpc's float decision parameters"
)]
pub fn ellipse(
    center: IVec2,
    diameters: IVec2,
    filled: bool,
) -> Result<Vec<IVec2>, VectorToolsError> {
    if diameters.x == 0 || diameters.y == 0 {
        return Ok(Vec::new());
    }
    if diameters.x == diameters.y {
        return circle(center, diameters.x, filled);
    }
    let e = IVec2::ONE.try_sub(IVec2::new(diameters.x % 2, diameters.y % 2))?;
    let mut points = Vec::new();
    let mut four_points = |x: i64, y: i64| -> Result<(), VectorToolsError> {
        let (x, y) = (
            i32::try_from(x).unwrap_or_default(),
            i32::try_from(y).unwrap_or_default(),
        );
        let (ex, ey, nx, ny) = (e.x.try_add(x)?, e.y.try_add(y)?, x.try_neg()?, y.try_neg()?);
        points.extend([
            offset_2d(center, ex, ey)?,
            offset_2d(center, nx, ey)?,
            offset_2d(center, ex, ny)?,
            offset_2d(center, nx, ny)?,
        ]);
        if filled {
            points.extend(line_2d(
                offset_2d(center, nx, ey)?,
                offset_2d(center, ex, ey)?,
                1,
            )?);
            points.extend(line_2d(
                offset_2d(center, nx, ny)?,
                offset_2d(center, ex, ny)?,
                1,
            )?);
        }
        Ok(())
    };
    let radii = floor_half_2d(diameters.try_sub(IVec2::ONE)?);
    let (rx, ry) = (i64::from(radii.x), i64::from(radii.y));
    let (width_radius_squared, height_radius_squared) = (rx.try_mul(rx)?, ry.try_mul(ry)?);
    let (two_width_radius_squared, two_height_radius_squared) = (
        width_radius_squared.try_mul(2)?,
        height_radius_squared.try_mul(2)?,
    );
    let (mut x, mut y) = (0_i64, ry);
    let mut d1 = 0.25f64.mul_add(
        width_radius_squared as f64,
        height_radius_squared.try_sub(width_radius_squared.try_mul(ry)?)? as f64,
    );
    let mut dx = two_height_radius_squared.try_mul(x)?;
    let mut dy = two_width_radius_squared.try_mul(y)?;
    while dx < dy {
        four_points(x, y)?;
        x = x.try_add(1)?;
        dx = dx.try_add(two_height_radius_squared)?;
        if d1 < 0.0 {
            d1 += dx.try_add(height_radius_squared)? as f64;
        } else {
            y = y.try_sub(1)?;
            dy = dy.try_sub(two_width_radius_squared)?;
            d1 += dx.try_sub(dy)?.try_add(height_radius_squared)? as f64;
        }
    }
    let (xf, yf) = (x as f64, y as f64);
    let mut d2 = (width_radius_squared as f64).mul_add(
        (yf - 1.0) * (yf - 1.0),
        height_radius_squared as f64 * ((xf + 0.5) * (xf + 0.5)),
    ) - width_radius_squared.try_mul(height_radius_squared)? as f64;
    while y >= 0 {
        four_points(x, y)?;
        y = y.try_sub(1)?;
        dy = dy.try_sub(two_width_radius_squared)?;
        if d2 > 0.0 {
            d2 += width_radius_squared.try_sub(dy)? as f64;
        } else {
            x = x.try_add(1)?;
            dx = dx.try_add(two_height_radius_squared)?;
            d2 += dx.try_sub(dy)?.try_add(width_radius_squared)? as f64;
        }
    }
    Ok(sorted_2d(points))
}

/// Returns the points of the largest ellipse that fits between `corner1` and `corner2`, sorted.
///
/// # Errors
///
/// See [`ellipse`].
pub fn fitting_ellipse(
    corner1: IVec2,
    corner2: IVec2,
    filled: bool,
) -> Result<Vec<IVec2>, VectorToolsError> {
    let (center, size) = fitting_2d(corner1, corner2)?;
    ellipse(center, size, filled)
}

/// Returns the points of the specified cylinder along `axis`.
///
/// If a diameter is even, `base_center` is the lower center point in that axis. `tube` has
/// precedence over `hollow`. gdpc's `diameters: int` form is `IVec2::splat(diameter)`.
///
/// # Errors
///
/// Overflow if a point overflows.
pub fn cylinder(
    base_center: IVec3,
    diameters: IVec2,
    length: i32,
    axis: Axis,
    tube: bool,
    hollow: bool,
) -> Result<Vec<IVec3>, VectorToolsError> {
    if diameters.x == 0 || diameters.y == 0 || length == 0 {
        return Ok(Vec::new());
    }
    let diameters_minus_one = diameters.try_sub(IVec2::ONE)?;
    let corner1 = base_center.try_sub(add_dimension(halve(diameters_minus_one), axis, 0))?;
    let corner2 = corner1.try_add(add_dimension(diameters_minus_one, axis, length.try_sub(1)?))?;
    fitting_cylinder(corner1, corner2, axis, tube, hollow)
}

/// Returns the points of the largest cylinder along `axis` that fits between `corner1` and
/// `corner2`. `tube` has precedence over `hollow`.
///
/// Inherits [`get_dimensionality`]'s preserved bug: some flat volumes are misclassified.
///
/// # Errors
///
/// Overflow if a point overflows.
pub fn fitting_cylinder(
    corner1: IVec3,
    corner2: IVec3,
    axis: Axis,
    tube: bool,
    hollow: bool,
) -> Result<Vec<IVec3>, VectorToolsError> {
    let (corner1, corner2) = ordered_corners_3d(corner1, corner2);
    let (dimensionality, flat_sides) = get_dimensionality(corner1, corner2);
    if dimensionality == 0 {
        return Ok(vec![corner1]);
    }
    if dimensionality == 1 || (dimensionality == 2 && flat_sides.first() != Some(&axis.index())) {
        return Ok(cuboid_3d(corner1, corner2)?.collect());
    }
    let base_corner1 = drop_dimension(corner1, axis);
    let base_corner2 = drop_dimension(corner2, axis);
    let (h0, hn) = (axis.component(corner1), axis.component(corner2));

    let ellipse_points_2d = fitting_ellipse(base_corner1, base_corner2, false)?;
    let ellipse_points_3d = ellipse_points_2d
        .iter()
        .map(|&p| add_dimension(p, axis, h0))
        .collect::<Vec<_>>();
    let (base_points, body_points) = if tube {
        (ellipse_points_3d.clone(), ellipse_points_3d)
    } else {
        let (base_center, _) = fitting_2d(base_corner1, base_corner2)?;
        let base = filled_2d(
            &ellipse_points_2d,
            base_center,
            Some(Rect::between(base_corner1, base_corner2)?),
            true,
        )?
        .into_iter()
        .map(|p| add_dimension(p, axis, h0))
        .collect::<Vec<_>>();
        let body = if hollow {
            ellipse_points_3d
        } else {
            base.clone()
        };
        (base, body)
    };

    let mut points = base_points.clone();
    if hn != h0 {
        let height = hn.try_sub(h0)?;
        // Every base and body point lies at `h0` along the axis, so shifting it by `i` sets that
        // component to `h0 + i` (at most `hn`): one checked add per layer, not per point.
        let push_layer = |points: &mut Vec<IVec3>, layer_points: &[IVec3], layer: i32| {
            points.extend(
                layer_points
                    .iter()
                    .map(|&p| add_dimension(drop_dimension(p, axis), axis, layer)),
            );
        };
        push_layer(&mut points, &base_points, hn);
        for i in 1..height {
            push_layer(&mut points, &body_points, h0.try_add(i)?);
        }
    }
    Ok(points)
}

/// Returns the points of an ellipsoid centered on `center` with diameters `diameters`, in gdpc's
/// order (including gdpc's duplicate points on the axes).
///
/// If `diameters[axis]` is even, `center[axis]` is the lower center point in that axis.
///
/// # Errors
///
/// Like gdpc (`ZeroDivisionError`), [`VectorToolsError::ZeroDiameter`] if a diameter is 0;
/// overflow if a point overflows.
pub fn ellipsoid(
    center: IVec3,
    diameters: IVec3,
    hollow: bool,
) -> Result<Vec<IVec3>, VectorToolsError> {
    let e = IVec3::ONE.try_sub(IVec3::new(
        diameters.x % 2,
        diameters.y % 2,
        diameters.z % 2,
    ))?;
    let radii = floor_half_3d(diameters).try_add(IVec3::ONE.try_sub(e)?)?;
    if !radii.cmpne(IVec3::ZERO).all() {
        return Err(VectorToolsError::ZeroDiameter);
    }
    let (c, ce) = (center, center.try_add(e)?);
    let octants = |local: IVec3| -> Result<[IVec3; 8], OverflowError> {
        // gdpc: `d = point - center` with `point = local + center`, so `d == local`.
        let (plus, minus) = (ce.try_add(local)?, c.try_sub(local)?);
        Ok([
            IVec3::new(plus.x, plus.y, plus.z),
            IVec3::new(minus.x, plus.y, plus.z),
            IVec3::new(plus.x, minus.y, plus.z),
            IVec3::new(minus.x, minus.y, plus.z),
            IVec3::new(plus.x, plus.y, minus.z),
            IVec3::new(minus.x, plus.y, minus.z),
            IVec3::new(plus.x, minus.y, minus.z),
            IVec3::new(minus.x, minus.y, minus.z),
        ])
    };
    let shape = radii.try_add(IVec3::splat(2))?;
    let square = |v: i32| f64::from(v) * f64::from(v);
    if shape.cmpgt(IVec3::ZERO).all() {
        return ellipsoid_positive(shape, radii, hollow, octants);
    }
    let mut solid = Grid::new(shape.to_array().map(|s| usize::try_from(s).unwrap_or(0)))?;
    let mut points = Vec::new();
    for local in loop_3d(IVec3::ZERO, shape) {
        let e_val = square(local.x) / square(radii.x)
            + square(local.y) / square(radii.y)
            + square(local.z) / square(radii.z);
        let in_line_with_center = local.cmpeq(IVec3::ZERO).bitmask().count_ones() >= 2;
        if e_val <= 1.0 && (!in_line_with_center || e_val < 1.0) {
            if hollow {
                solid.set(local.to_array().map(i64::from))?;
            } else {
                points.extend(octants(local)?);
            }
        }
    }
    if hollow {
        let is_solid = |p: IVec3| solid.is_set(p.to_array().map(i64::from));
        for local in loop_3d(IVec3::ZERO, shape.try_sub(IVec3::ONE)?) {
            let shell = is_solid(local)?
                && (!is_solid(local.try_add(X_3D)?)?
                    || !is_solid(local.try_add(Y_3D)?)?
                    || !is_solid(local.try_add(Z_3D)?)?);
            if shell {
                points.extend(octants(local)?);
            }
        }
    }
    Ok(points)
}

/// [`ellipsoid`]'s body when every component of `shape` is positive (every real diameter): the
/// same points in the same order, with the per-axis terms of the ellipse equation precomputed and
/// the solid grid indexed directly (every lookup is in bounds, so none of the general path's
/// index errors can occur).
fn ellipsoid_positive(
    shape: IVec3,
    radii: IVec3,
    hollow: bool,
    octants: impl Fn(IVec3) -> Result<[IVec3; 8], OverflowError>,
) -> Result<Vec<IVec3>, VectorToolsError> {
    let [size_x, size_y, size_z] = shape.to_array().map(|s| usize::try_from(s).unwrap_or(0));
    // The general path's grid: its size overflows exactly when this does.
    let volume = size_x.try_mul(size_y)?.try_mul(size_z)?;
    // `local^2 / radius^2` per axis: the same divisions, summed in the same order.
    let terms = |size: i32, radius: i32| -> Vec<f64> {
        let radius_squared = f64::from(radius) * f64::from(radius);
        (0..size)
            .map(|v| f64::from(v) * f64::from(v) / radius_squared)
            .collect()
    };
    let (terms_x, terms_y, terms_z) = (
        terms(shape.x, radii.x),
        terms(shape.y, radii.y),
        terms(shape.z, radii.z),
    );
    let mut solid = Vec::with_capacity(if hollow { volume } else { 0 });
    let mut points = Vec::new();
    for (x, &term_x) in (0..).zip(&terms_x) {
        for (y, &term_y) in (0..).zip(&terms_y) {
            for (z, &term_z) in (0..).zip(&terms_z) {
                let e_val = term_x + term_y + term_z;
                let local = IVec3::new(x, y, z);
                let in_line_with_center = local.cmpeq(IVec3::ZERO).bitmask().count_ones() >= 2;
                let inside = e_val <= 1.0 && (!in_line_with_center || e_val < 1.0);
                if hollow {
                    solid.push(inside);
                } else if inside {
                    points.extend(octants(local)?);
                }
            }
        }
    }
    if hollow {
        let plane = size_y.try_mul(size_z)?;
        for x in 0..shape.x.try_sub(1)? {
            let plane_start = usize::try_from(x)?.try_mul(plane)?;
            for y in 0..shape.y.try_sub(1)? {
                let row_start = plane_start.try_add(usize::try_from(y)?.try_mul(size_z)?)?;
                let row = |start: usize| solid.get(start..).unwrap_or_default();
                let (here, next_x, next_y) = (
                    row(row_start),
                    row(row_start.try_add(plane)?),
                    row(row_start.try_add(size_z)?),
                );
                let next_z = here.get(1..).unwrap_or_default();
                for ((((z, &solid_here), &solid_x), &solid_y), &solid_z) in
                    (0..shape.z.try_sub(1)?)
                        .zip(here)
                        .zip(next_x)
                        .zip(next_y)
                        .zip(next_z)
                {
                    if solid_here && (!solid_x || !solid_y || !solid_z) {
                        points.extend(octants(IVec3::new(x, y, z))?);
                    }
                }
            }
        }
    }
    Ok(points)
}

/// Returns the points of the largest ellipsoid that fits between `corner1` and `corner2`.
///
/// # Errors
///
/// See [`ellipsoid`].
pub fn fitting_ellipsoid(
    corner1: IVec3,
    corner2: IVec3,
    hollow: bool,
) -> Result<Vec<IVec3>, VectorToolsError> {
    let (center, size) = fitting_3d(corner1, corner2)?;
    ellipsoid(center, size, hollow)
}

/// Returns the points of a sphere centered on `center` with diameter `diameter`.
///
/// # Errors
///
/// See [`ellipsoid`].
pub fn sphere(center: IVec3, diameter: i32, hollow: bool) -> Result<Vec<IVec3>, VectorToolsError> {
    ellipsoid(center, IVec3::splat(diameter), hollow)
}

/// Returns the points of the largest sphere that fits between `corner1` and `corner2`.
///
/// # Errors
///
/// See [`ellipsoid`].
pub fn fitting_sphere(
    corner1: IVec3,
    corner2: IVec3,
    hollow: bool,
) -> Result<Vec<IVec3>, VectorToolsError> {
    let (center, size) = fitting_3d(corner1, corner2)?;
    sphere(center, size.min_element(), hollow)
}

/// Returns the neighbors of `point` within `bounding_rect` (cardinal, plus diagonal if
/// `diagonal`), `stride` steps away.
///
/// # Errors
///
/// Overflow if a neighbor overflows.
pub fn neighbors_2d(
    point: IVec2,
    bounding_rect: Rect,
    diagonal: bool,
    stride: i32,
) -> Result<Vec<IVec2>, OverflowError> {
    let vectors: &[IVec2] = if diagonal {
        &CARDINALS_AND_DIAGONALS_2D
    } else {
        &CARDINALS_2D
    };
    let mut neighbors = Vec::new();
    for &vector in vectors {
        let candidate = point.try_add(vector.try_mul(IVec2::splat(stride))?)?;
        if bounding_rect.contains(candidate) {
            neighbors.push(candidate);
        }
    }
    Ok(neighbors)
}

/// Returns the neighbors of `point` within `bounding_box` (the six directions, plus all
/// diagonals if `diagonal`), `stride` steps away.
///
/// # Errors
///
/// Overflow if a neighbor overflows.
pub fn neighbors_3d(
    point: IVec3,
    bounding_box: Box,
    diagonal: bool,
    stride: i32,
) -> Result<Vec<IVec3>, OverflowError> {
    let vectors: &[IVec3] = if diagonal {
        &DIRECTIONS_AND_ALL_DIAGONALS_3D
    } else {
        &DIRECTIONS_3D
    };
    let mut neighbors = Vec::new();
    for &vector in vectors {
        let candidate = point.try_add(vector.try_mul(IVec3::splat(stride))?)?;
        if bounding_box.contains(candidate) {
            neighbors.push(candidate);
        }
    }
    Ok(neighbors)
}

#[cfg(test)]
mod tests {
    use glam::IVec3;

    use super::{Loop3d, line_3d, python_range, step_towards};

    /// A thick line whose grid offset (`min - width`) lies below `i32::MIN` while every point of
    /// the line fits: only the points are converted back to `i32`, so this is not an overflow.
    #[test]
    fn wide_line_grid_offset_below_i32_min_is_not_an_overflow() {
        for axis in [IVec3::X, IVec3::Z] {
            let begin = axis * (i32::MIN + 2);
            let points = line_3d(begin, axis * (i32::MIN + 4), 3).unwrap();
            assert_eq!(points.iter().map(|p| p.min_element()).min(), Some(i32::MIN));
        }
    }

    /// The nested-range form `loop_3d` had before its odometer iterator.
    fn nested_loop_3d(begin: IVec3, end: IVec3) -> Vec<IVec3> {
        let ys = python_range(begin.y, end.y, step_towards(begin.y, end.y));
        let zs = python_range(begin.z, end.z, step_towards(begin.z, end.z));
        python_range(begin.x, end.x, step_towards(begin.x, end.x))
            .flat_map(move |x| {
                let zs = zs.clone();
                ys.clone()
                    .flat_map(move |y| zs.clone().map(move |z| IVec3::new(x, y, z)))
            })
            .collect()
    }

    #[test]
    fn loop_3d_matches_nested_ranges() {
        let near_max = i32::MAX - 2;
        let near_min = i32::MIN + 2;
        let cases = [
            (IVec3::ZERO, IVec3::new(3, 4, 5)),
            (IVec3::new(3, 4, 5), IVec3::ZERO),
            (IVec3::new(-2, 5, 1), IVec3::new(2, 1, 4)),
            (IVec3::new(1, 1, 1), IVec3::new(1, 5, 5)),
            (IVec3::new(1, 1, 1), IVec3::new(3, 3, 1)),
            (IVec3::splat(near_max), IVec3::splat(i32::MAX)),
            (IVec3::splat(near_min), IVec3::splat(i32::MIN)),
            (
                IVec3::new(near_max, 0, near_min),
                IVec3::new(i32::MAX, 2, i32::MIN),
            ),
        ];
        for (begin, end) in cases {
            let expected = nested_loop_3d(begin, end);
            let mut iterator = Loop3d::new(begin, end);
            let mut actual = Vec::new();
            loop {
                let left = expected.len().checked_sub(actual.len()).unwrap();
                assert_eq!(iterator.size_hint(), (left, Some(left)), "{begin} {end}");
                let Some(point) = iterator.next() else {
                    break;
                };
                actual.push(point);
            }
            assert_eq!(actual, expected, "{begin} {end}");
            assert_eq!(iterator.next(), None);
        }
    }
}
