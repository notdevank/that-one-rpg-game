//! Continuous world height field: landform grammar, tier contours, trail network,
//! ramp slopes and climate helpers.
//!
//! **Height** is a continuous `z(x, y)` in world pixels built from a *tier coordinate*
//! `Q(x, y)` plus a gentle `base(x, y)` and procedural highland detail `gully(x, y)`:
//!
//! ```text
//! z = base + gully + Σ_{k=1..8} TIER_PX · smoothstep(0.5 + d_k / w)
//! ```
//!
//! `d_k` is the true signed world-px distance to the contour `Q = k` (positive on the
//! high side, clamped to ±[`DIST_CLAMP`]) and `w` is the local transition width. Away
//! from ramps `w = CLIFF_W` (≈ 3 px), so every tier boundary is a crisp, vertical
//! cliff wall of `TIER_PX` (28 px) height; where two thresholds' contours lie within a
//! couple of pixels the transitions overlap into one tall multi-tier wall. There are
//! [`TIER_COUNT`] = 8 tiers (`0..=8`).
//!
//! **Landform grammar** (all domain-warped, at region scale, driven by [`MacroWorld`]):
//!
//! * **Plains & forests** — `Q = 0` lowland flats: `z ≈ base ± 1 px` micro relief,
//!   rolling-hill domes up to [`HILL_AMP`] px and basins lowered by [`BASIN_DIP`] px.
//! * **Mesas / tall table massifs** — flat tops at `Q = 2.5 / 4.5 / 6.5` on the
//!   lowland plains, bounded by sharp 2-tier cliff steps.
//! * **Mountains** — the terraced macro continent rises in 2- and 3-tier cliff bands
//!   (tier-2/3 foothill benches, tier-4 benches, tier-7 massif benches and tier-8
//!   summit plateaus); rock/snow caps come from the elevation overlay.
//! * **Highland detail** — stateless ridge/gully noise (`gully_fbm`) on highland and
//!   mountain benches only; it fades out on soft geology, trail/ramp corridors, tier
//!   transitions and cliff lips, and in water/river channels, so cliffs, ramps and
//!   movement collisions stay exact.
//!
//! **Trails** — a deterministic world-space network: jittered macro-grid nodes
//! (`TRAIL_CELL` = 620 px) joined to their east/south neighbours (plus hashed
//! diagonals) by cubic Béziers with lateral control offsets, so routes wind and fork
//! smoothly. [`TrailIndex`] answers exact world-px distance to the nearest trail.
//! Every trail is a **ramp corridor**: a wide, noise-warped slope cut whose core
//! half-width is [`RAMP_HALF`]..`RAMP_HALF + RAMP_HALF_WOBBLE` px and whose transition
//! width fades out over [`RAMP_EDGE`] px (so the gentle zone is ~100–120 px wide and
//! the flanking cliffs dissolve into rounded banks instead of thin walls). Inside it
//! the tier transition widens to `RAMP_W · m` (capped at [`RAMP_CAP`]), where `m ≥ 1`
//! counts the thresholds clustered near that wall — so multi-tier cliffs get
//! proportionally wider ramps whose slope stays walkable (≤ ≈ 1.7 px/px even for five
//! tiers). Trails climb cliffs as broad sloped gullies with the worn path winding up.
//!
//! **Climate** is continuous region-scale temperature/moisture (thousands of px
//! wavelengths) blended per pixel in [`crate::biome`]. Hydrological sediment/talus
//! (`MacroWorld::sediment_at`) is exposed per sample for ground shading.
//! [`SmoothTerrain`] caches 128 px node blocks for point queries; tiles build explicit
//! [`NodeGrid`]s.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::biome::Biome;
use crate::hash::{hash2, hash3, SplitMix64};
use crate::hydro::{MacroWorld, REGION_SPAN, region_of};
use crate::noise::{gully_fbm, perlin2, perlin2_d, smoothstep};

/// Screen-space tile edge (px). Tiles are bake units only, never gameplay cells.
pub const TILE_PX: i32 = 256;
/// Height lattice pitch (px) of the continuous field samples.
pub const LATTICE: i32 = 4;
/// Climate lattice pitch (px).
pub const CLIMATE_LATTICE: i32 = 8;
/// Maximum world height (px); `z(x, y)` stays below this.
pub const MAX_Z: f32 = 256.0;
/// Number of tier thresholds (tiers `0..=8`).
pub const TIER_COUNT: usize = 8;
/// Non-uniform step ladder (px per tier): lower lands step more gently (readable at
/// 480×270) while highlands keep tall, landmark-hero cliffs. Cumulative heights are
/// `0 / 14 / 30 / 48 / 68 / 90 / 114 / 140 / 168` px.
pub const STEP_PX: [f32; TIER_COUNT] = [14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0];
/// Mean step (px) of the ladder, kept for legacy ratios (`reach`, `props`, tests).
pub const TIER_PX: f32 = 21.0;
/// Height (px) of one tier step. Use [`step_of`] / [`tier_z`] for the real ladder.
#[inline]
pub const fn step_of(k: usize) -> f32 {
    if k < TIER_COUNT {
        STEP_PX[k]
    } else {
        0.0
    }
}
/// Cumulative height (px) of the flat top of tier `tier` (`tier_z(0) = 0`,
/// `tier_z(8) = 168`).
#[inline]
pub const fn tier_z(tier: usize) -> f32 {
    let mut z = 0.0f32;
    let mut i = 0usize;
    while i < tier && i < TIER_COUNT {
        z += STEP_PX[i];
        i += 1;
    }
    z
}
/// Tier contour levels in `Q`-space.
pub const TIER_THRESHOLDS: [f32; TIER_COUNT] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
/// Width (px) of a cliff transition away from ramps.
pub const CLIFF_W: f32 = 3.0;
/// Widest effective transition (`tier_width`) at which an active tier band still counts
/// as a **crisp cliff face** for traversal (`2 × CLIFF_W`). Anything wider — hidden
/// north/E-W shoulders, trail ramps, soft-hill blends, gorge slopes — is a walkable
/// slope whose gradient the mover allows up to its continuous walk-slope cap.
pub const CRISP_CLIFF_W: f32 = 6.0;
/// Width (px) of a tier transition inside a **soft-slope** geology region: the tier
/// step is spread over a wide rolling hill (walkable, no cliff art).
pub const SOFT_W: f32 = 196.0;
/// Soft-slope style selector: region size (~1000 px), weight band and threshold.
const STYLE_SOFT_FREQ: f32 = 0.00092;
const STYLE_SOFT_BAND: f32 = 0.30;
const STYLE_SOFT_LEVEL: f32 = 0.04;
/// Smooth-cliff style selector (inside cliff terrain): ~900 px regions.
const STYLE_SMOOTH_FREQ_X: f32 = 0.00105;
const STYLE_SMOOTH_FREQ_Y: f32 = 0.00092;
const STYLE_SMOOTH_BAND: f32 = 0.28;
const STYLE_SMOOTH_LEVEL: f32 = -0.10;
/// Minimum transition width (px) of a visible revealed cliff face (south-facing,
/// cliffiness-gated) and of waterfall lips.
pub const W_SIDE_MIN: f32 = 34.0;
/// Maximum transition width (px) of a hidden north / E-W cliff edge for a single-tier
/// cluster; taller clusters widen further with the cluster size.
pub const W_SIDE_MAX: f32 = 48.0;
/// Width (px) of a single-tier ramp transition at the trail centreline. With the
/// non-uniform 14–28 px steps the peak ramp slope is `1.5·step / RAMP_W = 0.50–1.00`.
pub const RAMP_W: f32 = 42.0;
/// Maximum ramp transition width (px), reached when 2+ tiers cluster.
pub const RAMP_CAP: f32 = 224.0;
/// Distance (px) within which tier contours count as one clustered wall.
pub const RAMP_M_WINDOW: f32 = 76.0;
/// Softness (px) of the clustered-threshold weight.
pub const RAMP_M_SOFT: f32 = 26.0;
/// Base half-width (px) of the ramp corridor's full-strength core around a trail.
pub const RAMP_HALF: f32 = 20.0;
/// Extra half-width (px) added by the low-frequency corridor meander, so the wide
/// slope cut is 28–38 px half-wide and its edges never run straight and parallel.
pub const RAMP_HALF_WOBBLE: f32 = 6.0;
/// Width (px) of the ramp corridor's smooth lateral falloff (grassy banks → cliffs).
pub const RAMP_EDGE: f32 = 28.0;
/// Distance (px) within which tier contours count as one tight wall for the
/// corridor's lateral taper length.
pub const RAMP_EDGE_WINDOW: f32 = 20.0;
/// Softness (px) of the tight taper-cluster weight.
const RAMP_EDGE_SOFT: f32 = 8.0;
/// Upper bound (px) of the corridor's lateral taper for very tall tier clusters
/// (keeps the resolved trail-distance clamp bounded; see [`TRAIL_MAX_D`]).
pub const RAMP_EDGE_MAX: f32 = 56.0;
/// Extra lateral falloff (px) per clustered tier. Tall multi-tier cliffs get a
/// proportionally longer taper so their cut rims shrink into smooth banks over a
/// wide arc instead of stair-stepping through partial-height wall slivers.
pub const RAMP_TAPER: f32 = 8.0;
/// Half-width (px) of the bare trail core (worn earth).
pub const TRAIL_CORE_HALF: f32 = 4.2;
/// Width (px) of the ragged worn edge beside the trail core.
pub const TRAIL_EDGE: f32 = 2.6;
/// Macro-grid pitch (px) of the trail network nodes.
pub const TRAIL_CELL: f32 = 620.0;
/// Trail distance clamp (px); also the ramp corridor saturation distance. Must stay
/// above `RAMP_HALF + RAMP_HALF_WOBBLE + RAMP_EDGE_MAX` so the full corridor is resolved.
pub const TRAIL_MAX_D: f32 = 96.0;
/// Maximum step up (px) the walker may climb in one step.
pub const STEP_UP: f32 = 4.0;
/// Drop (px) below which stepping down starts a fall.
pub const STEP_DOWN: f32 = 4.5;
/// Base height (px) of plains and basins (`PLAIN_BASE ± micro`).
pub const PLAIN_BASE: f32 = 3.3;
/// Depth (px) of basin floors below plains.
pub const BASIN_DIP: f32 = 2.6;
/// Maximum rolling-hill dome height (px); stays below one tier.
pub const HILL_AMP: f32 = 11.0;
/// Maximum ridge/gully detail amplitude (px) on highland/mountain benches.
pub const GULLY_AMP: f32 = 1.9;
/// First-octave world frequencies of the ridge/gully detail. Every octave keeps a
/// world wavelength ≥ 32 px (the 4 px [`LATTICE`] never aliases it into stair-steps).
const GULLY_FX: f32 = 0.0085;
const GULLY_FY: f32 = 0.0072;
/// Octaves of the ridge/gully detail (wavelengths ≈ 118 / 59 px and ≈ 139 / 69 px).
const GULLY_OCTAVES: u32 = 2;

/// Water-depth threshold above which terrain counts as open water (for prop exclusion
/// and spawn gating). Values in `(0.0, 0.25]` are shallow wading water.
pub const WATER_SHALLOW_MAX: f32 = 0.25;
/// River channel half-width parameter in warped noise space (`≈ 14–22 px` wide).
pub const RIVER_HALF_NOISE: f32 = 0.024;

/// Contour distance clamp (px). Must stay ≥ [`RAMP_M_WINDOW`] so every ramp weight
/// is exact, and ≥ `max(SOFT_W, RAMP_CAP) / 2` so soft-slope / ramp transitions reach
/// their full tier height (t = 0.5 + d/w ≥ 1) well before the clamp; distances are
/// saturated here.
pub const DIST_CLAMP: f32 = 120.0;
const SPLAT_R: f32 = DIST_CLAMP;
const E_HALO: usize = 31;
const BLOCK_CELLS: i32 = 64;
const BLOCK_PX: f32 = (BLOCK_CELLS * LATTICE) as f32;
const BLOCK_CACHE_CAP: usize = 32;

// ============================================================================
// Seeds
// ============================================================================

pub(crate) struct Seeds {
    // landform Q
    pub(crate) warp1: u64,
    pub(crate) warp2: u64,
    // Kept in the derive stream so later seed words stay stable; the old non-hydro
    // mountain masks are unused now that hydro drives the massifs.
    #[allow(dead_code)]
    pub(crate) mtn_mask: u64,
    #[allow(dead_code)]
    pub(crate) mtn_r1: u64,
    #[allow(dead_code)]
    pub(crate) mtn_r2: u64,
    pub(crate) mesa_mask: u64,
    #[allow(dead_code)]
    pub(crate) mesa_top: u64,
    // base, hills, basins
    pub(crate) hill_mask: u64,
    pub(crate) hill_dome: u64,
    pub(crate) hill_small: u64,
    pub(crate) basin: u64,
    pub(crate) micro1: u64,
    pub(crate) micro2: u64,
    pub(crate) elev_drift: u64,
    // trails
    pub(crate) trail_node: u64,
    pub(crate) trail_curve: u64,
    pub(crate) trail_diag: u64,
    // climate
    pub(crate) clim_warp_x: u64,
    pub(crate) clim_warp_y: u64,
    pub(crate) temp1: u64,
    pub(crate) temp2: u64,
    #[allow(dead_code)]
    pub(crate) moist1: u64,
    #[allow(dead_code)]
    pub(crate) moist2: u64,
    // ground texture fields
    pub(crate) cluster1: u64,
    pub(crate) cluster2: u64,
    pub pat1: u64,
    pub(crate) pat2: u64,
    // hydrology (coast/beaches, swamp pools, rivers & waterfalls)
    #[allow(dead_code)]
    pub(crate) coast1: u64,
    #[allow(dead_code)]
    pub(crate) coast2: u64,
    #[allow(dead_code)]
    pub(crate) river1: u64,
    #[allow(dead_code)]
    pub(crate) river_warp: u64,
    #[allow(dead_code)]
    pub(crate) pool1: u64,
    // continent-scale climate belts (hashed tilt axes)
    tilt_tx: f32,
    tilt_ty: f32,
    #[allow(dead_code)]
    tilt_mx: f32,
    #[allow(dead_code)]
    tilt_my: f32,
    // painter texture seeds
    pub lip: u64,
    pub strata: u64,
    pub crack: u64,
    pub cave: u64,
    pub stipple: u64,
    pub detail_cell: u64,
    pub props: u64,
    pub trail_tex: u64,
    // geology / terrain-style selector
    pub geo_soft: u64,
    pub geo_smooth: u64,
    pub geo_warp: u64,
    pub geo_warp2: u64,
    // infinite climate belts (appended after the origin-era derive stream so every
    // earlier seed word stays stable)
    tilt_noise_t: u64,
    #[allow(dead_code)]
    tilt_noise_m: u64,
    // highland ridge/gully detail noise (appended last so earlier seed words stay stable)
    gully: u64,
    // terrain_q overhaul: Swiss ridged turbulence and long-wavelength ring-break noise
    swiss: u64,
    ring1: u64,
    ring2: u64,
}

