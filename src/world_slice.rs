//! The [`WorldSlice`] type, a snapshot of part of the world (port of `gdpc.world_slice`).
//!
//! Chunk format: <https://minecraft.wiki/Chunk_format>.

use std::fmt;
use std::sync::OnceLock;

use glam::{IVec2, IVec3};
use ndarray::Array2;
use thiserror::Error;

use crate::block::{Block, block_entity_snbt};
use crate::error::{OrOverflow, OverflowError, TryArith};
use crate::interface::{Client, InterfaceError};
use crate::nbt::{Compound, NbtError, NbtFile, Tag};
use crate::position_hash::PositionMap;
use crate::vector_tools::{Box, Rect, add_y, loop_2d, loop_3d};

/// The heightmaps loaded when no types are given.
pub const DEFAULT_HEIGHTMAP_TYPES: [&str; 4] = [
    "MOTION_BLOCKING",
    "MOTION_BLOCKING_NO_LEAVES",
    "OCEAN_FLOOR",
    "WORLD_SURFACE",
];

/// An error loading or reading a [`WorldSlice`].
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum WorldSliceError {
    /// The chunk request failed.
    #[error(transparent)]
    Interface(#[from] InterfaceError),
    /// The chunk data is not valid NBT.
    #[error(transparent)]
    Nbt(#[from] NbtError),
    /// The NBT does not have the expected chunk structure, or is corrupt (in GDPC, a `KeyError`,
    /// `IndexError` or `ValueError`).
    #[error("invalid chunk data: {0}")]
    InvalidChunkData(String),
    /// The requested rect has a negative size.
    #[error("rect size must not be negative: {0}")]
    NegativeRectSize(Rect),
    /// A coordinate computation overflowed.
    #[error(transparent)]
    Overflow(#[from] OverflowError),
}

fn invalid(message: impl Into<String>) -> WorldSliceError {
    WorldSliceError::InvalidChunkData(message.into())
}

/// Writes a chunk's unpacked heightmap `values` (indexed `z * 16 + x`) plus `y_begin` into
/// `heightmap` when the chunk covers 16 consecutive rows and 16 consecutive columns of it and no
/// value can overflow; returns whether it did. The general loop handles everything else (wrapped
/// or skipped indices, and overflow errors) and writes the same cells.
fn write_heightmap_chunk_fast(
    heightmap: &mut Array2<i32>,
    rows: &[Option<usize>; 16],
    cols: &[Option<usize>; 16],
    values: &[u64; 16 * 16],
    bits: usize,
    y_begin: i32,
) -> bool {
    let consecutive = |indices: &[Option<usize>; 16]| -> Option<usize> {
        let first = indices.first().copied().flatten()?;
        (0_usize..)
            .zip(indices)
            .all(|(offset, index)| *index == first.checked_add(offset))
            .then_some(first)
    };
    let (Some(first_row), Some(first_col)) = (consecutive(rows), consecutive(cols)) else {
        return false;
    };
    // Values have `bits` bits; the largest must fit with `y_begin` added.
    let fits = u32::try_from(bits)
        .ok()
        .and_then(|bits| 1_u64.checked_shl(bits))
        .and_then(|limit| i32::try_from(limit.wrapping_sub(1)).ok())
        .is_some_and(|max| y_begin.checked_add(max).is_some());
    let Some(last_col) = first_col.checked_add(16) else {
        return false;
    };
    if !fits {
        return false;
    }
    for (in_x, mut row) in (0_usize..16).zip(heightmap.rows_mut().into_iter().skip(first_row)) {
        let Some(cells) = row
            .as_slice_mut()
            .and_then(|row| row.get_mut(first_col..last_col))
        else {
            return false;
        };
        for (cell, &raw) in cells.iter_mut().zip(values.iter().skip(in_x).step_by(16)) {
            // Fits: checked above.
            *cell = i32::try_from(raw).unwrap_or(0).wrapping_add(y_begin);
        }
    }
    true
}

/// The layout of Minecraft's packed arrays of fixed-width unsigned values in 64-bit longs
/// (entries do not span longs).
#[derive(Debug, Clone, Copy)]
struct BitLayout {
    bits_per_entry: u32,
    entries_per_long: usize,
}

impl BitLayout {
    /// The layout of `logical_size` entries of `bits_per_entry` bits, checked against `longs`.
    fn new(
        bits_per_entry: usize,
        logical_size: usize,
        longs: &[i64],
    ) -> Result<Self, WorldSliceError> {
        let entries_per_long = 64_usize
            .checked_div(bits_per_entry)
            .filter(|&entries| entries > 0)
            .ok_or_else(|| invalid(format!("invalid bits per entry: {bits_per_entry}")))?;
        let expected = logical_size.div_ceil(entries_per_long);
        if longs.len() != expected {
            return Err(invalid(format!(
                "Invalid data length: got {} but expected {expected}",
                longs.len()
            )));
        }
        Ok(Self {
            bits_per_entry: u32::try_from(bits_per_entry).or_overflow()?,
            entries_per_long,
        })
    }

    /// Writes the entries of `longs` in order into `out` (entries past the data are left as
    /// they are).
    fn unpack_into(self, longs: &[i64], out: &mut [u64]) {
        let mask = 1_u64
            .checked_shl(self.bits_per_entry)
            .map_or(u64::MAX, |bit| bit.wrapping_sub(1));
        let mut slots = out.iter_mut();
        for &long in longs {
            let mut rest = u64::from_ne_bytes(long.to_ne_bytes());
            for slot in slots.by_ref().take(self.entries_per_long) {
                *slot = rest & mask;
                rest = rest.checked_shr(self.bits_per_entry).unwrap_or(0);
            }
        }
    }

    /// Writes the entries of `longs` in order into `out` as `u16`s (entries past the data are
    /// left as they are). Returns the largest entry written (0 if none).
    ///
    /// # Errors
    ///
    /// Overflow if an entry does not fit in a `u16`.
    fn unpack_u16_into(self, longs: &[i64], out: &mut [u16]) -> Result<u16, OverflowError> {
        let mask = 1_u64
            .checked_shl(self.bits_per_entry)
            .map_or(u64::MAX, |bit| bit.wrapping_sub(1));
        let mut largest = 0_u64;
        let mut slots = out.iter_mut();
        for &long in longs {
            let mut rest = u64::from_ne_bytes(long.to_ne_bytes());
            for slot in slots.by_ref().take(self.entries_per_long) {
                let value = rest & mask;
                largest = largest.max(value);
                // Truncation is caught below: `largest` is checked once, after the loop.
                *slot = u16::try_from(value).unwrap_or(u16::MAX);
                rest = rest.checked_shr(self.bits_per_entry).unwrap_or(0);
            }
        }
        Ok(u16::try_from(largest)?)
    }

    /// The entry at `index` of `longs`.
    fn get(self, longs: &[i64], index: usize) -> Result<usize, OverflowError> {
        // An empty array belongs to a palette with a single value.
        let long_index = index.checked_div(self.entries_per_long).or_overflow()?;
        let Some(&long) = longs.get(long_index) else {
            return Ok(0);
        };
        let in_long = index.checked_rem(self.entries_per_long).or_overflow()?;
        let shift = u32::try_from(in_long)?.try_mul(self.bits_per_entry)?;
        // `bits_per_entry` is at most 64; a 64-bit mask is all ones.
        let mask = 1_u64
            .checked_shl(self.bits_per_entry)
            .map_or(u64::MAX, |bit| bit.wrapping_sub(1));
        let value = u64::from_ne_bytes(long.to_ne_bytes())
            .checked_shr(shift)
            .or_overflow()?
            & mask;
        Ok(usize::try_from(value)?)
    }
}

/// A packed array with its own copy of the longs.
#[derive(Debug, Clone)]
struct BitArray {
    layout: BitLayout,
    longs: Vec<i64>,
}

impl BitArray {
    fn new(
        bits_per_entry: usize,
        logical_size: usize,
        longs: &[i64],
    ) -> Result<Self, WorldSliceError> {
        Ok(Self {
            layout: BitLayout::new(bits_per_entry, logical_size, longs)?,
            longs: longs.to_vec(),
        })
    }

    fn get(&self, index: usize) -> Result<usize, OverflowError> {
        self.layout.get(&self.longs, index)
    }
}

/// `ceil(log2(n))` for `n >= 1`.
fn ceil_log2(n: usize) -> usize {
    // Exact for `n >= 1`: `n - 1` does not underflow, and `leading_zeros` is at most `BITS`.
    let bits = usize::BITS.saturating_sub(n.saturating_sub(1).leading_zeros());
    usize::try_from(bits).unwrap_or(0)
}

/// Where a section's palettes are in the slice's NBT, as entry and item indices (validated when
/// the slice is built; the NBT is not modified afterwards). Indexing instead of cloning the
/// palettes keeps `from_nbt` from copying every palette entry.
#[derive(Debug, Clone, Copy)]
struct PalettePaths {
    /// Index of the chunk in the `Chunks` list.
    chunk: usize,
    /// Entry index of `sections` in the chunk.
    sections_entry: usize,
    /// Index of the section in `sections`.
    section: usize,
    /// Entry indices of `block_states` in the section and of `palette` in it.
    block: (usize, usize),
}

/// A block palette entry, converted.
#[derive(Debug, Clone)]
enum PaletteBlock {
    Block(Block),
    /// Not a compound tag: read as unloaded (`minecraft:void_air`), like GDPC.
    NotCompound,
    /// A compound without a string `Name`.
    Nameless,
}

/// A 16x16x16 chunk section.
#[derive(Debug, Clone)]
struct ChunkSection {
    paths: PalettePaths,
    /// A copy of the block palette, made on the first lookup in this section (sections that
    /// are never read are never copied; read ones skip the walk through the NBT).
    block_palette: OnceLock<Vec<Tag>>,
    /// The block palette as blocks, made on the first block lookup in this section: a lookup
    /// then clones a block (reference counts) instead of building one from NBT.
    palette_blocks: OnceLock<Vec<PaletteBlock>>,
    /// The block state indices' layout, and the entry index of `data` in `block_states` (the
    /// long array is validated when the slice is built).
    block_states: Option<(BitLayout, usize)>,
    /// A copy of the block state indices' long array, made on the first lookup in this section,
    /// like `block_palette`: sections never read are never copied.
    block_state_longs: OnceLock<Vec<i64>>,
    /// The biome palette's IDs (`""` for a non-string entry). Biome palettes are short, so they
    /// are copied: cheaper lookups than following [`PalettePaths`].
    biome_palette: Vec<String>,
    biomes: Option<BitArray>,
}

impl ChunkSection {
    /// The palette at `(compound entry, palette entry)` in this section of `chunks`.
    fn palette<'a>(&self, chunks: &'a [Tag], (compound, palette): (usize, usize)) -> &'a [Tag] {
        let paths = &self.paths;
        chunks
            .get(paths.chunk)
            .and_then(Tag::as_compound)
            .and_then(|chunk| chunk.entry(paths.sections_entry))
            .and_then(Tag::as_list)
            .and_then(|sections| sections.items.get(paths.section))
            .and_then(Tag::as_compound)
            .and_then(|section| section.entry(compound))
            .and_then(Tag::as_compound)
            .and_then(|compound| compound.entry(palette))
            .and_then(Tag::as_list)
            .map_or(&[], |list| list.items.as_slice())
    }

    /// The block state indices' long array in `chunks` (empty if absent).
    fn block_state_data<'a>(&self, chunks: &'a [Tag], data_entry: usize) -> &'a [i64] {
        let paths = &self.paths;
        chunks
            .get(paths.chunk)
            .and_then(Tag::as_compound)
            .and_then(|chunk| chunk.entry(paths.sections_entry))
            .and_then(Tag::as_list)
            .and_then(|sections| sections.items.get(paths.section))
            .and_then(Tag::as_compound)
            .and_then(|section| section.entry(paths.block.0))
            .and_then(Tag::as_compound)
            .and_then(|states| states.entry(data_entry))
            .and_then(Tag::as_long_array)
            .unwrap_or_default()
    }

    /// The block state palette index at `index` (0 without data: a single-entry palette).
    fn block_state_index(&self, chunks: &[Tag], index: usize) -> Result<usize, OverflowError> {
        let Some((layout, data_entry)) = &self.block_states else {
            return Ok(0);
        };
        let longs = self
            .block_state_longs
            .get_or_init(|| self.block_state_data(chunks, *data_entry).to_vec());
        layout.get(longs, index)
    }

    fn block_state_tag(
        &self,
        chunks: &[Tag],
        index: usize,
    ) -> Result<Option<&Compound>, WorldSliceError> {
        let palette_index = self.block_state_index(chunks, index)?;
        let tag = self
            .block_palette
            .get_or_init(|| self.palette(chunks, self.paths.block).to_vec())
            .get(palette_index)
            .ok_or_else(|| invalid(format!("block palette index {palette_index} out of range")))?;
        Ok(tag.as_compound())
    }

    /// The palette entry at `index` as a block.
    fn block(&self, chunks: &[Tag], index: usize) -> Result<&PaletteBlock, WorldSliceError> {
        let palette_index = self.block_state_index(chunks, index)?;
        self.palette_blocks
            .get_or_init(|| {
                self.palette(chunks, self.paths.block)
                    .iter()
                    .map(|tag| {
                        tag.as_compound()
                            .map_or(PaletteBlock::NotCompound, |state| {
                                Block::from_block_state_tag(state, None)
                                    .map_or(PaletteBlock::Nameless, PaletteBlock::Block)
                            })
                    })
                    .collect()
            })
            .get(palette_index)
            .ok_or_else(|| invalid(format!("block palette index {palette_index} out of range")))
    }

    fn biome(&self, index: usize) -> Result<&str, WorldSliceError> {
        let palette_index = match &self.biomes {
            Some(bits) => bits.get(index)?,
            None => 0,
        };
        let biome = self
            .biome_palette
            .get(palette_index)
            .ok_or_else(|| invalid(format!("biome palette index {palette_index} out of range")))?;
        Ok(biome)
    }

    /// The biomes of this section's 4x4x4 groups with the number of groups of each, in the order
    /// they are first found (groups in `loop_3d` order).
    fn biome_counts(&self) -> Result<Vec<(&str, usize)>, WorldSliceError> {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for group in loop_3d(IVec3::ZERO, IVec3::splat(4)) {
            let biome = self.biome(biome_group_index(group)?)?;
            match counts.iter_mut().find(|(b, _)| *b == biome) {
                Some((_, count)) => *count = count.try_add(1)?,
                None => counts.push((biome, 1)),
            }
        }
        Ok(counts)
    }
}

