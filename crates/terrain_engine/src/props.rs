//! Decorative prop kinds and deterministic, jittered-grid prop placement.
//!
//! Props are purely decorative in this milestone: they never block movement. The engine
//! only decides *what* spawns where (`PropSpawn`); the Bevy adapter paints the sprites.
//! Placement is a jittered grid of 4×4-cell blocks (64×64 px). Each block makes at most
//! one attempt: hash → biome density roll → jittered sub-cell → walkable ground check.
//! That is blue-noise-like spacing, never a high-frequency noise threshold.

use crate::biome::{BiomeDef, biome_def};
use crate::fields::ChunkContext;
use crate::hash::{hash2, hash3};
use crate::{CELL_PX, CHUNK_CELLS, CellKind, TerrainEngine};

/// The block grid props are scattered on, in cells.
pub const PROP_BLOCK_CELLS: i32 = 4;

/// Decorative prop kinds. Each has 2–3 symmetric variants painted by the adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum PropKind {
    Oak,
    AutumnOak,
    Pine,
    SnowPine,
    Acacia,
    JungleTree,
    DeadTree,
    Cactus,
    Rock,
    Bush,
    FlowerClump,
    GrassTuft,
    Reeds,
    Glowcap,
}

impl PropKind {
    pub const ALL: [PropKind; 14] = [
        PropKind::Oak,
        PropKind::AutumnOak,
        PropKind::Pine,
        PropKind::SnowPine,
        PropKind::Acacia,
        PropKind::JungleTree,
        PropKind::DeadTree,
        PropKind::Cactus,
        PropKind::Rock,
        PropKind::Bush,
        PropKind::FlowerClump,
        PropKind::GrassTuft,
        PropKind::Reeds,
        PropKind::Glowcap,
    ];

    /// Number of variants the engine may emit for this kind (index range `0..count`).
    pub const fn variant_count(self) -> u8 {
        match self {
            PropKind::Oak
            | PropKind::AutumnOak
            | PropKind::Pine
            | PropKind::SnowPine
            | PropKind::Acacia
            | PropKind::JungleTree
            | PropKind::DeadTree => 12,
            PropKind::Cactus => 8,
            PropKind::Bush => 6,
            PropKind::FlowerClump => 4,
            PropKind::GrassTuft => 6,
            PropKind::Reeds => 3,
            PropKind::Glowcap => 4,
            PropKind::Rock => 20,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            PropKind::Oak => "Oak",
            PropKind::AutumnOak => "Autumn Oak",
            PropKind::Pine => "Pine",
            PropKind::SnowPine => "Snow Pine",
            PropKind::Acacia => "Acacia",
            PropKind::JungleTree => "Jungle Tree",
            PropKind::DeadTree => "Dead Tree",
            PropKind::Cactus => "Cactus",
            PropKind::Rock => "Rock",
            PropKind::Bush => "Bush",
            PropKind::FlowerClump => "Flower Clump",
            PropKind::GrassTuft => "Grass Tuft",
            PropKind::Reeds => "Reeds",
            PropKind::Glowcap => "Glowcap",
        }
    }
}

/// One prop emitted by the engine for a chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropSpawn {
    pub kind: PropKind,
    /// World pixel x of the sprite's centre (and its base).
    pub x_px: i32,
    /// World pixel y (DOWN) of the prop's base line; the sprite stands on this row.
    pub y_px: i32,
    pub variant: u8,
}

/// A weighted entry in a biome's prop table.
#[derive(Clone, Copy, Debug)]
pub struct PropWeight {
    pub kind: PropKind,
    pub weight: u32,
}

const fn w(kind: PropKind, weight: u32) -> PropWeight {
    PropWeight { kind, weight }
}

/// Default prop lists; a biome definition references one of these.
pub(crate) const MEADOW_PROPS: &[PropWeight] =
    &[w(PropKind::Oak, 3), w(PropKind::Bush, 3), w(PropKind::FlowerClump, 3), w(PropKind::GrassTuft, 2), w(PropKind::Rock, 1)];
pub(crate) const AUTUMN_PROPS: &[PropWeight] =
    &[w(PropKind::AutumnOak, 6), w(PropKind::Bush, 3), w(PropKind::Rock, 1), w(PropKind::FlowerClump, 1)];
pub(crate) const TAIGA_PROPS: &[PropWeight] =
    &[w(PropKind::Pine, 6), w(PropKind::Bush, 2), w(PropKind::Rock, 2), w(PropKind::DeadTree, 1)];