impl Seeds {
    fn derive(seed: u64) -> Self {
        let mut r = SplitMix64::new(seed ^ 0xA5A5_5A5A_C3C3_3C3C);
        // Continent belt axes: roughly ±45° from the world axes (with a little per-seed
        // twist), so the nine temperature × moisture cells all sit over the landmass
        // instead of hiding in the ocean corners of the island.
        let ang_t = std::f32::consts::FRAC_PI_4 + (r.next_f32() - 0.5) * 0.5;
        let ang_m = -std::f32::consts::FRAC_PI_4 + (r.next_f32() - 0.5) * 0.5;
        let mut n = || r.next_u64();
        Seeds {
            tilt_tx: ang_t.cos(),
            tilt_ty: ang_t.sin(),
            tilt_mx: ang_m.cos(),
            tilt_my: ang_m.sin(),
            warp1: n(),
            warp2: n(),
            mtn_mask: n(),
            mtn_r1: n(),
            mtn_r2: n(),
            mesa_mask: n(),
            mesa_top: n(),
            hill_mask: n(),
            hill_dome: n(),
            hill_small: n(),
            basin: n(),
            micro1: n(),
            micro2: n(),
            elev_drift: n(),
            trail_node: n(),
            trail_curve: n(),
            trail_diag: n(),
            clim_warp_x: n(),
            clim_warp_y: n(),
            temp1: n(),
            temp2: n(),
            moist1: n(),
            moist2: n(),
            cluster1: n(),
            cluster2: n(),
            pat1: n(),
            pat2: n(),
            coast1: n(),
            coast2: n(),
            river1: n(),
            river_warp: n(),
            pool1: n(),
            lip: n(),
            strata: n(),
            crack: n(),
            cave: n(),
            stipple: n(),
            detail_cell: n(),
            props: n(),
            trail_tex: n(),
            geo_soft: n(),
            geo_smooth: n(),
            geo_warp: n(),
            geo_warp2: n(),
            tilt_noise_t: n(),
            tilt_noise_m: n(),
            gully: n(),
            swiss: n(),
            ring1: n(),
            ring2: n(),
        }
    }
}

// ============================================================================
// Landform field
// ============================================================================

#[inline]
fn land_warp(seeds: &Seeds, x: f32, y: f32) -> (f32, f32) {
    let wx = 240.0 * perlin2(seeds.warp1, x * 0.00040 + 3.1, y * 0.00033 - 1.7)
        + 62.0 * perlin2(seeds.warp2, x * 0.00155 - 2.2, y * 0.00125 + 4.6);
    let wy = 220.0 * perlin2(seeds.warp1 ^ 0x5EED, x * 0.00037 + 8.4, y * 0.00035 + 2.9)
        + 56.0 * perlin2(seeds.warp2 ^ 0x5EED, x * 0.00145 + 6.1, y * 0.00130 - 3.8);
    (x + wx, y + wy)
}


// ============================================================================
// Trail network
// ============================================================================

#[inline]
fn trail_node(seeds: &Seeds, i: i32, j: i32) -> (f32, f32) {
    let h = hash2(seeds.trail_node, i, j);
    let jx = ((h & 0xFFFF) as f32) * (1.0 / 65535.0) - 0.5;
    let jy = (((h >> 16) & 0xFFFF) as f32) * (1.0 / 65535.0) - 0.5;
    (
        (i as f32 + 0.5 + jx * 0.56) * TRAIL_CELL,
        (j as f32 + 0.5 + jy * 0.56) * TRAIL_CELL,
    )
}

#[inline]
fn trail_edge_controls(
    seeds: &Seeds,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    i: i32,
    j: i32,
    kind: i32,
) -> ([f32; 2], [f32; 2]) {
    let h1 = hash3(seeds.trail_curve, i, j, kind * 2);
    let h2 = hash3(seeds.trail_curve, i, j, kind * 2 + 1);
    let dx = bx - ax;
    let dy = by - ay;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let nx = -dy / len;
    let ny = dx / len;
    let w1 = (((h1 & 0xFFFF) as f32) * (1.0 / 65535.0) - 0.5) * 0.62 * len;
    let w2 = (((h2 & 0xFFFF) as f32) * (1.0 / 65535.0) - 0.5) * 0.62 * len;
    (
        [ax + dx * 0.33 + nx * w1, ay + dy * 0.33 + ny * w1],
        [ax + dx * 0.66 + nx * w2, ay + dy * 0.66 + ny * w2],
    )
}

/// Visit every trail edge whose origin node cell is within one cell of the rect
/// `[x0, y0, x1, y1]` (edges are passed as `[p0x, p0y, c1x, c1y, c2x, c2y, p3x, p3y]`).
fn for_each_trail_edge(
    seeds: &Seeds,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    mut emit: impl FnMut([f32; 8]),
) {
    let ci0 = (x0 / TRAIL_CELL).floor() as i32 - 1;
    let ci1 = (x1 / TRAIL_CELL).floor() as i32 + 1;
    let cj0 = (y0 / TRAIL_CELL).floor() as i32 - 1;
    let cj1 = (y1 / TRAIL_CELL).floor() as i32 + 1;
    for j in cj0..=cj1 {
        for i in ci0..=ci1 {
            let (ax, ay) = trail_node(seeds, i, j);
            // East edge.
            let (bx, by) = trail_node(seeds, i + 1, j);
            let (c1, c2) = trail_edge_controls(seeds, ax, ay, bx, by, i, j, 0);
            emit([ax, ay, c1[0], c1[1], c2[0], c2[1], bx, by]);
            // South edge.
            let (bx, by) = trail_node(seeds, i, j + 1);
            let (c1, c2) = trail_edge_controls(seeds, ax, ay, bx, by, i, j, 1);
            emit([ax, ay, c1[0], c1[1], c2[0], c2[1], bx, by]);
            // Rare hashed diagonal (east-south-east / east-north-east) for gentle loops.
            match hash3(seeds.trail_diag, i, j, 0) & 15 {
                0 => {
                    let (bx, by) = trail_node(seeds, i + 1, j + 1);
                    let (c1, c2) = trail_edge_controls(seeds, ax, ay, bx, by, i, j, 2);
                    emit([ax, ay, c1[0], c1[1], c2[0], c2[1], bx, by]);
                }
                1 => {
                    let (bx, by) = trail_node(seeds, i + 1, j - 1);
                    let (c1, c2) = trail_edge_controls(seeds, ax, ay, bx, by, i, j, 3);
                    emit([ax, ay, c1[0], c1[1], c2[0], c2[1], bx, by]);
                }
                _ => {}
            }
        }
    }
}

#[inline]
fn bezier(edge: &[f32; 8], t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    (
        a * edge[0] + b * edge[2] + c * edge[4] + d * edge[6],
        a * edge[1] + b * edge[3] + c * edge[5] + d * edge[7],
    )
}

const TRAIL_BUCKET: f32 = 48.0;
const TRAIL_SUBDIV: usize = 24;

/// World-space trail distance field over a bounded rect: a bucket grid of short
/// straight segments sampled from the Bézier network. Queries outside the built rect
/// or farther than [`TRAIL_MAX_D`] report [`TRAIL_MAX_D`].
pub struct TrailIndex {
    ox: f32,
    oy: f32,
    nx: i32,
    ny: i32,
    buckets: Vec<Vec<[f32; 4]>>,
}

impl TrailIndex {
    /// Build over the query rect `[x0, y0, x1, y1]`; buckets also cover
    /// [`TRAIL_MAX_D`] px beyond it.
    pub fn build(terrain: &SmoothTerrain, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let seeds = &terrain.seeds;
        let ox = x0 - TRAIL_MAX_D;
        let oy = y0 - TRAIL_MAX_D;
        let ex = x1 + TRAIL_MAX_D;
        let ey = y1 + TRAIL_MAX_D;
        let nx = ((ex - ox) / TRAIL_BUCKET).ceil().max(1.0) as i32 + 1;
        let ny = ((ey - oy) / TRAIL_BUCKET).ceil().max(1.0) as i32 + 1;
        let mut buckets: Vec<Vec<[f32; 4]>> = vec![Vec::new(); (nx * ny) as usize];
        let margin = TRAIL_MAX_D;
        for_each_trail_edge(seeds, ox - 1.0, oy - 1.0, ex + 1.0, ey + 1.0, |edge| {
            // Control-hull bbox cull.
            let mut lx = edge[0].min(edge[2]).min(edge[4]).min(edge[6]);
            let mut hx = edge[0].max(edge[2]).max(edge[4]).max(edge[6]);
            let mut ly = edge[1].min(edge[3]).min(edge[5]).min(edge[7]);
            let mut hy = edge[1].max(edge[3]).max(edge[5]).max(edge[7]);
            if hx < ox - margin || lx > ex + margin || hy < oy - margin || ly > ey + margin {
                return;
            }
            let mut prev = bezier(&edge, 0.0);
            for s in 1..=TRAIL_SUBDIV {
                let p = bezier(&edge, s as f32 / TRAIL_SUBDIV as f32);
                let (sx0, sy0, sx1, sy1) = (prev.0, prev.1, p.0, p.1);
                // Buckets whose expanded rect intersects the segment bbox.
                let bi0 = ((sx0.min(sx1) - margin - ox) / TRAIL_BUCKET).floor() as i32;
                let bi1 = ((sx0.max(sx1) + margin - ox) / TRAIL_BUCKET).floor() as i32;
                let bj0 = ((sy0.min(sy1) - margin - oy) / TRAIL_BUCKET).floor() as i32;
                let bj1 = ((sy0.max(sy1) + margin - oy) / TRAIL_BUCKET).floor() as i32;
                for bj in bj0.max(0)..=bj1.min(ny - 1) {
                    for bi in bi0.max(0)..=bi1.min(nx - 1) {
                        buckets[(bj * nx + bi) as usize].push([sx0, sy0, sx1, sy1]);
                    }
                }
                prev = p;
            }
            lx = 0.0;
            hx = 0.0;
            ly = 0.0;
            hy = 0.0;
        });
        TrailIndex {
            ox,
            oy,
            nx,
            ny,
            buckets,
        }
    }

    /// Distance (px) from `(x, y)` to the nearest trail centreline, clamped to
    /// [`TRAIL_MAX_D`].
    #[inline]
    pub fn dist(&self, x: f32, y: f32) -> f32 {
        self.dist_and_dir(x, y).0
    }

    /// Distance (px) to the nearest trail centreline (clamped to [`TRAIL_MAX_D`]) and
    /// the unit tangent `(tx, ty)` of the nearest trail segment (zero when far).
    #[inline]
    pub fn dist_and_dir(&self, x: f32, y: f32) -> (f32, f32, f32) {
        let bi = ((x - self.ox) / TRAIL_BUCKET).floor() as i32;
        let bj = ((y - self.oy) / TRAIL_BUCKET).floor() as i32;
        if bi < 0 || bj < 0 || bi >= self.nx || bj >= self.ny {
            return (TRAIL_MAX_D, 0.0, 0.0);
        }
        let segs = &self.buckets[(bj * self.nx + bi) as usize];
        let mut best = TRAIL_MAX_D * TRAIL_MAX_D;
        let mut tx = 0.0f32;
        let mut ty = 0.0f32;
        for s in segs {
            let dx = s[2] - s[0];
            let dy = s[3] - s[1];
            let px = x - s[0];
            let py = y - s[1];
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 1e-4 {
                ((px * dx + py * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let ex = px - dx * t;
            let ey = py - dy * t;
            let d2 = ex * ex + ey * ey;
            if d2 < best {
                best = d2;
                let l = (dx * dx + dy * dy).sqrt();
                if l > 1e-4 {
                    tx = dx / l;
                    ty = dy / l;
                }
            }
        }
        let d = best.sqrt();
        if d >= TRAIL_MAX_D {
            (TRAIL_MAX_D, 0.0, 0.0)
        } else {
            (d, tx, ty)
        }
    }
}

// ============================================================================
// Field samples
// ============================================================================

/// One sample of the continuous field on the 4 px lattice (also used for bilinear
/// interpolated queries).
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// Signed distance (px) to each tier contour `Q = 1..=8`, positive on the high
    /// side, clamped to ±[`DIST_CLAMP`].
    pub d: [f32; TIER_COUNT],
    /// Base height (px): plains base + micro relief + gated hills and basin dips.
    pub base: f32,
    /// Signed rolling-hill slope along the sun direction (px/px); banded shading
    /// only where `hgrad` is non-zero.
    pub hshade: f32,
    /// Rolling-hill slope magnitude (px/px).
    pub hgrad: f32,
    /// Mountain elevation overlay `0..=1` (rock / snow caps).
    pub elev: f32,
    /// Distance (px) to the nearest trail centreline, clamped to [`TRAIL_MAX_D`].
    pub trail: f32,
    /// Ramp corridor mask `0..=1`: `1` in the full-strength slope-cut core, fading to
    /// `0` over [`RAMP_EDGE`] px. The corridor edge is meandered in world space by
    /// low-frequency noise (see [`ramp_mask_world`]) so cuts are organic gullies.
    pub ramp: f32,
    /// Signed distance (px) from the corridor's full-strength core edge, positive
    /// inside the core and negative outside. The effective falloff width grows with
    /// the local tier cluster size (`RAMP_EDGE + RAMP_TAPER · (m − 1)`), so the mask
    /// ([`ramp_mask_of`]) is derived from this distance rather than stored as a fixed
    /// falloff. Default is far outside every corridor (synthetic samples have none).
    pub ramp_w: f32,
    /// Large ground-tone patch field `≈ -1..1`.
    pub cluster: f32,
    /// Small ground-tone clump field `≈ -1..1`.
    pub pat: f32,
    /// Coastal sea / lake field: `> 0` is open water, `-0.16..=0` is golden beach sand,
    /// `< -0.16` is inland terrain. Gated to lowlands (`Q < 0.2`).
    pub coast: f32,
    /// Distance (in warped river-noise units) from the nearest meandering river
    /// centreline, normalized so `0.0` = centreline, `1.0` = bank edge, `> 1.0` = dry.
    pub river: f32,
    /// Unit downhill flow vector `(flow_x, flow_y)` from the macro drainage network.
    pub flow_x: f32,
    pub flow_y: f32,
    /// Legacy wetland scalar (zero on dry land; swamp tint only — NO random oval pond spam).
    pub pool: f32,
    /// Soft-slope geology weight `0..=1`: tier transitions widen to `SOFT_W` px rolling
    /// hills (walkable, no cliff art) where this is high.
    pub soft: f32,
    /// Smooth-cliff geology weight `0..=1` inside cliff terrain (1 = seamless smooth
    /// rock face, 0 = chunky boulder wall).
    pub smooth: f32,
    /// Raw tier-coordinate gradient `(∂Q/∂x, ∂Q/∂y)` (per px), used for soft-slope
    /// hillshade in the painter (sun-facing flank / shaded flank).
    pub qx: f32,
    pub qy: f32,
    /// Local river water half-width (px) at the nearest channel (`0` = no river near).
    pub half_w: f32,
    /// Distance (px) from the river centreline (`60` = far from any channel).
    pub rdist: f32,
    /// Carved river valley strength `0..1` (V-gorge / floodplain cross-section).
    pub valley: f32,
    /// Stateless ridge/gully height offset (px) on highland/mountain benches; `0`
    /// elsewhere (soft slopes, trail/ramp corridors, tier transitions/cliff lips,
    /// beaches and river channels). Folded into the height by [`height_of`].
    pub gully: f32,
    /// Magnitude of the ridge/gully gradient (px/px), included in [`slope_mag_of`]
    /// so movement, reach and prop checks match the actual height gradient.
    pub gully_grad: f32,
    /// Hydrological sediment / talus signal `0..=1`: alluvial fines on gentle
    /// valley floors plus coarse talus on steep mountain flanks.
    pub sediment: f32,
    /// Factorio-style cliffiness noise `0..=1` (low = natural gap / pass, no cliff).
    pub cliffiness: f32,
    /// River-valley gorge strength `0..=1` (the analytic valley carve field); clean
    /// river valley slopes widen tier transitions where this is high.
    pub gorge: f32,
    /// Knickpoint / waterfall-lip strength `0..=1` from the steady-state stream-power
    /// profile and resistant-strata crossings. Lips stay crisp at `lip > 0.45`.
    pub lip: f32,
    /// Water-table wetness `0..=1` (azonal marsh driver).
    pub water_table: f32,
    /// Normalised smooth macro slope `0..=1` (steep-rock driver).
    pub slope_macro: f32,
    /// Contour-approach alignment `0..=1` of the nearest trail tangent with the local
    /// `Q` gradient (`1` = trail crosses contours perpendicularly). Gates ramp widening
    /// so trails brushing parallel to a cliff never cut razor-thin partial walls.
    pub ramp_align: f32,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            d: [0.0; TIER_COUNT],
            base: 0.0,
            hshade: 0.0,
            hgrad: 0.0,
            elev: 0.0,
            trail: 0.0,
            ramp: 0.0,
            ramp_w: -1.0e9,
            cluster: 0.0,
            pat: 0.0,
            coast: 0.0,
            river: 0.0,
            flow_x: 0.0,
            flow_y: 0.0,
            pool: 0.0,
            soft: 0.0,
            smooth: 0.0,
            qx: 0.0,
            qy: 0.0,
            half_w: 0.0,
            rdist: 0.0,
            valley: 0.0,
            gully: 0.0,
            gully_grad: 0.0,
            sediment: 0.0,
            cliffiness: 0.0,
            gorge: 0.0,
            lip: 0.0,
            water_table: 0.0,
            slope_macro: 0.0,
            ramp_align: 0.0,
        }
    }
}

