//! Output snapshots at benchmark scale: a behavior oracle for performance work.
//!
//! The gdpc fixtures were recorded at small sizes. These cases sweep the inputs the benchmarks
//! use (and larger, flat, negative, even/odd and overflowing ones) and digest every output in
//! order, so an optimization that reorders points, drops a duplicate, changes a block string, an
//! error or a request body fails here. Digests live in `tests/snapshots/outputs.txt`;
//! regenerate them only for an intended behavior change:
//! `UPDATE_SNAPSHOTS=1 cargo nextest run --test output_snapshots`.

#![cfg(test)]
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "test inputs are small constants; a panic fails the test"
)]

pub mod common;

use std::collections::BTreeMap;
use std::fmt::{Debug, Write};
use std::path::PathBuf;

use common::scenario::ReplayServer;
use gdrc::block::{Block, BlockStates};
use gdrc::block_state_tools::{transform_axis, transform_facing, transform_rotation};
use gdrc::editor::{BlockOrPalette, Editor, EditorOptions, FlushMethod, Palette};
use gdrc::geometry::{
    place_checkered_box, place_cuboid, place_cuboid_hollow, place_cylinder, place_line,
    place_sphere, place_striped_box,
};
use gdrc::nbt::{Compound, List, NbtFile, Tag};
use gdrc::transform::Transform;
use gdrc::vector_tools::{
    Axis, Box, Rect, Rotation, circle, cylinder, ellipse, ellipsoid, filled_2d, filled_3d,
    fitting_cylinder, fitting_ellipsoid, fitting_sphere, line_2d, line_3d, line_sequence_3d,
    loop_3d, neighbors_3d, sphere,
};
use gdrc::world_slice::WorldSlice;
use glam::{BVec3, IVec2, IVec3};
use serde_json::Value;

/// FNV-1a 64 of `text`.
fn digest(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x} {}", text.len())
}

/// A case's canonical text: the `Debug` form of the result (points in order, or the error).
fn text<T: Debug>(value: &T) -> String {
    format!("{value:?}")
}

struct Snapshots(BTreeMap<String, String>);

impl Snapshots {
    fn add<T: Debug>(&mut self, name: impl Into<String>, value: &T) {
        let name = name.into();
        let previous = self.0.insert(name.clone(), digest(&text(value)));
        assert!(previous.is_none(), "duplicate snapshot name {name}");
    }
}

fn lines(s: &mut Snapshots) {
    let ends = [
        IVec3::new(16, 5, 2),
        IVec3::new(128, 42, 18),
        IVec3::new(1024, 341, 146),
        IVec3::new(-37, 12, -90),
        IVec3::new(0, 0, 0),
        IVec3::new(7, 7, 7),
    ];
    for end in ends {
        for width in [1, 2, 3, 5] {
            // Wide lines use a dense grid (slow in debug builds): sweep widths on short lines.
            let reach = end
                .x
                .unsigned_abs()
                .max(end.y.unsigned_abs())
                .max(end.z.unsigned_abs());
            if width > 1 && (reach > 128 || reach > 16 && width != 3) {
                continue;
            }
            s.add(
                format!("line_3d {end} w{width}"),
                &line_3d(IVec3::new(1, -2, 3), end, width),
            );
        }
        s.add(
            format!("line_2d {end}"),
            &line_2d(IVec2::new(-1, 4), end.truncate(), 2),
        );
    }
    s.add(
        "line_3d wide 64",
        &line_3d(IVec3::ZERO, IVec3::new(64, 21, 9), 3),
    );
    let corners: Vec<IVec3> = (0..32)
        .map(|i| IVec3::new(i * 7 % 41, i * 3 % 17, i * 11 % 37))
        .collect();
    for closed in [false, true] {
        s.add(
            format!("line_sequence closed={closed}"),
            &line_sequence_3d(&corners, closed),
        );
    }
}

