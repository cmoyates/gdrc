# Using GDRC efficiently

GDRC itself is fast. Most of the time in a build goes to the server: against a real Minecraft
server (1.21.11 with the GDMC HTTP interface, on the same machine), each `PUT /blocks` entry costs
about **20 µs of server time**, while GDRC spends about 0.1 µs preparing it. The advice below is
ordered by how much it matters.

Sections 1, 8 and 10 were measured against a live server, with `FlushMethod` and the scene described there.
The other numbers come from `benches/usage.rs` (and `benches/shapes.rs`), run with
`scripts/bench.py run usage --repeat 5 --filter '^usage::'` on an Apple M3 Max against an
in-process stub of the interface on loopback. The stub answers instantly, so savings that come
from **fewer requests** or **less server work** are larger against a real game than the stub shows.

## 1. Keep the default bulk flush (`FlushMethod::Auto`)

GDPC sends buffered blocks as one `PUT /blocks` entry each, and the interface handles those one
at a time. GDRC's default, `FlushMethod::Auto`, sends the buffer as merged `fill` commands for
boxes of at least 64 equal blocks, and one structure file for the rest. These only use endpoints
of the stock GDMC HTTP interface (no mod changes):

| 30k-block scene (terrain, a palette house, stairs roof, glass dome, tower) | with block updates | without |
| --- | ---: | ---: |
| `FlushMethod::Blocks` (GDPC's way) | 966 ms | n/a (see below) |
| `FlushMethod::Structure`: one structure file | 75 ms | 49 ms |
| `FlushMethod::Fill`: merged `fill` commands | 343 ms | 326 ms |
| `FlushMethod::Auto` (default): `fill` for big boxes, a structure for the rest | 77 ms | 49 ms |

(These live numbers predate the December 2026 optimization pass, which cut GDRC's own flush
preparation by about 2–4.5 ms per 30k-block flush for `Structure`, `Fill` and `Auto`
(`benches/flush.rs`). The bulk methods are now
a little faster than shown.)

`Auto` is 12–20× faster than GDPC's way here, and the world it built was identical, block for
block. It was never slower in small flushes either: from 1 to 256 scattered blocks it was as fast
or up to 3.4× faster. For a solid 64×24×64 cuboid (98k blocks), `Blocks` takes 2.1 s and `Fill`
80 ms (12 ms without block updates).

Choose another method with `EditorOptions::flush_method` or `set_flush_method`:

- `Blocks` when you need GDPC's exact behavior: per-block results, and the server completing
  doors and beds from one half.
- `Structure` for one request per flush.
- `Fill` for builds made almost entirely of large solid boxes.

What the bulk methods give up compared with `Blocks`:

- **No per-block results.** Server errors are logged per request instead.
- **Multi-part blocks aren't finished for you.** The server doesn't complete doors and beds: place
  both halves yourself.
- **Data blocks may take the old path.** Blocks with block entity data (`Block::data`) that
  don't end up in a `fill` command are sent with `PUT /blocks` after the structure (GDRC can't
  turn SNBT into structure NBT yet).
- **`fill` needs loaded chunks.** It fails in unloaded chunks; GDRC then places those boxes with
  the structure, which loads them.
- **Older interfaces fall back.** If the interface doesn't report its data version (`OPTIONS /`,
  added in GDMC HTTP interface 1.4.3), the editor falls back to `Blocks` with a warning.

Large buffers make bulk flushes pay off: each flush is one request, so raise `buffer_limit` to
the size of your build (memory permitting).

