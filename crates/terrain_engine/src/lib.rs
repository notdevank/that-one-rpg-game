//! `terrain_engine` — a dependency-free, deterministic procedural terrain engine for a
//! 3/4 top-down pixel-art RPG.
//!
//! # What it does
//!
//! * **Seeded chunks, infinite world.** Every field, cell, painted pixel and prop is a
//!   pure function of `(seed, world coordinate)`. There is no global RNG, no chunk
//!   load order dependence and no world-origin special case; negative coordinates work.
//! * **Terrain**: terraced levels `0..=3` (16 px per tier). A cell is either [`CellKind::Ground`]
//!   (its own level), a south-facing [`CellKind::Face`] (a 16 px tall slice of cliff wall
//!   that consumes the low ground cell), or a [`CellKind::Ramp`] (a whole cliff band turned
//!   into climbable stairs). Cliff/ledge structure is derived from a smoothed raw level
//!   field, so chunk seams agree automatically. Only Ground cells can own a cliff band
//!   (bands never overlap), so a maximal Face run is always exactly one band of depth
//!   `1..=3` ([`MAX_FACE_RUN`]).
//! * **Climate-driven biomes**: temperature × moisture × elevation select one of nine
//!   biomes (see [`Biome`]). High elevation is a rock/snow overlay. Palettes, cliffs,
//!   ramps, ground detail and props are data in [`BiomeDef`].
//! * **Traversal query**: [`TerrainEngine::try_step`] decides Walk / Drop / Blocked for a
//!   feet point, covering same-level walking, ramps, drop-down ledges and cliffs.
//! * **Art**: [`TerrainEngine::paint_chunk`] paints a 256×256 RGBA chunk texture (ground
//!   clusters, biome-border stipple, edge rims and shadows, cliff faces, stair ramps).
//! * **Props**: [`TerrainEngine::generate_chunk`] emits jittered-grid decorative props.
//!
//! The crate is `std`-only. The Bevy adapter lives in the root package (`src/terrain`).
//!
//! # Coordinates
//!
//! World coordinates are in **pixels with x right and y DOWN**. Cells are 16×16 px.
//! Cell `(cx, cy)` covers `x ∈ [cx·16, (cx+1)·16)` and `y ∈ [cy·16, (cy+1)·16)`.
//! High ground is *north* (smaller y); the camera-facing cliffs are the *south* faces.

pub mod biome;
mod cells;
mod fields;
pub mod hash;
pub mod noise;
mod pack;
pub mod paint;
pub mod props;
pub mod sand;

pub use biome::{
    Biome, BiomeDef, CliffPalette, CliffSkin, DetailStyle, PropPalette, RampPalette, RampStyle, Rgb,
    biome_def,
};
pub use cells::{CellGrid, ReachMap, ReachStats, cell_surface_z, ground_z_at_px, try_step};
pub use fields::{BIOME_SAMPLE_REACH_MIN, MAX_BIOME_SCAN_CHUNKS, SPAWN_REACH_MIN};
pub use props::{PropKind, PropSpawn};
pub use sand::{
    AMBIENT_GRAIN_TARGET, DuneBase, DuneField, FOOTPRINT_MAX, FOOTPRINT_TTL, Footprint, FootprintStamp,
    GRAIN_CAP, GRAIN_COLORS, SAND_STEP, SandGrain, SandParticles, SandRegion, SandSim, dune_tone,
    dune_tone_compacted, render_sand_overlay, sand_palette, sand_region,
};

use hash::SplitMix64;

