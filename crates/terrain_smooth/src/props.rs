//! Deterministic decorative prop scatter in world space — **layered priority dominance**.
//!
//! Props are no longer placed on one uniform 24 px grid. Every ecological layer has its
//! own deterministic world-anchored candidate lattice (with an independent hash salt and
//! jitter), and layers are evaluated in strict descending priority order so that the big,
//! slow-changing structure (giant trees → tall → medium → small → saplings → rocks →
//! bushes → flowers/glowcaps/reeds → G1 grass) always dominates the small, busy layers:
//!
//! * **1a–2b trees** — four class lattices (`S = 160 / 96 / 72 / 48` px) with per-class
//!   slope limits. Every tree gets a real class-sized footprint (`W`/`H` jittered inside
//!   the V6 hero-atlas bounds) and is rejected unless its **9-sample root disc** is dry,
//!   off trails, off cliff transitions, gentle and flat (height range ≤ 3.5 px). Medium,
//!   tall and giant crowns additionally keep clear of path margins, ramp cores and
//!   waterfall lips, and every tree clears a `C_cliff` ring so roots/crowns never jut
//!   over a sheer drop.
//! * **3 saplings** (`S = 36` px) — a base rate plus a Thomas-process parent ring kernel
//!   around accepted living trees, so young trees cluster at the canopy fringe (the
//!   "seed shadow") instead of being sprinkled uniformly.
//! * **4 rocks** — ridge outcrops/tors aligned to contour-parallel strata stripes, rare
//!   giant arches, fall-sorted talus fans at cliff toes (coarse boulders at the toe →
//!   medium/small rocks mid-apron → fine pebbles at the outer edge), isolated glacial
//!   erratics in cold highlands, dry-bank cobbles and pebbles-only beaches.
//! * **5 bushes** — grove-edge and biome-ecotone boosts.
//! * **6 understory** — wildflowers that drift in ~180 px patches with species chosen by
//!   coarse 96 px cells, glowcaps in high-shade/moist contexts near deadwood or rocks,
//!   and sparse marsh-interior reeds only (narrow wet riverbanks stay the animated
//!   world-life layer's job).
//! * **7 G1 grass** — the existing 32 px walk-through grass dressing layer, kept intact
//!   and lightly thinned under dense canopy and around trunks.
//!
//! **Determinism.** Every candidate is a pure positional hash (`hash2`/`hash3`) of its
//! lattice cell; there is no sequential PRNG and no iteration-order dependence. Accepted
//! discs are stored in a deterministic vector (layers in priority order, cells sorted by
//! `(cx, cy)`) with a lookup bucket grid for neighbour tests. A tile evaluates blocking
//! candidates in the query rect expanded by up to [`HALO_PX`] so trees/rocks from
//! neighbouring tiles take part (each layer uses only the tight reach its own separation
//! rules require; low groundcover layers are evaluated inside the emit rect alone), then
//! emits only accepted props whose projected row `screen_y = y − z` rounds into this
//! tile's row and whose `x` lies in this tile's column — every prop belongs to exactly
//! one tile. Halo points outside the prebuilt node grid fall back to
//! [`SmoothTerrain::sample_at`] and exact climate queries.

use crate::biome::{Biome, PropKind, biome_def, biome_weights_coupled};
use crate::field::{
    ClimateGrid, LATTICE, MAX_Z, NodeGrid, Sample, SmoothTerrain, TIER_COUNT, TILE_PX, TrailIndex,
    height_of, in_transition, is_beach, slope_mag_of, tier_width,
};
use crate::hash::{hash2, hash3};
use crate::noise::{fbm, smoothstep};

/// Legacy world-space prop scatter cell in px (kept as a public constant for API
/// compatibility with callers/UI code; the layered scatter no longer uses a single grid).
pub const PROP_CELL: i32 = 24;
/// G1 grass-only dressing cell in px. The G1 layer keeps its own grid and density table.
pub const GRASS_CELL: i32 = 32;
/// Seed salt for the G1 grass dressing layer (ASCII `GRASS7`).
const GRASS_SALT: u64 = 0x4752_4153_5331_0007;
/// Extra G1 grass tufts per [`GRASS_CELL`] cell, indexed by [`Biome::index`] (Meadow,
/// Autumn, Taiga, Alpine, Marsh, Savanna, Desert, Rainforest, Highland).
const GRASS_DENSITY: [f32; 9] = [0.17, 0.09, 0.09, 0.035, 0.11, 0.14, 0.04, 0.15, 0.07];
/// Maximum local slope for the generic small-prop surface (px/px).
pub const PROP_MAX_SLOPE: f32 = 0.55;
/// Deterministic query halo (px) around a tile: every layer evaluates candidates in
/// `(x0 − HALO, y0 − HALO, x1 + HALO, y1 + HALO)` so higher-priority discs from
/// neighbouring tiles participate in dominance tests. The largest separation rule
/// (two giant crowns) is ≈ 150 px, comfortably inside this halo.
pub const HALO_PX: f32 = 192.0;

/// Per-layer dominance reaches: the farthest distance at which a candidate of this layer
/// can still block (or otherwise change) a lower-or-equal-priority prop emitted inside
/// the tile — the outgoing side of the separation rules. Each layer only evaluates
/// candidate cells inside its own reach of the emit rect (a strict subset of the
/// [`HALO_PX`] query rect). Higher layers use their own reaches when they are the
/// blockers, so every emitted prop still sees all relevant dominators. Keeping the
/// reaches tight keeps the halo field working set inside the block sampler's cache.
const REACH_GIANT: f32 = 152.0;
/// Tall–tall canopy spacing (2 · 0.58 · 0.5 · 92.9 · 1.10 ≈ 118.5 px) plus margin.
const REACH_TALL: f32 = 120.0;
/// Medium–medium canopy spacing (~92.8 px) and medium-vs-arch rock clearance (~88 px).
const REACH_MEDIUM: f32 = 94.0;
/// Small–small spacing (~65 px); small-vs-arch rock clearance (r_root + 58 + 2 ≈ 70 px).
const REACH_SMALL: f32 = 72.0;
/// Sapling–sapling spacing (~36 px); sapling-vs-arch rock clearance (`r_root + 58 + 2`).
const REACH_SAPLING: f32 = 72.0;
/// Arch–arch clearance (`(58 + 58) · 0.92 ≈ 106.7 px`).
const REACH_ARCH: f32 = 108.0;
/// Outcrop/small-rock candidate vs emitted arch (`(36 + 58) · 0.92 ≈ 86.5 px`).
const REACH_OUTCROP: f32 = 88.0;
const REACH_ERRATIC: f32 = 96.0;
const REACH_TALUS: f32 = 88.0;
/// Bank/beach pebble/small candidates vs an emitted arch (`(18 + 58) · 0.92 ≈ 70 px`).
const REACH_BANK: f32 = 72.0;
const REACH_BEACH: f32 = 68.0;

/// A world-space rect.
#[derive(Clone, Copy, Debug)]
struct Rect {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
}

impl Rect {
    #[inline]
    fn expanded(self, r: f32) -> Rect {
        Rect {
            x0: self.x0 - r,
            x1: self.x1 + r,
            y0: self.y0 - r,
            y1: self.y1 + r,
        }
    }

    #[inline]
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

/// Half-widths (px) of the base contact footprint of the 20 `PropKind::Rock` scatter
/// variants. Mirrors the rock atlas' `ROCK_SCATTER_SLOTS` mix (pebbles, small rocks,
/// boulders, outcrops, spires, giants) so placement tests the whole contact area of a
/// rock against the terrain instead of only its centre anchor.
const ROCK_VARIANT_HALF_WIDTH: [f32; 20] = [
    15.0, 11.0, 22.0, 17.0, 12.0, 25.0, 36.0, 17.0, 12.0, 23.0, 17.0, 12.0, 36.0, 25.0, 18.0, 12.0,
    25.0, 24.0, 58.0, 27.0,
];
/// Scatter variants whose atlas class is `pebble`: the only rocks allowed on beaches.
const ROCK_PEBBLE_VARIANTS: [u8; 5] = [1, 4, 8, 11, 15];
/// Atlas `small` rock scatter slots (non-pebble, non-boulder).
const ROCK_SMALL_VARIANTS: [u8; 5] = [0, 3, 7, 10, 14];
/// Beach rocks stay this airy relative to the biome's normal prop chance.
const BEACH_ROCK_CHANCE: f32 = 0.25;
/// Largest possible grove multiplier for tree layers (`0.42 + 1.30 · 1`).
const GROVE_MOD_MAX: f32 = 1.72;
/// Largest possible bush boost multiplier (`(1 + 0.85 · 1) · (1 + 0.85 · 1)`), reached
/// only where grove-edge and ecotone terms both peak.
const BUSH_BOOST_MAX: f32 = 1.85 * 1.85;

/// True when rock scatter `variant` is one of the five pebble slots.
#[inline]
pub fn rock_variant_is_pebble(variant: u8) -> bool {
    ROCK_PEBBLE_VARIANTS.contains(&(variant % 20))
}

/// Half-width (px) of the visible base contact footprint of rock scatter `variant`.
#[inline]
pub fn rock_variant_half_width(variant: u8) -> f32 {
    ROCK_VARIANT_HALF_WIDTH[(variant % 20) as usize]
}

/// Hard keep-out radius (px) around a trail centreline: the worn path and a small
/// margin stay completely free of solid props.
const TRAIL_KEEPOUT: f32 = 13.0;
/// Within this bilinear trail distance the exact curve distance is confirmed as well;
/// farther out the bilinear field is guaranteed clear of [`TRAIL_KEEPOUT`].
const TRAIL_EXACT_BAND: f32 = 24.0;
/// Narrow tier-transition band `(lo, hi)` rejected as cliff face / shoulder.
const TRANSITION_LO: f32 = 0.01;
const TRANSITION_HI: f32 = 0.99;
/// A tier transition narrower than this (px) is a real cliff (not a soft-slope hill or a
/// ramp corridor).
const CLIFF_MAX_W: f32 = 8.0;
/// Clamp for the seed salt of the grove / clearing mask (ASCII `GROVES`).
const GROVE_SALT: u64 = 0x4752_4F56_4553_0001;
/// Height range (px) allowed across a tree's whole root disc.
const ROOT_HEIGHT_RANGE: f32 = 3.5;
/// Crown overhang tolerance (px) for tree cliff-lip probes: a probe that sits this much
/// below the trunk base means the crown hangs over a real drop.
const CLIFF_DROP_LIMIT: f32 = 10.0;
/// Probe radius of the waterfall-lip check as a fraction of the canopy ellipse.
const WATERFALL_PROBE_FRAC: f32 = 0.5;

/// Jitter (fraction of the lattice cell) for the tree/rock/bush lattices.
const TREE_JITTER: f32 = 0.30;
/// Jitter (fraction of the lattice cell) for the fine flower/grass lattices.
const SMALL_JITTER: f32 = 0.45;

// Independent salts per layer (the seed word is XORed with these before hashing).
const SALT_GIANT: u64 = 0x4749_414E_5400_0001;
const SALT_TALL: u64 = 0x5441_4C4C_0000_0002;
const SALT_MEDIUM: u64 = 0x4D45_4449_554D_0003;
const SALT_SMALL: u64 = 0x534D_414C_4C00_0004;
const SALT_SAPLING: u64 = 0x5341_504C_494E_0005;
const SALT_OUTCROP: u64 = 0x4F55_5443_524F_0006;
const SALT_ARCH: u64 = 0x4152_4348_0000_0007;
const SALT_TALUS: u64 = 0x5441_4C55_5300_0008;
const SALT_ERRATIC: u64 = 0x4552_5241_5449_0009;
const SALT_BANK: u64 = 0x4241_4E4B_0000_000A;
const SALT_BEACH: u64 = 0x4245_4143_4800_000B;
const SALT_BUSH: u64 = 0x4255_5348_0000_000C;
const SALT_FLOWER: u64 = 0x464C_4F57_4552_000D;
const SALT_GLOWCAP: u64 = 0x474C_4F57_4341_000E;
const SALT_REEDS: u64 = 0x5245_4544_5300_000F;
const SALT_FLOWER_DRIFT: u64 = 0x464C_4F57_4452_0010;
const SALT_FLOWER_CELL: u64 = 0x464C_4F57_4345_0011;
const SALT_TREE_SIZE: u64 = 0x5452_4545_5349_0012;
const SALT_FAN: u64 = 0x5441_4C55_5346_0013;

// Layer rates (per candidate cell).
const FLOWER_P0: f32 = 0.22;
const GLOWCAP_P0: f32 = 0.16;
const REEDS_P0: f32 = 0.06;
const BUSH_P0: f32 = 0.24;
const OUTCROP_P0: f32 = 0.22;
const OUTCROP_CELL: f32 = 128.0;
const ARCH_P0: f32 = 0.04;
const ARCH_CELL: f32 = 160.0;
const ERRATIC_P0: f32 = 0.05;
const ERRATIC_CELL: f32 = 320.0;
const ERRATIC_SLOPE_MAX: f32 = 0.30;
const TALUS_P0: f32 = 0.50;
const TALUS_CELL: f32 = 16.0;
const BANK_P0: f32 = 0.35;
const BANK_CELL: f32 = 20.0;
const BUSH_CELL: f32 = 28.0;
const SMALL_FLORA_CELL: f32 = 20.0;

/// One prop emitted for a screen-space tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropSpawn {
    pub kind: PropKind,
    pub biome: Biome,
    /// World x of the sprite's bottom-centre base line.
    pub x: f32,
    /// World y (DOWN) of the prop's base point.
    pub y: f32,
    /// Projected base row: `y − z(x, y)`.
    pub screen_y: f32,
    pub variant: u8,
}

