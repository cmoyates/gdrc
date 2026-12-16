//! Usage patterns: the same work done different ways through the `Editor`, against the
//! in-process HTTP stub (`common/stub_server.rs`), to back the advice in `docs/PERFORMANCE.md`.
//!
//! Loopback HTTP to the stub costs far less than a real Minecraft server, so the request-heavy
//! patterns measured here are a lower bound on what they cost against a real game.
//! Run: `cargo bench --bench usage` (compare with `scripts/bench.py`).
#![expect(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    reason = "benchmark code: failures abort the run; inputs are small constants"
)]

#[path = "common/stub_server.rs"]
pub mod stub_server;
#[path = "common/world_data.rs"]
pub mod world_data;

use std::hint::black_box;
use std::num::NonZeroUsize;
use std::sync::LazyLock;

use divan::Bencher;
use gdrc::block::Block;
use gdrc::editor::{BlockOrPalette, Editor, EditorOptions, FlushMethod, Palette, ReplaceReads};
use gdrc::geometry::place_cuboid;
use gdrc::transform::Transform;
use gdrc::vector_tools::{Rect, Rotation, loop_3d};
use glam::{BVec3, IVec2, IVec3};

fn main() {
    divan::main();
}

static SERVER: LazyLock<stub_server::StubServer> =
    LazyLock::new(|| stub_server::StubServer::start(world_data::world_nbt(4, 4).to_bytes()));

fn options() -> EditorOptions {
    EditorOptions {
        // gdpc-style flushes (PUT /blocks); flush_method_scene compares the methods.
        flush_method: FlushMethod::Blocks,
        host: SERVER.host().to_owned(),
        retries: 0,
        ..EditorOptions::default()
    }
}

fn buffered() -> Editor {
    Editor::new(EditorOptions {
        buffering: true,
        ..options()
    })
}

static STONE: LazyLock<Block> = LazyLock::new(|| Block::new("minecraft:stone"));

/// Places a cube of `side`³ stone with `place_cuboid`, then flushes.
fn place_cube(editor: &mut Editor, side: i32) {
    place_cuboid(editor, IVec3::ZERO, IVec3::splat(side - 1), &*STONE, None).unwrap();
    editor.flush_buffer().unwrap();
}

// --- Buffering: one request per block vs batched -------------------------------------------

/// 512 `place_block` calls without buffering: one HTTP request per block. (Multi-block calls
/// such as `place_blocks` and the `geometry` placers buffer internally even when buffering is
/// off, like gdpc.)
#[divan::bench]
fn place_512_blockwise_unbuffered(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(|| Editor::new(options()))
        .bench_local_values(|mut editor| {
            for position in loop_3d(IVec3::ZERO, IVec3::splat(8)) {
                editor.place_block(position, &*STONE, None).unwrap();
            }
        });
}

/// The same 512 `place_block` calls with buffering: one request at the flush.
#[divan::bench]
fn place_512_blockwise_buffered(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(buffered)
        .bench_local_values(|mut editor| {
            for position in loop_3d(IVec3::ZERO, IVec3::splat(8)) {
                editor.place_block(position, &*STONE, None).unwrap();
            }
            editor.flush_buffer().unwrap();
        });
}

/// 16³ = 4096 blocks buffered with different buffer limits (requests = 4096 / limit).
#[divan::bench(args = [64, 256, 1024, 4096])]
fn place_4096_buffer_limit(bencher: Bencher<'_, '_>, limit: usize) {
    bencher
        .with_inputs(|| {
            let mut editor = buffered();
            editor.set_buffer_limit(limit).unwrap();
            editor
        })
        .bench_local_values(|mut editor| place_cube(&mut editor, 16));
}

/// 16³ buffered with limit 256 (16 requests), flushing on background threads
/// (`multithreading`); compare with `place_4096_buffer_limit/256`.
#[divan::bench(args = [1, 4])]
fn place_4096_multithreaded(bencher: Bencher<'_, '_>, workers: usize) {
    bencher
        .with_inputs(|| {
            let mut editor = Editor::new(EditorOptions {
                buffering: true,
                buffer_limit: 256,
                multithreading: true,
                multithreading_workers: NonZeroUsize::new(workers).unwrap(),
                ..options()
            });
            editor.set_buffer_limit(256).unwrap();
            editor
        })
        .bench_local_values(|mut editor| {
            place_cube(&mut editor, 16);
            // Dropping the editor waits for the background flushes.
            drop(editor);
        });
}

// --- Call shape: per-block calls vs one call for many positions ----------------------------

/// 16³ buffered, one `place_block` call per position.
#[divan::bench]
fn place_4096_block_by_block(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(buffered)
        .bench_local_values(|mut editor| {
            for position in loop_3d(IVec3::ZERO, IVec3::splat(16)) {
                editor.place_block(position, &*STONE, None).unwrap();
            }
            editor.flush_buffer().unwrap();
        });
}

/// 16³ buffered, one `place_blocks` call with all positions.
#[divan::bench]
fn place_4096_place_blocks(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(buffered)
        .bench_local_values(|mut editor| {
            editor
                .place_blocks(loop_3d(IVec3::ZERO, IVec3::splat(16)), &*STONE, None)
                .unwrap();
            editor.flush_buffer().unwrap();
        });
}

