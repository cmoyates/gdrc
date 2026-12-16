# GDRC

Rust library crate (edition 2024, MSRV 1.85): a one-to-one port of the Python library [GDPC](https://github.com/avdstaaij/gdpc) (MIT, see `LICENSE-GDPC`). Local Python checkout: `/Users/cristopheryates/Documents/Projects/python/gdpc`, branch `characterization-tests` (push only to `origin`, the cmoyates fork; never open PRs against upstream).

## Skills

Project skills live in `.agents/skills/` (symlinked into `.claude/skills/`), pinned in `skills-lock.json`. Restore with `bunx skills install`; update with `bunx skills update -p`.

- `rust-best-practices`: any Rust writing/refactoring.
- `rust-review`: reviewing Rust code.
- `rust-port`: porting other languages to Rust.
- `blazing-rust`: performance work; measure first, using `--release`.
- `perf-hunt` (local, adapted from imranbarbhuiya/skills, MIT): the optimization-pass process for GDRC (benches, fixtures as the correctness oracle, one change at a time). Not in `skills-lock.json`.

## Before handing back code

```bash
cargo fmt
cargo clippy --all-targets --all-features -- -D warnings
cargo nextest run
cargo test --doc   # nextest skips doctests
```

- Lints are configured in `Cargo.toml` `[lints]` and `clippy.toml` (BeautifulRust config). Fix lints, don't silence them; when you must, use `#[expect(lint, reason = "...")]` on the narrowest item. Never `#![deny(warnings)]` in source.
- No new dependencies or build-profile changes (LTO, codegen-units, etc.) without asking.

## Benchmarks

divan benches in `benches/` (`shapes`, `blocks`, `world`, `editor`, `usage`, `flush`, `alloc`; `editor`, `usage` and `flush` drive a real `Editor` against an in-process HTTP stub, `flush` times only the flush, `alloc` counts allocations and its times are not comparable). `usage` compares ways of calling the library and backs `docs/PERFORMANCE.md`: update the guide's numbers when they change. Every bench unwraps its result, so it times only the success path. `scripts/bench.py` runs each benchmark function in its own process (in one process, results depend on what ran before, through allocator state).

```bash
scripts/bench.py run before --repeat 3                 # all; saves target/bench/before.json
scripts/bench.py run after --repeat 3 --filter '^shapes::ellipsoid'
scripts/bench.py compare before after                  # change vs per-bench noise band; exit 1 on regression
cargo bench --bench shapes -- ellipsoid                # quick look (one process: don't compare these)
```

- `compare` counts a change only beyond max(3 %, the spread between repeats). Use `--repeat 3` or more; alternate before/after runs for small effects. Don't benchmark while builds or other benches run.
- `tests/output_snapshots.rs` digests outputs at bench scale (point order, duplicates, block strings, errors, request bodies) in `tests/snapshots/outputs.txt`. It is the behavior oracle for performance work: never regenerate it (`UPDATE_SNAPSHOTS=1`) to make an optimization pass.

## Port workflow (TDD)

Port module by module in dependency order: utils, vector_tools, block_state_tools, nbt_tools, block, transform, lookup, minecraft_tools, interface, world_slice, editor, geometry, editor_tools, model.

1. Write pytest characterization tests in GDPC `tests/` that pass against unmodified GDPC `src/`. Assert what the code does, not what seems right.
2. Python writes golden JSON to GDRC `tests/fixtures/` (`.venv/bin/python tests/generate_fixtures.py` in GDPC). The source GDPC commit is recorded in `tests/fixtures/SOURCE`.
3. Write failing Rust tests named after the pytest tests, then implement.
4. Add the module's API and test mapping, differences and quirks to `PORTING.md`. Keep upstream bugs and list them; don't fix them.