fn round_shapes(s: &mut Snapshots) {
    let diameters = [
        IVec3::splat(1),
        IVec3::splat(2),
        IVec3::splat(5),
        IVec3::splat(8),
        IVec3::splat(13),
        IVec3::splat(32),
        IVec3::splat(64),
        IVec3::new(5, 9, 14),
        IVec3::new(1, 7, 3),
        IVec3::new(-6, 4, 7),
        IVec3::new(0, 4, 4),
    ];
    for diameter in diameters {
        for hollow in [false, true] {
            s.add(
                format!("ellipsoid {diameter} hollow={hollow}"),
                &ellipsoid(IVec3::new(3, -7, 11), diameter, hollow),
            );
        }
    }
    for diameter in [1, 6, 7, 20] {
        s.add(
            format!("sphere {diameter}"),
            &sphere(IVec3::ZERO, diameter, true),
        );
    }
    for axis in Axis::ALL {
        for (tube, hollow) in [(false, false), (true, false), (false, true), (true, true)] {
            for diameters in [
                IVec2::splat(7),
                IVec2::splat(8),
                IVec2::new(5, 12),
                IVec2::splat(64),
            ] {
                for length in [1, 32, -5] {
                    s.add(
                        format!("cylinder {axis:?} {diameters} {length} t={tube} h={hollow}"),
                        &cylinder(IVec3::new(2, 3, 4), diameters, length, axis, tube, hollow),
                    );
                }
            }
            s.add(
                format!("fitting_cylinder {axis:?} t={tube} h={hollow}"),
                &fitting_cylinder(
                    IVec3::new(-3, 0, 2),
                    IVec3::new(9, 14, 6),
                    axis,
                    tube,
                    hollow,
                ),
            );
        }
    }
    for hollow in [false, true] {
        s.add(
            format!("fitting_sphere h={hollow}"),
            &fitting_sphere(IVec3::new(4, 4, 4), IVec3::new(-9, 20, 13), hollow),
        );
        s.add(
            format!("fitting_ellipsoid h={hollow}"),
            &fitting_ellipsoid(IVec3::new(4, 4, 4), IVec3::new(-9, 20, 13), hollow),
        );
    }
    for diameter in [1, 2, 9, 30] {
        for filled in [false, true] {
            s.add(
                format!("circle {diameter} f={filled}"),
                &circle(IVec2::ZERO, diameter, filled),
            );
            s.add(
                format!("ellipse {diameter} f={filled}"),
                &ellipse(IVec2::new(1, 2), IVec2::new(diameter, diameter + 3), filled),
            );
        }
    }
}

fn boxes_and_fills(s: &mut Snapshots) {
    let boxes = [
        Box::new(IVec3::ZERO, IVec3::splat(8)),
        Box::new(IVec3::ZERO, IVec3::splat(32)),
        Box::new(IVec3::new(-3, 5, 1), IVec3::new(1, 9, 4)),
        Box::new(IVec3::new(-3, 5, 1), IVec3::new(6, 1, 4)),
        Box::new(IVec3::new(2, 2, 2), IVec3::new(-4, 3, 5)),
        Box::new(IVec3::ZERO, IVec3::new(0, 4, 4)),
        Box::new(IVec3::splat(i32::MAX - 2), IVec3::splat(5)),
    ];
    for box_ in boxes {
        s.add(
            format!("box points {box_:?}"),
            &box_.points().map(Iterator::collect::<Vec<_>>),
        );
        s.add(
            format!("box shell {box_:?}"),
            &box_.shell().map(Iterator::collect::<Vec<_>>),
        );
        s.add(
            format!("box wireframe {box_:?}"),
            &box_.wireframe().map(Iterator::collect::<Vec<_>>),
        );
    }
    s.add(
        "loop_3d",
        &loop_3d(IVec3::new(-2, 0, 3), IVec3::new(3, 4, 7)).collect::<Vec<_>>(),
    );
    for diameter in [8, 16, 32] {
        let shell = ellipsoid(IVec3::ZERO, IVec3::splat(diameter), true).unwrap();
        s.add(
            format!("filled_3d {diameter}"),
            &filled_3d(&shell, IVec3::ZERO, None, false),
        );
        s.add(
            format!("filled_3d {diameter} include"),
            &filled_3d(&shell, IVec3::ZERO, None, true),
        );
    }
    let ring = circle(IVec2::ZERO, 21, false).unwrap();
    s.add("filled_2d", &filled_2d(&ring, IVec2::ZERO, None, false));
    s.add(
        "filled_2d bounded",
        &filled_2d(
            &ring,
            IVec2::new(30, 30),
            Some(Rect::new(IVec2::splat(25), IVec2::splat(8))),
            true,
        ),
    );
    let bounds = Box::new(IVec3::splat(-8), IVec3::splat(16));
    for point in [
        IVec3::ZERO,
        IVec3::splat(-8),
        IVec3::splat(7),
        IVec3::new(7, 0, -8),
    ] {
        for diagonal in [false, true] {
            for stride in [1, 3] {
                s.add(
                    format!("neighbors {point} d={diagonal} s={stride}"),
                    &neighbors_3d(point, bounds, diagonal, stride),
                );
            }
        }
    }
    let near_max = IVec3::splat(i32::MAX - 3);
    s.add(
        "overflow line",
        &line_3d(near_max, IVec3::splat(i32::MAX), 9),
    );
    s.add(
        "overflow ellipsoid",
        &ellipsoid(near_max, IVec3::splat(12), false),
    );
    s.add(
        "overflow cylinder",
        &cylinder(near_max, IVec2::splat(12), 12, Axis::Y, false, false),
    );
    s.add(
        "overflow sphere min",
        &sphere(IVec3::splat(i32::MIN + 2), 9, true),
    );
}

