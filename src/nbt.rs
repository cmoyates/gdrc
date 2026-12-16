//! Minimal NBT (Named Binary Tag) reader and writer, replacing the Python `nbt` package that
//! GDPC depends on.
//!
//! Compounds keep their tags in file order, which GDPC's SNBT output depends on.

use std::borrow::Cow;
use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use thiserror::Error;

/// Tag type id of `TAG_End`, used as the element type of empty lists.
pub const TAG_END: u8 = 0;

/// Maximum nesting depth of lists and compounds when reading (Minecraft's own limit). Deeper
/// data is rejected with [`NbtError::TooDeep`] instead of overflowing the stack.
pub const MAX_DEPTH: usize = 512;

/// Most list elements reserved before reading them (longer lists grow as they are read).
const MAX_LIST_PREALLOCATION: usize = 1024;

/// An NBT tag value.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Tag {
    /// `TAG_Byte`.
    Byte(i8),
    /// `TAG_Short`.
    Short(i16),
    /// `TAG_Int`.
    Int(i32),
    /// `TAG_Long`.
    Long(i64),
    /// `TAG_Float`.
    Float(f32),
    /// `TAG_Double`.
    Double(f64),
    /// `TAG_Byte_Array` (unsigned bytes, like the Python package's `bytearray`).
    ByteArray(Vec<u8>),
    /// `TAG_String`.
    String(String),
    /// `TAG_List`.
    List(List),
    /// `TAG_Compound`.
    Compound(Compound),
    /// `TAG_Int_Array`.
    IntArray(Vec<i32>),
    /// `TAG_Long_Array`.
    LongArray(Vec<i64>),
}

impl Tag {
    /// The tag type id.
    #[must_use]
    pub const fn type_id(&self) -> u8 {
        match self {
            Self::Byte(_) => 1,
            Self::Short(_) => 2,
            Self::Int(_) => 3,
            Self::Long(_) => 4,
            Self::Float(_) => 5,
            Self::Double(_) => 6,
            Self::ByteArray(_) => 7,
            Self::String(_) => 8,
            Self::List(_) => 9,
            Self::Compound(_) => 10,
            Self::IntArray(_) => 11,
            Self::LongArray(_) => 12,
        }
    }

    /// The string value, if this is a `TAG_String`.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        if let Self::String(value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// The compound, if this is a `TAG_Compound`.
    #[must_use]
    pub const fn as_compound(&self) -> Option<&Compound> {
        if let Self::Compound(value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// The list, if this is a `TAG_List`.
    #[must_use]
    pub const fn as_list(&self) -> Option<&List> {
        if let Self::List(value) = self {
            Some(value)
        } else {
            None
        }
    }

    /// The integer value, if this is a `TAG_Byte`, `TAG_Short`, `TAG_Int` or `TAG_Long`.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::Byte(v) => Some(i64::from(v)),
            Self::Short(v) => Some(i64::from(v)),
            Self::Int(v) => Some(i64::from(v)),
            Self::Long(v) => Some(v),
            _ => None,
        }
    }

