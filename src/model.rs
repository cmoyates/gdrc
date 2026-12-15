//! Port of gdpc `model`: [`Model`], a 3D model of blocks kept in memory so it can be built under
//! different transforms.

use std::collections::HashMap;

use glam::IVec3;

use crate::block::Block;
use crate::editor::Editor;
use crate::interface::InterfaceError;
use crate::transform::Transform;
use crate::vector_tools::Box;

/// A 3D model of blocks, stored x-major (`(x * size.y + y) * size.z + z`). `None` entries are
/// skipped when building.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    size: IVec3,
    blocks: Vec<Option<Block>>,
}

impl Model {
    /// Creates a model of `size`, filled with `blocks` or with `None`.
    ///
    /// A size with a negative component gives an empty model (gdpc quirk).
    ///
    /// # Panics
    ///
    /// Panics if `blocks` is given and its length is not `size.x * size.y * size.z` (so any
    /// `blocks` for a negative volume).
    #[must_use]
    pub fn new(size: IVec3, blocks: Option<Vec<Option<Block>>>) -> Self {
        let volume = i64::from(size.x) * i64::from(size.y) * i64::from(size.z);
        let blocks = match blocks {
            Some(blocks) => {
                assert!(
                    i64::try_from(blocks.len()).is_ok_and(|len| len == volume),
                    "The number of blocks should be equal to size[0] * size[1] * size[2]"
                );
                blocks
            }
            None => vec![None; usize::try_from(volume).unwrap_or(0)],
        };
        Self { size, blocks }
    }

    /// The model's size.
    #[must_use]
    pub const fn size(&self) -> IVec3 {
        self.size
    }

    /// The blocks, in storage order.
    #[must_use]
    pub fn blocks(&self) -> &[Option<Block>] {
        &self.blocks
    }

    /// Mutable access to the blocks (gdpc's `blocks` returns a list sharing the block objects:
    /// blocks can change, the size cannot).
    pub fn blocks_mut(&mut self) -> &mut [Option<Block>] {
        &mut self.blocks
    }

    /// The storage index of `position`, with Python list indexing: the axes are not checked
    /// separately, and a negative index counts from the end.
    fn index(&self, position: IVec3) -> usize {
        let (size, position) = (self.size.as_i64vec3(), position.as_i64vec3());
        let flat = (position.x * size.y + position.y) * size.z + position.z;
        let len = i64::try_from(self.blocks.len()).unwrap_or(i64::MAX);
        let wrapped = if flat < 0 { flat + len } else { flat };
        usize::try_from(wrapped)
            .ok()
            .filter(|&index| index < self.blocks.len())
            .unwrap_or_else(|| panic!("list index out of range"))
    }

    /// The block at `position`.
    ///
    /// # Panics
    ///
    /// Panics if the flat index is out of range. Positions outside the size but inside the flat
    /// range alias other positions (gdpc quirk).
    #[must_use]
    pub fn get_block(&self, position: IVec3) -> Option<&Block> {
        self.blocks[self.index(position)].as_ref()
    }

    /// Sets the block at `position`.
    ///
    /// # Panics
    ///
    /// See [`get_block`](Self::get_block).
    pub fn set_block(&mut self, position: IVec3, block: Option<Block>) {
        let index = self.index(position);
        self.blocks[index] = block;
    }

    /// Builds the model with `editor`, with `transform` pushed onto the editor's transform
    /// (`Transform::default()` for none). Blocks whose ID (or `None` for nothing blocks) is a key
    /// of `substitutions` are placed with the substituted ID. Each block is placed separately.
    ///
    /// # Errors
    ///
    /// Returns an error if a request fails; the editor's transform is restored either way.
    ///
    /// # Panics
    ///
    /// See [`Editor::place_block`].
    pub fn build(
        &self,
        editor: &mut Editor,
        transform: impl Into<Transform>,
        substitutions: &HashMap<Option<&str>, &str>,
        replace: Option<&[&str]>,
    ) -> Result<(), InterfaceError> {
        editor.push_transform(transform, |editor| {
            for position in Box::new(IVec3::ZERO, self.size).points() {
                let Some(block) = self.get_block(position) else {
                    continue;
                };
                let mut block_to_place = block.clone();
                if let Some(&id) = substitutions.get(&block.id.as_deref()) {
                    block_to_place.id = Some(id.to_owned());
                }
                editor.place_block(position, &block_to_place, replace)?;
            }
            Ok(())
        })
    }
}
