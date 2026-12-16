//! Bulk placement: sending a whole block buffer as one structure file, or as merged `fill`
//! commands, instead of one `PUT /blocks` entry per block.
//!
//! The GDMC HTTP interface spends about 20 µs of server time on each `PUT /blocks` entry; a
//! structure costs about 1 µs per block, and a `fill` command a fraction of that for large
//! boxes. See [`FlushMethod`](crate::editor::FlushMethod).

use std::collections::HashMap;

use glam::IVec3;

use super::position_hash::PositionMap;
use crate::block::Block;
use crate::error::{OrOverflow, OverflowError, TryArith};
use crate::nbt::{TAG_END, write_length, write_string};

/// A block to place at a position.
pub(super) type Placement<'b> = (IVec3, &'b Block);

/// The most blocks one `fill` command may change (the `commandModificationBlockLimit` game
/// rule's default).
pub(super) const FILL_LIMIT: i32 = 32_768;

const TAG_INT: u8 = 3;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;

/// Appends a named tag's header: its type and name.
fn write_tag_header(out: &mut Vec<u8>, type_id: u8, name: &str) {
    out.push(type_id);
    write_string(out, name);
}

/// Appends a list of three ints (the payload of a `pos` or `size` tag).
fn write_int_list(out: &mut Vec<u8>, vector: IVec3) {
    out.push(TAG_INT);
    write_length(out, 3);
    for value in vector.to_array() {
        out.extend(value.to_be_bytes());
    }
}

/// Appends a palette entry compound's payload: `Name`, then `Properties` if the block has
/// states.
fn write_palette_entry(out: &mut Vec<u8>, block: &Block) {
    write_tag_header(out, TAG_STRING, "Name");
    write_string(out, block.id.as_deref().unwrap_or_default());
    if !block.states.is_empty() {
        write_tag_header(out, TAG_COMPOUND, "Properties");
        for (key, value) in block.states.iter() {
            write_tag_header(out, TAG_STRING, key);
            write_string(out, value);
        }
        out.push(TAG_END);
    }
    out.push(TAG_END);
}

/// The bytes of one `blocks` entry: `{pos: [x, y, z], state: s}` as a compound payload.
const BLOCK_ENTRY_LEN: usize = 36;

/// Appends one `blocks` entry (a compound payload of [`BLOCK_ENTRY_LEN`] bytes).
fn write_block_entry(out: &mut Vec<u8>, position: IVec3, state: i32) {
    write_tag_header(out, TAG_LIST, "pos");
    write_int_list(out, position);
    write_tag_header(out, TAG_INT, "state");
    out.extend(state.to_be_bytes());
    out.push(TAG_END);
}

/// A structure file and the world position of its origin (its blocks' minimum corner).
pub(super) struct Structure {
    pub(crate) nbt: Vec<u8>,
    pub(crate) origin: IVec3,
}

/// Blocks split for a structure flush: the structure (`None` if no block can go in one), and
/// the blocks with block entity data (SNBT, which GDRC cannot parse into NBT), left out to be
/// placed another way.
pub(super) struct StructureBatch<'b> {
    pub(crate) structure: Option<Structure>,
    pub(crate) leftovers: Vec<(IVec3, &'b Block)>,
}