/// Lattice node (same layout as an interpolated sample).
pub type Node = Sample;

#[inline]
fn mix4(a: f32, b: f32, c: f32, d: f32, fx: f32, fy: f32) -> f32 {
    let l = a + (b - a) * fx;
    let r = c + (d - c) * fx;
    l + (r - l) * fy
}

/// Bilinear interpolation between four lattice samples.
#[inline]
pub fn bilinear_sample(
    n00: &Sample,
    n10: &Sample,
    n01: &Sample,
    n11: &Sample,
    fx: f32,
    fy: f32,
) -> Sample {
    let mut out = Sample::default();
    for k in 0..TIER_COUNT {
        out.d[k] = mix4(n00.d[k], n10.d[k], n01.d[k], n11.d[k], fx, fy);
    }
    out.base = mix4(n00.base, n10.base, n01.base, n11.base, fx, fy);
    out.hshade = mix4(n00.hshade, n10.hshade, n01.hshade, n11.hshade, fx, fy);
    out.hgrad = mix4(n00.hgrad, n10.hgrad, n01.hgrad, n11.hgrad, fx, fy);
    out.elev = mix4(n00.elev, n10.elev, n01.elev, n11.elev, fx, fy);
    out.trail = mix4(n00.trail, n10.trail, n01.trail, n11.trail, fx, fy);
    out.ramp = mix4(n00.ramp, n10.ramp, n01.ramp, n11.ramp, fx, fy);
    out.ramp_w = mix4(n00.ramp_w, n10.ramp_w, n01.ramp_w, n11.ramp_w, fx, fy);
    out.cluster = mix4(n00.cluster, n10.cluster, n01.cluster, n11.cluster, fx, fy);
    out.pat = mix4(n00.pat, n10.pat, n01.pat, n11.pat, fx, fy);
    out.coast = mix4(n00.coast, n10.coast, n01.coast, n11.coast, fx, fy);
    out.river = mix4(n00.river, n10.river, n01.river, n11.river, fx, fy);
    out.flow_x = mix4(n00.flow_x, n10.flow_x, n01.flow_x, n11.flow_x, fx, fy);
    out.flow_y = mix4(n00.flow_y, n10.flow_y, n01.flow_y, n11.flow_y, fx, fy);
    out.pool = mix4(n00.pool, n10.pool, n01.pool, n11.pool, fx, fy);
    out.soft = mix4(n00.soft, n10.soft, n01.soft, n11.soft, fx, fy);
    out.smooth = mix4(n00.smooth, n10.smooth, n01.smooth, n11.smooth, fx, fy);
    out.qx = mix4(n00.qx, n10.qx, n01.qx, n11.qx, fx, fy);
    out.qy = mix4(n00.qy, n10.qy, n01.qy, n11.qy, fx, fy);
    out.half_w = mix4(n00.half_w, n10.half_w, n01.half_w, n11.half_w, fx, fy);
    out.rdist = mix4(n00.rdist, n10.rdist, n01.rdist, n11.rdist, fx, fy);
    out.valley = mix4(n00.valley, n10.valley, n01.valley, n11.valley, fx, fy);
    out.gully = mix4(n00.gully, n10.gully, n01.gully, n11.gully, fx, fy);
    out.gully_grad = mix4(n00.gully_grad, n10.gully_grad, n01.gully_grad, n11.gully_grad, fx, fy);
    out.sediment = mix4(n00.sediment, n10.sediment, n01.sediment, n11.sediment, fx, fy);
    out.cliffiness = mix4(n00.cliffiness, n10.cliffiness, n01.cliffiness, n11.cliffiness, fx, fy);
    out.gorge = mix4(n00.gorge, n10.gorge, n01.gorge, n11.gorge, fx, fy);
    out.lip = mix4(n00.lip, n10.lip, n01.lip, n11.lip, fx, fy);
    out.water_table = mix4(n00.water_table, n10.water_table, n01.water_table, n11.water_table, fx, fy);
    out.slope_macro = mix4(n00.slope_macro, n10.slope_macro, n01.slope_macro, n11.slope_macro, fx, fy);
    out.ramp_align = mix4(n00.ramp_align, n10.ramp_align, n01.ramp_align, n11.ramp_align, fx, fy);
    out
}

/// Ramp corridor mask (`0..=1`) from a trail distance alone: `1` within [`RAMP_HALF`]
/// px of the trail, fading to `0` over [`RAMP_EDGE`] px. This is the narrowest
/// possible corridor (the real edge is meandered wider by [`ramp_mask_world`]); it is
/// the cheap corridor test used by movement / spawn / gating helpers.
#[inline]
pub fn ramp_mask_from_trail(trail: f32) -> f32 {
    smoothstep((RAMP_HALF + RAMP_EDGE - trail) / RAMP_EDGE)
}

/// World-space meandered ramp corridor mask at `(x, y)` with exact trail distance
/// `trail`. The core half-width wobbles between [`RAMP_HALF`] and
/// `RAMP_HALF + RAMP_HALF_WOBBLE` px along two low-frequency world noise fields
/// (≈ 130–150 px and ≈ 60–70 px wavelengths), so corridor edges curve, flare into
/// rounded gully mouths and never run as straight parallel strips.
#[inline]
#[allow(private_interfaces)]
pub fn ramp_half_world(seeds: &Seeds, x: f32, y: f32) -> f32 {
    let n1 = perlin2(seeds.geo_warp ^ 0x5A17, x * 0.0068 + 1.9, y * 0.0079 - 3.1);
    let n2 = perlin2(seeds.geo_warp2 ^ 0x3C2D, x * 0.0152 - 4.3, y * 0.0126 + 5.7);
    let wob = (0.66 * n1 + 0.34 * n2).clamp(-1.0, 1.0);
    RAMP_HALF + RAMP_HALF_WOBBLE * (0.5 + 0.5 * wob)
}

/// Base corridor mask from the wobbled core half-width and [`RAMP_EDGE`] falloff.
#[inline]
#[allow(private_interfaces)]
pub fn ramp_mask_world(seeds: &Seeds, x: f32, y: f32, trail: f32) -> f32 {
    let reach = RAMP_HALF + RAMP_HALF_WOBBLE + RAMP_EDGE;
    if trail >= reach {
        return 0.0;
    }
    smoothstep((ramp_half_world(seeds, x, y) + RAMP_EDGE - trail) / RAMP_EDGE)
}

/// Number of tier thresholds clustered near this sample (`≥ 1`), i.e. how many
/// tiers a local wall drops at once.
#[inline]
pub fn ramp_cluster(s: &Sample) -> f32 {
    let mut m = 0.0f32;
    for k in 0..TIER_COUNT {
        m += smoothstep((RAMP_M_WINDOW - s.d[k].abs()) / RAMP_M_SOFT);
    }
    m.max(1.0)
}

/// Effective ramp mask (`0..=1`) of a sample: the meandered corridor core
/// ([`Sample::ramp_w`]) with a lateral falloff of `RAMP_EDGE + RAMP_TAPER · (mc − 1)`
/// px (capped at [`RAMP_EDGE_MAX`]), where `mc` counts only *tightly* clustered
/// thresholds (a real multi-tier wall). Single terraces keep the compact
/// [`RAMP_EDGE`] falloff so the corridor does not balloon across neighbouring
/// plateaus, while tall walls get a longer taper so their cut rims shrink into
/// grassy banks over a wide arc instead of stair-stepping through wall slivers.
#[inline]
pub fn ramp_mask_of(s: &Sample) -> f32 {
    let mut mc = 0.0f32;
    for k in 0..TIER_COUNT {
        mc += smoothstep((RAMP_EDGE_WINDOW - s.d[k].abs()) / RAMP_EDGE_SOFT);
    }
    let mc = mc.max(1.0);
    let edge = (RAMP_EDGE + RAMP_TAPER * (mc - 1.0)).min(RAMP_EDGE_MAX);
    let w = s.ramp_w;
    if w <= -edge {
        return 0.0;
    }
    smoothstep((w + edge) / edge)
}

/// Local tier-transition width `w` (px): [`CLIFF_W`] on cliffs, widened to the ramp
/// width inside a trail corridor. Ramp widening is suppressed well inside active
/// river channels so rivers fall over cliffs as waterfalls instead of dry ramps.
#[inline]
pub fn tier_width(s: &Sample) -> f32 {
    // Waterfall / knickpoint lips always stay crisp inside active river channels
    // (avoid turning smeared strata lips on dry soft hills into sudden cliff steps).
    if s.lip > 0.45 && s.river < 1.15 {
        return CLIFF_W;
    }
    let m = ramp_cluster(s);
    // Direction-aware cliff visibility. +y is south; a cliff that drops going south
    // has Q increasing northward, so qy < 0 and V = -qy / |∇Q| is positive on the
    // visible south-facing face.
    let qn = (s.qx * s.qx + s.qy * s.qy).sqrt();
    // Soft-regularize the gradient magnitude so flat saddles (|∇Q| ≈ 0.001) never
    // amplify noise into a discontinuity in `vis` / `w_cliff` / height `z`.
    let vis = (-s.qy / (qn + 0.0025)).clamp(-1.0, 1.0);
    let south = smoothstep((vis - 0.08) / 0.24);
    // Factorio-style cliffiness gate: low noise = natural gap / pass (no cliff).
    let gate = smoothstep((s.cliffiness - 0.22) / 0.16);
    let crisp = (south * gate).max(if s.lip > 0.45 { 1.0 } else { 0.0 });
    // Hidden north / E-W edges widen into a broad shoulder (34 px for a single tier,
    // growing with the cluster) so paper-thin side walls and back-wall slivers vanish.
    let w_side = (W_SIDE_MIN + (W_SIDE_MAX - W_SIDE_MIN) * (m - 1.0)).min(96.0);
    let w_cliff = CLIFF_W + (w_side - CLIFF_W) * (1.0 - crisp);
    // Decisive soft-hill/geology mask: either a true crisp cliff or a wide rolling hill.
    // Soft hills scale with the cluster so multi-tier soft slopes stay walkable; the
    // width is capped by twice the contour clamp so the full tier step resolves.
    let w_soft = (SOFT_W * m).min(2.0 * DIST_CLAMP - 8.0);
    let mut w = w_cliff + (w_soft - w_cliff) * s.soft.clamp(0.0, 1.0);
    // Clean river valley slopes: non-lip valleys widen transitions smoothly to
    // 28 px per clustered tier (capped by the contour clamp).
    if s.gorge > 0.15 {
        let g = smoothstep((s.gorge - 0.15) / 0.25);
        let w_gorge = (28.0 * m).min(2.0 * DIST_CLAMP - 8.0);
        let target = w.max(w_gorge);
        w += (target - w) * g;
    }
    let ramp = ramp_mask_of(s);
    if ramp <= 0.0 {
        return w;
    }
    // Ramps widen cliff transitions to the ramp width. On soft slopes the hill is
    // already walkable, so the ramp term fades out with the soft weight and trails
    // simply pass over the hill (no trail-side ridge in soft regions).
    let w_ramp = (RAMP_W * m).min(RAMP_CAP);
    // River channels cut through ramps: keep the ramp widening out of active river
    // water (`river` is `0` at the centreline, `1` at the bank), so waterfall lips
    // stay crisp cliff drops. Banks at `river >= 0.90` keep 100 % ramp width.
    let dry_river = smoothstep((s.river - 0.55) / 0.35);
    // Gate small cut crossings by contour-approach alignment: a trail brushing
    // parallel to a cliff must not sieve the wall into a razor-thin partial cut. A
    // 0.42 floor keeps the trail core itself a walkable groove. Tall multi-tier
    // clusters keep the full stable ramp width — their many partially-active thresholds
    // would otherwise ripple the height at every gate change along the cut.
    let gate_ramp = if m > 2.2 {
        1.0
    } else {
        let align = smoothstep((s.ramp_align - 0.25) / 0.30);
        align.max(0.42)
    };
    let ramp_eff = ramp * (1.0 - s.soft.clamp(0.0, 1.0)) * dry_river * gate_ramp;
    w + (w_ramp - w) * ramp_eff
}

/// Unclamped tier transition factors `t_k = 0.5 + d_k / w` and the local width `w`.
#[inline]
pub fn tier_profile(s: &Sample) -> ([f32; TIER_COUNT], f32) {
    let w = tier_width(s);
    let inv = 1.0 / w;
    let mut t = [0.0f32; TIER_COUNT];
    for k in 0..TIER_COUNT {
        t[k] = 0.5 + s.d[k] * inv;
    }
    (t, w)
}

/// Continuous world height `z` (px) of a field sample.
#[inline]
pub fn height_of(s: &Sample) -> f32 {
    let (t, _) = tier_profile(s);
    let mut z = s.base + s.gully;
    for k in 0..TIER_COUNT {
        let tk = t[k];
        if tk <= 0.0 {
            continue;
        }
        if tk >= 1.0 {
            z += STEP_PX[k];
        } else {
            z += STEP_PX[k] * (tk * tk * (3.0 - 2.0 * tk));
        }
    }
    z
}

/// Tier index `0..=8` of flat ground from its contour signs.
#[inline]
pub fn tier_of_sample(s: &Sample) -> u8 {
    let mut n = 0u8;
    for k in 0..TIER_COUNT {
        if s.d[k] > 0.0 {
            n += 1;
        }
    }
    n
}

