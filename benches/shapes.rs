//! Shape generation (`vector_tools`): the point sets every `geometry` placer computes.
//!
//! Sizes are side lengths or diameters in blocks. Run: `cargo bench --bench shapes`.
#![expect(
    clippy::arithmetic_side_effects,
    reason = "benchmark code: setup failures abort the run; inputs are small constants"
)]

use std::hint::black_box;

use divan::{Bencher, counter::ItemsCount};
use gdrc::vector_tools::{
    Axis, Box, cylinder, ellipsoid, filled_3d, line_3d, line_sequence_3d, loop_3d, neighbors_3d,
};
use glam::{IVec2, IVec3};

fn main() {
    divan::main();
}

const SIZES: [i32; 3] = [8, 32, 64];

/// Counts the points a shape produced, so throughput is in points per second.
fn items(points: &[IVec3]) -> ItemsCount {
    ItemsCount::new(points.len())
}

#[divan::bench(args = [16, 128, 1024])]
fn line(bencher: Bencher<'_, '_>, length: i32) {
    let end = IVec3::new(length, length / 3, length / 7);
    bencher.bench(|| line_3d(black_box(IVec3::ZERO), black_box(end), 1));
}

#[divan::bench(args = [16, 64])]
fn line_wide(bencher: Bencher<'_, '_>, length: i32) {
    let end = IVec3::new(length, length / 3, length / 7);
    bencher.bench(|| line_3d(black_box(IVec3::ZERO), black_box(end), 3));
}

#[divan::bench]
fn line_sequence(bencher: Bencher<'_, '_>) {
    let points: Vec<IVec3> = (0..32)
        .map(|i| IVec3::new(i * 7 % 41, i * 3 % 17, i * 11 % 37))
        .collect();
    bencher.bench(|| line_sequence_3d(black_box(&points), true));
}

#[divan::bench(args = SIZES)]
fn ellipsoid_filled(bencher: Bencher<'_, '_>, diameter: i32) {
    let count = ellipsoid(IVec3::ZERO, IVec3::splat(diameter), false).map_or(0, |p| p.len());
    bencher.counter(ItemsCount::new(count)).bench(|| {
        ellipsoid(
            black_box(IVec3::ZERO),
            black_box(IVec3::splat(diameter)),
            false,
        )
    });
}

#[divan::bench(args = SIZES)]
fn ellipsoid_hollow(bencher: Bencher<'_, '_>, diameter: i32) {
    bencher.bench(|| {
        ellipsoid(
            black_box(IVec3::ZERO),
            black_box(IVec3::splat(diameter)),
            true,
        )
    });
}

#[divan::bench(args = SIZES)]
fn cylinder_filled(bencher: Bencher<'_, '_>, diameter: i32) {
    bencher.bench(|| {
        cylinder(
            black_box(IVec3::ZERO),
            black_box(IVec2::splat(diameter)),
            32,
            Axis::Y,
            false,
            false,
        )
    });
}

#[divan::bench(args = SIZES)]
fn cylinder_tube(bencher: Bencher<'_, '_>, diameter: i32) {
    bencher.bench(|| {
        cylinder(
            black_box(IVec3::ZERO),
            black_box(IVec2::splat(diameter)),
            32,
            Axis::Y,
            true,
            false,
        )
    });
}

#[divan::bench(args = SIZES)]
fn box_points(bencher: Bencher<'_, '_>, side: i32) {
    let box_ = Box::new(IVec3::ZERO, IVec3::splat(side));
    bencher.bench(|| {
        black_box(box_)
            .points()
            .map(|points| points.fold(0_i32, |sum, p| sum ^ p.x ^ p.y ^ p.z))
    });
}

#[divan::bench(args = SIZES)]
fn box_shell(bencher: Bencher<'_, '_>, side: i32) {
    let box_ = Box::new(IVec3::ZERO, IVec3::splat(side));
    bencher.bench(|| black_box(box_).shell().map(Iterator::count));
}

#[divan::bench(args = SIZES)]
fn box_wireframe(bencher: Bencher<'_, '_>, side: i32) {
    let box_ = Box::new(IVec3::ZERO, IVec3::splat(side));
    bencher.bench(|| black_box(box_).wireframe().map(Iterator::count));
}

#[divan::bench(args = [8, 32])]
fn loop_cube(bencher: Bencher<'_, '_>, side: i32) {
    bencher.bench(|| loop_3d(black_box(IVec3::ZERO), black_box(IVec3::splat(side))).count());
}

/// Flood-fills the inside of a hollow sphere from its center.
#[divan::bench(args = [8, 16, 32])]
fn flood_fill(bencher: Bencher<'_, '_>, diameter: i32) {
    let shell = ellipsoid(IVec3::ZERO, IVec3::splat(diameter), true).unwrap_or_default();
    bencher
        .counter(items(&shell))
        .bench(|| filled_3d(black_box(&shell), IVec3::ZERO, None, false));
}

#[divan::bench(args = [false, true])]
fn neighbors(bencher: Bencher<'_, '_>, diagonal: bool) {
    let bounds = Box::new(IVec3::splat(-8), IVec3::splat(16));
    bencher.bench(|| neighbors_3d(black_box(IVec3::ZERO), bounds, diagonal, 1));
}
