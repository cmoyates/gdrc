//! Reading the world: NBT decoding and `WorldSlice` construction and lookups, on synthetic chunk
//! data. Run: `cargo bench --bench world`.
#![expect(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    reason = "benchmark code: setup failures abort the run; inputs are small constants"
)]

#[path = "common/world_data.rs"]
pub mod world_data;

use std::hint::black_box;

use divan::{Bencher, counter::ItemsCount};
use gdrc::nbt::NbtFile;
use gdrc::vector_tools::{Rect, loop_3d};
use gdrc::world_slice::WorldSlice;
use glam::{IVec2, IVec3};

fn main() {
    divan::main();
}

/// Side lengths in chunks.
const CHUNKS: [usize; 3] = [1, 4, 8];

fn rect(chunks: usize) -> Rect {
    let side = i32::try_from(chunks).unwrap().checked_mul(16).unwrap();
    Rect::new(IVec2::ZERO, IVec2::splat(side))
}

#[divan::bench(args = CHUNKS)]
fn nbt_decode(bencher: Bencher<'_, '_>, chunks: usize) {
    let bytes = world_data::world_nbt(chunks, chunks).to_bytes();
    bencher.bench(|| NbtFile::from_bytes(black_box(&bytes)).unwrap());
}

#[divan::bench(args = CHUNKS)]
fn nbt_encode(bencher: Bencher<'_, '_>, chunks: usize) {
    let nbt = world_data::world_nbt(chunks, chunks);
    bencher.bench(|| black_box(&nbt).to_bytes());
}

#[divan::bench(args = CHUNKS)]
fn slice_from_nbt(bencher: Bencher<'_, '_>, chunks: usize) {
    let nbt = world_data::world_nbt(chunks, chunks);
    bencher
        .with_inputs(|| nbt.clone())
        .bench_values(|nbt| WorldSlice::from_nbt(rect(chunks), nbt, None).unwrap());
}

/// Every block in a 16×16×16 region of a 4×4-chunk slice.
#[divan::bench]
fn slice_get_block(bencher: Bencher<'_, '_>) {
    let slice = WorldSlice::from_nbt(rect(4), world_data::world_nbt(4, 4), None).unwrap();
    let base = slice.bounding_box().offset;
    let positions: Vec<IVec3> = loop_3d(base, base + IVec3::splat(16)).collect();
    let found = positions
        .iter()
        .filter(|&&p| slice.get_block(p).is_ok())
        .count();
    assert_eq!(found, positions.len(), "every position is inside the slice");
    bencher.counter(ItemsCount::new(positions.len())).bench(|| {
        positions
            .iter()
            .filter(|&&position| slice.get_block(black_box(position)).is_ok())
            .count()
    });
}

#[divan::bench]
fn slice_get_biome(bencher: Bencher<'_, '_>) {
    let slice = WorldSlice::from_nbt(rect(4), world_data::world_nbt(4, 4), None).unwrap();
    let base = slice.bounding_box().offset;
    let positions: Vec<IVec3> = loop_3d(base, base + IVec3::new(16, 4, 16)).collect();
    let found = positions
        .iter()
        .filter(|&&p| slice.get_biome(p).is_ok())
        .count();
    assert_eq!(found, positions.len(), "every position is inside the slice");
    bencher.counter(ItemsCount::new(positions.len())).bench(|| {
        positions
            .iter()
            .filter(|&&position| slice.get_biome(black_box(position)).is_ok())
            .count()
    });
}

// --- Realistic chunks (`world_data::realistic_world_nbt`): 24 sections, varied palettes ----

/// Side lengths in chunks for the realistic data.
const REALISTIC_CHUNKS: [usize; 2] = [4, 8];

#[divan::bench(args = REALISTIC_CHUNKS)]
fn real_nbt_decode(bencher: Bencher<'_, '_>, chunks: usize) {
    let bytes = world_data::realistic_world_nbt(chunks, chunks).to_bytes();
    bencher
        .counter(divan::counter::BytesCount::new(bytes.len()))
        .bench(|| NbtFile::from_bytes(black_box(&bytes)).unwrap());
}

