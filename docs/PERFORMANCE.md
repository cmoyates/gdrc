# Using gdrc efficiently

gdrc itself is fast. Most of the time in a build goes to the server: against a real Minecraft
server (1.21.11 with the GDMC HTTP interface, on the same machine), each `PUT /blocks` entry costs
about **20 µs of server time**, while gdrc spends about 0.1 µs preparing it. The advice below is
ordered by how much it matters.

Sections 1, 8 and 10 were measured against a live server, with `FlushMethod` and the scene described there.
The other numbers come from `benches/usage.rs` (and `benches/shapes.rs`), run with
`scripts/bench.py run usage --repeat 5 --filter '^usage::'` on an Apple M3 Max against an
in-process stub of the interface on loopback. The stub answers instantly, so savings that come
from **fewer requests** or **less server work** are larger against a real game than the stub shows.

## 1. Flush with a bulk method (`FlushMethod`)

By default the editor sends buffered blocks as one `PUT /blocks` entry each, like gdpc. The
interface handles those one at a time, so for any sizeable build the flush method dominates
everything else. `FlushMethod` (a gdrc addition) offers three bulk alternatives:

| 30k-block scene (terrain, a palette house, stairs roof, glass dome, tower) | with block updates | without |
| --- | ---: | ---: |
| `FlushMethod::Blocks` (default, gdpc) | 966 ms | n/a (see below) |
| `FlushMethod::Structure`: one structure file | 75 ms | 49 ms |
| `FlushMethod::Fill`: merged `fill` commands | 343 ms | 326 ms |
| `FlushMethod::Auto`: `fill` for boxes of 64+ blocks, a structure for the rest | 77 ms | 49 ms |

Set it once:

```rust
let mut editor = Editor::new(EditorOptions {
    buffering: true,
    buffer_limit: 65_536,
    flush_method: FlushMethod::Auto,
    ..EditorOptions::default()
});
```

`Auto` is 12–20× faster than the default here, and the world it built was identical, block for
block, to the default's. For a solid 64×24×64 cuboid (98k blocks) the default takes 2.1 s and
`Fill` 80 ms (12 ms without block updates). Pick:

- `Auto` for general builds.
- `Structure` if you want one request and no `fill` command semantics.
- `Fill` only for builds made mostly of large solid boxes of one block.

What you give up compared with the default:

- **No per-block results.** Server errors are logged per request instead.
- **Multi-part blocks aren't finished for you.** The server doesn't complete doors and beds: place
  both halves yourself.
- **Data blocks take the old path.** With `Structure`, blocks with block entity data
  (`Block::data`) are sent with `PUT /blocks` after the structure.
- **`fill` needs loaded chunks.** It fails in unloaded chunks; gdrc then places those boxes with
  the structure, which loads them.

Large buffers make bulk flushes pay off: each flush is one request, so raise `buffer_limit` to
the size of your build (memory permitting).

