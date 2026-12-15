//! Vector tools: direction constants, [`Rect`] and [`Box`], and point-generation functions
//! (port of `gdpc.vector_tools`).
//!
//! gdpc's `Vec2iLike`/`Vec3iLike` parameters become [`IVec2`]/[`IVec3`]; convert arrays with
//! `IVec3::from([x, y, z])`. Functions that gdpc documents as raising `ValueError` or
//! `IndexError` on invalid arguments panic here. Shapes that gdpc builds in a `set` are returned
//! sorted (by x, then y, then z).

use std::fmt;
use std::ops::{Index, Sub};

use glam::{BVec2, BVec3, IVec2, IVec3};
use ndarray::{ArrayBase, ArrayView2, ArrayView3, Data, DataMut, Ix2, Ix3, s};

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
// Integer helpers with Python semantics
// =================================================================================================

/// Python's `a // b` (floor division), which pyGLM's `//` also uses.
pub(crate) const fn floor_div(a: i32, b: i32) -> i32 {
    let quotient = a / b;
    if a % b != 0 && ((a < 0) != (b < 0)) {
        quotient - 1
    } else {
        quotient
    }
}

/// Python's `a % b` (the result has the sign of `b`).
pub(crate) const fn python_mod(a: i32, b: i32) -> i32 {
    let remainder = a % b;
    if remainder != 0 && ((remainder < 0) != (b < 0)) {
        remainder + b
    } else {
        remainder
    }
}

const fn floor_div_2d(vec: IVec2, divisor: i32) -> IVec2 {
    IVec2::new(floor_div(vec.x, divisor), floor_div(vec.y, divisor))
}

const fn floor_div_3d(vec: IVec3, divisor: i32) -> IVec3 {
    IVec3::new(
        floor_div(vec.x, divisor),
        floor_div(vec.y, divisor),
        floor_div(vec.z, divisor),
    )
}