/// Builds a [`StructureBatch`].
///
/// # Errors
///
/// Returns an error if the blocks span more than `i32` coordinates.
pub(super) fn structure_batch<'b>(
    blocks: impl IntoIterator<Item = (IVec3, &'b Block)>,
    data_version: i32,
) -> Result<StructureBatch<'b>, OverflowError> {
    let mut placed: Vec<(IVec3, &Block)> = Vec::new();
    let mut leftovers = Vec::new();
    for (position, block) in blocks {
        if block.data.is_some() {
            leftovers.push((position, block));
        } else {
            placed.push((position, block));
        }
    }
    let Some(&(first, _)) = placed.first() else {
        return Ok(StructureBatch {
            structure: None,
            leftovers,
        });
    };
    let (min, max) = placed
        .iter()
        .fold((first, first), |(min, max), &(position, _)| {
            (min.min(position), max.max(position))
        });
    let size = max.try_sub(min)?.try_add(IVec3::ONE)?;

    // The palette (in order of first appearance) and each block's palette index.
    // Buffered blocks mostly repeat the previous entry's (shared) block: the pointer check skips
    // hashing the whole block for those.
    let mut palette_index: HashMap<&Block, i32> = HashMap::new();
    let mut palette: Vec<&Block> = Vec::new();
    let mut states = Vec::with_capacity(placed.len());
    let mut previous: Option<(&Block, i32)> = None;
    for &(_, block) in &placed {
        let state = match previous {
            Some((previous_block, state)) if std::ptr::eq(previous_block, block) => state,
            _ => {
                if let Some(&state) = palette_index.get(block) {
                    state
                } else {
                    let state = i32::try_from(palette.len()).or_overflow()?;
                    palette.push(block);
                    palette_index.insert(block, state);
                    state
                }
            }
        };
        previous = Some((block, state));
        states.push(state);
    }

    // Written directly, byte for byte as `NbtFile::to_bytes` writes the equivalent tag tree
    // (`{DataVersion, size, palette, blocks, entities}`), without building that tree.
    let mut nbt = Vec::with_capacity(
        placed
            .len()
            .saturating_mul(BLOCK_ENTRY_LEN)
            .saturating_add(palette.len().saturating_mul(64))
            .saturating_add(128),
    );
    nbt.push(TAG_COMPOUND);
    write_string(&mut nbt, "");
    write_tag_header(&mut nbt, TAG_INT, "DataVersion");
    nbt.extend(data_version.to_be_bytes());
    write_tag_header(&mut nbt, TAG_LIST, "size");
    write_int_list(&mut nbt, size);
    write_tag_header(&mut nbt, TAG_LIST, "palette");
    nbt.push(TAG_COMPOUND);
    write_length(&mut nbt, palette.len());
    for block in palette {
        write_palette_entry(&mut nbt, block);
    }
    write_tag_header(&mut nbt, TAG_LIST, "blocks");
    nbt.push(TAG_COMPOUND);
    write_length(&mut nbt, placed.len());
    for (&(position, _), &state) in placed.iter().zip(&states) {
        write_block_entry(&mut nbt, position.try_sub(min)?, state);
    }
    write_tag_header(&mut nbt, TAG_LIST, "entities");
    nbt.push(TAG_COMPOUND);
    write_length(&mut nbt, 0);
    nbt.push(TAG_END);
    Ok(StructureBatch {
        structure: Some(Structure { nbt, origin: min }),
        leftovers,
    })
}

/// An axis-aligned box of one block: `from` and `to` are inclusive corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FillBox {
    pub(crate) from: IVec3,
    pub(crate) to: IVec3,
}

/// No box: [`MergedBoxes::box_of`] for a position no box covers (never, after merging).
const NO_BOX: usize = usize::MAX;

/// Boxes covering a set of positions, and which box covers each position.
pub(super) struct MergedBoxes {
    pub(super) boxes: Vec<FillBox>,
    /// For each input position (by index), the index of the box covering it.
    pub(super) box_of: Vec<usize>,
}

/// Dense grids are used for sets that fill at least 1/`DENSE_MAX_SPARSITY` of their bounding
/// box (or whose box has at most `DENSE_MIN_CELLS` cells).
const DENSE_MAX_SPARSITY: u64 = 8;
const DENSE_MIN_CELLS: u64 = 4096;

/// The input index of each position of a set.
enum Occupancy {
    /// A grid over the bounding box from `min`, z fastest, then y, then x: `cells` holds each
    /// position's index plus one, or 0.
    Dense {
        min: IVec3,
        size: [usize; 3],
        cells: Vec<u32>,
    },
    Sparse(PositionMap<usize>),
}