#[divan::bench(args = REALISTIC_CHUNKS)]
fn real_slice_from_nbt(bencher: Bencher<'_, '_>, chunks: usize) {
    let nbt = world_data::realistic_world_nbt(chunks, chunks);
    bencher
        .with_inputs(|| nbt.clone())
        .bench_values(|nbt| WorldSlice::from_nbt(rect(chunks), nbt, None).unwrap());
}

fn real_slice() -> WorldSlice {
    WorldSlice::from_nbt(rect(4), world_data::realistic_world_nbt(4, 4), None).unwrap()
}

/// Every block of one chunk column (16×384×16, in x, y, z order as `loop_3d` gives), in a
/// 4×4-chunk realistic slice (with block entities).
#[divan::bench]
fn real_get_block_column(bencher: Bencher<'_, '_>) {
    let slice = real_slice();
    let base = slice.bounding_box().offset;
    let positions: Vec<IVec3> = loop_3d(base, base + IVec3::new(16, 384, 16)).collect();
    bencher.counter(ItemsCount::new(positions.len())).bench(|| {
        positions
            .iter()
            .filter(|&&position| slice.get_block(black_box(position)).is_ok())
            .count()
    });
}

/// 4096 blocks at scattered positions over the whole realistic slice.
#[divan::bench]
fn real_get_block_random(bencher: Bencher<'_, '_>) {
    let slice = real_slice();
    let base = slice.bounding_box().offset;
    let mut seed: u32 = 99;
    let positions: Vec<IVec3> = (0..4096)
        .map(|_| {
            let mut next = |bound: u32| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                i32::try_from((seed >> 8) % bound).unwrap()
            };
            base + IVec3::new(next(64), next(384), next(64))
        })
        .collect();
    bencher.counter(ItemsCount::new(positions.len())).bench(|| {
        positions
            .iter()
            .filter(|&&position| slice.get_block(black_box(position)).is_ok())
            .count()
    });
}

/// The biome of every 4×4×4 group of one chunk column.
#[divan::bench]
fn real_get_biome_column(bencher: Bencher<'_, '_>) {
    let slice = real_slice();
    let base = slice.bounding_box().offset;
    let positions: Vec<IVec3> = loop_3d(IVec3::ZERO, IVec3::new(4, 96, 4))
        .map(|group| base + group * 4)
        .collect();
    bencher.counter(ItemsCount::new(positions.len())).bench(|| {
        positions
            .iter()
            .filter(|&&position| slice.get_biome(black_box(position)).is_ok())
            .count()
    });
}

/// The biome of every 4×4×4 group of one chunk column, through `get_biome` (allocating a
/// `String`) or `biome_str` (borrowed); each result goes through `black_box` so it is built.
#[divan::bench(args = ["get_biome", "biome_str"])]
fn real_biome_column_by(bencher: Bencher<'_, '_>, accessor: &str) {
    let slice = real_slice();
    let base = slice.bounding_box().offset;
    let positions: Vec<IVec3> = loop_3d(IVec3::ZERO, IVec3::new(4, 96, 4))
        .map(|group| base + group * 4)
        .collect();
    let borrowed = accessor == "biome_str";
    bencher.counter(ItemsCount::new(positions.len())).bench(|| {
        for &position in &positions {
            if borrowed {
                black_box(slice.biome_str(black_box(position)).unwrap());
            } else {
                black_box(slice.get_biome(black_box(position)).unwrap());
            }
        }
    });
}

/// `get_primary_biome_in_chunk` for every section of one chunk column.
#[divan::bench]
fn real_primary_biome_column(bencher: Bencher<'_, '_>) {
    let slice = real_slice();
    let base = slice.bounding_box().offset;
    let positions: Vec<IVec3> = (0..24).map(|y| base + IVec3::new(0, y * 16, 0)).collect();
    bencher.counter(ItemsCount::new(positions.len())).bench(|| {
        positions
            .iter()
            .filter_map(|&position| {
                slice
                    .get_primary_biome_in_chunk(black_box(position))
                    .unwrap()
            })
            .count()
    });
}