/// Python's `range(start, stop, step)`.
fn python_range(first: i32, end: i32, step: i32) -> impl Iterator<Item = i32> + Clone {
    std::iter::successors(Some(first), move |value| value.checked_add(step)).take_while(
        move |value| {
            if step > 0 { *value < end } else { *value > end }
        },
    )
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
pub trait IntVector: Copy + Sub<Output = Self> + Index<usize, Output = i32> {
    /// Number of components.
    const DIMENSIONS: usize;

    /// The length, computed in `f32` like pyGLM.
    fn length(self) -> f32;

    /// The squared length, computed in `f32` and truncated like gdpc's `int(glm.length2(...))`.
    fn length2(self) -> i64;
}

impl IntVector for IVec2 {
    const DIMENSIONS: usize = 2;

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

/// Returns `vec` without its `dimension`-th component.
///
/// # Panics
///
/// Panics if `dimension > 2`.
#[must_use]
pub fn drop_dimension(vec: IVec3, dimension: usize) -> IVec2 {
    match dimension {
        0 => IVec2::new(vec.y, vec.z),
        1 => IVec2::new(vec.x, vec.z),
        2 => IVec2::new(vec.x, vec.y),
        _ => panic!("invalid dimension \"{dimension}\""),
    }
}

/// Inserts `value` into `vec` at `dimension` and returns the resulting 3D vector.
///
/// # Panics
///
/// Panics if `dimension > 2`.
#[must_use]
pub fn add_dimension(vec: IVec2, dimension: usize, value: i32) -> IVec3 {
    match dimension {
        0 => IVec3::new(value, vec.x, vec.y),
        1 => IVec3::new(vec.x, value, vec.y),
        2 => IVec3::new(vec.x, vec.y, value),
        _ => panic!("invalid dimension \"{dimension}\""),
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
pub const fn true_mod_2d(vec: IVec2, modulus: i32) -> IVec2 {
    IVec2::new(python_mod(vec.x, modulus), python_mod(vec.y, modulus))
}

/// Returns `vec` modulo `modulus` with Python's modulo semantics (the result has the sign of
/// `modulus`), unlike glam's `%`.
#[must_use]
pub const fn true_mod_3d(vec: IVec3, modulus: i32) -> IVec3 {
    IVec3::new(
        python_mod(vec.x, modulus),
        python_mod(vec.y, modulus),
        python_mod(vec.z, modulus),
    )
}

/// Returns the vector perpendicular to `vec` that points to its right and has the same length.
#[must_use]
pub const fn perpendicular(vec: IVec2) -> IVec2 {
    IVec2::new(vec.y, -vec.x)
}

/// Returns `vec`, rotated by `rotation` quarter turns.
///
/// # Panics
///
/// Panics if `rotation` is not in `0..=3`.
#[must_use]
pub fn rotate_2d(vec: IVec2, rotation: i32) -> IVec2 {
    match rotation {
        0 => vec,
        1 => IVec2::new(-vec.y, vec.x),
        2 => IVec2::new(-vec.x, -vec.y),
        3 => IVec2::new(vec.y, -vec.x),
        _ => panic!("rotation must be in {{0,1,2,3}}"),
    }
}

/// Returns `vec`, rotated in the XZ-plane by `rotation` quarter turns.
///
/// # Panics
///
/// Panics if `rotation` is not in `0..=3`.
#[must_use]
pub fn rotate_3d(vec: IVec3, rotation: i32) -> IVec3 {
    add_y(rotate_2d(drop_y(vec), rotation), vec.y)
}

/// Returns `vec`, rotated by `degrees`.
///
/// # Panics
///
/// Panics if `degrees` is not a multiple of 90.
#[must_use]
pub fn rotate_2d_deg(vec: IVec2, degrees: i32) -> IVec2 {
    assert!(
        degrees % 90 == 0,
        "only ±90°-rotations and their multiples are valid"
    );
    rotate_2d(vec, python_mod(floor_div(degrees, 90), 4))
}

/// Returns `vec`, rotated in the XZ-plane by `degrees`.
///
/// # Panics
///
/// Panics if `degrees` is not a multiple of 90.
#[must_use]
pub fn rotate_3d_deg(vec: IVec3, degrees: i32) -> IVec3 {
    add_y(rotate_2d_deg(drop_y(vec), degrees), vec.y)
}

/// Returns the rotation such that applying it after `flip` is equivalent to applying `flip`
/// after `rotation`.
#[must_use]
pub fn flip_rotation_2d(rotation: i32, flip: BVec2) -> i32 {
    let scale = flip_to_scale_2d(flip);
    python_mod(rotation * scale.x * scale.y + 4, 4)
}

/// Returns the rotation such that applying it after `flip` is equivalent to applying `flip`
/// after `rotation`.
#[must_use]
pub fn flip_rotation_3d(rotation: i32, flip: BVec3) -> i32 {
    flip_rotation_2d(rotation, BVec2::new(flip.x, flip.z))
}

/// Returns the effective size of a rect of size `size` rotated by `rotation`.
#[must_use]
pub const fn rotate_size_2d(size: IVec2, rotation: i32) -> IVec2 {
    if rotation == 1 || rotation == 3 {
        IVec2::new(size.y, size.x)
    } else {
        size
    }
}

/// Returns the effective size of a box of size `size` rotated in the XZ-plane by `rotation`.
#[must_use]
pub const fn rotate_size_3d(size: IVec3, rotation: i32) -> IVec3 {
    add_y(rotate_size_2d(drop_y(size), rotation), size.y)
}

/// Returns a vector with 1 where `flip` is false and -1 where it is true.
#[must_use]
pub fn flip_to_scale_2d(flip: BVec2) -> IVec2 {
    IVec2::ONE - 2 * IVec2::from(flip)
}

/// Returns a vector with 1 where `flip` is false and -1 where it is true.
#[must_use]
pub fn flip_to_scale_3d(flip: BVec3) -> IVec3 {
    IVec3::ONE - 2 * IVec3::from(flip)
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
    if vec.x.abs() > vec.y.abs() {
        IVec2::new(non_zero_sign(vec.x), 0)
    } else {
        IVec2::new(0, non_zero_sign(vec.y))
    }
}

/// Returns the rotation that rotates (0,-1) closest to `direction`.
#[must_use]
pub fn direction_to_rotation(direction: IVec2) -> i32 {
    let vec = to_axis_vector_2d(direction);
    if vec.y < 0 {
        0
    } else if vec.x > 0 {
        1
    } else if vec.y > 0 {
        2
    } else {
        3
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
pub fn distance<V: IntVector>(vec_a: V, vec_b: V) -> f32 {
    (vec_a - vec_b).length()
}

/// Returns the squared distance between `vec_a` and `vec_b`.
pub fn distance2<V: IntVector>(vec_a: V, vec_b: V) -> i64 {
    (vec_a - vec_b).length2()
}

/// Returns the L1 norm of `vec`.
pub fn l1_norm<V: IntVector>(vec: V) -> i64 {
    (0..V::DIMENSIONS).map(|i| i64::from(vec[i]).abs()).sum()
}

/// Returns the L1 distance between `vec_a` and `vec_b`.
pub fn l1_distance<V: IntVector>(vec_a: V, vec_b: V) -> i64 {
    l1_norm(vec_a - vec_b)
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
    let flat_sides: Vec<usize> = (0..V::DIMENSIONS)
        .filter(|&i| corner1[i] == corner2[i])
        .collect();
    let index_sum: usize = flat_sides.iter().sum();
    let dimensionality = i32::try_from(V::DIMENSIONS).unwrap_or(i32::MAX)
        - i32::try_from(index_sum).unwrap_or(i32::MAX);
    (dimensionality, flat_sides)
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
    pub fn points(&self) -> impl Iterator<Item = IVec2> + use<> {
        let (begin, end) = (self.begin(), self.end());
        (begin.x..end.x).flat_map(move |x| (begin.y..end.y).map(move |y| IVec2::new(x, y)))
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
    #[must_use]
    pub fn end(&self) -> IVec2 {
        self.offset + self.size
    }

    /// Sets `size` so that `end() == end`.
    pub fn set_end(&mut self, end: IVec2) {
        self.size = end - self.offset;
    }

    /// Equivalent to `offset + size - 1`.
    #[must_use]
    pub fn last(&self) -> IVec2 {
        self.offset + self.size - 1
    }

    /// Sets `size` so that `last() == last`.
    pub fn set_last(&mut self, last: IVec2) {
        self.size = last - self.offset + 1;
    }

    /// This rect's middle point, rounded down.
    #[must_use]
    pub fn middle(&self) -> IVec2 {
        self.offset + floor_div_2d(self.size, 2)
    }

    /// Equivalent to [`middle`](Self::middle).
    #[must_use]
    pub fn center(&self) -> IVec2 {
        self.middle()
    }

    /// This rect's surface area.
    #[must_use]
    pub fn area(&self) -> i64 {
        i64::from(self.size.x) * i64::from(self.size.y)
    }

    /// This rect's corner points.
    #[must_use]
    pub fn corners(&self) -> [IVec2; 4] {
        let a = IVec2::new(self.size.x - 1, 0);
        let b = IVec2::new(0, self.size.y - 1);
        [
            self.offset,
            self.offset + a,
            self.offset + b,
            self.offset + a + b,
        ]
    }

    /// Returns whether this rect contains `vec`.
    #[must_use]
    pub fn contains(&self, vec: IVec2) -> bool {
        let (begin, end) = (self.begin(), self.end());
        begin.x <= vec.x && vec.x < end.x && begin.y <= vec.y && vec.y < end.y
    }

    /// Returns whether this rect and `other` have any overlap.
    ///
    /// Like gdpc, this compares with `<=`, so rects that only touch also collide.
    #[must_use]
    pub fn collides(&self, other: &Self) -> bool {
        self.begin().x <= other.end().x
            && self.end().x >= other.begin().x
            && self.begin().y <= other.end().y
            && self.end().y >= other.begin().y
    }

    /// Returns the squared distance between this rect and `vec`.
    #[must_use]
    pub fn squared_distance_to_vec(&self, vec: IVec2) -> i64 {
        let dx = i64::from(
            (self.begin().x - vec.x)
                .max(0)
                .max(vec.x - (self.end().x - 1)),
        );
        let dy = i64::from(
            (self.begin().y - vec.y)
                .max(0)
                .max(vec.y - (self.end().y - 1)),
        );
        dx * dx + dy * dy
    }

    /// Returns the distance between this rect and `vec`.
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "matches gdpc's math.sqrt of an int"
    )]
    #[must_use]
    pub fn distance_to_vec(&self, vec: IVec2) -> f64 {
        (self.squared_distance_to_vec(vec) as f64).sqrt()
    }

    /// Returns a copy of this rect, translated by `translation`.
    #[must_use]
    pub fn translated(&self, translation: IVec2) -> Self {
        Self::new(self.offset + translation, self.size)
    }

    /// Morphologically dilates this rect by `dilation`.
    pub fn dilate(&mut self, dilation: i32) {
        self.offset -= dilation;
        self.size += dilation * 2;
    }

    /// Returns a copy of this rect, morphologically dilated by `dilation`.
    #[must_use]
    pub fn dilated(&self, dilation: i32) -> Self {
        Self::new(self.offset - dilation, self.size + dilation * 2)
    }

    /// Morphologically erodes this rect by `erosion`.
    pub fn erode(&mut self, erosion: i32) {
        self.dilate(-erosion);
    }

    /// Returns a copy of this rect, morphologically eroded by `erosion`.
    #[must_use]
    pub fn eroded(&self, erosion: i32) -> Self {
        self.dilated(-erosion)
    }

    /// Returns an offset such that `Rect::new(offset, size).middle() == self.middle()`.
    ///
    /// Like gdpc, this divides with truncation, while [`middle`](Self::middle) floors, so the
    /// two can disagree for negative sizes.
    #[must_use]
    pub fn centered_sub_rect_offset(&self, size: IVec2) -> IVec2 {
        self.offset + (self.size - size) / 2
    }

    /// Returns a rect of size `size` with the same middle as this rect.
    #[must_use]
    pub fn centered_sub_rect(&self, size: IVec2) -> Self {
        Self::new(self.centered_sub_rect_offset(size), size)
    }

    /// Returns the rect between `corner_a` and `corner_b` (inclusive), which may be any opposing
    /// corners.
    #[must_use]
    pub fn between(corner_a: IVec2, corner_b: IVec2) -> Self {
        let (first, last) = ordered_corners_2d(corner_a, corner_b);
        Self::new(first, last - first + 1)
    }

    /// Returns the smallest rect containing all `points`, or `None` if there are none.
    pub fn bounding(points: impl IntoIterator<Item = IVec2>) -> Option<Self> {
        let mut points = points.into_iter();
        let first = points.next()?;
        let (min, max) = points.fold((first, first), |(min, max), p| (min.min(p), max.max(p)));
        Some(Self::new(min, max - min + 1))
    }

    /// Returns the corresponding box.
    #[must_use]
    pub const fn to_box(&self, offset_y: i32, size_y: i32) -> Box {
        Box::new(add_y(self.offset, offset_y), add_y(self.size, size_y))
    }

    /// Iterates over this rect's outline points.
    pub fn outline(&self) -> impl Iterator<Item = IVec2> + use<> {
        let first = self.begin();
        let last = self.end() - 1;
        loop_2d(first, IVec2::new(last.x - 1, first.y) + 1)
            .chain(loop_2d(
                IVec2::new(last.x, first.y),
                IVec2::new(last.x, last.y - 1) + 1,
            ))
            .chain(loop_2d(last, IVec2::new(first.x + 1, last.y) - 1))
            .chain(loop_2d(
                IVec2::new(first.x, last.y),
                IVec2::new(first.x, first.y + 1) - 1,
            ))
    }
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
    pub fn points(&self) -> impl Iterator<Item = IVec3> + use<> {
        let (begin, end) = (self.begin(), self.end());
        (begin.x..end.x).flat_map(move |x| {
            (begin.y..end.y).flat_map(move |y| (begin.z..end.z).map(move |z| IVec3::new(x, y, z)))
        })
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
    #[must_use]
    pub fn end(&self) -> IVec3 {
        self.offset + self.size
    }

    /// Sets `size` so that `end() == end`.
    pub fn set_end(&mut self, end: IVec3) {
        self.size = end - self.offset;
    }

    /// Equivalent to `offset + size - 1`.
    #[must_use]
    pub fn last(&self) -> IVec3 {
        self.offset + self.size - 1
    }

    /// Sets `size` so that `last() == last`.
    pub fn set_last(&mut self, last: IVec3) {
        self.size = last - self.offset + 1;
    }

    /// This box's middle point, rounded down.
    #[must_use]
    pub fn middle(&self) -> IVec3 {
        self.offset + floor_div_3d(self.size, 2)
    }

    /// Equivalent to [`middle`](Self::middle).
    #[must_use]
    pub fn center(&self) -> IVec3 {
        self.middle()
    }

    /// This box's volume.
    #[must_use]
    pub fn volume(&self) -> i64 {
        i64::from(self.size.x) * i64::from(self.size.y) * i64::from(self.size.z)
    }

    /// This box's corner points.
    #[must_use]
    pub fn corners(&self) -> [IVec3; 8] {
        let a = IVec3::new(self.size.x - 1, 0, 0);
        let b = IVec3::new(0, self.size.y - 1, 0);
        let c = IVec3::new(0, 0, self.size.z - 1);
        let o = self.offset;
        [
            o,
            o + a,
            o + b,
            o + c,
            o + a + b,
            o + a + c,
            o + b + c,
            o + a + b + c,
        ]
    }

    /// Returns whether this box contains `vec`.
    #[must_use]
    pub fn contains(&self, vec: IVec3) -> bool {
        let (begin, end) = (self.begin(), self.end());
        begin.x <= vec.x
            && vec.x < end.x
            && begin.y <= vec.y
            && vec.y < end.y
            && begin.z <= vec.z
            && vec.z < end.z
    }

    /// Returns whether this box and `other` have any overlap.
    ///
    /// Like gdpc, this compares with `<=`, so boxes that only touch also collide.
    #[must_use]
    pub fn collides(&self, other: &Self) -> bool {
        let (begin, end) = (self.begin(), self.end());
        let (other_begin, other_end) = (other.begin(), other.end());
        begin.x <= other_end.x
            && end.x >= other_begin.x
            && begin.y <= other_end.y
            && end.y >= other_begin.y
            && begin.z <= other_end.z
            && end.z >= other_begin.z
    }

    /// Returns the squared distance between this box and `vec`.
    #[must_use]
    pub fn squared_distance_to_vec(&self, vec: IVec3) -> i64 {
        let (begin, last) = (self.begin(), self.end() - 1);
        let dx = i64::from((begin.x - vec.x).max(0).max(vec.x - last.x));
        let dy = i64::from((begin.y - vec.y).max(0).max(vec.y - last.y));
        let dz = i64::from((begin.z - vec.z).max(0).max(vec.z - last.z));
        dx * dx + dy * dy + dz * dz
    }

    /// Returns the distance between this box and `vec`.
    #[expect(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "matches gdpc's math.sqrt of an int"
    )]
    #[must_use]
    pub fn distance_to_vec(&self, vec: IVec3) -> f64 {
        (self.squared_distance_to_vec(vec) as f64).sqrt()
    }

    /// Returns a copy of this box, translated by `translation`.
    #[must_use]
    pub fn translated(&self, translation: IVec3) -> Self {
        Self::new(self.offset + translation, self.size)
    }

    /// Morphologically dilates this box by `dilation`.
    pub fn dilate(&mut self, dilation: i32) {
        self.offset -= dilation;
        self.size += dilation * 2;
    }

    /// Returns a copy of this box, morphologically dilated by `dilation`.
    #[must_use]
    pub fn dilated(&self, dilation: i32) -> Self {
        Self::new(self.offset - dilation, self.size + dilation * 2)
    }

    /// Morphologically erodes this box by `erosion`.
    pub fn erode(&mut self, erosion: i32) {
        self.dilate(-erosion);
    }

    /// Returns a copy of this box, morphologically eroded by `erosion`.
    #[must_use]
    pub fn eroded(&self, erosion: i32) -> Self {
        self.dilated(-erosion)
    }

    /// Returns an offset such that `Box::new(offset, size).middle() == self.middle()`.
    ///
    /// Like gdpc, this divides with truncation, while [`middle`](Self::middle) floors.
    #[must_use]
    pub fn centered_sub_box_offset(&self, size: IVec3) -> IVec3 {
        self.offset + (self.size - size) / 2
    }

    /// Returns a box of size `size` with the same middle as this box.
    #[must_use]
    pub fn centered_sub_box(&self, size: IVec3) -> Self {
        Self::new(self.centered_sub_box_offset(size), size)
    }

    /// Returns the box between `corner_a` and `corner_b` (inclusive), which may be any opposing
    /// corners.
    #[must_use]
    pub fn between(corner_a: IVec3, corner_b: IVec3) -> Self {
        let (first, last) = ordered_corners_3d(corner_a, corner_b);
        Self::new(first, last - first + 1)
    }

    /// Returns the smallest box containing all `points`, or `None` if there are none.
    pub fn bounding(points: impl IntoIterator<Item = IVec3>) -> Option<Self> {
        let mut points = points.into_iter();
        let first = points.next()?;
        let (min, max) = points.fold((first, first), |(min, max), p| (min.min(p), max.max(p)));
        Some(Self::new(min, max - min + 1))
    }

    /// Returns this box's XZ-plane as a rect.
    #[must_use]
    pub const fn to_rect(&self) -> Rect {
        Rect::new(drop_y(self.offset), drop_y(self.size))
    }

    /// Iterates over all points on this box's surface.
    ///
    /// Like gdpc, a box with `size.y == 1` yields its single layer twice.
    pub fn shell(&self) -> impl Iterator<Item = IVec3> + use<> {
        let first = self.begin();
        let last = self.end() - 1;
        let bottom = loop_3d(first, IVec3::new(last.x, first.y, last.z) + 1);
        let top = loop_3d(IVec3::new(first.x, last.y, first.z), last + 1);
        let sides = (self.size.y >= 3).then(|| {
            loop_3d(
                IVec3::new(first.x, first.y + 1, first.z),
                IVec3::new(last.x - 1, last.y - 1, first.z) + 1,
            )
            .chain(loop_3d(
                IVec3::new(last.x, first.y + 1, first.z),
                IVec3::new(last.x, last.y - 1, last.z - 1) + 1,
            ))
            .chain(loop_3d(
                IVec3::new(last.x, first.y + 1, last.z),
                IVec3::new(first.x + 1, last.y + 1, last.z) - 1,
            ))
            .chain(loop_3d(
                IVec3::new(first.x, first.y + 1, last.z),
                IVec3::new(first.x, last.y + 1, first.z + 1) - 1,
            ))
        });
        bottom.chain(top).chain(sides.into_iter().flatten())
    }

    /// Iterates over all points on this box's edges.
    ///
    /// Like gdpc, a box with `size.y == 1` yields its single layer's edges twice.
    pub fn wireframe(&self) -> impl Iterator<Item = IVec3> + use<> {
        let first = self.begin();
        let last = self.end() - 1;
        let face = move |y: i32| {
            loop_3d(
                IVec3::new(first.x, y, first.z),
                IVec3::new(last.x - 1, y, first.z) + 1,
            )
            .chain(loop_3d(
                IVec3::new(last.x, y, first.z),
                IVec3::new(last.x, y, last.z - 1) + 1,
            ))
            .chain(loop_3d(
                IVec3::new(last.x, y, last.z),
                IVec3::new(first.x + 1, y, last.z) - 1,
            ))
            .chain(loop_3d(
                IVec3::new(first.x, y, last.z),
                IVec3::new(first.x, y, first.z + 1) - 1,
            ))
        };
        let pillar = move |x: i32, z: i32| {
            loop_3d(
                IVec3::new(x, first.y + 1, z),
                IVec3::new(x, last.y - 1, z) + 1,
            )
        };
        let sides = (self.size.y >= 3).then(|| {
            pillar(first.x, first.z)
                .chain(pillar(last.x, first.z))
                .chain(pillar(last.x, last.z))
                .chain(pillar(first.x, last.z))
        });
        face(first.y)
            .chain(face(last.y))
            .chain(sides.into_iter().flatten())
    }
}

/// Resolves a Python slice `[begin:end]` against a length.
fn python_slice(begin: i32, end: i32, len: usize) -> (usize, usize) {
    let resolve = |index: i32| -> usize {
        let len_i64 = i64::try_from(len).unwrap_or(i64::MAX);
        let index = i64::from(index);
        let resolved = if index < 0 {
            (index + len_i64).max(0)
        } else {
            index.min(len_i64)
        };
        usize::try_from(resolved).unwrap_or(0)
    };
    let (start, stop) = (resolve(begin), resolve(end));
    (start, stop.max(start))
}

/// Returns the slice of `array` defined by `rect`, with numpy's slice semantics (negative indices
/// count from the end; out-of-range bounds are clamped).
pub fn rect_slice<A, S: Data<Elem = A>>(
    array: &ArrayBase<S, Ix2>,
    rect: Rect,
) -> ArrayView2<'_, A> {
    let (x0, x1) = python_slice(rect.begin().x, rect.end().x, array.dim().0);
    let (y0, y1) = python_slice(rect.begin().y, rect.end().y, array.dim().1);
    array.slice(s![x0..x1, y0..y1])
}

/// Sets the slice of `array` defined by `rect` (see [`rect_slice`]) to `value`.
pub fn set_rect_slice<A: Clone, S: DataMut<Elem = A>>(
    array: &mut ArrayBase<S, Ix2>,
    rect: Rect,
    value: A,
) {
    let (x0, x1) = python_slice(rect.begin().x, rect.end().x, array.dim().0);
    let (y0, y1) = python_slice(rect.begin().y, rect.end().y, array.dim().1);
    array.slice_mut(s![x0..x1, y0..y1]).fill(value);
}

/// Returns the slice of `array` defined by `box_`, with numpy's slice semantics.
pub fn box_slice<A, S: Data<Elem = A>>(array: &ArrayBase<S, Ix3>, box_: Box) -> ArrayView3<'_, A> {
    let (x0, x1) = python_slice(box_.begin().x, box_.end().x, array.dim().0);
    let (y0, y1) = python_slice(box_.begin().y, box_.end().y, array.dim().1);
    let (z0, z1) = python_slice(box_.begin().z, box_.end().z, array.dim().2);
    array.slice(s![x0..x1, y0..y1, z0..z1])
}

/// Sets the slice of `array` defined by `box_` (see [`box_slice`]) to `value`.
pub fn set_box_slice<A: Clone, S: DataMut<Elem = A>>(
    array: &mut ArrayBase<S, Ix3>,
    box_: Box,
    value: A,
) {
    let (x0, x1) = python_slice(box_.begin().x, box_.end().x, array.dim().0);
    let (y0, y1) = python_slice(box_.begin().y, box_.end().y, array.dim().1);
    let (z0, z1) = python_slice(box_.begin().z, box_.end().z, array.dim().2);
    array.slice_mut(s![x0..x1, y0..y1, z0..z1]).fill(value);
}

// =================================================================================================
// Point generation
// =================================================================================================

/// Iterates over all points between `begin` and `end` (end-exclusive), stepping towards `end` in
/// each axis. gdpc's one-argument form is `loop_2d(IVec2::ZERO, end)`.
pub fn loop_2d(begin: IVec2, end: IVec2) -> impl Iterator<Item = IVec2> + use<> {
    let ys = python_range(begin.y, end.y, non_zero_sign(end.y - begin.y));
    python_range(begin.x, end.x, non_zero_sign(end.x - begin.x))
        .flat_map(move |x| ys.clone().map(move |y| IVec2::new(x, y)))
}

/// Iterates over all points between `begin` and `end` (end-exclusive), stepping towards `end` in
/// each axis. gdpc's one-argument form is `loop_3d(IVec3::ZERO, end)`.
pub fn loop_3d(begin: IVec3, end: IVec3) -> impl Iterator<Item = IVec3> + use<> {
    let ys = python_range(begin.y, end.y, non_zero_sign(end.y - begin.y));
    let zs = python_range(begin.z, end.z, non_zero_sign(end.z - begin.z));
    python_range(begin.x, end.x, non_zero_sign(end.x - begin.x)).flat_map(move |x| {
        let zs = zs.clone();
        ys.clone()
            .flat_map(move |y| zs.clone().map(move |z| IVec3::new(x, y, z)))
    })
}

/// Iterates over all points in the rect between `corner1` and `corner2` (inclusive).
pub fn cuboid_2d(corner1: IVec2, corner2: IVec2) -> impl Iterator<Item = IVec2> + use<> {
    Rect::between(corner1, corner2).points()
}

/// Iterates over all points in the box between `corner1` and `corner2` (inclusive).
pub fn cuboid_3d(corner1: IVec3, corner2: IVec3) -> impl Iterator<Item = IVec3> + use<> {
    Box::between(corner1, corner2).points()
}

/// A dense n-dimensional grid of cells, indexed like a C-ordered numpy array.
struct Grid {
    dims: Vec<usize>,
    cells: Vec<u8>,
}

impl Grid {
    fn new(dims: Vec<usize>) -> Self {
        let len = dims.iter().product();
        Self {
            dims,
            cells: vec![0; len],
        }
    }

    /// Flat index of `coords`, with numpy's indexing rules: negative indices count from the end.
    ///
    /// Panics (gdpc: `IndexError`) if a coordinate is out of bounds.
    fn numpy_index(&self, coords: &[i64]) -> usize {
        coords
            .iter()
            .zip(&self.dims)
            .fold(0, |flat, (&coord, &dim)| {
                let dim_i64 = i64::try_from(dim).unwrap_or(i64::MAX);
                let wrapped = if coord < 0 { coord + dim_i64 } else { coord };
                assert!(
                    (0..dim_i64).contains(&wrapped),
                    "index {coord} is out of bounds for axis with size {dim}"
                );
                flat * dim + usize::try_from(wrapped).unwrap_or(0)
            })
    }

    fn unravel(&self, mut flat: usize) -> Vec<i64> {
        let mut coords = vec![0; self.dims.len()];
        for (coord, &dim) in coords.iter_mut().zip(&self.dims).rev() {
            *coord = i64::try_from(flat % dim).unwrap_or(0);
            flat /= dim;
        }
        coords
    }

    /// Flat indices of the axis-aligned neighbors of `flat` (connectivity 1).
    fn neighbors(&self, flat: usize) -> impl Iterator<Item = usize> + '_ {
        let coords = self.unravel(flat);
        let mut stride = 1;
        let strides: Vec<usize> = self
            .dims
            .iter()
            .rev()
            .map(|&dim| {
                let current = stride;
                stride *= dim;
                current
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        (0..self.dims.len()).flat_map(move |axis| {
            let coord = coords[axis];
            let dim = i64::try_from(self.dims[axis]).unwrap_or(i64::MAX);
            let stride = strides[axis];
            let below = (coord > 0).then(|| flat - stride);
            let above = (coord + 1 < dim).then(|| flat + stride);
            below.into_iter().chain(above)
        })
    }

    /// numpy's `argwhere`: coordinates of the nonzero cells, in C order.
    fn argwhere(&self) -> impl Iterator<Item = Vec<i64>> + '_ {
        self.cells
            .iter()
            .enumerate()
            .filter(|&(_, &cell)| cell != 0)
            .map(|(flat, _)| self.unravel(flat))
    }

    /// skimage's `flood_fill(grid, seed, 1, connectivity=1)`.
    fn flood_fill(&mut self, seed: usize) {
        let target = self.cells[seed];
        let mut stack = vec![seed];
        let mut visited = vec![false; self.cells.len()];
        visited[seed] = true;
        while let Some(flat) = stack.pop() {
            self.cells[flat] = 1;
            let next: Vec<usize> = self
                .neighbors(flat)
                .filter(|&n| !visited[n] && self.cells[n] == target)
                .collect();
            for n in next {
                visited[n] = true;
                stack.push(n);
            }
        }
    }

    /// scipy's `binary_dilation(grid, iterations=iterations)` with the default cross structure.
    fn binary_dilate(&mut self, iterations: usize) {
        for _ in 0..iterations {
            let dilated: Vec<u8> = (0..self.cells.len())
                .map(|flat| {
                    u8::from(
                        self.cells[flat] != 0 || self.neighbors(flat).any(|n| self.cells[n] != 0),
                    )
                })
                .collect();
            self.cells = dilated;
        }
    }
}

fn dims_of(size: &[i32]) -> Vec<usize> {
    size.iter()
        .map(|&s| usize::try_from(s).unwrap_or(0))
        .collect()
}

/// The shared body of [`filled_2d`] and [`filled_3d`].
fn filled_points(
    points: &[Vec<i64>],
    seed: &[i64],
    offset: &[i32],
    size: &[i32],
    include_input_points: bool,
) -> Vec<Vec<i64>> {
    let mut point_map = Grid::new(dims_of(size));
    let local = |p: &[i64]| -> Vec<i64> {
        p.iter()
            .zip(offset)
            .map(|(&c, &o)| c - i64::from(o))
            .collect()
    };
    for point in points {
        let index = point_map.numpy_index(&local(point));
        point_map.cells[index] = 1;
    }
    let mut filled = Grid {
        dims: point_map.dims.clone(),
        cells: point_map.cells.clone(),
    };
    let seed_index = filled.numpy_index(&local(seed));
    filled.flood_fill(seed_index);
    if !include_input_points {
        for (cell, &point) in filled.cells.iter_mut().zip(&point_map.cells) {
            *cell -= point;
        }
    }
    filled
        .argwhere()
        .map(|coords| {
            coords
                .iter()
                .zip(offset)
                .map(|(&c, &o)| c + i64::from(o))
                .collect()
        })
        .collect()
}

fn to_ivec2(coords: &[i64]) -> IVec2 {
    IVec2::new(
        i32::try_from(coords[0]).unwrap_or_default(),
        i32::try_from(coords[1]).unwrap_or_default(),
    )
}

fn to_ivec3(coords: &[i64]) -> IVec3 {
    IVec3::new(
        i32::try_from(coords[0]).unwrap_or_default(),
        i32::try_from(coords[1]).unwrap_or_default(),
        i32::try_from(coords[2]).unwrap_or_default(),
    )
}

/// Fills the shape outlined by `points`, starting at `seed_point`, and returns the resulting
/// points in x-major order.
///
/// `bounding_rect` should contain all `points`; if `None`, it is calculated. Like gdpc, the fill
/// is 4-connected, and if `seed_point` is itself on the outline, only the outline is returned.
///
/// # Panics
///
/// Panics (gdpc: `IndexError`) if `points` is empty, or a point or `seed_point` lies outside
/// `bounding_rect` (by more than one rect size on the negative side: numpy wraps negative
/// indices around, and so does this port).
#[must_use]
pub fn filled_2d(
    points: &[IVec2],
    seed_point: IVec2,
    bounding_rect: Option<Rect>,
    include_input_points: bool,
) -> Vec<IVec2> {
    let rect = bounding_rect
        .or_else(|| Rect::bounding(points.iter().copied()))
        .expect("cannot fill an empty point set");
    let points: Vec<Vec<i64>> = points
        .iter()
        .map(|p| vec![i64::from(p.x), i64::from(p.y)])
        .collect();
    let seed = [i64::from(seed_point.x), i64::from(seed_point.y)];
    filled_points(
        &points,
        &seed,
        &rect.offset.to_array(),
        &rect.size.to_array(),
        include_input_points,
    )
    .iter()
    .map(|coords| to_ivec2(coords))
    .collect()
}

/// Fills the shape outlined by `points`, starting at `seed_point`, and returns the resulting
/// points in x-major order. See [`filled_2d`].
///
/// # Panics
///
/// Panics (gdpc: `IndexError`) if `points` is empty, or a point or `seed_point` lies outside
/// `bounding_box` (see [`filled_2d`] for numpy's negative wrapping).
#[must_use]
pub fn filled_3d(
    points: &[IVec3],
    seed_point: IVec3,
    bounding_box: Option<Box>,
    include_input_points: bool,
) -> Vec<IVec3> {
    let box_ = bounding_box
        .or_else(|| Box::bounding(points.iter().copied()))
        .expect("cannot fill an empty point set");
    let points: Vec<Vec<i64>> = points
        .iter()
        .map(|p| vec![i64::from(p.x), i64::from(p.y), i64::from(p.z)])
        .collect();
    let seed = [
        i64::from(seed_point.x),
        i64::from(seed_point.y),
        i64::from(seed_point.z),
    ];
    filled_points(
        &points,
        &seed,
        &box_.offset.to_array(),
        &box_.size.to_array(),
        include_input_points,
    )
    .iter()
    .map(|coords| to_ivec3(coords))
    .collect()
}

/// gdpc's `_lineArray`: points on the line from `begin` to `end`, optionally thickened.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "mirrors numpy's float interpolation and rint"
)]
fn line_points(begin: &[i32], end: &[i32], width: i32) -> Vec<Vec<i64>> {
    let delta: Vec<i64> = begin
        .iter()
        .zip(end)
        .map(|(&b, &e)| i64::from(e) - i64::from(b))
        .collect();
    let max_delta = delta.iter().map(|d| d.abs()).max().unwrap_or(0);
    if max_delta == 0 {
        return Vec::new();
    }
    let points: Vec<Vec<i64>> = (0..=max_delta)
        .map(|step| {
            delta
                .iter()
                .zip(begin)
                .map(|(&d, &b)| {
                    ((d * step) as f64 / max_delta as f64 + f64::from(b)).round_ties_even() as i64
                })
                .collect()
        })
        .collect();
    if width <= 1 {
        return points;
    }
    let min_point: Vec<i64> = begin
        .iter()
        .zip(end)
        .map(|(&b, &e)| i64::from(b.min(e)))
        .collect();
    let width = i64::from(width);
    let array_width = usize::try_from(max_delta + width * 2).unwrap_or(0);
    let mut grid = Grid::new(vec![array_width; begin.len()]);
    for point in &points {
        let local: Vec<i64> = point
            .iter()
            .zip(&min_point)
            .map(|(&p, &m)| p - m + width)
            .collect();
        let index = grid.numpy_index(&local);
        grid.cells[index] = 1;
    }
    grid.binary_dilate(usize::try_from(width - 1).unwrap_or(0));
    grid.argwhere()
        .map(|coords| {
            coords
                .iter()
                .zip(&min_point)
                .map(|(&c, &m)| c + m - width)
                .collect()
        })
        .collect()
}

