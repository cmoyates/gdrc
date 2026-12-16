# GDRC optimization pass (December 2026)

A systematic performance pass over GDRC, tracked in GitHub issue #9 (child issues #8, #10–#23),
on branch `perf/campaign`. Each change was one isolated experiment, measured A/B, and kept only
if it was faster beyond noise with identical output. This report summarizes the results; the
issues hold every experiment's commands, raw numbers and decision.

## Method

- **Machine**: Apple M3 Max (10 performance and 4 efficiency cores, 128-byte cache lines),
  36 GiB, macOS 27.3; rustc 1.100.0-nightly (2026-08-24), aarch64-apple-darwin, default release
  profile (no `[profile]` changes).
- **Baseline**: `9277f02` (main): `scripts/bench.py run baseline --repeat 5` (80 benches).
  `infra` (`d70347d`) re-ran everything after the new benches were added (108 benches).
- **Per experiment**: build the commit before the change and the change itself, then run the
  affected benches alternately (base, candidate, base, candidate…), each function in its own
  process, 2–3 rounds × 3 repeats. A change counts only if the ranges of the two sides don't
  overlap (`scripts/bench.py compare` uses the same rule: max(3 %, spread)).
- **Profiles**: `xcrun xctrace` Time Profiler on the bench binaries; divan's `AllocProfiler`
  (`benches/alloc.rs`) for allocation counts.
- **Correctness oracle**: the GDPC fixtures (`tests/fixtures/`) and the bench-scale output
  digests (`tests/snapshots/outputs.txt`) were never regenerated. Every kept change passes
  `cargo nextest run` (298 tests), the doctests, and `cargo clippy --all-targets --all-features
  -- -D warnings`. Point order, duplicates, overflow errors and GDPC quirks are unchanged.
- **Guidance used**: Agner Fog, *Optimizing software in C++*, translated to Rust on ARM64. The
  points that mattered here:
  - avoid allocation and hashing in hot loops (ch. 9, 13.x);
  - don't call through function pointers in element loops (7.14);
  - make loops branch-free so they vectorize (12, 15);
  - size work to the output, not to a bounding cube (algorithmic choice first, ch. 3).

  x86-specific advice (division latency, `target-cpu` instruction sets) did not carry over. See
  #18 and #22.

## Results

Final run: `scripts/bench.py run final --repeat 5` at `fba5d23`.

| Compared with | benches | geomean | faster beyond noise | slower beyond noise |
| --- | ---: | ---: | ---: | ---: |
| baseline `9277f02` | 80 | **−22.8 %** | 38 | 0 |
| infra `d70347d` (includes the new flush, realistic-chunk and alloc benches) | 108 | **−35.6 %** | 64 | 0 |