/// Tier index `0..=8` of a height value from the non-uniform step ladder.
#[inline]
pub fn tier_of_z(z: f32) -> u8 {
    let mut t = 0u8;
    while (t as usize) < TIER_COUNT && z >= tier_z(t as usize + 1) {
        t += 1;
    }
    t
}

/// Slope magnitude (px/px) of the field: rolling-hill gradient plus the highland
/// ridge/gully gradient (`gully_grad`) plus all active tier transitions
/// (`TIER_PX · 1.5 · (1 − 4x²) / w` at each transition).
#[inline]
pub fn slope_mag_of(s: &Sample) -> f32 {
    let w = tier_width(s);
    let inv = 1.0 / w;
    let mut sm = s.hgrad + s.gully_grad;
    for k in 0..TIER_COUNT {
        let x = s.d[k] * inv;
        if x > -0.5 && x < 0.5 {
            sm += STEP_PX[k] * 1.5 * (1.0 - 4.0 * x * x) * inv;
        }
    }
    sm
}

/// Standing puddle/pool water is intentionally disabled (zero random oval pond spam!);
/// real water lives in the contiguous ocean, rare large inland lakes (`coast > 0`), and
/// true downhill branching rivers (`river < 0.96`) from [`MacroWorld`].
#[inline]
pub fn is_pool_water(_biome: Biome, _s: &Sample) -> bool {
    false
}

/// True when a field sample is covered by open water (ocean, rare lake, or real river).
#[inline]
pub fn is_water(_biome: Biome, s: &Sample) -> bool {
    s.coast > 0.0 || s.river < 0.96
}

/// True when a field sample is part of a sandy beach margin beside coastal water.
#[inline]
pub fn is_beach(s: &Sample) -> bool {
    s.coast <= 0.0 && s.coast > -0.078
}

/// True when some tier transition is partially active at this sample (`t ∈ (lo, hi)`).
#[inline]
pub fn in_transition(s: &Sample, lo: f32, hi: f32) -> bool {
    // Soft rolling hills are not cliff transitions: props, spawn gating and reach
    // digests treat them as ordinary walkable slope. Wide hidden side/back shoulders
    // and gorge slopes likewise; only narrow cliffs and explicit trail-ramp cuts keep
    // the transition flag.
    if s.soft > 0.02 {
        return false;
    }
    if ramp_mask_of(s) <= 0.004 && tier_width(s) > 14.0 {
        return false;
    }
    let (t, _) = tier_profile(s);
    for k in 0..TIER_COUNT {
        if t[k] > lo && t[k] < hi {
            return true;
        }
    }
    false
}

/// True when `s` lies on a **crisp cliff face** or waterfall lip: the structural walls
/// the walker treats as unclimbable regardless of local gradient.
///
/// A crisp transition has effective width `tier_width <= CRISP_CLIFF_W` (`CLIFF_W` on
/// visible south-facing walls and lip knickpoints) with an active tier band
/// `|d_k| < w/2` covering the sample. Hidden north/E-W shoulders, trail ramps, soft-hill
/// blends and gorge slopes widen beyond that; the mover walks them as slopes up to its
/// continuous [`crate::movement::WALK_SLOPE_MAX`] allowance. Cliffness is therefore a
/// structural property of the generated terrain, not a raw-gradient threshold — smooth
/// banks and ramp shoulders can never turn into invisible walls.
#[inline]
pub fn is_cliff_sample(s: &Sample) -> bool {
    // Waterfall / knickpoint lips stay crisp walls even inside soft-slope geology.
    if s.lip > 0.45 && s.river < 1.15 {
        return true;
    }
    let w = tier_width(s);
    if w > CRISP_CLIFF_W {
        return false;
    }
    let half = w * 0.5;
    s.d.iter().any(|d| d.abs() < half)
}

// ============================================================================
// Lattice nodes
// ============================================================================

/// Build the field samples of a node lattice region `i0..i0+nx, j0..j0+ny` (node
/// `(i, j)` sits at world `(i·LATTICE, j·LATTICE)`).
/// Geology-style weights at warped world `(wx, wy)`: `(soft, smooth)` in `0..=1`.
///
/// * `soft` selects **soft-slope** belts (~1000 px regions): tier transitions widen to
///   [`SOFT_W`] px so cliffs become smooth walkable rolling hills with no wall art.
/// * `smooth` selects **smooth-cliff** regions inside cliff terrain (~900 px regions):
///   seamsless sculpted rock faces instead of chunky boulder walls.
///
/// Both selectors are domain-warped perlin fields with soft bands (the weight ramps
/// over ~0.16–0.18 perlin units ≈ 60–150 px), so regions blend seamlessly instead of
/// switching on a hard line. Weight `0` = pure cliff/boulder geology.
#[inline]
pub(crate) fn style_weights(seeds: &Seeds, wx: f32, wy: f32) -> (f32, f32) {
    // Domain warp (~140 px) bends the region outlines organically.
    let wxs = wx
        + 150.0 * perlin2(seeds.geo_warp, wx * 0.00105 + 2.3, wy * 0.00088 - 4.7);
    let wys = wy
        + 145.0 * perlin2(seeds.geo_warp2, wx * 0.00097 + 8.1, wy * 0.00112 + 3.9);
    let soft_sel = perlin2(seeds.geo_soft, wxs * STYLE_SOFT_FREQ + 3.7, wys * 0.00108 - 5.1);
    let soft = smoothstep((soft_sel - STYLE_SOFT_LEVEL) / STYLE_SOFT_BAND);
    let smooth_sel = perlin2(
        seeds.geo_smooth,
        wxs * STYLE_SMOOTH_FREQ_X - 6.3,
        wys * STYLE_SMOOTH_FREQ_Y + 2.9,
    );
    let smooth = smoothstep((smooth_sel - STYLE_SMOOTH_LEVEL) / STYLE_SMOOTH_BAND);
    (soft, smooth)
}

/// [`style_weights`] at un-warped world `(x, y)` (for the painter / diagnostics).
#[inline]
pub(crate) fn style_weights_world(seeds: &Seeds, x: f32, y: f32) -> (f32, f32) {
    let (wx, wy) = land_warp(seeds, x, y);
    style_weights(seeds, wx, wy)
}

/// Soft-slope weight also fades out toward the highest summits: soft regions are
/// rolling grass/earth hills and stop below the alpine summit ring (`h_s` ≈ 0.62–0.74),
/// so every world keeps its flat tier-8 snow/rock summit plateau.
#[inline]
fn soft_summit_fade(h_s: f32) -> f32 {
    1.0 - smoothstep((h_s - 0.62) / 0.12)
}

/// Smooth macro biome elevation overlay `0..=1`: highland/snow biomes are classified
/// from the continuous, valley-carved continental elevation rather than from the
/// terraced tier coordinate `Q`. The old `(Q − 3) / 2.2` jumped discontinuously at
/// every mesa and mountain cliff, so mesa tops and cliff rims flipped the biome label
/// (and palette) within a stride — the main source of "biomes change too fast".
/// Mountain biomes now emerge over broad high-ground zones; flat-topped mesas on the
/// lowland plains stay in their lowland biome and share its floor art.
#[inline]
fn bio_elevation(seeds: &Seeds, wx: f32, wy: f32, he: f32, valley: f32) -> f32 {
    let h = (he * (1.0 - valley * 0.85)).clamp(0.0, 1.0);
    let base = smoothstep((h - 0.50) / 0.25);
    let drift = perlin2(seeds.elev_drift, wx * 0.00125 + 3.0, wy * 0.00105 - 7.0);
    (base + 0.05 * drift).clamp(0.0, 1.0)
}

// ============================================================================
// Tier-coordinate grammar (3-field Minecraft-1.18-style driver)
// ============================================================================

/// Control knots over continentalness `C` (= macro elevation `he`), 13 points. The
/// tight pairs (width 0.0008 in C) fuse the four tier bands into crisp multi-tier
/// mountain cliffs; the wide spans between them keep foothills and benches expansive.
const C_KNOTS: [f32; 13] = [
    0.0, 0.06, 0.14, 0.24, 0.30, 0.3008, 0.40, 0.4008, 0.52, 0.5208, 0.82, 0.8208, 1.0,
];
/// Base continental rise in tier units (monotone PCHIP): a 2.45-tier foot cliff at
/// C ≈ 0.30, a 2-tier bench step at 0.40, a 3-tier massif cliff at 0.52 and a 1-tier
/// summit step at 0.82 (cumulative ≈ 8.6 tier units at C = 1).
const BASE_KNOTS: [f32; 13] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 2.45, 2.50, 4.50, 4.55, 7.55, 7.60, 8.60, 8.75,
];
/// Uplift added on craggy (low-erosion) high ground (kept near zero below C = 0.82 so
/// the tier bands stay crisp; grows into the summit massifs).
const UPLIFT_KNOTS: [f32; 13] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.08, 0.08, 0.38,
];
/// Peaks & Valleys jaggedness amplitude (small below the summit band).
const JAG_KNOTS: [f32; 13] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.10, 0.10, 0.72,
];
/// Erosion knots: high erosion = flat plains, low erosion = craggy mountains.
const E_KNOTS: [f32; 7] = [0.0, 0.18, 0.36, 0.52, 0.68, 0.84, 1.0];
/// Relief multiplier over erosion (1.06 at craggy → 0.08 at very flat).
const RELIEF_KNOTS: [f32; 7] = [1.10, 1.05, 0.95, 0.75, 0.50, 0.28, 0.14];

/// Fritsch–Carlson monotone cubic Hermite (PCHIP) interpolation over sorted knots.
#[inline]
fn pchip(x: f32, xs: &[f32], ys: &[f32]) -> f32 {
    let n = xs.len();
    if x <= xs[0] {
        return ys[0];
    }
    if x >= xs[n - 1] {
        return ys[n - 1];
    }
    let mut m = [0.0f32; 13];
    for k in 0..n {
        if k == 0 {
            m[k] = (ys[1] - ys[0]) / (xs[1] - xs[0]);
        } else if k == n - 1 {
            m[k] = (ys[n - 1] - ys[n - 2]) / (xs[n - 1] - xs[n - 2]);
        } else {
            let d0 = (ys[k] - ys[k - 1]) / (xs[k] - xs[k - 1]);
            let d1 = (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k]);
            if d0 * d1 <= 0.0 {
                m[k] = 0.0;
            } else {
                let h0 = xs[k] - xs[k - 1];
                let h1 = xs[k + 1] - xs[k];
                let w1 = 2.0 * h1 + h0;
                let w2 = h1 + 2.0 * h0;
                m[k] = (w1 + w2) / (w1 / d0 + w2 / d1);
            }
        }
    }
    let mut i = 0usize;
    while i + 2 < n && x > xs[i + 1] {
        i += 1;
    }
    let h = xs[i + 1] - xs[i];
    let t = ((x - xs[i]) / h).clamp(0.0, 1.0);
    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    let y = h00 * ys[i] + h10 * h * m[i] + h01 * ys[i + 1] + h11 * h * m[i + 1];
    y.clamp(ys[i].min(ys[i + 1]), ys[i].max(ys[i + 1]))
}