/// Biome-ecotone tree species (living + weathered dead snags).
const TREE_KINDS: [PropKind; 7] = [
    PropKind::Oak,
    PropKind::AutumnOak,
    PropKind::Pine,
    PropKind::SnowPine,
    PropKind::Acacia,
    PropKind::JungleTree,
    PropKind::DeadTree,
];
/// Living tree species (saplings never come from dead parents).
const LIVING_TREE_KINDS: [PropKind; 6] = [
    PropKind::Oak,
    PropKind::AutumnOak,
    PropKind::Pine,
    PropKind::SnowPine,
    PropKind::Acacia,
    PropKind::JungleTree,
];
/// Krummholz species allowed in the sparse band between tree line and snow line.
const KRUMHOLZ_KINDS: [PropKind; 2] = [PropKind::SnowPine, PropKind::DeadTree];
/// Only weathered dead trees survive above the snow line.
const DEAD_WOOD_KINDS: [PropKind; 1] = [PropKind::DeadTree];

/// Dominance reach (px) of one tree class: the farthest distance at which a candidate of
/// this class can still dominate a first-lower tree or rock.
fn tree_reach(class: TreeClass) -> f32 {
    match class {
        TreeClass::Giant => REACH_GIANT,
        TreeClass::Tall => REACH_TALL,
        TreeClass::Medium => REACH_MEDIUM,
        TreeClass::Small => REACH_SMALL,
        TreeClass::Sapling => REACH_SAPLING,
    }
}

/// Tree size classes matching the V6 hero atlas (sapling ≈ 72 px, small ≈ 110 px,
/// medium ≈ 142 px, tall ≈ 172 px, giant ≈ 204 px tall).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeClass {
    Sapling,
    Small,
    Medium,
    Tall,
    Giant,
}

impl TreeClass {
    /// Candidate lattice cell size (px) for this class's layer.
    const fn cell(self) -> f32 {
        match self {
            TreeClass::Giant => 160.0,
            TreeClass::Tall => 96.0,
            TreeClass::Medium => 72.0,
            TreeClass::Small => 48.0,
            TreeClass::Sapling => 36.0,
        }
    }

    /// Presence probability per candidate cell.
    const fn p0(self) -> f32 {
        match self {
            TreeClass::Giant => 0.28,
            TreeClass::Tall => 0.34,
            TreeClass::Medium => 0.34,
            TreeClass::Small => 0.30,
            TreeClass::Sapling => 0.06,
        }
    }

    /// Maximum local slope (px/px) sampled across the root disc.
    const fn slope_max(self) -> f32 {
        match self {
            TreeClass::Giant => 0.30,
            TreeClass::Tall => 0.38,
            TreeClass::Medium => 0.45,
            TreeClass::Small => 0.52,
            TreeClass::Sapling => 0.55,
        }
    }

    /// Canopy overlap factor `f` (tree-to-tree soft separation is `f · Rc · k_grove`).
    const fn canopy_f(self) -> f32 {
        match self {
            TreeClass::Sapling => 0.42,
            TreeClass::Small => 0.50,
            TreeClass::Medium => 0.55,
            TreeClass::Tall => 0.58,
            TreeClass::Giant => 0.62,
        }
    }

    /// Cliff-lip clearance coefficient `c` for `C_cliff = r_root + 3 + c · Rc`.
    const fn cliff_c(self) -> f32 {
        match self {
            TreeClass::Giant => 0.55,
            TreeClass::Tall => 0.50,
            TreeClass::Medium => 0.35,
            TreeClass::Small => 0.20,
            TreeClass::Sapling => 0.05,
        }
    }

    /// Nominal (width, height) of the V6 hero sprite at this class.
    const fn base_dims(self) -> (f32, f32) {
        match self {
            TreeClass::Sapling => (72.0, 71.0),
            TreeClass::Small => (110.0, 110.0),
            TreeClass::Medium => (142.0, 142.0),
            TreeClass::Tall => (172.0, 172.0),
            TreeClass::Giant => (204.0, 204.0),
        }
    }

    const fn salt(self) -> u64 {
        match self {
            TreeClass::Giant => SALT_GIANT,
            TreeClass::Tall => SALT_TALL,
            TreeClass::Medium => SALT_MEDIUM,
            TreeClass::Small => SALT_SMALL,
            TreeClass::Sapling => SALT_SAPLING,
        }
    }

    const fn tag(self) -> i32 {
        match self {
            TreeClass::Sapling => 0,
            TreeClass::Small => 1,
            TreeClass::Medium => 2,
            TreeClass::Tall => 3,
            TreeClass::Giant => 4,
        }
    }

    /// Real footprint derived from a class-sized sprite.
    fn dims(self, jw: f32, jh: f32, grove: f32) -> TreeDims {
        let (w0, h0) = self.base_dims();
        let w = w0 * jw;
        let h = h0 * jh;
        let r_trunk = (0.035 * w + 2.0).clamp(3.0, 12.0);
        let r_root = (0.10 * w + 4.0).clamp(8.0, 32.0);
        let rc = 0.5 * w;
        let k_grove = 1.10 - 0.25 * grove;
        let r_tree = self.canopy_f() * rc * k_grove;
        TreeDims {
            h,
            r_trunk,
            r_root,
            rc,
            r_tree,
        }
    }
}

/// Derived tree footprint / canopy metrics (px).
#[derive(Clone, Copy, Debug)]
struct TreeDims {
    h: f32,
    r_trunk: f32,
    r_root: f32,
    rc: f32,
    r_tree: f32,
}

/// One accepted (or gate-passing) prop disc stored for dominance testing/emission.
#[derive(Clone, Copy, Debug)]
struct Placed {
    kind: PropKind,
    variant: u8,
    biome: Biome,
    x: f32,
    y: f32,
    screen_y: f32,
    class: Option<TreeClass>,
    r_trunk: f32,
    r_root: f32,
    r_tree: f32,
    rc: f32,
    /// Rock contact half-width (0 for non-rocks).
    half_w: f32,
}

impl Placed {
    fn tree(
        kind: PropKind,
        variant: u8,
        biome: Biome,
        x: f32,
        y: f32,
        z: f32,
        class: TreeClass,
        dims: &TreeDims,
    ) -> Self {
        Placed {
            kind,
            variant,
            biome,
            x,
            y,
            screen_y: y - z,
            class: Some(class),
            r_trunk: dims.r_trunk,
            r_root: dims.r_root,
            r_tree: dims.r_tree,
            rc: dims.rc,
            half_w: 0.0,
        }
    }

    fn plant(kind: PropKind, variant: u8, biome: Biome, x: f32, y: f32, z: f32) -> Self {
        Placed {
            kind,
            variant,
            biome,
            x,
            y,
            screen_y: y - z,
            class: None,
            r_trunk: 0.0,
            r_root: 0.0,
            r_tree: 0.0,
            rc: 0.0,
            half_w: 0.0,
        }
    }
}

/// One gate-passing tree root disc (blocks overlapping roots even if the tree itself was
/// dominated by another tree's canopy — this keeps "no overlapping root discs" a purely
/// local, tile-order-independent invariant).
#[derive(Clone, Copy, Debug)]
struct RootDisc {
    x: f32,
    y: f32,
    r_root: f32,
}

/// Uniform lookup grid over accepted discs. Only ever queried by key; insertion order is
/// the deterministic priority/lattice order.
const BUCKET_PX: f32 = 80.0;

struct BucketGrid {
    bx0: i32,
    by0: i32,
    nx: i32,
    ny: i32,
    cells: Vec<Vec<u32>>,
}

impl BucketGrid {
    fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let bx0 = (x0 / BUCKET_PX).floor() as i32 - 1;
        let by0 = (y0 / BUCKET_PX).floor() as i32 - 1;
        let bx1 = (x1 / BUCKET_PX).ceil() as i32 + 1;
        let by1 = (y1 / BUCKET_PX).ceil() as i32 + 1;
        let nx = (bx1 - bx0 + 1).max(1);
        let ny = (by1 - by0 + 1).max(1);
        BucketGrid {
            bx0,
            by0,
            nx,
            ny,
            cells: vec![Vec::new(); (nx * ny) as usize],
        }
    }

    #[inline]
    fn cell_of(&self, x: f32, y: f32) -> (i32, i32) {
        (
            (x / BUCKET_PX).floor() as i32,
            (y / BUCKET_PX).floor() as i32,
        )
    }

    #[inline]
    fn reach(&self, reach: f32) -> i32 {
        ((reach / BUCKET_PX).ceil() as i32).clamp(0, 2)
    }

    #[inline]
    fn insert(&mut self, x: f32, y: f32, idx: u32) {
        let (bx, by) = self.cell_of(x, y);
        let (lx, ly) = (bx - self.bx0, by - self.by0);
        if lx >= 0 && ly >= 0 && lx < self.nx && ly < self.ny {
            self.cells[(ly * self.nx + lx) as usize].push(idx);
        }
    }

    #[inline]
    fn get(&self, bx: i32, by: i32) -> Option<&[u32]> {
        let (lx, ly) = (bx - self.bx0, by - self.by0);
        if lx < 0 || ly < 0 || lx >= self.nx || ly >= self.ny {
            return None;
        }
        Some(&self.cells[(ly * self.nx + lx) as usize])
    }
}

