//! Port of gdpc `geometry`: placing geometric shapes of blocks with an [`Editor`].
//!
//! Each function has a counterpart in [`vector_tools`](crate::vector_tools) that only returns the
//! shape's points. Positions are local to the editor's transform. Where gdpc transforms only a
//! shape's corners and builds the shape in global space, so does gdrc. Placement failures reported
//! by the server are logged by the editor, not returned.
//!
//! `block` arguments take a [`Block`] or a palette (see [`BlockOrPalette`]); `replace` restricts
//! placement to positions holding one of those block IDs.

use glam::{IVec2, IVec3};

use crate::block::Block;
use crate::editor::{BlockOrPalette, Editor, EditorError};
use crate::error::TryArith;
use crate::vector_tools::VectorToolsError;
use crate::vector_tools::{
    Box, Rect, cylinder, ellipsoid, fitting_cylinder, fitting_ellipsoid, fitting_sphere, line_3d,
    line_sequence_3d,
};

/// Transforms `first` and `last` and the block, then places `shape(first, last)` globally.
fn place_transformed_shape<Points: IntoIterator<Item = IVec3>, E: Into<EditorError>>(
    editor: &mut Editor,
    first: IVec3,
    last: IVec3,
    shape: impl FnOnce(IVec3, IVec3) -> Result<Points, E>,
    block: BlockOrPalette<'_>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    let transform = *editor.transform();
    let blocks = block.transformed(&transform)?;
    let points = shape(transform.apply(first)?, transform.apply(last)?).map_err(Into::into)?;
    editor
        .place_blocks_global(points, blocks.borrowed(), replace)
        .map(drop)
}

const fn has_zero_size(size: IVec3) -> bool {
    size.x == 0 || size.y == 0 || size.z == 0
}

fn nothing() -> Block {
    Block {
        id: None,
        ..Block::default()
    }
}

/// Places a box of blocks from `first` to `last` (inclusive).
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_cuboid<'b>(
    editor: &mut Editor,
    first: IVec3,
    last: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_transformed_shape(
        editor,
        first,
        last,
        |first, last| Box::between(first, last)?.points(),
        block.into(),
        replace,
    )
}

/// Places a hollow box of blocks from `first` to `last` (inclusive).
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_cuboid_hollow<'b>(
    editor: &mut Editor,
    first: IVec3,
    last: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_transformed_shape(
        editor,
        first,
        last,
        |first, last| Box::between(first, last)?.shell(),
        block.into(),
        replace,
    )
}

/// Places the edges of a box from `first` to `last` (inclusive).
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_cuboid_wireframe<'b>(
    editor: &mut Editor,
    first: IVec3,
    last: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_transformed_shape(
        editor,
        first,
        last,
        |first, last| Box::between(first, last)?.wireframe(),
        block.into(),
        replace,
    )
}

/// Places `bounds` filled with blocks. Does nothing if a size component is 0; a negative size
/// places the box between `offset` and `end - 1` (gdpc quirk).
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_box<'b>(
    editor: &mut Editor,
    bounds: Box,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    if has_zero_size(bounds.size) {
        return Ok(());
    }
    place_cuboid(editor, bounds.begin(), bounds.last()?, block, replace)
}

/// Places the shell of `bounds`; see [`place_box`].
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_box_hollow<'b>(
    editor: &mut Editor,
    bounds: Box,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    if has_zero_size(bounds.size) {
        return Ok(());
    }
    place_cuboid_hollow(editor, bounds.begin(), bounds.last()?, block, replace)
}

/// Places the edges of `bounds`; see [`place_box`].
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_box_wireframe<'b>(
    editor: &mut Editor,
    bounds: Box,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    if has_zero_size(bounds.size) {
        return Ok(());
    }
    place_cuboid_wireframe(editor, bounds.begin(), bounds.last()?, block, replace)
}

/// Places `rect` (in the XZ-plane) filled with blocks at height `y`.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_rect<'b>(
    editor: &mut Editor,
    rect: Rect,
    y: i32,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_box(editor, rect.to_box(y, 1), block, replace)
}