/// Returns the points on the line between `begin` and `end` (inclusive).
///
/// Like gdpc, the line between two equal points is empty, coordinates are rounded half to even,
/// and a `width > 1` line is returned in x-major order instead of line order.
#[must_use]
pub fn line_2d(begin: IVec2, end: IVec2, width: i32) -> Vec<IVec2> {
    line_points(&begin.to_array(), &end.to_array(), width)
        .iter()
        .map(|p| to_ivec2(p))
        .collect()
}

/// Returns the points on the line between `begin` and `end` (inclusive). See [`line_2d`].
#[must_use]
pub fn line_3d(begin: IVec3, end: IVec3, width: i32) -> Vec<IVec3> {
    line_points(&begin.to_array(), &end.to_array(), width)
        .iter()
        .map(|p| to_ivec3(p))
        .collect()
}

/// Returns all points on the lines that connect `points` (and the last to the first if `closed`).
#[must_use]
pub fn line_sequence_2d(points: &[IVec2], closed: bool) -> Vec<IVec2> {
    let closing = points.last().zip(points.first()).filter(|_| closed);
    closing
        .into_iter()
        .chain(points.windows(2).map(|pair| (&pair[0], &pair[1])))
        .flat_map(|(&a, &b)| line_2d(a, b, 1))
        .collect()
}

