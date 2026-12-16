//! Rust port of [GDPC](https://github.com/avdstaaij/gdpc), a framework for procedural
//! generation in Minecraft with the GDMC HTTP Interface mod.
//!
//! For a usage guide, see `docs/GUIDE.md` in the repository; for performance advice (bulk
//! flushes, buffering, world slices, release builds), `docs/PERFORMANCE.md`.

pub mod block;
pub mod block_state_tools;
pub mod editor;
pub mod editor_tools;
pub mod error;
pub mod geometry;
pub mod interface;
pub mod lookup;
pub mod minecraft_tools;
pub mod model;
pub mod nbt;
pub mod nbt_tools;
pub(crate) mod position_hash;
pub mod transform;
pub mod utils;
pub mod vector_tools;
pub mod world_slice;

pub use block::Block;
pub use editor::Editor;
pub use transform::Transform;
pub use vector_tools::{Box, Rect};

/// Compiles the code in the markdown docs as doctests, so they keep up with the API.
#[cfg(doctest)]
mod markdown_docs {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../docs/GUIDE.md")]
    struct Guide;
    #[doc = include_str!("../docs/PERFORMANCE.md")]
    struct Performance;
}
