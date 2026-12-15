# gdrc

A Rust port of [gdpc](https://github.com/avdstaaij/gdpc), the Python framework for procedural
generation in Minecraft (the [GDMC](https://gendesignmc.wikidot.com/) settlement generation
challenge). It talks to Minecraft through the
[GDMC HTTP Interface](https://github.com/Niels-NTG/gdmc_http_interface) mod.

The API mirrors gdpc's one to one, verified against characterization tests of gdpc itself. It
adds a faster default flush (`FlushMethod::Auto`: about 12× fewer server milliseconds for a
typical build) and works with the stock mod.

```rust,no_run
use gdrc::editor::{Editor, EditorOptions};
use gdrc::geometry::place_cuboid;
use gdrc::Block;
use glam::IVec3;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut editor = Editor::new(EditorOptions { buffering: true, ..EditorOptions::default() });
    let build_area = editor.get_build_area()?;
    editor.set_transform(build_area.offset);
    place_cuboid(&mut editor, IVec3::ZERO, IVec3::new(9, 4, 9), &Block::new("minecraft:stone"), None)?;
    editor.flush_buffer()?;
    Ok(())
}
```

## Installing

```toml
[dependencies]
gdrc = { git = "https://github.com/cmoyates/gdrc" }
glam = "0.34"
```

## Documentation

- [docs/GUIDE.md](docs/GUIDE.md): how to use the library, and use it well.
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md): what makes builds fast, with measurements.
- [PORTING.md](PORTING.md): gdpc → gdrc name mapping, differences and kept upstream quirks.
- `cargo doc --open`: API reference.

## Development

See [AGENTS.md](AGENTS.md) for the checks (`cargo fmt`, `clippy -D warnings`, `nextest`, doctests)
and benchmarks.

## License

MIT; see [LICENSE](LICENSE). gdrc is a port of gdpc, whose MIT license and copyright notices
are kept in [LICENSE-GDPC](LICENSE-GDPC).
