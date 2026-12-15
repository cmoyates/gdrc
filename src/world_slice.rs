//! The [`WorldSlice`] type, a snapshot of part of the world (port of `gdpc.world_slice`).
//!
//! Chunk format: <https://minecraft.wiki/Chunk_format>.

use std::collections::HashMap;
use std::fmt;

use glam::{IVec2, IVec3};
use ndarray::Array2;
use thiserror::Error;

use crate::block::Block;
use crate::interface::{Client, InterfaceError};
use crate::nbt::{Compound, NbtError, NbtFile, Tag};
use crate::vector_tools::{Box, Rect, add_y, loop_2d, loop_3d, python_mod, true_mod_2d};

/// The heightmaps loaded when no types are given.
pub const DEFAULT_HEIGHTMAP_TYPES: [&str; 4] = [
    "MOTION_BLOCKING",
    "MOTION_BLOCKING_NO_LEAVES",
    "OCEAN_FLOOR",
    "WORLD_SURFACE",
];

/// An error loading a [`WorldSlice`].
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum WorldSliceError {
    /// The chunk request failed.
    #[error(transparent)]
    Interface(#[from] InterfaceError),
    /// The chunk data is not valid NBT.
    #[error(transparent)]
    Nbt(#[from] NbtError),
    /// The NBT does not have the expected chunk structure (in gdpc, a `KeyError`, `IndexError`
    /// or `ValueError`).
    #[error("invalid chunk data: {0}")]
    InvalidChunkData(String),
}

fn invalid(message: impl Into<String>) -> WorldSliceError {
    WorldSliceError::InvalidChunkData(message.into())
}

/// Minecraft's packed array of fixed-width unsigned values in 64-bit longs (entries do not span
/// longs).
#[derive(Debug, Clone)]
struct BitArray {
    bits_per_entry: usize,
    entries_per_long: usize,
    longs: Vec<i64>,
}

impl BitArray {
    fn new(
        bits_per_entry: usize,
        logical_size: usize,
        longs: &[i64],
    ) -> Result<Self, WorldSliceError> {
        let entries_per_long = 64 / bits_per_entry;
        let expected = logical_size.div_ceil(entries_per_long);
        if longs.len() != expected {
            return Err(invalid(format!(
                "Invalid data length: got {} but expected {expected}",
                longs.len()
            )));
        }
        Ok(Self {
            bits_per_entry,
            entries_per_long,
            longs: longs.to_vec(),
        })
    }

    fn get(&self, index: usize) -> usize {
        // An empty array belongs to a palette with a single value.
        let Some(&long) = self.longs.get(index / self.entries_per_long) else {
            return 0;
        };
        let shift = (index % self.entries_per_long) * self.bits_per_entry;
        let mask = (1_u64 << self.bits_per_entry) - 1;
        let value = (u64::from_ne_bytes(long.to_ne_bytes()) >> shift) & mask;
        usize::try_from(value).unwrap_or(usize::MAX)
    }
}

/// `ceil(log2(n))` for `n >= 1`.
fn ceil_log2(n: usize) -> usize {
    usize::try_from(usize::BITS - (n - 1).leading_zeros()).unwrap_or(0)
}

/// A 16x16x16 chunk section.
#[derive(Debug, Clone)]
struct ChunkSection {
    block_palette: Vec<Tag>,
    block_states: Option<BitArray>,
    biome_palette: Vec<Tag>,
    biomes: Option<BitArray>,
}

impl ChunkSection {
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt (a palette index out of range).
    fn block_state_tag(&self, index: usize) -> Option<&Compound> {
        let palette_index = self.block_states.as_ref().map_or(0, |bits| bits.get(index));
        self.block_palette
            .get(palette_index)
            .unwrap_or_else(|| panic!("block palette index {palette_index} out of range"))
            .as_compound()
    }

    /// # Panics
    ///
    /// Panics if the chunk data is corrupt (a palette index out of range).
    fn biome(&self, index: usize) -> String {
        let palette_index = self.biomes.as_ref().map_or(0, |bits| bits.get(index));
        let tag = self
            .biome_palette
            .get(palette_index)
            .unwrap_or_else(|| panic!("biome palette index {palette_index} out of range"));
        tag.as_str().unwrap_or_default().to_owned()
    }
}

/// A snapshot of the blocks, biomes and heightmaps in a rectangular part of the world, loaded
/// from the GDMC HTTP interface in one request.
///
/// Lookups take local positions (relative to [`rect`](Self::rect)'s offset, with an absolute y)
/// or global positions (the `_global` methods). All chunks that overlap the rect are loaded, so
/// lookups also work outside the rect as long as the chunk was loaded (as in gdpc).
#[derive(Debug, Clone)]
pub struct WorldSlice {
    rect: Rect,
    chunk_rect: Rect,
    nbt: NbtFile,
    heightmaps: Vec<(String, Array2<i32>)>,
    sections: HashMap<IVec3, ChunkSection>,
    block_entities: HashMap<IVec3, Compound>,
    y_begin: i32,
    y_size: i32,
}

impl fmt::Display for WorldSlice {
    /// gdpc's `repr`, such as `WorldSliceRect((0, 0), (16, 16))`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WorldSlice{}", self.rect)
    }
}

/// The chunks that `rect` overlaps.
fn chunk_rect_of(rect: Rect) -> Rect {
    let offset = rect.offset >> 4;
    Rect::new(offset, (rect.last() >> 4) - offset + 1)
}

impl WorldSlice {
    /// Loads the slice covering `rect` from the interface.
    ///
    /// `heightmap_types` defaults to [`DEFAULT_HEIGHTMAP_TYPES`].
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the chunk data is malformed.
    ///
    /// # Panics
    ///
    /// Panics if `rect` has a negative size.
    pub fn new(
        client: &Client,
        rect: Rect,
        dimension: Option<&str>,
        heightmap_types: Option<&[&str]>,
    ) -> Result<Self, WorldSliceError> {
        let chunk_rect = chunk_rect_of(rect);
        let bytes = client.get_chunks_bytes(chunk_rect.offset, Some(chunk_rect.size), dimension)?;
        Self::from_nbt(rect, NbtFile::from_bytes(&bytes)?, heightmap_types)
    }

    /// Builds the slice covering `rect` from chunk data in the GDMC HTTP interface's format (an
    /// NBT file with a `Chunks` list covering the chunks that overlap `rect`, x fastest), as
    /// returned by [`Client::get_chunks_bytes`]. gdrc addition, for offline use.
    ///
    /// # Errors
    ///
    /// Returns an error if the chunk data is malformed.
    ///
    /// # Panics
    ///
    /// Panics if `rect` has a negative size.
    pub fn from_nbt(
        rect: Rect,
        nbt: NbtFile,
        heightmap_types: Option<&[&str]>,
    ) -> Result<Self, WorldSliceError> {
        let heightmap_types = heightmap_types.unwrap_or(&DEFAULT_HEIGHTMAP_TYPES);
        let chunk_rect = chunk_rect_of(rect);
        let chunks = nbt
            .root
            .get("Chunks")
            .and_then(Tag::as_list)
            .ok_or_else(|| invalid("missing Chunks list"))?;
        let first_chunk = chunks
            .items
            .first()
            .and_then(Tag::as_compound)
            .ok_or_else(|| invalid("no chunks"))?;
        let y_begin = 16 * int_tag(first_chunk, "yPos")?;
        let section_count = list_tag(first_chunk, "sections")?.items.len();
        let y_size = 16 * i32::try_from(section_count).map_err(|_| invalid("too many sections"))?;

        let size = |n: i32| usize::try_from(n).expect("rect size must not be negative");
        let mut heightmaps: Vec<(String, Array2<i32>)> = Vec::new();
        for &name in heightmap_types {
            if !heightmaps.iter().any(|(existing, _)| existing == name) {
                heightmaps.push((
                    name.to_owned(),
                    Array2::zeros((size(rect.size.x), size(rect.size.y))),
                ));
            }
        }

        let mut slice = Self {
            rect,
            chunk_rect,
            heightmaps,
            sections: HashMap::new(),
            block_entities: HashMap::new(),
            y_begin,
            y_size,
            nbt: NbtFile {
                name: String::new(),
                root: Compound::new(),
            },
        };
        let in_chunk_rect_offset = true_mod_2d(rect.offset, 16);
        for chunk_position in loop_2d(IVec2::ZERO, chunk_rect.size) {
            let chunk_index =
                usize::try_from(chunk_position.x + chunk_position.y * chunk_rect.size.x)
                    .map_err(|_| invalid("negative chunk index"))?;
            let chunk = chunks
                .items
                .get(chunk_index)
                .and_then(Tag::as_compound)
                .ok_or_else(|| invalid(format!("missing chunk {chunk_index}")))?;
            slice.read_heightmaps(chunk, chunk_position, in_chunk_rect_offset, heightmap_types)?;
            slice.read_sections(chunk, chunk_position)?;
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
        // gdpc uses ceil(log2(ySize)); Minecraft uses ceil(log2(ySize + 1)).
        let bits = ceil_log2(usize::try_from(self.y_size).unwrap_or(0)).max(1);
        for &name in heightmap_types {
            let raw = heightmaps_tag
                .get(name)
                .and_then(Tag::as_long_array)
                .ok_or_else(|| invalid(format!("missing heightmap {name}")))?;
            let bit_array = BitArray::new(bits, 16 * 16, raw)?;
            let y_begin = self.y_begin;
            let Some((_, heightmap)) = self.heightmaps.iter_mut().find(|(n, _)| n == name) else {
                continue;
            };
            for in_chunk in loop_2d(IVec2::ZERO, IVec2::splat(16)) {
                let position = -in_chunk_rect_offset + chunk_position * 16 + in_chunk;
                // numpy indexing: negative indices wrap, others out of range are skipped.
                let (Some(x), Some(z)) = (
                    numpy_index(position.x, heightmap.nrows()),
                    numpy_index(position.y, heightmap.ncols()),
                ) else {
                    continue;
                };
                let index = usize::try_from(in_chunk.y * 16 + in_chunk.x).unwrap_or(0);
                let value = i32::try_from(bit_array.get(index)).unwrap_or(i32::MAX);
                heightmap[[x, z]] = value + y_begin;
            }
        }
        Ok(())
    }

    fn read_sections(
        &mut self,
        chunk: &Compound,
        chunk_position: IVec2,
    ) -> Result<(), WorldSliceError> {
        for section in &list_tag(chunk, "sections")?.items {
            let section = section
                .as_compound()
                .ok_or_else(|| invalid("section is not a compound"))?;
            let y = int_tag(section, "Y")?;
            let Some(states) = section.get("block_states").and_then(Tag::as_compound) else {
                continue;
            };
            if states.is_empty() {
                continue;
            }
            let block_palette = list_tag(states, "palette")?.items.clone();
            let block_states = match states.get("data").and_then(Tag::as_long_array) {
                Some(data) => Some(BitArray::new(
                    palette_bits(block_palette.len(), 4)?,
                    4096,
                    data,
                )?),
                None => None,
            };
            let biomes_tag = compound_tag(section, "biomes")?;
            let biome_palette = list_tag(biomes_tag, "palette")?.items.clone();
            let biomes = match biomes_tag.get("data").and_then(Tag::as_long_array) {
                Some(data) => Some(BitArray::new(
                    palette_bits(biome_palette.len(), 1)?,
                    64,
                    data,
                )?),
                None => None,
            };
            self.sections.insert(
                add_y(chunk_position, y),
                ChunkSection {
                    block_palette,
                    block_states,
                    biome_palette,
                    biomes,
                },
            );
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
        self.y_begin + self.y_size
    }

    /// The number of blocks along y.
    #[must_use]
    pub const fn y_size(&self) -> i32 {
        self.y_size
    }

    /// The box of block coordinates this slice covers (gdpc: `box`).
    #[must_use]
    pub fn bounding_box(&self) -> Box {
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
    #[must_use]
    pub fn get_chunk_section_position_global(&self, block_position: IVec3) -> IVec3 {
        (block_position >> 4) - add_y(self.chunk_rect.offset, 0)
    }

    /// The local position of the chunk section that contains the local `block_position`.
    #[must_use]
    pub fn get_chunk_section_position(&self, block_position: IVec3) -> IVec3 {
        self.get_chunk_section_position_global(self.to_global(block_position))
    }

    fn to_global(&self, position: IVec3) -> IVec3 {
        position + add_y(self.rect.offset, 0)
    }

    fn chunk_section_global(&self, block_position: IVec3) -> Option<&ChunkSection> {
        self.sections
            .get(&self.get_chunk_section_position_global(block_position))
    }

    /// The block state compound tag at global `position`, or `None` if it is not loaded.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt (a palette index out of range).
    #[must_use]
    pub fn get_block_state_tag_global(&self, position: IVec3) -> Option<&Compound> {
        let section = self.chunk_section_global(position)?;
        let index = python_mod(position.y, 16) * 256
            + python_mod(position.z, 16) * 16
            + python_mod(position.x, 16);
        section.block_state_tag(usize::try_from(index).unwrap_or(0))
    }

    /// The block state compound tag at local `position`, or `None` if it is not loaded.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt (a palette index out of range).
    #[must_use]
    pub fn get_block_state_tag(&self, position: IVec3) -> Option<&Compound> {
        self.get_block_state_tag_global(self.to_global(position))
    }

    /// The block at global `position`, or `minecraft:void_air` if it is not loaded.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt (a palette index out of range, or a palette entry
    /// without a `Name`).
    #[must_use]
    pub fn get_block_global(&self, position: IVec3) -> Block {
        let Some(state) = self.get_block_state_tag_global(position) else {
            return Block::new("minecraft:void_air");
        };
        Block::from_block_state_tag(state, self.block_entities.get(&position))
            .expect("block palette entry without a Name")
    }

    /// The block at local `position`, or `minecraft:void_air` if it is not loaded.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt.
    #[must_use]
    pub fn get_block(&self, position: IVec3) -> Block {
        self.get_block_global(self.to_global(position))
    }

    /// The biome ID at global `position`, or `""` if it is not loaded.
    ///
    /// Minecraft stores biomes per 4x4x4 group; this returns the biome of `position`'s group.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt (a palette index out of range).
    #[must_use]
    pub fn get_biome_global(&self, position: IVec3) -> String {
        let Some(section) = self.chunk_section_global(position) else {
            return String::new();
        };
        let group = |v: i32| python_mod(v, 16) >> 2;
        let index = (group(position.y) << 4) | (group(position.z) << 2) | group(position.x);
        section.biome(usize::try_from(index).unwrap_or(0))
    }

    /// The biome ID at local `position`, or `""` if it is not loaded.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt.
    #[must_use]
    pub fn get_biome(&self, position: IVec3) -> String {
        self.get_biome_global(self.to_global(position))
    }

    /// The biomes in the chunk section containing global `position`, with the number of 4x4x4
    /// groups of each, in the order they are first found; `None` if it is not loaded.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt.
    #[must_use]
    pub fn get_biome_counts_in_chunk_global(
        &self,
        position: IVec3,
    ) -> Option<Vec<(String, usize)>> {
        let section = self.chunk_section_global(position)?;
        let mut counts: Vec<(String, usize)> = Vec::new();
        for group in loop_3d(IVec3::ZERO, IVec3::splat(4)) {
            let index = (group.y << 4) | (group.z << 2) | group.x;
            let biome = section.biome(usize::try_from(index).unwrap_or(0));
            match counts.iter_mut().find(|(b, _)| *b == biome) {
                Some((_, count)) => *count += 1,
                None => counts.push((biome, 1)),
            }
        }
        Some(counts)
    }

    /// The biome counts in the chunk section containing local `position`.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt.
    #[must_use]
    pub fn get_biome_counts_in_chunk(&self, position: IVec3) -> Option<Vec<(String, usize)>> {
        self.get_biome_counts_in_chunk_global(self.to_global(position))
    }

    /// The most common biome in the chunk section containing global `position` (the first one
    /// found on a tie), or `None` if it is not loaded.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt.
    #[must_use]
    pub fn get_primary_biome_in_chunk_global(&self, position: IVec3) -> Option<String> {
        let counts = self.get_biome_counts_in_chunk_global(position)?;
        let max = counts.iter().map(|(_, count)| *count).max()?;
        counts
            .into_iter()
            .find(|(_, count)| *count == max)
            .map(|(biome, _)| biome)
    }

    /// The most common biome in the chunk section containing local `position`.
    ///
    /// # Panics
    ///
    /// Panics if the chunk data is corrupt.
    #[must_use]
    pub fn get_primary_biome_in_chunk(&self, position: IVec3) -> Option<String> {
        self.get_primary_biome_in_chunk_global(self.to_global(position))
    }
}

/// numpy's handling of one index into an axis of length `len`.
pub(crate) fn numpy_index(index: i32, len: usize) -> Option<usize> {
    let len = i64::try_from(len).ok()?;
    let index = i64::from(index);
    let index = if index < 0 { index + len } else { index };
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
