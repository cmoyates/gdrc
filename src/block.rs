//! The [`Block`] type, which represents a Minecraft block (port of `gdpc.block`).

use std::fmt;

use glam::BVec3;

use crate::block_state_tools::{
    InvalidRotationStateError, rotated_axis, transformed_facing, transformed_half,
    transformed_rotation,
};
use crate::nbt::{Compound, Tag};
use crate::nbt_tools::nbt_to_snbt;
use crate::vector_tools::Rotation;

/// Block states: string keys and values in insertion order (gdpc uses an ordered `dict`, and
/// the order shows up in [`Block::state_string`]).
#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub struct BlockStates(Vec<(String, String)>);

impl BlockStates {
    /// Creates an empty set of block states.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The value of state `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Sets state `key` to `value`. An existing key keeps its position, like a Python `dict`.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let (key, value) = (key.into(), value.into());
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((key, value)),
        }
    }

    /// Sets the existing state `key` to `update(value)` if that returns a new value; does nothing
    /// if `key` is absent. Same result as [`insert`](Self::insert) for an existing key, but
    /// reuses the value's buffer.
    fn update(&mut self, key: &str, update: impl FnOnce(&str) -> Option<&'static str>) {
        if let Some((_, value)) = self.0.iter_mut().find(|(k, _)| k == key)
            && let Some(new_value) = update(value)
            && new_value != value.as_str()
        {
            value.clear();
            value.push_str(new_value);
        }
    }

    /// Removes state `key`, returning its value.
    pub fn remove(&mut self, key: &str) -> Option<String> {
        let index = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(index).1)
    }

    /// Iterates over `(key, value)` pairs in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Number of states.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no states.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for BlockStates {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut states = Self::new();
        for (key, value) in iter {
            states.insert(key, value);
        }
        states
    }
}

impl<K: Into<String>, V: Into<String>, const N: usize> From<[(K, V); N]> for BlockStates {
    fn from(pairs: [(K, V); N]) -> Self {
        pairs.into_iter().collect()
    }
}

/// A Minecraft block.
///
/// Block states are stored in [`states`](Self::states), and block entity data in
/// [`data`](Self::data) as an SNBT string.
///
/// If [`id`](Self::id) is `None` or empty, the block represents "nothing": placing it has no
/// effect. This is different from air, which does replace existing blocks. Nothing-blocks are
/// useful in palettes.
///
/// The transform methods change the orientation-related states `axis`, `facing`, `half` and
/// `rotation`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Block {
    /// Block ID, such as `"minecraft:stone"`.
    pub id: Option<String>,
    /// Block states.
    pub states: BlockStates,
    /// Block entity data (SNBT).
    pub data: Option<String>,
}

impl Default for Block {
    /// `minecraft:stone`, gdpc's default block.
    fn default() -> Self {
        Self::new("minecraft:stone")
    }
}

