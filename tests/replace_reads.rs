//! `replace` filters read the blocks they would overwrite. With [`ReplaceReads::Batched`] (the
//! default) a multi-block placement reads them in a few box requests instead of one request per
//! block; the result must be what [`ReplaceReads::PerBlock`] (GDPC's way) gives.

#![cfg(test)]

pub mod common;

use std::collections::HashMap;
use std::sync::Arc;

use common::world_server::WorldServer;
use gdrc::block::Block;
use gdrc::editor::{Editor, EditorOptions, FlushMethod, Palette, ReplaceReads};
use gdrc::geometry::place_cuboid;
use gdrc::model::Model;
use gdrc::nbt::NbtFile;
use gdrc::transform::Transform;
use gdrc::vector_tools::{Rect, Rotation};
use gdrc::world_slice::WorldSlice;
use glam::{BVec3, IVec2, IVec3};

const AIR: &str = "minecraft:air";
const WATER: &str = "minecraft:water";
const GRASS: &str = "minecraft:short_grass";

/// Stone below y = 0; water, grass or dirt at y = 0 (by `x + z`); air above.
fn terrain(position: IVec3) -> &'static str {
    match position.y {
        ..0 => "minecraft:stone",
        0 => match (position.x.rem_euclid(3), position.z.rem_euclid(2)) {
            (0, _) => WATER,
            (1, 0) => GRASS,
            _ => "minecraft:dirt",
        },
        _ => AIR,
    }
}

fn editor(server: &WorldServer, replace_reads: ReplaceReads, buffer_limit: usize) -> Editor {
    let mut editor = Editor::new(EditorOptions {
        host: server.host(),
        retries: 0,
        flush_method: FlushMethod::Blocks,
        buffer_limit,
        replace_reads,
        ..EditorOptions::default()
    });
    // Deterministic palettes: cycle through the blocks.
    let mut next = 0_usize;
    editor.set_palette_picker(move |palette: Palette<'_>| {
        let block = palette
            .get(next.checked_rem(palette.len().get()).unwrap())
            .unwrap();
        next = next.wrapping_add(1);
        block
    });
    editor
}

/// What a scenario did: its result, the world afterwards, and the blocks it sent.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: String,
    world: Vec<(IVec3, String)>,
    blocks_put: usize,
}

/// `GET /blocks` requests per mode.
#[derive(Debug, Clone, Copy)]
struct Reads {
    per_block: usize,
    batched: usize,
}

/// Runs `scenario` once per mode on a fresh world; returns both outcomes and the read counts.
fn run_both(
    buffer_limit: usize,
    scenario: impl Fn(&mut Editor) -> String,
) -> (Outcome, Outcome, Reads) {
    let run = |mode| {
        let server = WorldServer::start(terrain);
        let mut editor = editor(&server, mode, buffer_limit);
        let result = scenario(&mut editor);
        editor.flush_buffer().unwrap();
        let outcome = Outcome {
            result,
            world: server.placed(),
            blocks_put: server.blocks_put(),
        };
        (outcome, server.block_reads())
    };
    let (per_block, per_block_reads) = run(ReplaceReads::PerBlock);
    let (batched, batched_reads) = run(ReplaceReads::Batched);
    assert!(!per_block.world.is_empty(), "the scenario placed nothing");
    let reads = Reads {
        per_block: per_block_reads,
        batched: batched_reads,
    };
    (per_block, batched, reads)
}

fn stone() -> Block {
    Block::new("minecraft:stone")
}

#[test]
fn batched_is_the_default() {
    assert_eq!(
        EditorOptions::default().replace_reads,
        ReplaceReads::Batched
    );
}

/// #28's `little_house` foundation: a 9×4×7 cuboid filling dips under a floor.
#[test]
fn cuboid_reads_one_box_per_section() {
    let foundation = |editor: &mut Editor| {
        let replace = [AIR, WATER, GRASS];
        let placed = place_cuboid(
            editor,
            IVec3::new(0, -1, 0),
            IVec3::new(8, 2, 6),
            &stone(),
            Some(&replace),
        );
        format!("{placed:?}")
    };
    let (per_block, batched, reads) = run_both(1024, foundation);
    assert_eq!(batched, per_block);
    // y = -1 and y = 0..=2 are in two sections.
    assert_eq!(reads.batched, 2);
    assert_eq!(reads.per_block, 252, "GDPC's way: one read per block");
}

/// Repeated positions, a buffer that flushes mid-call, and a palette: later visits must see the
/// call's own placements, as with per-block reads.
#[test]
fn repeats_and_mid_call_flushes_see_the_calls_own_placements() {
    let line: Vec<IVec3> = (0..40).map(|x| IVec3::new(x, 0, x % 5)).collect();
    let twice: Vec<IVec3> = line.iter().chain(&line).copied().collect();
    let palette = [Block::new("minecraft:glass"), Block::new(WATER)];
    let scenario = |editor: &mut Editor| {
        let placed = editor.place_blocks(
            twice.iter().copied(),
            Palette::new(&palette).unwrap(),
            Some(&[WATER, GRASS]),
        );
        format!("{placed:?}")
    };
    let (per_block, batched, reads) = run_both(7, scenario);
    assert_eq!(batched, per_block);
    // Revisits read the blocks the call placed again (from the server once flushed).
    assert!(reads.batched * 2 < reads.per_block, "{reads:?}");
}

