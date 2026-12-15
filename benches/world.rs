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
