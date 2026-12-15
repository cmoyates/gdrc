# Using gdrc efficiently

gdrc itself is fast. Most of the time in a build goes to the things around it: HTTP requests to
the GDMC interface, and work the server does for each request. The advice below is ordered by
how much it matters. Every number comes from `benches/usage.rs` (and `benches/shapes.rs`), run
with `scripts/bench.py run usage --repeat 5 --filter '^usage::'` on an Apple M3 Max against an
in-process stub of the interface on loopback.

**A real Minecraft server is much slower per request than the stub.** Loopback HTTP here costs
about 30 µs a request; a real server also parses, places blocks on its main thread, and sends
updates to clients. Every saving below that comes from **fewer requests** is therefore larger
against a real game than these numbers show.

## 1. Build in release mode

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

## 2. Keep buffering on when you place blocks one at a time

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

## 3. Use a large buffer limit

Each flush is one request, so the buffer limit sets the request count:

| 4096 blocks, `buffer_limit` | requests | time |
| ---: | ---: | ---: |
| 64 | 64 | 2.55 ms |
| 256 | 16 | 0.90 ms |
| 1024 (default) | 4 | 0.46 ms |
| 4096 | 1 | 0.35 ms |

Raise it for big builds (`set_buffer_limit(4096)` or more). The trade-offs: blocks reach the
world later, and memory grows with the limit (gdrc pre-sizes the buffer up to 8192 entries).

## 4. Prefer one call for many blocks over a loop of single calls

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

## 5. Read the world from a cached world slice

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

## 6. Turn caching off if you only place

The block `caching` option remembers placed and read blocks so later `get_block` calls skip a
request. It costs bookkeeping on every placement:

| 4096 blocks placed | time |
| --- | ---: |
| `caching: false` | 0.46 ms |
| `caching: true` | 0.55 ms |

Keep it on if you read back what you placed (or read the same blocks repeatedly without a world
slice); turn it off for write-only generators. `cache_limit` bounds its memory.

## 7. Multithreaded flushing helps when requests are slow

With `multithreading: true`, flushes run on background threads while your code keeps placing:

| 4096 blocks, `buffer_limit` 256 (16 requests) | time |
| --- | ---: |
| single-threaded flushes | 0.90 ms |
| `multithreading`, 1 worker | 0.85 ms |
| `multithreading`, 4 workers | 0.53 ms |

On loopback a bigger buffer still beats more threads (one 4096-block request: 0.35 ms). Against
a real server, whose requests take much longer, background flushing overlaps that wait with your
generator's work. Use both: a large `buffer_limit` and `multithreading` with a few workers.

The catch: a failed background flush is only logged (`log::error!`), as in gdpc; it is not
returned to your code. Install a `log` backend (e.g. `env_logger`) so you see those errors, and
call `await_buffer_flushes(None)` before reading back what you placed.

## 8. What doesn't matter (much)

- **Transforms.** Placing oriented blocks (stairs) through a rotated and flipped
  `Transform` costs the same as without one (0.52 ms vs 0.53 ms for 4096). Use `push_transform`
  for local coordinate systems freely.
- **Palettes.** Placing from a three-block palette costs about 1.6× a single block (0.72 ms vs
  0.46 ms for 4096), because every position gets its own pick. That's cheap next to a request.
  To place one block type many times, pass the block, not a one-element palette.

## 9. Server-side settings (not measured here)

The stub doesn't simulate the game, so these effects aren't in the numbers above. They follow
from what the GDMC interface does:

- `set_do_block_updates(false)` skips neighbor updates (physics, water flow, redstone) for
  placed blocks, which saves server time on large builds. It also means sand won't fall and water
  won't flow until something updates those blocks.
- Large structures can be sent as one NBT structure with `interface::Client::place_structure`
  instead of per-block placement.

## Reproducing

```bash
scripts/bench.py run usage --repeat 5 --filter '^usage::'
cargo bench --bench usage            # quick look
```

The benchmark code is in `benches/usage.rs`; each pattern above is one function there.
