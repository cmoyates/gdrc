//! Synthetic world data for benchmarks.

use gdrc::nbt::{Compound, List, NbtFile, Tag};
use serde_json::Value;

/// The synthetic chunk data recorded by gdpc's `test_world_slice.py` (first scenario).
const WORLD_SLICE_FIXTURE: &str = include_str!("../../tests/fixtures/world_slice.json");

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

/// GDMC-format chunk data: `chunks_x * chunks_z` copies of the fixture's first chunk, x fastest.
/// Covers the rect `(0, 0)..(16 chunks_x, 16 chunks_z)`.
///
/// # Panics
///
/// If the fixture is malformed or the chunk count overflows.
pub fn world_nbt(chunks_x: usize, chunks_z: usize) -> NbtFile {
    let fixture: Value = serde_json::from_str(WORLD_SLICE_FIXTURE).unwrap();
    let hex = fixture
        .pointer("/scenarios/0/chunksHex")
        .and_then(Value::as_str)
        .unwrap();
    let template = NbtFile::from_bytes(&hex_to_bytes(hex)).unwrap();
    let Some(Tag::List(chunks)) = template.root.get("Chunks") else {
        return template;
    };
    let chunk = chunks.items.first().cloned().unwrap();
    let mut root = Compound::new();
    root.push(
        "Chunks",
        Tag::List(List {
            element_type: chunks.element_type,
            items: vec![chunk; chunks_x.checked_mul(chunks_z).unwrap()],
        }),
    );
    NbtFile {
        name: template.name.clone(),
        root,
    }
}

/// A small deterministic generator (LCG) for the synthetic world.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % bound
    }
}

/// Packs `values` of `bits` bits into longs, Minecraft style (entries do not span longs).
fn pack(values: &[u64], bits: u32) -> Vec<i64> {
    let per_long = usize::try_from(64 / bits).unwrap();
    values
        .chunks(per_long)
        .map(|chunk| {
            let mut long = 0_u64;
            for (index, &value) in chunk.iter().enumerate() {
                long |= value << (u32::try_from(index).unwrap() * bits);
            }
            i64::from_ne_bytes(long.to_ne_bytes())
        })
        .collect()
}

fn bits_for(palette_len: usize, minimum: u32) -> u32 {
    let needed = usize::BITS - palette_len.saturating_sub(1).leading_zeros();
    needed.max(minimum)
}