pub(crate) const ALPINE_PROPS: &[PropWeight] =
    &[w(PropKind::SnowPine, 4), w(PropKind::Rock, 4), w(PropKind::DeadTree, 1)];
pub(crate) const MARSH_PROPS: &[PropWeight] =
    &[w(PropKind::DeadTree, 3), w(PropKind::Reeds, 5), w(PropKind::Glowcap, 3), w(PropKind::Bush, 2)];
pub(crate) const SAVANNA_PROPS: &[PropWeight] =
    &[w(PropKind::Acacia, 4), w(PropKind::GrassTuft, 4), w(PropKind::Bush, 2), w(PropKind::Rock, 1)];
pub(crate) const DESERT_PROPS: &[PropWeight] =
    &[w(PropKind::Cactus, 5), w(PropKind::Rock, 4), w(PropKind::DeadTree, 1), w(PropKind::GrassTuft, 1)];
pub(crate) const RAINFOREST_PROPS: &[PropWeight] =
    &[w(PropKind::JungleTree, 4), w(PropKind::Bush, 3), w(PropKind::Reeds, 2), w(PropKind::FlowerClump, 2), w(PropKind::Glowcap, 1)];
pub(crate) const HIGHLAND_PROPS: &[PropWeight] =
    &[w(PropKind::Rock, 5), w(PropKind::Pine, 2), w(PropKind::GrassTuft, 2), w(PropKind::Bush, 1)];

fn pick_weighted(props: &[PropWeight], roll: u32) -> PropKind {
    let total: u32 = props.iter().map(|p| p.weight).sum();
    let mut r = roll % total.max(1);
    for p in props {
        if r < p.weight {
            return p.kind;
        }
        r -= p.weight;
    }
    props.last().map(|p| p.kind).unwrap_or(PropKind::Rock)
}

/// The single fallback cell used when a lookup leaves the generated context.
pub(crate) const FALLBACK_CELL: crate::Cell = crate::Cell {
    kind: CellKind::Ground,
    biome: crate::Biome::EmeraldMeadow,
    level: 0,
    low_level: 0,
    band_top_y: 0,
    band_depth: 0,
    row: 0,
};

impl TerrainEngine {
    /// Scatter props for one chunk from the chunk's padded cell context.
    pub(crate) fn place_props(&self, ctx: &ChunkContext, cx: i32, cy: i32) -> Vec<PropSpawn> {
        let seed = self.seeds().props;
        let x0 = cx * CHUNK_CELLS;
        let y0 = cy * CHUNK_CELLS;
        let blocks = CHUNK_CELLS / PROP_BLOCK_CELLS;
        let mut out = Vec::new();
        for by in 0..blocks {
            for bx in 0..blocks {
                let block_x = cx * blocks + bx;
                let block_y = cy * blocks + by;
                let h = hash2(seed, block_x, block_y);
                let cell_x0 = x0 + bx * PROP_BLOCK_CELLS;
                let cell_y0 = y0 + by * PROP_BLOCK_CELLS;
                // Jittered sub-cell inside the block (4×4 cells).
                let sx = ((h >> 2) & 3) as i32;
                let sy = ((h >> 4) & 3) as i32;
                let cell_x = cell_x0 + sx;
                let cell_y = cell_y0 + sy;
                let cell = match ctx.cell_at(cell_x, cell_y) {
                    Some(c) => *c,
                    None => continue,
                };
                if cell.kind != CellKind::Ground {
                    continue;
                }
                let def: &BiomeDef = biome_def(cell.biome);
                let roll = (h >> 40) as f32 * (1.0 / 16_777_216.0);
                if roll >= def.prop_density {
                    continue;
                }
                // Second hash: kind, variant and the base offset inside the cell.
                let h2 = hash3(seed ^ 0x0A11_C0DE, block_x, block_y, 1);
                // Keep the base 4..=12 px inside the cell: never on a cell edge.
                let off_x = 4 + (h2 % 9) as i32;
                let off_y = 4 + ((h2 >> 8) % 9) as i32;
                let kind = pick_weighted(def.props, (h2 >> 16) as u32);
                let variant = (((h2 >> 40) & 0xFF) as u8) % kind.variant_count();
                out.push(PropSpawn {
                    kind,
                    x_px: cell_x * CELL_PX + off_x,
                    y_px: cell_y * CELL_PX + off_y,
                    variant,
                });
            }
        }
        out
    }
}
