//! Port of GDPC `model`: [`Model`], a 3D model of blocks kept in memory so it can be built under
//! different transforms.

use std::collections::HashMap;

use glam::IVec3;
use thiserror::Error;

use crate::block::Block;
use crate::editor::{Editor, EditorError, ReplaceReads};
use crate::error::{OverflowError, TryArith};
use crate::transform::Transform;
use crate::vector_tools::Box;

/// An error creating, indexing or building a [`Model`].
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ModelError {
    /// The number of blocks does not match the size (GDPC: `ValueError`).
    #[error("The number of blocks should be equal to size[0] * size[1] * size[2]")]
    BlockCountMismatch {
        /// `size.x * size.y * size.z`.
        expected: i64,
        /// The number of blocks given.
        actual: usize,
    },
    /// A position's flat index is out of range (GDPC: `IndexError`).
    #[error("list index out of range")]
    IndexOutOfRange(IVec3),
    /// An index computation overflowed.
    #[error(transparent)]
    Overflow(#[from] OverflowError),
    /// Building the model failed.
    #[error(transparent)]
    Editor(#[from] EditorError),
}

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
    /// A size with a negative component gives an empty model (GDPC quirk).
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::BlockCountMismatch`] if `blocks` is given and its length is not
    /// `size.x * size.y * size.z` (so any `blocks` for a negative volume).
    pub fn new(size: IVec3, blocks: Option<Vec<Option<Block>>>) -> Result<Self, ModelError> {
        let volume = i64::from(size.x)
            .try_mul(i64::from(size.y))?
            .try_mul(i64::from(size.z))?;
        let blocks = match blocks {
            Some(blocks) => {
                if i64::try_from(blocks.len()).ok() != Some(volume) {
                    return Err(ModelError::BlockCountMismatch {
                        expected: volume,
                        actual: blocks.len(),
                    });
                }
                blocks
            }
            None => vec![None; usize::try_from(volume).unwrap_or(0)],
        };
        Ok(Self { size, blocks })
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

    /// Mutable access to the blocks (GDPC's `blocks` returns a list sharing the block objects:
    /// blocks can change, the size cannot).
    pub fn blocks_mut(&mut self) -> &mut [Option<Block>] {
        &mut self.blocks
    }

    /// The storage index of `position`, with Python list indexing: the axes are not checked
    /// separately, and a negative index counts from the end.
    fn index(&self, position: IVec3) -> Result<usize, ModelError> {
        let (size, p) = (self.size.as_i64vec3(), position.as_i64vec3());
        let flat =
            p.x.try_mul(size.y)?
                .try_add(p.y)?
                .try_mul(size.z)?
                .try_add(p.z)?;
        let len = i64::try_from(self.blocks.len()).unwrap_or(i64::MAX);
        let wrapped = if flat < 0 { flat.try_add(len)? } else { flat };
        usize::try_from(wrapped)
            .ok()
            .filter(|&index| index < self.blocks.len())
            .ok_or(ModelError::IndexOutOfRange(position))
    }

    /// The block at `position`.
    ///
    /// Positions outside the size but inside the flat range alias other positions (GDPC quirk).
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::IndexOutOfRange`] if the flat index is out of range.
    pub fn get_block(&self, position: IVec3) -> Result<Option<&Block>, ModelError> {
        let index = self.index(position)?;
        Ok(self.blocks.get(index).and_then(Option::as_ref))
    }

    /// Sets the block at `position`.
    ///
    /// # Errors
    ///
    /// See [`get_block`](Self::get_block).
    pub fn set_block(&mut self, position: IVec3, block: Option<Block>) -> Result<(), ModelError> {
        let index = self.index(position)?;
        if let Some(slot) = self.blocks.get_mut(index) {
            *slot = block;
        }
        Ok(())
    }

    /// Builds the model with `editor`, with `transform` pushed onto the editor's transform
    /// (`Transform::default()` for none). Blocks whose ID (or `None` for nothing blocks) is a key
    /// of `substitutions` are placed with the substituted ID. Each block is placed separately.
    ///
    /// # Errors
    ///
    /// Returns an error if pushing the transform or placing a block fails (see
    /// [`Editor::place_block`]); the editor's transform is restored either way.
    pub fn build(
        &self,
        editor: &mut Editor,
        transform: impl Into<Transform>,
        substitutions: &HashMap<Option<&str>, &str>,
        replace: Option<&[&str]>,
    ) -> Result<(), ModelError> {
        editor
            .push_transform(transform, |editor| {
                let place_all = |editor: &mut Editor| -> Result<(), ModelError> {
                    for position in Box::new(IVec3::ZERO, self.size).points()? {
                        let Some(block) = self.get_block(position)? else {
                            continue;
                        };
                        let mut block_to_place = block.clone();
                        if let Some(&id) = substitutions.get(&block.id.as_deref()) {
                            block_to_place.id = Some(id.into());
                        }
                        editor.place_block(position, &block_to_place, replace)?;
                    }
                    Ok(())
                };
                if replace.is_none() || editor.replace_reads() != ReplaceReads::Batched {
                    return place_all(editor);
                }
                // Read the blocks to replace up front, up to the first position that fails to
                // transform (placing stops there anyway).
                let mut targets = Vec::new();
                for position in Box::new(IVec3::ZERO, self.size).points()? {
                    if self.get_block(position)?.is_none() {
                        continue;
                    }
                    match editor.transform().apply(position) {
                        Ok(target) => targets.push(target),
                        Err(_) => break,
                    }
                }
                editor.with_replace_snapshot(&targets, place_all)
            })
            .map_err(EditorError::from)?
    }
}