**Block updates.** With the default method, buffered blocks always get block updates (a gdpc
quirk: `set_do_block_updates(false)` only affects unbuffered placement). The bulk methods honor
`set_do_block_updates(false)`, which skips neighbor updates (sand won't fall, water won't flow,
fences won't connect until something updates them) and is about 1.5× faster.

## 2. Build in release mode

An unoptimized (`dev`) build of gdrc is 9–60× slower:

| Benchmark | dev profile | release |
| --- | ---: | ---: |
| `shapes/ellipsoid_filled/64` | 4.74 ms | 79 µs |
| `shapes/flood_fill/32` | 3.57 ms | 79 µs |
| `shapes/line_wide/64` | 2.01 ms | 79 µs |
| `editor/cuboid_16` (4096 blocks, end to end) | 4.73 ms | 0.55 ms |

Run your generator with `cargo run --release`. If you want fast debug builds of your own code,
optimize just the dependencies in your `Cargo.toml`:

```toml
[profile.dev.package."*"]
opt-level = 3
```

## 3. Keep buffering on when you place blocks one at a time

`buffering` collects placed blocks and sends them in one request per `buffer_limit` blocks.
Without it, **every `place_block` call is an HTTP request**:

| 512 `place_block` calls | time |
| --- | ---: |
| `buffering: false` (512 requests) | 17.3 ms |
| `buffering: true` (1 request) | 0.13 ms |

That is 129× on loopback, and far more against a real server. Multi-block calls
(`place_blocks`, every `geometry::place_*`, `Model::build`) buffer internally even when
buffering is off, as in gdpc, so the difference only shows up for block-by-block loops. Turn
buffering on once (`EditorOptions { buffering: true, .. }` or `editor.set_buffering(true)`) and
call `flush_buffer()` at the end. Dropping the editor also flushes, but it logs errors instead of
returning them.

## 4. Use a large buffer limit

Each flush is one request, so the buffer limit sets the request count:

| 4096 blocks, `buffer_limit` | requests | time |
| ---: | ---: | ---: |
| 64 | 64 | 2.55 ms |
| 256 | 16 | 0.90 ms |
| 1024 (default) | 4 | 0.46 ms |
| 4096 | 1 | 0.35 ms |

Raise it for big builds (`set_buffer_limit(4096)` or more). The trade-offs: blocks reach the
world later, and memory grows with the limit (gdrc pre-sizes the buffer up to 8192 entries).

## 5. Prefer one call for many blocks over a loop of single calls

| 4096 blocks, buffered | time |
| --- | ---: |
| `geometry::place_cuboid` | 0.46 ms |
| `editor.place_blocks(positions, &block, None)` | 0.48 ms |
| loop of `editor.place_block(position, &block, None)` | 0.80 ms |
| same loop, creating `Block::new(..)` for every position | 0.88 ms |

A multi-block call transforms the block once and does the per-call bookkeeping once. Build your
`Block`s once, outside loops, and pass references (`&block`): `Block::new` allocates.

The shape functions (`vector_tools::{line_3d, ellipsoid, cylinder, filled_3d, ...}`) are cheap
next to placement (a 64-wide filled ellipsoid, 137 k points, takes about 80 µs), so compute shapes
freely and place their points with one `place_blocks` call.

## 6. Read the world from a cached world slice

Without a world slice, every `get_block` that misses the block cache is a request:

| Reading blocks | time | per block |
| --- | ---: | ---: |
| 64 × `get_block` answered by the server | 2.07 ms | 32 µs |
| `cache_world_slice` for a 64×64 area (one request + decoding) | 0.33 ms | — |
| 4096 × `get_block` from the cached slice | 0.39 ms | 96 ns |
| 4096 × `editor.world_slice().get_block(..)` directly | 0.34 ms | 83 ns |

Loading a slice costs about as much as ten single-block reads and then answers any number of
reads in that area without requests. Before analysing terrain, call
`editor.cache_world_slice(Some(rect), None)` for the area (for example the build area), and
`update_world_slice()` after other programs or players change it. The editor keeps the slice up
to date with its own placements (it marks those blocks outdated and asks the server again).

For surface finding, use the slice's heightmaps (`world_slice().heightmap("MOTION_BLOCKING_NO_LEAVES")`)
instead of scanning columns with `get_block`. For bulk reads that don't need the editor's
transform, read the `WorldSlice` directly: it skips the editor's transform and cache bookkeeping.
For a one-off region outside the slice, `interface::Client::get_blocks(position, Some(size), ..)`
fetches the whole box in one request.

## 7. Turn caching off if you only place

The block `caching` option remembers placed and read blocks so later `get_block` calls skip a
request. It costs bookkeeping on every placement:

| 4096 blocks placed | time |
| --- | ---: |
| `caching: false` | 0.46 ms |
| `caching: true` | 0.55 ms |

Keep it on if you read back what you placed (or read the same blocks repeatedly without a world
slice); turn it off for write-only generators. `cache_limit` bounds its memory.

## 8. Multithreaded flushing: rarely worth it

With `multithreading: true`, flushes run on background threads while your code keeps placing.
On the stub, 4 workers flush 16 requests of 256 blocks in 0.53 ms instead of 0.90 ms. **Against a
real server it doesn't help:** the interface runs requests one at a time (HTTP and WebSocket
alike), so 4096 blocks took 87 ms with 1 worker and 87 ms with 4. A bigger buffer, or a bulk
`FlushMethod`, cuts server time; extra workers don't.

If you use it anyway: a failed background flush is only logged (`log::error!`), as in gdpc; it
is not returned to your code. Install a `log` backend (e.g. `env_logger`) so you see those
errors, and call `await_buffer_flushes(None)` before reading back what you placed.

## 9. What doesn't matter (much)

- **Transforms.** Placing oriented blocks (stairs) through a rotated and flipped
  `Transform` costs the same as without one (0.52 ms vs 0.53 ms for 4096). Use `push_transform`
  for local coordinate systems freely.
- **Palettes.** Placing from a three-block palette costs about 1.6× a single block (0.72 ms vs
  0.46 ms for 4096), because every position gets its own pick. That's cheap next to a request.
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
there (`flush_method_scene` gives the client-side cost of each `FlushMethod`: 6–10 ms for the
scene, against 49–966 ms end to end). The live-server numbers came from a throwaway end-to-end
harness run against a dev server (`./gradlew :fabric:runServer` in the GDMC HTTP interface repo,
flat world, offline mode).
