//! Blocks and transforms: per-block work on every placement (`block`, `block_state_tools`,
//! `transform`). Results are unwrapped, so a failure aborts the run.
//! Run: `cargo bench --bench blocks`.
#![expect(clippy::unwrap_used, reason = "benchmark code: failures abort the run")]

use std::hint::black_box;

use divan::Bencher;
use gdrc::block::{Block, BlockStates};
use gdrc::block_state_tools::{transform_facing, transform_rotation};
use gdrc::transform::Transform;
use gdrc::vector_tools::Rotation;
use glam::{BVec3, IVec3};

fn main() {
    divan::main();
}

fn stairs() -> Block {
    Block {
        id: Some("minecraft:oak_stairs".to_owned()),
        states: BlockStates::from([
            ("facing", "north"),
            ("half", "bottom"),
            ("shape", "straight"),
            ("waterlogged", "false"),
        ]),
        data: None,
    }
}

fn sign() -> Block {
    Block {
        id: Some("minecraft:oak_sign".to_owned()),
        states: BlockStates::from([("rotation", "5")]),
        data: Some("{front_text: {messages: ['\"a\"', '\"b\"', '\"c\"', '\"d\"']}}".to_owned()),
    }
}

#[divan::bench]
fn block_transformed_stairs(bencher: Bencher<'_, '_>) {
    let block = stairs();
    bencher.bench(|| {
        black_box(&block)
            .transformed(Rotation::Quarter, BVec3::new(true, false, false))
            .unwrap()
    });
}

#[divan::bench]
fn block_transformed_sign(bencher: Bencher<'_, '_>) {
    let block = sign();
    bencher.bench(|| {
        black_box(&block)
            .transformed(Rotation::Half, BVec3::new(false, false, true))
            .unwrap()
    });
}

#[divan::bench]
fn block_transformed_plain(bencher: Bencher<'_, '_>) {
    let block = Block::new("minecraft:stone");
    bencher.bench(|| {
        black_box(&block)
            .transformed(Rotation::Quarter, BVec3::FALSE)
            .unwrap()
    });
}

#[divan::bench]
fn block_to_string(bencher: Bencher<'_, '_>) {
    let block = stairs();
    bencher.bench(|| black_box(&block).to_string());
}

#[divan::bench]
fn facing(bencher: Bencher<'_, '_>) {
    bencher.bench(|| {
        transform_facing(
            black_box("east"),
            Rotation::ThreeQuarters,
            BVec3::new(true, false, false),
        )
    });
}

#[divan::bench]
fn rotation_state(bencher: Bencher<'_, '_>) {
    bencher.bench(|| {
        transform_rotation(
            black_box("13"),
            Rotation::Quarter,
            BVec3::new(false, false, true),
        )
        .unwrap()
    });
}

#[divan::bench]
fn transform_apply(bencher: Bencher<'_, '_>) {
    let transform = Transform::new(
        IVec3::new(10, 64, -3),
        Rotation::Quarter,
        BVec3::new(true, false, false),
    );
    bencher.bench(|| {
        black_box(&transform)
            .apply(black_box(IVec3::new(5, 2, 9)))
            .unwrap()
    });
}

#[divan::bench]
fn transform_compose(bencher: Bencher<'_, '_>) {
    let outer = Transform::new(
        IVec3::new(10, 64, -3),
        Rotation::Quarter,
        BVec3::new(true, false, false),
    );
    let inner = Transform::new(
        IVec3::new(-4, 0, 7),
        Rotation::Half,
        BVec3::new(false, false, true),
    );
    bencher.bench(|| black_box(&outer).compose(black_box(&inner)).unwrap());
}