/// 16³ buffered, constructing a new `Block` for every position (a common anti-pattern).
#[divan::bench]
fn place_4096_new_block_each(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(buffered)
        .bench_local_values(|mut editor| {
            for position in loop_3d(IVec3::ZERO, IVec3::splat(16)) {
                let block = Block::new("minecraft:stone");
                editor.place_block(position, &block, None).unwrap();
            }
            editor.flush_buffer().unwrap();
        });
}

// --- What is placed: block vs palette, transforms, caching ----------------------------------

/// 16³ buffered from a three-block palette.
#[divan::bench]
fn place_4096_palette(bencher: Bencher<'_, '_>) {
    let bricks = [
        Block::new("minecraft:stone_bricks"),
        Block::new("minecraft:mossy_stone_bricks"),
        Block::new("minecraft:cracked_stone_bricks"),
    ];
    bencher
        .with_inputs(buffered)
        .bench_local_values(|mut editor| {
            let palette: BlockOrPalette<'_> = Palette::try_from(&bricks).unwrap().into();
            place_cuboid(&mut editor, IVec3::ZERO, IVec3::splat(15), palette, None).unwrap();
            editor.flush_buffer().unwrap();
        });
}

/// 16³ buffered with a rotated and flipped local transform, placing an oriented block.
#[divan::bench(args = ["identity", "rotated"])]
fn place_4096_stairs_transform(bencher: Bencher<'_, '_>, transform: &str) {
    let stairs: Block = Block {
        states: gdrc::block::BlockStates::from([("facing", "north"), ("half", "bottom")]),
        ..Block::new("minecraft:oak_stairs")
    };
    let transform = if transform == "rotated" {
        Transform::new(
            IVec3::new(3, 0, 5),
            Rotation::Quarter,
            BVec3::new(true, false, false),
        )
    } else {
        Transform::default()
    };
    bencher
        .with_inputs(|| {
            let mut editor = buffered();
            editor.set_transform(transform);
            editor
        })
        .bench_local_values(|mut editor| {
            place_cuboid(&mut editor, IVec3::ZERO, IVec3::splat(15), &stairs, None).unwrap();
            editor.flush_buffer().unwrap();
        });
}

/// 16³ buffered with and without the block cache (`caching`).
#[divan::bench(args = [false, true])]
fn place_4096_caching(bencher: Bencher<'_, '_>, caching: bool) {
    bencher
        .with_inputs(|| {
            Editor::new(EditorOptions {
                buffering: true,
                caching,
                ..options()
            })
        })
        .bench_local_values(|mut editor| place_cube(&mut editor, 16));
}

// --- Reading ---------------------------------------------------------------------------------

/// 64 `get_block` calls answered by the server: one HTTP request each.
#[divan::bench]
fn read_64_http(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(|| Editor::new(options()))
        .bench_local_values(|mut editor| {
            for position in loop_3d(IVec3::ZERO, IVec3::new(4, 4, 4)) {
                black_box(editor.get_block(position).unwrap());
            }
        });
}

/// Loading and caching a 64×64 world slice (one request plus decoding).
#[divan::bench]
fn read_cache_world_slice(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(|| Editor::new(options()))
        .bench_local_values(|mut editor| {
            editor
                .cache_world_slice(Some(Rect::new(IVec2::ZERO, IVec2::splat(64))), None)
                .unwrap();
            editor
        });
}

/// 4096 `get_block` calls answered from a cached world slice (no requests; caching off so
/// every read goes to the slice).
#[divan::bench]
fn read_4096_from_slice(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(|| {
            let mut editor = Editor::new(options());
            let base = editor
                .cache_world_slice(Some(Rect::new(IVec2::ZERO, IVec2::splat(64))), None)
                .unwrap()
                .bounding_box()
                .offset;
            (editor, base)
        })
        .bench_local_refs(|(editor, base)| {
            for position in loop_3d(*base, *base + IVec3::splat(16)) {
                black_box(editor.get_block(position).unwrap());
            }
        });
}

/// 4096 reads straight from the `WorldSlice` (`editor.world_slice()`), skipping the editor's
/// transform and cache bookkeeping.
#[divan::bench]
fn read_4096_slice_direct(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(|| {
            let mut editor = Editor::new(options());
            editor
                .cache_world_slice(Some(Rect::new(IVec2::ZERO, IVec2::splat(64))), None)
                .unwrap();
            editor
        })
        .bench_local_refs(|editor| {
            let slice = editor.world_slice().unwrap();
            let base = slice.bounding_box().offset;
            for position in loop_3d(base, base + IVec3::splat(16)) {
                black_box(slice.get_block(position).unwrap());
            }
        });
}

// --- Replacing ------------------------------------------------------------------------------