/// 4-octave derivative-warped Swiss ridged turbulence (`0..=1`). Each octave's sample
/// point is warped along the previous gradient, so ridges curl organically instead of
/// looking like straight fractal creases. First wavelength 260 px (finest 32.5 px),
/// safely above the 4 px lattice Nyquist limit.
fn swiss_ridged(seed: u64, x: f32, y: f32) -> f32 {
    let mut px = x;
    let mut py = y;
    let mut freq = 1.0 / 260.0;
    let mut amp = 1.0f32;
    let mut sum = 0.0f32;
    let mut norm = 0.0f32;
    for o in 0..4 {
        let s = seed ^ 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(o as u64 + 1);
        let (n, dx, dy) = perlin2_d(s, px * freq + 1.7 * o as f32, py * freq - 2.3 * o as f32);
        // Derivative warp: shift the next octave along the gradient, ∝ wavelength.
        let w = 0.14 / freq;
        px += -dy * w;
        py += dx * w;
        let ridge = 1.0 - n.abs();
        let r = ridge * ridge;
        sum += amp * r;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Decisive soft-hill vs cliff geology mask: high-erosion ground without resistant
/// caprock becomes true rolling hills (wide, walkable tier transitions); everything
/// else is crisp cliff terrain. The narrow transition band keeps regions cleanly one
/// or the other instead of sweeping a soft weight across intermediate widths.
#[inline]
fn decisive_soft(soft_base: f32, er: f32, caprock: f32) -> f32 {
    // Blend the coherent macro soft-slope geology field with a gentle erosion /
    // caprock bias so BOTH flat land and steeper cliff transitions share coherent
    // ~35% soft rolling hills while erodible ground still leans softer.
    (soft_base + 0.14 * (er - 0.41) - 0.06 * (caprock - 0.43)).clamp(0.0, 1.0)
}

/// Raw tier coordinate `Q` of one world point: a Minecraft-1.18-style 3-field driver
/// (`C = he`, `E = er`, `PV = pv`) through Fritsch–Carlson monotone splines, plus
/// Swiss ridged turbulence, long-wavelength ring-break noise, arid caprock/strata
/// mesas and a bounded river-valley carve. Shared by [`build_nodes`],
/// [`SmoothTerrain::land_q`] and [`SmoothTerrain::probe_at`].
#[allow(clippy::too_many_arguments)]
#[inline]
fn terrain_q(
    seeds: &Seeds,
    x: f32,
    y: f32,
    wx: f32,
    wy: f32,
    he: f32,
    er: f32,
    valley: f32,
    pv: f32,
    caprock: f32,
    strata: f32,
    moist: f32,
) -> f32 {
    if he <= 0.08 {
        return 0.0;
    }
    let c = he.clamp(0.0, 1.0);
    let e = er.clamp(0.0, 1.0);
    let relief = pchip(e, &E_KNOTS, &RELIEF_KNOTS);
    let v = valley.clamp(0.0, 1.0);
    let vd = 1.0 - 0.72 * v;
    // Compute ridge & ring-break noise first so we can domain-perturb continentalness
    // `c` before the steep `BASE_KNOTS` transitions (curves cliff contours organically
    // laterally instead of leaving straight parallel bars along raw `he` iso-lines).
    let ridge = swiss_ridged(seeds.swiss, x, y);
    // Long-wavelength ring-break noise (238 px + 125 px wavelengths, both ≥ 120 px).
    let ring = 0.58 * perlin2(seeds.ring1, x * 0.0042 + 1.7, y * 0.0036 - 4.2)
        + 0.30 * perlin2(seeds.ring2, x * 0.0079 - 2.6, y * 0.0085 + 3.1);
    let warp_gate = smoothstep((c - 0.20) / 0.14);
    let dc = (0.048 * (ridge - 0.45) + 0.036 * ring) * (0.45 + 0.55 * relief) * warp_gate * vd;
    let c_eff = (c + dc).clamp(0.0, 1.0);

    let base = pchip(c_eff, &C_KNOTS, &BASE_KNOTS);
    let uplift = pchip(c_eff, &C_KNOTS, &UPLIFT_KNOTS);
    let jag = pchip(c_eff, &C_KNOTS, &JAG_KNOTS);
    let peak = pv.clamp(0.0, 1.0).powf(1.35);
    let mut q = base + relief * (uplift + jag * peak);

    // Keep additive ridge/ring modulation for organic relief across benches & valleys.
    q += (ridge - 0.45) * 1.05 * (0.30 + 0.70 * relief) * vd;
    q += ring * 0.58 * (0.30 + 0.70 * relief) * (1.0 - 0.5 * v);

    // Aridity + caprock + shared regional strata gated mesas: ONLY in dry low-moisture
    // regions (zero mesas in lush meadow / rainforest), 1–2 tier caprock steps with a
    // rare 3-tier monolith and a broad talus skirt apron around the base.
    let dry = 1.0 - smoothstep((moist - 0.34) / 0.20);
    let lowland = 1.0 - smoothstep((c - 0.30) / 0.12);
    if dry > 0.002 && lowland > 0.002 {
        let cap = smoothstep((caprock - 0.50) / 0.14);
        if cap > 0.002 {
            let mask = perlin2(seeds.mesa_mask, wx * 0.00095 + 9.2, wy * 0.00115 - 4.3)
                + 0.42 * perlin2(seeds.mesa_mask ^ 0x55AA, wx * 0.0023 + 1.1, wy * 0.0020 - 3.3);
            let th = 0.10;
            let apron = smoothstep((mask - (th - 0.18)) / 0.18);
            let plateau = smoothstep((mask - th) / 0.005);
            let st = strata.clamp(0.0, 1.0);
            let step = if st > 0.86 {
                3.0
            } else if st > 0.36 {
                2.0
            } else {
                1.0
            };
            let g = dry * cap * lowland;
            q = q.max(0.0) + step * g * (0.30 * apron + 0.70 * plateau);
        }
    }

    // Bounded river-valley carve (in tier units): never multiplies the elevation.
    let q_base = q.max(0.0);
    let depth_tiers = (0.55 + 2.05 * (1.0 - e)).min(2.9);
    let coast_fade = smoothstep((he - 0.06) / 0.10);
    let carve = depth_tiers * v.powf(1.25) * coast_fade;
    (q_base - carve).clamp(0.0, 9.0)
}

/// Region-aware hydrology view over a world rect. A grid normally lies inside one
/// macro region, in which case every lookup only subtracts the region offset. Grids
/// that cross a region seam route each point to its own region; the seam core is
/// identical deep ocean on both sides, so the results stay continuous.
pub(crate) struct HydroGrid<'a> {
    terrain: &'a SmoothTerrain,
    regions: Vec<(i32, i32, Arc<MacroWorld>)>,
    fast: Option<(Arc<MacroWorld>, f32, f32)>,
}

impl<'a> HydroGrid<'a> {
    pub(crate) fn new(terrain: &'a SmoothTerrain, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let (rx0, ry0) = region_of(x0, y0);
        let (rx1, ry1) = region_of(x1, y1);
        if rx0 == rx1 && ry0 == ry1 {
            let hydro = terrain.region_hydro(rx0, ry0);
            return Self {
                terrain,
                regions: Vec::new(),
                fast: Some((hydro, rx0 as f32 * REGION_SPAN, ry0 as f32 * REGION_SPAN)),
            };
        }
        let mut regions = Vec::with_capacity(((rx1 - rx0 + 1) * (ry1 - ry0 + 1)) as usize);
        for ry in ry0..=ry1 {
            for rx in rx0..=rx1 {
                regions.push((rx, ry, terrain.region_hydro(rx, ry)));
            }
        }
        Self {
            terrain,
            regions,
            fast: None,
        }
    }

    /// Resolve the macro region containing `(x, y)` and the region-local coordinates.
    /// The grid's rect always lies inside its prebuilt regions, so this never allocates
    /// or locks.
    #[inline]
    pub(crate) fn pick_ref(&self, x: f32, y: f32) -> (&MacroWorld, f32, f32) {
        if let Some((hydro, ox, oy)) = &self.fast {
            return (hydro.as_ref(), x - ox, y - oy);
        }
        let (rx, ry) = region_of(x, y);
        for (rix, riy, hydro) in &self.regions {
            if *rix == rx && *riy == ry {
                return (
                    hydro.as_ref(),
                    x - rx as f32 * REGION_SPAN,
                    y - ry as f32 * REGION_SPAN,
                );
            }
        }
        // Unreachable for a grid built from this rect; fall back to the first region.
        let (rix, riy, hydro) = &self.regions[0];
        (
            hydro.as_ref(),
            x - *rix as f32 * REGION_SPAN,
            y - *riy as f32 * REGION_SPAN,
        )
    }

    /// Coupled climate at `(x, y)` using a pre-fetched region view and elevation /
    /// valley inputs (avoids repeated region lookups in `build_nodes`).
    #[inline]
    pub(crate) fn climate_at_in(
        &self,
        h: &MacroWorld,
        lx: f32,
        ly: f32,
        x: f32,
        y: f32,
        he: f32,
        valley: f32,
    ) -> (f32, f32) {
        climate_core(
            &self.terrain.seeds,
            h,
            lx,
            ly,
            x,
            y,
            he,
            valley,
            h.river_dist_at(lx, ly),
        )
    }

    #[inline]
    fn climate_at(&self, x: f32, y: f32) -> (f32, f32) {
        let (h, lx, ly) = self.pick_ref(x, y);
        let he = h.elev_at(lx, ly);
        let valley = h.valley_at(lx, ly);
        climate_core(
            &self.terrain.seeds,
            h,
            lx,
            ly,
            x,
            y,
            he,
            valley,
            h.river_dist_at(lx, ly),
        )
    }
}

/// Morphological cleanup of the raw tier coordinate on the halo grid: for every tier
/// `k`, drop isolated 1-cell specks and 1-cell-wide pinch blades out of the binary
/// plateau mask `Q >= k` (three passes). This removes floating partial-height wall
/// shards before the contour splat ever sees them.
fn clean_q_plateaus(q: &mut [f32], eni: usize, enj: usize) {
    let mut buf = vec![0.0f32; q.len()];
    for _ in 0..3 {
        buf.copy_from_slice(q);
        for j in 1..enj - 1 {
            for i in 1..eni - 1 {
                let idx = j * eni + i;
                let v = q[idx];
                if v <= 0.0 {
                    continue;
                }
                let kmax = (v.floor() as usize).min(TIER_COUNT);
                let mut new_v = v;
                for k in (1..=kmax).rev() {
                    let level = k as f32;
                    if v < level {
                        continue;
                    }
                    let at = |di: i32, dj: i32| -> bool {
                        let ni = (i as i32 + di) as usize;
                        let nj = (j as i32 + dj) as usize;
                        q[nj * eni + ni] >= level
                    };
                    let c4 = at(1, 0) as u32
                        + at(-1, 0) as u32
                        + at(0, 1) as u32
                        + at(0, -1) as u32;
                    let c8 = c4
                        + at(1, 1) as u32
                        + at(1, -1) as u32
                        + at(-1, 1) as u32
                        + at(-1, -1) as u32;
                    // Isolated speck (0 neighbours), dead-end blade tip (1), or a
                    // 1-cell-wide straight pinch (2 opposite 4-neighbours, no diag).
                    if c4 == 0 || c4 == 1 || (c4 == 2 && c8 <= 2) {
                        new_v = new_v.min(level - 0.02);
                    }
                }
                buf[idx] = new_v;
            }
        }
        q.copy_from_slice(&buf);
    }
}

fn build_nodes(
    seeds: &Seeds,
    hydro: &HydroGrid<'_>,
    i0: i32,
    j0: i32,
    nx: usize,
    ny: usize,
    trails: &TrailIndex,
) -> Vec<Sample> {
    let ei0 = i0 - E_HALO as i32;
    let ej0 = j0 - E_HALO as i32;
    let eni = nx + 2 * E_HALO;
    let enj = ny + 2 * E_HALO;
    let lat = LATTICE as f32;

    // 1. Warp + Q on the halo grid driven by the real macro continent: C = elevation,
    //    E = erosion, PV = folded peaks & valleys, coupled aridity moisture, and
    //    caprock + strata for dry-region mesas.
    let mut q = vec![0.0f32; eni * enj];
    let mut wx_a = vec![0.0f32; eni * enj];
    let mut wy_a = vec![0.0f32; eni * enj];
    let mut val_a = vec![0.0f32; eni * enj];
    let mut he_a = vec![0.0f32; eni * enj];
    let mut er_a = vec![0.0f32; eni * enj];
    let mut cap_a = vec![0.0f32; eni * enj];
    let mut cliff_a = vec![0.0f32; eni * enj];
    let mut slope_a = vec![0.0f32; eni * enj];
    let mut wt_a = vec![0.0f32; eni * enj];
    let mut coast_a = vec![0.0f32; eni * enj];
    for jj in 0..enj {
        let y = (ej0 + jj as i32) as f32 * lat;
        let row = jj * eni;
        for ii in 0..eni {
            let x = (ei0 + ii as i32) as f32 * lat;
            let (wx, wy) = land_warp(seeds, x, y);
            wx_a[row + ii] = wx;
            wy_a[row + ii] = wy;
            let (h, lx, ly) = hydro.pick_ref(x, y);
            let he = h.elev_at(lx, ly);
            let er = h.erosion_at(lx, ly);
            let valley = h.valley_at(lx, ly);
            let cap = h.caprock_at(lx, ly);
            // Moisture only gates lowland mesas (`terrain_q`'s lowland mask is zero
            // above he = 0.42 and caprock mask is zero below 0.50), so skip the
            // expensive climate evaluation everywhere else (bit-identical result).
            let moist = if he > 0.08 && he <= 0.42 && cap > 0.50 {
                hydro.climate_at_in(h, lx, ly, x, y, he, valley).1
            } else {
                0.5
            };
            he_a[row + ii] = he;
            er_a[row + ii] = er;
            val_a[row + ii] = valley;
            cliff_a[row + ii] = h.cliffiness_at(lx, ly);
            slope_a[row + ii] = h.slope_at(lx, ly);
            wt_a[row + ii] = h.water_table_at(lx, ly);
            coast_a[row + ii] = h.coast_signed_at(lx, ly);
            let pv = h.pv_at(lx, ly);
            let strata = h.strata_at(lx, ly);
            cap_a[row + ii] = cap;
            q[row + ii] = terrain_q(seeds, x, y, wx, wy, he, er, valley, pv, cap, strata, moist);
        }
    }
    // 1b. Remove isolated 1-cell specks and narrow 1-cell pinch blades from every tier's
    //     binary plateau mask (`Q >= k`) so no floating wall shards survive.
    clean_q_plateaus(&mut q, eni, enj);

    let n = nx * ny;
    let mut nodes: Vec<Sample> = vec![Sample::default(); n];
    let mut d2 = vec![SPLAT_R * SPLAT_R; n];

    // 2. Signed distances to each tier contour.
    for k in 0..TIER_COUNT {
        let level = TIER_THRESHOLDS[k];
        d2.fill(SPLAT_R * SPLAT_R);
        for jj in 0..enj {
            let y = (ej0 + jj as i32) as f32 * lat;
            let row = jj * eni;
            for ii in 0..eni {
                let qa = q[row + ii];
                if ii + 1 < eni {
                    let qb = q[row + ii + 1];
                    if (qa >= level) != (qb >= level) {
                        let frac = ((level - qa) / (qb - qa)).clamp(0.0, 1.0);
                        let xc = ((ei0 + ii as i32) as f32 + frac) * lat;
                        splat_crossing(&mut d2, xc, y, i0, j0, nx, ny);
                    }
                }
                if jj + 1 < enj {
                    let qb = q[row + eni + ii];
                    if (qa >= level) != (qb >= level) {
                        let frac = ((level - qa) / (qb - qa)).clamp(0.0, 1.0);
                        let yc = ((ej0 + jj as i32) as f32 + frac) * lat;
                        let xc = (ei0 + ii as i32) as f32 * lat;
                        splat_crossing(&mut d2, xc, yc, i0, j0, nx, ny);
                    }
                }
            }
        }
        for j in 0..ny {
            let hi_row = (j + E_HALO) * eni + E_HALO;
            let row = j * nx;
            for i in 0..nx {
                let qv = q[hi_row + i];
                let sign = if qv >= level { 1.0 } else { -1.0 };
                let mag = d2[row + i].sqrt().min(DIST_CLAMP);
                nodes[row + i].d[k] = sign * mag;
            }
        }
    }

    // 3. Base, hills, basins, elevation overlay, trail distance, ground texture fields.
    for j in 0..ny {
        let y = (j0 + j as i32) as f32 * lat;
        for i in 0..nx {
            let x = (i0 + i as i32) as f32 * lat;
            let hi = (j + E_HALO) * eni + i + E_HALO;
            let wx = wx_a[hi];
            let wy = wy_a[hi];
            let valley = val_a[hi];
            // Geology style weights (smooth-cliff art) and the raw Q gradient
            // (sun-facing direction for soft-slope hillshade).
            let (soft_old, smooth_w) = style_weights(seeds, wx, wy);
            // Multi-scale smoothed Q gradient (r = 4 and r = 9 lattice cells = 16 / 36 px,
            // 3-tap cross-averaged; well inside E_HALO = 31). Because `BASE_KNOTS` cliffs
            // are near-step functions, a 2-cell central difference collapses to ±0.005
            // noise 8 px from the wall, flipping `tier_width` violently between 3 and 96 px.
            let g_at = |r: usize| -> (f32, f32) {
                let rs = r * eni;
                let dx = ((q[hi + r] + q[hi + r - rs] + q[hi + r + rs])
                    - (q[hi - r] + q[hi - r - rs] + q[hi - r + rs]))
                    / (6.0 * r as f32 * lat);
                let dy = ((q[hi + rs] + q[hi + rs - r] + q[hi + rs + r])
                    - (q[hi - rs] + q[hi - rs - r] + q[hi - rs + r]))
                    / (6.0 * r as f32 * lat);
                (dx, dy)
            };
            let (dx1, dy1) = g_at(4);
            let (dx2, dy2) = g_at(9);
            let qgx = 0.45 * dx1 + 0.55 * dx2;
            let qgy = 0.45 * dy1 + 0.55 * dy2;

            let he = he_a[hi];
            let er = er_a[hi];
            let cap = cap_a[hi];
            let hm = perlin2(seeds.hill_mask, wx * 0.00038 + 7.1, wy * 0.00048 - 3.4);
            let hill_mask = smoothstep((hm - 0.14) / 0.30);
            let (h1, h1x, h1y) = perlin2_d(seeds.hill_dome, wx * 0.0052 + 1.7, wy * 0.0044 - 2.9);
            let h2 = perlin2(seeds.hill_small, wx * 0.0115 - 4.2, wy * 0.0096 + 3.3);
            let raw = (0.46 + 0.86 * h1 + 0.16 * h2).clamp(0.0, 1.0);

            let bm = perlin2(seeds.basin, wx * 0.00050 + 4.7, wy * 0.00068 - 8.2);
            let basin = smoothstep((bm - 0.16) / 0.14);

            // Contiguous macro coastline & rare deep inland lakes (zero puddle spam!).
            // Hills/basins fade with the *smooth* macro height `h` (not the terraced q),
            // so a ramp across a tier band stays walkable: the tier drop is spread over
            // the ramp width and the hill base fades gently over hundreds of px.
            let h_s = (he * (1.0 - valley * 0.85)).clamp(0.0, 1.0);
            let low = 1.0 - smoothstep((h_s - 0.10) / 0.42);
            let coast = coast_a[hi];
            let beach_flat = if coast > -0.14 {
                1.0 - smoothstep((coast + 0.14) / 0.10)
            } else {
                1.0
            };

            let gate = low * (1.0 - basin) * hill_mask * beach_flat;
            let ga = HILL_AMP * gate * 0.86;
            let gx = ga * h1x * 0.0052;
            let gy = ga * h1y * 0.0044;
            let hgrad = (gx * gx + gy * gy).sqrt();
            let hshade = 0.55 * gx - 0.68 * gy;
            let hill = HILL_AMP * gate * raw;
            let dip = -BASIN_DIP * basin * low;
            let micro = (0.48 * perlin2(seeds.micro1, wx * 0.021 - 1.3, wy * 0.024 + 5.9)
                + 0.18 * perlin2(seeds.micro2, wx * 0.062 + 3.7, wy * 0.071 - 2.1))
                * beach_flat;
            // Keep open sea/beach calm & flat near z ≈ 1.4 px.
            let base = if coast > 0.0 {
                (1.4 - coast * 2.5).max(0.2)
            } else {
                (PLAIN_BASE + micro + low * (hill + dip)).max(0.15)
            };

            // Real downhill branching river network from D8 flow accumulation (`MacroWorld`).
            let (h, lx, ly) = hydro.pick_ref(x, y);
            let rv = h.river_at(lx, ly);
            let river = rv.norm.min(4.0);
            let flow_x = rv.fx;
            let flow_y = rv.fy;

            // Zero oval pond spam — marsh dampness stays subtle ground shading only.
            let pool = 0.0;

            // Smooth continental biome elevation (never the terraced tier height):
            // mesa tops and cliff rims no longer snap to highland/snow at the wall.
            let elev = bio_elevation(seeds, wx, wy, he, valley);

            let (trail, ttx, tty) = trails.dist_and_dir(x, y);
            let ramp = ramp_mask_world(seeds, x, y, trail);
            let ramp_w = ramp_half_world(seeds, x, y) - trail;
            // Contour-approach alignment: only trails that actually cross the contours
            // get a widened ramp cut.
            let qn = (qgx * qgx + qgy * qgy).sqrt();
            let ramp_align = if trail < TRAIL_MAX_D && qn > 1e-6 {
                ((ttx * qgx + tty * qgy) / qn).abs().clamp(0.0, 1.0)
            } else {
                0.0
            };

            let cluster = 0.78 * perlin2(seeds.cluster1, wx * 0.0068 + 4.4, wy * 0.0082 - 6.6)
                + 0.32 * perlin2(seeds.cluster2, wx * 0.017 - 2.8, wy * 0.020 + 1.9);
            let pat = 0.85 * perlin2(seeds.pat1, wx * 0.019 + 8.8, wy * 0.023 - 3.1)
                + 0.28 * perlin2(seeds.pat2, wx * 0.045 - 6.2, wy * 0.052 + 4.5);

            let soft = decisive_soft(soft_old, er, cap) * soft_summit_fade(h_s);
            let s = &mut nodes[j * nx + i];
            s.base = base;
            s.hshade = hshade;
            s.hgrad = hgrad;
            s.elev = elev;
            s.trail = trail;
            s.ramp = ramp;
            s.ramp_w = ramp_w;
            s.cluster = cluster;
            s.pat = pat;
            s.coast = coast;
            s.river = river;
            s.flow_x = flow_x;
            s.flow_y = flow_y;
            s.pool = pool;
            s.soft = soft;
            s.smooth = smooth_w;
            s.qx = qgx;
            s.qy = qgy;
            s.half_w = rv.half_w;
            s.rdist = rv.dist;
            s.valley = valley;
            s.sediment = h.sediment_at(lx, ly);
            s.cliffiness = cliff_a[hi];
            s.gorge = valley;
            s.lip = h.lip_at(lx, ly);
            s.water_table = wt_a[hi];
            s.slope_macro = slope_a[hi];
            s.ramp_align = ramp_align;

            // Highland ridge/gully detail (`gully_fbm`): only on highland / mountain
            // benches, faded out on soft slopes, trail/ramp corridors, any active tier
            // transition or cliff lip, beaches/open water and river channels.
            if he > 0.24 {
                let w = tier_width(s);
                let mut min_d = DIST_CLAMP;
                for k in 0..TIER_COUNT {
                    min_d = min_d.min(s.d[k].abs());
                }
                // Ramp in over 6..=14 px beyond every transition edge (`0.5 * w`).
                let cliff_fade = smoothstep((min_d - 0.5 * w - 6.0) / 8.0);
                let high_fade = smoothstep((he - 0.24) / 0.08);
                let soft_fade = (1.0 - soft).clamp(0.0, 1.0);
                // Protect the whole effective ramp mask (meandered corridor + clustered
                // multi-tier taper), the same weight `tier_width` widens transitions with.
                let ramp_fade = (1.0 - ramp_mask_of(s)).clamp(0.0, 1.0);
                // Inland only: `coast >= -0.02` is beach / open water.
                let coast_fade = smoothstep((-0.02 - coast) / 0.06);
                // Dry ground only: `river <= 1.0` is the channel/bank. The norm ramp is
                // widened and gated by absolute distance so narrow headwater trickles
                // still get a gentle fade that never aliases the lattice.
                let river_fade = smoothstep((river - 1.05) / 0.9)
                    .min(smoothstep((rv.dist - 5.0) / 20.0));
                // Keep gully off very low ground so `z` can never dip below 0.
                let base_fade = smoothstep((base - 1.2) / 1.4);
                let mask = high_fade
                    * soft_fade
                    * ramp_fade
                    * cliff_fade
                    * coast_fade
                    * river_fade
                    * base_fade;
                if mask > 0.0 {
                    let (gv, gdx, gdy) =
                        gully_fbm(seeds.gully, x, y, GULLY_FX, GULLY_FY, GULLY_OCTAVES);
                    s.gully = gv * GULLY_AMP * mask;
                    // Slope contribution: the analytic ridge/gully gradient faded by
                    // the same mask (mirrors how `hgrad` carries the hill gradient;
                    // slow base/mask falloffs stay outside `slope_mag_of`).
                    let g_mag = (gdx * gdx + gdy * gdy).sqrt();
                    s.gully_grad = GULLY_AMP * mask * g_mag;
                }
            }
        }
    }
    nodes
}

/// Record the distance from a contour crossing at `(xc, yc)` into the node grid
/// (only nodes within [`SPLAT_R`]).
#[inline]
fn splat_crossing(d2: &mut [f32], xc: f32, yc: f32, i0: i32, j0: i32, nx: usize, ny: usize) {
    let lat = LATTICE as f32;
    let li = (((xc - SPLAT_R) / lat).ceil() as i32 - i0).max(0);
    let hi = (((xc + SPLAT_R) / lat).floor() as i32 - i0).min(nx as i32 - 1);
    let lj = (((yc - SPLAT_R) / lat).ceil() as i32 - j0).max(0);
    let hj = (((yc + SPLAT_R) / lat).floor() as i32 - j0).min(ny as i32 - 1);
    if li > hi || lj > hj {
        return;
    }
    let r2 = SPLAT_R * SPLAT_R;
    for j in lj..=hj {
        let dy = (j0 + j) as f32 * lat - yc;
        let dy2 = dy * dy;
        if dy2 >= r2 {
            continue;
        }
        let row = j as usize * nx;
        let x_base = (i0 + li) as f32 * lat - xc;
        for i in li..=hi {
            let dx = x_base + (i - li) as f32 * lat;
            let dd = dx * dx + dy2;
            let idx = row + i as usize;
            d2[idx] = d2[idx].min(dd);
        }
    }
}

/// Regular lattice of field samples covering a world rect, with bilinear queries.
pub struct NodeGrid {
    i0: i32,
    j0: i32,
    nx: usize,
    ny: usize,
    nodes: Vec<Sample>,
}

impl NodeGrid {
    /// Build a node grid covering the world rect `[x0, y0, x1, y1]` (its own trail
    /// index is built internally; prefer [`NodeGrid::new_with_trails`] to share one).
    pub fn new(terrain: &SmoothTerrain, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let lat = LATTICE as f32;
        let trails = TrailIndex::build(terrain, x0 - lat, y0 - lat, x1 + lat, y1 + lat);
        Self::new_with_trails(terrain, x0, y0, x1, y1, &trails)
    }

    /// Build a node grid covering `[x0, y0, x1, y1]` using a prebuilt trail index.
    pub fn new_with_trails(
        terrain: &SmoothTerrain,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        trails: &TrailIndex,
    ) -> Self {
        let lat = LATTICE as f32;
        let i0 = (x0 / lat).floor() as i32;
        let j0 = (y0 / lat).floor() as i32;
        let i1 = (x1 / lat).floor() as i32 + 1;
        let j1 = (y1 / lat).floor() as i32 + 1;
        let nx = (i1 - i0 + 1) as usize;
        let ny = (j1 - j0 + 1) as usize;
        // Hydration bounds: every lattice point `build_nodes` samples, including the
        // E_HALO-wide contour-splat halo around the rect.
        let hx0 = (i0 - E_HALO as i32) as f32 * lat;
        let hx1 = (i0 + nx as i32 + E_HALO as i32 - 1) as f32 * lat;
        let hy0 = (j0 - E_HALO as i32) as f32 * lat;
        let hy1 = (j0 + ny as i32 + E_HALO as i32 - 1) as f32 * lat;
        let hydro = HydroGrid::new(terrain, hx0, hy0, hx1, hy1);
        let nodes = build_nodes(&terrain.seeds, &hydro, i0, j0, nx, ny, trails);
        NodeGrid {
            i0,
            j0,
            nx,
            ny,
            nodes,
        }
    }

    /// Lattice node at integer lattice coordinates `(i, j)`.
    #[inline]
    pub fn node(&self, i: i32, j: i32) -> &Sample {
        &self.nodes[(j - self.j0) as usize * self.nx + (i - self.i0) as usize]
    }

    /// Bilinear field sample at world `(x, y)`.
    #[inline]
    pub fn sample_xy(&self, x: f32, y: f32) -> Sample {
        let lat = LATTICE as f32;
        let gx = x / lat - self.i0 as f32;
        let gy = y / lat - self.j0 as f32;
        let i = (gx.floor() as isize).clamp(0, self.nx as isize - 2) as usize;
        let j = (gy.floor() as isize).clamp(0, self.ny as isize - 2) as usize;
        let fx = (gx - i as f32).clamp(0.0, 1.0);
        let fy = (gy - j as f32).clamp(0.0, 1.0);
        let row = j * self.nx + i;
        bilinear_sample(
            &self.nodes[row],
            &self.nodes[row + 1],
            &self.nodes[row + self.nx],
            &self.nodes[row + self.nx + 1],
            fx,
            fy,
        )
    }

    /// Height (px) at world `(x, y)` from this grid.
    #[inline]
    pub fn height_at(&self, x: f32, y: f32) -> f32 {
        height_of(&self.sample_xy(x, y))
    }
}

// ============================================================================
// Climate
// ============================================================================

/// Chebyshev radius from the origin where the origin region's linear climate belts
/// hand over to the infinite low-frequency belts. The falloff seam guarantees region
/// (0, 0) land cannot extend past 4654 px and the next region's land cannot start
/// before 5586 px, so this band sits entirely in ocean: the starting continent's
/// biome layout is untouched and new land always uses the infinite climate.
const CLIMATE_INFINITE_START: f32 = 4700.0;
const CLIMATE_INFINITE_END: f32 = 5550.0;

/// Quantile calibration remap: raw value `v` (0..1) whose `q_lo` / `q_hi` quantiles
/// are mapped onto `out_lo` / `out_hi` (piecewise linear, clamped).
#[inline]
fn quantile_remap(v: f32, q_lo: f32, q_hi: f32, out_lo: f32, out_hi: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    let r = if v <= q_lo {
        if q_lo <= 1e-5 {
            out_lo
        } else {
            out_lo * v / q_lo
        }
    } else if v <= q_hi {
        out_lo + (out_hi - out_lo) * (v - q_lo) / (q_hi - q_lo).max(1e-5)
    } else {
        out_hi + (1.0 - out_hi) * (v - q_hi) / (1.0 - q_hi).max(1e-5)
    };
    r.clamp(0.0, 1.0)
}

/// Coupled climate at world `(x, y)` inside macro region `h` at region-local
/// `(lx, ly)`: returns quantile-calibrated `(temperature, moisture)` in `0..=1`.
///
/// * **Temperature** — potential temperature from the continental belt (origin linear
///   tilt / infinite low-frequency noise) converted to °C, lapse cooling, maritime
///   moderation from the chamfer coast distance, and a small low-frequency drift, then
///   calibrated with the region's land-only temperature quantiles.
/// * **Moisture** — Holdridge aridity index from quantile-calibrated precipitation and
///   PET, plus a coastal moderation, a narrow 160 px riparian strip and the river
///   valley carve, then calibrated with the region's land-only moisture quantiles.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn climate_core(
    seeds: &Seeds,
    h: &MacroWorld,
    lx: f32,
    ly: f32,
    x: f32,
    y: f32,
    he: f32,
    valley: f32,
    river_dist: f32,
) -> (f32, f32) {
    // Deep-ocean seam core: identical constant climate on both sides of every region
    // boundary (quantile calibration stats are per-region and would otherwise differ).
    let edge_d = (crate::hydro::WORLD_HALF - lx.abs()).min(crate::hydro::WORLD_HALF - ly.abs());
    if edge_d <= crate::hydro::REGION_CORE {
        return (0.5, 0.5);
    }
    let wx = 300.0 * perlin2(seeds.clim_warp_x, x * 0.00034 + 1.9, y * 0.00030 - 4.2)
        + 80.0 * perlin2(seeds.clim_warp_x ^ 0x77, x * 0.00145 + 6.3, y * 0.00125 + 2.8);
    let wy = 280.0 * perlin2(seeds.clim_warp_y, x * 0.00032 + 7.7, y * 0.00033 + 3.1)
        + 76.0 * perlin2(seeds.clim_warp_y ^ 0x77, x * 0.00135 - 5.4, y * 0.00140 - 6.6);
    let cx = x + wx;
    let cy = y + wy;
    // Climate belts. The origin continent uses a gentle linear tilt (temperature along
    // one hashed axis) so its cold/mild/hot zones always cross the starting landmass.
    // Far from the origin the tilt is replaced — smoothly, inside region (0, 0)'s ocean
    // moat — by low-frequency noise belts of the same amplitude, which keep varying
    // forever in every direction.
    let half = crate::hydro::WORLD_HALF;
    let ut_origin = ((x * seeds.tilt_tx + y * seeds.tilt_ty) / half).clamp(-1.35, 1.35);
    let reach = x.abs().max(y.abs());
    let w_inf = if reach <= CLIMATE_INFINITE_START {
        0.0
    } else {
        smoothstep((reach - CLIMATE_INFINITE_START) / (CLIMATE_INFINITE_END - CLIMATE_INFINITE_START))
    };
    let ut = if w_inf <= 0.0 {
        ut_origin
    } else {
        // Low-frequency belts: a ~13,000 px primary swell plus a ~4,500 px secondary
        // swell, clamped to the same ±1.35 amplitude as the origin linear tilt.
        let ut_inf = (1.22 * perlin2(seeds.tilt_noise_t, x * 0.000076 + 1.7, y * 0.000063 - 4.1)
            + 0.52 * perlin2(seeds.tilt_noise_t ^ 0x9E37, x * 0.000230 - 3.4, y * 0.000205 + 5.8))
            .clamp(-1.35, 1.35);
        ut_origin + (ut_inf - ut_origin) * w_inf
    };
    // Potential temperature belt 0..1 → °C before lapse/maritime modulation.
    let theta0 = (0.5
        + 0.52 * ut
        + 0.26 * perlin2(seeds.temp1, cx * 0.000085 + 5.0, cy * 0.000072 - 3.0)
        + 0.015 * perlin2(seeds.temp2, cx * 0.0014 + 1.3, cy * 0.0011 + 7.7))
        .clamp(0.005, 0.995);
    let t_c0 = -8.0 + 38.0 * theta0;
    let h_s = (he * (1.0 - valley * 0.85)).clamp(0.0, 1.0);
    let coast_e = (-h.coast_dist_at(lx, ly) / 700.0).exp();
    // Small low-frequency temperature drift (breaks latitude bands).
    let drift = 0.8 * perlin2(seeds.temp2 ^ 0x77, x * 0.00052 + 11.0, y * 0.00046 - 7.0);
    let t_c = t_c0 - 6.5 * (h_s * 3.0) + 0.25 * (12.0 - t_c0) * coast_e + drift;
    let theta_raw = ((t_c + 8.0) / 38.0).clamp(0.0, 1.0);
    let theta = quantile_remap(theta_raw, h.temp_q30, h.temp_q70, 0.30, 0.70);

    // Holdridge aridity from the quantile-calibrated precipitation.
    let precip_mm = h.precip_mm_at(lx, ly);
    // Use regional potential temperature `t_c0` for aridity PET so local hill
    // lapse rates cool alpine summits without bending lowland moisture contours.
    let pet = 58.93 * t_c0.max(0.0);
    let ai = precip_mm / pet.max(60.0);
    let m_ar = ai / (1.0 + ai);
    let near_river = (-river_dist / 240.0).exp();
    // The aridity calibration keeps broad macro moisture zones intact; gentle
    // coastal / riparian / valley bonuses nourish banks without slicing wide biomes
    // into narrow foreign strips.
    let m_cal = quantile_remap(m_ar, h.moist_q33, h.moist_q67, 0.20, 0.72);
    let m = (m_cal + 0.04 * coast_e + 0.03 * near_river + 0.03 * valley.clamp(0.0, 1.0))
        .clamp(0.0, 1.0);
    (theta, m)
}