/// Places the outline of `rect` (in the XZ-plane) at height `y`.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_rect_outline<'b>(
    editor: &mut Editor,
    rect: Rect,
    y: i32,
    block: impl Into<BlockOrPalette<'b>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_box_wireframe(editor, rect.to_box(y, 1), block, replace)
}

/// Places a checker pattern of `block1` and `block2` (default: nothing) in the box from `first` to
/// `last` (inclusive). Unlike the cuboid functions, the pattern is placed block by block.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_checkered_cuboid(
    editor: &mut Editor,
    first: IVec3,
    last: IVec3,
    block1: BlockOrPalette<'_>,
    block2: Option<BlockOrPalette<'_>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_checkered_box(editor, Box::between(first, last)?, block1, block2, replace)
}

/// Places a checker pattern of `block1` and `block2` (default: nothing) in `bounds`, starting
/// with `block1` at its offset.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_checkered_box(
    editor: &mut Editor,
    bounds: Box,
    block1: BlockOrPalette<'_>,
    block2: Option<BlockOrPalette<'_>>,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_pattern(editor, bounds, block1, block2, replace, |pos| {
        // Parity of the sum is the XOR of the parities; no overflow.
        Ok(is_even(pos.x ^ pos.y ^ pos.z))
    })
}

/// Places a stripe pattern of `block1` and `block2` (default: nothing) along `axis` in the box
/// from `first` to `last` (inclusive).
///
/// # Errors
///
/// Returns [`VectorToolsError::InvalidDimension`] if `axis > 2` and the box is not empty (gdpc:
/// `IndexError`), or an error if placing a block fails (see [`Editor::place_block`]).
pub fn place_striped_cuboid(
    editor: &mut Editor,
    first: IVec3,
    last: IVec3,
    block1: BlockOrPalette<'_>,
    block2: Option<BlockOrPalette<'_>>,
    axis: usize,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_striped_box(
        editor,
        Box::between(first, last)?,
        block1,
        block2,
        axis,
        replace,
    )
}

/// Places a stripe pattern of `block1` and `block2` (default: nothing) along `axis` in `bounds`,
/// starting with `block1` at its offset.
///
/// # Errors
///
/// Returns [`VectorToolsError::InvalidDimension`] if `axis > 2` and the box is not empty (gdpc:
/// `IndexError`), or an error if placing a block fails (see [`Editor::place_block`]).
pub fn place_striped_box(
    editor: &mut Editor,
    bounds: Box,
    block1: BlockOrPalette<'_>,
    block2: Option<BlockOrPalette<'_>>,
    axis: usize,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_pattern(editor, bounds, block1, block2, replace, |pos| {
        let component = pos
            .to_array()
            .get(axis)
            .copied()
            .ok_or(VectorToolsError::InvalidDimension(axis))?;
        Ok(is_even(component))
    })
}

/// Python's `n % 2 == 0`.
const fn is_even(n: i32) -> bool {
    n & 1 == 0
}

/// Places `block1` where `is_first(box-local position)`, else `block2`, block by block.
fn place_pattern(
    editor: &mut Editor,
    bounds: Box,
    block1: BlockOrPalette<'_>,
    block2: Option<BlockOrPalette<'_>>,
    replace: Option<&[&str]>,
    is_first: impl Fn(IVec3) -> Result<bool, EditorError>,
) -> Result<(), EditorError> {
    let nothing = nothing();
    let block2 = block2.unwrap_or(BlockOrPalette::Block(&nothing));
    for pos in Box::new(IVec3::ZERO, bounds.size).points()? {
        let block = if is_first(pos)? { block1 } else { block2 };
        editor.place_block(bounds.offset.try_add(pos)?, block, replace)?;
    }
    Ok(())
}