/// Returns all points on the lines that connect `points` (and the last to the first if `closed`).
#[must_use]
pub fn line_sequence_3d(points: &[IVec3], closed: bool) -> Vec<IVec3> {
    let closing = points.last().zip(points.first()).filter(|_| closed);
    closing
        .into_iter()
        .chain(points.windows(2).map(|pair| (&pair[0], &pair[1])))
        .flat_map(|(&a, &b)| line_3d(a, b, 1))
        .collect()
}

/// Returns the points of the specified circle, sorted.
///
/// If `diameter` is even, `center` is the bottom-left center point.
///
/// # Panics
///
/// Like gdpc (`IndexError`), panics for a filled circle of diameter 1 or 2.
#[must_use]
pub fn circle(center: IVec2, diameter: i32, filled: bool) -> Vec<IVec2> {
    if diameter == 0 {
        return Vec::new();
    }
    let e = 1 - python_mod(diameter, 2);
    let mut points = Vec::new();
    let mut eight_points = |x: i32, y: i32| {
        points.extend([
            center + IVec2::new(e + x, e + y),
            center + IVec2::new(-x, e + y),
            center + IVec2::new(e + x, -y),
            center + IVec2::new(-x, -y),
            center + IVec2::new(e + y, e + x),
            center + IVec2::new(-y, e + x),
            center + IVec2::new(e + y, -x),
            center + IVec2::new(-y, -x),
        ]);
    };
    let radius = floor_div(diameter - 1, 2);
    let (mut x, mut y) = (0, radius);
    let mut d = 3 - 2 * radius;
    eight_points(x, y);
    while y >= x {
        x += 1;
        if d > 0 {
            y -= 1;
            d += 4 * (x - y) + 10;
        } else {
            d += 4 * x + 6;
        }
        eight_points(x, y);
    }
    let points = sorted_2d(points);
    if filled {
        return filled_2d(
            &points,
            center,
            Some(Rect::new(center - radius, IVec2::splat(diameter))),
            true,
        );
    }
    points
}