/// 8 px climate lattice over a world rect with bilinear `(temperature, moisture)`
/// queries.
pub struct ClimateGrid {
    i0: i32,
    j0: i32,
    nx: usize,
    ny: usize,
    temp: Vec<f32>,
    moist: Vec<f32>,
}

impl ClimateGrid {
    /// Build over `[x0, y0, x1, y1]` (padded to the lattice).
    pub fn new(terrain: &SmoothTerrain, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let lat = CLIMATE_LATTICE as f32;
        let i0 = (x0 / lat).floor() as i32 - 1;
        let j0 = (y0 / lat).floor() as i32 - 1;
        let i1 = (x1 / lat).ceil() as i32 + 2;
        let j1 = (y1 / lat).ceil() as i32 + 2;
        let nx = (i1 - i0 + 1) as usize;
        let ny = (j1 - j0 + 1) as usize;
        let gx0 = i0 as f32 * lat;
        let gy0 = j0 as f32 * lat;
        let gx1 = i1 as f32 * lat;
        let gy1 = j1 as f32 * lat;
        let hydro = HydroGrid::new(terrain, gx0, gy0, gx1, gy1);
        let mut temp = vec![0.0f32; nx * ny];
        let mut moist = vec![0.0f32; nx * ny];
        for j in 0..ny {
            let y = (j0 + j as i32) as f32 * lat;
            for i in 0..nx {
                let x = (i0 + i as i32) as f32 * lat;
                let (t, m) = hydro.climate_at(x, y);
                temp[j * nx + i] = t;
                moist[j * nx + i] = m;
            }
        }
        ClimateGrid {
            i0,
            j0,
            nx,
            ny,
            temp,
            moist,
        }
    }