/// The block IDs in the 16³ cube at `base` of the editor's cached world slice.
fn ids_in_cube(editor: &Editor, base: IVec3) -> Vec<String> {
    let slice = editor.world_slice().unwrap();
    let mut ids: Vec<String> = loop_3d(base, base + IVec3::splat(16))
        .filter_map(|position| {
            slice
                .get_block_global(position)
                .unwrap()
                .id
                .map(|id| id.to_string())
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// A 16³ cube placed with a `replace` filter that every current block matches: the editor reads
/// each position before placing. `per_block`: one `GET /blocks` per position (GDPC's way,
/// [`ReplaceReads::PerBlock`]); `batched`: one `GET /blocks` for the cube (the default);
/// `cached_slice`: one `cache_world_slice` first (timed), then every read is answered from the
/// slice.
#[divan::bench(args = ["per_block", "batched", "cached_slice"])]
fn replace_4096(bencher: Bencher<'_, '_>, source: &str) {
    let probe = {
        let mut editor = Editor::new(options());
        let slice = editor
            .cache_world_slice(Some(Rect::new(IVec2::ZERO, IVec2::splat(64))), None)
            .unwrap();
        let base = slice.bounding_box().offset;
        let mut ids = ids_in_cube(&editor, base);
        ids.push("minecraft:stone".to_owned());
        (base, ids)
    };
    let (base, ids) = probe;
    let filter: Vec<&str> = ids.iter().map(String::as_str).collect();
    bencher
        .with_inputs(|| {
            Editor::new(EditorOptions {
                buffering: true,
                replace_reads: replace_reads(source),
                ..options()
            })
        })
        .bench_local_values(|mut editor| {
            if source == "cached_slice" {
                editor
                    .cache_world_slice(Some(Rect::new(IVec2::ZERO, IVec2::splat(64))), None)
                    .unwrap();
            }
            place_cuboid(
                &mut editor,
                base,
                base + IVec3::splat(15),
                &*STONE,
                Some(&filter),
            )
            .unwrap();
            editor.flush_buffer().unwrap();
            editor
        });
}

/// A 9×4×7 house foundation (issue #28) placed with a `replace` filter, without a world slice:
/// 252 reads per block, or one per 16³ section the box touches.
#[divan::bench(args = ["per_block", "batched"])]
fn replace_foundation_252(bencher: Bencher<'_, '_>, source: &str) {
    bencher
        .with_inputs(|| {
            Editor::new(EditorOptions {
                buffering: true,
                replace_reads: replace_reads(source),
                ..options()
            })
        })
        .bench_local_values(|mut editor| {
            place_cuboid(
                &mut editor,
                IVec3::new(0, 70, 0),
                IVec3::new(8, 73, 6),
                &*STONE,
                Some(&["minecraft:air", "minecraft:stone"]),
            )
            .unwrap();
            editor.flush_buffer().unwrap();
            editor
        });
}

fn replace_reads(source: &str) -> ReplaceReads {
    if source == "per_block" {
        ReplaceReads::PerBlock
    } else {
        ReplaceReads::Batched
    }
}

// --- Flush method --------------------------------------------------------------------------

/// A mixed scene: a 64×64 terrain patch (stone, dirt, grass columns of varying height) and a
/// hollow palette house. About 26k blocks.
fn scene(editor: &mut Editor) {
    let stone = Block::new("minecraft:stone");
    let dirt = Block::new("minecraft:dirt");
    let grass = Block::new("minecraft:grass_block");
    let mut seed: u32 = 12_345;
    for x in 0..64 {
        for z in 0..64 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let height = 4 + (x / 9 + z / 7) % 5 + i32::try_from((seed >> 16) % 3).unwrap();
            for y in 0..height {
                let block = if y == height - 1 {
                    &grass
                } else if y >= height - 3 {
                    &dirt
                } else {
                    &stone
                };
                editor
                    .place_block(IVec3::new(x, y, z), block, None)
                    .unwrap();
            }
        }
    }
    let bricks = [
        Block::new("minecraft:stone_bricks"),
        Block::new("minecraft:mossy_stone_bricks"),
    ];
    let palette: BlockOrPalette<'_> = Palette::try_from(&bricks).unwrap().into();
    gdrc::geometry::place_cuboid_hollow(
        editor,
        IVec3::new(8, 14, 8),
        IVec3::new(27, 23, 21),
        palette,
        None,
    )
    .unwrap();
}

/// The client-side cost of each flush method for the scene (the stub does no placement work;
/// against a real server the bulk methods are 8–29× faster end to end, see `FlushMethod`).
#[divan::bench(args = ["Blocks", "Structure", "Fill", "Auto"])]
fn flush_method_scene(bencher: Bencher<'_, '_>, method: &str) {
    let method = match method {
        "Structure" => FlushMethod::Structure,
        "Fill" => FlushMethod::Fill,
        "Auto" => FlushMethod::Auto,
        _ => FlushMethod::Blocks,
    };
    bencher
        .with_inputs(|| {
            let mut editor = Editor::new(EditorOptions {
                buffering: true,
                buffer_limit: 65_536,
                flush_method: method,
                ..options()
            });
            editor.set_palette_picker(|palette| palette.first());
            editor
        })
        .bench_local_values(|mut editor| {
            scene(&mut editor);
            editor.flush_buffer().unwrap();
            editor
        });
}
