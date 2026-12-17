# Using GDRC

How to build settlements with GDRC, and how to do it efficiently. For measurements behind the
speed advice, see [PERFORMANCE.md](PERFORMANCE.md). Coming from GDPC? Names map one to one
(`placeBlock` → `place_block`); [PORTING.md](../PORTING.md) lists every API and difference.

The code below is compiled as doctests (`cargo test --doc`), so it matches the current API. It
needs a running server, so it is not run.

## Setup

You need Minecraft (Java Edition) with the
[GDMC HTTP Interface](https://github.com/Niels-NTG/gdmc_http_interface) mod, 1.4.3 or newer for
the fast bulk flush (older versions still work, more slowly). Mark out where you may build, in
game:

```text
/buildarea set ~0 0 ~0 ~128 255 ~128
```

(Before GDMC HTTP Interface 1.8 the command was `/setbuildarea`, with the same arguments.)

Then depend on GDRC (`gdrc = { path = "..." }` or a git dependency) and `glam`, whose `IVec3`
and friends GDRC uses for coordinates. Always build in release mode for real runs
(`cargo run --release`): GDRC itself runs 9–60× slower in debug builds.

## A first build

```rust,no_run
use gdrc::editor::{Editor, EditorOptions};
use gdrc::geometry::place_cuboid;
use gdrc::Block;
use glam::IVec3;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut editor = Editor::new(EditorOptions {
        buffering: true,
        caching: true,
        ..EditorOptions::default()
    });
    editor.check_connection()?;

    // Work relative to the build area's corner.
    let build_area = editor.get_build_area()?;
    editor.set_transform(build_area.offset);

    let stone = Block::new("minecraft:stone_bricks");
    place_cuboid(&mut editor, IVec3::new(0, 0, 0), IVec3::new(9, 4, 9), &stone, None)?;

    // Send what is still buffered, and see any error (on drop, errors are only logged).
    editor.flush_buffer()?;
    Ok(())
}
```

Things worth knowing from the start:

- **Turn buffering on.** Without it, every block is its own HTTP request. With it, blocks are
  sent in batches of `buffer_limit` (default 1024) when the buffer fills, when you call
  `flush_buffer`, and when the editor is dropped.
- **Call `flush_buffer()` at the end.** Dropping the editor flushes too, but can only log errors.
- **`gdrc::Box` is the 3D box type** (GDPC's `Box`). Don't `use gdrc::Box` where you also need
  `std::boxed::Box`; write `gdrc::Box` or `gdrc::vector_tools::Box` instead.
- **Everything returns `Result`.** Coordinate arithmetic is checked: positions near `i32::MAX`
  give an `OverflowError` instead of wrapping. Server-side failures of individual blocks or
  commands are logged (with the `log` crate), not returned: install a logger such as
  `env_logger` to see them.

## Coordinates and transforms

Every editor method has a local form (`place_block`, `get_block`) that goes through the editor's
[`Transform`](../src/transform.rs), and a `_global` form that ignores it. A transform is a
translation, a quarter-turn rotation around the y axis, and a flip, applied flip first.

Build each structure in its own frame and move it with `push_transform`, which restores the
editor's transform afterwards. Rotating a frame also rotates the blocks' states (stairs, logs,
doors face the right way):

```rust,no_run
use gdrc::editor::{Editor, EditorOptions};
use gdrc::vector_tools::Rotation;
use gdrc::{Block, Transform};
use glam::{BVec3, IVec3};

fn house(editor: &mut Editor) -> Result<(), gdrc::editor::EditorError> {
    let stairs = Block {
        states: [("facing", "north"), ("half", "bottom")].into(),
        ..Block::new("minecraft:oak_stairs")
    };
    editor.place_block(IVec3::new(2, 0, 0), &stairs, None)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut editor = Editor::new(EditorOptions { buffering: true, ..EditorOptions::default() });
    for (index, rotation) in [Rotation::Zero, Rotation::Quarter].into_iter().enumerate() {
        let offset = IVec3::new(i32::try_from(index)? * 20, 0, 0);
        editor.push_transform(Transform::new(offset, rotation, BVec3::FALSE), house)??;
    }
    editor.flush_buffer()?;
    Ok(())
}
```

`push_transform` returns the closure's result wrapped in its own `Result` (pushing can overflow),
hence the `??`.

## Blocks and palettes

A [`Block`](../src/block.rs) is an ID, ordered states and optional block entity data (SNBT):

```rust
use gdrc::Block;

let chest = Block {
    states: [("facing", "west")].into(),
    data: Some("{Items:[{Slot:0b,id:\"minecraft:apple\",count:3}]}".into()),
    ..Block::new("minecraft:chest")
};
assert_eq!(chest.to_string(), "minecraft:chest[facing=west]{Items:[{Slot:0b,id:\"minecraft:apple\",count:3}]}");
```

- **Make blocks once, reuse references.** Pass `&block` to placement calls. Cloning a block is
  cheap (its strings are shared), but `Block::new` allocates.
- **A block with no ID is "nothing"**: placing it does nothing (unlike air, which clears). Use it
  in palettes and models for "leave as is".
- **Palettes** mix blocks per position. The default picker is uniform random; set your own for
  weights or determinism:

```rust,no_run
use gdrc::editor::{Editor, EditorOptions, Palette};
use gdrc::geometry::place_cuboid;
use gdrc::Block;
use glam::IVec3;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut editor = Editor::new(EditorOptions { buffering: true, ..EditorOptions::default() });
    let blocks = [
        Block::new("minecraft:stone_bricks"),
        Block::new("minecraft:mossy_stone_bricks"),
        Block::new("minecraft:cracked_stone_bricks"),
    ];
    let palette = Palette::new(&blocks).ok_or("empty palette")?;
    place_cuboid(&mut editor, IVec3::ZERO, IVec3::new(15, 0, 15), palette, None)?;

    // Deterministic: cycle through the palette.
    let mut calls = 0_usize;
    editor.set_palette_picker(move |palette| {
        calls = calls.wrapping_add(1);
        palette.get(calls % palette.len().get()).unwrap_or(palette.first())
    });
    editor.flush_buffer()?;
    Ok(())
}
```

`minecraft_tools` builds blocks with data for you: `sign_block` / `editor_tools::place_sign`,
`lectern_block` with `book_data`, and `editor_tools::place_container_block` /
`set_container_item` for chests and barrels. Text is written for Minecraft 1.21.5+ by default;
set `format: TextFormat::Json` on `SignData`, `BookOptions` and `LecternBook` for older versions
(GDPC's format).

## Placing blocks

From cheapest to most flexible:

1. **Shape functions in `geometry`**: `place_cuboid`, `place_cuboid_hollow`, `place_box`,
   `place_rect`, `place_line`, `place_cylinder`, `place_sphere`, `place_ellipsoid`, checkered and
   striped variants. Each is one multi-block call.
2. **`editor.place_blocks(points, block, replace)`** for any set of points. Compute points with
   `vector_tools` (`line_3d`, `ellipsoid`, `cylinder`, `filled_3d`, `Box::points`, ...): shapes
   are cheap next to placement.
3. **`editor.place_block(position, block, replace)`** for single blocks. In a loop it costs more
   per block than one `place_blocks` call: the block is transformed and checked on every call.

`replace: Some(&["minecraft:air", "minecraft:grass"])` only overwrites blocks with those IDs.

`model::Model` stores a 3D grid of blocks (with `None` for "leave as is") that you can build
several times with different transforms and ID substitutions.

Placement is the slow part of most generators, and almost all of that time is the server's.
GDRC's default flush (`FlushMethod::Auto`) sends large same-block boxes as `fill` commands and the
rest as one structure file, 12–20× faster than GDPC's per-block request. Its trade-offs (no
per-block results; doors and beds need both halves placed; older interfaces fall back to
per-block) are in [PERFORMANCE.md §1](PERFORMANCE.md#1-keep-the-default-bulk-flush-flushmethodauto).
Set `flush_method: FlushMethod::Blocks` if you need GDPC's exact behavior.

Block updates: `set_do_block_updates(false)` places blocks without updating neighbors (no sand
falling, no water flowing) and makes bulk flushes faster still. `set_spawn_drops(true)` makes
replaced blocks drop items.

## Reading the world

Load the build area once into a world slice, then read from memory:

```rust,no_run
use gdrc::editor::{Editor, EditorOptions};
use gdrc::Block;
use glam::IVec3;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut editor = Editor::new(EditorOptions {
        buffering: true,
        caching: true,
        ..EditorOptions::default()
    });
    let build_area = editor.get_build_area()?;
    editor.set_transform(build_area.offset);
    let slice = editor.cache_world_slice(Some(build_area.to_rect()), None)?;

    // Surface height per column, from a heightmap (absolute y, indexed [x, z] in the rect).
    let heights = slice.heightmap("MOTION_BLOCKING_NO_LEAVES").ok_or("no heightmap")?.clone();
    let path = Block::new("minecraft:dirt_path");
    for x in 0..build_area.size.x {
        let z = 8;
        let y = heights.get((usize::try_from(x)?, usize::try_from(z)?)).copied().ok_or("outside")?;
        // Heightmaps hold absolute y; the editor's transform adds build_area.offset.y.
        let local = IVec3::new(x, y - 1 - build_area.offset.y, z);
        if editor.get_block(local)?.id.as_deref() != Some("minecraft:water") {
            editor.place_block(local, &path, None)?;
        }
    }
    editor.flush_buffer()?;
    Ok(())
}
```

- **`cache_world_slice` once, early.** One request (about the cost of ten single-block reads)
  answers every `get_block` and `get_biome` in the area. Without it, each `get_block` that misses
  the cache is a request.
- **Heightmaps beat column scans.** `MOTION_BLOCKING_NO_LEAVES` is the usual "ground" (ignores
  leaves), `OCEAN_FLOOR` ignores water, `WORLD_SURFACE` counts everything but air.
- **The editor keeps the slice honest.** Blocks you place are marked outdated in it; later reads
  there come from the editor's cache or buffer, or a request. If other programs or players change
  the area, call `update_world_slice()`.
- **For bulk analysis, read the slice directly** (`editor.world_slice()` then `get_block` with
  slice-local coordinates): it skips the editor's transform and cache bookkeeping.
- `world_slice::WorldSlice` also gives biomes (`get_biome`, `get_primary_biome_in_chunk`).

## Editor settings at a glance

| Setting (`EditorOptions` field / setter) | Default | Recommendation |
| --- | --- | --- |
| `buffering` | off | **on** |
| `buffer_limit` | 1024 | 1024–4096 (bigger batches, fewer requests) |
| `caching` | off | on when you read what you placed or use a world slice; off for place-only scripts |
| `cache_limit` | 8192 | raise it if you re-read a large area |
| `flush_method` | `Auto` | keep; `Blocks` for GDPC behavior |
| `multithreading` | off | keep off against a single server (it serializes requests) |
| `retries` | 4 | lower in tests to fail fast |
| `timeout` | none | set one for unattended runs |
| `host` | `http://localhost:9000` | |
| `dimension` | overworld | `Some("the_nether")` etc. |

## Commands

`editor.run_command("summon minecraft:villager ~ ~ ~", Some(position), true)` runs a command at a
local position. With `sync_with_buffer: true` and buffering on, it waits until the blocks placed
before it are flushed (so a command can rely on them). Command failures are logged.

## Common mistakes

- Placing without buffering, or in a debug build: both cost an order of magnitude.
- Reading blocks one request at a time instead of caching a world slice first.
- Recreating the same `Block` for every position in a loop.
- Expecting a door, bed or tall plant from one half: with bulk flushes, place both halves (top
  half with `half=upper`).
- Forgetting that heightmaps and `get_build_area` are global/absolute while placement is local.
- Not seeing errors: install a logger, and call `flush_buffer()` yourself before the end.
- Running `/setbuildarea` on GDMC HTTP Interface 1.8+: it is `/buildarea set` now.
  `set_build_area` picks the right one for the server.
- `set_build_area` makes the area one block larger per axis than the box given (a GDPC quirk:
  it sends the exclusive end as the command's inclusive one).