/// Side of a cell in pixels.
pub const CELL_PX: i32 = 16;
/// Side of a cell in pixels as a float (traversal math).
pub const CELL_PX_F: f32 = 16.0;
/// Cells along one chunk side.
pub const CHUNK_CELLS: i32 = 16;
/// Pixels along one chunk side.
pub const CHUNK_PX: i32 = 256;
/// Highest walkable terrace level.
pub const MAX_LEVEL: u8 = 3;
/// Pixels of height per terrace level.
pub const TIER_PX: f32 = 16.0;
/// Height difference (px) the feet can step up without a ramp.
pub const STEP_TOLERANCE_PX: f32 = 4.0;
/// Ramp placement period along a cliff row, in cells.
pub const RAMP_PERIOD: i32 = 9;
/// Width in cells of the ramp candidate window inside each period.
pub const RAMP_WIDTH: i32 = 2;
/// Cells of raw/cell context generated around a chunk for classification and painting.
/// Four cells: a face run is exactly one band of at most [`MAX_FACE_RUN`] cells, so the
/// band containing a chunk cell (and its top ground row) can start up to 3 cells outside
/// the chunk; one extra cell is margin for the padded raw-level lookahead.
pub const CHUNK_FEATURE_PAD: i32 = 4;
/// Longest possible maximal face run in one column. A cliff band spans
/// `d = H - B` cells with `d <= MAX_LEVEL`, and only *ground* cells may own a band (a
/// face cell never starts another band), so every maximal Face run is exactly one band
/// of `1..=3` cells. [`FACE_LOOKBACK`] plus this cap is enforced by the band scan in
/// `cells.rs` and checked by the contract tests over large column sweeps.
pub const MAX_FACE_RUN: u8 = 3;
/// Number of cells above the queried cell at which the north→south band scan starts.
/// The scan state is a single "next ground row" pointer; the band rule (band tops must
/// be Ground) leaves the classification depth-independent after at most this many rows
/// for generated terrain (pinned by the lookback-convergence unit test in `cells.rs`).
pub const FACE_LOOKBACK: i32 = 16;
/// Cells of extra context around a [`CellGrid`] core.
pub const CELL_GRID_PAD: i32 = 4;

/// A point in world pixels (x right, y DOWN).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Px {
    pub x: f32,
    pub y: f32,
}

impl Px {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Result of a traversal query ([`TerrainEngine::try_step`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepOutcome {
    /// The target point is reachable at the same height (within the step tolerance).
    Walk,
    /// The target is a valid lower place; move there and play a short fall to `landing_px`.
    Drop { landing_px: Px },
    /// Higher than the step tolerance, or a cliff face approached from below.
    Blocked,
}

/// Visual/structural kind of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellKind {
    /// Walkable ground at [`Cell::level`].
    Ground,
    /// Walkable stairs covering a whole south-facing cliff band; z interpolates with y.
    Ramp,
    /// Non-walkable rock face covering a whole south-facing cliff band; drop-only from above.
    Face,
}

/// Everything the engine knows about one world cell.
///
/// For `Face` cells, `level` is the **high** side of the owning cliff band, `low_level`
/// the band's first low level `B = raw(top + 1)`, `band_top_y` the world cell row of the
/// **Ground** cell that owns the band, `band_depth = H - B` how many cells the band
/// spans, and `row = cy - band_top_y` the 1-based row inside the band. A face cell never
/// belongs to two bands and bands never overlap, so a maximal Face run is one band.
///
/// For `Ramp` cells the same fields describe the stairs: `band_top_y` is the ground row
/// at the top, `band_depth` the number of cells (1..=3), `level` the top ground level,
/// `low_level` the level of the ground cell south of the stairs, and
/// `row = cy - band_top_y`. The south ground can differ from a face band's low boundary
/// when a lower deeper zone lies just below the band (a short shelf); ramps are only
/// placed when the south ground is lower and no steeper than one tier per cell.
///
/// For `Ground` cells `band_depth == 0`, `row == 0`, `band_top_y == cy` and
/// `low_level == level`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub kind: CellKind,
    /// For faces and ramps this is the biome of the owning high cell (the cliff's material).
    pub biome: Biome,
    pub level: u8,
    pub low_level: u8,
    pub band_top_y: i32,
    pub band_depth: u8,
    pub row: u8,
}

impl Cell {
    /// Ground and ramp cells can be stood on; faces cannot.
    #[inline]
    pub const fn is_walkable(&self) -> bool {
        matches!(self.kind, CellKind::Ground | CellKind::Ramp)
    }

    #[inline]
    pub const fn is_ground(&self) -> bool {
        matches!(self.kind, CellKind::Ground)
    }
}

/// Continuous climate sample at a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climate {
    pub temperature: f32,
    pub moisture: f32,
    pub elevation: f32,
}

/// Generated (but not yet painted) contents of a chunk.
#[derive(Clone, Debug)]
pub struct ChunkData {
    pub cx: i32,
    pub cy: i32,
    /// `CHUNK_CELLS * CHUNK_CELLS` cells in row-major order (`cells[ly * 16 + lx]`).
    pub cells: Vec<Cell>,
    pub props: Vec<PropSpawn>,
}

impl ChunkData {
    /// Cell at chunk-local cell coordinates (`0..16`).
    #[inline]
    pub fn cell(&self, lx: i32, ly: i32) -> Cell {
        self.cells[(ly * CHUNK_CELLS + lx) as usize]
    }

    /// World cell coordinates of the chunk's top-left cell.
    #[inline]
    pub fn origin_cell(&self) -> (i32, i32) {
        (self.cx * CHUNK_CELLS, self.cy * CHUNK_CELLS)
    }
}