/// The number of blocks in a chunk section.
pub const SECTION_VOLUME: usize = 16 * 16 * 16;

/// One loaded 16x16x16 chunk section of a [`WorldSlice`], for scanning blocks in bulk (GDRC
/// addition, see [`WorldSlice::sections`]).
///
/// A section stores its blocks as indices into its palette of block state tags. Classify each
/// palette entry once, then go through the indices: cheaper than a lookup per block.
#[derive(Debug, Clone, Copy)]
pub struct Section<'a> {
    origin: IVec3,
    stored: &'a ChunkSection,
    chunks: &'a [Tag],
}

impl<'a> Section<'a> {
    /// The global position of the section's lowest corner (each coordinate a multiple of 16).
    #[must_use]
    pub const fn origin(&self) -> IVec3 {
        self.origin
    }

    /// The block state palette, as in the NBT: compound tags with a `Name` and optional
    /// `Properties`. An entry that is not a compound reads as unloaded in
    /// [`WorldSlice::get_block_state_tag_global`] (`None`).
    #[must_use]
    pub fn palette(&self) -> &'a [Tag] {
        self.stored.palette(self.chunks, self.stored.paths.block)
    }

    /// Writes the section's palette indices into `indices`, in storage order: index
    /// `y * 256 + z * 16 + x` holds the block at `origin + (x, y, z)`. Every index is in range
    /// of [`palette`](Self::palette).
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is corrupt (a palette index out of range), as the
    /// per-block lookups would for that block.
    pub fn block_indices(
        &self,
        indices: &mut [u16; SECTION_VOLUME],
    ) -> Result<(), WorldSliceError> {
        let palette_len = self.palette().len();
        let largest = if let Some((layout, data_entry)) = &self.stored.block_states {
            let longs = self.stored.block_state_data(self.chunks, *data_entry);
            layout
                .unpack_u16_into(longs, indices)
                .map_err(|_| invalid("block palette index out of range"))?
        } else {
            // No data: a single-entry palette.
            indices.fill(0);
            0
        };
        if usize::from(largest) >= palette_len {
            return Err(invalid(format!(
                "block palette index {largest} out of range"
            )));
        }
        Ok(())
    }
}