/// Returns the points of the largest circle that fits between `corner1` and `corner2`, sorted.
///
/// # Panics
///
/// See [`circle`].
#[must_use]
pub fn fitting_circle(corner1: IVec2, corner2: IVec2, filled: bool) -> Vec<IVec2> {
    let (corner1, corner2) = ordered_corners_2d(corner1, corner2);
    let diameter = (corner2 - corner1).min_element() + 1;
    circle(floor_div_2d(corner1 + corner2, 2), diameter, filled)
}

/// Returns the points of the specified ellipse, sorted.
///
/// If `diameters[axis]` is even, `center[axis]` is the lower center point in that axis.
///
/// # Panics
///
/// See [`circle`], which this uses when both diameters are equal.
#[expect(
    clippy::cast_precision_loss,
    clippy::as_conversions,
    reason = "mirrors gdpc's float decision parameters"
)]
#[must_use]
pub fn ellipse(center: IVec2, diameters: IVec2, filled: bool) -> Vec<IVec2> {
    if diameters.x == 0 || diameters.y == 0 {
        return Vec::new();
    }
    if diameters.x == diameters.y {
        return circle(center, diameters.x, filled);
    }
    let e = IVec2::ONE - diameters % 2;
    let mut points = Vec::new();
    let mut four_points = |x: i32, y: i32| {
        points.extend([
            center + IVec2::new(e.x + x, e.y + y),
            center + IVec2::new(-x, e.y + y),
            center + IVec2::new(e.x + x, -y),
            center + IVec2::new(-x, -y),
        ]);
        if filled {
            points.extend(line_2d(
                center + IVec2::new(-x, e.y + y),
                center + IVec2::new(e.x + x, e.y + y),
                1,
            ));
            points.extend(line_2d(
                center + IVec2::new(-x, -y),
                center + IVec2::new(e.x + x, -y),
                1,
            ));
        }
    };
    let radii = floor_div_2d(diameters - 1, 2);
    let (rx, ry) = (i64::from(radii.x), i64::from(radii.y));
    let (mut x, mut y) = (0_i64, ry);
    let mut d1 = 0.25f64.mul_add((rx * rx) as f64, (ry * ry - rx * rx * ry) as f64);
    let mut dx = 2 * ry * ry * x;
    let mut dy = 2 * rx * rx * y;
    let as_i32 = |v: i64| i32::try_from(v).unwrap_or_default();
    while dx < dy {
        four_points(as_i32(x), as_i32(y));
        x += 1;
        dx += 2 * ry * ry;
        if d1 < 0.0 {
            d1 += (dx + ry * ry) as f64;
        } else {
            y -= 1;
            dy -= 2 * rx * rx;
            d1 += (dx - dy + ry * ry) as f64;
        }
    }
    let (xf, yf) = (x as f64, y as f64);
    let mut d2 = ((rx * rx) as f64).mul_add(
        (yf - 1.0) * (yf - 1.0),
        (ry * ry) as f64 * ((xf + 0.5) * (xf + 0.5)),
    ) - (rx * rx * ry * ry) as f64;
    while y >= 0 {
        four_points(as_i32(x), as_i32(y));
        y -= 1;
        dy -= 2 * rx * rx;
        if d2 > 0.0 {
            d2 += (rx * rx - dy) as f64;
        } else {
            x += 1;
            dx += 2 * ry * ry;
            d2 += (dx - dy + rx * rx) as f64;
        }
    }
    sorted_2d(points)
}