/// Field sampler that uses the caller's prebuilt node grid inside the tile's canonical
/// rect and falls back to exact terrain queries for halo points outside it.
struct Sampler<'a> {
    terrain: &'a SmoothTerrain,
    nodes: &'a NodeGrid,
    nx0: f32,
    nx1: f32,
    ny0: f32,
    ny1: f32,
}

impl Sampler<'_> {
    #[inline]
    fn sample(&self, x: f32, y: f32) -> Sample {
        if x >= self.nx0 && x < self.nx1 && y >= self.ny0 && y < self.ny1 {
            self.nodes.sample_xy(x, y)
        } else {
            self.terrain.sample_at(x, y)
        }
    }
}

/// Output of one tile's layered scatter. `props` is what the public API returns;
/// `emitted` carries the internal class/footprint metrics for tests/diagnostics, and
/// `accepted` is every disc accepted inside the query rect (including halo blockers).
#[allow(dead_code)]
struct ScatterOutput {
    props: Vec<PropSpawn>,
    emitted: Vec<Placed>,
    accepted: Vec<Placed>,
}

/// The layered scatter worker for one screen-space tile.
struct Scatter<'a> {
    terrain: &'a SmoothTerrain,
    sampler: Sampler<'a>,
    /// Exact trail distance field over the whole query rect (so halo candidates use the
    /// same exact curve distances as candidates inside the tile).
    tracks: TrailIndex,
    placed: Vec<Placed>,
    buckets: BucketGrid,
    /// All gate-passing tree root discs (accepted or dominated), used for the hard
    /// root-disc separation invariant.
    roots: Vec<RootDisc>,
    root_buckets: BucketGrid,
    /// Emit rect: this tile's column × the y range that can project into its row.
    emit: Rect,
    ty: i32,
}

impl<'a> Scatter<'a> {
    fn new(
        terrain: &'a SmoothTerrain,
        tx: i32,
        ty: i32,
        nodes: &'a NodeGrid,
        _climate: &ClimateGrid,
        _trails: &TrailIndex,
    ) -> Self {
        let x0 = (tx * TILE_PX) as f32;
        let x1 = x0 + TILE_PX as f32;
        let y0 = (ty * TILE_PX) as f32;
        let y_max = y0 + TILE_PX as f32 + MAX_Z;
        // A prop in this row has `y = screen_y + z ≤ y0 + TILE + max z`. Sampling the
        // canonical node grid's height on its own 4 px lattice gives a tight local
        // relief maximum (plus a small margin) instead of assuming the full `MAX_Z`,
        // shrinking the evaluate rect — and the halo block-sampler working set — by
        // hundreds of pixels on lowland tiles while keeping the emitted set exact.
        let mut z_max = 0.0f32;
        let mut yy = y0;
        while yy <= y_max {
            let mut xx = x0;
            while xx <= x1 {
                let z = nodes.height_at(xx, yy);
                if z > z_max {
                    z_max = z;
                }
                xx += LATTICE as f32;
            }
            yy += LATTICE as f32;
        }
        let y1 = (y0 + TILE_PX as f32 + z_max + 8.0).min(y0 + TILE_PX as f32 + MAX_Z + 2.0);
        let emit = Rect { x0, x1, y0, y1 };
        let query = emit.expanded(HALO_PX);
        // `tile_grids` builds its NodeGrid over `x0..x1 × (y0 − 2)..(y0 + TILE + MAX_Z + 4)`.
        // Support every emitted candidate and its local probes from that grid; anything
        // outside (the halo) falls back to exact per-point terrain sampling.
        let sampler = Sampler {
            terrain,
            nodes,
            nx0: x0,
            nx1: x1,
            ny0: y0 - 2.0,
            ny1: y0 + TILE_PX as f32 + MAX_Z + 4.0,
        };
        let tracks = TrailIndex::build(terrain, query.x0, query.y0, query.x1, query.y1);
        Scatter {
            terrain,
            sampler,
            tracks,
            placed: Vec::new(),
            buckets: BucketGrid::new(query.x0, query.y0, query.x1, query.y1),
            roots: Vec::new(),
            root_buckets: BucketGrid::new(query.x0, query.y0, query.x1, query.y1),
            emit,
            ty,
        }
    }

    fn run(&mut self) {
        // 1–3: trees, evaluated large → small; saplings use the accepted live canopies.
        for class in [
            TreeClass::Giant,
            TreeClass::Tall,
            TreeClass::Medium,
            TreeClass::Small,
            TreeClass::Sapling,
        ] {
            self.run_tree_layer(class);
        }
        // 4: rocks, large → small.
        self.run_arch_layer();
        self.run_outcrop_layer();
        self.run_erratic_layer();
        self.run_talus_layer();
        self.run_bank_layer();
        self.run_beach_layer();
        // 5–6: understory.
        self.run_bush_layer();
        self.run_flower_layer();
        self.run_glowcap_layer();
        self.run_reeds_layer();
        // 7: G1 grass dressing layer.
        self.run_grass_layer();
    }

    fn finish(self) -> ScatterOutput {
        let ty = self.ty;
        let mut emitted: Vec<Placed> = self
            .placed
            .iter()
            .copied()
            .filter(|p| {
                p.x >= self.emit.x0
                    && p.x < self.emit.x1
                    && (p.screen_y.round() as i32).div_euclid(TILE_PX) == ty
            })
            .collect();
        emitted.sort_by(|a, b| {
            a.screen_y
                .total_cmp(&b.screen_y)
                .then(a.x.total_cmp(&b.x))
                .then((a.kind as u8).cmp(&(b.kind as u8)))
                .then(a.variant.cmp(&b.variant))
        });
        let props = emitted
            .iter()
            .map(|p| PropSpawn {
                kind: p.kind,
                biome: p.biome,
                x: p.x,
                y: p.y,
                screen_y: p.screen_y,
                variant: p.variant,
            })
            .collect();
        ScatterOutput {
            props,
            emitted,
            accepted: self.placed,
        }
    }

    /// Emit rect expanded by a layer's dominance reach.
    #[inline]
    fn reach_rect(&self, reach: f32) -> Rect {
        self.emit.expanded(reach)
    }

    /// Lattice cell range that can contain a jittered candidate inside `rect`.
    fn cell_bounds(rect: &Rect, cell: f32, jitter: f32) -> (i32, i32, i32, i32) {
        let cx0 = ((rect.x0 / cell) - 0.5 - jitter).floor() as i32 - 1;
        let cx1 = ((rect.x1 / cell) - 0.5 + jitter).ceil() as i32 + 1;
        let cy0 = ((rect.y0 / cell) - 0.5 - jitter).floor() as i32 - 1;
        let cy1 = ((rect.y1 / cell) - 0.5 + jitter).ceil() as i32 + 1;
        (cx0, cx1, cy0, cy1)
    }

    fn place(&mut self, p: Placed) -> u32 {
        let idx = self.placed.len() as u32;
        self.buckets.insert(p.x, p.y, idx);
        self.placed.push(p);
        idx
    }

    fn push_root(&mut self, x: f32, y: f32, r_root: f32) {
        let idx = self.roots.len() as u32;
        self.root_buckets.insert(x, y, idx);
        self.roots.push(RootDisc { x, y, r_root });
    }

