//! Rust port of [GDPC](https://github.com/avdstaaij/gdpc), a framework for procedural
//! generation in Minecraft with the GDMC HTTP Interface mod.
//!
//! For performance advice (buffering, world slices, release builds), see `docs/PERFORMANCE.md`
//! in the repository.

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
pub mod transform;
pub mod utils;
pub mod vector_tools;
pub mod world_slice;

pub use block::Block;
pub use editor::Editor;
pub use transform::Transform;
pub use vector_tools::{Box, Rect};