/// Returns the points of the largest ellipse that fits between `corner1` and `corner2`, sorted.
///
/// # Panics
///
/// See [`ellipse`].
#[must_use]
pub fn fitting_ellipse(corner1: IVec2, corner2: IVec2, filled: bool) -> Vec<IVec2> {
    let (corner1, corner2) = ordered_corners_2d(corner1, corner2);
    ellipse(
        floor_div_2d(corner1 + corner2, 2),
        corner2 - corner1 + 1,
        filled,
    )
}

/// Returns the points of the specified cylinder along `axis`.
///
/// If a diameter is even, `base_center` is the lower center point in that axis. `tube` has
/// precedence over `hollow`. gdpc's `diameters: int` form is `IVec2::splat(diameter)`.
///
/// # Panics
///
/// Panics if `axis > 2`.
#[must_use]
pub fn cylinder(
    base_center: IVec3,
    diameters: IVec2,
    length: i32,
    axis: usize,
    tube: bool,
    hollow: bool,
) -> Vec<IVec3> {
    if diameters.x == 0 || diameters.y == 0 || length == 0 {
        return Vec::new();
    }
    let corner1 = base_center - add_dimension((diameters - 1) / 2, axis, 0);
    let corner2 = corner1 + add_dimension(diameters - 1, axis, length - 1);
    fitting_cylinder(corner1, corner2, axis, tube, hollow)
}