    /// Bilinear `(temperature, moisture)` at world `(x, y)`.
    #[inline]
    pub fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let lat = CLIMATE_LATTICE as f32;
        let gx = x / lat - self.i0 as f32;
        let gy = y / lat - self.j0 as f32;
        let i = (gx.floor() as isize).clamp(0, self.nx as isize - 2) as usize;
        let j = (gy.floor() as isize).clamp(0, self.ny as isize - 2) as usize;
        let fx = (gx - i as f32).clamp(0.0, 1.0);
        let fy = (gy - j as f32).clamp(0.0, 1.0);
        let row = j * self.nx + i;
        let t = mix4(
            self.temp[row],
            self.temp[row + 1],
            self.temp[row + self.nx],
            self.temp[row + self.nx + 1],
            fx,
            fy,
        );
        let m = mix4(
            self.moist[row],
            self.moist[row + 1],
            self.moist[row + self.nx],
            self.moist[row + self.nx + 1],
            fx,
            fy,
        );
        (t, m)
    }

    /// Hard biome (argmax of the blend weights) at world `(x, y)`.
    #[inline]
    pub fn biome_at(&self, x: f32, y: f32, elev: f32) -> Biome {
        let (t, m) = self.at(x, y);
        Biome::from_climate(t, m, elev)
    }
}

// ============================================================================
// SmoothTerrain
// ============================================================================

#[derive(Default)]
struct BlockCache {
    map: std::collections::HashMap<(i32, i32), Arc<NodeGrid>>,
    order: Vec<(i32, i32)>,
}

/// The continuous world terrain for one seed. Pure function of `(seed, x, y)`;
/// point queries use a small cache of 128 px node blocks, tiles build their own
/// [`NodeGrid`] via [`SmoothTerrain::tile_grids`].
pub struct SmoothTerrain {
    pub seed: u64,
    pub(crate) seeds: Seeds,
    /// Hydrology of origin region (0, 0). Kept public for diagnostics and the origin
    /// world map; use the region-aware query methods below for arbitrary world coords.
    pub hydro: Arc<MacroWorld>,
    regions: Mutex<RegionCache>,
    cache: Mutex<BlockCache>,
}

/// How many non-origin macro regions stay built (each holds a full 256×256 hydrology
/// grid + river/valley buckets). Keeps wandering across many regions from growing
/// memory without bounds.
const REGION_CACHE_CAP: usize = 16;

#[derive(Default)]
struct RegionCache {
    map: HashMap<(i32, i32), Arc<MacroWorld>>,
    order: Vec<(i32, i32)>,
}

impl SmoothTerrain {
    /// Build the terrain for `seed`. The origin region is built eagerly; the rest of
    /// the infinite world's regions are built on demand and cached.
    pub fn new(seed: u64) -> Self {
        SmoothTerrain {
            seed,
            seeds: Seeds::derive(seed),
            hydro: Arc::new(MacroWorld::build(seed)),
            regions: Mutex::new(RegionCache::default()),
            cache: Mutex::new(BlockCache::default()),
        }
    }

    #[inline]
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Macro region `(rx, ry)` as an index: region 0 spans `-5120..=5120` px, each
    /// further region is [`REGION_SPAN`] px wide, endlessly in every direction.
    #[inline]
    pub fn region_of(x: f32, y: f32) -> (i32, i32) {
        region_of(x, y)
    }

    /// Hydrology of macro region `(rx, ry)`, built on first use from its deterministic
    /// region seed and cached (LRU-ish, bounded by [`REGION_CACHE_CAP`]). Region (0, 0)
    /// is the eager origin [`SmoothTerrain::hydro`].
    pub fn region_hydro(&self, rx: i32, ry: i32) -> Arc<MacroWorld> {
        if rx == 0 && ry == 0 {
            return self.hydro.clone();
        }
        {
            let cache = self.regions.lock().unwrap();
            if let Some(hydro) = cache.map.get(&(rx, ry)) {
                return hydro.clone();
            }
        }
        // Build outside the lock: one region takes ~60–70 ms and concurrent tile bakes
        // may both find it missing; the first insert wins below.
        let built = Arc::new(MacroWorld::build(crate::hydro::region_seed(
            self.seed, rx, ry,
        )));
        let mut cache = self.regions.lock().unwrap();
        if let Some(hydro) = cache.map.get(&(rx, ry)) {
            return hydro.clone();
        }
        if cache.map.len() >= REGION_CACHE_CAP {
            if let Some(old) = cache.order.first().copied() {
                cache.order.remove(0);
                cache.map.remove(&old);
            }
        }
        cache.map.insert((rx, ry), built.clone());
        cache.order.push((rx, ry));
        built
    }

    /// Number of non-origin regions currently cached (for tests and diagnostics).
    pub fn cached_region_count(&self) -> usize {
        self.regions.lock().unwrap().map.len()
    }

    /// Region hydrology + region-local coordinates for world point `(x, y)`.
    #[inline]
    fn hydro_at(&self, x: f32, y: f32) -> (Arc<MacroWorld>, f32, f32) {
        let (rx, ry) = Self::region_of(x, y);
        let hydro = self.region_hydro(rx, ry);
        (
            hydro,
            x - rx as f32 * REGION_SPAN,
            y - ry as f32 * REGION_SPAN,
        )
    }

    /// Macro elevation field (`< 0` ocean, `0..0.06` beach, `> 0.06` land, up to `1.0`
    /// peak) at any world `(x, y)`; equivalent to `hydro.elev_at` with region mapping.
    pub fn elev_at(&self, x: f32, y: f32) -> f32 {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.elev_at(lx, ly)
    }

    /// Erosion field at any world `(x, y)`.
    pub fn erosion_at(&self, x: f32, y: f32) -> f32 {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.erosion_at(lx, ly)
    }

    /// Orographic rainfall field at any world `(x, y)`.
    pub fn rain_at(&self, x: f32, y: f32) -> f32 {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.rain_at(lx, ly)
    }

    /// Signed coast field at any world `(x, y)` (`> 0` ocean/lake, `-0.078..=0` golden
    /// beach, `< -0.078` inland).
    pub fn coast_signed_at(&self, x: f32, y: f32) -> f32 {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.coast_signed_at(lx, ly)
    }

    /// Analytic river valley carve strength at any world `(x, y)`.
    pub fn valley_at(&self, x: f32, y: f32) -> f32 {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.valley_at(lx, ly)
    }

    /// Nearest river channel sample at any world `(x, y)`.
    pub fn river_at(&self, x: f32, y: f32) -> crate::hydro::RiverSample {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.river_at(lx, ly)
    }

    /// Hydrological sediment / talus signal `0..=1` at any world `(x, y)`: alluvial
    /// fines/gravel on gentle high-accumulation valley floors plus coarse talus on
    /// steep, little-eroded mountain flanks. `0` in water, lakes and the seam core.
    #[inline]
    pub fn sediment_at(&self, x: f32, y: f32) -> f32 {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.sediment_at(lx, ly)
    }

    /// Whether any world `(x, y)` is a rare deep inland lake.
    pub fn is_lake_at(&self, x: f32, y: f32) -> bool {
        let (h, lx, ly) = self.hydro_at(x, y);
        h.is_lake_at(lx, ly)
    }

    fn block_at(&self, x: f32, y: f32) -> Arc<NodeGrid> {
        let bx = (x / BLOCK_PX).floor() as i32;
        let by = (y / BLOCK_PX).floor() as i32;
        {
            let cache = self.cache.lock().unwrap();
            if let Some(b) = cache.map.get(&(bx, by)) {
                return b.clone();
            }
        }
        let x0 = bx as f32 * BLOCK_PX;
        let y0 = by as f32 * BLOCK_PX;
        let grid = Arc::new(NodeGrid::new(self, x0, y0, x0 + BLOCK_PX, y0 + BLOCK_PX));
        let mut cache = self.cache.lock().unwrap();
        if cache.map.len() >= BLOCK_CACHE_CAP {
            if let Some(old) = cache.order.first().copied() {
                cache.order.remove(0);
                cache.map.remove(&old);
            }
        }
        cache.map.insert((bx, by), grid.clone());
        cache.order.push((bx, by));
        grid
    }

    /// Field sample at world `(x, y)`.
    pub fn sample_at(&self, x: f32, y: f32) -> Sample {
        let block = self.block_at(x, y);
        block.sample_xy(x, y)
    }

    /// Continuous world height `z(x, y)` in px.
    #[inline]
    pub fn height_at(&self, x: f32, y: f32) -> f32 {
        height_of(&self.sample_at(x, y))
    }

    /// Screen-space y of the terrain surface at `(x, y)` (1:1 height projection).
    #[inline]
    pub fn ground_screen_y(&self, x: f32, y: f32) -> f32 {
        y - self.height_at(x, y)
    }

    /// Exact single-point coupled climate `(temperature, moisture)` at `(x, y)`.
    fn climate_exact_at(&self, x: f32, y: f32) -> (f32, f32) {
        let (h, lx, ly) = self.hydro_at(x, y);
        let he = h.elev_at(lx, ly);
        let valley = h.valley_at(lx, ly);
        climate_core(
            &self.seeds,
            &h,
            lx,
            ly,
            x,
            y,
            he,
            valley,
            h.river_dist_at(lx, ly),
        )
    }

    /// Continuous climate `(temperature, moisture)` at `(x, y)`: the bilinear
    /// interpolation of the same 8 px climate lattice [`ClimateGrid`] stores, so point
    /// queries and tile climate grids always agree.
    pub fn climate_point(&self, x: f32, y: f32) -> (f32, f32) {
        let lat = CLIMATE_LATTICE as f32;
        let gx = x / lat;
        let gy = y / lat;
        let ix = gx.floor();
        let iy = gy.floor();
        let fx = gx - ix;
        let fy = gy - iy;
        let p00 = self.climate_exact_at(ix * lat, iy * lat);
        let p10 = self.climate_exact_at((ix + 1.0) * lat, iy * lat);
        let p01 = self.climate_exact_at(ix * lat, (iy + 1.0) * lat);
        let p11 = self.climate_exact_at((ix + 1.0) * lat, (iy + 1.0) * lat);
        (
            mix4(p00.0, p10.0, p01.0, p11.0, fx, fy),
            mix4(p00.1, p10.1, p01.1, p11.1, fx, fy),
        )
    }

    /// Climate at `(x, y)` plus the mountain elevation overlay from the field.
    pub fn climate_and_elev_at(&self, x: f32, y: f32) -> (f32, f32, f32) {
        let (t, m) = self.climate_point(x, y);
        let s = self.sample_at(x, y);
        (t, m, s.elev)
    }

    /// Biome at world `(x, y)` (argmax of the soft blend weights).
    #[inline]
    pub fn biome_at(&self, x: f32, y: f32) -> Biome {
        let (t, m, e) = self.climate_and_elev_at(x, y);
        Biome::from_climate(t, m, e)
    }