    /// The values, if this is a `TAG_Long_Array`.
    #[must_use]
    pub fn as_long_array(&self) -> Option<&[i64]> {
        if let Self::LongArray(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

/// A `TAG_List`: an element type and the elements, which all have that type.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct List {
    /// The element tag type id ([`TAG_END`] for an untyped empty list).
    pub element_type: u8,
    /// The elements.
    pub items: Vec<Tag>,
}

/// A `TAG_Compound`: named tags, in file order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compound {
    entries: Vec<(Key, Tag)>,
}

/// A compound entry's name: names common in chunk and structure data are static (decoding them
/// allocates nothing), others owned.
type Key = Cow<'static, str>;

/// The static copy of `name` if it is a common tag name in chunk data (and block state names).
const fn common_key(name: &[u8]) -> Option<&'static str> {
    Some(match name {
        b"Name" => "Name",
        b"Properties" => "Properties",
        b"palette" => "palette",
        b"data" => "data",
        b"block_states" => "block_states",
        b"biomes" => "biomes",
        b"Y" => "Y",
        b"sections" => "sections",
        b"SkyLight" => "SkyLight",
        b"BlockLight" => "BlockLight",
        b"Heightmaps" => "Heightmaps",
        b"MOTION_BLOCKING" => "MOTION_BLOCKING",
        b"MOTION_BLOCKING_NO_LEAVES" => "MOTION_BLOCKING_NO_LEAVES",
        b"OCEAN_FLOOR" => "OCEAN_FLOOR",
        b"WORLD_SURFACE" => "WORLD_SURFACE",
        b"block_entities" => "block_entities",
        b"id" => "id",
        b"x" => "x",
        b"y" => "y",
        b"z" => "z",
        b"keepPacked" => "keepPacked",
        b"components" => "components",
        b"Items" => "Items",
        b"Slot" => "Slot",
        b"count" => "count",
        b"xPos" => "xPos",
        b"yPos" => "yPos",
        b"zPos" => "zPos",
        b"Status" => "Status",
        b"DataVersion" => "DataVersion",
        b"Chunks" => "Chunks",
        b"facing" => "facing",
        b"half" => "half",
        b"shape" => "shape",
        b"waterlogged" => "waterlogged",
        b"axis" => "axis",
        b"type" => "type",
        b"open" => "open",
        b"powered" => "powered",
        b"lit" => "lit",
        b"snowy" => "snowy",
        b"level" => "level",
        b"distance" => "distance",
        b"persistent" => "persistent",
        b"age" => "age",
        b"north" => "north",
        b"east" => "east",
        b"south" => "south",
        b"west" => "west",
        b"up" => "up",
        b"down" => "down",
        b"hinge" => "hinge",
        b"part" => "part",
        b"occupied" => "occupied",
        b"rotation" => "rotation",
        b"attached" => "attached",
        b"in_wall" => "in_wall",
        b"stage" => "stage",
        b"bottom" => "bottom",
        b"pos" => "pos",
        b"state" => "state",
        b"size" => "size",
        b"blocks" => "blocks",
        b"entities" => "entities",
        _ => return None,
    })
}

impl Compound {
    /// Creates an empty compound.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The first tag named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Tag> {
        self.entries
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, tag)| tag)
    }

    /// The entry index (in file order) of the first tag named `name`.
    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|(key, _)| key == name)
    }

    /// The tag at entry index `index` (in file order).
    pub(crate) fn entry(&self, index: usize) -> Option<&Tag> {
        self.entries.get(index).map(|(_, tag)| tag)
    }

    /// Whether a tag named `name` exists.
    #[must_use]
    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Appends a tag (like the Python package's `tags.append`, duplicates are allowed).
    pub fn push(&mut self, name: impl Into<String>, tag: Tag) {
        self.entries.push((Cow::Owned(name.into()), tag));
    }

    /// Iterates over the named tags in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Tag)> {
        self.entries.iter().map(|(key, tag)| (&**key, tag))
    }

    /// Number of tags.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the compound has no tags.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl FromIterator<(String, Tag)> for Compound {
    fn from_iter<I: IntoIterator<Item = (String, Tag)>>(iter: I) -> Self {
        Self {
            entries: iter
                .into_iter()
                .map(|(name, tag)| (Cow::Owned(name), tag))
                .collect(),
        }
    }
}

/// An NBT file: a named root compound.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NbtFile {
    /// The root tag's name.
    pub name: String,
    /// The root compound.
    pub root: Compound,
}