/// A fully generated chunk: cells, props and the painted 256×256 RGBA texture.
#[derive(Clone, Debug)]
pub struct BuiltChunk {
    pub data: ChunkData,
    /// `CHUNK_PX * CHUNK_PX * 4` RGBA bytes, row-major, fully opaque.
    pub pixels: Vec<u8>,
}

/// A biome sample found by [`TerrainEngine::find_biome_sample`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeSample {
    pub chunk_x: i32,
    pub chunk_y: i32,
    /// A walkable ground cell centre inside that chunk, to teleport a player to.
    pub pos_px: Px,
    /// Ramps / faces / deepest cliff band found inside the sampled chunk.
    pub ramps: u32,
    pub faces: u32,
    pub max_depth: u8,
    /// Cells of the chunk whose biome is the requested one (0..=256). The sample search
    /// prefers chunks where this is high, so a sheet cell or teleport target really
    /// looks like the biome.
    pub biome_cells: u32,
    /// Walkable cells reachable from `pos_px` with real traversal (directed, drops
    /// one-way) inside a 32×32-cell window around the sample chunk. Samples used for
    /// teleports always have a large component here (never a cliff pit).
    pub reachable_cells: u32,
}

/// Something that can answer "what is the cell at world cell coordinates (cx, cy)?".
///
/// Implemented by [`TerrainEngine`] (always exact, uncached), [`CellGrid`] (fast cached
/// rectangle for sweeps/tests) and [`ChunkData`] (inside its own 16×16 cells only).
pub trait CellSource {
    fn cell_at(&self, cx: i32, cy: i32) -> Cell;
}

/// Independent per-field seeds, derived once from the world seed with SplitMix64.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seeds {
    pub elevation: u64,
    pub elevation_macro: u64,
    pub warp_x: u64,
    pub warp_y: u64,
    pub temperature: u64,
    pub temperature_detail: u64,
    pub moisture: u64,
    pub moisture_detail: u64,
    pub cluster_big: u64,
    pub cluster_mid: u64,
    pub fringe: u64,
    pub strata: u64,
    pub lip: u64,
    pub ramp_grain: u64,
    pub ramp: u64,
    pub props: u64,
    pub details: u64,
    pub spawn: u64,
    pub paint: u64,
    pub elevation_detail: u64,
    pub escarpment: u64,
}

/// The procedural terrain engine for one world seed.
///
/// Cloning gives an identical generator. All query methods take `&self`; nothing is
/// mutated after construction and no interior caches exist, so one engine can be shared.
#[derive(Clone, Debug)]
pub struct TerrainEngine {
    seed: u64,
    seeds: Seeds,
}

impl TerrainEngine {
    /// Build the generator for `seed`. Any `u64` is valid, including 0.
    pub fn new(seed: u64) -> Self {
        let mut rng = SplitMix64::new(seed ^ 0x7E11_7A1E_5EED_0001);
        let seeds = Seeds {
            elevation: rng.next_u64(),
            elevation_macro: rng.next_u64(),
            warp_x: rng.next_u64(),
            warp_y: rng.next_u64(),
            temperature: rng.next_u64(),
            temperature_detail: rng.next_u64(),
            moisture: rng.next_u64(),
            moisture_detail: rng.next_u64(),
            cluster_big: rng.next_u64(),
            cluster_mid: rng.next_u64(),
            fringe: rng.next_u64(),
            strata: rng.next_u64(),
            lip: rng.next_u64(),
            ramp_grain: rng.next_u64(),
            ramp: rng.next_u64(),
            props: rng.next_u64(),
            details: rng.next_u64(),
            spawn: rng.next_u64(),
            paint: rng.next_u64(),
            elevation_detail: rng.next_u64(),
            escarpment: rng.next_u64(),
        };
        Self { seed, seeds }
    }

    #[inline]
    pub fn seed(&self) -> u64 {
        self.seed
    }

    #[inline]
    pub(crate) fn seeds(&self) -> &Seeds {
        &self.seeds
    }
}

/// Floor-divide a world pixel coordinate to a cell coordinate (works for negatives).
#[inline]
pub fn cell_x(px: f32) -> i32 {
    (px / CELL_PX_F).floor() as i32
}

/// Floor-divide a world pixel coordinate to a cell coordinate (works for negatives).
#[inline]
pub fn cell_y(py: f32) -> i32 {
    (py / CELL_PX_F).floor() as i32
}

/// Cell of a world pixel point.
#[inline]
pub fn cell_of_px(px: f32, py: f32) -> (i32, i32) {
    (cell_x(px), cell_y(py))
}