/// A snapshot of the blocks, biomes and heightmaps in a rectangular part of the world, loaded
/// from the GDMC HTTP interface in one request.
///
/// Lookups take local positions (relative to [`rect`](Self::rect)'s offset, with an absolute y)
/// or global positions (the `_global` methods). All chunks that overlap the rect are loaded, so
/// lookups also work outside the rect as long as the chunk was loaded (as in GDPC).
#[derive(Debug, Clone)]
pub struct WorldSlice {
    rect: Rect,
    chunk_rect: Rect,
    nbt: NbtFile,
    /// Entry index of `Chunks` in the NBT root.
    chunks_entry: usize,
    heightmaps: Vec<(String, Array2<i32>)>,
    /// Per loaded chunk (index `z * chunk_rect.size.x + x`), its sections sorted by y index.
    sections: Vec<Vec<(i32, ChunkSection)>>,
    block_entities: PositionMap<Compound>,
    y_begin: i32,
    y_size: i32,
    y_end: i32,
}

impl fmt::Display for WorldSlice {
    /// GDPC's `repr`, such as `WorldSliceRect((0, 0), (16, 16))`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WorldSlice{}", self.rect)
    }
}

/// The chunk containing block coordinate `v` (GDPC: `v >> 4`).
const fn chunk_of(v: i32) -> i32 {
    v.div_euclid(16)
}