impl Occupancy {
    /// Indexes `positions` (all distinct); also returns them in (x, y, z) order.
    fn new(positions: &[IVec3]) -> (Self, Vec<IVec3>) {
        if let Some(dense) = Self::dense(positions) {
            return dense;
        }
        let mut index: PositionMap<usize> = PositionMap::default();
        index.reserve(positions.len());
        for (position_index, &position) in positions.iter().enumerate() {
            index.insert(position, position_index);
        }
        let mut sorted = positions.to_vec();
        sorted.sort_unstable_by_key(|position| (position.x, position.y, position.z));
        (Self::Sparse(index), sorted)
    }

    /// A dense grid, if the set is dense enough (never sized by an unbounded box).
    fn dense(positions: &[IVec3]) -> Option<(Self, Vec<IVec3>)> {
        let first = *positions.first()?;
        let (min, max) = positions
            .iter()
            .fold((first, first), |(min, max), &position| {
                (min.min(position), max.max(position))
            });
        // Each extent is at most 2^32, so the products below fit in u64 until the limit check.
        let extent = |low: i32, high: i32| u64::from(high.abs_diff(low)).saturating_add(1);
        let (x, y, z) = (
            extent(min.x, max.x),
            extent(min.y, max.y),
            extent(min.z, max.z),
        );
        let volume = x.saturating_mul(y).saturating_mul(z);
        let count = u64::try_from(positions.len()).ok()?;
        if volume > DENSE_MIN_CELLS.max(count.saturating_mul(DENSE_MAX_SPARSITY)) {
            return None;
        }
        u32::try_from(positions.len()).ok()?;
        let size = [
            usize::try_from(x).ok()?,
            usize::try_from(y).ok()?,
            usize::try_from(z).ok()?,
        ];
        let mut cells = vec![0_u32; usize::try_from(volume).ok()?];
        let mut grid = Self::Dense {
            min,
            size,
            cells: Vec::new(),
        };
        for (position_index, &position) in positions.iter().enumerate() {
            let cell = grid.cell(position)?;
            // Below `u32::MAX`: the count fits in u32 (checked above).
            let value = u32::try_from(position_index).ok()?.saturating_add(1);
            if let Some(slot) = cells.get_mut(cell) {
                *slot = value;
            }
        }
        // Cell order is (x, y, z) order.
        let mut sorted = Vec::with_capacity(positions.len());
        for &value in &cells {
            if value != 0 {
                let position_index = usize::try_from(value.saturating_sub(1)).ok()?;
                sorted.push(*positions.get(position_index)?);
            }
        }
        if let Self::Dense { cells: slot, .. } = &mut grid {
            *slot = cells;
        }
        Some((grid, sorted))
    }

    /// The grid cell of `position`, if it is in the grid.
    fn cell(&self, position: IVec3) -> Option<usize> {
        let Self::Dense { min, size, .. } = self else {
            return None;
        };
        let local = |value: i32, low: i32, len: usize| {
            usize::try_from(i64::from(value).wrapping_sub(i64::from(low)))
                .ok()
                .filter(|&local| local < len)
        };
        let x = local(position.x, min.x, size[0])?;
        let y = local(position.y, min.y, size[1])?;
        let z = local(position.z, min.z, size[2])?;
        // In range: x < size[0], y < size[1], z < size[2], and their product (the cell count)
        // was allocated.
        Some(
            x.wrapping_mul(size[1])
                .wrapping_add(y)
                .wrapping_mul(size[2])
                .wrapping_add(z),
        )
    }

    /// The input index of `position`, if it is in the set.
    fn get(&self, position: IVec3) -> Option<usize> {
        match self {
            Self::Dense { cells, .. } => {
                let value = *cells.get(self.cell(position)?)?;
                usize::try_from(value.checked_sub(1)?).ok()
            }
            Self::Sparse(index) => index.get(&position).copied(),
        }
    }
}