/// Returns the points of the largest cylinder along `axis` that fits between `corner1` and
/// `corner2`. `tube` has precedence over `hollow`.
///
/// Inherits [`get_dimensionality`]'s preserved bug: some flat volumes are misclassified.
///
/// # Panics
///
/// Panics if `axis > 2`.
#[must_use]
pub fn fitting_cylinder(
    corner1: IVec3,
    corner2: IVec3,
    axis: usize,
    tube: bool,
    hollow: bool,
) -> Vec<IVec3> {
    let (corner1, corner2) = ordered_corners_3d(corner1, corner2);
    let (dimensionality, flat_sides) = get_dimensionality(corner1, corner2);
    if dimensionality == 0 {
        return vec![corner1];
    }
    if dimensionality == 1 || (dimensionality == 2 && flat_sides[0] != axis) {
        return cuboid_3d(corner1, corner2).collect();
    }
    let base_corner1 = drop_dimension(corner1, axis);
    let base_corner2 = drop_dimension(corner2, axis);
    let (h0, hn) = (corner1[axis], corner2[axis]);

    let ellipse_points_2d = fitting_ellipse(base_corner1, base_corner2, false);
    let ellipse_points_3d: Vec<IVec3> = ellipse_points_2d
        .iter()
        .map(|&p| add_dimension(p, axis, h0))
        .collect();
    let (base_points, body_points) = if tube {
        (ellipse_points_3d.clone(), ellipse_points_3d)
    } else {
        let base: Vec<IVec3> = filled_2d(
            &ellipse_points_2d,
            floor_div_2d(base_corner1 + base_corner2, 2),
            Some(Rect::between(base_corner1, base_corner2)),
            true,
        )
        .into_iter()
        .map(|p| add_dimension(p, axis, h0))
        .collect();
        let body = if hollow {
            ellipse_points_3d
        } else {
            base.clone()
        };
        (base, body)
    };

    let mut points = base_points.clone();
    if hn != h0 {
        let mut direction = IVec3::ZERO;
        direction[axis] = 1;
        points.extend(base_points.iter().map(|&p| p + (hn - h0) * direction));
        for i in 1..hn - h0 {
            points.extend(body_points.iter().map(|&p| p + i * direction));
        }
    }
    points
}