#[test]
fn transformed_placement_matches() {
    let scenario = |editor: &mut Editor| {
        editor.set_transform(Transform::new(
            IVec3::new(100, 0, -37),
            Rotation::Quarter,
            BVec3::new(true, false, false),
        ));
        let placed = place_cuboid(
            editor,
            IVec3::new(-3, -1, 2),
            IVec3::new(20, 1, 9),
            &stone(),
            Some(&[AIR, WATER]),
        );
        format!("{placed:?}")
    };
    let (per_block, batched, reads) = run_both(64, scenario);
    assert_eq!(batched, per_block);
    assert!(reads.batched <= 8, "{reads:?}");
}

#[test]
fn caching_editor_matches() {
    let scenario = |editor: &mut Editor| {
        editor.set_caching(true);
        let first = place_cuboid(
            editor,
            IVec3::new(0, 0, 0),
            IVec3::new(5, 0, 5),
            &Block::new("minecraft:glass"),
            Some(&[WATER]),
        );
        // A second pass over the same area, partly answered by the cache.
        let second = place_cuboid(
            editor,
            IVec3::new(-2, 0, -2),
            IVec3::new(7, 1, 7),
            &stone(),
            Some(&[GRASS, AIR, "minecraft:glass"]),
        );
        format!("{first:?} {second:?}")
    };
    let (per_block, batched, _) = run_both(1024, scenario);
    assert_eq!(batched, per_block);
}

#[test]
fn model_build_reads_in_batches() {
    let size = IVec3::new(6, 2, 5);
    let blocks: Vec<Option<Block>> = (0..size.x * size.y * size.z)
        .map(|index| (index % 7 != 0).then(stone))
        .collect();
    let model = Model::new(size, Some(blocks)).unwrap();
    let scenario = |editor: &mut Editor| {
        let built = model.build(
            editor,
            IVec3::new(3, -1, 4),
            &HashMap::new(),
            Some(&[WATER, GRASS, AIR]),
        );
        format!("{built:?}")
    };
    let (per_block, batched, reads) = run_both(16, scenario);
    assert_eq!(batched, per_block);
    assert!(reads.batched <= 2, "{reads:?}");
}

/// A position that fails to transform stops the placement after the earlier ones, in both modes.
#[test]
fn transform_overflow_places_the_earlier_positions_then_errs() {
    let scenario = |editor: &mut Editor| {
        editor.set_transform(IVec3::new(i32::MAX - 3, 0, 0));
        let placed = editor.place_blocks(
            [
                IVec3::ZERO,
                IVec3::new(1, 0, 0),
                IVec3::new(9, 0, 0),
                IVec3::new(2, 0, 0),
            ],
            &stone(),
            Some(&[WATER, GRASS, "minecraft:dirt"]),
        );
        format!("{}", placed.is_err())
    };
    let (per_block, batched, _) = run_both(1024, scenario);
    assert_eq!(per_block.result, "true");
    assert_eq!(batched, per_block);
}

/// A slice loaded outside the editor can be shared with it: reads it covers need no request.
#[test]
fn shared_world_slice_answers_replace_reads() {
    let fixture = common::load_fixture("world_slice");
    let hex = fixture
        .pointer("/scenarios/0/chunksHex")
        .and_then(serde_json::Value::as_str)
        .unwrap();
    let nbt = NbtFile::from_bytes(&common::scenario::hex_to_bytes(hex)).unwrap();
    let rect = Rect::new(IVec2::ZERO, IVec2::splat(16));
    let slice = Arc::new(WorldSlice::from_nbt(rect, nbt, None).unwrap());
    let base = slice.bounding_box().offset;

    let server = WorldServer::start(terrain);
    let mut editor = editor(&server, ReplaceReads::Batched, 1024);
    editor.set_world_slice(Arc::clone(&slice));
    assert!(Arc::ptr_eq(&editor.world_slice_shared().unwrap(), &slice));

    let any_block: Vec<String> = (0..16)
        .flat_map(|x| (0..16).map(move |z| (x, z)))
        .filter_map(|(x, z)| {
            slice
                .get_block_global(base + IVec3::new(x, 0, z))
                .unwrap()
                .id
        })
        .map(|id| id.to_string())
        .collect();
    let filter: Vec<&str> = any_block.iter().map(String::as_str).collect();
    place_cuboid(
        &mut editor,
        base,
        base + IVec3::new(15, 0, 15),
        &stone(),
        Some(&filter),
    )
    .unwrap();
    assert_eq!(server.block_reads(), 0);
    assert!(server.blocks_put() > 0, "the filter matched nothing");
}