/// An error reading NBT data.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum NbtError {
    /// The data ended in the middle of a tag.
    #[error("unexpected end of NBT data")]
    UnexpectedEof,
    /// An unknown tag type id was found.
    #[error("invalid NBT tag type {0}")]
    InvalidTagType(u8),
    /// The root tag is not a compound.
    #[error("NBT root tag has type {0}, expected a compound (10)")]
    RootNotCompound(u8),
    /// Lists and compounds are nested deeper than [`MAX_DEPTH`].
    #[error("NBT data is nested deeper than {MAX_DEPTH} levels")]
    TooDeep,
    /// A string was not valid UTF-8.
    #[error("NBT string is not valid UTF-8")]
    InvalidUtf8,
    /// An I/O or decompression error.
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl NbtFile {
    /// Parses uncompressed NBT data (like `nbt.NBTFile(buffer=...)`).
    ///
    /// # Errors
    ///
    /// Returns an error if the data is truncated or malformed, or the root is not a compound.
    pub fn from_bytes(data: &[u8]) -> Result<Self, NbtError> {
        let mut reader = Reader {
            data,
            position: 0,
            depth: 0,
        };
        let type_id = reader.u8()?;
        if type_id != 10 {
            return Err(NbtError::RootNotCompound(type_id));
        }
        let name = reader.string()?;
        let root = reader.compound()?;
        Ok(Self { name, root })
    }

    /// Parses gzip-compressed NBT data (like `nbt.NBTFile(fileobj=...)`).
    ///
    /// The decompressed size is not limited (structure files can be large): only pass data from
    /// sources you trust as much as the local GDMC server.
    ///
    /// # Errors
    ///
    /// Returns an error if decompression fails or the data is malformed.
    pub fn from_gzip_bytes(data: &[u8]) -> Result<Self, NbtError> {
        let mut decompressed = Vec::new();
        GzDecoder::new(data).read_to_end(&mut decompressed)?;
        Self::from_bytes(&decompressed)
    }

    /// Serializes to uncompressed NBT data (like `write_file(buffer=...)`).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = vec![10];
        write_string(&mut out, &self.name);
        write_compound(&mut out, &self.root);
        out
    }

    /// Serializes to gzip-compressed NBT data (like `write_file(fileobj=...)`).
    ///
    /// # Errors
    ///
    /// Returns an error if compression fails.
    pub fn to_gzip_bytes(&self) -> io::Result<Vec<u8>> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&self.to_bytes())?;
        encoder.finish()
    }
}

struct Reader<'a> {
    data: &'a [u8],
    position: usize,
    depth: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], NbtError> {
        let bytes = self
            .data
            .get(self.position..self.position.saturating_add(N))
            .ok_or(NbtError::UnexpectedEof)?;
        // Exact: `get` succeeded, so the end is within `data`.
        self.position = self.position.saturating_add(N);
        Ok(bytes.try_into().unwrap_or([0; N]))
    }

    fn slice(&mut self, len: usize) -> Result<&[u8], NbtError> {
        let end = self
            .position
            .checked_add(len)
            .ok_or(NbtError::UnexpectedEof)?;
        let bytes = self
            .data
            .get(self.position..end)
            .ok_or(NbtError::UnexpectedEof)?;
        self.position = end;
        Ok(bytes)
    }

    /// Number of unread bytes.
    const fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.position)
    }

    /// `len` big-endian `N`-byte values, read in one bounds-checked slice.
    fn array<T, const N: usize>(
        &mut self,
        len: usize,
        from_be_bytes: impl Fn([u8; N]) -> T,
    ) -> Result<Vec<T>, NbtError> {
        let bytes = self.slice(len.checked_mul(N).ok_or(NbtError::UnexpectedEof)?)?;
        Ok(bytes
            .chunks_exact(N)
            .map(|chunk| from_be_bytes(chunk.try_into().unwrap_or([0; N])))
            .collect())
    }

    fn u8(&mut self) -> Result<u8, NbtError> {
        Ok(self.take::<1>()?[0])
    }

    /// A length prefix; negative lengths count as 0.
    fn length(&mut self) -> Result<usize, NbtError> {
        Ok(usize::try_from(i32::from_be_bytes(self.take()?)).unwrap_or(0))
    }

    /// A compound entry name: static if common, else owned.
    fn key(&mut self) -> Result<Key, NbtError> {
        let len = usize::from(u16::from_be_bytes(self.take()?));
        let bytes = self.slice(len)?;
        if let Some(name) = common_key(bytes) {
            return Ok(Cow::Borrowed(name));
        }
        String::from_utf8(bytes.to_vec())
            .map(Cow::Owned)
            .map_err(|_| NbtError::InvalidUtf8)
    }

    fn string(&mut self) -> Result<String, NbtError> {
        let len = usize::from(u16::from_be_bytes(self.take()?));
        let bytes = self.slice(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| NbtError::InvalidUtf8)
    }

    /// Runs `read` one nesting level deeper, failing past [`MAX_DEPTH`].
    fn nested<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, NbtError>,
    ) -> Result<T, NbtError> {
        if self.depth >= MAX_DEPTH {
            return Err(NbtError::TooDeep);
        }
        self.depth = self.depth.saturating_add(1);
        let result = read(self);
        self.depth = self.depth.saturating_sub(1);
        result
    }

    fn compound(&mut self) -> Result<Compound, NbtError> {
        self.nested(|reader| {
            let mut compound = Compound::new();
            loop {
                let type_id = reader.u8()?;
                if type_id == TAG_END {
                    return Ok(compound);
                }
                let name = reader.key()?;
                let tag = reader.payload(type_id)?;
                compound.entries.push((name, tag));
            }
        })
    }

    fn payload(&mut self, type_id: u8) -> Result<Tag, NbtError> {
        Ok(match type_id {
            1 => Tag::Byte(i8::from_be_bytes(self.take()?)),
            2 => Tag::Short(i16::from_be_bytes(self.take()?)),
            3 => Tag::Int(i32::from_be_bytes(self.take()?)),
            4 => Tag::Long(i64::from_be_bytes(self.take()?)),
            5 => Tag::Float(f32::from_be_bytes(self.take()?)),
            6 => Tag::Double(f64::from_be_bytes(self.take()?)),
            7 => {
                let len = self.length()?;
                Tag::ByteArray(self.slice(len)?.to_vec())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let element_type = self.u8()?;
                let len = self.length()?;
                let items = self.nested(|reader| {
                    // The length prefix is untrusted: every element takes at least one byte, so
                    // the remaining data bounds it, and a constant caps the up-front reservation
                    // per nesting level.
                    let mut items =
                        Vec::with_capacity(len.min(reader.remaining()).min(MAX_LIST_PREALLOCATION));
                    for _ in 0..len {
                        items.push(reader.payload(element_type)?);
                    }
                    Ok(items)
                })?;
                Tag::List(List {
                    element_type,
                    items,
                })
            }
            10 => Tag::Compound(self.compound()?),
            11 => {
                let len = self.length()?;
                Tag::IntArray(self.array(len, i32::from_be_bytes)?)
            }
            12 => {
                let len = self.length()?;
                Tag::LongArray(self.array(len, i64::from_be_bytes)?)
            }
            other => return Err(NbtError::InvalidTagType(other)),
        })
    }
}