/// Returns the points of an ellipsoid centered on `center` with diameters `diameters`, in gdpc's
/// order (including gdpc's duplicate points on the axes).
///
/// If `diameters[axis]` is even, `center[axis]` is the lower center point in that axis.
///
/// # Panics
///
/// Like gdpc (`ZeroDivisionError`), panics if a diameter is 0.
pub fn ellipsoid(center: IVec3, diameters: IVec3, hollow: bool) -> Vec<IVec3> {
    let e = IVec3::ONE - diameters % 2;
    let radii = floor_div_3d(diameters, 2) + (IVec3::ONE - e);
    assert!(
        radii.cmpne(IVec3::ZERO).all(),
        "ellipsoid radius is zero (division by zero)"
    );
    let octants = |point: IVec3| -> [IVec3; 8] {
        let d = point - center;
        let (c, e) = (center, e);
        [
            IVec3::new(c.x + e.x + d.x, c.y + e.y + d.y, c.z + e.z + d.z),
            IVec3::new(c.x - d.x, c.y + e.y + d.y, c.z + e.z + d.z),
            IVec3::new(c.x + e.x + d.x, c.y - d.y, c.z + e.z + d.z),
            IVec3::new(c.x - d.x, c.y - d.y, c.z + e.z + d.z),
            IVec3::new(c.x + e.x + d.x, c.y + e.y + d.y, c.z - d.z),
            IVec3::new(c.x - d.x, c.y + e.y + d.y, c.z - d.z),
            IVec3::new(c.x + e.x + d.x, c.y - d.y, c.z - d.z),
            IVec3::new(c.x - d.x, c.y - d.y, c.z - d.z),
        ]
    };
    let shape = radii + 2;
    let mut solid = Grid::new(dims_of(&shape.to_array()));
    let mut points = Vec::new();
    let square = |v: i32| f64::from(v) * f64::from(v);
    for local in loop_3d(IVec3::ZERO, shape) {
        let e_val = square(local.x) / square(radii.x)
            + square(local.y) / square(radii.y)
            + square(local.z) / square(radii.z);
        let in_line_with_center = local.cmpeq(IVec3::ZERO).bitmask().count_ones() >= 2;
        if e_val <= 1.0 && (!in_line_with_center || e_val < 1.0) {
            if hollow {
                let index = solid.numpy_index(&local.to_array().map(i64::from));
                solid.cells[index] = 1;
            } else {
                points.extend(octants(local + center));
            }
        }
    }
    if hollow {
        let is_solid = |p: IVec3| solid.cells[solid.numpy_index(&p.to_array().map(i64::from))] != 0;
        for local in loop_3d(IVec3::ZERO, shape - 1) {
            let shell = is_solid(local)
                && (!is_solid(local + X_3D) || !is_solid(local + Y_3D) || !is_solid(local + Z_3D));
            if shell {
                points.extend(octants(local + center));
            }
        }
    }
    points
}

/// Returns the points of the largest ellipsoid that fits between `corner1` and `corner2`.
///
/// # Panics
///
/// See [`ellipsoid`].
#[must_use]
pub fn fitting_ellipsoid(corner1: IVec3, corner2: IVec3, hollow: bool) -> Vec<IVec3> {
    let (corner1, corner2) = ordered_corners_3d(corner1, corner2);
    ellipsoid(
        floor_div_3d(corner1 + corner2, 2),
        corner2 - corner1 + 1,
        hollow,
    )
}

/// Returns the points of a sphere centered on `center` with diameter `diameter`.
///
/// # Panics
///
/// Panics if `diameter` is 0 (see [`ellipsoid`]).
#[must_use]
pub fn sphere(center: IVec3, diameter: i32, hollow: bool) -> Vec<IVec3> {
    ellipsoid(center, IVec3::splat(diameter), hollow)
}

/// Returns the points of the largest sphere that fits between `corner1` and `corner2`.
///
/// # Panics
///
/// See [`ellipsoid`].
#[must_use]
pub fn fitting_sphere(corner1: IVec3, corner2: IVec3, hollow: bool) -> Vec<IVec3> {
    let (corner1, corner2) = ordered_corners_3d(corner1, corner2);
    let diameter = (corner2 - corner1).min_element() + 1;
    sphere(floor_div_3d(corner1 + corner2, 2), diameter, hollow)
}

/// Returns the neighbors of `point` within `bounding_rect` (cardinal, plus diagonal if
/// `diagonal`), `stride` steps away.
#[must_use]
pub fn neighbors_2d(point: IVec2, bounding_rect: Rect, diagonal: bool, stride: i32) -> Vec<IVec2> {
    let vectors: &[IVec2] = if diagonal {
        &CARDINALS_AND_DIAGONALS_2D
    } else {
        &CARDINALS_2D
    };
    vectors
        .iter()
        .map(|&vector| point + stride * vector)
        .filter(|&candidate| bounding_rect.contains(candidate))
        .collect()
}

/// Returns the neighbors of `point` within `bounding_box` (the six directions, plus all
/// diagonals if `diagonal`), `stride` steps away.
#[must_use]
pub fn neighbors_3d(point: IVec3, bounding_box: Box, diagonal: bool, stride: i32) -> Vec<IVec3> {
    let vectors: &[IVec3] = if diagonal {
        &DIRECTIONS_AND_ALL_DIAGONALS_3D
    } else {
        &DIRECTIONS_3D
    };
    vectors
        .iter()
        .map(|&vector| point + stride * vector)
        .filter(|&candidate| bounding_box.contains(candidate))
        .collect()
}
