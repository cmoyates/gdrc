# gdrc

Rust library crate (edition 2024, MSRV 1.85): a one-to-one port of the Python library [gdpc](https://github.com/avdstaaij/gdpc) (MIT, see `LICENSE-GDPC`). Local Python checkout: `/Users/cristopheryates/Documents/Projects/python/gdpc`, branch `characterization-tests` (push only to `origin`, the cmoyates fork; never open PRs against upstream).

## Skills

Project skills live in `.agents/skills/` (symlinked into `.claude/skills/`), pinned in `skills-lock.json`. Restore with `bunx skills install`; update with `bunx skills update -p`.

- `rust-best-practices`: any Rust writing/refactoring.
- `rust-review`: reviewing Rust code.
- `rust-port`: porting other languages to Rust.
- `blazing-rust`: performance work; measure first, using `--release`.
- `perf-hunt` (local, adapted from imranbarbhuiya/skills, MIT): the optimization-pass process for gdrc (benches, fixtures as the correctness oracle, one change at a time). Not in `skills-lock.json`.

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

divan benches in `benches/` (`shapes`, `blocks`, `world`, `editor`; the editor bench drives a real `Editor` against an in-process HTTP stub). Always `--release` (cargo bench does).

```bash
cargo bench                                  # all; or --bench shapes, or -- <filter>
scripts/bench.py run before                  # saves target/bench/before.json (medians)
scripts/bench.py run after
scripts/bench.py compare before after        # per-bench change + geomean; exit 1 on regression
```

- Compare runs made with the same command: results depend on what ran before in the process (e.g. `ellipsoid_filled` is ~3.5x slower in the full suite than alone, from allocator state).
- Sub-microsecond benches vary ~±5-10% run to run; confirm a win by re-running, alternating before/after.

## Port workflow (TDD)

Port module by module in dependency order: utils, vector_tools, block_state_tools, nbt_tools, block, transform, lookup, minecraft_tools, interface, world_slice, editor, geometry, editor_tools, model.

1. Write pytest characterization tests in gdpc `tests/` that pass against unmodified gdpc `src/`. Assert what the code does, not what seems right.
2. Python writes golden JSON to gdrc `tests/fixtures/` (`.venv/bin/python tests/generate_fixtures.py` in gdpc). The source gdpc commit is recorded in `tests/fixtures/SOURCE`.
3. Write failing Rust tests named after the pytest tests, then implement.
4. Add the module's API and test mapping, differences and quirks to `PORTING.md`. Keep upstream bugs and list them; don't fix them.