/// The chunks that `rect` overlaps.
fn chunk_rect_of(rect: Rect) -> Result<Rect, OverflowError> {
    let last = rect.last()?;
    let offset = IVec2::new(chunk_of(rect.offset.x), chunk_of(rect.offset.y));
    let last_chunk = IVec2::new(chunk_of(last.x), chunk_of(last.y));
    Ok(Rect::new(
        offset,
        last_chunk.try_sub(offset)?.try_add(IVec2::ONE)?,
    ))
}

/// The index of `position` in its 16x16x16 chunk section: y, then z, then x.
fn section_index(position: IVec3) -> Result<usize, OverflowError> {
    let local = |v: i32| usize::try_from(v.rem_euclid(16)).or_overflow();
    local(position.y)?
        .try_mul(256)?
        .try_add(local(position.z)?.try_mul(16)?)?
        .try_add(local(position.x)?)
}

/// The index of the 4x4x4 biome group at `group` (each component in `0..4`): y, then z, then x.
fn biome_group_index(group: IVec3) -> Result<usize, OverflowError> {
    let component = |v: i32| usize::try_from(v).or_overflow();
    component(group.y)?
        .try_mul(16)?
        .try_add(component(group.z)?.try_mul(4)?)?
        .try_add(component(group.x)?)
}

impl WorldSlice {
    /// Loads the slice covering `rect` from the interface.
    ///
    /// `heightmap_types` defaults to [`DEFAULT_HEIGHTMAP_TYPES`].
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails, the chunk data is malformed, or `rect` has a
    /// negative size.
    pub fn new(
        client: &Client,
        rect: Rect,
        dimension: Option<&str>,
        heightmap_types: Option<&[&str]>,
    ) -> Result<Self, WorldSliceError> {
        let chunk_rect = chunk_rect_of(rect)?;
        let bytes = client.get_chunks_bytes(chunk_rect.offset, Some(chunk_rect.size), dimension)?;
        Self::from_nbt(rect, NbtFile::from_bytes(&bytes)?, heightmap_types)
    }

