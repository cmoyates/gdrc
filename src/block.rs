//! The [`Block`] type, which represents a Minecraft block (port of `gdpc.block`).

use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock};

use glam::BVec3;

use crate::block_state_tools::{
    AXIS_VALUES, FACING_VALUES, InvalidRotationStateError, ROTATION_VALUES, rotated_axis,
    transformed_facing, transformed_half, transformed_rotation,
};
use crate::nbt::{Compound, Tag};
use crate::nbt_tools::nbt_to_snbt;
use crate::vector_tools::Rotation;

/// A shared, immutable string: cloning it is a reference-count increment, not a copy.
pub type SharedStr = Arc<str>;

/// The state values that block transforms produce, shared so that transforming a block needs no
/// new strings.
static TRANSFORM_VALUES: LazyLock<Vec<SharedStr>> = LazyLock::new(|| {
    AXIS_VALUES
        .iter()
        .chain(&FACING_VALUES)
        .chain(&ROTATION_VALUES)
        .chain(&["top", "bottom"])
        .map(|&value| SharedStr::from(value))
        .collect()
});

/// `value` as a [`SharedStr`], reusing a shared one for the values transforms produce.
fn shared_value(value: &str) -> SharedStr {
    TRANSFORM_VALUES
        .iter()
        .find(|shared| &***shared == value)
        .map_or_else(|| SharedStr::from(value), Arc::clone)
}

/// Block states: string keys and values in insertion order (gdpc uses an ordered `dict`, and
/// the order shows up in [`Block::state_string`]).
///
/// The states are shared copy-on-write between clones: cloning a `BlockStates` (and so a
/// [`Block`]) is cheap, and changing one copies its states only then.
#[derive(Clone, Default)]
#[expect(
    clippy::rc_buffer,
    reason = "copy-on-write insert and remove need a growable Vec behind the shared pointer"
)]
pub struct BlockStates(Option<Arc<Vec<(SharedStr, SharedStr)>>>);

impl BlockStates {
    /// Creates an empty set of block states.
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    fn entries(&self) -> &[(SharedStr, SharedStr)] {
        self.0.as_deref().map_or(&[], Vec::as_slice)
    }

    /// The entries, for changing (copied first if shared).
    fn entries_mut(&mut self) -> &mut Vec<(SharedStr, SharedStr)> {
        Arc::make_mut(self.0.get_or_insert_with(Arc::default))
    }

    /// The value of state `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries()
            .iter()
            .find(|(k, _)| &**k == key)
            .map(|(_, v)| &**v)
    }

    /// Sets state `key` to `value`. An existing key keeps its position, like a Python `dict`.
    pub fn insert(&mut self, key: impl Into<SharedStr>, value: impl Into<SharedStr>) {
        let (key, value) = (key.into(), value.into());
        let entries = self.entries_mut();
        match entries.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = value,
            None => entries.push((key, value)),
        }
    }

    /// Sets the existing state `key` to `update(value)` if that returns a different value; does
    /// nothing if `key` is absent. Same result as [`insert`](Self::insert) for an existing key.
    fn update(&mut self, key: &str, update: impl FnOnce(&str) -> Option<&'static str>) {
        let Some(index) = self.entries().iter().position(|(k, _)| &**k == key) else {
            return;
        };
        let Some((_, value)) = self.entries().get(index) else {
            return;
        };
        let Some(new_value) = update(value).filter(|new_value| *new_value != &**value) else {
            return;
        };
        if let Some((_, value)) = self.entries_mut().get_mut(index) {
            *value = shared_value(new_value);
        }
    }

    /// Removes state `key`, returning its value.
    pub fn remove(&mut self, key: &str) -> Option<SharedStr> {
        let index = self.entries().iter().position(|(k, _)| &**k == key)?;
        let entries = self.entries_mut();
        let (_, value) = entries.remove(index);
        if entries.is_empty() {
            self.0 = None;
        }
        Some(value)
    }

    /// Iterates over `(key, value)` pairs in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries().iter().map(|(k, v)| (&**k, &**v))
    }

    /// Number of states.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    /// Whether there are no states.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }
}

impl PartialEq for BlockStates {
    /// Order-insensitive, like Python `dict` equality: states read from a world slice (chunk NBT
    /// order) equal the same states from `GET /blocks` (alphabetical) or built by hand.
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .entries()
                .iter()
                .all(|(key, value)| other.get(key) == Some(&**value))
    }
}

impl Eq for BlockStates {}

impl Hash for BlockStates {
    /// Order-insensitive, to match [`PartialEq`]: the entries' hashes are combined by addition.
    fn hash<H: Hasher>(&self, state: &mut H) {
        let combined = self.entries().iter().fold(0_u64, |sum, entry| {
            let mut entry_hasher = DefaultHasher::new();
            entry.hash(&mut entry_hasher);
            sum.wrapping_add(entry_hasher.finish())
        });
        state.write_usize(self.len());
        state.write_u64(combined);
    }
}

impl fmt::Debug for BlockStates {
    /// `BlockStates([("key", "value"), ...])`, as for a tuple struct over a `Vec`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("BlockStates").field(&self.entries()).finish()
    }
}

impl<K: Into<SharedStr>, V: Into<SharedStr>> FromIterator<(K, V)> for BlockStates {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut states = Self::new();
        for (key, value) in iter {
            states.insert(key, value);
        }
        states
    }
}

impl<K: Into<SharedStr>, V: Into<SharedStr>, const N: usize> From<[(K, V); N]> for BlockStates {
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
///
/// Cloning a block is cheap (gdrc divergence from gdpc's string fields): the ID, states and data
/// are shared, reference-counted strings.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Block {
    /// Block ID, such as `"minecraft:stone"`.
    pub id: Option<SharedStr>,
    /// Block states.
    pub states: BlockStates,
    /// Block entity data (SNBT).
    pub data: Option<SharedStr>,
}

impl Default for Block {
    /// `minecraft:stone`, gdpc's default block.
    fn default() -> Self {
        Self::new("minecraft:stone")
    }
}

impl Block {
    /// Creates a block with the given ID and no states or data.
    pub fn new(id: impl Into<SharedStr>) -> Self {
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
            block.data = Some(block_entity_snbt(entity));
        }
        Some(block)
    }
}

/// A block entity tag as block data: SNBT without the `x`, `y`, `z`, `id` and `keepPacked` tags.
pub(crate) fn block_entity_snbt(entity: &Compound) -> SharedStr {
    let clean: Compound = entity
        .iter()
        .filter(|(key, _)| !matches!(*key, "x" | "y" | "z" | "id" | "keepPacked"))
        .map(|(key, tag)| (key.to_owned(), tag.clone()))
        .collect();
    nbt_to_snbt(&Tag::Compound(clean)).into()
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
                while let Some((key, value)) = map.next_entry::<&str, &str>()? {
                    states.insert(key, value);
                }
                Ok(states)
            }
        }

        deserializer.deserialize_map(StatesVisitor)
    }
}