const FACINGS: [&str; 6] = ["north", "east", "south", "west", "up", "down"];

fn flips() -> impl Iterator<Item = BVec3> {
    (0..8_u8).map(|bits| BVec3::new(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0))
}

fn blocks(s: &mut Snapshots) {
    let mut outputs = Vec::new();
    for rotation in Rotation::ALL {
        for flip in flips() {
            for facing in FACINGS {
                outputs.push(transform_facing(facing, rotation, flip));
            }
            for axis in ["x", "y", "z"] {
                outputs.push(transform_axis(axis, rotation));
            }
            for value in ["0", "5", "15", "16", "-1", "40", "x"] {
                outputs.push(format!("{:?}", transform_rotation(value, rotation, flip)));
            }
        }
    }
    s.add("block state helpers", &outputs);

    let block_list = [
        Block::new("minecraft:stone"),
        Block {
            states: BlockStates::from([
                ("facing", "north"),
                ("half", "bottom"),
                ("shape", "outer_left"),
                ("waterlogged", "false"),
            ]),
            ..Block::new("minecraft:oak_stairs")
        },
        Block {
            states: BlockStates::from([("rotation", "5")]),
            data: Some("{front_text: {messages: ['\"a\"', '\"b\"']}}".to_owned()),
            ..Block::new("minecraft:oak_sign")
        },
        Block {
            states: BlockStates::from([("axis", "x")]),
            ..Block::new("minecraft:oak_log")
        },
        Block {
            states: BlockStates::from([("rotation", "banana")]),
            ..Block::new("minecraft:oak_sign")
        },
        Block::default(),
    ];
    let mut transformed = Vec::new();
    for block in &block_list {
        transformed.push(block.to_string());
        transformed.push(block.state_string());
        for rotation in Rotation::ALL {
            for flip in flips() {
                transformed.push(format!("{:?}", block.transformed(rotation, flip)));
            }
        }
    }
    s.add("block transformed", &transformed);

    let mut transforms = Vec::new();
    for rotation in Rotation::ALL {
        for flip in flips() {
            let transform = Transform::new(IVec3::new(10, 64, -3), rotation, flip);
            for point in [IVec3::ZERO, IVec3::new(5, 2, 9), IVec3::splat(i32::MAX)] {
                transforms.push(format!(
                    "{:?} {:?}",
                    transform.apply(point),
                    transform.inv_apply(point)
                ));
            }
            let inner = Transform::new(
                IVec3::new(-4, 0, 7),
                Rotation::Half,
                BVec3::new(false, false, true),
            );
            transforms.push(format!("{:?}", transform.compose(&inner)));
        }
    }
    s.add("transforms", &transforms);
}

/// The fixture's synthetic chunk data, tiled `chunks × chunks`.
fn world_nbt(chunks: usize) -> NbtFile {
    let fixture = common::load_fixture("world_slice");
    let hex = fixture
        .pointer("/scenarios/0/chunksHex")
        .and_then(Value::as_str)
        .unwrap();
    let bytes = common::scenario::hex_to_bytes(hex);
    let template = NbtFile::from_bytes(&bytes).unwrap();
    let Some(Tag::List(list)) = template.root.get("Chunks") else {
        return template;
    };
    let mut root = Compound::new();
    root.push(
        "Chunks",
        Tag::List(List {
            element_type: list.element_type,
            items: vec![list.items.first().cloned().unwrap(); chunks * chunks],
        }),
    );
    NbtFile {
        name: template.name.clone(),
        root,
    }
}

