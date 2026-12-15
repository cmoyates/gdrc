//! The library as a whole: an `Editor` placing and reading blocks through a local stub of the
//! GDMC HTTP interface (`stub_server::StubServer`), so the numbers include request building, the
//! transform, block caching, buffering and response parsing, plus loopback HTTP.
//!
//! Run: `cargo bench --bench editor`.
#![expect(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    reason = "benchmark code: setup failures abort the run; inputs are small constants"
)]

#[path = "common/stub_server.rs"]
pub mod stub_server;
#[path = "common/world_data.rs"]
pub mod world_data;

use std::hint::black_box;

use divan::Bencher;
use gdrc::block::{Block, BlockStates};
use gdrc::editor::{BlockOrPalette, Editor, EditorOptions, FlushMethod, Palette};
use gdrc::geometry::{place_cuboid, place_cuboid_hollow, place_cylinder, place_line, place_sphere};
use gdrc::transform::Transform;
use gdrc::vector_tools::{Axis, Rect, Rotation, loop_3d};
use glam::{BVec3, IVec2, IVec3};
use std::sync::LazyLock;

fn main() {
    divan::main();
}

/// One server for the whole run, serving 4×4 chunks.
static SERVER: LazyLock<stub_server::StubServer> =
    LazyLock::new(|| stub_server::StubServer::start(world_data::world_nbt(4, 4).to_bytes()));

/// An editor on the stub, with gdpc's defaults except buffering and caching (as most builds use
/// them), and a rotated, flipped local transform.
fn editor() -> Editor {
    let mut editor = Editor::new(EditorOptions {
        // Times the PUT /blocks path (comparable across versions).
        flush_method: FlushMethod::Blocks,
        buffering: true,
        caching: true,
        host: SERVER.host().to_owned(),
        retries: 0,
        transform: Transform::new(
            IVec3::new(3, 0, 5),
            Rotation::Quarter,
            BVec3::new(true, false, false),
        ),
        ..EditorOptions::default()
    });
    editor.set_palette_picker(|palette| palette.first());
    editor
}

/// Places a filled 16³ cube (4096 blocks) and flushes.
#[divan::bench]
fn cuboid_16(bencher: Bencher<'_, '_>) {
    let stone = Block::new("minecraft:stone");
    bencher
        .with_inputs(editor)
        .bench_local_values(|mut editor| {
            place_cuboid(&mut editor, IVec3::ZERO, IVec3::splat(15), &stone, None).unwrap();
            editor.flush_buffer().unwrap();
        });
}

/// A small house: hollow walls from a palette, a stair roof line, a round tower, a dome.
#[divan::bench]
fn house(bencher: Bencher<'_, '_>) {
    let bricks = [
        Block::new("minecraft:stone_bricks"),
        Block::new("minecraft:mossy_stone_bricks"),
        Block::new("minecraft:cracked_stone_bricks"),
    ];
    let stairs = Block {
        states: BlockStates::from([("facing", "north"), ("half", "bottom")]),
        ..Block::new("minecraft:oak_stairs")
    };
    let glass = Block::new("minecraft:glass");
    bencher
        .with_inputs(editor)
        .bench_local_values(|mut editor| {
            let walls: BlockOrPalette<'_> = Palette::try_from(&bricks).unwrap().into();
            place_cuboid_hollow(&mut editor, IVec3::ZERO, IVec3::new(15, 7, 11), walls, None)
                .unwrap();
            place_line(
                &mut editor,
                IVec3::new(0, 8, 0),
                IVec3::new(15, 8, 0),
                &stairs,
                1,
                None,
            )
            .unwrap();
            place_cylinder(
                &mut editor,
                IVec3::new(20, 0, 5),
                IVec2::splat(7),
                12,
                walls,
                Axis::Y,
                true,
                false,
                None,
            )
            .unwrap();
            place_sphere(&mut editor, IVec3::new(20, 12, 5), 7, &glass, true, None).unwrap();
            editor.flush_buffer().unwrap();
        });
}

/// Reads 4096 blocks inside a cached world slice (served from the slice, no requests).
#[divan::bench]
fn get_block_cached_slice(bencher: Bencher<'_, '_>) {
    bencher
        .with_inputs(|| {
            let mut editor = editor();
            editor.set_transform(Transform::default());
            let base = editor
                .cache_world_slice(Some(Rect::new(IVec2::ZERO, IVec2::splat(64))), None)
                .unwrap()
                .bounding_box()
                .offset;
            let positions: Vec<IVec3> = loop_3d(base, base + IVec3::splat(16)).collect();
            let found = positions
                .iter()
                .filter(|&&p| editor.get_block(p).is_ok())
                .count();
            assert_eq!(
                found,
                positions.len(),
                "every block comes from the cached slice"
            );
            (editor, positions)
        })
        .bench_local_refs(|(editor, positions)| {
            positions
                .iter()
                .filter(|&&position| editor.get_block(black_box(position)).is_ok())
                .count()
        });
}
