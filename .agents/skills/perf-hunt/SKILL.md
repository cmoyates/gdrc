---
name: perf-hunt
description: Performance pass over gdrc: choose workloads from the divan benches, baseline, find the biggest bottlenecks, change them one at a time while the fixture test suite proves behavior is unchanged, and report measured results. Use for "make gdrc faster", a hill-climb optimization pass, speeding up one module or flow, or investigating a slow benchmark.
---

# Performance hunt (gdrc)

Adapted from [imranbarbhuiya/skills `perf-hunt`](https://github.com/imranbarbhuiya/skills/tree/main/skills/perf-hunt) (MIT, see `LICENSE`) for a Rust library ported from Python, whose correctness is defined by golden fixtures recorded from gdpc. For low-level Rust techniques (allocation, bounds checks, vectorization, profiling tools), read the `blazing-rust` skill; this skill is the process.

Run the whole pass yourself: pick workloads, baseline, fix the biggest bottlenecks, verify, report. Keep going after the first win. Respect a narrower request: if asked only to explain or audit, investigate and answer within that scope.

## Ground rules

- **Behavior is fixed by the fixtures.** `cargo nextest run` replays gdpc's recorded outputs, including its quirks (point order, duplicate points, errors, `"None"` strings, request bodies and their order). A faster version must produce identical results on every input, including adverse ones: overflow still returns the same `OverflowError`/`VectorToolsError`, never wraps or panics. Upstream bugs listed in `PORTING.md` stay.
- **The strict lint config stays.** Run `cargo clippy --all-targets --all-features -- -D warnings`. No `unsafe` unless it beats the best safe version beyond noise and is documented (`undocumented_unsafe_blocks` is denied). The `clippy.toml` `disallowed-methods` rules hold (no overflowing `abs`/`pow`/glam `dot`, no stray `rand`).
- **No new dependencies, build-profile changes (LTO, codegen-units, target-cpu) or public API changes without asking.** Measure or estimate their gain and report it instead.
- **Commits.** On a feature branch, commit each retained win separately (one optimization per commit, with its before/after in the message), per the project's commit rules. Never push to or merge into `main` without the user's direction.

## Measure

The harness (see `AGENTS.md` "Benchmarks"):

```bash
scripts/bench.py run before --repeat 3 --filter '^shapes::'   # each function in its own process
scripts/bench.py run after  --repeat 3 --filter '^shapes::'
scripts/bench.py compare before after   # change vs per-bench noise band, geomean, exit 1 on regression
```

| Bench file | Covers | Library code |
| --- | --- | --- |
| `shapes` | lines, ellipsoids, cylinders, box iterators, flood fill, neighbors | `vector_tools.rs` |
| `blocks` | block transform, state helpers, `Display`, `Transform` | `block.rs`, `block_state_tools.rs`, `transform.rs` |
| `world` | NBT decode/encode, `WorldSlice::from_nbt`, `get_block`/`get_biome` | `nbt.rs`, `world_slice.rs` |
| `editor` | the library as a whole: `Editor` + `geometry` placing a cuboid and a small house, and reading through a cached slice, against an in-process HTTP stub | `editor.rs`, `geometry.rs`, `interface.rs` |

- Only compare `bench.py` runs. A plain `cargo bench` runs a whole file in one process, where allocator state from earlier benches shifts later ones (`ellipsoid_filled` measured 3.5× apart).
- `compare` treats a change as real only beyond max(3 %, the spread between repeats). Use `--repeat 3`+, and alternate before/after for small effects. Don't benchmark while builds or other benches run (Apple-silicon efficiency cores make contention worse).
- The behavior oracle is the fixtures **plus** `tests/output_snapshots.rs` (digests of outputs at bench scale, including order, duplicates, errors and request bodies). Never regenerate its snapshot file to make a change pass.
- When a workload the user cares about has no bench, add one (a small `#[divan::bench]` that unwraps its result) before optimizing it, and commit it separately.

## Find the expensive work

1. **Baseline.** Record the commit, command, toolchain (`rustc --version`), CPU and the saved `bench.py` label. Try small, typical and large sizes (the `args`) to see the growth rate before reading code.
2. **Count what multiplies.** Compare growth against the output size: a shape whose time grows faster than its point count, a per-block cost in the editor that is constant but large, work proportional to the whole slice when one section is read. Separate the shape computation from placement (compare `shapes` with `editor`).
3. **Profile the hot one.** `samply record target/release/deps/<bench>-<hash> --bench <filter>` or `cargo instruments`, if installed (don't install tools without asking). Without a profiler, time sub-steps with a temporary bench, then remove it.
4. **Test the explanation.** State a prediction ("removing the dense grid makes `line_wide/64` scale with its output"), change one thing, check the prediction. If the time doesn't move, the hypothesis is wrong; revert and keep looking.
5. **Rank** by (calls per real build) × (cost). The per-block paths (`Editor::place_block*`, the transform, `Block::transformed`, request-body formatting, cache inserts) run thousands of times per build and outrank a shape that runs once.

Read [references/library.md](references/library.md) for the gdrc-specific checklist of likely causes and what must not change.

## Improve one bottleneck at a time

1. Pick the highest-impact supported cause. Name the bench that should move and the fixture tests that guard the behavior.
2. Make the smallest change that removes the cost at its source. Keep each experiment separable.
3. Run `cargo nextest run` (and the specific fixture test for the module), clippy, then the bench comparison. If a test fails, the change is wrong, not the fixture. If there's no gain beyond noise, revert it and try the next idea; note it as discarded.
4. Commit the retained change. Re-profile: what dominates now is the next target.
5. Stop when the target is met, the remaining cost is near its floor (bytes moved or points produced at memory/instruction speed), or the next change needs an API change, a dependency or a behavior decision. Then run the full suite (`cargo bench` via `bench.py run`) on the combined result against the original baseline, and `cargo test --doc`.

## Prove the result

- Same inputs, same command, alternating order, repeated baseline. Report medians and the spread `bench.py` shows; say how many runs.
- Check the trade-offs: memory (a precomputed table, a bigger buffer), latency moved elsewhere (a lazily built index paid on first `get_block`), behavior on adverse inputs (empty shapes, negative sizes, `i32` extremes that must still return overflow errors).
- When a change rests on an invariant the fixtures don't exercise (for example: points stay sorted, an index can't overflow), add a focused unit test that would fail on a wrong implementation.

## Report

Lead with the whole-workload outcome (`bench.py compare` of the full suite: geomean and the headline benches). For each retained change: cause, files, before → after with units, conditions, trade-off, commit. List the checks run (nextest count, clippy, doctests). Mention discarded experiments that explain a decision. Separate measured results from estimates and remaining leads, with the next candidate and its expected gain. Never claim a gain you didn't measure.
