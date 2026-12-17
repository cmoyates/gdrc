//! Port of GDPC `editor_tools`: Minecraft utilities that need an [`Editor`].

use std::collections::HashSet;

use glam::{IVec2, IVec3};
use thiserror::Error;

use crate::block::Block;
use crate::editor::{Editor, EditorError};
use crate::error::{OverflowError, TryArith};
use crate::interface::InterfaceError;
use crate::minecraft_tools::{
    InventoryPositionError, LecternBook, SignData, SignMount, lectern_block,
    position_to_inventory_index, sign_block,
};
use crate::vector_tools::{Box, neighbors_3d};

/// An error from an editor tool.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum EditorToolsError {
    /// An editor operation failed.
    #[error(transparent)]
    Editor(#[from] EditorError),
    /// The block at `position` is not a known container block (GDPC: `ValueError`).
    #[error(
        "The block at ({}, {}, {}) is \"{block_id}\", which is not a known container block.",
        position.x,
        position.y,
        position.z
    )]
    NotAContainer {
        /// The (local) position.
        position: IVec3,
        /// The ID of the block found there.
        block_id: String,
    },
    /// An item position is outside the container's inventory (GDPC: `ValueError`).
    #[error(transparent)]
    InventoryPosition(#[from] InventoryPositionError),
}

impl From<InterfaceError> for EditorToolsError {
    fn from(error: InterfaceError) -> Self {
        Self::Editor(error.into())
    }
}

impl From<OverflowError> for EditorToolsError {
    fn from(error: OverflowError) -> Self {
        Self::Editor(error.into())
    }
}

/// Container block IDs and their inventory sizes (GDPC: `_CONTAINER_BLOCK_ID_TO_INVENTORY_SIZE`).
const CONTAINER_INVENTORY_SIZES: [(&str, IVec2); 28] = [
    ("minecraft:chest", IVec2::new(9, 3)),
    ("minecraft:ender_chest", IVec2::new(9, 3)),
    ("minecraft:trapped_chest", IVec2::new(9, 3)),
    ("minecraft:barrel", IVec2::new(9, 3)),
    ("minecraft:red_shulker_box", IVec2::new(9, 3)),
    ("minecraft:magenta_shulker_box", IVec2::new(9, 3)),
    ("minecraft:light_gray_shulker_box", IVec2::new(9, 3)),
    ("minecraft:yellow_shulker_box", IVec2::new(9, 3)),
    ("minecraft:green_shulker_box", IVec2::new(9, 3)),
    ("minecraft:white_shulker_box", IVec2::new(9, 3)),
    ("minecraft:light_blue_shulker_box", IVec2::new(9, 3)),
    ("minecraft:pink_shulker_box", IVec2::new(9, 3)),
    ("minecraft:black_shulker_box", IVec2::new(9, 3)),
    ("minecraft:lime_shulker_box", IVec2::new(9, 3)),
    ("minecraft:purple_shulker_box", IVec2::new(9, 3)),
    ("minecraft:gray_shulker_box", IVec2::new(9, 3)),
    ("minecraft:cyan_shulker_box", IVec2::new(9, 3)),
    ("minecraft:brown_shulker_box", IVec2::new(9, 3)),
    ("minecraft:blue_shulker_box", IVec2::new(9, 3)),
    ("minecraft:shulker_box", IVec2::new(9, 3)),
    ("minecraft:orange_shulker_box", IVec2::new(9, 3)),
    ("minecraft:dispenser", IVec2::new(3, 3)),
    ("minecraft:dropper", IVec2::new(3, 3)),
    ("minecraft:hopper", IVec2::new(5, 1)),
    ("minecraft:brewing_stand", IVec2::new(5, 1)),
    ("minecraft:blast_furnace", IVec2::new(3, 1)),
    ("minecraft:smoker", IVec2::new(3, 1)),
    ("minecraft:furnace", IVec2::new(3, 1)),
];

fn inventory_size(block_id: &str) -> Option<IVec2> {
    CONTAINER_INVENTORY_SIZES
        .iter()
        .find(|(id, _)| *id == block_id)
        .map(|&(_, size)| size)
}

