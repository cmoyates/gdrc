//! Bulk placement: sending a whole block buffer as one structure file, or as merged `fill`
//! commands, instead of one `PUT /blocks` entry per block.
//!
//! The GDMC HTTP interface spends about 20 µs of server time on each `PUT /blocks` entry; a
//! structure costs about 1 µs per block, and a `fill` command a fraction of that for large
//! boxes. See [`FlushMethod`](crate::editor::FlushMethod).

use std::collections::HashMap;

use glam::IVec3;

use super::position_hash::{PositionMap, PositionSet};
use crate::block::Block;
use crate::error::{OrOverflow, OverflowError, TryArith};
use crate::nbt::{Compound, List, NbtFile, Tag};

/// A block to place at a position.
pub(super) type Placement<'b> = (IVec3, &'b Block);

/// The most blocks one `fill` command may change (the `commandModificationBlockLimit` game
/// rule's default).
pub(super) const FILL_LIMIT: i32 = 32_768;

const TAG_INT: u8 = 3;
const TAG_COMPOUND: u8 = 10;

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

    let mut palette_index: HashMap<&Block, i32> = HashMap::new();
    let mut palette = Vec::new();
    let mut entries = Vec::with_capacity(placed.len());
    for &(position, block) in &placed {
        let state = if let Some(&state) = palette_index.get(block) {
            state
        } else {
            let state = i32::try_from(palette.len()).or_overflow()?;
            palette.push(palette_entry(block));
            palette_index.insert(block, state);
            state
        };
        let mut entry = Compound::new();
        entry.push("pos", int_list(position.try_sub(min)?));
        entry.push("state", Tag::Int(state));
        entries.push(Tag::Compound(entry));
    }

    let mut root = Compound::new();
    root.push("DataVersion", Tag::Int(data_version));
    root.push("size", int_list(size));
    root.push(
        "palette",
        Tag::List(List {
            element_type: TAG_COMPOUND,
            items: palette,
        }),
    );
    root.push(
        "blocks",
        Tag::List(List {
            element_type: TAG_COMPOUND,
            items: entries,
        }),
    );
    root.push(
        "entities",
        Tag::List(List {
            element_type: TAG_COMPOUND,
            items: Vec::new(),
        }),
    );
    let nbt = NbtFile {
        name: String::new(),
        root,
    }
    .to_bytes();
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

/// Covers `positions` (all distinct) exactly with boxes of at most [`FILL_LIMIT`] blocks, by
/// greedy meshing: from each uncovered position in (x, y, z) order, grow a box along z, then y,
/// then x while every block it would add is uncovered and in the set.
///
/// # Errors
///
/// Returns an error on coordinate overflow.
pub(super) fn merge_boxes(positions: &[IVec3]) -> Result<Vec<FillBox>, OverflowError> {
    // false: in the set, not yet covered; true: covered.
    let mut covered: PositionMap<bool> = PositionMap::default();
    covered.reserve(positions.len());
    for &position in positions {
        covered.insert(position, false);
    }
    let mut sorted = positions.to_vec();
    sorted.sort_unstable_by_key(|position| (position.x, position.y, position.z));

    let available = |covered: &PositionMap<bool>, position: IVec3| {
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
        'grow_x: while extent.x.try_add(1)?.try_mul(extent.y)?.try_mul(extent.z)? <= FILL_LIMIT {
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

/// Splits `blocks` into `fill` commands for the merged boxes of at least `min_volume` blocks
/// (per distinct block, in order of first appearance), and the remaining blocks (in input
/// order). `mode` is a `fill` mode suffix such as `" strict"`, or empty.
///
/// # Errors
///
/// Returns an error on coordinate overflow.
pub(super) fn split_fill<'b>(
    blocks: &[Placement<'b>],
    mode: &str,
    min_volume: i32,
) -> Result<(Vec<FillCommand<'b>>, Vec<Placement<'b>>), OverflowError> {
    let mut groups: HashMap<&Block, Vec<IVec3>> = HashMap::new();
    let mut order: Vec<&Block> = Vec::new();
    for &(position, block) in blocks {
        groups
            .entry(block)
            .or_insert_with(|| {
                order.push(block);
                Vec::new()
            })
            .push(position);
    }
    let mut commands = Vec::new();
    let mut filled = PositionSet::default();
    for block in order {
        let Some(positions) = groups.get(block) else {
            continue;
        };
        let mut block_string = None;
        for fill_box in merge_boxes(positions)? {
            let FillBox { from, to } = fill_box;
            let size = to.try_sub(from)?.try_add(IVec3::ONE)?;
            if size.x.try_mul(size.y)?.try_mul(size.z)? < min_volume {
                continue;
            }
            let block_string = block_string.get_or_insert_with(|| block.to_string());
            let command = format!(
                "fill {} {} {} {} {} {} {block_string}{mode}",
                from.x, from.y, from.z, to.x, to.y, to.z
            );
            let fill_command = FillCommand {
                command,
                fill_box,
                block,
            };
            filled.extend(fill_command.placements().map(|(position, _)| position));
            commands.push(fill_command);
        }
    }
    let rest = blocks
        .iter()
        .filter(|(position, _)| !filled.contains(position))
        .copied()
        .collect();
    Ok((commands, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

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
        let boxes = merge_boxes(positions).unwrap();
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