fn world(s: &mut Snapshots) {
    let nbt = world_nbt(4);
    let bytes = nbt.to_bytes();
    s.add("nbt bytes", &bytes);
    s.add(
        "nbt roundtrip",
        &NbtFile::from_bytes(&bytes).map(|n| n == nbt),
    );
    s.add(
        "nbt truncated",
        &NbtFile::from_bytes(&bytes[..bytes.len() / 2]).map(|_| ()),
    );
    for rect in [
        Rect::new(IVec2::ZERO, IVec2::splat(64)),
        Rect::new(IVec2::new(5, 9), IVec2::new(40, 23)),
    ] {
        let slice = WorldSlice::from_nbt(rect, nbt.clone(), None).unwrap();
        let bounds = slice.bounding_box();
        let base = bounds.offset;
        let mut blocks = Vec::new();
        let mut biomes = Vec::new();
        for position in loop_3d(
            base - IVec3::new(1, 1, 1),
            base + IVec3::new(18, bounds.size.y + 1, 18),
        ) {
            blocks.push(format!("{:?}", slice.get_block(position)));
            biomes.push(format!("{:?}", slice.get_biome(position)));
        }
        s.add(format!("slice blocks {rect:?}"), &blocks);
        s.add(format!("slice biomes {rect:?}"), &biomes);
        s.add(format!("slice heightmaps {rect:?}"), &slice.heightmaps());
        s.add(format!("slice bounds {rect:?}"), &bounds);
    }
}

fn editor(s: &mut Snapshots) {
    let server = ReplayServer::new(vec![b"[]".to_vec(); 64]);
    let mut editor = Editor::new(EditorOptions {
        // The oracle records gdpc-compatible request bodies.
        flush_method: FlushMethod::Blocks,
        buffering: true,
        caching: true,
        host: server.host(),
        retries: 0,
        transform: Transform::new(
            IVec3::new(3, 0, 5),
            Rotation::Quarter,
            BVec3::new(true, false, false),
        ),
        ..EditorOptions::default()
    });
    let mut calls = 0_usize;
    editor.set_palette_picker(move |palette| {
        calls += 1;
        palette.get(calls % palette.len()).unwrap()
    });
    let stone = Block::new("minecraft:stone");
    let bricks = [
        Block::new("minecraft:stone_bricks"),
        Block::new("minecraft:mossy_stone_bricks"),
        Block::new("minecraft:cracked_stone_bricks"),
    ];
    let stairs = Block {
        states: BlockStates::from([("facing", "north"), ("half", "bottom")]),
        ..Block::new("minecraft:oak_stairs")
    };
    let walls: BlockOrPalette<'_> = Palette::try_from(&bricks).unwrap().into();
    place_cuboid(&mut editor, IVec3::ZERO, IVec3::splat(15), &stone, None).unwrap();
    place_cuboid_hollow(&mut editor, IVec3::ZERO, IVec3::new(15, 7, 11), walls, None).unwrap();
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
    place_sphere(&mut editor, IVec3::new(20, 12, 5), 7, &stairs, true, None).unwrap();
    place_checkered_box(
        &mut editor,
        Box::new(IVec3::new(-9, 0, 0), IVec3::splat(5)),
        walls,
        None,
        None,
    )
    .unwrap();
    place_striped_box(
        &mut editor,
        Box::new(IVec3::new(-9, 6, 0), IVec3::splat(5)),
        walls,
        Some((&stone).into()),
        Axis::Z,
        None,
    )
    .unwrap();
    editor.flush_buffer().unwrap();
    s.add("editor requests", &server.request_lines());
}

fn snapshot_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/outputs.txt")
}

#[test]
fn outputs_match_snapshots() {
    let mut snapshots = Snapshots(BTreeMap::new());
    lines(&mut snapshots);
    round_shapes(&mut snapshots);
    boxes_and_fills(&mut snapshots);
    blocks(&mut snapshots);
    world(&mut snapshots);
    editor(&mut snapshots);
    let actual = snapshots
        .0
        .iter()
        .fold(String::new(), |mut out, (name, digest)| {
            writeln!(out, "{digest} {name}").unwrap();
            out
        });
    let path = snapshot_path();
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap();
    let expected_lines: Vec<&str> = expected.lines().collect();
    let mismatches: Vec<String> = actual
        .lines()
        .filter(|line| !expected_lines.contains(line))
        .map(|line| format!("  now: {line}"))
        .collect();
    assert!(
        mismatches.is_empty() && expected_lines.len() == actual.lines().count(),
        "outputs changed from tests/snapshots/outputs.txt ({} of {} cases):\n{}",
        mismatches.len(),
        expected_lines.len(),
        mismatches.join("\n")
    );
}