/// Sets the build area to a box of `size` centered on the nearest player and returns it, in
/// global coordinates (the transform is ignored). The radius is `(size - 1) / 2`, floored.
///
/// Sends `/buildarea set`, or `/setbuildarea` to GDMC HTTP Interface versions before 1.8, like
/// [`Editor::set_build_area`].
///
/// # Errors
///
/// Returns an error if the radius overflows or a request fails.
pub fn center_build_area_on_player(
    editor: &mut Editor,
    size: IVec3,
) -> Result<Box, InterfaceError> {
    let radius = size.try_sub(IVec3::ONE)?.div_euclid(IVec3::splat(2));
    let negated = radius.try_neg()?;
    let command = editor.build_area_command()?.as_str();
    editor.run_command_global(
        &format!(
            "execute at @p run {command} ~{} ~{} ~{} ~{} ~{} ~{}",
            negated.x, negated.y, negated.z, radius.x, radius.y, radius.z
        ),
        None,
        false,
    )?;
    editor.get_build_area()
}

/// Returns the positions connected to `origin` (including it) inside `bounding_box` whose blocks
/// have one of `search_block_ids`, in local coordinates. Turning on caching is recommended.
///
/// `depth` is ignored (GDPC quirk: it is decremented but never checked).
///
/// # Errors
///
/// Returns an error if getting a block fails or a neighbor overflows.
pub fn flood_search_3d(
    editor: &mut Editor,
    origin: IVec3,
    bounding_box: Box,
    search_block_ids: &[&str],
    diagonal: bool,
    _depth: i32,
) -> Result<HashSet<IVec3>, EditorError> {
    let mut result = HashSet::new();
    let mut visited = HashSet::new();
    let mut pending = vec![origin];
    while let Some(point) = pending.pop() {
        if !visited.insert(point) {
            continue;
        }
        let block = editor.get_block(point)?;
        if !block
            .id
            .as_deref()
            .is_some_and(|id| search_block_ids.contains(&id))
        {
            continue;
        }
        result.insert(point);
        pending.extend(neighbors_3d(point, bounding_box, diagonal, 1)?);
    }
    Ok(result)
}

/// Places a sign; see [`sign_block`].
///
/// # Errors
///
/// See [`Editor::place_block`].
pub fn place_sign(
    editor: &mut Editor,
    position: IVec3,
    wood: &str,
    mount: SignMount<'_>,
    sign: &SignData<'_>,
) -> Result<(), EditorError> {
    let block = sign_block(wood, mount, sign);
    editor.place_block(position, &block, None).map(drop)
}

/// Places a lectern; see [`lectern_block`].
///
/// # Errors
///
/// See [`Editor::place_block`].
pub fn place_lectern(
    editor: &mut Editor,
    position: IVec3,
    facing: &str,
    book: Option<LecternBook<'_>>,
) -> Result<(), EditorError> {
    editor
        .place_block(position, &lectern_block(facing, book), None)
        .map(drop)
}

/// A block that is not a known container block (GDPC: `ValueError` in `placeContainerBlock`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ContainerBlockError {
    /// The block has no ID.
    #[error("block.id cannot be None")]
    MissingBlockId,
    /// The block's ID is not a known container block ID.
    #[error("\"{0}\" is not a known container block. Make sure you are using its namespaced ID.")]
    UnknownContainer(String),
}

/// A block whose ID is a known container block, with that container's inventory size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContainerBlock<'a> {
    block: &'a Block,
    inventory_size: IVec2,
}

impl<'a> ContainerBlock<'a> {
    /// Checks that `block` is a known container block.
    ///
    /// # Errors
    ///
    /// Returns [`ContainerBlockError`] if `block` has no ID or is not a known container block.
    pub fn new(block: &'a Block) -> Result<Self, ContainerBlockError> {
        let id = block
            .id
            .as_deref()
            .ok_or(ContainerBlockError::MissingBlockId)?;
        let inventory_size = inventory_size(id)
            .ok_or_else(|| ContainerBlockError::UnknownContainer(id.to_owned()))?;
        Ok(Self {
            block,
            inventory_size,
        })
    }

    /// The block.
    #[must_use]
    pub const fn block(self) -> &'a Block {
        self.block
    }

    /// The container's inventory size (columns, rows).
    #[must_use]
    pub const fn inventory_size(self) -> IVec2 {
        self.inventory_size
    }
}

impl<'a> TryFrom<&'a Block> for ContainerBlock<'a> {
    type Error = ContainerBlockError;

    fn try_from(block: &'a Block) -> Result<Self, Self::Error> {
        Self::new(block)
    }
}