    fn any_near_placed(
        &self,
        x: f32,
        y: f32,
        reach: f32,
        mut f: impl FnMut(&Placed) -> bool,
    ) -> bool {
        let (bx, by) = self.buckets.cell_of(x, y);
        let r = self.buckets.reach(reach);
        for dy in -r..=r {
            for dx in -r..=r {
                if let Some(cell) = self.buckets.get(bx + dx, by + dy) {
                    for &idx in cell {
                        if f(&self.placed[idx as usize]) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn any_near_root(
        &self,
        x: f32,
        y: f32,
        reach: f32,
        mut f: impl FnMut(&RootDisc) -> bool,
    ) -> bool {
        let (bx, by) = self.root_buckets.cell_of(x, y);
        let r = self.root_buckets.reach(reach);
        for dy in -r..=r {
            for dx in -r..=r {
                if let Some(cell) = self.root_buckets.get(bx + dx, by + dy) {
                    for &idx in cell {
                        if f(&self.roots[idx as usize]) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// True when the bilinear trail field (plus its Lipschitz-error guard band) puts the
    /// exact curve distance below `need`.
    fn trail_blocked(&self, s: &Sample, x: f32, y: f32, need: f32) -> bool {
        if s.trail < need {
            return true;
        }
        let guard = if need <= TRAIL_KEEPOUT {
            TRAIL_EXACT_BAND
        } else {
            // Bilinear sampling of a 4 px lattice of a 1-Lipschitz distance field errs by
            // at most 4·√2 ≈ 5.7 px; a 6 px guard guarantees the true distance clears.
            need + 6.0
        };
        s.trail < guard && self.tracks.dist(x, y) < need
    }

    /// Generic centre check for soft low groundcover / shallow-rooted flora.
    fn soft_site_ok(&self, x: f32, y: f32) -> Option<(Sample, f32)> {
        let s = self.sampler.sample(x, y);
        if s.coast > -0.045 || s.river < 1.32 {
            return None;
        }
        if in_transition(&s, TRANSITION_LO, TRANSITION_HI) {
            return None;
        }
        if slope_mag_of(&s) > PROP_MAX_SLOPE {
            return None;
        }
        if self.trail_blocked(&s, x, y, TRAIL_KEEPOUT) {
            return None;
        }
        Some((s, height_of(&s)))
    }

    /// Center + climate + canopy-shade height limits for understory flora.
    fn plant_site(&self, x: f32, y: f32) -> Option<PlantSite> {
        let (s, z) = self.soft_site_ok(x, y)?;
        let (t, m) = self.terrain.climate_point(x, y);
        let weights = biome_weights_coupled(t, m, s.elev, 0.35, s.water_table);
        let cold = weights[Biome::SnowyAlpine.index()]
            + weights[Biome::BorealTaiga.index()]
            + weights[Biome::HighlandRock.index()];
        let sun = (0.5 + 0.9 * s.hshade).clamp(0.0, 1.0);
        let s_line = (0.84 + 0.08 * (sun - 0.5) - 0.05 * cold).clamp(0.80, 0.90);
        Some(PlantSite {
            s,
            z,
            weights,
            sun,
            moisture: m,
            s_line,
        })
    }

    /// Sum of canopy occlusion at `(x, y)` from accepted trees (`0` open → `1` deep
    /// shaded grove interior).
    fn shade_at(&self, x: f32, y: f32) -> f32 {
        let mut sum = 0.0f32;
        self.any_near_placed(x, y, 80.0, |p| {
            if p.class.is_none() {
                return false;
            }
            let r = p.r_tree;
            if r <= 0.0 {
                return false;
            }
            let dx = p.x - x;
            let dy = p.y - y;
            let d = (dx * dx + dy * dy).sqrt();
            let t = (d - 0.30 * r) / (0.70 * r);
            sum += 1.0 - smoothstep(t);
            false
        });
        sum.clamp(0.0, 1.0)
    }

    fn tree_root_conflict(&self, x: f32, y: f32, r_root: f32) -> bool {
        self.any_near_root(x, y, 64.0, |o| {
            let need = o.r_root + r_root + 4.0;
            let dx = o.x - x;
            let dy = o.y - y;
            dx * dx + dy * dy < need * need
        })
    }

    fn tree_canopy_conflict(&self, x: f32, y: f32, dims: &TreeDims) -> bool {
        self.any_near_placed(x, y, 160.0, |p| {
            if p.class.is_none() {
                return false;
            }
            let need = (p.r_root + dims.r_root + 4.0).max(p.r_tree + dims.r_tree);
            let dx = p.x - x;
            let dy = p.y - y;
            dx * dx + dy * dy < need * need
        })
    }

    fn tree_bush_conflict(&self, x: f32, y: f32) -> bool {
        self.any_near_placed(x, y, 40.0, |p| {
            if p.class.is_none() {
                return false;
            }
            let need = p.r_root + 8.0;
            let dx = p.x - x;
            let dy = p.y - y;
            dx * dx + dy * dy < need * need
        })
    }

    fn tree_trunk_conflict(&self, x: f32, y: f32) -> bool {
        self.any_near_placed(x, y, 16.0, |p| {
            if p.class.is_none() {
                return false;
            }
            let need = p.r_trunk + 2.0;
            let dx = p.x - x;
            let dy = p.y - y;
            dx * dx + dy * dy < need * need
        })
    }

    fn cactus_conflict(&self, x: f32, y: f32) -> bool {
        self.any_near_placed(x, y, 16.0, |p| {
            if p.kind != PropKind::Cactus {
                return false;
            }
            let dx = p.x - x;
            let dy = p.y - y;
            dx * dx + dy * dy < 12.0 * 12.0
        })
    }

    /// Tree–rock dominance rule (also used when the tree is the new candidate? trees
    /// are higher priority than rocks, so only rocks query this).
    fn rock_conflict(&self, x: f32, y: f32, half_w: f32) -> bool {
        self.any_near_placed(x, y, 120.0, |p| {
            let dx = p.x - x;
            let dy = p.y - y;
            let d2 = dx * dx + dy * dy;
            if p.kind == PropKind::Rock {
                let need = (p.half_w + half_w) * 0.92;
                return d2 < need * need;
            }
            if let Some(c) = p.class {
                let mut need = p.r_root + half_w + 2.0;
                if half_w >= 25.0 && matches!(c, TreeClass::Tall | TreeClass::Giant) {
                    need = need.max(0.65 * p.r_tree + half_w);
                }
                return d2 < need * need;
            }
            false
        })
    }

    /// True when an accepted rock or weathered dead tree stands within `radius` px.
    fn near_deadwood_or_rock(&self, x: f32, y: f32, radius: f32) -> bool {
        self.any_near_placed(x, y, radius, |p| {
            if p.kind == PropKind::Rock {
                return true;
            }
            p.kind == PropKind::DeadTree && p.class.is_some()
        })
    }

    /// Thomas-process sapling kernel around accepted living trees (ring peak at
    /// `mu = r_root + 0.45 · (Rc − r_root)`, `sigma = clamp(0.15 · Rc, 8, 22)`), clamped
    /// to `0..=1`; also reports the highest-contributing parent species.
    fn sapling_kernel(&self, x: f32, y: f32, parent: &mut Option<PropKind>) -> f32 {
        let mut sum = 0.0f32;
        let mut best = 0.0f32;
        *parent = None;
        self.any_near_placed(x, y, 160.0, |p| {
            let Some(class) = p.class else {
                return false;
            };
            if class == TreeClass::Sapling || p.kind == PropKind::DeadTree {
                return false;
            }
            let mu = p.r_root + 0.45 * (p.rc - p.r_root);
            let sigma = (0.15 * p.rc).clamp(8.0, 22.0);
            let dx = p.x - x;
            let dy = p.y - y;
            let d = (dx * dx + dy * dy).sqrt();
            let g = (-0.5 * ((d - mu) / sigma).powi(2)).exp();
            sum += g;
            if g > best {
                best = g;
                *parent = Some(p.kind);
            }
            false
        });
        sum.clamp(0.0, 1.0)
    }

    fn root_point_ok(&self, s: &Sample, x: f32, y: f32, slope_max: f32) -> bool {
        // Open water, river margin and damp shoreline.
        if s.coast > -0.045 || s.river < 1.32 {
            return false;
        }
        // Cliff transitions (narrow tier face / shoulder); soft-slope hills are allowed.
        if in_transition(s, TRANSITION_LO, TRANSITION_HI) && tier_width(s) <= CLIFF_MAX_W {
            return false;
        }
        // Trail keep-out (bilinear field, exact curve distance inside the guard band).
        if self.trail_blocked(s, x, y, TRAIL_KEEPOUT) {
            return false;
        }
        // Class slope limit.
        if slope_mag_of(s) > slope_max {
            return false;
        }
        true
    }

    /// Full root-disc + cliff-lip + canopy clearance test for a tree candidate.
    fn tree_site_ok(
        &self,
        center: &Sample,
        x: f32,
        y: f32,
        class: TreeClass,
        dims: &TreeDims,
    ) -> bool {
        let slope_max = class.slope_max();
        if !self.root_point_ok(center, x, y, slope_max) {
            return false;
        }
        // 9-sample root disc: centre + 8 points at r_root + 1.5.
        let mut zmin = height_of(center);
        let mut zmax = zmin;
        let r_ring = dims.r_root + 1.5;
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let px = x + r_ring * a.cos();
            let py = y + r_ring * a.sin();
            let s = self.sampler.sample(px, py);
            if !self.root_point_ok(&s, px, py, slope_max) {
                return false;
            }
            let z = height_of(&s);
            zmin = zmin.min(z);
            zmax = zmax.max(z);
            if zmax - zmin > ROOT_HEIGHT_RANGE {
                return false;
            }
        }
        // Extra cliff-lip clearance ring: no narrow cliff transition under the crown and
        // no drop below the trunk base (a giant crown/root must never jut over a cliff).
        let c_radius = dims.r_root + 3.0 + class.cliff_c() * dims.rc;
        let zc = height_of(center);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let px = x + c_radius * a.cos();
            let py = y + c_radius * a.sin();
            let s = self.sampler.sample(px, py);
            if in_transition(&s, TRANSITION_LO, TRANSITION_HI) && tier_width(&s) <= CLIFF_MAX_W {
                return false;
            }
            if zc - height_of(&s) > CLIFF_DROP_LIMIT {
                return false;
            }
        }
        // Canopy-ellipse clearance for medium and larger trees: trails, ramp cores and
        // waterfall lips.
        if matches!(
            class,
            TreeClass::Medium | TreeClass::Tall | TreeClass::Giant
        ) {
            let need = 13.0 + dims.r_root + 0.25 * dims.rc;
            if center.trail < need {
                return false;
            }
            if center.trail < need + 6.0 && self.tracks.dist(x, y) < need {
                return false;
            }
            if center.ramp > 0.35 {
                return false;
            }
            let r_probe = WATERFALL_PROBE_FRAC * (dims.rc + 0.25 * dims.h);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let px = x + r_probe * a.cos();
                let py = y + r_probe * a.sin();
                let s = self.sampler.sample(px, py);
                if s.river < 1.25 && tier_width(&s) <= CLIFF_MAX_W {
                    let w = tier_width(&s);
                    let near_contour = (0..TIER_COUNT).any(|k| s.d[k].abs() - 0.5 * w <= 6.0);
                    if near_contour {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn run_tree_layer(&mut self, class: TreeClass) {
        let cell = class.cell();
        let rect = self.reach_rect(tree_reach(class));
        // Conservative pre-roll bound derived from the live biome prop tables: no cell
        // can host a tree with probability above this, so most cells are skipped before
        // any sampling.
        let p_max = (class.p0()
            + if class == TreeClass::Sapling {
                0.32
            } else {
                0.0
            })
            * max_kind_share(&TREE_KINDS)
            * GROVE_MOD_MAX;
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, cell, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                self.eval_tree_cell(class, cx, cy, &rect, p_max);
            }
        }
    }

    fn eval_tree_cell(&mut self, class: TreeClass, cx: i32, cy: i32, rect: &Rect, p_max: f32) {
        let cell = class.cell();
        let p0 = class.p0();
        let seed = self.terrain.seeds.props ^ class.salt();
        let h = hash2(seed, cx, cy);
        let roll = h01(h, 32);
        // Conservative pre-roll: only cells that could possibly host any tree are sampled.
        if roll >= p_max {
            return;
        }
        let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * cell;
        let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * cell;
        if !rect.contains(x, y) {
            return;
        }
        // Cheap centre rejections first.
        let center = self.sampler.sample(x, y);
        if center.coast > -0.045 || center.river < 1.32 {
            return;
        }
        let slope_c = slope_mag_of(&center);
        if slope_c > class.slope_max() {
            return;
        }
        if self.trail_blocked(&center, x, y, TRAIL_KEEPOUT) {
            return;
        }
        let elev = center.elev;
        let (t, m) = self.terrain.climate_point(x, y);
        let weights = biome_weights_coupled(t, m, elev, 0.35, center.water_table);
        let cold = weights[Biome::SnowyAlpine.index()]
            + weights[Biome::BorealTaiga.index()]
            + weights[Biome::HighlandRock.index()];
        let sun = (0.5 + 0.9 * center.hshade).clamp(0.0, 1.0);
        let t_line = (0.72 + 0.10 * (sun - 0.5) + 0.06 * (m - 0.5) - 0.05 * cold).clamp(0.62, 0.80);
        let s_line = (0.84 + 0.08 * (sun - 0.5) - 0.05 * cold).clamp(0.80, 0.90);
        let krummholz = elev > t_line - 0.02;
        let snowed = elev > s_line;

        let layer_mod: f32;
        let allow: &[PropKind];
        if krummholz {
            // Above the tree line only sparse weathered dead trees / small snow pines.
            if class != TreeClass::Small {
                return;
            }
            if snowed {
                layer_mod = 0.15;
                allow = &DEAD_WOOD_KINDS;
            } else {
                layer_mod = 0.30;
                allow = &KRUMHOLZ_KINDS;
            }
        } else {
            layer_mod = match class {
                TreeClass::Giant => {
                    // Aggressive treeline fade (`v_treeline²`) and a lowland-alluvium /
                    // gentle-ground preference; giant trees anchor rich bottomlands.
                    let v = smoothstep((t_line - 0.06 - elev) / 0.10);
                    let lowland = 1.0 - smoothstep((elev - 0.30) / 0.28);
                    let alluv = 0.65 + 0.35 * smoothstep((center.sediment - 0.20) / 0.35);
                    let gentle = 1.0 - 0.45 * smoothstep((slope_c - 0.10) / 0.20);
                    v * v * (0.25 + 0.75 * lowland) * alluv * gentle
                }
                TreeClass::Tall => {
                    let v = smoothstep((t_line - 0.02 - elev) / 0.10);
                    let lowland = 1.0 - smoothstep((elev - 0.40) / 0.30);
                    v * (0.55 + 0.45 * lowland)
                }
                TreeClass::Medium => smoothstep((t_line + 0.02 - elev) / 0.10),
                TreeClass::Small => smoothstep((t_line + 0.08 - elev) / 0.10),
                TreeClass::Sapling => smoothstep((t_line - 0.04 - elev) / 0.10),
            };
            allow = match class {
                TreeClass::Sapling => &LIVING_TREE_KINDS,
                _ => &TREE_KINDS,
            };
        }
        if layer_mod <= 0.0 {
            return;
        }

        let grove = grove_mask(self.terrain.seeds.props, x, y, &center);
        let grove_mod = 0.42 + 1.30 * grove;
        let tree_mix = KindMix::from_kinds(&weights, allow);
        if tree_mix.total <= 0.0 {
            return;
        }

        let mut parent_kind: Option<PropKind> = None;
        let p_layer = if class == TreeClass::Sapling {
            let kernel = self.sapling_kernel(x, y, &mut parent_kind);
            p0 + 0.32 * kernel
        } else {
            p0
        };
        let p = p_layer * tree_mix.total * grove_mod * layer_mod;
        debug_assert!(
            p <= p_max + 1e-5,
            "tree pre-roll bound exceeded: {p} > {p_max}"
        );
        if roll >= p {
            return;
        }

        let hb = hash3(seed, cx, cy, 1);
        let su = h01(hb, 0);
        let mut picked = None;
        if class == TreeClass::Sapling && parent_kind.is_some() && su < 0.65 {
            let pk = parent_kind.unwrap();
            if tree_mix.w[pk as usize] > 0.0 {
                picked = Some(pk);
            }
        }
        let Some(kind) = picked.or_else(|| tree_mix.pick(su)) else {
            return;
        };
        let biome = best_biome_for(&weights, kind);
        let variant = (((hb >> 16) & 0xFF) as u8) % kind.variant_count().max(1);
        // Deterministic per-candidate size jitter inside the class's atlas bounds.
        let hs = hash3(
            self.terrain.seeds.props ^ SALT_TREE_SIZE,
            cx,
            cy,
            class.tag(),
        );
        let jw = 0.92 + 0.16 * h01(hs, 0);
        let jh = 0.92 + 0.16 * h01(hs, 16);
        let dims = class.dims(jw, jh, grove);

        if !self.tree_site_ok(&center, x, y, class, &dims) {
            return;
        }
        // Gate-passing root discs take part in the hard root-separation invariant even
        // when this tree loses its canopy-dominance test below.
        let root_hit = self.tree_root_conflict(x, y, dims.r_root);
        self.push_root(x, y, dims.r_root);
        if root_hit {
            return;
        }
        if self.tree_canopy_conflict(x, y, &dims) {
            return;
        }
        let z = height_of(&center);
        let placed = Placed::tree(kind, variant, biome, x, y, z, class, &dims);
        self.place(placed);
    }

    fn dominant_biome_at(&self, x: f32, y: f32, elev: f32, water_table: f32) -> Biome {
        let (t, m) = self.terrain.climate_point(x, y);
        dominant_biome(&biome_weights_coupled(t, m, elev, 0.35, water_table))
    }

    fn place_rock(&mut self, x: f32, y: f32, variant: u8, biome: Biome, z: f32) {
        let placed = Placed {
            kind: PropKind::Rock,
            variant,
            biome,
            x,
            y,
            screen_y: y - z,
            class: None,
            r_trunk: 0.0,
            r_root: 0.0,
            r_tree: 0.0,
            rc: 0.0,
            half_w: rock_variant_half_width(variant),
        };
        self.place(placed);
    }

    /// Strict rock footprint test used by every rock layer except dry-bank cobbles.
    /// Checks the full horizontal contact span on dry, gentle, off-trail, non-transition
    /// ground; non-pebble classes must stay completely off the beach band and river
    /// margins (pebbles may line the upper beach).
    fn rock_footprint_ok(&self, x: f32, y: f32, variant: u8) -> bool {
        let half = rock_variant_half_width(variant);
        let pebble = rock_variant_is_pebble(variant);
        for frac in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
            let sx = x + half * frac;
            let s = self.sampler.sample(sx, y);
            if s.coast > -0.045 || s.river < 1.32 {
                return false;
            }
            if !pebble && s.coast > -0.078 {
                return false;
            }
            if self.trail_blocked(&s, sx, y, TRAIL_KEEPOUT) {
                return false;
            }
            if slope_mag_of(&s) > PROP_MAX_SLOPE || in_transition(&s, TRANSITION_LO, TRANSITION_HI)
            {
                return false;
            }
        }
        true
    }

    /// Dry river-bank footprint: pebbles/cobbles may hug the waterline, but never stand
    /// in open water, on the damp shore, the beach, the trail, a cliff or a steep bank.
    /// Larger classes keep the river-margin invariant the tests pin (`river >= 1.32`).
    fn bank_footprint_ok(&self, x: f32, y: f32, variant: u8) -> bool {
        let half = rock_variant_half_width(variant);
        let pebble = rock_variant_is_pebble(variant);
        for frac in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
            let sx = x + half * frac;
            let s = self.sampler.sample(sx, y);
            if s.coast > -0.045 {
                return false;
            }
            if pebble {
                if s.river < 0.99 {
                    return false;
                }
            } else if s.coast > -0.078 || s.river < 1.32 {
                return false;
            }
            if self.trail_blocked(&s, sx, y, TRAIL_KEEPOUT) {
                return false;
            }
            if slope_mag_of(&s) > PROP_MAX_SLOPE || in_transition(&s, TRANSITION_LO, TRANSITION_HI)
            {
                return false;
            }
        }
        true
    }

    fn run_arch_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.reach_rect(REACH_ARCH);
        let salt = SALT_ARCH;
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, ARCH_CELL, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= ARCH_P0 {
                    continue;
                }
                let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * ARCH_CELL;
                let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * ARCH_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let s = self.sampler.sample(x, y);
                // Arch (variant 18) never stands past talus grade 0.35, and only on
                // ground that the full footprint check accepts (rare world landmark).
                if let Some(g) = fan_grade(seed, &s, x, y) {
                    if g > 0.35 {
                        continue;
                    }
                }
                let variant = 18u8;
                if !self.rock_footprint_ok(x, y, variant) {
                    continue;
                }
                if self.rock_conflict(x, y, rock_variant_half_width(variant)) {
                    continue;
                }
                let z = height_of(&s);
                let biome = self.dominant_biome_at(x, y, s.elev, s.water_table);
                self.place_rock(x, y, variant, biome, z);
            }
        }
    }

    fn run_outcrop_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.reach_rect(REACH_OUTCROP);
        let salt = SALT_OUTCROP;
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, OUTCROP_CELL, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= OUTCROP_P0 {
                    continue;
                }
                let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * OUTCROP_CELL;
                let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * OUTCROP_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let s = self.sampler.sample(x, y);
                // The talus layer owns the cliff-foot apron; outcrops stay on the plateau
                // and ridge strata.
                if let Some(g) = fan_grade(seed, &s, x, y) {
                    if g <= 1.0 {
                        continue;
                    }
                }
                // On ridges (`elev > 0.42`) outcrops align to contour-parallel strata
                // stripes; elsewhere the base rate applies.
                let ridge = smoothstep((s.elev - 0.42) / 0.10);
                let strata = contour_stripe(&s);
                let p = OUTCROP_P0 * (1.0 - ridge * (1.0 - strata));
                if roll >= p {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 2);
                let variant =
                    OUTCROP_VARIANTS[((hb >> 8) & 0xFF) as usize % OUTCROP_VARIANTS.len()];
                if !self.rock_footprint_ok(x, y, variant) {
                    continue;
                }
                if self.rock_conflict(x, y, rock_variant_half_width(variant)) {
                    continue;
                }
                let z = height_of(&s);
                let biome = self.dominant_biome_at(x, y, s.elev, s.water_table);
                self.place_rock(x, y, variant, biome, z);
            }
        }
    }

    fn run_erratic_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.reach_rect(REACH_ERRATIC);
        let salt = SALT_ERRATIC;
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, ERRATIC_CELL, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= ERRATIC_P0 {
                    continue;
                }
                let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * ERRATIC_CELL;
                let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * ERRATIC_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let Some((s, z)) = self.soft_site_ok(x, y) else {
                    continue;
                };
                if slope_mag_of(&s) > ERRATIC_SLOPE_MAX {
                    continue;
                }
                if let Some(g) = fan_grade(seed, &s, x, y) {
                    if g <= 1.0 {
                        continue;
                    }
                }
                let (t, m) = self.terrain.climate_point(x, y);
                let weights = biome_weights_coupled(t, m, s.elev, 0.35, s.water_table);
                let cold = weights[Biome::SnowyAlpine.index()]
                    + weights[Biome::BorealTaiga.index()]
                    + weights[Biome::HighlandRock.index()];
                if cold < 0.35 {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 2);
                let variant =
                    ERRATIC_VARIANTS[((hb >> 8) & 0xFF) as usize % ERRATIC_VARIANTS.len()];
                let hw = rock_variant_half_width(variant);
                if !self.rock_footprint_ok(x, y, variant) {
                    continue;
                }
                // Isolated boulders: keep clear of other rocks and trees by a wide margin.
                let crowded = self.any_near_placed(x, y, 160.0, |p| {
                    let dx = p.x - x;
                    let dy = p.y - y;
                    let d2 = dx * dx + dy * dy;
                    if p.kind == PropKind::Rock {
                        let need = (hw + p.half_w) * 1.6 + 8.0;
                        return d2 < need * need;
                    }
                    if p.class.is_some() {
                        let need = p.r_root + hw + 18.0;
                        return d2 < need * need;
                    }
                    false
                });
                if crowded || self.rock_conflict(x, y, hw) {
                    continue;
                }
                let biome = dominant_biome(&weights);
                self.place_rock(x, y, variant, biome, z);
            }
        }
    }

    fn run_talus_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.reach_rect(REACH_TALUS);
        let salt = SALT_TALUS;
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, TALUS_CELL, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= TALUS_P0 {
                    continue;
                }
                let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * TALUS_CELL;
                let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * TALUS_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let s = self.sampler.sample(x, y);
                let Some(toe) = cliff_toe(&s) else {
                    continue;
                };
                let fan = talus_fan(seed, x, y);
                let w_fan = 14.0 + 30.0 * fan;
                let grade = toe / w_fan;
                if grade > 1.0 {
                    continue;
                }
                // Fall-sorted fan: dense coarse debris at the toe, thinning to fine
                // pebbles at the outer apron edge.
                let p = TALUS_P0 * (1.0 - 0.55 * grade) * (0.55 + 0.45 * fan);
                if roll >= p {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 2);
                let pick = ((hb >> 8) & 0xFF) as usize;
                let variant = if grade < 0.30 {
                    TALUS_TOE_VARIANTS[pick % TALUS_TOE_VARIANTS.len()]
                } else if grade < 0.55 {
                    TALUS_MID_VARIANTS[pick % TALUS_MID_VARIANTS.len()]
                } else {
                    TALUS_OUTER_VARIANTS[pick % TALUS_OUTER_VARIANTS.len()]
                };
                if !self.rock_footprint_ok(x, y, variant) {
                    continue;
                }
                let hw = rock_variant_half_width(variant);
                if self.rock_conflict(x, y, hw) {
                    continue;
                }
                let z = height_of(&s);
                let biome = self.dominant_biome_at(x, y, s.elev, s.water_table);
                self.place_rock(x, y, variant, biome, z);
            }
        }
    }

    fn run_bank_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.reach_rect(REACH_BANK);
        let salt = SALT_BANK;
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, BANK_CELL, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= BANK_P0 {
                    continue;
                }
                let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * BANK_CELL;
                let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * BANK_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let s = self.sampler.sample(x, y);
                let bank = s.rdist - s.half_w;
                if !(0.0..=12.0).contains(&bank) {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 2);
                let pick = ((hb >> 8) & 0xFF) as usize;
                let variant = if pick % 100 < 65 {
                    ROCK_PEBBLE_VARIANTS[pick % ROCK_PEBBLE_VARIANTS.len()]
                } else {
                    ROCK_SMALL_VARIANTS[pick % ROCK_SMALL_VARIANTS.len()]
                };
                if !self.bank_footprint_ok(x, y, variant) {
                    continue;
                }
                let hw = rock_variant_half_width(variant);
                if self.rock_conflict(x, y, hw) {
                    continue;
                }
                let z = height_of(&s);
                let biome = self.dominant_biome_at(x, y, s.elev, s.water_table);
                self.place_rock(x, y, variant, biome, z);
            }
        }
    }

    fn run_beach_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.reach_rect(REACH_BEACH);
        let salt = SALT_BEACH;
        let p_max = Biome::ALL
            .iter()
            .map(|b| biome_def(*b).prop_chance)
            .fold(0.0f32, f32::max)
            * BEACH_ROCK_CHANCE;
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, BANK_CELL, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= p_max {
                    continue;
                }
                let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * BANK_CELL;
                let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * BANK_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let s = self.sampler.sample(x, y);
                if !is_beach(&s) {
                    continue;
                }
                // Airy beaches: the local biome-mixture prop chance scaled by
                // `BEACH_ROCK_CHANCE` (no grove / talus shaping, pebble slots only).
                let (t, m) = self.terrain.climate_point(x, y);
                let weights = biome_weights_coupled(t, m, s.elev, 0.35, s.water_table);
                let mut prop_chance = 0.0f32;
                for b in Biome::ALL {
                    prop_chance += weights[b.index()] * biome_def(b).prop_chance;
                }
                let p = prop_chance * BEACH_ROCK_CHANCE;
                debug_assert!(
                    p <= p_max + 1e-5,
                    "beach pre-roll bound exceeded: {p} > {p_max}"
                );
                if roll >= p {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 2);
                let variant =
                    ROCK_PEBBLE_VARIANTS[((hb >> 8) & 0xFF) as usize % ROCK_PEBBLE_VARIANTS.len()];
                if !self.rock_footprint_ok(x, y, variant) {
                    continue;
                }
                if self.rock_conflict(x, y, rock_variant_half_width(variant)) {
                    continue;
                }
                let z = height_of(&s);
                let biome = self.dominant_biome_at(x, y, s.elev, s.water_table);
                self.place_rock(x, y, variant, biome, z);
            }
        }
    }

    fn run_bush_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.emit;
        let salt = SALT_BUSH;
        let p_max = BUSH_P0
            * (max_kind_share(&[PropKind::Bush]) * BUSH_BOOST_MAX
                + max_kind_share(&[PropKind::Cactus]));
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, BUSH_CELL, TREE_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= p_max {
                    continue;
                }
                let x = (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * TREE_JITTER) * BUSH_CELL;
                let y = (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * TREE_JITTER) * BUSH_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let Some(site) = self.plant_site(x, y) else {
                    continue;
                };
                if site.s.elev > site.s_line {
                    continue;
                }
                // Grove-edge boost (`4g(1−g)`) plus a biome-ecotone boost (`4·w1·w2`).
                let grove = grove_mask(seed, x, y, &site.s);
                let grove_edge = 4.0 * grove * (1.0 - grove);
                let (w1, w2) = top_two(&site.weights);
                let ecotone = 4.0 * w1 * w2;
                let bush_boost = (1.0 + 0.85 * grove_edge) * (1.0 + 0.85 * ecotone);
                let bush_share = kind_share(&site.weights, PropKind::Bush);
                let cactus_share = kind_share(&site.weights, PropKind::Cactus);
                let mut mix = KindMix::zero();
                if bush_share > 0.0 {
                    let w = bush_share * bush_boost;
                    mix.w[PropKind::Bush as usize] = w;
                    mix.total += w;
                }
                if cactus_share > 0.0 {
                    mix.w[PropKind::Cactus as usize] = cactus_share;
                    mix.total += cactus_share;
                }
                if mix.total <= 0.0 {
                    continue;
                }
                let p = BUSH_P0 * mix.total;
                debug_assert!(
                    p <= p_max + 1e-5,
                    "bush pre-roll bound exceeded: {p} > {p_max}"
                );
                if roll >= p {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 1);
                let Some(kind) = mix.pick(h01(hb, 0)) else {
                    continue;
                };
                if self.tree_bush_conflict(x, y) {
                    continue;
                }
                let biome = best_biome_for(&site.weights, kind);
                let variant = (((hb >> 16) & 0xFF) as u8) % kind.variant_count().max(1);
                let placed = Placed::plant(kind, variant, biome, x, y, site.z);
                self.place(placed);
            }
        }
    }

    fn run_flower_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.emit;
        let salt = SALT_FLOWER;
        let p_max = FLOWER_P0 * max_kind_share(&[PropKind::FlowerClump]);
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, SMALL_FLORA_CELL, SMALL_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= p_max {
                    continue;
                }
                let x =
                    (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * SMALL_JITTER) * SMALL_FLORA_CELL;
                let y =
                    (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * SMALL_JITTER) * SMALL_FLORA_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let Some(site) = self.plant_site(x, y) else {
                    continue;
                };
                if site.s.elev > site.s_line {
                    continue;
                }
                let share = kind_share(&site.weights, PropKind::FlowerClump);
                if share <= 0.0 {
                    continue;
                }
                let shade = self.shade_at(x, y);
                let drift = flower_drift(seed, x, y);
                let drift_gate = smoothstep((drift - 0.32) / 0.40);
                let sun_factor = (0.30 + 0.70 * site.sun) * (1.0 - 0.90 * shade).max(0.06);
                let p = FLOWER_P0 * share * (0.08 + 0.92 * drift_gate) * sun_factor;
                debug_assert!(
                    p <= p_max + 1e-5,
                    "flower pre-roll bound exceeded: {p} > {p_max}"
                );
                if roll >= p {
                    continue;
                }
                if self.tree_trunk_conflict(x, y) || self.cactus_conflict(x, y) {
                    continue;
                }
                // Species/variant chosen by a coarse 96 px cell so wildflowers drift in
                // coherent single-variant patches instead of salt-and-pepper noise.
                let cell_h = hash2(
                    seed ^ SALT_FLOWER_CELL,
                    (x / 96.0).floor() as i32,
                    (y / 96.0).floor() as i32,
                );
                let variant =
                    (((cell_h >> 24) & 0xFF) as u8) % PropKind::FlowerClump.variant_count();
                let biome = best_biome_for(&site.weights, PropKind::FlowerClump);
                let placed = Placed::plant(PropKind::FlowerClump, variant, biome, x, y, site.z);
                self.place(placed);
            }
        }
    }

    fn run_glowcap_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.emit;
        let salt = SALT_GLOWCAP;
        let p_max = GLOWCAP_P0 * max_kind_share(&[PropKind::Glowcap]);
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, SMALL_FLORA_CELL, SMALL_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= p_max {
                    continue;
                }
                let x =
                    (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * SMALL_JITTER) * SMALL_FLORA_CELL;
                let y =
                    (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * SMALL_JITTER) * SMALL_FLORA_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let Some(site) = self.plant_site(x, y) else {
                    continue;
                };
                let share = kind_share(&site.weights, PropKind::Glowcap);
                if share <= 0.0 {
                    continue;
                }
                let shade = self.shade_at(x, y);
                let high_shade = smoothstep((shade - 0.30) / 0.45);
                let marsh_rain = site.weights[Biome::GloamfenMarsh.index()]
                    + site.weights[Biome::Rainforest.index()];
                let near = self.near_deadwood_or_rock(x, y, 32.0);
                let moist = (0.55 * smoothstep((site.moisture - 0.40) / 0.30) + 0.45 * marsh_rain)
                    .clamp(0.0, 1.0);
                let context = marsh_rain.max(if near { 0.85 } else { 0.0 });
                if high_shade <= 0.02 || moist <= 0.20 || context <= 0.10 {
                    continue;
                }
                let p = GLOWCAP_P0
                    * share
                    * (0.15 + 0.85 * high_shade)
                    * (0.25 + 0.75 * moist)
                    * (0.20 + 0.80 * context);
                debug_assert!(
                    p <= p_max + 1e-5,
                    "glowcap pre-roll bound exceeded: {p} > {p_max}"
                );
                if roll >= p {
                    continue;
                }
                if self.tree_trunk_conflict(x, y) || self.cactus_conflict(x, y) {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 1);
                let variant = (((hb >> 8) & 0xFF) as u8) % PropKind::Glowcap.variant_count();
                let biome = best_biome_for(&site.weights, PropKind::Glowcap);
                let placed = Placed::plant(PropKind::Glowcap, variant, biome, x, y, site.z);
                self.place(placed);
            }
        }
    }

    fn run_reeds_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let rect = self.emit;
        let salt = SALT_REEDS;
        let p_max = REEDS_P0 * max_kind_share(&[PropKind::Reeds]);
        let (cx0, cx1, cy0, cy1) = Self::cell_bounds(&rect, SMALL_FLORA_CELL, SMALL_JITTER);
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let h = hash2(seed ^ salt, cx, cy);
                let roll = h01(h, 32);
                if roll >= p_max {
                    continue;
                }
                let x =
                    (cx as f32 + 0.5 + (h01(h, 0) * 2.0 - 1.0) * SMALL_JITTER) * SMALL_FLORA_CELL;
                let y =
                    (cy as f32 + 0.5 + (h01(h, 16) * 2.0 - 1.0) * SMALL_JITTER) * SMALL_FLORA_CELL;
                if !rect.contains(x, y) {
                    continue;
                }
                let Some(site) = self.plant_site(x, y) else {
                    continue;
                };
                if site.s.elev > site.s_line {
                    continue;
                }
                let share = kind_share(&site.weights, PropKind::Reeds);
                if share <= 0.0 {
                    continue;
                }
                let marsh = site.weights[Biome::GloamfenMarsh.index()];
                if marsh < 0.35 {
                    continue;
                }
                // world_life places the animated reed beds right along waterlines; the
                // scatter layer only keeps sparse marsh-interior reeds away from narrow
                // wet riverbanks.
                if site.s.river < 1.60 {
                    continue;
                }
                let p = REEDS_P0 * share * (0.40 + 0.60 * marsh);
                debug_assert!(
                    p <= p_max + 1e-5,
                    "reeds pre-roll bound exceeded: {p} > {p_max}"
                );
                if roll >= p {
                    continue;
                }
                let hb = hash3(seed ^ salt, cx, cy, 1);
                let variant = (((hb >> 8) & 0xFF) as u8) % PropKind::Reeds.variant_count();
                let biome = best_biome_for(&site.weights, PropKind::Reeds);
                let placed = Placed::plant(PropKind::Reeds, variant, biome, x, y, site.z);
                self.place(placed);
            }
        }
    }

    fn run_grass_layer(&mut self) {
        let seed = self.terrain.seeds.props;
        let p_max = GRASS_DENSITY.iter().fold(0.0f32, |a, &b| a.max(b)) * 1.25 * 1.12;
        let emit = self.emit;
        let gx0 = (emit.x0 as i32).div_euclid(GRASS_CELL);
        let gx1 = ((emit.x1 as i32) - 1).div_euclid(GRASS_CELL);
        let gy0 = (emit.y0 as i32).div_euclid(GRASS_CELL);
        let gy1 = ((emit.y1 as i32) - 1).div_euclid(GRASS_CELL);
        let gspan = (GRASS_CELL - 8) as u64;
        for gx in gx0..=gx1 {
            for gy in gy0..=gy1 {
                let h = hash2(seed ^ GRASS_SALT, gx, gy);
                let roll = h01(h, 48);
                if roll >= p_max {
                    continue;
                }
                let x = (gx * GRASS_CELL + 4 + ((h >> 8) % gspan) as i32) as f32 + 0.5;
                let y = (gy * GRASS_CELL + 4 + ((h >> 20) % gspan) as i32) as f32 + 0.5;
                if x < emit.x0 || x >= emit.x1 {
                    continue;
                }
                let Some(site) = self.plant_site(x, y) else {
                    continue;
                };
                if site.s.elev > site.s_line {
                    continue;
                }
                let grove = grove_mask(seed, x, y, &site.s);
                let shade = self.shade_at(x, y);
                // G1 grass keeps its density table (blended over the biome mixture) and
                // its grove thinning; dense canopy mildly thins it further.
                let mut weighted_density = 0.0f32;
                for (i, w) in site.weights.iter().enumerate() {
                    weighted_density += w * GRASS_DENSITY[i];
                }
                let density = weighted_density
                    * (1.25 - 0.60 * grove)
                    * (1.12 - 0.50 * shade).clamp(0.45, 1.12);
                debug_assert!(
                    density <= p_max + 1e-5,
                    "grass pre-roll bound exceeded: {density} > {p_max}"
                );
                if roll >= density {
                    continue;
                }
                if self.tree_trunk_conflict(x, y) {
                    continue;
                }
                let pick = (hash3(seed ^ GRASS_SALT, gx, gy, 3) & 0xFF) as u8;
                // Far more low/mid tufts than tall ones; seed and clover are accents.
                let variant = match pick {
                    0..=65 => 0,    // short
                    66..=126 => 1,  // lush
                    127..=151 => 5, // wide
                    152..=181 => 3, // seed
                    182..=216 => 4, // clover
                    _ => 2,         // tall
                };
                let biome = dominant_biome(&site.weights);
                let placed = Placed::plant(PropKind::GrassTuft, variant, biome, x, y, site.z);
                self.place(placed);
            }
        }
    }
}