**Block updates.** With `Blocks`, buffered blocks always get block updates (a GDPC quirk:
`set_do_block_updates(false)` only affects unbuffered placement). The bulk methods honor
`set_do_block_updates(false)`, which skips neighbor updates (sand won't fall, water won't flow,
fences won't connect until something updates them) and is about 1.5× faster.

## 2. Build in release mode

An unoptimized (`dev`) build of GDRC is 7–60× slower:

| Benchmark | dev profile | release |
| --- | ---: | ---: |
| `shapes/ellipsoid_filled/64` | 3.93 ms | 66 µs |
| `shapes/flood_fill/32` | 2.82 ms | 79 µs |
| `shapes/line_wide/64` | 0.62 ms | 16 µs |
| `editor/cuboid_16` (4096 blocks, end to end) | 3.26 ms | 0.47 ms |

Run your generator with `cargo run --release`. If you want fast debug builds of your own code,
optimize just the dependencies in your `Cargo.toml`:

```toml
[profile.dev.package."*"]
opt-level = 3
```

Beyond that, keep the default release profile. Across GDRC's benchmarks, link-time optimization
and fewer codegen units changed little overall and cut both ways (one run of each setting over 52
benchmarks; repeating the default changed it by about 2 %, so read the per-benchmark effects as
rough):

| Release profile change | overall (geomean) | where it helps | where it hurts |
| --- | ---: | --- | --- |
| `lto = "thin"` | about 1 % faster | some `WorldSlice` reads, up to about 25 % faster | slice loading about 7 % slower |
| `codegen-units = 1` | within noise | some `WorldSlice` reads, about 15 % faster | some shapes 10–17 % slower, primary biome 55 % slower |
| `lto = "fat"` + `codegen-units = 1` | about 4 % **slower** | some `WorldSlice` reads, about 15 % faster | block transforms and shapes up to 2.8× slower |
| `-C target-cpu=native` (Apple M3) | within noise | — | — |
| PGO trained on the measured workload | about 9 % faster | most flushes 15–25 %, world-slice block reads 30–40 % | transform composition 2.3× slower, filled ellipsoids 11–17 % slower |
| PGO trained on a different workload | none (+6.5 % on untrained code) | the trained paths | untrained paths: slice loading 27 %, block reads up to 18 % slower |

`lto = "thin"` may help if your generator mostly reads a cached world slice. Measure your
own program before keeping any of these.

Profile-guided optimization (`-Cprofile-generate`, then `-Cprofile-use`) only pays off when the
profile comes from the program you ship: train it by running **your own generator** on a
representative build. A profile from other code makes the paths it didn't see slower. Use the
`llvm-profdata` from your Rust toolchain (`rustup component add llvm-tools`; it lives under
`$(rustc --print sysroot)/lib/rustlib/<target>/bin/`), since a different LLVM's tool can't read
the profiles.

## 3. Keep buffering on when you place blocks one at a time

`buffering` collects placed blocks and sends them in one request per `buffer_limit` blocks.
Without it, **every `place_block` call is an HTTP request**:

| 512 `place_block` calls | time |
| --- | ---: |
| `buffering: false` (512 requests) | 17.4 ms |
| `buffering: true` (1 request) | 0.18 ms |

That is 97× on loopback, and far more against a real server. Multi-block calls
(`place_blocks`, every `geometry::place_*`, `Model::build`) buffer internally even when
buffering is off, as in GDPC, so the difference only shows up for block-by-block loops. Turn
buffering on once (`EditorOptions { buffering: true, .. }` or `editor.set_buffering(true)`) and
call `flush_buffer()` at the end. Dropping the editor also flushes, but it logs errors instead of
returning them.

## 4. Use a large buffer limit

Each flush is one request, so the buffer limit sets the request count:

| 4096 blocks, `buffer_limit` | requests | time |
| ---: | ---: | ---: |
| 64 | 64 | 2.53 ms |
| 256 | 16 | 0.86 ms |
| 1024 (default) | 4 | 0.41 ms |
| 4096 | 1 | 0.30 ms |

Raise it for big builds (`set_buffer_limit(4096)` or more). The trade-offs: blocks reach the
world later, and memory grows with the limit (GDRC pre-sizes the buffer up to 8192 entries).

## 5. Prefer one call for many blocks over a loop of single calls

| 4096 blocks, buffered | time |
| --- | ---: |
| `geometry::place_cuboid` | 0.41 ms |
| `editor.place_blocks(positions, &block, None)` | 0.46 ms |
| loop of `editor.place_block(position, &block, None)` | 0.49 ms |
| same loop, creating `Block::new(..)` for every position | 0.55 ms |

A multi-block call transforms the block once and does the per-call bookkeeping once. Build your
`Block`s once, outside loops, and pass references (`&block`): `Block::new` allocates. Cloning a
`Block` is cheap (its strings are shared), so keep clones rather than rebuilding blocks.

The shape functions (`vector_tools::{line_3d, ellipsoid, cylinder, filled_3d, ...}`) are cheap
next to placement (a 64-wide filled ellipsoid, 147 k points, takes about 66 µs), so compute shapes
freely and place their points with one `place_blocks` call.

## 6. Read the world from a cached world slice

Without a world slice, every `get_block` that misses the block cache is a request:

| Reading blocks | time | per block |
| --- | ---: | ---: |
| 64 × `get_block` answered by the server | 2.08 ms | 32 µs |
| `cache_world_slice` for a 64×64 area (one request + decoding) | 0.20 ms | — |
| 4096 × `get_block` from the cached slice | 0.12 ms | 28 ns |
| 4096 × `editor.world_slice().get_block(..)` directly | 0.08 ms | 19 ns |

Loading a slice costs about as much as six single-block reads and then answers any number of
reads in that area without requests. Before analysing terrain, call
`editor.cache_world_slice(Some(rect), None)` for the area (for example the build area), and
`update_world_slice()` after other programs or players change it. The editor keeps the slice up
to date with its own placements (it marks those blocks outdated and asks the server again).

For surface finding, use the slice's heightmaps (`world_slice().heightmap("MOTION_BLOCKING_NO_LEAVES")`)
instead of scanning columns with `get_block`. For bulk reads that don't need the editor's
transform, read the `WorldSlice` directly: it skips the editor's transform and cache bookkeeping.
To scan biomes, use `biome_str` instead of `get_biome`: it borrows the name instead of allocating
a `String` per call, which is 3.5× faster (12.5 µs vs 44 µs for 1536 lookups).
To scan many blocks (everything below the surface, say), go section by section with
`WorldSlice::sections()`: classify each section's palette once, decode its indices into one reused
`[u16; SECTION_VOLUME]` with `block_indices`, then go through the indices (storage order,
`y * 256 + z * 16 + x`). On a 64×384×64 dump of a real world (`benches/world.rs`,
`live_scan_*`) that is 6.7× faster than `get_block_state_tag_global` plus a name match per block
(4.3 ms vs 28.5 ms, about 0.7 ns vs 4.5 ns per block).
For a one-off region outside the slice, `interface::Client::get_blocks(position, Some(size), ..)`
fetches the whole box in one request.

**`replace` filters read the world too, and the editor batches those reads.** With `replace`,
every placement first reads the block it would replace. By default
(`ReplaceReads::Batched`, a GDRC divergence) a multi-block placement (`place_blocks`, every
`geometry::place_*`, `Model::build`) reads the blocks that the cache, the buffer and a cached
world slice don't already have up front, with one `GET /blocks` per 16×16×16 section it touches.
`ReplaceReads::PerBlock` is GDPC's way: one request per block.

| `replace` filter, no other setup | time |
| --- | ---: |
| 16³ cube, `PerBlock` (4096 `GET /blocks`) | 179 ms |
| 16³ cube, `Batched` (1 `GET /blocks`) | 3.0 ms |
| 16³ cube, `cache_world_slice` over the area first (timed) | 1.5 ms |
| 9×4×7 house foundation, `PerBlock` (252 `GET /blocks`) | 13.2 ms |
| 9×4×7 house foundation, `Batched` (1 or 2 `GET /blocks`) | 0.53 ms |

So you don't need to do anything to get fast `replace` placement. Two things still help:

- **Place in one call.** A hand-written loop of `place_block` calls reads per block: each call
  is its own placement. Collect the positions and call `place_blocks` (or a `geometry`
  function) once.
- **Share your world slice with the editor.** If you load a slice yourself (for terrain
  analysis, say) and then place with `replace` in its area, hand it to the editor with
  `editor.set_world_slice(Arc::clone(&slice))`: those reads then need no request at all, and you
  keep your own handle to read while the editor is borrowed. `editor.world_slice_shared()` gives
  a handle to a slice the editor cached itself. Set it before placing in its area (the editor
  takes it as current).

Batched reads are a snapshot taken at the start of the call: blocks that other players or
programs change during the call are not seen. The call's own placements are.

## 7. Turn caching off if you only place

The block `caching` option remembers placed and read blocks so later `get_block` calls skip a
request. It costs bookkeeping on every placement:

| 4096 blocks placed | time |
| --- | ---: |
| `caching: false` | 0.41 ms |
| `caching: true` | 0.46 ms |

Keep it on if you read back what you placed (or read the same blocks repeatedly without a world
slice); turn it off for write-only generators. `cache_limit` bounds its memory.

## 8. Multithreaded flushing: rarely worth it

With `multithreading: true`, flushes run on background threads while your code keeps placing.
On the stub, 4 workers flush 16 requests of 256 blocks in 0.53 ms instead of 0.86 ms. **Against a
real server it doesn't help:** the interface runs requests one at a time (HTTP and WebSocket
alike), so 4096 blocks took 87 ms with 1 worker and 87 ms with 4. A bigger buffer, or a bulk
`FlushMethod`, cuts server time; extra workers don't.