/// Places container `block` (default: `minecraft:chest`) with `items`, as
/// `(inventory position, item ID, amount)` (GDPC's default amount is 1).
///
/// The items are set with commands that are deferred until the next buffer flush when buffering
/// is on. If `replace` is false, only places where a block with the same ID already is (GDPC
/// quirk).
///
/// # Errors
///
/// Returns [`EditorToolsError::InventoryPosition`] (after placing the block and the earlier
/// items) if an inventory position is out of range, or an error if an editor operation fails.
pub fn place_container_block(
    editor: &mut Editor,
    position: IVec3,
    block: Option<ContainerBlock<'_>>,
    items: &[(IVec2, &str, i32)],
    replace: bool,
) -> Result<(), EditorToolsError> {
    let chest = Block::new("minecraft:chest");
    // `minecraft:chest` has a 9×3 inventory.
    let (block, size) = block.map_or((&chest, IVec2::new(9, 3)), |container| {
        (container.block(), container.inventory_size())
    });
    if !replace && editor.get_block(position)?.id != block.id {
        return Ok(());
    }
    editor.place_block(position, block, None)?;
    for &(item_position, item, amount) in items {
        let index = position_to_inventory_index(item_position, size)?;
        editor.run_command(
            &format!("item replace block ~ ~ ~ container.{index} with {item} {amount}"),
            Some(position),
            true,
        )?;
    }
    Ok(())
}

/// Sets the item at `item_position` of the container at `position` (deferred until the next
/// buffer flush when buffering is on).
///
/// # Errors
///
/// Returns [`EditorToolsError::NotAContainer`] if the block there is not a known container
/// block (GDPC: `ValueError`), [`EditorToolsError::InventoryPosition`] if `item_position` is out
/// of range for the container, or an error if an editor operation fails.
pub fn set_container_item(
    editor: &mut Editor,
    position: IVec3,
    item_position: IVec2,
    item: &str,
    amount: i32,
) -> Result<(), EditorToolsError> {
    let block_id = editor
        .get_block(position)?
        .id
        .as_deref()
        .unwrap_or_default()
        .to_owned();
    let size =
        inventory_size(&block_id).ok_or(EditorToolsError::NotAContainer { position, block_id })?;
    let index = position_to_inventory_index(item_position, size)?;
    editor.run_command(
        &format!("item replace block ~ ~ ~ container.{index} with {item} {amount}"),
        Some(position),
        true,
    )?;
    Ok(())
}

/// Returns the least obstructed directions for something at `pos` to face (`"facing"` state
/// values), ranked by the obtrusiveness of the neighbor in that direction, then of the opposite
/// neighbor.
///
/// # Errors
///
/// Returns an error if getting a block fails or a neighbor overflows.
#[deprecated(note = "Deprecated along with lookup. See the lookup module documentation.")]
pub fn get_optimal_facing_direction(
    editor: &mut Editor,
    pos: IVec3,
) -> Result<Vec<&'static str>, EditorError> {
    // `block_state_tools::facing_to_vector` of each direction, in order; the opposite of each
    // direction is two places further along, cyclically.
    const DIRECTIONS: [(&str, IVec3); 4] = [
        ("north", IVec3::NEG_Z),
        ("east", IVec3::X),
        ("south", IVec3::Z),
        ("west", IVec3::NEG_X),
    ];
    let mut obtrusiveness = [0_u8; 4];
    for (value, (_, offset)) in obtrusiveness.iter_mut().zip(DIRECTIONS) {
        #[expect(deprecated, reason = "deprecated along with get_obtrusiveness")]
        let block_obtrusiveness =
            crate::minecraft_tools::get_obtrusiveness(&editor.get_block(pos.try_add(offset)?)?);
        *value = block_obtrusiveness;
    }
    let mut opposite = obtrusiveness;
    opposite.rotate_left(2);
    let min = obtrusiveness.iter().copied().min().unwrap_or_default();
    let candidates = || {
        DIRECTIONS
            .iter()
            .zip(obtrusiveness.iter().zip(&opposite))
            .filter(move |&(_, (&value, _))| value == min)
    };
    let max = candidates()
        .map(|(_, (_, &opposite_value))| opposite_value)
        .max()
        .unwrap_or_default();
    Ok(candidates()
        .filter(|&(_, (_, &opposite_value))| opposite_value == max)
        .map(|((name, _), _)| *name)
        .collect())
}