/// Center sample + climate-derived bounds for a small understory plant.
struct PlantSite {
    s: Sample,
    z: f32,
    weights: [f32; Biome::COUNT],
    sun: f32,
    moisture: f32,
    s_line: f32,
}

impl SmoothTerrain {
    /// Scatter props whose projected base row falls inside screen-space tile `(tx, ty)`.
    pub fn scatter_props_in_tile(
        &self,
        tx: i32,
        ty: i32,
        nodes: &NodeGrid,
        climate: &ClimateGrid,
        trails: &TrailIndex,
    ) -> Vec<PropSpawn> {
        self.scatter_tile_core(tx, ty, nodes, climate, trails).props
    }

    fn scatter_tile_core(
        &self,
        tx: i32,
        ty: i32,
        nodes: &NodeGrid,
        climate: &ClimateGrid,
        trails: &TrailIndex,
    ) -> ScatterOutput {
        let mut scatter = Scatter::new(self, tx, ty, nodes, climate, trails);
        scatter.run();
        scatter.finish()
    }

    /// Convenience scatter for tests/preview: builds the tile grids itself.
    pub fn props_in_tile(&self, tx: i32, ty: i32) -> Vec<PropSpawn> {
        let (nodes, climate, trails) = self.tile_grids(tx, ty);
        self.scatter_props_in_tile(tx, ty, &nodes, &climate, &trails)
    }
}