/// Covers `positions` (all distinct) exactly with boxes of at most [`FILL_LIMIT`] blocks, by
/// greedy meshing: from each uncovered position in (x, y, z) order, grow a box along z, then y,
/// then x while every block it would add is uncovered and in the set.
///
/// # Errors
///
/// Returns an error on coordinate overflow.
pub(super) fn merge_boxes(positions: &[IVec3]) -> Result<MergedBoxes, OverflowError> {
    // Each position's input index (coverage is kept per index), and the positions in (x, y, z)
    // order.
    let (index, sorted) = Occupancy::new(positions);
    let mut box_of = vec![NO_BOX; positions.len()];

    let available = |box_of: &[usize], position: IVec3| {
        index
            .get(position)
            .is_some_and(|position_index| box_of.get(position_index) == Some(&NO_BOX))
    };
    let mut boxes = Vec::new();
    for start in sorted {
        if !available(&box_of, start) {
            continue;
        }
        // Grow along z.
        let mut extent = IVec3::ONE;
        while extent.z < FILL_LIMIT
            && available(&box_of, start.try_add(IVec3::new(0, 0, extent.z))?)
        {
            extent.z = extent.z.try_add(1)?;
        }
        // Grow along y, a whole z-run at a time.
        'grow_y: while extent.y.try_add(1)?.try_mul(extent.z)? <= FILL_LIMIT {
            for z in 0..extent.z {
                if !available(&box_of, start.try_add(IVec3::new(0, extent.y, z))?) {
                    break 'grow_y;
                }
            }
            extent.y = extent.y.try_add(1)?;
        }
        // Grow along x, a whole y-z plane at a time.
        'grow_x: while extent.x.try_add(1)?.try_mul(extent.y)?.try_mul(extent.z)? <= FILL_LIMIT {
            for y in 0..extent.y {
                for z in 0..extent.z {
                    if !available(&box_of, start.try_add(IVec3::new(extent.x, y, z))?) {
                        break 'grow_x;
                    }
                }
            }
            extent.x = extent.x.try_add(1)?;
        }
        let box_index = boxes.len();
        for x in 0..extent.x {
            for y in 0..extent.y {
                for z in 0..extent.z {
                    let position = start.try_add(IVec3::new(x, y, z))?;
                    if let Some(slot) = index
                        .get(position)
                        .and_then(|position_index| box_of.get_mut(position_index))
                    {
                        *slot = box_index;
                    }
                }
            }
        }
        boxes.push(FillBox {
            from: start,
            to: start.try_add(extent)?.try_sub(IVec3::ONE)?,
        });
    }
    Ok(MergedBoxes { boxes, box_of })
}

/// A `fill` command and the blocks it places.
pub(super) struct FillCommand<'b> {
    pub(super) command: String,
    pub(super) fill_box: FillBox,
    pub(super) block: &'b Block,
}

impl<'b> FillCommand<'b> {
    /// The blocks the command places, for placing them another way if it fails.
    pub(super) fn placements(&self) -> impl Iterator<Item = Placement<'b>> + use<'b> {
        let FillBox { from, to } = self.fill_box;
        let block = self.block;
        (from.x..=to.x).flat_map(move |x| {
            (from.y..=to.y)
                .flat_map(move |y| (from.z..=to.z).map(move |z| (IVec3::new(x, y, z), block)))
        })
    }
}

