//! The client-side cost of `Editor::flush_buffer` alone, per `FlushMethod`, with the buffer
//! filled outside the timed part. Against the in-process HTTP stub (`common/stub_server.rs`),
//! which answers every `fill` command with success, as a real server does for loaded chunks.
//!
//! Scenes: `scene` (terrain + palette house, 26k blocks, as `usage::flush_method_scene`),
//! `cuboid` (solid 64×24×64 stone, 98k), `scatter` (4096 blocks spread over a 256³ volume),
//! `checker` (a 32³ 3-D checkerboard of two blocks: 32k blocks, no box larger than 1),
//! `chests` (512 chests with block entity data among 3584 stone).
//! Run: `cargo bench --bench flush` (compare with `scripts/bench.py`).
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

use std::sync::LazyLock;

use divan::Bencher;
use gdrc::block::Block;
use gdrc::editor::{Editor, EditorOptions, FlushMethod};
use glam::IVec3;
use scenes::{checker, chests, cuboid, scatter, scene};

fn main() {
    divan::main();
}

static SERVER: LazyLock<stub_server::StubServer> =
    LazyLock::new(|| stub_server::StubServer::start(world_data::world_nbt(1, 1).to_bytes()));

const METHODS: [&str; 4] = ["Blocks", "Structure", "Fill", "Auto"];

fn method(name: &str) -> FlushMethod {
    match name {
        "Structure" => FlushMethod::Structure,
        "Fill" => FlushMethod::Fill,
        "Auto" => FlushMethod::Auto,
        _ => FlushMethod::Blocks,
    }
}

/// A buffering editor that never flushes on its own, with `method`. The data version is fetched
/// once here (by an empty-buffer-safe warm-up flush), so the timed flush does not include it.
fn editor(method_name: &str) -> Editor {
    let mut editor = Editor::new(EditorOptions {
        buffering: true,
        buffer_limit: 1 << 20,
        flush_method: method(method_name),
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

/// Times `flush_buffer` of an editor whose buffer `fill` filled.
fn bench_flush(bencher: Bencher<'_, '_>, method_name: &str, fill: fn(&mut Editor)) {
    bencher
        .with_inputs(|| {
            let mut editor = editor(method_name);
            fill(&mut editor);
            editor
        })
        .bench_local_values(|mut editor| {
            editor.flush_buffer().unwrap();
            editor
        });
}

#[divan::bench(args = METHODS)]
fn flush_scene(bencher: Bencher<'_, '_>, method_name: &str) {
    bench_flush(bencher, method_name, scene);
}

#[divan::bench(args = METHODS)]
fn flush_cuboid(bencher: Bencher<'_, '_>, method_name: &str) {
    bench_flush(bencher, method_name, cuboid);
}

#[divan::bench(args = METHODS)]
fn flush_scatter(bencher: Bencher<'_, '_>, method_name: &str) {
    bench_flush(bencher, method_name, scatter);
}

#[divan::bench(args = METHODS)]
fn flush_checker(bencher: Bencher<'_, '_>, method_name: &str) {
    bench_flush(bencher, method_name, checker);
}

#[divan::bench(args = METHODS)]
fn flush_chests(bencher: Bencher<'_, '_>, method_name: &str) {
    bench_flush(bencher, method_name, chests);
}