// ============================================================================
// Deterministic helpers: hashing, species mixes, ecology masks
// ============================================================================

/// Uniform `[0, 1)` from 16 bits of a hash word at `shift`.
#[inline]
fn h01(h: u64, shift: u32) -> f32 {
    (((h >> shift) & 0xFFFF) as f32) * (1.0 / 65_536.0)
}

/// Two largest biome weights `(w1, w2)`, `w1 >= w2`.
fn top_two(weights: &[f32; Biome::COUNT]) -> (f32, f32) {
    let (mut w1, mut w2) = (0.0f32, 0.0f32);
    for &w in weights {
        if w > w1 {
            w2 = w1;
            w1 = w;
        } else if w > w2 {
            w2 = w;
        }
    }
    (w1, w2)
}

/// Soft mixture probability of one species kind: `Σ_b weights[b] · share(kind | b)`.
fn kind_share(weights: &[f32; Biome::COUNT], kind: PropKind) -> f32 {
    let mut p = 0.0f32;
    for b in Biome::ALL {
        let def = biome_def(b);
        let mut total = 0u32;
        let mut own = 0u32;
        for q in def.props {
            total += q.weight;
            if q.kind == kind {
                own += q.weight;
            }
        }
        if total > 0 && own > 0 {
            p += weights[b.index()] * (own as f32 / total as f32);
        }
    }
    p
}