    /// Builds the slice covering `rect` from chunk data in the GDMC HTTP interface's format (an
    /// NBT file with a `Chunks` list covering the chunks that overlap `rect`, x fastest), as
    /// returned by [`Client::get_chunks_bytes`]. GDRC addition, for offline use.
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is malformed or `rect` has a negative size.
    pub fn from_nbt(
        rect: Rect,
        nbt: NbtFile,
        heightmap_types: Option<&[&str]>,
    ) -> Result<Self, WorldSliceError> {
        let heightmap_types = heightmap_types.unwrap_or(&DEFAULT_HEIGHTMAP_TYPES);
        let chunk_rect = chunk_rect_of(rect)?;
        let chunks_entry = nbt.root.position("Chunks");
        let chunks = chunks_entry
            .and_then(|entry| nbt.root.entry(entry))
            .and_then(Tag::as_list)
            .ok_or_else(|| invalid("missing Chunks list"))?;
        let first_chunk = chunks
            .items
            .first()
            .and_then(Tag::as_compound)
            .ok_or_else(|| invalid("no chunks"))?;
        let y_begin = int_tag(first_chunk, "yPos")?.try_mul(16)?;
        let section_count = list_tag(first_chunk, "sections")?.items.len();
        let y_size = i32::try_from(section_count)
            .map_err(|_| invalid("too many sections"))?
            .try_mul(16)?;
        let y_end = y_begin.try_add(y_size)?;

        let size = |n: i32| usize::try_from(n).map_err(|_| WorldSliceError::NegativeRectSize(rect));
        let shape = (size(rect.size.x)?, size(rect.size.y)?);
        let mut heightmaps: Vec<(String, Array2<i32>)> = Vec::new();
        for &name in heightmap_types {
            if !heightmaps.iter().any(|(existing, _)| existing == name) {
                heightmaps.push((name.to_owned(), Array2::zeros(shape)));
            }
        }

        let mut slice = Self {
            rect,
            chunk_rect,
            heightmaps,
            chunks_entry: chunks_entry.unwrap_or(0),
            sections: Vec::new(),
            block_entities: PositionMap::default(),
            y_begin,
            y_size,
            y_end,
            nbt: NbtFile {
                name: String::new(),
                root: Compound::new(),
            },
        };
        let in_chunk_rect_offset =
            IVec2::new(rect.offset.x.rem_euclid(16), rect.offset.y.rem_euclid(16));
        for chunk_position in loop_2d(IVec2::ZERO, chunk_rect.size) {
            let flat = chunk_position
                .y
                .try_mul(chunk_rect.size.x)?
                .try_add(chunk_position.x)?;
            let chunk_index = usize::try_from(flat).map_err(|_| invalid("negative chunk index"))?;
            if slice.sections.len() <= chunk_index {
                slice
                    .sections
                    .resize_with(chunk_index.saturating_add(1), Vec::new);
            }
            let chunk = chunks
                .items
                .get(chunk_index)
                .and_then(Tag::as_compound)
                .ok_or_else(|| invalid(format!("missing chunk {chunk_index}")))?;
            slice.read_heightmaps(chunk, chunk_position, in_chunk_rect_offset, heightmap_types)?;
            slice.read_sections(chunk, chunk_index)?;
            slice.read_block_entities(chunk)?;
        }
        slice.nbt = nbt;
        Ok(slice)
    }