pub(crate) fn write_length(out: &mut Vec<u8>, len: usize) {
    out.extend(i32::try_from(len).unwrap_or(i32::MAX).to_be_bytes());
}

pub(crate) fn write_string(out: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    let len = u16::try_from(bytes.len()).unwrap_or(u16::MAX);
    out.extend(len.to_be_bytes());
    out.extend(bytes.get(..usize::from(len)).unwrap_or(bytes));
}

fn write_compound(out: &mut Vec<u8>, compound: &Compound) {
    for (name, tag) in compound.iter() {
        out.push(tag.type_id());
        write_string(out, name);
        write_payload(out, tag);
    }
    out.push(TAG_END);
}

fn write_payload(out: &mut Vec<u8>, tag: &Tag) {
    match tag {
        Tag::Byte(v) => out.extend(v.to_be_bytes()),
        Tag::Short(v) => out.extend(v.to_be_bytes()),
        Tag::Int(v) => out.extend(v.to_be_bytes()),
        Tag::Long(v) => out.extend(v.to_be_bytes()),
        Tag::Float(v) => out.extend(v.to_be_bytes()),
        Tag::Double(v) => out.extend(v.to_be_bytes()),
        Tag::ByteArray(values) => {
            write_length(out, values.len());
            out.extend(values);
        }
        Tag::String(value) => write_string(out, value),
        Tag::List(list) => {
            out.push(list.element_type);
            write_length(out, list.items.len());
            for item in &list.items {
                write_payload(out, item);
            }
        }
        Tag::Compound(compound) => write_compound(out, compound),
        Tag::IntArray(values) => {
            write_length(out, values.len());
            for value in values {
                out.extend(value.to_be_bytes());
            }
        }
        Tag::LongArray(values) => {
            write_length(out, values.len());
            for value in values {
                out.extend(value.to_be_bytes());
            }
        }
    }
}