impl Block {
    /// Creates a block with the given ID and no states or data.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: Some(id.into()),
            states: BlockStates::new(),
            data: None,
        }
    }

    /// Transforms this block. Flips first, rotates second.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRotationStateError`] (gdpc: `ValueError`) if the "rotation" state is not
    /// an integer; the block is then unchanged.
    pub fn transform(
        &mut self,
        rotation: Rotation,
        flip: BVec3,
    ) -> Result<(), InvalidRotationStateError> {
        let block_rotation = self
            .states
            .get("rotation")
            .map(|block_rotation| transformed_rotation(block_rotation, rotation, flip))
            .transpose()?;
        self.states
            .update("axis", |axis| rotated_axis(axis, rotation));
        self.states.update("facing", |facing| {
            transformed_facing(facing, rotation, flip)
        });
        self.states.update("rotation", |_| block_rotation);
        self.states
            .update("half", |half| transformed_half(half, flip));
        Ok(())
    }

    /// Returns a transformed copy of this block. Flips first, rotates second.
    ///
    /// # Errors
    ///
    /// See [`transform`](Self::transform).
    pub fn transformed(
        &self,
        rotation: Rotation,
        flip: BVec3,
    ) -> Result<Self, InvalidRotationStateError> {
        let mut block = self.clone();
        block.transform(rotation, flip)?;
        Ok(block)
    }

    /// The block states in brackets, such as `"[axis=x,waterlogged=false]"`, or `""` if there are
    /// none.
    #[must_use]
    pub fn state_string(&self) -> String {
        let mut out = String::new();
        // Writing into a `String` cannot fail.
        let _ = self.write_state_string(&mut out);
        out
    }

    /// Writes [`state_string`](Self::state_string) to `out` without intermediate strings.
    fn write_state_string(&self, out: &mut impl fmt::Write) -> fmt::Result {
        let mut states = self.states.iter();
        let Some((key, value)) = states.next() else {
            return Ok(());
        };
        out.write_char('[')?;
        out.write_str(key)?;
        out.write_char('=')?;
        out.write_str(value)?;
        for (key, value) in states {
            out.write_char(',')?;
            out.write_str(key)?;
            out.write_char('=')?;
            out.write_str(value)?;
        }
        out.write_char(']')
    }

    /// Whether this is a "nothing" block (no ID).
    pub fn is_nothing(&self) -> bool {
        self.id.as_deref().is_none_or(str::is_empty)
    }

    /// Parses a block state compound tag (as found in chunk palettes) into a block.
    ///
    /// If `block_entity_tag` is given, it becomes the block's [`data`](Self::data), without the
    /// `x`, `y`, `z`, `id` and `keepPacked` tags. Returns `None` if the tag has no string `Name`.
    pub fn from_block_state_tag(
        block_state_tag: &Compound,
        block_entity_tag: Option<&Compound>,
    ) -> Option<Self> {
        let mut block = Self::new(block_state_tag.get("Name")?.as_str()?);
        if let Some(properties) = block_state_tag.get("Properties").and_then(Tag::as_compound) {
            for (key, value) in properties.iter() {
                if let Some(value) = value.as_str() {
                    block.states.insert(key, value);
                }
            }
        }
        if let Some(entity) = block_entity_tag {
            let clean: Compound = entity
                .iter()
                .filter(|(key, _)| !matches!(*key, "x" | "y" | "z" | "id" | "keepPacked"))
                .map(|(key, tag)| (key.to_owned(), tag.clone()))
                .collect();
            block.data = Some(nbt_to_snbt(&Tag::Compound(clean)));
        }
        Some(block)
    }
}

impl fmt::Display for Block {
    /// The technical "block state" format, such as `minecraft:oak_log[axis=z]`, followed by the
    /// block entity data. A nothing-block displays as `""`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(id) = self.id.as_deref().filter(|id| !id.is_empty()) else {
            return Ok(());
        };
        f.write_str(id)?;
        self.write_state_string(f)?;
        f.write_str(self.data.as_deref().unwrap_or_default())
    }
}

/// Returns transformed copies of a palette of blocks (gdpc: `transformedBlockOrPalette` with a
/// sequence; for a single block use [`Block::transformed`]).
///
/// # Errors
///
/// See [`Block::transform`].
pub fn transformed_palette(
    palette: &[Block],
    rotation: Rotation,
    flip: BVec3,
) -> Result<Vec<Block>, InvalidRotationStateError> {
    palette
        .iter()
        .map(|block| block.transformed(rotation, flip))
        .collect()
}

impl<'de> serde::Deserialize<'de> for BlockStates {
    /// Deserializes a JSON object of string states, keeping the order of the keys (gdpc builds
    /// the states `dict` from the server's JSON, which keeps the order).
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StatesVisitor;

        impl<'de> serde::de::Visitor<'de> for StatesVisitor {
            type Value = BlockStates;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object of block states")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<BlockStates, A::Error> {
                let mut states = BlockStates::new();
                while let Some((key, value)) = map.next_entry::<String, String>()? {
                    states.insert(key, value);
                }
                Ok(states)
            }
        }

        deserializer.deserialize_map(StatesVisitor)
    }
}