fn string(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

/// A block state palette entry: `Name` plus optional `Properties`.
fn state(name: &str, properties: &[(&str, &str)]) -> Tag {
    let mut entry = Compound::new();
    entry.push("Name", string(name));
    if !properties.is_empty() {
        let mut props = Compound::new();
        for (key, value) in properties {
            props.push(*key, string(value));
        }
        entry.push("Properties", Tag::Compound(props));
    }
    Tag::Compound(entry)
}

fn compound_list(items: Vec<Tag>) -> Tag {
    Tag::List(List {
        element_type: 10,
        items,
    })
}

/// A palette and packed data for a 16³ section (or 4³ biome grid) with `len` entries drawn from
/// `palette` (weighted towards the first entries).
fn paletted(palette: Vec<Tag>, len: usize, min_bits: u32, rng: &mut Lcg) -> Compound {
    let mut out = Compound::new();
    let palette_len = palette.len();
    out.push(
        "palette",
        Tag::List(List {
            element_type: palette.first().map_or(10, Tag::type_id),
            items: palette,
        }),
    );
    if palette_len > 1 {
        let n = u64::try_from(palette_len).unwrap();
        let values: Vec<u64> = (0..len)
            .map(|_| {
                let roll = rng.next(4 * n);
                if roll < 2 * n { 0 } else { roll % n }
            })
            .collect();
        out.push(
            "data",
            Tag::LongArray(pack(&values, bits_for(palette_len, min_bits))),
        );
    }
    out
}

fn chunk(chunk_x: i32, chunk_z: i32, rng: &mut Lcg) -> Tag {
    let mut chunk = Compound::new();
    chunk.push("DataVersion", Tag::Int(4671));
    chunk.push("xPos", Tag::Int(chunk_x));
    chunk.push("zPos", Tag::Int(chunk_z));
    chunk.push("yPos", Tag::Int(-4));
    chunk.push("Status", string("minecraft:full"));
    let mut sections = Vec::new();
    for y in -4_i32..20 {
        let palette = match y {
            ..0 => vec![
                state("minecraft:deepslate", &[("axis", "y")]),
                state("minecraft:tuff", &[]),
                state("minecraft:deepslate_iron_ore", &[]),
                state("minecraft:deepslate_coal_ore", &[]),
                state("minecraft:cave_air", &[]),
                state("minecraft:lava", &[("level", "0")]),
            ],
            0..3 => vec![
                state("minecraft:stone", &[]),
                state("minecraft:granite", &[]),
                state("minecraft:diorite", &[]),
                state("minecraft:andesite", &[]),
                state("minecraft:iron_ore", &[]),
                state("minecraft:coal_ore", &[]),
                state("minecraft:gravel", &[]),
                state("minecraft:dirt", &[]),
                state("minecraft:cave_air", &[]),
                state("minecraft:water", &[("level", "0")]),
            ],
            3..5 => vec![
                state("minecraft:air", &[]),
                state("minecraft:stone", &[]),
                state("minecraft:dirt", &[]),
                state("minecraft:grass_block", &[("snowy", "false")]),
                state("minecraft:short_grass", &[]),
                state("minecraft:oak_log", &[("axis", "y")]),
                state(
                    "minecraft:oak_leaves",
                    &[
                        ("distance", "1"),
                        ("persistent", "false"),
                        ("waterlogged", "false"),
                    ],
                ),
                state(
                    "minecraft:oak_leaves",
                    &[
                        ("distance", "2"),
                        ("persistent", "false"),
                        ("waterlogged", "false"),
                    ],
                ),
                state("minecraft:poppy", &[]),
                state(
                    "minecraft:chest",
                    &[
                        ("facing", "north"),
                        ("type", "single"),
                        ("waterlogged", "false"),
                    ],
                ),
            ],
            _ => vec![state("minecraft:air", &[])],
        };
        let biomes = match y {
            ..0 => vec![string("minecraft:deep_dark")],
            0..5 => vec![
                string("minecraft:plains"),
                string("minecraft:forest"),
                string("minecraft:river"),
            ],
            _ => vec![string("minecraft:plains")],
        };
        let mut section = Compound::new();
        section.push("Y", Tag::Byte(i8::try_from(y).unwrap()));
        section.push(
            "block_states",
            Tag::Compound(paletted(palette, 4096, 4, rng)),
        );
        section.push("biomes", Tag::Compound(paletted(biomes, 64, 1, rng)));
        section.push("SkyLight", Tag::ByteArray(vec![0xff; 2048]));
        sections.push(Tag::Compound(section));
    }
    chunk.push("sections", compound_list(sections));
    let mut heightmaps = Compound::new();
    for name in [
        "MOTION_BLOCKING",
        "MOTION_BLOCKING_NO_LEAVES",
        "OCEAN_FLOOR",
        "WORLD_SURFACE",
    ] {
        let values: Vec<u64> = (0..256).map(|_| 128 + rng.next(24)).collect();
        heightmaps.push(name, Tag::LongArray(pack(&values, 9)));
    }
    chunk.push("Heightmaps", Tag::Compound(heightmaps));
    let mut entities = Vec::new();
    for index in 0..2 {
        let mut entity = Compound::new();
        entity.push("id", string("minecraft:chest"));
        entity.push("x", Tag::Int(chunk_x * 16 + 3 + index * 5));
        entity.push("y", Tag::Int(66));
        entity.push("z", Tag::Int(chunk_z * 16 + 7));
        entity.push("keepPacked", Tag::Byte(0));
        let mut item = Compound::new();
        item.push("Slot", Tag::Byte(0));
        item.push("id", string("minecraft:bread"));
        item.push("count", Tag::Int(3));
        entity.push("Items", compound_list(vec![Tag::Compound(item)]));
        entities.push(Tag::Compound(entity));
    }
    chunk.push("block_entities", compound_list(entities));
    Tag::Compound(chunk)
}

/// Realistic GDMC-format chunk data: `chunks_x * chunks_z` generated chunks (x fastest) of 24
/// sections from y = -64, with 6–10-entry palettes (4-bit block states, some with properties),
/// 1–3 biomes per section, the four default heightmaps (9-bit) and two chest block entities per
/// chunk. Covers the rect `(0, 0)..(16 chunks_x, 16 chunks_z)`.
///
/// # Panics
///
/// If a size overflows.
pub fn realistic_world_nbt(chunks_x: usize, chunks_z: usize) -> NbtFile {
    let mut rng = Lcg(0x5eed);
    let mut items = Vec::new();
    for z in 0..chunks_z {
        for x in 0..chunks_x {
            items.push(chunk(
                i32::try_from(x).unwrap(),
                i32::try_from(z).unwrap(),
                &mut rng,
            ));
        }
    }
    let mut root = Compound::new();
    root.push("Chunks", compound_list(items));
    NbtFile {
        name: String::new(),
        root,
    }
}