    fn read_heightmaps(
        &mut self,
        chunk: &Compound,
        chunk_position: IVec2,
        in_chunk_rect_offset: IVec2,
        heightmap_types: &[&str],
    ) -> Result<(), WorldSliceError> {
        let heightmaps_tag = compound_tag(chunk, "Heightmaps")?;
        // GDPC uses ceil(log2(ySize)); Minecraft uses ceil(log2(ySize + 1)).
        let bits = ceil_log2(usize::try_from(self.y_size).unwrap_or(0)).max(1);
        let chunk_origin = chunk_position
            .try_mul(IVec2::splat(16))?
            .try_sub(in_chunk_rect_offset)?;
        for &name in heightmap_types {
            let raw = heightmaps_tag
                .get(name)
                .and_then(Tag::as_long_array)
                .ok_or_else(|| invalid(format!("missing heightmap {name}")))?;
            let layout = BitLayout::new(bits, 16 * 16, raw)?;
            let y_begin = self.y_begin;
            let Some((_, heightmap)) = self.heightmaps.iter_mut().find(|(n, _)| n == name) else {
                continue;
            };
            let mut values = [0_u64; 16 * 16];
            layout.unpack_into(raw, &mut values);
            // numpy indexing: negative indices wrap, others out of range are skipped. Any
            // coordinate overflow fails, as every (x, z) pair is visited.
            let mut rows = [None; 16];
            let mut cols = [None; 16];
            for (offset, (row, col)) in (0_i32..).zip(rows.iter_mut().zip(cols.iter_mut())) {
                *row = numpy_index(chunk_origin.x.try_add(offset)?, heightmap.nrows());
                *col = numpy_index(chunk_origin.y.try_add(offset)?, heightmap.ncols());
            }
            if write_heightmap_chunk_fast(heightmap, &rows, &cols, &values, bits, y_begin) {
                continue;
            }
            // x outer, z inner (as GDPC's loop): wrapped indices may hit a cell twice.
            for (in_x, row) in rows.iter().enumerate() {
                let Some(x) = *row else { continue };
                for (in_z, col) in cols.iter().enumerate() {
                    let Some(z) = *col else { continue };
                    let index = in_z.try_mul(16)?.try_add(in_x)?;
                    let raw_value = values.get(index).copied().unwrap_or(0);
                    let value = i32::try_from(raw_value).or_overflow()?;
                    if let Some(cell) = heightmap.get_mut([x, z]) {
                        *cell = value.try_add(y_begin)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn read_sections(
        &mut self,
        chunk: &Compound,
        chunk_index: usize,
    ) -> Result<(), WorldSliceError> {
        let (sections_entry, sections) = indexed(chunk, "sections", Tag::as_list)
            .ok_or_else(|| invalid("missing list sections"))?;
        for (section_index, section) in sections.items.iter().enumerate() {
            let section = section
                .as_compound()
                .ok_or_else(|| invalid("section is not a compound"))?;
            let y = int_tag(section, "Y")?;
            let Some((states_entry, states)) = indexed(section, "block_states", Tag::as_compound)
            else {
                continue;
            };
            if states.is_empty() {
                continue;
            }
            let (block_palette_entry, block_palette) = indexed(states, "palette", Tag::as_list)
                .ok_or_else(|| invalid("missing list palette"))?;
            let block_states = match indexed(states, "data", Tag::as_long_array) {
                Some((data_entry, data)) => Some((
                    BitLayout::new(palette_bits(block_palette.items.len(), 4)?, 4096, data)?,
                    data_entry,
                )),
                None => None,
            };
            let biomes_tag = compound_tag(section, "biomes")?;
            let biome_palette = list_tag(biomes_tag, "palette")?;
            let biomes = match biomes_tag.get("data").and_then(Tag::as_long_array) {
                Some(data) => Some(BitArray::new(
                    palette_bits(biome_palette.items.len(), 1)?,
                    64,
                    data,
                )?),
                None => None,
            };
            let section = ChunkSection {
                paths: PalettePaths {
                    chunk: chunk_index,
                    sections_entry,
                    section: section_index,
                    block: (states_entry, block_palette_entry),
                },
                block_palette: OnceLock::new(),
                palette_blocks: OnceLock::new(),
                block_states,
                block_state_longs: OnceLock::new(),
                biome_palette: biome_palette
                    .items
                    .iter()
                    .map(|tag| tag.as_str().unwrap_or_default().to_owned())
                    .collect(),
                biomes,
            };
            let Some(chunk_sections) = self.sections.get_mut(chunk_index) else {
                continue;
            };
            // A repeated y replaces the earlier section, like a map insert.
            match chunk_sections.binary_search_by_key(&y, |&(section_y, _)| section_y) {
                Ok(existing) => {
                    if let Some(slot) = chunk_sections.get_mut(existing) {
                        slot.1 = section;
                    }
                }
                Err(insert_at) => chunk_sections.insert(insert_at, (y, section)),
            }
        }
        Ok(())
    }

    fn read_block_entities(&mut self, chunk: &Compound) -> Result<(), WorldSliceError> {
        let Some(entities) = chunk.get("block_entities").and_then(Tag::as_list) else {
            return Ok(());
        };
        for entity in &entities.items {
            let entity = entity
                .as_compound()
                .ok_or_else(|| invalid("block entity is not a compound"))?;
            let position = IVec3::new(
                int_tag(entity, "x")?,
                int_tag(entity, "y")?,
                int_tag(entity, "z")?,
            );
            self.block_entities.insert(position, entity.clone());
        }
        Ok(())
    }

    /// The rect of block coordinates this slice covers.
    #[must_use]
    pub const fn rect(&self) -> Rect {
        self.rect
    }

    /// The rect of chunk coordinates this slice covers.
    #[must_use]
    pub const fn chunk_rect(&self) -> Rect {
        self.chunk_rect
    }

    /// The minimum block y coordinate.
    #[must_use]
    pub const fn y_begin(&self) -> i32 {
        self.y_begin
    }

    /// The maximum block y coordinate (exclusive): the build height plus one.
    #[must_use]
    pub const fn y_end(&self) -> i32 {
        self.y_end
    }

    /// The number of blocks along y.
    #[must_use]
    pub const fn y_size(&self) -> i32 {
        self.y_size
    }

    /// The box of block coordinates this slice covers (GDPC: `box`).
    #[must_use]
    pub const fn bounding_box(&self) -> Box {
        self.rect.to_box(self.y_begin, self.y_size)
    }

    /// The parsed chunk NBT, as described in the GDMC HTTP interface API.
    #[must_use]
    pub const fn nbt(&self) -> &NbtFile {
        &self.nbt
    }

    /// The heightmaps, by type, in the order they were requested. Each is indexed `[x, z]`
    /// (local) and holds absolute y values.
    #[must_use]
    pub fn heightmaps(&self) -> &[(String, Array2<i32>)] {
        &self.heightmaps
    }

    /// The heightmap of type `name`.
    #[must_use]
    pub fn heightmap(&self, name: &str) -> Option<&Array2<i32>> {
        self.heightmaps
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, heightmap)| heightmap)
    }

    /// The local position of the chunk section that contains the global `block_position`
    /// (with the section's absolute y index).
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn get_chunk_section_position_global(
        &self,
        block_position: IVec3,
    ) -> Result<IVec3, OverflowError> {
        let section = IVec3::new(
            chunk_of(block_position.x),
            chunk_of(block_position.y),
            chunk_of(block_position.z),
        );
        section.try_sub(add_y(self.chunk_rect.offset, 0))
    }

    /// The local position of the chunk section that contains the local `block_position`.
    ///
    /// # Errors
    ///
    /// Overflow if the result overflows.
    pub fn get_chunk_section_position(
        &self,
        block_position: IVec3,
    ) -> Result<IVec3, OverflowError> {
        self.get_chunk_section_position_global(self.to_global(block_position)?)
    }

    /// The items of the NBT's `Chunks` list, which the sections' palette paths index.
    fn chunk_tags(&self) -> &[Tag] {
        self.nbt
            .root
            .entry(self.chunks_entry)
            .and_then(Tag::as_list)
            .map_or(&[], |chunks| chunks.items.as_slice())
    }

    fn to_global(&self, position: IVec3) -> Result<IVec3, OverflowError> {
        position.try_add(add_y(self.rect.offset, 0))
    }

    fn chunk_section_global(
        &self,
        block_position: IVec3,
    ) -> Result<Option<&ChunkSection>, OverflowError> {
        let section_position = self.get_chunk_section_position_global(block_position)?;
        let size = self.chunk_rect.size;
        if !(0..size.x).contains(&section_position.x) || !(0..size.y).contains(&section_position.z)
        {
            return Ok(None);
        }
        // Both in range above, so non-negative and within the grid.
        let flat = section_position
            .z
            .try_mul(size.x)?
            .try_add(section_position.x)?;
        let Some(chunk_sections) = usize::try_from(flat)
            .ok()
            .and_then(|index| self.sections.get(index))
        else {
            return Ok(None);
        };
        Ok(chunk_sections
            .binary_search_by_key(&section_position.y, |&(section_y, _)| section_y)
            .ok()
            .and_then(|index| chunk_sections.get(index))
            .map(|(_, section)| section))
    }

    /// The loaded chunk sections, for scanning blocks in bulk (GDRC addition): chunk by chunk
    /// (z, then x, over [`chunk_rect`](Self::chunk_rect)), each chunk's sections from the bottom
    /// up. Covers exactly the blocks for which
    /// [`get_block_state_tag_global`](Self::get_block_state_tag_global) does not return
    /// `Ok(None)` for being unloaded, including those of loaded chunks outside [`rect`](Self::rect).
    ///
    /// ```
    /// # use gdrc::world_slice::{SECTION_VOLUME, WorldSlice};
    /// # fn count_air(slice: &WorldSlice) -> Result<usize, gdrc::world_slice::WorldSliceError> {
    /// let mut indices = [0_u16; SECTION_VOLUME];
    /// let mut air = 0;
    /// for section in slice.sections() {
    ///     // Classify the palette once, then count indices.
    ///     let is_air: Vec<bool> = section
    ///         .palette()
    ///         .iter()
    ///         .map(|tag| {
    ///             let name = tag.as_compound().and_then(|state| state.get("Name"));
    ///             matches!(name.and_then(|name| name.as_str()), Some("minecraft:air"))
    ///         })
    ///         .collect();
    ///     section.block_indices(&mut indices)?;
    ///     air += indices.iter().filter(|&&index| is_air[usize::from(index)]).count();
    /// }
    /// # Ok(air)
    /// # }
    /// ```
    pub fn sections(&self) -> impl Iterator<Item = Section<'_>> {
        let chunks = self.chunk_tags();
        let width = usize::try_from(self.chunk_rect.size.x).unwrap_or(0).max(1);
        let offset = self.chunk_rect.offset;
        (0_usize..)
            .zip(&self.sections)
            .flat_map(move |(chunk_index, chunk_sections)| {
                // Chunk coordinates are within the rect's, so their block origins fit in an
                // `i32`; a section y whose origin overflows has no block a position can reach.
                let chunk_x = i32::try_from(chunk_index.checked_rem(width).unwrap_or(0)).ok();
                let chunk_z = i32::try_from(chunk_index.checked_div(width).unwrap_or(0)).ok();
                chunk_sections.iter().filter_map(move |(y, section)| {
                    let origin = IVec3::new(
                        offset.x.checked_add(chunk_x?)?,
                        *y,
                        offset.y.checked_add(chunk_z?)?,
                    )
                    .try_mul(IVec3::splat(16))
                    .ok()?;
                    Some(Section {
                        origin,
                        stored: section,
                        chunks,
                    })
                })
            })
    }

    /// The block state compound tag at global `position`, or `None` if it is not loaded.
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is corrupt (a palette index out of range).
    pub fn get_block_state_tag_global(
        &self,
        position: IVec3,
    ) -> Result<Option<&Compound>, WorldSliceError> {
        let Some(section) = self.chunk_section_global(position)? else {
            return Ok(None);
        };
        section.block_state_tag(self.chunk_tags(), section_index(position)?)
    }

    /// The block state compound tag at local `position`, or `None` if it is not loaded.
    ///
    /// # Errors
    ///
    /// See [`get_block_state_tag_global`](Self::get_block_state_tag_global).
    pub fn get_block_state_tag(
        &self,
        position: IVec3,
    ) -> Result<Option<&Compound>, WorldSliceError> {
        self.get_block_state_tag_global(self.to_global(position)?)
    }

    /// The block at global `position`, or `minecraft:void_air` if it is not loaded.
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is corrupt (a palette index out of range, or a palette
    /// entry without a `Name`).
    pub fn get_block_global(&self, position: IVec3) -> Result<Block, WorldSliceError> {
        let Some(section) = self.chunk_section_global(position)? else {
            return Ok(Block::new("minecraft:void_air"));
        };
        match section.block(self.chunk_tags(), section_index(position)?)? {
            PaletteBlock::Block(block) => {
                let mut block = block.clone();
                if let Some(entity) = self.block_entities.get(&position) {
                    block.data = Some(block_entity_snbt(entity));
                }
                Ok(block)
            }
            PaletteBlock::NotCompound => Ok(Block::new("minecraft:void_air")),
            PaletteBlock::Nameless => Err(invalid("block palette entry without a Name")),
        }
    }

    /// The block at local `position`, or `minecraft:void_air` if it is not loaded.
    ///
    /// # Errors
    ///
    /// See [`get_block_global`](Self::get_block_global).
    pub fn get_block(&self, position: IVec3) -> Result<Block, WorldSliceError> {
        self.get_block_global(self.to_global(position)?)
    }

    /// The biome ID at global `position`, or `""` if it is not loaded.
    ///
    /// Minecraft stores biomes per 4x4x4 group; this returns the biome of `position`'s group.
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is corrupt (a palette index out of range).
    pub fn get_biome_global(&self, position: IVec3) -> Result<String, WorldSliceError> {
        self.biome_str_global(position).map(str::to_owned)
    }

    /// The biome ID at local `position`, or `""` if it is not loaded.
    ///
    /// # Errors
    ///
    /// See [`get_biome_global`](Self::get_biome_global).
    pub fn get_biome(&self, position: IVec3) -> Result<String, WorldSliceError> {
        self.get_biome_global(self.to_global(position)?)
    }

    /// Like [`get_biome_global`](Self::get_biome_global), borrowing the biome ID from the slice
    /// instead of allocating a `String` (not in GDPC).
    ///
    /// # Errors
    ///
    /// See [`get_biome_global`](Self::get_biome_global).
    pub fn biome_str_global(&self, position: IVec3) -> Result<&str, WorldSliceError> {
        let Some(section) = self.chunk_section_global(position)? else {
            return Ok("");
        };
        let group = |v: i32| v.rem_euclid(16).div_euclid(4);
        let index = biome_group_index(IVec3::new(
            group(position.x),
            group(position.y),
            group(position.z),
        ))?;
        section.biome(index)
    }

    /// Like [`get_biome`](Self::get_biome), borrowing the biome ID from the slice instead of
    /// allocating a `String` (not in GDPC).
    ///
    /// # Errors
    ///
    /// See [`get_biome_global`](Self::get_biome_global).
    pub fn biome_str(&self, position: IVec3) -> Result<&str, WorldSliceError> {
        self.biome_str_global(self.to_global(position)?)
    }

    /// The biomes in the chunk section containing global `position`, with the number of 4x4x4
    /// groups of each, in the order they are first found; `None` if it is not loaded.
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is corrupt.
    pub fn get_biome_counts_in_chunk_global(
        &self,
        position: IVec3,
    ) -> Result<Option<Vec<(String, usize)>>, WorldSliceError> {
        let Some(section) = self.chunk_section_global(position)? else {
            return Ok(None);
        };
        Ok(Some(
            section
                .biome_counts()?
                .into_iter()
                .map(|(biome, count)| (biome.to_owned(), count))
                .collect(),
        ))
    }

    /// The biome counts in the chunk section containing local `position`.
    ///
    /// # Errors
    ///
    /// See [`get_biome_counts_in_chunk_global`](Self::get_biome_counts_in_chunk_global).
    pub fn get_biome_counts_in_chunk(
        &self,
        position: IVec3,
    ) -> Result<Option<Vec<(String, usize)>>, WorldSliceError> {
        self.get_biome_counts_in_chunk_global(self.to_global(position)?)
    }

    /// The most common biome in the chunk section containing global `position` (the first one
    /// found on a tie), or `None` if it is not loaded.
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is corrupt.
    pub fn get_primary_biome_in_chunk_global(
        &self,
        position: IVec3,
    ) -> Result<Option<String>, WorldSliceError> {
        let Some(section) = self.chunk_section_global(position)? else {
            return Ok(None);
        };
        let counts = section.biome_counts()?;
        let Some(max) = counts.iter().map(|(_, count)| *count).max() else {
            return Ok(None);
        };
        Ok(counts
            .into_iter()
            .find(|(_, count)| *count == max)
            .map(|(biome, _)| biome.to_owned()))
    }

    /// The most common biome in the chunk section containing local `position`.
    ///
    /// # Errors
    ///
    /// See [`get_primary_biome_in_chunk_global`](Self::get_primary_biome_in_chunk_global).
    pub fn get_primary_biome_in_chunk(
        &self,
        position: IVec3,
    ) -> Result<Option<String>, WorldSliceError> {
        self.get_primary_biome_in_chunk_global(self.to_global(position)?)
    }
}

/// numpy's handling of one index into an axis of length `len`.
pub(crate) fn numpy_index(index: i32, len: usize) -> Option<usize> {
    let len = i64::try_from(len).ok()?;
    let index = i64::from(index);
    let index = if index < 0 {
        index.checked_add(len)?
    } else {
        index
    };
    if (0..len).contains(&index) {
        usize::try_from(index).ok()
    } else {
        None
    }
}

/// Bits per palette index: `max(minimum, ceil(log2(palette_len)))`.
fn palette_bits(palette_len: usize, minimum: usize) -> Result<usize, WorldSliceError> {
    if palette_len == 0 {
        return Err(invalid("empty palette"));
    }
    Ok(ceil_log2(palette_len).max(minimum))
}

/// The entry index and value of the first tag named `name`, if it has the type `as_type` selects.
fn indexed<'a, T: ?Sized>(
    compound: &'a Compound,
    name: &str,
    as_type: impl FnOnce(&'a Tag) -> Option<&'a T>,
) -> Option<(usize, &'a T)> {
    let entry = compound.position(name)?;
    Some((entry, as_type(compound.entry(entry)?)?))
}

fn int_tag(compound: &Compound, name: &str) -> Result<i32, WorldSliceError> {
    compound
        .get(name)
        .and_then(Tag::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| invalid(format!("missing integer tag {name}")))
}

fn list_tag<'a>(
    compound: &'a Compound,
    name: &str,
) -> Result<&'a crate::nbt::List, WorldSliceError> {
    compound
        .get(name)
        .and_then(Tag::as_list)
        .ok_or_else(|| invalid(format!("missing list {name}")))
}

fn compound_tag<'a>(compound: &'a Compound, name: &str) -> Result<&'a Compound, WorldSliceError> {
    compound
        .get(name)
        .and_then(Tag::as_compound)
        .ok_or_else(|| invalid(format!("missing compound {name}")))
}
