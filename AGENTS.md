# gdrc

Rust binary crate (edition 2024, MSRV 1.85).

## Skills

Project skills live in `.agents/skills/` (symlinked into `.claude/skills/`), pinned in `skills-lock.json`. Restore with `bunx skills install`; update with `bunx skills update -p`.

- `rust-best-practices`: any Rust writing/refactoring.
- `rust-review`: reviewing Rust code.
- `rust-port`: porting other languages to Rust.
- `blazing-rust`: performance work; measure first, using `--release`.

## Before handing back code

```bash
cargo fmt
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

- Lints are configured in `Cargo.toml` `[lints]` and `clippy.toml` (BeautifulRust config, minus library-only lints). Fix lints, don't silence them; when you must, use `#[expect(lint, reason = "...")]` on the narrowest item. Never `#![deny(warnings)]` in source.
- Application code: concrete types, `anyhow`-style errors, no speculative generality.
- No new dependencies or build-profile changes (LTO, codegen-units, etc.) without asking.