If you use it anyway: a failed background flush is only logged (`log::error!`), as in GDPC; it
is not returned to your code. Install a `log` backend (e.g. `env_logger`) so you see those
errors, and call `await_buffer_flushes(None)` before reading back what you placed.

## 9. What doesn't matter (much)

- **Transforms.** Placing oriented blocks (stairs) through a rotated and flipped
  `Transform` costs the same as without one (0.48 ms vs 0.49 ms for 4096). Use `push_transform`
  for local coordinate systems freely.
- **Palettes.** Placing from a three-block palette costs about 1.7× a single block (0.70 ms vs
  0.41 ms for 4096), because every position gets its own pick. That's cheap next to a request.
  To place one block type many times, pass the block, not a one-element palette.

## 10. Requests against a real server

Measured against a live 1.21.11 server:

- **Single-block requests are expensive.** One unbuffered `place_block` takes about 0.36 ms (the
  stub: 32 µs). That is another reason to keep buffering on (section 3).
- **Reads are request-bound, so read through a world slice.** The same per-request cost applies
  to `get_block` without a cached world slice (section 6).
- **WebSocket only trims per-request overhead.** The interface's WebSocket transport (in the
  extended mod) cut single-block requests from 0.36 to 0.15 ms each (pipelined), but 64-block
  requests only by 1.25×. It does nothing for bulk flushes, which are a single request anyway.

## Reproducing

```bash
scripts/bench.py run usage --repeat 5 --filter '^usage::'
cargo bench --bench usage            # quick look
```

The benchmark code is in `benches/usage.rs`; each stub-measured pattern above is one function
there (`flush_method_scene` gives the client-side cost of each `FlushMethod`: 2.6–4.8 ms for the
scene, against 49–966 ms end to end). `benches/flush.rs` times the flush alone for several
scenes, and `benches/alloc.rs` counts allocations. `docs/OPTIMIZATION_REPORT.md` records how
these numbers were brought down. The live-server numbers came from a throwaway end-to-end
harness run against a dev server (`./gradlew :fabric:runServer` in the GDMC HTTP interface repo,
flat world, offline mode).