/// Places a line from `first` to `last` (inclusive), `width` blocks thick. For axis-aligned lines,
/// [`place_cuboid`] is faster.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_line<'b>(
    editor: &mut Editor,
    first: IVec3,
    last: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    width: i32,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_transformed_shape(
        editor,
        first,
        last,
        |first, last| line_3d(first, last, width),
        block.into(),
        replace,
    )
}

/// Places lines from point to point, back to the first point if `closed`.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_line_sequence<'b>(
    editor: &mut Editor,
    points: &[IVec3],
    block: impl Into<BlockOrPalette<'b>>,
    closed: bool,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    editor
        .place_blocks(line_sequence_3d(points, closed)?, block, replace)
        .map(drop)
}

/// Places a cylinder; see [`cylinder`] for the shape. gdpc's `diameters: int` form is
/// `IVec2::splat(diameter)`.
///
/// # Errors
///
/// Returns [`VectorToolsError::InvalidDimension`] if `axis > 2`, or an error if computing the
/// shape or placing a block fails (see [`Editor::place_block`]).
#[expect(
    clippy::too_many_arguments,
    reason = "mirrors gdpc's placeCylinder parameters"
)]
pub fn place_cylinder<'b>(
    editor: &mut Editor,
    base_center: IVec3,
    diameters: IVec2,
    length: i32,
    block: impl Into<BlockOrPalette<'b>>,
    axis: usize,
    tube: bool,
    hollow: bool,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    let points = cylinder(base_center, diameters, length, axis, tube, hollow)?;
    editor.place_blocks(points, block, replace).map(drop)
}

/// Places the largest cylinder that fits between `corner1` and `corner2`; see
/// [`fitting_cylinder`].
///
/// # Errors
///
/// Returns [`VectorToolsError::InvalidDimension`] if `axis > 2`, or an error if computing the
/// shape or placing a block fails (see [`Editor::place_block`]).
#[expect(
    clippy::too_many_arguments,
    reason = "mirrors gdpc's placeFittingCylinder parameters"
)]
pub fn place_fitting_cylinder<'b>(
    editor: &mut Editor,
    corner1: IVec3,
    corner2: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    axis: usize,
    tube: bool,
    hollow: bool,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_transformed_shape(
        editor,
        corner1,
        corner2,
        |corner1, corner2| fitting_cylinder(corner1, corner2, axis, tube, hollow),
        block.into(),
        replace,
    )
}

/// Places a sphere of `diameter` around `center`.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_sphere<'b>(
    editor: &mut Editor,
    center: IVec3,
    diameter: i32,
    block: impl Into<BlockOrPalette<'b>>,
    hollow: bool,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    let points = ellipsoid(center, IVec3::splat(diameter), hollow)?;
    editor.place_blocks(points, block, replace).map(drop)
}

/// Places the largest sphere that fits between `corner1` and `corner2`.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_fitting_sphere<'b>(
    editor: &mut Editor,
    corner1: IVec3,
    corner2: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    hollow: bool,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_transformed_shape(
        editor,
        corner1,
        corner2,
        |corner1, corner2| fitting_sphere(corner1, corner2, hollow),
        block.into(),
        replace,
    )
}

/// Places an ellipsoid with `diameters` around `center`.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_ellipsoid<'b>(
    editor: &mut Editor,
    center: IVec3,
    diameters: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    hollow: bool,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    let points = ellipsoid(center, diameters, hollow)?;
    editor.place_blocks(points, block, replace).map(drop)
}

/// Places the largest ellipsoid that fits between `corner1` and `corner2`.
///
/// # Errors
///
/// Returns an error if computing the shape or placing a block fails (see
/// [`Editor::place_block`]).
pub fn place_fitting_ellipsoid<'b>(
    editor: &mut Editor,
    corner1: IVec3,
    corner2: IVec3,
    block: impl Into<BlockOrPalette<'b>>,
    hollow: bool,
    replace: Option<&[&str]>,
) -> Result<(), EditorError> {
    place_transformed_shape(
        editor,
        corner1,
        corner2,
        |corner1, corner2| fitting_ellipsoid(corner1, corner2, hollow),
        block.into(),
        replace,
    )
}
