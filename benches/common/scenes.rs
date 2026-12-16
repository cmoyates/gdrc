//! Buffer contents for the flush benchmarks (`flush.rs`, `alloc.rs`).
#![expect(
    clippy::missing_panics_doc,
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "benchmark setup: failures abort the run; inputs are small constants"
)]

use gdrc::block::Block;
use gdrc::editor::{BlockOrPalette, Editor, Palette};
use gdrc::geometry::{place_cuboid, place_cuboid_hollow};
use glam::IVec3;

/// Terrain (64×64 columns of stone, dirt, grass) and a hollow palette house: 26k blocks.
pub fn scene(editor: &mut Editor) {
    let stone = Block::new("minecraft:stone");
    let dirt = Block::new("minecraft:dirt");
    let grass = Block::new("minecraft:grass_block");
    let mut seed: u32 = 12_345;
    for x in 0..64 {
        for z in 0..64 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let height = 4 + (x / 9 + z / 7) % 5 + i32::try_from((seed >> 16) % 3).unwrap();
            for y in 0..height {
                let block = if y == height - 1 {
                    &grass
                } else if y >= height - 3 {
                    &dirt
                } else {
                    &stone
                };
                editor
                    .place_block(IVec3::new(x, y, z), block, None)
                    .unwrap();
            }
        }
    }
    let bricks = [
        Block::new("minecraft:stone_bricks"),
        Block::new("minecraft:mossy_stone_bricks"),
    ];
    let palette: BlockOrPalette<'_> = Palette::try_from(&bricks).unwrap().into();
    place_cuboid_hollow(
        editor,
        IVec3::new(8, 14, 8),
        IVec3::new(27, 23, 21),
        palette,
        None,
    )
    .unwrap();
}

/// A solid 64×24×64 stone cuboid: 98k blocks.
pub fn cuboid(editor: &mut Editor) {
    let stone = Block::new("minecraft:stone");
    place_cuboid(editor, IVec3::ZERO, IVec3::new(63, 23, 63), &stone, None).unwrap();
}

/// 4096 stone blocks at pseudo-random positions in a 256³ volume.
pub fn scatter(editor: &mut Editor) {
    let stone = Block::new("minecraft:stone");
    let mut seed: u32 = 7;
    let mut next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        i32::try_from((seed >> 8) % 256).unwrap()
    };
    let positions: Vec<IVec3> = (0..4096)
        .map(|_| IVec3::new(next(), next(), next()))
        .collect();
    editor.place_blocks(positions, &stone, None).unwrap();
}

/// A 32³ 3-D checkerboard of two blocks: no two equal neighbors.
pub fn checker(editor: &mut Editor) {
    let blocks = [
        Block::new("minecraft:white_concrete"),
        Block::new("minecraft:black_concrete"),
    ];
    for x in 0..32 {
        for y in 0..32 {
            for z in 0..32 {
                let block = &blocks[usize::try_from((x + y + z) % 2).unwrap()];
                editor
                    .place_block(IVec3::new(x, y, z), block, None)
                    .unwrap();
            }
        }
    }
}

/// A 16³ stone cube with every eighth block a chest with block entity data.
pub fn chests(editor: &mut Editor) {
    let stone = Block::new("minecraft:stone");
    let chest = Block {
        data: Some("{Items:[{Slot:0b,id:\"minecraft:bread\",count:3}]}".into()),
        ..Block::new("minecraft:chest")
    };
    for x in 0..16 {
        for y in 0..16 {
            for z in 0..16 {
                let block = if (x * 7 + y * 3 + z) % 8 == 0 {
                    &chest
                } else {
                    &stone
                };
                editor
                    .place_block(IVec3::new(x, y, z), block, None)
                    .unwrap();
            }
        }
    }
}