/// Largest possible total share of `kinds` in any single biome's prop table. Used only
/// as a conservative pre-roll bound before sampling a cell.
fn max_kind_share(kinds: &[PropKind]) -> f32 {
    let mut best = 0.0f32;
    for b in Biome::ALL {
        let def = biome_def(b);
        let mut total = 0u32;
        let mut own = 0u32;
        for q in def.props {
            total += q.weight;
            if kinds.contains(&q.kind) {
                own += q.weight;
            }
        }
        if total > 0 {
            best = best.max(own as f32 / total as f32);
        }
    }
    best
}

/// A deterministic species mixture over the 14 prop kinds, computed from the full
/// biome-weight blend (no per-point biome dithering).
struct KindMix {
    w: [f32; 14],
    total: f32,
}

impl KindMix {
    fn zero() -> Self {
        KindMix {
            w: [0.0; 14],
            total: 0.0,
        }
    }

    fn from_kinds(weights: &[f32; Biome::COUNT], kinds: &[PropKind]) -> Self {
        let mut m = KindMix::zero();
        for &k in kinds {
            let share = kind_share(weights, k);
            if share > 0.0 {
                m.w[k as usize] = share;
                m.total += share;
            }
        }
        m
    }

    /// Deterministic weighted pick at threshold `u` in `[0, 1)`.
    fn pick(&self, u: f32) -> Option<PropKind> {
        if self.total <= 0.0 {
            return None;
        }
        let mut r = u.clamp(0.0, 0.999_999) * self.total;
        let mut last = None;
        for k in PropKind::ALL {
            let w = self.w[k as usize];
            if w <= 0.0 {
                continue;
            }
            last = Some(k);
            if r < w {
                return Some(k);
            }
            r -= w;
        }
        last
    }
}

/// Biome with the largest weight (stable first-max tie break).
fn dominant_biome(weights: &[f32; Biome::COUNT]) -> Biome {
    let mut best = 0usize;
    for i in 1..Biome::COUNT {
        if weights[i] > weights[best] {
            best = i;
        }
    }
    Biome::ALL[best]
}

/// Biome with the largest weight among those whose prop table actually contains `kind`
/// (so the sprite pool matches the chosen species), falling back to the dominant biome.
fn best_biome_for(weights: &[f32; Biome::COUNT], kind: PropKind) -> Biome {
    let mut best = 0usize;
    let mut best_w = -1.0f32;
    for i in 0..Biome::COUNT {
        let def = biome_def(Biome::ALL[i]);
        let has = def.props.iter().any(|q| q.kind == kind);
        if has && weights[i] > best_w {
            best_w = weights[i];
            best = i;
        }
    }
    if best_w >= 0.0 {
        Biome::ALL[best]
    } else {
        dominant_biome(weights)
    }
}

/// Macro grove / clearing mask in `[0, 1]` at world `(x, y)` (unchanged ecological mask:
/// a world-anchored fBm field blended with the painted `cluster` patches, opened slightly
/// along the riparian bank so riverbanks stay scenic).
#[inline]
fn grove_mask(seed: u64, x: f32, y: f32, s: &Sample) -> f32 {
    let raw = fbm(seed ^ GROVE_SALT, x * 0.0055, y * 0.0068, 3, 0.55);
    let mut grove = smoothstep((raw + 0.25 * s.cluster + 0.08) / 0.42);
    let bank_open = 1.0 - smoothstep((s.river - 1.32) / 0.33);
    grove *= 1.0 - 0.35 * bank_open;
    grove
}

/// Distance (px) beyond the low side of the nearest narrow cliff transition, or `None`
/// when this sample is not below a cliff (`tier_width > 8` or no positive toe).
#[inline]
fn cliff_toe(s: &Sample) -> Option<f32> {
    let w = tier_width(s);
    if w > CLIFF_MAX_W {
        return None;
    }
    let mut best: Option<f32> = None;
    for k in 0..TIER_COUNT {
        let toe = -s.d[k] - 0.5 * w;
        if toe > 0.0 && best.map_or(true, |b| toe < b) {
            best = Some(toe);
        }
    }
    best
}

/// Noise-modulated talus fan apron scale `0..=1` (wavelength ≈ 90–100 px).
#[inline]
fn talus_fan(seed: u64, x: f32, y: f32) -> f32 {
    let v = fbm(seed ^ SALT_FAN, x * 0.0115, y * 0.0125, 2, 0.5);
    (0.5 + 0.5 * v).clamp(0.0, 1.0)
}

/// Fall-sort grade `d_toe / W_fan` (`W_fan = 14 + 30·fan`) for a cliff-foot sample.
#[inline]
fn fan_grade(seed: u64, s: &Sample, x: f32, y: f32) -> Option<f32> {
    let toe = cliff_toe(s)?;
    let w_fan = 14.0 + 30.0 * talus_fan(seed, x, y);
    Some(toe / w_fan)
}

/// Contour-parallel strata stripe weight `0..=1`: bands at fixed offsets from the nearest
/// tier contour, giving ridge outcrops their contour-aligned strata look.
#[inline]
fn contour_stripe(s: &Sample) -> f32 {
    let mut dmin = f32::INFINITY;
    for k in 0..TIER_COUNT {
        let a = s.d[k].abs();
        if a < dmin {
            dmin = a;
        }
    }
    let f = (dmin / 24.0).fract();
    let band = 1.0 - (2.0 * f - 1.0).abs();
    smoothstep((band - 0.35) / 0.45)
}

/// Wildflower drift field in `[0, 1]` at ≈180 px wavelength.
#[inline]
fn flower_drift(seed: u64, x: f32, y: f32) -> f32 {
    let v = fbm(seed ^ SALT_FLOWER_DRIFT, x / 180.0, y / 180.0, 2, 0.5);
    (0.5 + 0.5 * v).clamp(0.0, 1.0)
}