    /// Biome at `(x, y)` plus its blend margin (`1 − second weight`, 0 on a seam).
    pub fn biome_margin_at(&self, x: f32, y: f32) -> (Biome, f32) {
        let (t, m, e) = self.climate_and_elev_at(x, y);
        let w = crate::biome::biome_weights(t, m, e);
        let mut best = 0usize;
        let mut second = 0.0f32;
        for (i, &wi) in w.iter().enumerate() {
            if wi > w[best] {
                second = w[best];
                best = i;
            } else if wi > second {
                second = wi;
            }
        }
        (Biome::ALL[best], w[best] - second)
    }

    /// Biome art data at world `(x, y)`.
    #[inline]
    pub fn biome_def_at(&self, x: f32, y: f32) -> &'static crate::biome::BiomeDef {
        crate::biome::biome_def(self.biome_at(x, y))
    }

    /// Exact distance (px) from `(x, y)` to the nearest trail centreline (clamped to
    /// [`TRAIL_MAX_D`]).
    pub fn trail_distance_at(&self, x: f32, y: f32) -> f32 {
        let trails = TrailIndex::build(self, x - 1.0, y - 1.0, x + 1.0, y + 1.0);
        trails.dist(x, y)
    }

    /// Ramp corridor mask at `(x, y)` (`0..=1`).
    pub fn ramp_mask_at(&self, x: f32, y: f32) -> f32 {
        ramp_mask_world(
            &self.seeds,
            x,
            y,
            self.trail_distance_at(x, y),
        )
    }

    /// Geology style weights `(soft, smooth)` at world `(x, y)` (`0..=1`): the soft
    /// slope share and the smooth-cliff share (inside cliff terrain). For previews and
    /// tests.
    #[inline]
    pub fn style_at(&self, x: f32, y: f32) -> (f32, f32) {
        let (soft_old, smooth) = style_weights_world(&self.seeds, x, y);
        let (h, lx, ly) = self.hydro_at(x, y);
        let he = h.elev_at(lx, ly);
        let valley = h.valley_at(lx, ly);
        let h_s = (he * (1.0 - valley * 0.85)).clamp(0.0, 1.0);
        let soft = decisive_soft(soft_old, h.erosion_at(lx, ly), h.caprock_at(lx, ly));
        (soft * soft_summit_fade(h_s), smooth)
    }

    /// Raw tier coordinate `Q(x, y)` of the terraced macro continent (the same value
    /// `build_nodes` feeds into the contour splat; for probes / diagnostics).
    pub fn land_q(&self, x: f32, y: f32) -> f32 {
        let (wx, wy) = land_warp(&self.seeds, x, y);
        let (h, lx, ly) = self.hydro_at(x, y);
        let he = h.elev_at(lx, ly);
        let valley = h.valley_at(lx, ly);
        let cap = h.caprock_at(lx, ly);
        let moist = if he > 0.08 && he <= 0.42 && cap > 0.50 {
            climate_core(
                &self.seeds,
                &h,
                lx,
                ly,
                x,
                y,
                he,
                valley,
                h.river_dist_at(lx, ly),
            )
            .1
        } else {
            0.5
        };
        terrain_q(
            &self.seeds,
            x,
            y,
            wx,
            wy,
            he,
            h.erosion_at(lx, ly),
            valley,
            h.pv_at(lx, ly),
            cap,
            h.strata_at(lx, ly),
            moist,
        )
    }

    /// Smooth macro biome elevation `0..=1` at `(x, y)` — matches `Sample::elev`
    /// (used by the painter, props and reachability) without building a lattice.
    #[inline]
    pub fn bio_elev_xy(&self, x: f32, y: f32) -> f32 {
        let (wx, wy) = land_warp(&self.seeds, x, y);
        let (h, lx, ly) = self.hydro_at(x, y);
        bio_elevation(
            &self.seeds,
            wx,
            wy,
            h.elev_at(lx, ly),
            h.valley_at(lx, ly),
        )
    }

    /// Cheap coarse probe at world `(x, y)` without building lattice blocks: the biome
    /// (argmax of the soft weights), the landform tier count, and a ramp-corridor flag
    /// (always `false` — trail distance is not evaluated). Used to scan tiles for
    /// biome samples.
    pub fn probe_at(&self, x: f32, y: f32) -> (Biome, u8, bool) {
        let (wx, wy) = land_warp(&self.seeds, x, y);
        let (h, lx, ly) = self.hydro_at(x, y);
        let he = h.elev_at(lx, ly);
        let valley = h.valley_at(lx, ly);
        let rd = h.river_dist_at(lx, ly);
        let (t, m) = climate_core(&self.seeds, &h, lx, ly, x, y, he, valley, rd);
        let q = terrain_q(
            &self.seeds,
            x,
            y,
            wx,
            wy,
            he,
            h.erosion_at(lx, ly),
            valley,
            h.pv_at(lx, ly),
            h.caprock_at(lx, ly),
            h.strata_at(lx, ly),
            m,
        );
        let elev = bio_elevation(&self.seeds, wx, wy, he, valley);
        let tier = q.floor().clamp(0.0, TIER_COUNT as f32) as u8;
        (Biome::from_climate(t, m, elev), tier, false)
    }

    /// Cheap direct coast-field sample (no lattice block) backed by `MacroWorld`.
    #[inline]
    pub fn coast_fast_at(&self, x: f32, y: f32) -> f32 {
        self.coast_signed_at(x, y)
    }

    /// Render a top-down overview RGBA image of the entire `MacroWorld` continent
    /// (ocean, golden beaches, plains, forests, deserts, swamps, mountains, and branching rivers).
    pub fn worldmap_pixels(&self, size: usize) -> Vec<u8> {
        let mut out = vec![0u8; size * size * 4];
        let half = crate::hydro::WORLD_HALF;
        for py in 0..size {
            let y = -half + (py as f32 + 0.5) / size as f32 * (2.0 * half);
            for px in 0..size {
                let x = -half + (px as f32 + 0.5) / size as f32 * (2.0 * half);
                let coast = self.hydro.coast_signed_at(x, y);
                let rv = self.hydro.river_at(x, y);
                let (t, m) = self.climate_point(x, y);
                let q = self.land_q(x, y);
                let elev = self.bio_elev_xy(x, y);
                let rgb: [u8; 3] = if coast > 0.0 {
                    let d = (coast * 3.8).clamp(0.0, 1.0);
                    if d < 0.14 {
                        [76, 174, 214]
                    } else if d < 0.42 {
                        [44, 122, 178]
                    } else {
                        [22, 68, 124]
                    }
                } else if rv.norm < 1.05 {
                    [62, 152, 222]
                } else if coast > -0.044 {
                    [232, 204, 138]
                } else {
                    // Orographic moisture shift: lush windward ranges, drier leeward deserts.
                    let m_oro = (m + (self.hydro.rain_at(x, y) - 0.5) * 0.42).clamp(0.01, 0.99);
                    let b = Biome::from_climate(t, m_oro, elev);
                    let def = crate::biome::biome_def(b);
                    let tier = (q.floor() as usize).min(8);
                    let base = def.ground[tier.clamp(1, 5)];
                    // Directional top-left hillshade for atlas-crisp ridges and valleys.
                    let ex = self.hydro.elev_at(x + 48.0, y) - self.hydro.elev_at(x - 48.0, y);
                    let ey = self.hydro.elev_at(x, y + 48.0) - self.hydro.elev_at(x, y - 48.0);
                    let sh = ((-ex - ey) * 2.4).clamp(-0.22, 0.22);
                    if sh >= 0.0 {
                        crate::paint::lighten(base, sh)
                    } else {
                        crate::paint::darken(base, -sh)
                    }
                };
                let o = (py * size + px) * 4;
                out[o] = rgb[0];
                out[o + 1] = rgb[1];
                out[o + 2] = rgb[2];
                out[o + 3] = 255;
            }
        }
        out
    }

    /// Build the node grid, climate grid and trail index for a screen-space tile.
    pub fn tile_grids(&self, tx: i32, ty: i32) -> (NodeGrid, ClimateGrid, TrailIndex) {
        let x0 = (tx * TILE_PX) as f32;
        let y0 = (ty * TILE_PX) as f32;
        let x1 = x0 + TILE_PX as f32;
        let y1 = y0 + TILE_PX as f32 + MAX_Z + 4.0;
        let trails = TrailIndex::build(self, x0 - 6.0, y0 - 6.0, x1 + 6.0, y1 + 6.0);
        let nodes = NodeGrid::new_with_trails(self, x0, y0 - 2.0, x1, y1, &trails);
        let c = CLIMATE_LATTICE as f32;
        let climate = ClimateGrid::new(self, x0 - c, y0 - c, x1 + c, y1 + c);
        (nodes, climate, trails)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_is_deterministic_and_in_range() {
        for seed in [0u64, 7, 42, 1337, 31, 9001, 123_456, 5] {
            let t = SmoothTerrain::new(seed);
            let t2 = SmoothTerrain::new(seed);
            let mut min = f32::INFINITY;
            let mut max = f32::NEG_INFINITY;
            // Sparse tile grid over the origin region (one NodeGrid per tile keeps this
            // fast); the same generator runs in every infinite region.
            for &ty in &[-20i32, -15, -10, -5, 0, 5, 10, 15, 20] {
                for &tx in &[-20i32, -15, -10, -5, 0, 5, 10, 15, 20] {
                    let (nodes, _cl, _tr) = t.tile_grids(tx, ty);
                    let (nodes2, _cl2, _tr2) = t2.tile_grids(tx, ty);
                    let x0 = (tx * TILE_PX) as f32;
                    let y0 = (ty * TILE_PX) as f32;
                    for j in 0..16 {
                        for i in 0..16 {
                            let x = x0 + 8.0 + i as f32 * 16.0;
                            let y = y0 + 8.0 + j as f32 * 16.0;
                            let z = nodes.height_at(x, y);
                            assert_eq!(z, nodes2.height_at(x, y), "seed {seed} not deterministic");
                            assert!(z.is_finite());
                            assert!(z >= 0.0, "z {z} below 0 at ({x},{y})");
                            assert!(z <= MAX_Z, "z {z} exceeds MAX_Z at ({x},{y})");
                            min = min.min(z);
                            max = max.max(z);
                        }
                    }
                }
            }
            assert!(max - min > 55.0, "seed {seed}: terrain too flat ({min}..{max})");
            assert!(max > 4.6 * TIER_PX, "seed {seed}: tier 5 ground missing (max {max})");
        }
    }

    #[test]
    fn negative_coordinates_work() {
        let t = SmoothTerrain::new(7);
        for &(x, y) in &[
            (-1000.5f32, -700.25f32),
            (-13.0, 4000.0),
            (0.0, -0.0),
            (-0.1, -0.1),
            (-5000.0, -5000.0),
        ] {
            let z = t.height_at(x, y);
            assert!(z.is_finite() && (0.0..=MAX_Z).contains(&z), "z {z} at ({x},{y})");
            let _ = t.biome_at(x, y);
            let d = t.trail_distance_at(x, y);
            assert!((0.0..=TRAIL_MAX_D).contains(&d), "trail dist {d} at ({x},{y})");
        }
    }

    #[test]
    fn grid_matches_on_the_fly_sampling() {
        let t = SmoothTerrain::new(1337);
        let (nodes, climate, _trails) = t.tile_grids(0, 0);
        for i in 0..64 {
            for j in 0..64 {
                let x = i as f32 * 3.71 + 0.37;
                let y = j as f32 * 4.13 + 0.61 + 40.0;
                let a = t.height_at(x, y);
                let b = nodes.height_at(x, y);
                assert!((a - b).abs() < 1e-3, "grid mismatch {a} vs {b} at ({x},{y})");
                let (t1, m1) = t.climate_point(x, y);
                let (t2, m2) = climate.at(x, y);
                assert!((t1 - t2).abs() < 1e-3 && (m1 - m2).abs() < 1e-3);
                let e = nodes.sample_xy(x, y).elev;
                assert_eq!(t.biome_at(x, y), climate.biome_at(x, y, e));
            }
        }
    }

    #[test]
    fn tiers_are_reached_and_basins_are_low() {
        // Over a large sweep some mountain summits exceed tier 4 and some basin
        // ground sits below the plain base.
        let t = SmoothTerrain::new(7);
        let mut max_z = 0.0f32;
        let mut min_z = f32::INFINITY;
        let mut q_max = 0.0f32;
        for i in -120..120 {
            for j in -120..120 {
                let x = i as f32 * 23.0;
                let y = j as f32 * 23.0;
                max_z = max_z.max(t.height_at(x, y));
                min_z = min_z.min(t.height_at(x, y));
                q_max = q_max.max(t.land_q(x, y));
            }
        }
        assert!(max_z > 4.5 * TIER_PX, "tier 5 ground expected, max z {max_z}");
        assert!(min_z < 1.5, "basin ground expected, min z {min_z}");
        assert!(q_max > 5.2, "mountain summits expected, max Q {q_max}");
    }

    #[test]
    fn climbing_off_ramp_is_a_cliff_and_on_ramp_is_gentle() {
        // Find a trail crossing a tier contour near the origin and compare the slope
        // on the trail against the same wall off-trail.
        let t = SmoothTerrain::new(7);
        let mut found = false;
        'outer: for i in -60..60 {
            for j in -60..60 {
                let x = i as f32 * 37.0 + 0.5;
                let y = j as f32 * 37.0 + 0.5;
                let q = t.land_q(x, y);
                let x2 = x + 8.0;
                let q2 = t.land_q(x2, y);
                let crossed = (q.floor() != q2.floor()) && q.fract().abs() > 0.05;
                if !crossed {
                    continue;
                }
                let on_trail = t.ramp_mask_at(x, y) > 0.8;
                let off_ramp = {
                    let mut off = false;
                    for &(dx, dy) in &[(0.0f32, 70.0f32), (70.0, 0.0), (0.0, -70.0), (-70.0, 0.0)] {
                        if t.ramp_mask_at(x + dx, y + dy) < 0.05
                            && t.land_q(x + dx, y + dy).floor() == q.floor()
                            && t.land_q(x + dx + 8.0, y + dy).floor() != q.floor()
                        {
                            off = true;
                            break;
                        }
                    }
                    off
                };
                if on_trail && off_ramp {
                    // Check every 2 px step that stays inside the full-strength trail core
                    // (a diagonal trail leaves the ±40 px X sweep early, which would test
                    // the cliff beside the ramp instead of the ramp itself).
                    let mut worst = 0.0f32;
                    let mut checked = 0usize;
                    for k in -20..=20 {
                        let xx = x + k as f32 * 2.0;
                        if t.ramp_mask_at(xx, y) < 0.99 || t.ramp_mask_at(xx + 2.0, y) < 0.99 {
                            continue;
                        }
                        // A trail that crosses a river at a cliff keeps the river's
                        // waterfall crisp instead of widening it into a dry ramp.
                        if t.sample_at(xx, y).river < 1.2
                            || t.sample_at(xx + 2.0, y).river < 1.2
                        {
                            continue;
                        }
                        let z0 = t.height_at(xx, y);
                        let z1 = t.height_at(xx + 2.0, y);
                        worst = worst.max((z1 - z0).abs());
                        checked += 1;
                    }
                    if checked < 4 {
                        continue;
                    }
                    assert!(worst < 3.8, "ramp core 2px step too steep: {worst}");
                    found = true;
                    break 'outer;
                }
            }
        }
        assert!(found, "no trail ramp found near origin for seed 7");
    }
}