The `usage` benches talk HTTP to an in-process stub. Their absolute times drift by up to about
30 % between sessions, independent of the code: `infra` was slower than `baseline` on some of
them with no library change. Treat their improvement as indicative; the CPU-bound benches below
are stable to a few percent. At baseline the stub also answered every `POST /command` with `[]`,
which made the editor fall back from `fill` and inflated `usage/flush_method_scene/{Fill,Auto}`
(fixed in #10). Those two rows, and the baseline geomean, mix that stub fix with library gains.
`flush/*` vs infra is the clean comparison for flushes.

### Highlights (final vs infra unless noted)

| Area | Bench | Before | After | Change |
| --- | --- | ---: | ---: | ---: |
| Structure flush | `flush/flush_cuboid/Structure` (98k blocks) | 17.3 ms | 1.93 ms | −89 % |
| | `flush/flush_scene/Structure` | 5.50 ms | 1.13 ms | −79 % |
| Fill / Auto flush | `flush/flush_cuboid/Fill` | 6.46 ms | 1.46 ms | −77 % |
| | `flush/flush_scene/Auto` | 6.77 ms | 2.23 ms | −67 % |
| Placement | `editor/cuboid_16` (vs baseline) | 819 µs | 470 µs | −43 % |
| NBT decode | `world/nbt_decode/8` (vs baseline) | 448 µs | 288 µs | −36 % |
| | `world/real_nbt_decode/8` (realistic chunks) | 1.28 ms | 0.83 ms | −35 % |
| World slice | `world/slice_from_nbt/8` (vs baseline) | 131 µs | 94 µs | −28 % |
| | `world/slice_get_block` (vs baseline) | 89.5 µs | 66.5 µs | −26 % |
| | `world/real_get_block_column` | 2.30 ms | 1.46 ms | −37 % |
| | `world/real_primary_biome_column` | 88.5 µs | 6.8 µs | −92 % |
| Shapes | `shapes/line_wide/64` (vs baseline) | 78.7 µs | 15.9 µs | −80 % |
| | `shapes/ellipsoid_hollow/64` (vs baseline) | 60.1 µs | 32.0 µs | −47 % |
| | `shapes/ellipsoid_filled/64` (vs baseline) | 80.2 µs | 66.3 µs | −17 % |

### Allocations (`cargo bench --bench alloc`, infra → final)

| Workload | Allocations | Bytes allocated | Peak live |
| --- | ---: | ---: | ---: |
| Structure flush of the mixed scene | 119,607 → **72** | 10.8 → 1.2 MB | 12.7 → 2.0 MB |
| Auto flush of the mixed scene | 87,450 → **242** | 9.7 → 1.9 MB | 10.5 → 2.4 MB |
| Fill flush of the mixed scene | 19,797 → 19,795 | 7.8 → 5.7 MB | 6.6 → 6.6 MB |
| 4096 × `place_block` (buffered) | 4,096 → **0** | 229 KB → 0 | — |
| `cache_world_slice`, 4×4 realistic chunks | 14,138 → 8,345 | 3.9 → 3.6 MB | 4.55 → 4.23 MB |
| NBT decode, 4×4 realistic chunks | 12,387 → 7,090 | 1.92 → 1.89 MB | — |
| 24 × primary biome | 1,560 → 48 | 28 KB → 2.7 KB | — |

## What changed, by issue

| Issue | Change | Commits | Effect |
| --- | --- | --- | --- |
| #8 | **Bug fix**: `Structure`/`Auto` flushes dropped data blocks (`Block::data`) when no plain block went into the structure | fbb1ef1, e37ff0b | regression tests in `tests/flush_method.rs` |
| #10 | Bench infrastructure: flush-only benches (`benches/flush.rs`), realistic chunks, allocation counts (`benches/alloc.rs`); the stub answers `POST /command` per line | a2c0d4b, d70347d | isolates flush cost from placement |
| #11 | Structure NBT written straight to bytes instead of building a tag tree | 135712c | structure flush −70 %, allocations 119,607 → 72 |
| #12 | Bulk flush grouping: skip hashing a `Block` when an entry repeats the previous one (pointer check) | f757b71 | fewer SipHash calls on runs of equal blocks |
| #13 | Box merging: record each position's box while merging (no filled set); dense index grid for sets that fill at least 1/8 of their bounding box | fd0d8a6, 77b0985 | cuboid Fill −76 % |
| #14 | Editor reuses the previous shared `Arc<Block>` while equal blocks are placed | 24645b4 | 1 → 0 allocations per `place_block` |
| #16 | `WorldSlice` block entities in a position-hashed map (no SipHash per `get_block`) | 21ee568 | `get_block` −32…−38 % at the commit; −26 % end to end (see layout note) |
| #17 | Biome counts by borrowed name; only results allocate | 49ec5cc | primary biome −84 % |
| #18 | Block-state long arrays copied on a section's first lookup, not in `from_nbt`; heightmaps unpacked without a copy | 3ac1f5d | `slice_from_nbt` −17…−22 %, −283 KB peak per 4×4 chunks |
| #19 | NBT decode: monomorphized array element decoder; static keys for ~60 common compound names | 7d24104, 95333f7 | decode −31…−34 %, allocations −43 % |
| #21 | Thick lines: grid sized per axis instead of a cube (keeping GDPC's cube-size overflow error, 5dbe3b6); ellipsoids: branch-free solid rows | 21a74be, 5dbe3b6, 9235ee3 | `line_wide/64` −79 %, `ellipsoid_hollow/64` −46 % |
| #15 | Bench for `replace` filters (`usage::replace_4096`) | fba5d23 | documents a 149× gap; decided: docs only, no new API |

### Code-layout sensitivity of the slice read path

`world/slice_get_block` measured 58–60 µs right after #16 and #18, but 66.5 µs in the final run. A
bisect across five commits (each built in its own worktree, two alternated rounds × 3 repeats)
put the step at `7d24104`:

| Commit | `slice_get_block` | `read_4096_slice_direct` | `real_get_block_column` |
| --- | ---: | ---: | ---: |
| `3ac1f5d` (#18) | 61.2 µs (59–62) | 79.8 µs | 1.46 ms |
| `7d24104` (#19, NBT array decoder) | 67.4 µs (65–69) | 86.6 µs | 1.53 ms |
| `95333f7` (#19, static keys) | 69.7 µs | 80.5 µs | 1.51 ms |
| `9235ee3` (#21) | 66.8 µs | 79.0 µs | 1.48 ms |
| `5dbe3b6` (final code) | 67.5 µs | 81.8 µs | 1.51 ms |

`7d24104` only changes `nbt::Reader::array`, which these benches don't time: the slice is built and
warmed before the timed loop. The read path's code is unchanged, and the other read benches moved
less than 5 % or not at all. This is code-placement sensitivity of a ~16 ns-per-call loop, of the
same kind that thin LTO and `#[inline]` showed (±10–27 % on these benches, #22). The end-to-end
change vs baseline is −26 %.

## Rejected experiments

Each of these was measured, found not to be a consistent win, and left out. The issue comments
record each one's change and numbers.

- **#12 follow-up: address-keyed block interner.** Looking blocks up by `Arc` address cost more
  than the hashing it saved, because the checker scene creates distinct `Arc`s.
- **#18: shift and mask instead of division in packed-array lookups.** `slice_get_block` was 5 %
  faster, but the realistic-chunk reads were 0–4 % slower. Integer division on the M3 takes a few
  cycles, not the tens of cycles Agner gives for x86.
- **#22: `#[inline]` on the `WorldSlice` read path.** −11 % on one bench, +9…+13 % on three.
- **#22: compiler settings** (only through environment variables; `Cargo.toml` unchanged):

  | Setting | Geomean over 52 benches | Notes |
  | --- | ---: | --- |
  | `lto = "thin"` | −2.9 % | `base` drifted −1.7 % between its two runs, so the gain is about 1 % net |
  | `codegen-units = 1` | −1.3 % | |
  | `-C target-cpu=native` | −0.9 % | within noise |
  | fat LTO + `codegen-units = 1` | +4.2 % | `blocks/facing` +176 % |

  No setting is recommended for the library. `docs/PERFORMANCE.md` §2 gives consumer guidance.
- **#20: smaller decay grid.** No change needed. The `Array3<bool>` comes from a zeroed
  allocation, so its pages are committed only when written: a 24 MB virtual grid costs about
  1 MB resident for a 131k-block build. A bitset would need a breaking change to
  `world_slice_decay()`.

## Follow-up proposals

- **#15: `Editor::prefetch_blocks(box)`: decided against.** Prefetching can't match GDPC's lazy
  reads, which interleave with buffer flushes and see outside edits. `docs/PERFORMANCE.md` §6
  recommends `cache_world_slice` before replacing instead, which is 149× faster in the bench with
  today's API.
- **#24 (from #22): PGO: measured, consumer guidance only.** I installed `llvm-tools`, then built
  the 52-bench subset with `-Cprofile-generate`, merged the profiles with the toolchain's
  `llvm-profdata`, and rebuilt with `-Cprofile-use`. Runs alternated with a plain build, 2 rounds ×
  3 repeats.
  - **Trained on the same benches:** −9.0 % geomean; 30 benches faster and 4 slower beyond their
    ranges. `transform_compose` was +133 % and `ellipsoid_filled` +11…+17 %.
  - **Trained on flush and shapes only:** −0.1 % overall, and **+6.5 % on the untrained benches**
    (slice loading +27 %, block reads up to +18 %).

  PGO rewards exactly the trained workload, and a library can't ship it, so
  `docs/PERFORMANCE.md` §2 tells consumers to train on their own generator.
- **#25 (from #17): `WorldSlice::biome_str[_global]`: approved and added** (0a45054,
  c306fe6). It is a borrowed form of `get_biome[_global]` (GDRC-only API, same results), which
  now wraps it. Results for 1536 lookups (`world::real_biome_column_by`): 44.3 → 12.5 µs (−72 %),
  with allocations 1536 → 0.
- **#28: batched `replace` reads: added, on by default.** This revisits #15: the parity argument
  against it gave way to making the fast path the default. `ReplaceReads::Batched` reads what a
  `replace` filter checks with one `GET /blocks` per 16³ section before placing, keeping the
  per-position order (cache, buffer, slice) and re-reading positions the call already placed, so
  only edits by others during the call are missed. `set_world_slice(Arc<WorldSlice>)` shares a
  caller's slice. `usage::replace_4096`: 179 → 3.0 ms; `usage::replace_foundation_252` (#28's
  case): 13.2 → 0.53 ms. `PerBlock` keeps GDPC's behavior; the replay tests pin it.

## Reproducing

```bash
git checkout 9277f02 && scripts/bench.py run baseline --repeat 5
git checkout perf/campaign && scripts/bench.py run final --repeat 5
scripts/bench.py compare baseline final
cargo bench --bench alloc          # allocation counts
```
