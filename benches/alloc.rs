//! Allocation counts and bytes of key workloads, through `divan::AllocProfiler`. The times here
//! include the profiler's overhead: compare them only within this file. Read the `alloc`,
//! `dealloc` and `grow` rows of `cargo bench --bench alloc`.
#![expect(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    reason = "benchmark code: failures abort the run; inputs are small constants"
)]

#[path = "common/scenes.rs"]
pub mod scenes;
#[path = "common/stub_server.rs"]
pub mod stub_server;
#[path = "common/world_data.rs"]
pub mod world_data;

use std::hint::black_box;
use std::sync::LazyLock;

use divan::{AllocProfiler, Bencher};
use gdrc::block::Block;
use gdrc::editor::{Editor, EditorOptions, FlushMethod};
use gdrc::nbt::NbtFile;
use gdrc::vector_tools::{Rect, loop_3d};
use gdrc::world_slice::WorldSlice;
use glam::{IVec2, IVec3};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

static SERVER: LazyLock<stub_server::StubServer> = LazyLock::new(|| {
    stub_server::StubServer::start(world_data::realistic_world_nbt(4, 4).to_bytes())
});

fn editor(method: FlushMethod, caching: bool) -> Editor {
    let mut editor = Editor::new(EditorOptions {
        buffering: true,
        buffer_limit: 1 << 20,
        caching,
        flush_method: method,
        host: SERVER.host().to_owned(),
        retries: 0,
        ..EditorOptions::default()
    });
    editor.set_palette_picker(|palette| palette.first());
    editor
        .place_block(
            IVec3::new(0, -1000, 0),
            &Block::new("minecraft:stone"),
            None,
        )
        .unwrap();
    editor.flush_buffer().unwrap();
    editor
}

/// Flushing the 26k-block scene (buffer filled outside the timed part).
#[divan::bench(args = ["Blocks", "Structure", "Fill", "Auto"])]
fn flush_scene(bencher: Bencher<'_, '_>, method: &str) {
    let method = match method {
        "Structure" => FlushMethod::Structure,
        "Fill" => FlushMethod::Fill,
        "Auto" => FlushMethod::Auto,
        _ => FlushMethod::Blocks,
    };
    bencher
        .with_inputs(|| {
            let mut editor = editor(method, false);
            scenes::scene(&mut editor);
            editor
        })
        .bench_local_values(|mut editor| {
            editor.flush_buffer().unwrap();
            editor
        });
}

/// 4096 `place_block` calls into the buffer (no flush), with caching off and on.
#[divan::bench(args = [false, true])]
fn place_4096_block_by_block(bencher: Bencher<'_, '_>, caching: bool) {
    let stone = Block::new("minecraft:stone");
    bencher
        .with_inputs(|| editor(FlushMethod::Auto, caching))
        .bench_local_values(|mut editor| {
            for position in loop_3d(IVec3::ZERO, IVec3::splat(16)) {
                editor.place_block(position, &stone, None).unwrap();
            }
            editor
        });
}

/// Loading and caching the 4×4-chunk realistic slice (request, decode, slice, decay grid).
#[divan::bench]
fn cache_world_slice(bencher: Bencher<'_, '_>) {
    let rect = Rect::new(IVec2::ZERO, IVec2::splat(64));
    bencher
        .with_inputs(|| editor(FlushMethod::Auto, false))
        .bench_local_values(|mut editor| {
            editor.cache_world_slice(Some(rect), None).unwrap();
            editor
        });
}

fn real_slice() -> WorldSlice {
    WorldSlice::from_nbt(
        Rect::new(IVec2::ZERO, IVec2::splat(64)),
        world_data::realistic_world_nbt(4, 4),
        None,
    )
    .unwrap()
}

/// Decoding the 4×4-chunk realistic NBT.
#[divan::bench]
fn nbt_decode(bencher: Bencher<'_, '_>) {
    let bytes = world_data::realistic_world_nbt(4, 4).to_bytes();
    bencher.bench(|| NbtFile::from_bytes(black_box(&bytes)).unwrap());
}

/// 4096 `get_block` calls in one chunk section of the realistic slice.
#[divan::bench]
fn slice_get_block(bencher: Bencher<'_, '_>) {
    let slice = real_slice();
    let base = slice.bounding_box().offset + IVec3::new(0, 128, 0);
    let positions: Vec<IVec3> = loop_3d(base, base + IVec3::splat(16)).collect();
    bencher.bench(|| {
        positions
            .iter()
            .filter(|&&position| slice.get_block(black_box(position)).is_ok())
            .count()
    });
}

/// The biome of the 384 4×4×4 groups of one chunk column: `get_biome` allocates a `String` per
/// call, `biome_str` borrows.
#[divan::bench(args = ["get_biome", "biome_str"])]
fn slice_get_biome(bencher: Bencher<'_, '_>, accessor: &str) {
    let slice = real_slice();
    let base = slice.bounding_box().offset;
    let borrowed = accessor == "biome_str";
    bencher.bench(|| {
        for group in loop_3d(IVec3::ZERO, IVec3::new(4, 96, 4)) {
            let position = black_box(base + group * 4);
            if borrowed {
                black_box(slice.biome_str(position).unwrap());
            } else {
                black_box(slice.get_biome(position).unwrap());
            }
        }
    });
}

/// `get_primary_biome_in_chunk` for the 24 sections of one chunk column.
#[divan::bench]
fn slice_primary_biome(bencher: Bencher<'_, '_>) {
    let slice = real_slice();
    let base = slice.bounding_box().offset;
    bencher.bench(|| {
        (0..24)
            .filter_map(|y| {
                slice
                    .get_primary_biome_in_chunk(black_box(base + IVec3::new(0, y * 16, 0)))
                    .unwrap()
            })
            .count()
    });
}