/// Splits `blocks` (at distinct positions) into `fill` commands for the merged boxes of at
/// least `min_volume` blocks (per distinct block, in order of first appearance), and the
/// remaining blocks (in input order). `mode` is a `fill` mode suffix such as `" strict"`, or empty.
///
/// # Errors
///
/// Returns an error on coordinate overflow.
pub(super) fn split_fill<'b>(
    blocks: &[Placement<'b>],
    mode: &str,
    min_volume: i32,
) -> Result<(Vec<FillCommand<'b>>, Vec<Placement<'b>>), OverflowError> {
    // Groups in order of first appearance, with the index of each of their blocks in `blocks`. As
    // in `structure_batch`, a pointer check against the previous block skips hashing it.
    let mut group_index: HashMap<&Block, usize> = HashMap::new();
    let mut groups: Vec<(&Block, Vec<IVec3>, Vec<usize>)> = Vec::new();
    let mut previous: Option<(&Block, usize)> = None;
    for (block_index, &(position, block)) in blocks.iter().enumerate() {
        let group = match previous {
            Some((previous_block, group)) if std::ptr::eq(previous_block, block) => group,
            _ => *group_index.entry(block).or_insert_with(|| {
                groups.push((block, Vec::new(), Vec::new()));
                groups.len().saturating_sub(1)
            }),
        };
        previous = Some((block, group));
        if let Some((_, positions, indices)) = groups.get_mut(group) {
            positions.push(position);
            indices.push(block_index);
        }
    }
    let mut commands = Vec::new();
    // Whether each block is placed by a command. Positions are distinct (a buffer's), so a block
    // is filled exactly when its own group's box covering it became a command.
    let mut filled = vec![false; blocks.len()];
    for (block, positions, indices) in groups {
        let mut block_string = None;
        let MergedBoxes { boxes, box_of } = merge_boxes(&positions)?;
        let mut is_command = vec![false; boxes.len()];
        for (fill_box, is_command) in boxes.into_iter().zip(&mut is_command) {
            let FillBox { from, to } = fill_box;
            let size = to.try_sub(from)?.try_add(IVec3::ONE)?;
            if size.x.try_mul(size.y)?.try_mul(size.z)? < min_volume {
                continue;
            }
            *is_command = true;
            let block_string = block_string.get_or_insert_with(|| block.to_string());
            let command = format!(
                "fill {} {} {} {} {} {} {block_string}{mode}",
                from.x, from.y, from.z, to.x, to.y, to.z
            );
            commands.push(FillCommand {
                command,
                fill_box,
                block,
            });
        }
        for (box_index, block_index) in box_of.into_iter().zip(indices) {
            if is_command.get(box_index) == Some(&true) {
                if let Some(slot) = filled.get_mut(block_index) {
                    *slot = true;
                }
            }
        }
    }
    let rest = blocks
        .iter()
        .zip(&filled)
        .filter(|&(_, &filled)| !filled)
        .map(|(&placement, _)| placement)
        .collect();
    Ok((commands, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    use super::super::position_hash::PositionMap as ReferenceMap;
    use crate::nbt::{Compound, List, NbtFile, Tag};

    /// The original hash-map implementation: the reference for `merge_boxes`.
    /// Covers `positions` (all distinct) exactly with boxes of at most [`FILL_LIMIT`] blocks, by
    /// greedy meshing: from each uncovered position in (x, y, z) order, grow a box along z, then y,
    /// then x while every block it would add is uncovered and in the set.
    ///
    /// # Errors
    ///
    /// Returns an error on coordinate overflow.
    fn merge_boxes_reference(positions: &[IVec3]) -> Result<Vec<FillBox>, OverflowError> {
        // false: in the set, not yet covered; true: covered.
        let mut covered: ReferenceMap<bool> = ReferenceMap::default();
        covered.reserve(positions.len());
        for &position in positions {
            covered.insert(position, false);
        }
        let mut sorted = positions.to_vec();
        sorted.sort_unstable_by_key(|position| (position.x, position.y, position.z));

        let available = |covered: &ReferenceMap<bool>, position: IVec3| {
            covered.get(&position).is_some_and(|&done| !done)
        };
        let mut boxes = Vec::new();
        for start in sorted {
            if !available(&covered, start) {
                continue;
            }
            // Grow along z.
            let mut extent = IVec3::ONE;
            while extent.z < FILL_LIMIT
                && available(&covered, start.try_add(IVec3::new(0, 0, extent.z))?)
            {
                extent.z = extent.z.try_add(1)?;
            }
            // Grow along y, a whole z-run at a time.
            'grow_y: while extent.y.try_add(1)?.try_mul(extent.z)? <= FILL_LIMIT {
                for z in 0..extent.z {
                    if !available(&covered, start.try_add(IVec3::new(0, extent.y, z))?) {
                        break 'grow_y;
                    }
                }
                extent.y = extent.y.try_add(1)?;
            }
            // Grow along x, a whole y-z plane at a time.
            'grow_x: while extent.x.try_add(1)?.try_mul(extent.y)?.try_mul(extent.z)? <= FILL_LIMIT
            {
                for y in 0..extent.y {
                    for z in 0..extent.z {
                        if !available(&covered, start.try_add(IVec3::new(extent.x, y, z))?) {
                            break 'grow_x;
                        }
                    }
                }
                extent.x = extent.x.try_add(1)?;
            }
            for x in 0..extent.x {
                for y in 0..extent.y {
                    for z in 0..extent.z {
                        if let Some(done) = covered.get_mut(&start.try_add(IVec3::new(x, y, z))?) {
                            *done = true;
                        }
                    }
                }
            }
            boxes.push(FillBox {
                from: start,
                to: start.try_add(extent)?.try_sub(IVec3::ONE)?,
            });
        }
        Ok(boxes)
    }

    fn int_list(vector: IVec3) -> Tag {
        Tag::List(List {
            element_type: TAG_INT,
            items: vec![Tag::Int(vector.x), Tag::Int(vector.y), Tag::Int(vector.z)],
        })
    }

    fn palette_entry(block: &Block) -> Tag {
        let mut entry = Compound::new();
        entry.push(
            "Name",
            Tag::String(block.id.as_deref().unwrap_or_default().to_owned()),
        );
        if !block.states.is_empty() {
            let mut properties = Compound::new();
            for (key, value) in block.states.iter() {
                properties.push(key, Tag::String(value.to_owned()));
            }
            entry.push("Properties", Tag::Compound(properties));
        }
        Tag::Compound(entry)
    }

    /// The structure NBT as the tag-tree encoder writes it: the reference for the direct writer.
    fn structure_nbt_via_tags(blocks: &[(IVec3, &Block)], data_version: i32) -> Vec<u8> {
        let placed: Vec<_> = blocks
            .iter()
            .filter(|(_, block)| block.data.is_none())
            .collect();
        let first = placed.first().unwrap().0;
        let min = placed
            .iter()
            .fold(first, |min, (position, _)| min.min(*position));
        let max = placed
            .iter()
            .fold(first, |max, (position, _)| max.max(*position));
        let mut palette_index: HashMap<&Block, i32> = HashMap::new();
        let mut palette = Vec::new();
        let mut entries = Vec::new();
        for &&(position, block) in &placed {
            let state = *palette_index.entry(block).or_insert_with(|| {
                palette.push(palette_entry(block));
                i32::try_from(palette.len().checked_sub(1).unwrap()).unwrap()
            });
            let mut entry = Compound::new();
            entry.push("pos", int_list(position.try_sub(min).unwrap()));
            entry.push("state", Tag::Int(state));
            entries.push(Tag::Compound(entry));
        }
        let mut root = Compound::new();
        root.push("DataVersion", Tag::Int(data_version));
        root.push(
            "size",
            int_list(max.try_sub(min).unwrap().try_add(IVec3::ONE).unwrap()),
        );
        for (name, items) in [
            ("palette", palette),
            ("blocks", entries),
            ("entities", Vec::new()),
        ] {
            root.push(
                name,
                Tag::List(List {
                    element_type: TAG_COMPOUND,
                    items,
                }),
            );
        }
        NbtFile {
            name: String::new(),
            root,
        }
        .to_bytes()
    }

    #[test]
    fn direct_structure_nbt_matches_the_tag_tree_encoder() {
        let stone = Block::new("minecraft:stone");
        let stairs = Block {
            states: crate::block::BlockStates::from([("facing", "east"), ("half", "top")]),
            ..Block::new("minecraft:oak_stairs")
        };
        let nameless = Block {
            id: None,
            ..Block::new("minecraft:air")
        };
        let unicode = Block::new("minecraft:é_custom");
        let chest = Block {
            data: Some("{Items:[]}".into()),
            ..Block::new("minecraft:chest")
        };
        let palette = [&stone, &stairs, &nameless, &unicode, &chest];
        let mut seed: u32 = 1;
        let mut blocks = Vec::new();
        for index in 0..2000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let coordinate = |shift: u32| i32::try_from((seed >> shift) % 64).unwrap() - 40;
            let block = *palette
                .get(usize::try_from(seed >> 28).unwrap() % palette.len())
                .unwrap();
            blocks.push((
                IVec3::new(coordinate(4), coordinate(10), coordinate(16)) * (index % 3 + 1),
                block,
            ));
        }
        for count in [1, 2, 17, blocks.len()] {
            let blocks = blocks.get(..count).unwrap();
            if blocks.iter().all(|(_, block)| block.data.is_some()) {
                continue;
            }
            let batch = structure_batch(blocks.iter().copied(), 4671).unwrap();
            assert_eq!(
                batch.structure.unwrap().nbt,
                structure_nbt_via_tags(blocks, 4671),
                "{count} blocks"
            );
        }
    }

    fn covered_positions(boxes: &[FillBox]) -> Vec<IVec3> {
        let mut out = Vec::new();
        for fill_box in boxes {
            for x in fill_box.from.x..=fill_box.to.x {
                for y in fill_box.from.y..=fill_box.to.y {
                    for z in fill_box.from.z..=fill_box.to.z {
                        out.push(IVec3::new(x, y, z));
                    }
                }
            }
        }
        out
    }

    fn assert_exact_cover(positions: &[IVec3]) -> Vec<FillBox> {
        let merged = merge_boxes(positions).unwrap();
        assert_eq!(merged.boxes, merge_boxes_reference(positions).unwrap());
        for (position, &box_index) in positions.iter().zip(&merged.box_of) {
            let fill_box = merged.boxes.get(box_index).unwrap();
            assert!(fill_box.from.cmple(*position).all() && position.cmple(fill_box.to).all());
        }
        let boxes = merged.boxes;
        let covered = covered_positions(&boxes);
        assert_eq!(covered.len(), positions.len(), "boxes overlap or overrun");
        let expected: HashSet<_> = positions.iter().copied().collect();
        let actual: HashSet<_> = covered.into_iter().collect();
        assert_eq!(actual, expected);
        for fill_box in &boxes {
            let size = fill_box
                .to
                .try_sub(fill_box.from)
                .unwrap()
                .try_add(IVec3::ONE)
                .unwrap();
            assert!(size.x.try_mul(size.y).unwrap().try_mul(size.z).unwrap() <= FILL_LIMIT);
        }
        boxes
    }

    #[test]
    fn solid_cuboid_is_one_box() {
        let mut positions = Vec::new();
        for x in -3..5 {
            for y in 0..4 {
                for z in 2..9 {
                    positions.push(IVec3::new(x, y, z));
                }
            }
        }
        assert_eq!(assert_exact_cover(&positions).len(), 1);
    }

    #[test]
    fn huge_cuboid_respects_fill_limit() {
        let mut positions = Vec::new();
        for x in 0..64 {
            for y in 0..10 {
                for z in 0..64 {
                    positions.push(IVec3::new(x, y, z));
                }
            }
        }
        let boxes = assert_exact_cover(&positions);
        assert!(boxes.len() <= 2, "{} boxes", boxes.len());
    }

    #[test]
    fn sparse_and_irregular_sets_are_covered_exactly() {
        let mut positions = Vec::new();
        for x in -6..=6_i32 {
            for y in -6..=6_i32 {
                for z in -6..=6_i32 {
                    let r2 = x * x + y * y + z * z;
                    if (20..=36).contains(&r2) || (x + 2 * y + 3 * z).rem_euclid(7) == 0 {
                        positions.push(IVec3::new(x, y, z));
                    }
                }
            }
        }
        assert_exact_cover(&positions);
    }

    #[test]
    fn merge_boxes_matches_the_reference_on_random_sets() {
        let mut seed: u32 = 3;
        let mut next = |bound: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            i32::try_from((seed >> 8) % bound).unwrap()
        };
        for (count, span, offset) in [
            (500, 8, IVec3::ZERO),
            (3000, 16, IVec3::splat(-9)),
            (200, 1000, IVec3::new(-500, 0, 7)),
            (64, 4, IVec3::splat(i32::MAX - 3)),
            (64, 4, IVec3::new(0, i32::MIN, 0)),
        ] {
            let span = u32::try_from(span).unwrap();
            let mut positions: Vec<IVec3> = (0..count)
                .map(|_| {
                    let local = IVec3::new(next(span), next(span), next(span));
                    offset.saturating_add(local)
                })
                .collect();
            positions.sort_unstable_by_key(|p| (p.z, p.x, p.y));
            positions.dedup();
            let merged = merge_boxes(&positions).map(|merged| merged.boxes);
            let reference = merge_boxes_reference(&positions);
            assert_eq!(merged.is_ok(), reference.is_ok(), "{count} at {offset}");
            if let (Ok(merged), Ok(reference)) = (merged, reference) {
                assert_eq!(merged, reference, "{count} at {offset}");
            }
        }
    }

    #[test]
    fn split_fill_partitions_blocks() {
        let stone = Block::new("minecraft:stone");
        let glass = Block::new("minecraft:glass");
        let mut blocks = Vec::new();
        for x in 0..8 {
            for y in 0..8 {
                for z in 0..8 {
                    blocks.push((IVec3::new(x, y, z), &stone));
                }
            }
        }
        blocks.push((IVec3::new(20, 0, 0), &stone));
        blocks.push((IVec3::new(21, 0, 0), &glass));
        let (commands, rest) = split_fill(&blocks, " strict", 64).unwrap();
        let texts: Vec<_> = commands.iter().map(|fill| fill.command.as_str()).collect();
        assert_eq!(texts, vec!["fill 0 0 0 7 7 7 minecraft:stone strict"]);
        assert_eq!(commands.first().unwrap().placements().count(), 512);
        assert_eq!(
            rest,
            vec![
                (IVec3::new(20, 0, 0), &stone),
                (IVec3::new(21, 0, 0), &glass)
            ]
        );
    }

    #[test]
    fn fill_commands_include_states_and_data() {
        let chest = Block {
            states: crate::block::BlockStates::from([("facing", "west")]),
            data: Some("{Items:[]}".into()),
            ..Block::new("minecraft:chest")
        };
        let (commands, rest) = split_fill(&[(IVec3::new(1, 2, 3), &chest)], "", 1).unwrap();
        assert_eq!(rest, Vec::new());
        let texts: Vec<_> = commands.iter().map(|fill| fill.command.as_str()).collect();
        assert_eq!(
            texts,
            vec!["fill 1 2 3 1 2 3 minecraft:chest[facing=west]{Items:[]}"]
        );
    }

    #[test]
    fn structure_batch_palette_and_leftovers() {
        let stone = Block::new("minecraft:stone");
        let stairs = Block {
            states: crate::block::BlockStates::from([("facing", "east")]),
            ..Block::new("minecraft:oak_stairs")
        };
        let chest = Block {
            data: Some("{Items:[]}".into()),
            ..Block::new("minecraft:chest")
        };
        let blocks = [
            (IVec3::new(5, 64, 5), &stone),
            (IVec3::new(7, 66, 5), &stairs),
            (IVec3::new(6, 64, 5), &stone),
            (IVec3::new(5, 65, 9), &chest),
        ];
        let batch = structure_batch(blocks, 4671).unwrap();
        assert_eq!(batch.leftovers, vec![(IVec3::new(5, 65, 9), &chest)]);
        let structure = batch.structure.unwrap();
        assert_eq!(structure.origin, IVec3::new(5, 64, 5));
        let file = NbtFile::from_bytes(&structure.nbt).unwrap();
        let list = |name: &str| match file.root.get(name) {
            Some(Tag::List(list)) => Some(list.clone()),
            _ => None,
        };
        let palette = list("palette").unwrap();
        assert_eq!(palette.items.len(), 2);
        let entries = list("blocks").unwrap();
        assert_eq!(entries.items.len(), 3);
        assert_eq!(file.root.get("size"), Some(&int_list(IVec3::new(3, 3, 1))));
    }
}