// Rock variant picks for the layered rock passes.
/// Arch / tor outcrop variants: mostly outcrop slabs (6/12), a few spires (16) and
/// occasionally a plain boulder.
const OUTCROP_VARIANTS: [u8; 12] = [6, 12, 6, 12, 16, 2, 5, 9, 13, 17, 19, 6];
/// Glacial erratics: weathered boulder slots only.
const ERRATIC_VARIANTS: [u8; 8] = [2, 5, 9, 13, 17, 19, 2, 13];
/// Talus at the toe (`grade < 0.30`): coarse boulders, tor slabs and a rare spire.
const TALUS_TOE_VARIANTS: [u8; 16] = [2, 5, 9, 13, 17, 19, 2, 5, 9, 13, 17, 19, 6, 12, 16, 2];
/// Talus mid-apron (`grade 0.30..0.55`): medium/small rocks.
const TALUS_MID_VARIANTS: [u8; 16] = [2, 5, 9, 13, 17, 19, 0, 3, 7, 10, 14, 0, 3, 7, 10, 14];
/// Talus outer apron (`grade 0.55..1.0`): fine pebbles with occasional small stones.
const TALUS_OUTER_VARIANTS: [u8; 20] = [
    1, 4, 8, 11, 15, 1, 4, 8, 11, 15, 1, 4, 8, 11, 15, 0, 3, 7, 10, 14,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rock_variant_classes_match_the_scatter_mix() {
        for v in 0..20u8 {
            assert_eq!(
                rock_variant_is_pebble(v),
                matches!(v, 1 | 4 | 8 | 11 | 15),
                "pebble slots are the five atlas pebble variants"
            );
        }
        // The giant arch slot is the widest footprint; a pebble is the narrowest.
        assert!(rock_variant_half_width(18) >= 56.0);
        assert!(rock_variant_half_width(1) <= 12.0);
        assert!(rock_variant_half_width(18) > rock_variant_half_width(2));
    }

    #[test]
    fn beach_rocks_are_pebble_only_and_large_rocks_keep_feet_on_dry_ground() {
        for seed in [7u64, 42, 1337, 2025] {
            let t = SmoothTerrain::new(seed);
            let sp = t.find_spawn();
            let (stx, sty) = (
                (sp.x / TILE_PX as f32).floor() as i32,
                (sp.y / TILE_PX as f32).floor() as i32,
            );
            let mut rocks = 0usize;
            let mut beach_pebbles = 0usize;
            let mut large = 0usize;
            for ty in (sty - 2)..=(sty + 2) {
                for tx in (stx - 2)..=(stx + 2) {
                    for p in t.props_in_tile(tx, ty) {
                        if p.kind != PropKind::Rock {
                            continue;
                        }
                        rocks += 1;
                        let s = t.sample_at(p.x, p.y);
                        if is_beach(&s) {
                            assert!(
                                rock_variant_is_pebble(p.variant),
                                "seed {seed}: non-pebble rock v{} on the beach at ({:.1}, {:.1})",
                                p.variant,
                                p.x,
                                p.y
                            );
                            beach_pebbles += 1;
                        }
                        if !rock_variant_is_pebble(p.variant) {
                            large += 1;
                            let half = rock_variant_half_width(p.variant);
                            for frac in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
                                let sx = p.x + half * frac;
                                let fs = t.sample_at(sx, p.y);
                                assert!(
                                    fs.coast <= -0.078,
                                    "seed {seed}: rock v{} (half-width {half}) reaches the shore at x={sx:.1} (coast {:.3})",
                                    p.variant,
                                    fs.coast
                                );
                                assert!(
                                    fs.river >= 1.32,
                                    "seed {seed}: rock v{} footprint reaches a river margin at x={sx:.1} (river {:.2})",
                                    p.variant,
                                    fs.river
                                );
                                assert!(
                                    fs.trail >= TRAIL_KEEPOUT,
                                    "seed {seed}: rock v{} footprint lands on the trail at x={sx:.1}",
                                    p.variant
                                );
                                assert!(
                                    slope_mag_of(&fs) <= PROP_MAX_SLOPE
                                        && !in_transition(&fs, TRANSITION_LO, TRANSITION_HI),
                                    "seed {seed}: rock v{} footprint hits a cliff/slope at x={sx:.1}",
                                    p.variant
                                );
                            }
                        }
                    }
                }
            }
            assert!(rocks > 0, "seed {seed}: no rocks scattered around spawn");
            assert!(
                beach_pebbles > 0 || large > 0,
                "seed {seed}: rock classes missing"
            );
        }
    }

    #[test]
    fn tile_scatter_is_isolated_and_order_independent() {
        let seed = 42u64;
        let t = SmoothTerrain::new(seed);
        let t2 = SmoothTerrain::new(seed);
        let coords = [(-1, -1), (0, -1), (1, 0), (0, 0), (-1, 0), (2, 1)];
        let mut first: Vec<((i32, i32), Vec<PropSpawn>)> = Vec::new();
        for &(tx, ty) in &coords {
            first.push(((tx, ty), t.props_in_tile(tx, ty)));
        }
        // A fresh terrain evaluating the same tiles in reverse order must produce
        // bit-identical props for each tile (no cross-tile state, no sequential PRNG).
        for &(tx, ty) in coords.iter().rev() {
            let got = t2.props_in_tile(tx, ty);
            let want = &first
                .iter()
                .find(|((x, y), _)| *x == tx && *y == ty)
                .unwrap()
                .1;
            assert_eq!(&got, want, "tile ({tx},{ty}) changed with evaluation order");
        }
        // Repeating on the original terrain is also identical.
        for &(tx, ty) in &coords {
            assert_eq!(
                t.props_in_tile(tx, ty),
                t2.props_in_tile(tx, ty),
                "tile ({tx},{ty}) is not bit-identical across terrains"
            );
        }
        // Every emitted prop is owned by exactly its tile row and column.
        for ((tx, ty), props) in &first {
            for p in props {
                assert!(
                    (p.screen_y.round() as i32).div_euclid(TILE_PX) == *ty,
                    "prop at ({:.1},{:.1}) projected into another row",
                    p.x,
                    p.y
                );
                assert!(
                    p.x >= (*tx * TILE_PX) as f32 && p.x < ((*tx + 1) * TILE_PX) as f32,
                    "prop at x={:.1} emitted by column {tx}",
                    p.x
                );
                assert!(p.variant < p.kind.variant_count(), "variant out of range");
            }
        }
    }

    #[test]
    fn tree_root_discs_are_safe_and_never_overlap() {
        let mut total_trees = 0usize;
        let mut canopy_overlaps = 0usize;
        for seed in [7u64, 42, 1337, 2025] {
            let t = SmoothTerrain::new(seed);
            let sp = t.find_spawn();
            let stx = (sp.x / TILE_PX as f32).floor() as i32;
            let sty = (sp.y / TILE_PX as f32).floor() as i32;
            // (x, y, r_root, r_tree, rc)
            let mut trees: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
            for ty in (sty - 2)..=(sty + 2) {
                for tx in (stx - 2)..=(stx + 2) {
                    let (nodes, climate, trails) = t.tile_grids(tx, ty);
                    let out = t.scatter_tile_core(tx, ty, &nodes, &climate, &trails);
                    for p in &out.emitted {
                        let Some(class) = p.class else {
                            continue;
                        };
                        assert!(
                            matches!(
                                p.kind,
                                PropKind::Oak
                                    | PropKind::AutumnOak
                                    | PropKind::Pine
                                    | PropKind::SnowPine
                                    | PropKind::Acacia
                                    | PropKind::JungleTree
                                    | PropKind::DeadTree
                            ),
                            "unexpected tree kind {:?}",
                            p.kind
                        );
                        // 9-sample root disc: dry, off trail, no cliff transition, within
                        // the class slope limit, and height range ≤ 3.5 px.
                        let r_ring = p.r_root + 1.5;
                        let mut zmin = f32::INFINITY;
                        let mut zmax = f32::NEG_INFINITY;
                        for i in 0..9 {
                            let (sx, sy) = if i == 0 {
                                (p.x, p.y)
                            } else {
                                let a = (i - 1) as f32 * std::f32::consts::FRAC_PI_4;
                                (p.x + r_ring * a.cos(), p.y + r_ring * a.sin())
                            };
                            let s = t.sample_at(sx, sy);
                            assert!(
                                s.coast <= -0.045 && s.river >= 1.32,
                                "seed {seed}: tree {:?} root disc hits water/shore at ({sx:.1},{sy:.1})",
                                p.kind
                            );
                            assert!(
                                !(in_transition(&s, TRANSITION_LO, TRANSITION_HI)
                                    && tier_width(&s) <= CLIFF_MAX_W),
                                "seed {seed}: tree {:?} root disc sits on a cliff transition",
                                p.kind
                            );
                            assert!(
                                s.trail >= TRAIL_KEEPOUT,
                                "seed {seed}: tree {:?} root disc lands on the trail (trail {:.2})",
                                p.kind,
                                s.trail
                            );
                            assert!(
                                slope_mag_of(&s) <= class.slope_max() + 1e-4,
                                "seed {seed}: tree {:?} root disc slope {:.3} exceeds class limit {:.2}",
                                p.kind,
                                slope_mag_of(&s),
                                class.slope_max()
                            );
                            let z = height_of(&s);
                            zmin = zmin.min(z);
                            zmax = zmax.max(z);
                        }
                        assert!(
                            zmax - zmin <= ROOT_HEIGHT_RANGE + 1e-4,
                            "seed {seed}: tree {:?} root disc tilts {:.2} px",
                            p.kind,
                            zmax - zmin
                        );
                        trees.push((p.x, p.y, p.r_root, p.r_tree, p.rc));
                    }
                }
            }
            for i in 0..trees.len() {
                for j in (i + 1)..trees.len() {
                    let (x1, y1, r1, _rt1, rc1) = trees[i];
                    let (x2, y2, r2, _rt2, rc2) = trees[j];
                    let d = ((x1 - x2).powi(2) + (y1 - y2).powi(2)).sqrt();
                    assert!(
                        d >= r1 + r2 - 1e-3,
                        "seed {seed}: root discs overlap (d={d:.1}, r1={r1:.1}, r2={r2:.1})"
                    );
                    // `r_tree` is the soft spacing radius (`f · Rc`); the real drawn
                    // crown radius is `Rc`, so crowns overlap naturally while spacing
                    // radii stay disjoint.
                    if d < rc1 + rc2 {
                        canopy_overlaps += 1;
                    }
                }
            }
            total_trees += trees.len();
        }
        assert!(total_trees >= 40, "too few trees verified ({total_trees})");
        // Soft canopy overlap is normal (38–58 % crown overlap is allowed), not an orchard.
        assert!(
            canopy_overlaps > 0,
            "no overlapping canopies anywhere — trees read as an orchard"
        );
    }

    #[test]
    fn talus_rock_sizes_fall_sort_away_from_cliff_toes() {
        let mut inner_hw = 0.0f32;
        let mut inner_n = 0usize;
        let mut outer_hw = 0.0f32;
        let mut outer_n = 0usize;
        for seed in [7u64, 42, 1337] {
            let t = SmoothTerrain::new(seed);
            let sp = t.find_spawn();
            let stx = (sp.x / TILE_PX as f32).floor() as i32;
            let sty = (sp.y / TILE_PX as f32).floor() as i32;
            for ty in (sty - 3)..=(sty + 3) {
                for tx in (stx - 3)..=(stx + 3) {
                    for p in t.props_in_tile(tx, ty) {
                        if p.kind != PropKind::Rock {
                            continue;
                        }
                        let s = t.sample_at(p.x, p.y);
                        let Some(grade) = fan_grade(seed, &s, p.x, p.y) else {
                            continue;
                        };
                        if grade > 1.0 {
                            continue;
                        }
                        let hw = rock_variant_half_width(p.variant);
                        if grade < 0.30 {
                            inner_hw += hw;
                            inner_n += 1;
                        } else if grade >= 0.55 {
                            outer_hw += hw;
                            outer_n += 1;
                        }
                    }
                }
            }
        }
        assert!(
            inner_n >= 5 && outer_n >= 5,
            "not enough talus rocks found (inner {inner_n}, outer {outer_n})"
        );
        let inner_mean = inner_hw / inner_n as f32;
        let outer_mean = outer_hw / outer_n as f32;
        println!(
            "talus fall-sort: toe n={inner_n} mean half-width {inner_mean:.1} px | outer n={outer_n} mean {outer_mean:.1} px"
        );
        assert!(
            inner_mean > outer_mean + 4.0,
            "talus is not fall-sorted: toe mean half-width {inner_mean:.1} vs outer {outer_mean:.1}"
        );
    }
}
