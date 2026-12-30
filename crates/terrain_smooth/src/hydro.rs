//! Deterministic complex multi-continent macro world generation and real downhill
//! hydrology (`MacroWorld`).
//!
//! The world is **infinite**: `10,240 × 10,240` px macro regions tile the plane without
//! bounds, each generated from `(world seed, region x, region y)` and joining its
//! neighbours in a deep-ocean seam (see [`REGION_SPAN`]). Every region features:
//!
//! * **Multi-continents, inland seas, straits, bays, peninsulas & archipelagos** — driven by
//!   2-stage domain-warped multi-octave continentalness with per-seed archetype biases
//!   (oceanic archipelago / twin continents / sprawling fjord mainland).
//! * **Tectonic ridge chains + wide flat erosion basins** — rotated per-seed mountain belts
//!   frame vast flat playable plains, forests, savannas, deserts, and coastal beaches.
//! * **Orographic rain shadow** — windward slopes of mountain ranges stay lush and feed
//!   major rivers; leeward basins dry into savannas and deserts.
//! * **Priority-Flood depression filling** (Barnes et al. 2014) — guarantees strictly downhill
//!   drainage to the sea (eliminates random puddle spam; only large deep basins form real
//!   inland lakes).
//! * **Mountain river network** — D8 flow accumulation with a strong headwater source term
//!   on craggy high ranges; each chain is refined into a smooth polyline (Chaikin + arc
//!   resample + curvature-damped sinusoidal meanders) with width growing from a 2 px
//!   trickle to a 34 px half-width trunk (~70 px wide), spring tarns at the sources and
//!   widened estuaries at the sea.
//! * **Continuous carved valleys** — derived analytically from the final smooth river
//!   polylines: narrow deep V-gorges in the mountains, wide gentle floodplains for big
//!   trunks in the plains. Zero parallel grid lines, zero coarse valley blocks!
//!
//! Query methods (`elev_at`, `coast_signed_at`, `river_at`, …) take coordinates **local
//! to the region** (`-WORLD_HALF..=WORLD_HALF`); [`SmoothTerrain`] converts world
//! coordinates into the right region (see `crate::field`). Region `(0, 0)` is seeded with
//! the bare world seed so the original starting continent stays where it was.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::hash::{SplitMix64, hash01, hash2, hash3};
use crate::noise::{perlin2, smoothstep, value1};

/// Macro grid edge (cells). `256 × 40 px = 10,240 × 10,240 px` world centered at `(0, 0)`.
pub const MACRO_N: usize = 256;
/// World pixel pitch per macro cell.
pub const MACRO_CELL: f32 = 40.0;
/// Half-extent of the macro world in world px (`[-5120, +5120]`).
pub const WORLD_HALF: f32 = (MACRO_N as f32 * MACRO_CELL) * 0.5;
/// Edge length (px) of one macro region. Infinite worlds tile the plane with these
/// regions: region `(rx, ry)` covers `[rx·SPAN, (rx+1)·SPAN) × [ry·SPAN, (ry+1)·SPAN)`.
pub const REGION_SPAN: f32 = WORLD_HALF * 2.0;
/// Width (px) of the ocean falloff along every region edge. Terrain inside this band
/// sinks smoothly to deep ocean, so neighbouring regions meet in water.
pub const REGION_BORDER: f32 = 900.0;
/// Flat deep-ocean core (px) at the region edge. It is wider than the one-cell coast
/// blur, so both sides of a seam sample exactly the same ocean floor.
pub const REGION_CORE: f32 = 200.0;
/// Constant sea-floor elevation inside the seam core (deep enough that the terrain
/// painter's height saturates at its 0.2 px floor on both sides of the seam).
const SEAM_ELEV: f32 = -0.55;
/// Salt for deriving a region's macro seed from the world seed and region index.
const REGION_SEED_SALT: i32 = 0x5245_4749;

/// Macro seed of region `(rx, ry)` for a world seed. The origin region `(0, 0)` keeps
/// the bare world seed (the starting continent is unchanged); every other region gets
/// an independent deterministic seed, so the world keeps changing forever.
#[inline]
pub fn region_seed(world_seed: u64, rx: i32, ry: i32) -> u64 {
    if rx == 0 && ry == 0 {
        world_seed
    } else {
        hash3(world_seed, rx, ry, REGION_SEED_SALT)
    }
}

/// Region index containing world point `(x, y)`. Region `(0, 0)` spans
/// `[-WORLD_HALF, WORLD_HALF)`; region `(rx, ry)` spans
/// `[rx·REGION_SPAN − WORLD_HALF, (rx+1)·REGION_SPAN − WORLD_HALF)` on each axis.
#[inline]
pub fn region_of(x: f32, y: f32) -> (i32, i32) {
    (
        ((x + WORLD_HALF) / REGION_SPAN).floor() as i32,
        ((y + WORLD_HALF) / REGION_SPAN).floor() as i32,
    )
}
/// River spatial bucket size in world px.
const R_BUCKET: f32 = 96.0;
/// Minimum accumulated flux (raw rain units) for a channel to carry flowing water.
const RIVER_FLUX_MIN: f32 = 90.0;
/// Maximum river half-width (px): major trunks are ~88 px wide (Leopold–Maddock).
const R_W_MAX: f32 = 44.0;
/// Minimum river half-width (px).
const R_W_MIN: f32 = 1.9;
/// Stream-power concavity exponent (m/n = 0.45).
const STREAM_POWER_M: f32 = 0.45;

/// Multi-octave fBm normalised into `0..=1` from pure gradient noise.
#[inline]
fn fbm01(seed: u64, x: f32, y: f32, freq: f32, octaves: u32, gain: f32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 1.0f32;
    let mut norm = 0.0f32;
    let mut f = freq;
    let mut ox = 0.0f32;
    let mut oy = 0.0f32;
    for o in 0..octaves {
        let s = seed ^ 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(o as u64 + 1);
        sum += amp * perlin2(s, x * f + ox, y * f + oy);
        norm += amp;
        amp *= gain;
        f *= 2.0;
        ox += 17.31;
        oy -= 9.17;
    }
    if norm > 0.0 {
        (0.5 + 0.5 * (sum / norm)).clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// Two-pass chamfer distance (`px`) from every macro cell to the nearest `mask` cell.
fn chamfer_distance(mask: &[bool], n: usize, cell: f32) -> Vec<f32> {
    let inf = 1.0e9f32;
    let orth = cell;
    let diag = cell * std::f32::consts::SQRT_2;
    let mut d = vec![inf; n * n];
    for (i, &m) in mask.iter().enumerate() {
        if m {
            d[i] = 0.0;
        }
    }
    for j in 0..n {
        for i in 0..n {
            let idx = j * n + i;
            let mut v = d[idx];
            if i > 0 {
                v = v.min(d[idx - 1] + orth);
            }
            if j > 0 {
                v = v.min(d[idx - n] + orth);
                if i > 0 {
                    v = v.min(d[idx - n - 1] + diag);
                }
                if i + 1 < n {
                    v = v.min(d[idx - n + 1] + diag);
                }
            }
            d[idx] = v;
        }
    }
    for j in (0..n).rev() {
        for i in (0..n).rev() {
            let idx = j * n + i;
            let mut v = d[idx];
            if i + 1 < n {
                v = v.min(d[idx + 1] + orth);
            }
            if j + 1 < n {
                v = v.min(d[idx + n] + orth);
                if i + 1 < n {
                    v = v.min(d[idx + n + 1] + diag);
                }
                if i > 0 {
                    v = v.min(d[idx + n - 1] + diag);
                }
            }
            d[idx] = v;
        }
    }
    d
}

/// Linear-interpolated quantile of a sorted slice.
#[inline]
fn quantile_sorted(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.5;
    }
    let pos = q.clamp(0.0, 1.0) * (sorted.len() - 1) as f32;
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let f = pos - lo as f32;
    sorted[lo] + (sorted[hi] - sorted[lo]) * f
}

/// 3×3 separable `[1, 2, 1]` blur pass (two passes = smooth 3×3 gaussian-ish box).
fn blur3x3(src: &[f32], n: usize) -> Vec<f32> {
    let mut tmp = vec![0.0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let l = if i > 0 { src[j * n + i - 1] } else { src[j * n + i] };
            let c = src[j * n + i];
            let r = if i + 1 < n { src[j * n + i + 1] } else { c };
            tmp[j * n + i] = (l + 2.0 * c + r) * 0.25;
        }
    }
    let mut out = vec![0.0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let u = if j > 0 { tmp[(j - 1) * n + i] } else { tmp[j * n + i] };
            let c = tmp[j * n + i];
            let d = if j + 1 < n { tmp[(j + 1) * n + i] } else { c };
            out[j * n + i] = (u + 2.0 * c + d) * 0.25;
        }
    }
    out
}

#[derive(Clone, Copy)]
struct HeapItem {
    elev: f32,
    idx: u32,
}

impl PartialEq for HeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.elev == other.elev && self.idx == other.idx
    }
}
impl Eq for HeapItem {}
impl PartialOrd for HeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for HeapItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .elev
            .partial_cmp(&self.elev)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.idx.cmp(&self.idx))
    }
}

/// Query result for river hydrology at any world pixel `(x, y)`.
#[derive(Clone, Copy, Debug)]
pub struct RiverSample {
    /// Distance (px) from the river centreline (`>= 0`).
    pub dist: f32,
    /// Local river half-width (px) at the nearest segment (`0` if far from any river).
    pub half_w: f32,
    /// Normalized signed distance (`0.0` = centreline, `1.0` = shoreline edge, `> 1.0` = dry).
    pub norm: f32,
    /// Unit downhill flow direction `(fx, fy)` in world coordinates (`y` DOWN).
    pub fx: f32,
    pub fy: f32,
}

impl Default for RiverSample {
    fn default() -> Self {
        Self {
            dist: 60.0,
            half_w: 0.0,
            norm: 4.0,
            fx: 0.0,
            fy: 1.0,
        }
    }
}

/// One headwater where a river chain starts (mountain spring / glacial tarn).
#[derive(Clone, Copy, Debug)]
pub struct RiverSource {
    pub x: f32,
    pub y: f32,
    /// Accumulated flux (raw rain units) at the headwater cell.
    pub flux: f32,
    /// Base water half-width of the channel at the headwater.
    pub half_w: f32,
    /// Macro elevation at the source (`> 0.30` is mountain terrain).
    pub elev: f32,
    /// Widest channel half-width (px) reached by this chain further downstream.
    pub max_half_w: f32,
    /// Total chain length (px).
    pub length: f32,
    /// True when the chain empties into the sea (estuary).
    pub reaches_sea: bool,
}

/// One river mouth where a chain reaches the open sea (estuary).
///
/// The channel is continued across the shoreline (following the flow direction) and
/// well into open water, so `river_at(mouth.x, mouth.y)` is river water overlapping
/// open sea. The half-width flares smoothly from the trunk width to `half_w_mouth`
/// over the final stretch; `river_mouths.len()` always equals the number of sources
/// with `reaches_sea`.
#[derive(Clone, Copy, Debug)]
pub struct RiverMouth {
    /// Channel end: a point well inside open sea (`sea_dist > ~0.03`).
    pub x: f32,
    pub y: f32,
    /// Unit seaward flow direction along the mouth reach.
    pub dir_x: f32,
    pub dir_y: f32,
    /// Channel half-width (px) where the centreline crosses the shoreline.
    pub half_w_shore: f32,
    /// Channel half-width (px) at the mouth end (flared estuary, max ~64 px).
    pub half_w_mouth: f32,
    /// Distance (px) from the shoreline crossing to the mouth end.
    pub length: f32,
    /// Raw accumulated flux at the last inland river cell.
    pub flux: f32,
    /// Signed sea distance (`coast_signed_at`) at the mouth end (`> 0` = open sea).
    pub sea_dist: f32,
    /// Centreline point where the channel first crosses the shoreline.
    pub shore_x: f32,
    pub shore_y: f32,
    /// Last inland river polyline point before the straight mouth reach.
    pub land_x: f32,
    pub land_y: f32,
    /// Trunk half-width (px) reference about 200 px upstream of the shoreline (flare reference).
    pub half_w_upstream: f32,
}

/// One sample of a refined river polyline (uniform ~6.5 px spacing).
#[derive(Clone, Copy)]
struct RiverPoint {
    x: f32,
    y: f32,
    half_w: f32,
    fx: f32,
    fy: f32,
    prev: u32,
    next: u32,
}

/// One node of the analytic valley field (V-gorge / floodplain cross-section).
#[derive(Clone, Copy)]
struct ValleyPoint {
    x: f32,
    y: f32,
    /// Valley half-width (px): distance from the river centre to the valley rim.
    vw: f32,
    /// Carve strength at the centre (`0..1`; multiplied by 0.85 when carving height).
    vs: f32,
    /// Knickpoint / waterfall lip strength `0..1` (steady-state stream-power profile
    /// slope jump or a resistant-strata crossing).
    lip: f32,
}

/// Precomputed deterministic complex multi-continent world + real downhill hydrology.
pub struct MacroWorld {
    /// Signed elevation relative to sea level (`< 0` ocean, `0..0.06` beach, `> 0.06` land, up to `1.0` peak).
    pub elev: Vec<f32>,
    /// Erosion field (`0..1`; high = wide flat plains/forests/deserts, low = craggy mountains).
    pub erosion: Vec<f32>,
    /// Orographic moisture multiplier (`0..1.4`) from prevailing wind across mountain ridges.
    pub rain: Vec<f32>,
    /// Signed coast field (`< 0` inside water, `0` shoreline, `> 0` inland).
    pub coast: Vec<f32>,
    /// True only on rare, large, deep inland lakes.
    pub lake: Vec<bool>,
    /// Normalized river flux (`0` dry, `> 0` real accumulated river).
    pub flux: Vec<f32>,
    /// Normalized sediment / deposition signal (`0..=1` per macro cell): alluvial
    /// fines/gravel on gentle high-accumulation valley floors plus thermal talus on
    /// steep mountain flanks. Forced to `0` across the infinite-world seam core.
    pub sediment: Vec<f32>,
    /// Folded Peaks & Valleys from the weirdness noise (`0..1`; 1 on ridges/peaks).
    pub pv: Vec<f32>,
    /// Independent low-frequency cliffiness noise (`0..1`); gates where cliffs exist
    /// and leaves natural gaps / passes where low.
    pub cliffiness: Vec<f32>,
    /// Low-frequency resistant-lithology caprock mask (`0..1`) for arid mesas/buttes.
    pub caprock: Vec<f32>,
    /// Regionally coherent strata datum (`0..1`, 1–3 km wavelength); neighbouring
    /// mesas share consistent caprock top levels.
    pub strata: Vec<f32>,
    /// True chamfer distance (px) from land cells to the nearest ocean cell (lakes do
    /// not count); `0` in the ocean and inside the deep-ocean seam core.
    pub coast_dist: Vec<f32>,
    /// Chamfer distance (px) from every cell to the nearest active river cell.
    pub river_dist: Vec<f32>,
    /// Central-difference slope of the smooth macro elevation, normalised `0..1`.
    pub slope: Vec<f32>,
    /// Upwind precipitation advection result calibrated to `100..=3500 mm`.
    pub precip_mm: Vec<f32>,
    /// Water-table wetness `0..=1` (alluvial fill + river + coastal proximity, gated by
    /// low flat ground); zero in the ocean and seam core.
    pub water_table: Vec<f32>,
    /// Strahler stream order (D8 draining tree; `0` ocean).
    pub river_order: Vec<u8>,
    /// Typed lake kind per cell: 0 = none, 1 = glacial tarn, 2 = valley/ribbon lake,
    /// 3 = oxbow, 4 = coastal lagoon, 5 = playa/oasis. `lake[i]` is true iff kind != 0.
    pub lake_kind: Vec<u8>,
    /// Per-region land-only potential-temperature quantiles (`30%` / `70%`).
    pub temp_q30: f32,
    pub temp_q70: f32,
    /// Per-region land-only aridity-moisture quantiles (`33%` / `67%`).
    pub moist_q33: f32,
    pub moist_q67: f32,
    /// Coarse river valley grid at macro-cell centres (the field uses `valley_at`).
    pub valley: Vec<f32>,
    /// Spatial bucket grid over the river / valley point sets.
    rb_nx: i32,
    rb_ny: i32,
    rp: Vec<RiverPoint>,
    rp_buckets: Vec<Vec<u32>>,
    vp: Vec<ValleyPoint>,
    vp_buckets: Vec<Vec<u32>>,
    /// Mountain headwater origins of the river chains, largest flux first.
    pub river_sources: Vec<RiverSource>,
    /// Every chain that reaches the sea has exactly one explicit mouth record.
    pub river_mouths: Vec<RiverMouth>,
    pub river_seg_count: usize,
    /// Length-weighted mean path/chord ratio of long river chains (sinuosity).
    pub river_sinuosity: f32,
    pub ocean_cells: usize,
    pub lake_cells: usize,
}

impl MacroWorld {
    /// Generate a complex multi-continent world, rain-shadow moisture, lakes, and rivers.
    pub fn build(seed: u64) -> Self {
        let mut r = SplitMix64::new(seed ^ 0x574F_524C_4447_454E);
        let s_wx = r.next_u64();
        let s_wy = r.next_u64();
        let s_c1 = r.next_u64();
        let s_c2 = r.next_u64();
        let s_c3 = r.next_u64();
        let s_e1 = r.next_u64();
        let s_e2 = r.next_u64();
        let s_r1 = r.next_u64();
        let s_r2 = r.next_u64();
        let s_rc = r.next_u64();
        let s_rain = r.next_u64();
        let s_guide = r.next_u64();
        let s_meander = r.next_u64();
        let s_arch = r.next_u64();
        let s_weird = r.next_u64();
        let s_cliff = r.next_u64();
        let s_cap = r.next_u64();
        let s_strata = r.next_u64();
        let s_lat = r.next_u64();
        let s_lat2 = r.next_u64();

        // Seed-driven macro world variety (NOT every seed looks identical!):
        // shifts land/ocean ratio between archipelagos, twin continents, and vast mainlands.
        let cont_bias = ((s_arch & 0xFF) as f32 / 255.0 - 0.5) * 0.14 + 0.04;
        let tec_ang = (((s_arch >> 8) & 0xFFFF) as f32 / 65535.0) * std::f32::consts::PI;
        let (tca, tsa) = (tec_ang.cos(), tec_ang.sin());
        let wind_ang = (((s_arch >> 24) & 0xFFFF) as f32 / 65535.0) * std::f32::consts::TAU;
        let (wind_dx, wind_dy) = (wind_ang.cos(), wind_ang.sin());

        let n = MACRO_N;
        let total = n * n;
        let mut raw_elev = vec![-0.4f32; total];
        let mut erosion = vec![0.5f32; total];
        let mut pv = vec![0.5f32; total];
        let mut cliffiness = vec![0.5f32; total];
        let mut caprock = vec![0.5f32; total];
        let mut strata = vec![0.5f32; total];
        let mut rain = vec![0.7f32; total];

        // 1. Multi-continent warped continentalness + tectonic ridge chains + wide flat plains.
        for j in 0..n {
            let y = -WORLD_HALF + (j as f32 + 0.5) * MACRO_CELL;
            for i in 0..n {
                let x = -WORLD_HALF + (i as f32 + 0.5) * MACRO_CELL;
                let idx = j * n + i;

                // Strong 2-stage domain warp creates intricate fjords, straits, islands & bays.
                let wx1 = 980.0 * perlin2(s_wx, x * 0.00018 + 2.1, y * 0.00017 - 3.7);
                let wy1 = 980.0 * perlin2(s_wy, x * 0.00017 - 4.3, y * 0.00019 + 1.9);
                let wx = wx1 + 310.0 * perlin2(s_wx ^ 0x77, (x + wx1) * 0.00062 - 1.4, (y + wy1) * 0.00058 + 4.3);
                let wy = wy1 + 310.0 * perlin2(s_wy ^ 0x77, (x + wx1) * 0.00058 + 3.2, (y + wy1) * 0.00065 - 2.6);
                let px = x + wx;
                let py = y + wy;

                // Pure multi-octave continentalness (NO circular island falloff!).
                // Generates multiple landmasses, straits, archipelagos, inland seas & coastal shelves.
                let c = cont_bias
                    + 0.78 * perlin2(s_c1, px * 0.00021 + 5.3, py * 0.00022 - 1.7)
                    + 0.36 * perlin2(s_c2, px * 0.00058 - 2.9, py * 0.00055 + 6.4)
                    + 0.17 * perlin2(s_c3, px * 0.00145 + 1.1, py * 0.00140 - 4.2);

                // Erosion: high values (~65% of land) produce broad flat plains, forests, deserts.
                let er = (0.50
                    + 0.56 * perlin2(s_e1, px * 0.00026 - 3.2, py * 0.00025 + 4.1)
                    + 0.22 * perlin2(s_e2, px * 0.00084 + 7.1, py * 0.00079 - 5.3))
                    .clamp(0.0, 1.0);
                erosion[idx] = er;

                // Tectonic coordinates rotated per seed for sweeping natural mountain belts.
                let tx = px * tca - py * tsa;
                let ty = px * tsa + py * tca;
                let r1 = perlin2(s_r1, tx * 0.00038 + 1.7, ty * 0.00068 - 2.9);
                let r2 = perlin2(s_r2, tx * 0.00095 - 4.5, ty * 0.00132 + 3.1);
                let r_cross = perlin2(s_rc, tx * 0.00064 - 2.1, ty * 0.00036 + 5.7);
                let ridge_main = 1.0 - (0.68 * r1.abs() + 0.32 * r2.abs());
                let ridge_cross = 1.0 - r_cross.abs();
                let ridge = ridge_main.max(ridge_cross * 0.84);

                let mtn_pow = (1.0 - smoothstep((er - 0.24) / 0.34)).max(0.0);

                if c <= 0.0 {
                    // Deep ocean → continental shelf → offshore sandbars & reefs.
                    raw_elev[idx] = (c * 1.15).clamp(-0.9, -0.001);
                } else {
                    let inland = smoothstep((c / 0.22).clamp(0.0, 1.0));
                    let plain = 0.035 + 0.11 * (c.clamp(0.0, 0.9)).powf(1.45);
                    let mtn = mtn_pow * inland * (0.20 + 0.74 * ridge.clamp(0.0, 1.0).powf(1.65));
                    let foothills = (1.0 - mtn_pow) * inland * 0.055 * (ridge - 0.50).max(0.0);
                    // Broad organic slope guide prevents parallel D8 river lines across plains.
                    let guide = 0.048 * perlin2(s_guide, px * 0.00052 - 2.0, py * 0.00050 + 3.0)
                        + 0.022 * perlin2(s_guide ^ 0xA1B2, px * 0.00125 + 6.0, py * 0.00118 - 4.0);
                    raw_elev[idx] = (plain + mtn + foothills + guide * inland).clamp(0.003, 1.0);
                }

                // Infinite-region seam: sink the outer REGION_BORDER px of the region
                // smoothly into deep ocean. The inner REGION_CORE px stay at a constant
                // floor (wider than the coast blur), so a neighbouring region's identical
                // floor joins seamlessly at the shared edge.
                let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
                let land = smoothstep((edge_d - REGION_CORE) / (REGION_BORDER - REGION_CORE));
                raw_elev[idx] = SEAM_ELEV + (raw_elev[idx] - SEAM_ELEV) * land;

                // Folded Peaks & Valleys from a low-frequency weirdness noise (the 3-field
                // terrain driver alongside continentalness and erosion).
                let w = 0.72 * perlin2(s_weird, x * 0.00032 + 1.7, y * 0.00029 - 2.3)
                    + 0.28 * perlin2(s_weird ^ 0x9E37, x * 0.00085 - 4.1, y * 0.00079 + 3.3);
                pv[idx] = (1.0 - (3.0 * w.abs() - 2.0).abs()).clamp(0.0, 1.0);
                // Factorio-FFF-219-style low-frequency multioctave cliffiness noise.
                cliffiness[idx] = fbm01(s_cliff, x, y, 0.00062, 3, 0.5);
                // Low-frequency resistant-lithology caprock mask.
                caprock[idx] = fbm01(s_cap, x, y, 0.00047, 2, 0.5);
                // Regional coherent strata datum (≈ 2.6 km primary, 1.1 km secondary).
                let st = 0.74 * perlin2(s_strata, x * 0.00038 + 3.4, y * 0.00034 - 4.8)
                    + 0.26 * perlin2(s_strata ^ 0x57A7, x * 0.00092 - 2.2, y * 0.00088 + 5.4);
                strata[idx] = (0.5 + 0.58 * st).clamp(0.0, 1.0);
                if edge_d <= REGION_CORE {
                    // Keep every non-elevation grid field identical inside the seam
                    // core too, so either adjacent region answers the same values.
                    erosion[idx] = 0.8;
                    rain[idx] = 0.7;
                    pv[idx] = 0.5;
                    cliffiness[idx] = 0.5;
                    caprock[idx] = 0.5;
                    strata[idx] = 0.5;
                }
            }
        }

        // 3. Identify ocean & connected sea basins (flood fill from border sea cells,
        //    plus any large enclosed inland sea with >= 140 cells below sea level).
        let mut ocean = vec![false; total];
        let mut stack: Vec<usize> = Vec::new();
        for i in 0..n {
            for &idx in &[i, (n - 1) * n + i, i * n, i * n + (n - 1)] {
                if !ocean[idx] && raw_elev[idx] <= 0.0 {
                    ocean[idx] = true;
                    stack.push(idx);
                }
            }
        }
        while let Some(idx) = stack.pop() {
            let x = (idx % n) as i32;
            let y = (idx / n) as i32;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let nx = x + dx;
                let ny = y + dy;
                if nx >= 0 && ny >= 0 && nx < n as i32 && ny < n as i32 {
                    let ni = ny as usize * n + nx as usize;
                    if !ocean[ni] && raw_elev[ni] <= 0.0 {
                        ocean[ni] = true;
                        stack.push(ni);
                    }
                }
            }
        }
        // Promote large interior basins below sea level into real inland seas / bays!
        let mut sea_seen = ocean.clone();
        for start in 0..total {
            if sea_seen[start] || raw_elev[start] > 0.0 {
                continue;
            }
            let mut comp = Vec::new();
            let mut q = vec![start];
            sea_seen[start] = true;
            while let Some(u) = q.pop() {
                comp.push(u);
                let ux = (u % n) as i32;
                let uy = (u / n) as i32;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let nx = ux + dx;
                    let ny = uy + dy;
                    if nx >= 0 && ny >= 0 && nx < n as i32 && ny < n as i32 {
                        let ni = ny as usize * n + nx as usize;
                        if !sea_seen[ni] && raw_elev[ni] <= 0.0 {
                            sea_seen[ni] = true;
                            q.push(ni);
                        }
                    }
                }
            }
            if comp.len() >= 140 {
                for u in comp {
                    ocean[u] = true;
                }
            }
        }
        let ocean_cells = ocean.iter().filter(|&&o| o).count();

        // 3b. True chamfer distance (px) from every cell to the nearest ocean cell. Lakes
        // are excluded (they are not in `ocean`); the deep-ocean seam core is ocean on
        // both sides so this is identically 0.0 there.
        let coast_dist = chamfer_distance(&ocean, n, MACRO_CELL);

        // 3c. Pre-terrace thermal talus relaxation: two conservative passes over the
        // continuous inner-land elevation smooth only sharp local extrema (needle
        // spikes and pits), preserving mountain massifs and the seam.
        for _ in 0..2 {
            let src = raw_elev.clone();
            for j in 1..n - 1 {
                let y = -WORLD_HALF + (j as f32 + 0.5) * MACRO_CELL;
                for i in 1..n - 1 {
                    let idx = j * n + i;
                    if ocean[idx] || raw_elev[idx] <= 0.0 {
                        continue;
                    }
                    let x = -WORLD_HALF + (i as f32 + 0.5) * MACRO_CELL;
                    let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
                    if edge_d <= REGION_CORE {
                        continue;
                    }
                    let mut sum = 0.0f32;
                    let mut cnt = 0.0f32;
                    for (di, dj) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                        let ni = (i as i32 + di) as usize;
                        let nj = (j as i32 + dj) as usize;
                        let u = nj * n + ni;
                        if ocean[u] || src[u] <= 0.0 {
                            continue;
                        }
                        sum += src[u];
                        cnt += 1.0;
                    }
                    if cnt < 2.0 {
                        continue;
                    }
                    let mean = sum / cnt;
                    let delta = src[idx] - mean;
                    // Half-relax only meaningful spikes/pits (> 0.008 elevation units).
                    if delta.abs() > 0.008 {
                        raw_elev[idx] = src[idx] - 0.5 * delta;
                    }
                }
            }
        }

        // 3d. Central-difference slope of the smooth macro elevation, normalised 0..1.
        let mut slope = vec![0.0f32; total];
        for j in 0..n {
            for i in 0..n {
                let idx = j * n + i;
                if ocean[idx] {
                    continue;
                }
                let il = i.saturating_sub(1);
                let ir = (i + 1).min(n - 1);
                let ju = j.saturating_sub(1);
                let jd = (j + 1).min(n - 1);
                let dx = (raw_elev[j * n + ir] - raw_elev[j * n + il])
                    / ((ir - il).max(1) as f32 * MACRO_CELL);
                let dy = (raw_elev[jd * n + i] - raw_elev[ju * n + i])
                    / ((jd - ju).max(1) as f32 * MACRO_CELL);
                let mag = (dx * dx + dy * dy).sqrt();
                slope[idx] = (mag / 0.0022).clamp(0.0, 1.0);
            }
        }

        // 4. Priority-Flood depression filling (guarantees downhill drainage everywhere!).
        let mut filled = raw_elev.clone();
        let mut visited = ocean.clone();
        let mut heap: BinaryHeap<HeapItem> = BinaryHeap::new();
        for idx in 0..total {
            if ocean[idx] {
                filled[idx] = raw_elev[idx].min(0.0);
                heap.push(HeapItem {
                    elev: filled[idx],
                    idx: idx as u32,
                });
            } else if idx % n == 0 || idx % n == n - 1 || idx / n == 0 || idx / n == n - 1 {
                visited[idx] = true;
                filled[idx] = raw_elev[idx].max(0.002);
                heap.push(HeapItem {
                    elev: filled[idx],
                    idx: idx as u32,
                });
            }
        }
        const DIRS: [(i32, i32, f32); 8] = [
            (1, 0, 1.0),
            (-1, 0, 1.0),
            (0, 1, 1.0),
            (0, -1, 1.0),
            (1, 1, 1.4142135),
            (-1, 1, 1.4142135),
            (1, -1, 1.4142135),
            (-1, -1, 1.4142135),
        ];
        let mut parent = vec![u32::MAX; total];
        while let Some(item) = heap.pop() {
            let idx = item.idx as usize;
            let x = (idx % n) as i32;
            let y = (idx / n) as i32;
            for (dx, dy, _) in DIRS {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= n as i32 || ny >= n as i32 {
                    continue;
                }
                let ni = ny as usize * n + nx as usize;
                if visited[ni] {
                    continue;
                }
                visited[ni] = true;
                parent[ni] = idx as u32;
                let min_e = item.elev + 0.0004;
                if filled[ni] < min_e {
                    filled[ni] = min_e;
                }
                heap.push(HeapItem {
                    elev: filled[ni],
                    idx: ni as u32,
                });
            }
        }

        // Only genuinely LARGE deep filled basins become real inland lakes (no pond spam!).
        let mut lake = vec![false; total];
        let mut lake_seen = vec![false; total];
        for start in 0..total {
            if ocean[start] || lake_seen[start] || filled[start] - raw_elev[start] < 0.055 {
                continue;
            }
            let mut comp = Vec::new();
            let mut q = vec![start];
            lake_seen[start] = true;
            while let Some(u) = q.pop() {
                comp.push(u);
                let ux = (u % n) as i32;
                let uy = (u / n) as i32;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let nx = ux + dx;
                    let ny = uy + dy;
                    if nx >= 0 && ny >= 0 && nx < n as i32 && ny < n as i32 {
                        let ni = ny as usize * n + nx as usize;
                        if !ocean[ni] && !lake_seen[ni] && filled[ni] - raw_elev[ni] >= 0.032 {
                            lake_seen[ni] = true;
                            q.push(ni);
                        }
                    }
                }
            }
            if comp.len() >= 24 {
                for u in comp {
                    lake[u] = true;
                }
            }
        }
        let lake_cells = lake.iter().filter(|&&l| l).count();

        // 4b. Upwind precipitation advection. Atmospheric moisture `q` is integrated
        //     upwind along the prevailing wind, recharged over water and (weakly) over
        //     land, rained out on rises and where it exceeds the local holding capacity.
        //     Two 3×3 blur passes remove the upwind pass-corridor artifacts, then the
        //     land distribution is quantile-calibrated to 100..=3500 mm.
        let wind_len = (wind_dx * wind_dx + wind_dy * wind_dy).sqrt().max(1e-4);
        let (wux, wuy) = (wind_dx / wind_len, wind_dy / wind_len);
        let cell_center = |idx: usize| -> (f32, f32) {
            (
                -WORLD_HALF + (idx % n) as f32 * MACRO_CELL + 0.5 * MACRO_CELL,
                -WORLD_HALF + (idx / n) as f32 * MACRO_CELL + 0.5 * MACRO_CELL,
            )
        };
        let mut adv_order: Vec<usize> = (0..total).collect();
        adv_order.sort_by(|&a, &b| {
            let (ax, ay) = cell_center(a);
            let (bx, by) = cell_center(b);
            (ax * wux + ay * wuy)
                .partial_cmp(&(bx * wux + by * wuy))
                .unwrap_or(Ordering::Equal)
        });
        let mut q = vec![0.0f32; total];
        let mut precip_raw = vec![0.0f32; total];
        for &idx in &adv_order {
            let (cx, cy) = cell_center(idx);
            let ux = cx - wux * MACRO_CELL;
            let uy = cy - wuy * MACRO_CELL;
            let q_up = Self::sample_grid(&q, ux, uy, 0.0).clamp(0.0, 1.0);
            let mut qc = q_up;
            if ocean[idx] || lake[idx] {
                qc += 0.12 * (1.0 - qc);
            } else {
                qc += 0.06 * (1.0 - qc) * 0.6;
            }
            let e_up = Self::sample_grid(&filled, ux, uy, 0.0);
            let rise = (filled[idx] - e_up).max(0.0);
            let hold = 1.0 - 0.6 * filled[idx].max(0.0);
            let p = qc * 0.06 + (qc - hold).max(0.0) + 1.4 * qc * rise;
            qc = (qc - p).clamp(0.0, 1.0);
            q[idx] = qc;
            precip_raw[idx] = p.max(0.0);
        }
        let mut precip_blur = precip_raw;
        for _ in 0..8 {
            precip_blur = blur3x3(&precip_blur, n);
        }

        // Land-only precipitation quantiles (for 100..=3500 mm calibration).
        let mut land_p: Vec<f32> = Vec::new();
        for idx in 0..total {
            let (x, y) = cell_center(idx);
            let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
            if !ocean[idx] && !lake[idx] && edge_d > REGION_CORE {
                land_p.push(precip_blur[idx]);
            }
        }
        land_p.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        let p_lo = land_p.first().copied().unwrap_or(0.0);
        let p_hi = land_p.last().copied().unwrap_or(1.0);
        let ln35 = 35.0f32.ln();
        let mut rain = vec![0.0f32; total];
        for idx in 0..total {
            let (x, y) = cell_center(idx);
            let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
            if edge_d <= REGION_CORE {
                // Exact seam-core invariant.
                rain[idx] = 0.7;
                continue;
            }
            let p = precip_blur[idx];
            let q01 = if land_p.len() > 1 && p_hi > p_lo {
                let below = land_p.partition_point(|&v| v < p) as f32;
                let above = land_p.partition_point(|&v| v <= p) as f32;
                (0.5 * (below + above) / land_p.len() as f32).clamp(0.0, 1.0)
            } else {
                0.5
            };
            rain[idx] = q01;
        }
        // Smooth the rank-quantile moisture field at continental scale (downsample
        // 256→32 = 320 px cells, 6× blur3x3 → σ ≈ 640 px, bilinear upsample back to
        // 256×256) so windward/rain-shadow belts span broad RPG biome regions instead
        // of jumping from desert to rainforest inside a single screen window.
        const CN: usize = 16;
        const BLOCK: usize = MACRO_N / CN;
        let mut coarse = vec![0.0f32; CN * CN];
        for cy in 0..CN {
            for cx in 0..CN {
                let mut acc = 0.0f32;
                for dy in 0..BLOCK {
                    let row = (cy * BLOCK + dy) * n + cx * BLOCK;
                    for dx in 0..BLOCK {
                        acc += rain[row + dx];
                    }
                }
                coarse[cy * CN + cx] = acc / ((BLOCK * BLOCK) as f32);
            }
        }
        for _ in 0..4 {
            coarse = blur3x3(&coarse, CN);
        }
        let mut rain_smooth = vec![0.0f32; total];
        let inv_block = 1.0 / BLOCK as f32;
        for gy in 0..n {
            let fy = ((gy as f32 + 0.5) * inv_block - 0.5).clamp(0.0, (CN - 1) as f32);
            let y0 = fy.floor() as usize;
            let y1 = (y0 + 1).min(CN - 1);
            let ty = fy - y0 as f32;
            for gx in 0..n {
                let fx = ((gx as f32 + 0.5) * inv_block - 0.5).clamp(0.0, (CN - 1) as f32);
                let x0 = fx.floor() as usize;
                let x1 = (x0 + 1).min(CN - 1);
                let tx = fx - x0 as f32;
                let a = coarse[y0 * CN + x0] + (coarse[y0 * CN + x1] - coarse[y0 * CN + x0]) * tx;
                let b = coarse[y1 * CN + x0] + (coarse[y1 * CN + x1] - coarse[y1 * CN + x0]) * tx;
                rain_smooth[gy * n + gx] = a + (b - a) * ty;
            }
        }
        let mut precip_mm = vec![0.0f32; total];
        for idx in 0..total {
            let (x, y) = cell_center(idx);
            let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
            if edge_d <= REGION_CORE {
                precip_mm[idx] = 100.0 * (0.7 * ln35).exp();
                rain_smooth[idx] = 0.7;
                continue;
            }
            precip_mm[idx] = 100.0 * (rain_smooth[idx].clamp(0.0, 1.0) * ln35).exp();
        }
        let rain = rain_smooth;
        let _ = (p_lo, p_hi);

        // 5. D8 steepest-descent routing (kept for crisp, topologically linked river
        //    chains) + Freeman p ≈ 1.1 multiple-flow-direction accumulation (smooth
        //    widths) + Strahler stream order on the D8 tree. A strong headwater source
        //    term on craggy high mountains makes rivers originate in the big ranges.
        let mut order: Vec<usize> = (0..total).filter(|&i| !ocean[i]).collect();
        order.sort_by(|&a, &b| filled[b].partial_cmp(&filled[a]).unwrap_or(Ordering::Equal));
        let mut flux = vec![0.0f32; total];
        let mut flow_to = vec![u32::MAX; total];
        let mut river_order = vec![0u8; total];
        const MFD_P: f32 = 1.1;
        for &idx in &order {
            let x = (idx % n) as i32;
            let y = (idx / n) as i32;
            let mut best = parent[idx];
            let mut best_slope = 0.0f32;
            let e0 = filled[idx];
            for (dx, dy, dist_w) in DIRS {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= n as i32 || ny >= n as i32 {
                    continue;
                }
                let ni = ny as usize * n + nx as usize;
                let sl = (e0 - filled[ni]) / dist_w;
                if sl > best_slope {
                    best_slope = sl;
                    best = ni as u32;
                }
            }
            flow_to[idx] = best;
            // Mountain headwater source: craggy high ground (low erosion, high elevation)
            // injects several times the local rain so headwaters start in the ranges.
            let mtn = smoothstep((raw_elev[idx] - 0.30) / 0.18)
                * (1.0 - smoothstep((erosion[idx] - 0.30) / 0.24));
            flux[idx] += rain[idx] * (1.0 + 5.0 * mtn);
            // Multiple-flow-direction distribution: every strictly lower neighbour takes
            // a share ∝ slope^1.1 (Freeman p ≈ 1.1).
            let e0 = filled[idx];
            let mut wgt = [0.0f32; 8];
            let mut wsum = 0.0f32;
            for (d, &(dx, dy, dist_w)) in DIRS.iter().enumerate() {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= n as i32 || ny >= n as i32 {
                    continue;
                }
                let ni = ny as usize * n + nx as usize;
                let drop = e0 - filled[ni];
                if drop > 1e-7 {
                    let w = (drop / dist_w).powf(MFD_P);
                    wgt[d] = w;
                    wsum += w;
                }
            }
            if wsum > 1e-12 {
                let f = flux[idx];
                for (d, &(dx, dy, _)) in DIRS.iter().enumerate() {
                    if wgt[d] <= 0.0 {
                        continue;
                    }
                    let ni = (y + dy) as usize * n + (x + dx) as usize;
                    if !ocean[ni] {
                        flux[ni] += f * wgt[d] / wsum;
                    }
                }
            } else if best != u32::MAX && !ocean[best as usize] {
                flux[best as usize] += flux[idx];
            }
            // Strahler stream order on the D8 tree (children are always processed first
            // because filled elevations strictly decrease downstream).
            let c = river_order[idx].max(1);
            river_order[idx] = c;
            if best != u32::MAX {
                let p = best as usize;
                if !ocean[p] {
                    let po = river_order[p];
                    if po == 0 || po < c {
                        river_order[p] = c;
                    } else if po == c {
                        river_order[p] = c.saturating_add(1);
                    }
                }
            }
        }
        // Calibrate the Leopold–Maddock width law for this region. A channel starts at
        // the 1.9 px minimum at the initiation flux and grows with `sqrt(flux − flux_min)`
        // to the 44 px trunk cap at the 99.5th-percentile land flux.
        let mut land_flux: Vec<f32> = (0..total)
            .filter(|&i| !ocean[i] && !lake[i])
            .map(|i| flux[i])
            .collect();
        land_flux.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        let flux_p995 = quantile_sorted(&land_flux, 0.995);
        let flux_span = (flux_p995 - RIVER_FLUX_MIN).max(1.0);

        // 5b. Sediment / deposition signal (normalized `0..1` per macro cell):
        //     alluvial fines & gravel collect on gentle, high-accumulation valley floors
        //     and decelerating lower slopes; thermal talus gathers on steep, little-eroded
        //     mountain flanks. Forced to 0 in water/lakes and inside the seam core so
        //     adjacent infinite-world regions answer identically along every seam.
        let mut sediment = vec![0.0f32; total];
        let ln_flux_max = (1.0 + flux.iter().copied().fold(1.0f32, f32::max)).ln().max(1e-4);
        for j in 0..n {
            for i in 0..n {
                let idx = j * n + i;
                if ocean[idx] || lake[idx] {
                    continue;
                }
                let x = -WORLD_HALF + (i as f32 + 0.5) * MACRO_CELL;
                let y = -WORLD_HALF + (j as f32 + 0.5) * MACRO_CELL;
                let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
                if edge_d <= REGION_CORE {
                    continue;
                }
                // Steepest local descent of the filled surface (elevation fraction / cell).
                let e0 = filled[idx];
                let mut slope = 0.0f32;
                for (dx, dy, dist_w) in DIRS {
                    let nx = i as i32 + dx;
                    let ny = j as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= n as i32 || ny >= n as i32 {
                        continue;
                    }
                    let ni = ny as usize * n + nx as usize;
                    let drop = (e0 - filled[ni]) / dist_w;
                    if drop > slope {
                        slope = drop;
                    }
                }
                // Log-normalized flow accumulation: rivers/floodplains carry the load.
                let acc = ((1.0 + flux[idx]).ln() / ln_flux_max).clamp(0.0, 1.0);
                // Alluvium: high accumulation on gentle low slopes (decelerating flow).
                let gentle = 1.0 - smoothstep((slope - 0.0015) / 0.006);
                let alluvial = acc * gentle;
                // Talus: coarse debris on steep, little-eroded mountain flanks.
                let er = erosion[idx];
                let talus = smoothstep((slope - 0.004) / 0.012) * (1.0 - er).clamp(0.0, 1.0);
                sediment[idx] = (alluvial * 0.85 + talus * 0.55).clamp(0.0, 1.0);
            }
        }
        // 3×3 box smooth to kill macro-cell blocks, then re-zero water, lakes and the
        // seam core so the seam invariant is exact.
        let mut sediment_blur = sediment.clone();
        for j in 1..n - 1 {
            for i in 1..n - 1 {
                let idx = j * n + i;
                sediment_blur[idx] = (sediment[idx] * 4.0
                    + sediment[idx - 1]
                    + sediment[idx + 1]
                    + sediment[idx - n]
                    + sediment[idx + n])
                    * 0.125;
            }
        }
        for j in 0..n {
            for i in 0..n {
                let idx = j * n + i;
                let x = -WORLD_HALF + (i as f32 + 0.5) * MACRO_CELL;
                let y = -WORLD_HALF + (j as f32 + 0.5) * MACRO_CELL;
                let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
                if ocean[idx] || lake[idx] || edge_d <= REGION_CORE {
                    sediment_blur[idx] = 0.0;
                }
            }
        }


        // 6. River network: trace mountain headwater chains down the D8 drainage, refine
        //    each chain into a smooth meandering polyline (Chaikin + arc resample +
        //    curvature-damped sinusoidal meanders), grow widths with sqrt(flux) into big
        //    trunks, and derive the analytic valley field from the final polylines.
        let active: Vec<bool> = (0..total)
            .map(|i| !ocean[i] && !lake[i] && flux[i] >= RIVER_FLUX_MIN)
            .collect();
        let width_of = |f: f32| -> f32 {
            let q = ((f - RIVER_FLUX_MIN) / flux_span).clamp(0.0, 1.0);
            (R_W_MIN + (R_W_MAX - R_W_MIN) * q.powf(0.7)).clamp(R_W_MIN, R_W_MAX)
        };
        // Upstream active-neighbour count.
        let mut ups = vec![0u32; total];
        for v in 0..total {
            if active[v] {
                let d = flow_to[v];
                if d != u32::MAX && active[d as usize] {
                    ups[d as usize] += 1;
                }
            }
        }
        // Headwater sources (active cells with no active upstream; lake-fed outlets are
        // not mountain springs).
        let mut heads: Vec<usize> = Vec::new();
        for v in 0..total {
            if !active[v] || ups[v] != 0 {
                continue;
            }
            let i = (v % n) as i32;
            let j = (v / n) as i32;
            let mut lake_fed = false;
            for (dx, dy) in [
                (-1i32, -1i32), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1),
            ] {
                let ni = i + dx;
                let nj = j + dy;
                if ni >= 0 && nj >= 0 && ni < n as i32 && nj < n as i32 {
                    let u = nj as usize * n + ni as usize;
                    if (lake[u] || ocean[u]) && flow_to[u] == v as u32 {
                        lake_fed = true;
                    }
                }
            }
            if !lake_fed {
                heads.push(v);
            }
        }
        heads.sort_by(|&a, &b| flux[b].partial_cmp(&flux[a]).unwrap_or(Ordering::Equal));

        // 6a. Steady-state stream-power river bed profile (`S ∝ A^-0.45`): calibrate the
        //     global stream-power coefficient from the active network, then flag sharp
        //     bed-slope jumps in highland terrain and sparse resistant-strata crossings
        //     as knickpoint / waterfall lips.
        let mut sp_sum = 0.0f64;
        let mut drop_sum = 0.0f64;
        for v in 0..total {
            if !active[v] {
                continue;
            }
            let d = flow_to[v] as usize;
            if d >= total || !active[d] {
                continue;
            }
            let dx = (d % n) as i32 - (v % n) as i32;
            let dy = (d / n) as i32 - (v / n) as i32;
            let dist = if dx != 0 && dy != 0 { 1.414_213_5f32 } else { 1.0 };
            sp_sum += (flux[v].max(1.0) as f64).powf(-STREAM_POWER_M as f64) * dist as f64;
            drop_sum += (filled[v] - filled[d]).max(0.0) as f64;
        }
        let k_sp = if sp_sum > 1e-9 { (drop_sum / sp_sum) as f32 } else { 0.0 };
        let mut cell_lip = vec![0.0f32; total];
        for v in 0..total {
            if !active[v] || filled[v] <= 0.18 {
                continue;
            }
            let mut lip = 0.0f32;
            let d = flow_to[v] as usize;
            if d < total && active[d] {
                let dx = (d % n) as i32 - (v % n) as i32;
                let dy = (d / n) as i32 - (v / n) as i32;
                let dist = if dx != 0 && dy != 0 { 1.414_213_5f32 } else { 1.0 };
                let actual = (filled[v] - filled[d]).max(0.0);
                let exp = k_sp * flux[v].max(1.0).powf(-STREAM_POWER_M) * dist;
                let ratio = actual / exp.max(1e-5);
                if actual > 0.004 && ratio > 1.9 {
                    lip = ((ratio - 1.9) / 2.6).clamp(0.0, 1.0);
                }
                // The tier bands of `terrain_q` step the land at these continentalness
                // thresholds: a river crossing one falls over the resulting tier cliff.
                for band in [0.30f32, 0.40, 0.52, 0.82] {
                    if filled[v] >= band && filled[d] < band {
                        lip = lip.max(0.88);
                    }
                }
            }
            // Sparse deterministic lips where resistant strata cross a highland river.
            let band = 1.0 - ((strata[v] - 0.50).abs() / 0.022).clamp(0.0, 1.0);
            if filled[v] > 0.24 && band > 0.0 {
                lip = lip.max(0.55 + 0.35 * band);
            }
            cell_lip[v] = lip.clamp(0.0, 1.0);
        }

        // Smooth relaxed node positions (kills D8 stair-stepping).
        let mut node_pos: Vec<(f32, f32)> = vec![(0.0, 0.0); total];
        for idx in 0..total {
            let i = (idx % n) as i32;
            let j = (idx / n) as i32;
            let bx = -WORLD_HALF + (i as f32 + 0.5) * MACRO_CELL;
            let by = -WORLD_HALF + (j as f32 + 0.5) * MACRO_CELL;
            let jh = hash2(s_meander, i, j);
            let wx = 20.0 * perlin2(s_meander ^ 0x1234, bx * 0.0028 + 2.0, by * 0.0026 - 1.0);
            let wy = 20.0 * perlin2(s_meander ^ 0x5678, bx * 0.0026 - 3.0, by * 0.0029 + 4.0);
            node_pos[idx] = (
                bx + wx + (((jh & 0xFF) as f32 / 255.0) - 0.5) * 8.0,
                by + wy + ((((jh >> 8) & 0xFF) as f32 / 255.0) - 0.5) * 8.0,
            );
        }
        for _ in 0..2 {
            let prev = node_pos.clone();
            for idx in 0..total {
                if !active[idx] {
                    continue;
                }
                let nxt = flow_to[idx];
                if nxt != u32::MAX && active[nxt as usize] {
                    let p = prev[idx];
                    let q = prev[nxt as usize];
                    node_pos[idx] = (p.0 * 0.70 + q.0 * 0.30, p.1 * 0.70 + q.1 * 0.30);
                }
            }
        }

        // 6b. Signed coast distance field (needed by the river mouths below).
        let mut coast = vec![0.0f32; total];
        for idx in 0..total {
            if ocean[idx] || lake[idx] {
                coast[idx] = -filled[idx].abs().max(0.02);
            } else {
                coast[idx] = raw_elev[idx].max(0.002);
            }
        }
        let mut coast_blur = coast.clone();
        for j in 1..n - 1 {
            for i in 1..n - 1 {
                let idx = j * n + i;
                let s = coast[idx] * 4.0
                    + coast[idx - 1]
                    + coast[idx + 1]
                    + coast[idx - n]
                    + coast[idx + n];
                coast_blur[idx] = s * 0.125;
            }
        }

        let rb_nx = ((WORLD_HALF * 2.0) / R_BUCKET).ceil() as i32 + 1;
        let rb_ny = rb_nx;
        let mut rp: Vec<RiverPoint> = Vec::new();
        let mut rp_buckets: Vec<Vec<u32>> = vec![Vec::new(); (rb_nx * rb_ny) as usize];
        let mut vp: Vec<ValleyPoint> = Vec::new();
        let mut vp_buckets: Vec<Vec<u32>> = vec![Vec::new(); (rb_nx * rb_ny) as usize];
        let mut valley = vec![0.0f32; total];
        let mut river_sources: Vec<RiverSource> = Vec::new();
        let mut river_mouths: Vec<RiverMouth> = Vec::new();
        let mut river_seg_count = 0usize;
        let mut sin_num = 0.0f64;
        let mut sin_den = 0.0f64;
        let mut visited = vec![false; total];

        #[derive(Clone, Copy)]
        struct Vtx {
            x: f32,
            y: f32,
            hw: f32,
            vw: f32,
            vs: f32,
            flat: f32,
            /// Knickpoint / waterfall lip strength `0..1` carried along the chain.
            lip: f32,
        }
        let lerp_v = |a: Vtx, b: Vtx, t: f32| -> Vtx {
            Vtx {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                hw: a.hw + (b.hw - a.hw) * t,
                vw: a.vw + (b.vw - a.vw) * t,
                vs: a.vs + (b.vs - a.vs) * t,
                flat: a.flat + (b.flat - a.flat) * t,
                lip: a.lip + (b.lip - a.lip) * t,
            }
        };
        let dist2 = |a: (f32, f32), b: (f32, f32)| -> f32 {
            ((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1)).sqrt()
        };
        const STEP: f32 = 6.5f32;
        const TAU: f32 = std::f32::consts::TAU;

        for (ci, &head) in heads.iter().enumerate() {
            if visited[head] {
                continue;
            }
            // Trace downstream from this headwater.
            let mut cells: Vec<usize> = Vec::new();
            let mut cur = head;
            let mut end_kind = 0u8; // 1 ocean, 2 lake, 3 joins an already-built river
            let mut end_cell = cur;
            loop {
                visited[cur] = true;
                cells.push(cur);
                let nxt = flow_to[cur];
                if nxt == u32::MAX {
                    break;
                }
                let nu = nxt as usize;
                if ocean[nu] {
                    end_kind = 1;
                    end_cell = nu;
                    break;
                }
                if lake[nu] {
                    end_kind = 2;
                    end_cell = nu;
                    break;
                }
                if !active[nu] {
                    end_cell = nu;
                    break;
                }
                if visited[nu] {
                    end_kind = 3;
                    end_cell = nu;
                    break;
                }
                cur = nu;
            }
            // Coarse vertices carrying width, valley cross-section and flatness.
            let mut verts: Vec<Vtx> = Vec::with_capacity(cells.len() + 1);
            for (k, &c) in cells.iter().enumerate() {
                let p = node_pos[c];
                let f = flux[c];
                let mut hw = width_of(f);
                let flat = smoothstep((erosion[c] - 0.36) / 0.30);
                // Spring / glacial tarn: the river starts as a small alpine pool.
                // Spring / glacial tarn: a clear alpine pool held over the first
                // 1–2 macro cells, then tapering to a narrow outflow trickle.
                if k == 0 {
                    hw = (hw * 3.0 + 6.0).min(24.0);
                } else if k == 1 {
                    hw = (hw * 2.6 + 5.0).min(19.0);
                } else if k == 2 {
                    hw = (hw * 1.5 + 1.5).min(12.0);
                }
                let vw = (hw * (1.7 + 2.7 * flat) + 7.0 + 24.0 * flat).min(182.0);
                // Valley carve strength grows strongly with channel size: a mountain
                // trickle barely dents its bench (so its spring/tarn sits visibly on
                // the slope), tributaries cut small gullies, trunks cut deep gorges
                // and broad floodplains.
                let wn = (hw / R_W_MAX).clamp(0.0, 1.0);
                let vs = (0.025 + 0.84 * wn.powf(1.35) + 0.16 * flat * wn.sqrt()).clamp(0.025, 1.0);
                verts.push(Vtx {
                    x: p.0,
                    y: p.1,
                    hw,
                    vw,
                    vs,
                    flat,
                    lip: cell_lip[c],
                });
            }
            let last = *cells.last().unwrap();
            let lp = node_pos[last];
            let last_hw = width_of(flux[last]);
            let last_flat = smoothstep((erosion[last] - 0.36) / 0.30);
            match end_kind {
                1 => {
                    // Ocean chain: the land polyline ends at the last inland cell; the
                    // estuary (smooth flare + guaranteed crossing into open sea) is built
                    // after the meander pass, when the refined geometry exists.
                }
                2 => {
                    // Emptying into an inland lake.
                    let ep = node_pos[end_cell];
                    let ex = lp.0 + (ep.0 - lp.0) * 0.4;
                    let ey = lp.1 + (ep.1 - lp.1) * 0.4;
                    let vw = (last_hw * (1.7 + 2.7 * last_flat) + 7.0 + 24.0 * last_flat).min(182.0);
                    let wn = (last_hw / R_W_MAX).clamp(0.0, 1.0);
                    let vs = 0.45 * (0.025 + 0.84 * wn.powf(1.35) + 0.16 * last_flat * wn.sqrt()).clamp(0.025, 1.0);
                    verts.push(Vtx {
                        x: ex,
                        y: ey,
                        hw: last_hw * 1.25,
                        vw,
                        vs,
                        flat: last_flat,
                        lip: 0.0,
                    });
                }
                3 => {
                    // Tributary meets an already-built river: end exactly at the junction.
                    let ep = node_pos[end_cell];
                    let vw = (last_hw * (1.7 + 2.7 * last_flat) + 7.0 + 24.0 * last_flat).min(182.0);
                    let wn = (last_hw / R_W_MAX).clamp(0.0, 1.0);
                    let vs = (0.025 + 0.84 * wn.powf(1.35) + 0.16 * last_flat * wn.sqrt()).clamp(0.025, 1.0);
                    verts.push(Vtx {
                        x: ep.0,
                        y: ep.1,
                        hw: last_hw,
                        vw,
                        vs,
                        flat: last_flat,
                        lip: 0.0,
                    });
                }
                _ => {}
            }
            if verts.len() < 2 {
                continue;
            }
            // Chaikin subdivision ×2: smooth quadratic B-spline polyline.
            for _ in 0..2 {
                let mut nv: Vec<Vtx> = Vec::with_capacity(verts.len() * 2);
                nv.push(verts[0]);
                for w in verts.windows(2) {
                    let a = w[0];
                    let b = w[1];
                    nv.push(Vtx {
                        x: a.x * 0.75 + b.x * 0.25,
                        y: a.y * 0.75 + b.y * 0.25,
                        hw: a.hw * 0.75 + b.hw * 0.25,
                        vw: a.vw * 0.75 + b.vw * 0.25,
                        vs: a.vs * 0.75 + b.vs * 0.25,
                        flat: a.flat * 0.75 + b.flat * 0.25,
                        lip: a.lip * 0.75 + b.lip * 0.25,
                    });
                    nv.push(Vtx {
                        x: a.x * 0.25 + b.x * 0.75,
                        y: a.y * 0.25 + b.y * 0.75,
                        hw: a.hw * 0.25 + b.hw * 0.75,
                        vw: a.vw * 0.25 + b.vw * 0.75,
                        vs: a.vs * 0.25 + b.vs * 0.75,
                        flat: a.flat * 0.25 + b.flat * 0.75,
                        lip: a.lip * 0.25 + b.lip * 0.75,
                    });
                }
                nv.push(*verts.last().unwrap());
                verts = nv;
            }
            // Arc-length resample at a uniform ~6.5 px spacing.
            let mut cum: Vec<f32> = Vec::with_capacity(verts.len());
            cum.push(0.0);
            for i in 1..verts.len() {
                cum.push(cum[i - 1] + dist2((verts[i - 1].x, verts[i - 1].y), (verts[i].x, verts[i].y)));
            }
            let total_len = *cum.last().unwrap();
            let n_seg = ((total_len / STEP).floor() as usize).max(1);
            let mut samples: Vec<Vtx> = Vec::with_capacity(n_seg + 2);
            let mut vi = 0usize;
            for m in 0..=n_seg {
                let target = (m as f32 * STEP).min(total_len);
                while vi + 1 < verts.len() - 1 && cum[vi + 1] < target {
                    vi += 1;
                }
                let span = (cum[vi + 1] - cum[vi]).max(1e-4);
                let t = ((target - cum[vi]) / span).clamp(0.0, 1.0);
                samples.push(lerp_v(verts[vi], verts[vi + 1], t));
            }
            let ns = samples.len();
            if ns < 2 {
                continue;
            }
            // Base tangents, curvature & arc position for the meander pass.
            let mut cum_s = vec![0.0f32; ns];
            for i in 1..ns {
                cum_s[i] = cum_s[i - 1]
                    + dist2((samples[i - 1].x, samples[i - 1].y), (samples[i].x, samples[i].y));
            }
            let mut ang = vec![0.0f32; ns];
            for i in 0..ns {
                let a = if i == 0 { samples[0] } else { samples[i - 1] };
                let b = if i + 1 == ns { samples[ns - 1] } else { samples[i + 1] };
                ang[i] = (b.y - a.y).atan2(b.x - a.x);
            }
            let mut curv = vec![0.0f32; ns];
            for i in 1..ns {
                let mut da = ang[i] - ang[i - 1];
                while da > std::f32::consts::PI {
                    da -= TAU;
                }
                while da < -std::f32::consts::PI {
                    da += TAU;
                }
                curv[i] = da.abs() / (cum_s[i] - cum_s[i - 1]).max(1.0);
            }
            let mut kappa = vec![0.0f32; ns];
            for i in 0..ns {
                let lo = i.saturating_sub(2);
                let hi = (i + 2).min(ns - 1);
                kappa[i] = curv[lo..=hi].iter().copied().fold(0.0f32, f32::max);
            }
            // Meander pass: lateral sinusoidal wiggles (wavelength 150–245 px, amplitude
            // growing with width in flat terrain, damped on tight bends and at the ends).
            let ph0 = hash01(s_meander ^ 0xC0FF, ci as i32, 7) * TAU;
            let mut phi = 0.0f32;
            let mut pts: Vec<(f32, f32)> = Vec::with_capacity(ns);
            for i in 0..ns {
                if i > 0 {
                    let ds = cum_s[i] - cum_s[i - 1];
                    // Meander wavelength grows with river width (≈ 180–640 px);
                    // perlin drift keeps it from looking periodic.
                    let hw_m = 0.5 * (samples[i].hw + samples[i - 1].hw);
                    let lam = (180.0 + 15.0 * hw_m)
                        * (0.85 + 0.30 * value1(s_meander ^ 0x9A11, cum_s[i] * 0.0030 + ph0 * 0.3 + ci as f32));
                    phi += TAU * ds / lam;
                }
                let sw = samples[i];
                // Amplitude ≈ 0.10–0.12 × wavelength (naturally winding, no loops) scaled
                // by width; small in steep mountains, full in flat plains.
                let lam_here = 180.0 + 15.0 * sw.hw;
                let amp = (0.12 * lam_here)
                    .min(1.15 * sw.hw + 10.0)
                    .min(80.0)
                    * (0.22 + 0.78 * sw.flat);
                // Ocean-bound chains flatten their final reach so the estuary runs
                // straight out to sea; other chains ease out over the last ~22 px.
                let end_fade = if end_kind == 1 { 70.0 } else { 22.0 };
                let damp = (1.0 - smoothstep((kappa[i] - 0.0018) / 0.0060))
                    * smoothstep((cum_s[i] - 8.0) / 20.0)
                    * smoothstep((cum_s[ns - 1] - cum_s[i] - 6.0) / end_fade);
                let off = amp
                    * damp
                    * ((phi + ph0).sin() + 0.32 * (2.35 * phi + 1.1 + ph0).sin());
                let a = if i == 0 { samples[0] } else { samples[i - 1] };
                let b = if i + 1 == ns { samples[ns - 1] } else { samples[i + 1] };
                let tx = b.x - a.x;
                let ty = b.y - a.y;
                let tl = (tx * tx + ty * ty).sqrt().max(1e-4);
                pts.push((sw.x - ty / tl * off, sw.y + tx / tl * off));
            }
            // ---- Ocean mouths: continue the channel across the shoreline and well
            // into open sea, with a smoothly flared estuary. Finds the exact shoreline
            // crossing from the signed coast field, marches along the flow direction
            // (optionally rotating a little if the ray runs into a headland) and ends
            // at a point that is clearly offshore and flanked by sea on both sides.
            let land_ns = ns;
            let mut mouth_info: Option<RiverMouth> = None;
            let mut pts = pts;
            if end_kind == 1 {
                let lx = pts[land_ns - 1].0;
                let ly = pts[land_ns - 1].1;
                let a = if land_ns >= 2 { pts[land_ns - 2] } else { (lx, ly - 1.0) };
                let mut tlx = lx - a.0;
                let mut tly = ly - a.1;
                let tll = (tlx * tlx + tly * tly).sqrt().max(1e-4);
                tlx /= tll;
                tly /= tll;
                let ep = node_pos[end_cell];
                let mut fdx = ep.0 - lp.0;
                let mut fdy = ep.1 - lp.1;
                let fl = (fdx * fdx + fdy * fdy).sqrt();
                if fl > 1e-3 {
                    fdx /= fl;
                    fdy /= fl;
                } else {
                    fdx = tlx;
                    fdy = tly;
                }
                let dot = tlx * fdx + tly * fdy;
                let (bdx, bdy) = if dot > 0.3 {
                    let bx = tlx * 0.75 + fdx * 0.25;
                    let by = tly * 0.75 + fdy * 0.25;
                    let bl = (bx * bx + by * by).sqrt().max(1e-4);
                    (bx / bl, by / bl)
                } else {
                    (tlx, tly)
                };
                let sea = |px: f32, py: f32| -> f32 { -Self::sample_grid(&coast_blur, px, py, -0.35) };
                let hw_base = samples[land_ns - 1].hw;
                let hw_mouth_t = (hw_base * 1.70).max(hw_base + 1.2).min(64.0);
                let base_ext = (1.9 * hw_mouth_t).max(36.0).min(220.0);
                let angles: [f32; 13] =
                    [0.0, 18.0, -18.0, 36.0, -36.0, 55.0, -55.0, 75.0, -75.0, 95.0, -95.0, 115.0, -115.0];
                let mut chosen: Option<(f32, f32, f32, f32, f32)> = None;
                let mut best_alt: Option<(f32, f32, f32, f32, f32)> = None;
                let mut best_weak: Option<(f32, f32, f32, f32, f32)> = None;
                let mut last_resort: Option<(f32, f32, f32, f32, f32)> = None;
                for &deg in &angles {
                    let ang = deg.to_radians();
                    let (sx, sy) = (bdx * ang.cos() - bdy * ang.sin(), bdx * ang.sin() + bdy * ang.cos());
                    // Keep the whole mouth reach (end + both flanks) inside the macro world.
                    let marg = 6.0;
                    let mut t_world = f32::INFINITY;
                    for (o, d) in [(lx, sx), (ly, sy)] {
                        if d > 1e-4 {
                            t_world = t_world.min((WORLD_HALF - marg - o) / d);
                        } else if d < -1e-4 {
                            t_world = t_world.min((-WORLD_HALF + marg - o) / d);
                        }
                    }
                    if t_world < 16.0 {
                        continue;
                    }
                    // Exact shoreline crossing along this ray (bisection from the 2 px scan).
                    let mut t_shore = 0.0f32;
                    let mut found = sea(lx, ly) > 0.0;
                    if !found {
                        let mut t = 2.0f32;
                        let mut prev_t = 0.0f32;
                        while t <= 420.0 && t <= t_world {
                            if sea(lx + sx * t, ly + sy * t) > 0.0 {
                                found = true;
                                break;
                            }
                            prev_t = t;
                            t += 2.0;
                        }
                        if found {
                            let mut lo = prev_t;
                            let mut hi = t;
                            for _ in 0..7 {
                                let mid = 0.5 * (lo + hi);
                                if sea(lx + sx * mid, ly + sy * mid) > 0.0 {
                                    hi = mid;
                                } else {
                                    lo = mid;
                                }
                            }
                            t_shore = 0.5 * (lo + hi);
                        }
                    }
                    if !found {
                        continue;
                    }
                    // Base extension, clipped so the reach stays inside the world.
                    let eff_ext = base_ext.min((t_world - t_shore).max(0.0));
                    if eff_ext < 8.0 {
                        continue;
                    }
                    if last_resort.is_none() {
                        last_resort = Some((sx, sy, t_shore, t_shore + eff_ext, 0.0));
                    }
                    let score_at = |t_end: f32| -> (f32, f32) {
                        let ex = lx + sx * t_end;
                        let ey = ly + sy * t_end;
                        let pr = (-sy, sx);
                        let c_end = sea(ex, ey);
                        let s1 = sea(ex + pr.0 * hw_mouth_t, ey + pr.1 * hw_mouth_t);
                        let s2 = sea(ex - pr.0 * hw_mouth_t, ey - pr.1 * hw_mouth_t);
                        let tm = t_shore + 0.5 * (t_end - t_shore);
                        let mx = lx + sx * tm;
                        let my = ly + sy * tm;
                        let s3 = sea(mx + pr.0 * hw_mouth_t * 0.8, my + pr.1 * hw_mouth_t * 0.8);
                        let s4 = sea(mx - pr.0 * hw_mouth_t * 0.8, my - pr.1 * hw_mouth_t * 0.8);
                        (c_end.min(s1).min(s2).min(s3).min(s4), c_end)
                    };
                    // Earliest reach (>= base extension) that is clearly open sea on the end
                    // point, both flanks and mid-reach flanks; else the most open reach in
                    // the fallback tiers.
                    let t_lo = t_shore + eff_ext;
                    let t_hi = (t_lo + 560.0).min(t_world);
                    let mut t = t_lo;
                    let mut acc: Option<(f32, f32)> = None;
                    let mut alt: Option<(f32, f32)> = None;
                    let mut weak: Option<(f32, f32)> = None;
                    while t <= t_hi + 1e-3 {
                        let (sc, ce) = score_at(t);
                        if acc.is_none() && ce >= 0.030 && sc >= 0.020 {
                            acc = Some((t, sc));
                        }
                        if ce >= 0.024 && alt.is_none_or(|a| sc > a.1) {
                            alt = Some((t, sc));
                        }
                        if ce >= 0.014 && sc >= 0.002 && weak.is_none_or(|a| sc > a.1) {
                            weak = Some((t, sc));
                        }
                        t += 4.0;
                    }
                    if let Some((tb, sc)) = acc {
                        chosen = Some((sx, sy, t_shore, tb, sc));
                        break;
                    }
                    if let Some((tb, sc)) = alt {
                        if best_alt.is_none_or(|b| sc > b.4) {
                            best_alt = Some((sx, sy, t_shore, tb, sc));
                        }
                    }
                    if let Some((tb, sc)) = weak {
                        if best_weak.is_none_or(|b| sc > b.4) {
                            best_weak = Some((sx, sy, t_shore, tb, sc));
                        }
                    }
                }
                let chosen = chosen.or(best_alt).or(best_weak).or(last_resort);
                if let Some((sx, sy, mut t_shore, mut t_end, _)) = chosen {
                    // If the ray grazes a concave shoreline lip (re-entering tiny negative
                    // `coast_signed_at` shortly past the first crossing), advance `t_shore`
                    // to the last land→sea crossing before the mouth end so open water starts
                    // cleanly immediately past `shore_x, shore_y`.
                    {
                        let mut last_land = -1.0f32;
                        let mut ts = t_shore;
                        let scan_lim = (t_shore + 64.0).min(t_end - 8.0);
                        while ts <= scan_lim {
                            if sea(lx + sx * ts, ly + sy * ts) <= 0.0 {
                                last_land = ts;
                            }
                            ts += 2.0;
                        }
                        if last_land >= 0.0 {
                            let mut lo = last_land;
                            let mut hi = (last_land + 2.5).min(t_end);
                            for _ in 0..7 {
                                let mid = 0.5 * (lo + hi);
                                if sea(lx + sx * mid, ly + sy * mid) > 0.0 {
                                    hi = mid;
                                } else {
                                    lo = mid;
                                }
                            }
                            t_shore = hi;
                            let min_end = t_shore + base_ext;
                            let ex = lx + sx * min_end;
                            let ey = ly + sy * min_end;
                            if t_end < min_end && ex.abs() <= WORLD_HALF - 4.0 && ey.abs() <= WORLD_HALF - 4.0 {
                                t_end = min_end;
                            }
                        }
                    }
                    let s_l = cum_s[land_ns - 1];
                    let s_shore = s_l + t_shore;
                    let ext = (t_end - t_shore).max(1.0);
                    let flare = 150.0f32;
                    let s_a = (s_shore - flare).max(0.0);
                    let width_at = |s_arc: f32| -> f32 {
                        if s_arc <= 0.0 {
                            return samples[0].hw;
                        }
                        if s_arc >= s_l {
                            return samples[land_ns - 1].hw;
                        }
                        let mut lo = 0usize;
                        let mut hi = land_ns - 1;
                        while hi - lo > 1 {
                            let mid = (lo + hi) / 2;
                            if cum_s[mid] <= s_arc {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        let span = (cum_s[hi] - cum_s[lo]).max(1e-4);
                        let f = ((s_arc - cum_s[lo]) / span).clamp(0.0, 1.0);
                        samples[lo].hw + (samples[hi].hw - samples[lo].hw) * f
                    };
                    let hw_up = width_at(s_a).min(hw_base);
                    let hw_upstream = width_at((s_shore - 200.0).max(0.0)).min(hw_base);
                    let hw_mouth = hw_mouth_t;
                    let hw_shore = ((hw_base * 1.35).max(hw_base + 0.8)).min(hw_mouth);
                    let width_profile = |s_arc: f32| -> f32 {
                        if s_arc <= s_a {
                            hw_up
                        } else if s_arc <= s_shore {
                            let f = smoothstep((s_arc - s_a) / (s_shore - s_a).max(1.0));
                            hw_up + (hw_shore - hw_up) * f
                        } else {
                            let f = smoothstep((s_arc - s_shore) / ext.max(1.0));
                            hw_shore + (hw_mouth - hw_shore) * f
                        }
                    };
                    // Smoothly flared estuary widths over the final land stretch.
                    for i in 0..land_ns {
                        if cum_s[i] >= s_a {
                            samples[i].hw = width_profile(cum_s[i]);
                        }
                    }
                    // Append the straight mouth reach from the land end into the sea.
                    let n_ext = ((t_end / STEP).ceil() as usize).max(1);
                    let lflat = samples[land_ns - 1].flat;
                    for m in 1..=n_ext {
                        let t = (m as f32 * STEP).min(t_end);
                        let s_arc = s_l + t;
                        let hw = width_profile(s_arc);
                        let vw = (hw * 1.7 + 7.0).min(120.0);
                        samples.push(Vtx {
                            x: lx + sx * t,
                            y: ly + sy * t,
                            hw,
                            vw,
                            vs: 0.02,
                            flat: lflat,
                            lip: 0.0,
                        });
                        pts.push((lx + sx * t, ly + sy * t));
                    }
                    let mx = lx + sx * t_end;
                    let my = ly + sy * t_end;
                    mouth_info = Some(RiverMouth {
                        x: mx,
                        y: my,
                        dir_x: sx,
                        dir_y: sy,
                        half_w_shore: hw_shore,
                        half_w_mouth: hw_mouth,
                        length: ext,
                        flux: flux[last],
                        sea_dist: sea(mx, my),
                        shore_x: lx + sx * t_shore,
                        shore_y: ly + sy * t_shore,
                        land_x: lx,
                        land_y: ly,
                        half_w_upstream: hw_upstream,
                    });
                }
            }
            let ns = samples.len();

            // Store the refined river points (uniform tangent from the displaced curve).
            let start = rp.len();
            for i in 0..ns {
                let a = if i == 0 { pts[0] } else { pts[i - 1] };
                let b = if i + 1 == ns { pts[ns - 1] } else { pts[i + 1] };
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                let dl = (dx * dx + dy * dy).sqrt();
                let (fx, fy) = if dl > 1e-4 { (dx / dl, dy / dl) } else { (0.0, 1.0) };
                rp.push(RiverPoint {
                    x: pts[i].0,
                    y: pts[i].1,
                    half_w: samples[i].hw,
                    fx,
                    fy,
                    prev: u32::MAX,
                    next: u32::MAX,
                });
            }
            for i in 0..ns {
                let gi = start + i;
                if i > 0 {
                    rp[gi].prev = (gi - 1) as u32;
                }
                if i + 1 < ns {
                    rp[gi].next = (gi + 1) as u32;
                }
            }
            river_seg_count += ns - 1;
            // Bucket the river points: the pad covers the water edge (norm ≤ 1.5) and a
            // 15 px bank fringe beyond the waterline (0.94 × half-width + 15).
            for i in 0..ns {
                let p = rp[start + i];
                let pad = (p.half_w * 0.94 + 15.0).max(p.half_w * 1.5) + 2.0;
                let bi0 = ((p.x - pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                let bi1 = ((p.x + pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                let bj0 = ((p.y - pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                let bj1 = ((p.y + pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                for bj in bj0.max(0)..=bj1.min(rb_ny - 1) {
                    for bi in bi0.max(0)..=bi1.min(rb_nx - 1) {
                        rp_buckets[(bj * rb_nx + bi) as usize].push((start + i) as u32);
                    }
                }
            }
            // Valley nodes every other sample (~13 px), bucketed by their valley range.
            for i in (0..ns).step_by(2) {
                let sw = samples[i];
                let vi = vp.len() as u32;
                vp.push(ValleyPoint {
                    x: pts[i].0,
                    y: pts[i].1,
                    vw: sw.vw,
                    vs: sw.vs,
                    lip: sw.lip,
                });
                let pad = sw.vw + 1.0;
                let bi0 = ((pts[i].0 - pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                let bi1 = ((pts[i].0 + pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                let bj0 = ((pts[i].1 - pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                let bj1 = ((pts[i].1 + pad + WORLD_HALF) / R_BUCKET).floor() as i32;
                for bj in bj0.max(0)..=bj1.min(rb_ny - 1) {
                    for bi in bi0.max(0)..=bi1.min(rb_nx - 1) {
                        vp_buckets[(bj * rb_nx + bi) as usize].push(vi);
                    }
                }
            }
            // Sinuosity of long chains (path length / chord).
            let mut plen = 0.0f32;
            let mut mhw = 0.0f32;
            for i in 0..ns {
                if i > 0 && i < land_ns {
                    plen += dist2(pts[i - 1], pts[i]);
                }
                mhw = mhw.max(samples[i].hw);
            }
            if plen > 260.0 && mhw >= 4.5 {
                let chord = dist2(pts[0], pts[land_ns - 1]).max(20.0);
                sin_num += plen as f64;
                sin_den += chord as f64;
            }
            river_sources.push(RiverSource {
                x: pts[0].0,
                y: pts[0].1,
                flux: flux[head],
                half_w: samples.first().map(|s| s.hw).unwrap_or_else(|| width_of(flux[head])),
                elev: raw_elev[head],
                max_half_w: mhw,
                length: plen,
                reaches_sea: end_kind == 1,
            });
            if let Some(m) = mouth_info {
                river_mouths.push(m);
            }
        }
        // Coarse public valley grid at macro-cell centres (cheap splat of valley nodes;
        // the field & painter query the exact analytic `valley_at`).
        for vpt in &vp {
            let ci0 = (((vpt.x - vpt.vw + WORLD_HALF) / MACRO_CELL).floor() as i32).max(0);
            let ci1 = (((vpt.x + vpt.vw + WORLD_HALF) / MACRO_CELL).floor() as i32).min(n as i32 - 1);
            let cj0 = (((vpt.y - vpt.vw + WORLD_HALF) / MACRO_CELL).floor() as i32).max(0);
            let cj1 = (((vpt.y + vpt.vw + WORLD_HALF) / MACRO_CELL).floor() as i32).min(n as i32 - 1);
            for cj in cj0..=cj1 {
                let cy = -WORLD_HALF + (cj as f32 + 0.5) * MACRO_CELL;
                for cix in ci0..=ci1 {
                    let cx = -WORLD_HALF + (cix as f32 + 0.5) * MACRO_CELL;
                    let dx = cx - vpt.x;
                    let dy = cy - vpt.y;
                    let d2 = dx * dx + dy * dy;
                    if d2 >= vpt.vw * vpt.vw {
                        continue;
                    }
                    let t = 1.0 - d2.sqrt() / vpt.vw;
                    let v = vpt.vs * t * t.sqrt();
                    let cell = cj as usize * n + cix as usize;
                    if v > valley[cell] {
                        valley[cell] = v;
                    }
                }
            }
        }
        let river_sinuosity = if sin_den > 0.0 {
            (sin_num / sin_den) as f32
        } else {
            1.0
        };

        // 7. Water table: alluvial fill + river proximity + coastal proximity, gated by
        //    low flat ground. Zero in the ocean and the seam core.
        let river_mask: Vec<bool> = (0..total)
            .map(|i| active[i] && !ocean[i] && !lake[i])
            .collect();
        let river_dist = chamfer_distance(&river_mask, n, MACRO_CELL);
        let mut water_table = vec![0.0f32; total];
        for idx in 0..total {
            let (x, y) = cell_center(idx);
            let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
            if ocean[idx] || edge_d <= REGION_CORE {
                continue;
            }
            let h_s = raw_elev[idx].clamp(0.0, 1.0);
            let flat = smoothstep((erosion[idx] - 0.46) / 0.28);
            let low = 1.0 - smoothstep((h_s - 0.18) / 0.22);
            let fill = ((filled[idx] - raw_elev[idx]) / 0.06).clamp(0.0, 1.0);
            let near_r = (-river_dist[idx] / 240.0).exp();
            let near_s = (-coast_dist[idx] / 500.0).exp();
            water_table[idx] =
                ((0.55 * fill + 0.50 * near_r + 0.36 * near_s) * low * (0.30 + 0.70 * flat))
                    .clamp(0.0, 1.0);
        }

        // 8. Per-region land-only climate proxies + quantile calibration stats. The
        //    proxy potential-temperature field mirrors `climate_at`'s continental belt
        //    using only this region's seed, so every region can calibrate its own
        //    cold/mild/hot and dry/mild/wet quantiles without knowing the world seed.
        let lat_ang = ((s_lat & 0xFFFF) as f32 / 65535.0) * std::f32::consts::TAU;
        let (lat_x, lat_y) = (lat_ang.cos(), lat_ang.sin());
        let mut temp_pot = vec![0.5f32; total];
        let mut land_t: Vec<f32> = Vec::new();
        let mut land_m: Vec<f32> = Vec::new();
        let mut land_m_warm: Vec<f32> = Vec::new();
        for idx in 0..total {
            let (x, y) = cell_center(idx);
            let edge_d = (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs());
            if ocean[idx] || lake[idx] || edge_d <= REGION_CORE {
                continue;
            }
            let ut = ((x * lat_x + y * lat_y) / WORLD_HALF).clamp(-1.35, 1.35);
            let t_pot = (0.5
                + 0.52 * ut
                + 0.26 * perlin2(s_rain, x * 0.000085 + 5.0, y * 0.000072 - 3.0)
                + 0.035 * perlin2(s_lat2, x * 0.0014 + 1.3, y * 0.0011 + 7.7))
                .clamp(0.005, 0.995);
            temp_pot[idx] = t_pot;
            let t_c0 = -8.0 + 38.0 * t_pot;
            let pet = 58.93 * t_c0.max(0.0);
            let ai = precip_mm[idx] / pet.max(60.0);
            let m_ar = ai / (1.0 + ai);
            land_t.push(t_pot);
            // Quantile-calibrate the temperature-neutral aridity term itself; the
            // coastal / riparian / valley bonuses are added afterwards in `climate_core`
            // so cold PET saturation cannot compress the hot-wet end of the scale.
            land_m.push(m_ar.clamp(0.0, 1.0));
            if t_c0 > 8.0 {
                land_m_warm.push(m_ar.clamp(0.0, 1.0));
            }
        }
        land_t.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        // Aridity quantiles are taken over the warm land (fallback: all land): cold
        // land is PET-saturated near 1.0 and would otherwise crowd the upper quantiles
        // and collapse the tropical wet tail (no rainforests). Temperature quantiles
        // stay all-land so cold/mild/hot still spans the whole region.
        let mut land_m = if land_m_warm.len() >= 24 {
            land_m_warm
        } else {
            land_m
        };
        land_m.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        let mut temp_q30 = quantile_sorted(&land_t, 0.30);
        let mut temp_q70 = quantile_sorted(&land_t, 0.70);
        if temp_q70 - temp_q30 < 0.05 {
            temp_q30 = 0.30;
            temp_q70 = 0.70;
        }
        let mut moist_q33 = quantile_sorted(&land_m, 0.33);
        let mut moist_q67 = quantile_sorted(&land_m, 0.67);
        if moist_q67 - moist_q33 < 0.05 {
            moist_q33 = 0.33;
            moist_q67 = 0.67;
        }

        // 9. Typed lakes. Every existing lake basin gets a kind from its setting:
        //    1 glacial tarn, 2 valley/ribbon lake, 3 oxbow, 4 coastal lagoon,
        //    5 playa/oasis. `lake_kind == 0` everywhere outside `lake`.
        let mut lake_kind = vec![0u8; total];
        let mut seen_lake = vec![false; total];
        for start in 0..total {
            if !lake[start] || seen_lake[start] {
                continue;
            }
            let mut comp = Vec::new();
            let mut stack = vec![start];
            seen_lake[start] = true;
            while let Some(u) = stack.pop() {
                comp.push(u);
                let ux = (u % n) as i32;
                let uy = (u / n) as i32;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let nx = ux + dx;
                    let ny = uy + dy;
                    if nx >= 0 && ny >= 0 && nx < n as i32 && ny < n as i32 {
                        let ni = ny as usize * n + nx as usize;
                        if lake[ni] && !seen_lake[ni] {
                            seen_lake[ni] = true;
                            stack.push(ni);
                        }
                    }
                }
            }
            let mut sum_h = 0.0f32;
            let mut sum_sl = 0.0f32;
            let mut sum_pr = 0.0f32;
            let mut sum_t = 0.0f32;
            let mut min_coast = f32::INFINITY;
            let mut near_order = 0u8;
            for &u in &comp {
                sum_h += raw_elev[u].max(0.0);
                sum_sl += slope[u];
                sum_pr += precip_mm[u];
                sum_t += temp_pot[u];
                min_coast = min_coast.min(coast_dist[u]);
                let ux = (u % n) as i32;
                let uy = (u / n) as i32;
                for jj in -1i32..=1 {
                    for ii in -1i32..=1 {
                        let nx = ux + ii;
                        let ny = uy + jj;
                        if nx >= 0 && ny >= 0 && nx < n as i32 && ny < n as i32 {
                            let ni = ny as usize * n + nx as usize;
                            if active[ni] {
                                near_order = near_order.max(river_order[ni]);
                            }
                        }
                    }
                }
            }
            let cn = comp.len() as f32;
            let h = sum_h / cn;
            let sl = sum_sl / cn;
            let pr = sum_pr / cn;
            let tp = sum_t / cn;
            let kind = if h >= 0.42 && comp.len() <= 48 {
                1u8
            } else if (0.22..0.50).contains(&h) {
                2
            } else if min_coast < 300.0 && sl < 0.40 {
                4
            } else if near_order >= 3 && sl < 0.35 {
                3
            } else if tp > 0.52 && pr < 1400.0 && sl < 0.40 {
                5
            } else if near_order >= 2 {
                3
            } else {
                5
            };
            for u in comp {
                lake_kind[u] = kind;
            }
        }


        let max_flux = flux.iter().copied().fold(1.0f32, f32::max);
        for f in &mut flux {
            *f = (*f / max_flux).clamp(0.0, 1.0);
        }


        MacroWorld {
            elev: filled,
            erosion,
            rain,
            coast: coast_blur,
            lake,
            flux,
            sediment: sediment_blur,
            pv,
            cliffiness,
            caprock,
            strata,
            coast_dist,
            slope,
            precip_mm,
            water_table,
            river_order,
            lake_kind,
            temp_q30,
            temp_q70,
            moist_q33,
            moist_q67,
            river_dist,
            valley,
            rb_nx,
            rb_ny,
            rp,
            rp_buckets,
            vp,
            vp_buckets,
            river_sources,
            river_mouths,
            river_seg_count,
            river_sinuosity,
            ocean_cells,
            lake_cells,
        }
    }


    #[inline]
    fn sample_grid(arr: &[f32], x: f32, y: f32, outside: f32) -> f32 {
        let gx = (x + WORLD_HALF) / MACRO_CELL - 0.5;
        let gy = (y + WORLD_HALF) / MACRO_CELL - 0.5;
        if gx < 0.0 || gy < 0.0 || gx >= (MACRO_N - 1) as f32 || gy >= (MACRO_N - 1) as f32 {
            return outside;
        }
        let i = gx.floor() as usize;
        let j = gy.floor() as usize;
        let fx = gx - i as f32;
        let fy = gy - j as f32;
        let row = j * MACRO_N + i;
        let a = arr[row];
        let b = arr[row + 1];
        let c = arr[row + MACRO_N];
        let d = arr[row + MACRO_N + 1];
        let l = a + (b - a) * fx;
        let r = c + (d - c) * fx;
        l + (r - l) * fy
    }

    #[inline]
    fn sample_grid_u8(arr: &[u8], x: f32, y: f32, outside: u8) -> f32 {
        let gx = (x + WORLD_HALF) / MACRO_CELL - 0.5;
        let gy = (y + WORLD_HALF) / MACRO_CELL - 0.5;
        if gx < 0.0 || gy < 0.0 || gx >= (MACRO_N - 1) as f32 || gy >= (MACRO_N - 1) as f32 {
            return outside as f32;
        }
        let i = gx.floor() as usize;
        let j = gy.floor() as usize;
        let fx = gx - i as f32;
        let fy = gy - j as f32;
        let row = j * MACRO_N + i;
        let a = arr[row] as f32;
        let b = arr[row + 1] as f32;
        let c = arr[row + MACRO_N] as f32;
        let d = arr[row + MACRO_N + 1] as f32;
        let l = a + (b - a) * fx;
        let r = c + (d - c) * fx;
        l + (r - l) * fy
    }

    #[inline]
    pub fn elev_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.elev, x, y, -0.35)
    }

    #[inline]
    pub fn erosion_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.erosion, x, y, 0.8)
    }

    #[inline]
    pub fn rain_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.rain, x, y, 0.7)
    }

    /// Normalized sediment / deposition signal `0..=1` at world `(x, y)`: alluvial
    /// fines/gravel on gentle high-accumulation valley floors plus thermal talus on
    /// steep mountain flanks. Forced to `0` inside the deep-ocean seam core.
    #[inline]
    pub fn sediment_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.sediment, x, y, 0.0).clamp(0.0, 1.0)
    }

    /// Folded Peaks & Valleys `0..=1` (1 on ridges/peaks, 0 in folded valleys).
    #[inline]
    pub fn pv_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.pv, x, y, 0.5).clamp(0.0, 1.0)
    }

    /// Factorio-style cliffiness noise `0..=1`: cliffs only form where it is high;
    /// low values are the natural gaps / passes between cliff bands.
    #[inline]
    pub fn cliffiness_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.cliffiness, x, y, 0.5).clamp(0.0, 1.0)
    }

    /// Resistant-lithology caprock mask `0..=1` (arid mesas / buttes).
    #[inline]
    pub fn caprock_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.caprock, x, y, 0.5).clamp(0.0, 1.0)
    }

    /// Regional coherent strata datum `0..=1` (shared mesa top levels).
    #[inline]
    pub fn strata_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.strata, x, y, 0.5).clamp(0.0, 1.0)
    }

    /// Chamfer distance (px) to the nearest ocean cell (lakes do not count).
    #[inline]
    pub fn coast_dist_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.coast_dist, x, y, 0.0).max(0.0)
    }

    /// Normalised central-difference slope of the smooth macro elevation (`0..=1`).
    #[inline]
    pub fn slope_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.slope, x, y, 0.0).clamp(0.0, 1.0)
    }

    /// Quantile-calibrated annual precipitation (`100..=3500 mm`).
    #[inline]
    pub fn precip_mm_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.precip_mm, x, y, 1200.0).max(0.0)
    }

    /// Water-table wetness `0..=1` (alluvial fill, river and coastal proximity on low
    /// flat ground; zero in the ocean and seam core).
    #[inline]
    pub fn water_table_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.water_table, x, y, 0.0).clamp(0.0, 1.0)
    }

    /// Chamfer distance (px) to the nearest active river cell (large far inland).
    #[inline]
    pub fn river_dist_at(&self, x: f32, y: f32) -> f32 {
        Self::sample_grid(&self.river_dist, x, y, 1.0e6).max(0.0)
    }

    /// Strahler stream order (rounded bilinear sample; `0` = ocean / no channel).
    #[inline]
    pub fn river_order_at(&self, x: f32, y: f32) -> u8 {
        Self::sample_grid_u8(&self.river_order, x, y, 0).round().clamp(0.0, 255.0) as u8
    }

    /// Typed lake kind at `(x, y)`: 0 none, 1 glacial tarn, 2 valley/ribbon lake,
    /// 3 oxbow, 4 coastal lagoon, 5 playa/oasis.
    #[inline]
    pub fn lake_kind_at(&self, x: f32, y: f32) -> u8 {
        Self::sample_grid_u8(&self.lake_kind, x, y, 0).round().clamp(0.0, 255.0) as u8
    }

    /// Knickpoint / waterfall-lip strength `0..=1` at `(x, y)` from the steady-state
    /// stream-power river profile and resistant-strata crossings.
    #[inline]
    pub fn lip_at(&self, x: f32, y: f32) -> f32 {
        let bi = ((x + WORLD_HALF) / R_BUCKET).floor() as i32;
        let bj = ((y + WORLD_HALF) / R_BUCKET).floor() as i32;
        if bi < 0 || bj < 0 || bi >= self.rb_nx || bj >= self.rb_ny {
            return 0.0;
        }
        let mut best = 0.0f32;
        for &vi in &self.vp_buckets[(bj * self.rb_nx + bi) as usize] {
            let p = &self.vp[vi as usize];
            if p.lip <= 0.0 {
                continue;
            }
            let dx = x - p.x;
            let dy = y - p.y;
            let d2 = dx * dx + dy * dy;
            let reach = p.vw * 0.55;
            if d2 >= reach * reach {
                continue;
            }
            let w = 1.0 - d2.sqrt() / reach;
            let s = w * w * (3.0 - 2.0 * w);
            best = best.max(p.lip * s);
        }
        best.clamp(0.0, 1.0)
    }

    /// Signed coast scalar: **`> 0.0` ocean/lake water, `-0.078..=0.0` golden beach, `< -0.078` inland.**
    #[inline]
    pub fn coast_signed_at(&self, x: f32, y: f32) -> f32 {
        -Self::sample_grid(&self.coast, x, y, -0.35)
    }

    /// Valley carve strength (`0..1`) at world `(x, y)` from the analytic river valley
    /// cross-sections: V-gorges around mountain rivers, wide floodplains around trunks.
    #[inline]
    pub fn valley_at(&self, x: f32, y: f32) -> f32 {
        let bi = ((x + WORLD_HALF) / R_BUCKET).floor() as i32;
        let bj = ((y + WORLD_HALF) / R_BUCKET).floor() as i32;
        if bi < 0 || bj < 0 || bi >= self.rb_nx || bj >= self.rb_ny {
            return 0.0;
        }
        let mut best = 0.0f32;
        for &vi in &self.vp_buckets[(bj * self.rb_nx + bi) as usize] {
            let p = &self.vp[vi as usize];
            let dx = x - p.x;
            let dy = y - p.y;
            let d2 = dx * dx + dy * dy;
            if d2 >= p.vw * p.vw {
                continue;
            }
            let t = 1.0 - d2.sqrt() / p.vw;
            let v = p.vs * t * t.sqrt();
            if v > best {
                best = v;
            }
        }
        best
    }



    #[inline]
    pub fn is_lake_at(&self, x: f32, y: f32) -> bool {
        let gx = ((x + WORLD_HALF) / MACRO_CELL).floor() as i32;
        let gy = ((y + WORLD_HALF) / MACRO_CELL).floor() as i32;
        if gx < 0 || gy < 0 || gx >= MACRO_N as i32 || gy >= MACRO_N as i32 {
            return false;
        }
        self.lake[gy as usize * MACRO_N + gx as usize]
    }


    /// Nearest river segment sample: exact distance to the refined smooth polyline,
    /// local half-width, normalized distance (`norm`; `1.0` at the shoreline) and unit
    /// downhill flow direction. Returns the default (`norm = 4.0`, `half_w = 0`) when
    /// the point is farther than ~1.45 river half-widths from any channel.
    #[inline]
    pub fn river_at(&self, x: f32, y: f32) -> RiverSample {
        let bi = ((x + WORLD_HALF) / R_BUCKET).floor() as i32;
        let bj = ((y + WORLD_HALF) / R_BUCKET).floor() as i32;
        if bi < 0 || bj < 0 || bi >= self.rb_nx || bj >= self.rb_ny {
            return RiverSample::default();
        }
        let mut best_norm = 4.0f32;
        let mut out = RiverSample::default();
        for &pi in &self.rp_buckets[(bj * self.rb_nx + bi) as usize] {
            let p = &self.rp[pi as usize];
            let dxp = x - p.x;
            let dyp = y - p.y;
            let cut = (p.half_w * 0.94 + 15.0).max(p.half_w * 1.5) + 4.0;
            if dxp * dxp + dyp * dyp > cut * cut {
                continue;
            }
            let mut test = |a: &RiverPoint, b: &RiverPoint| {
                let dx = b.x - a.x;
                let dy = b.y - a.y;
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 1e-6 {
                    (((x - a.x) * dx + (y - a.y) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let ex = x - (a.x + dx * t);
                let ey = y - (a.y + dy * t);
                let d = (ex * ex + ey * ey).sqrt();
                let hw = a.half_w + (b.half_w - a.half_w) * t;
                if hw <= 0.01 {
                    return;
                }
                let norm = d / hw;
                if norm < best_norm {
                    best_norm = norm;
                    let l = l2.sqrt();
                    let (fx, fy) = if l > 1e-4 { (dx / l, dy / l) } else { (p.fx, p.fy) };
                    out = RiverSample {
                        dist: d,
                        half_w: hw,
                        norm,
                        fx,
                        fy,
                    };
                }
            };
            if p.prev != u32::MAX {
                test(&self.rp[p.prev as usize], p);
            }
            if p.next != u32::MAX {
                test(p, &self.rp[p.next as usize]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_grid_invariants_and_ranges() {
        for seed in [7u64, 42, 1337, 2025, 31] {
            let h = MacroWorld::build(seed);
            let n = MACRO_N;
            let core = |idx: usize| -> bool {
                let x = -WORLD_HALF + (idx % n) as f32 * MACRO_CELL + 0.5 * MACRO_CELL;
                let y = -WORLD_HALF + (idx / n) as f32 * MACRO_CELL + 0.5 * MACRO_CELL;
                (WORLD_HALF - x.abs()).min(WORLD_HALF - y.abs()) <= REGION_CORE
            };
            // Seam-core invariants: every field identical on both sides of a seam.
            for idx in 0..n * n {
                if core(idx) {
                    assert_eq!(h.rain[idx], 0.7);
                    assert_eq!(h.erosion[idx], 0.8);
                    assert_eq!(h.coast_dist[idx], 0.0);
                    assert_eq!(h.water_table[idx], 0.0);
                    assert_eq!(h.lake_kind[idx], 0);
                    assert!((h.precip_mm[idx] - 100.0 * (0.7f32 * 35.0f32.ln()).exp()).abs() < 1e-2);
                }
            }
            // Lake kinds and the compatibility bool agree everywhere.
            for i in 0..n * n {
                assert_eq!(h.lake[i], h.lake_kind[i] != 0);
            }
            // New baked grids stay in their defined ranges.
            for &v in &h.cliffiness {
                assert!((0.0..=1.0).contains(&v));
            }
            for &v in &h.pv {
                assert!((0.0..=1.0).contains(&v));
            }
            for &v in &h.caprock {
                assert!((0.0..=1.0).contains(&v));
            }
            for &v in &h.strata {
                assert!((0.0..=1.0).contains(&v));
            }
            for &v in &h.slope {
                assert!((0.0..=1.0).contains(&v));
            }
            for &v in &h.water_table {
                assert!((0.0..=1.0).contains(&v));
            }
            let mut pm = f32::INFINITY;
            let mut px = 0.0f32;
            for idx in 0..n * n {
                if !core(idx) && h.lake_kind[idx] == 0 {
                    pm = pm.min(h.precip_mm[idx]);
                    px = px.max(h.precip_mm[idx]);
                }
            }
            assert!(pm >= 99.0 && px <= 3501.0, "precip {pm}..{px}");
            assert!(h.temp_q30 < h.temp_q70 && h.moist_q33 < h.moist_q67);
            for s in &h.river_sources {
                assert!(s.flux >= 89.9);
                assert!(s.half_w > 0.5 && s.max_half_w >= s.half_w - 0.01);
                assert!(s.length >= 10.0);
            }
            assert_eq!(
                h.river_mouths.len(),
                h.river_sources.iter().filter(|s| s.reaches_sea).count()
            );
        }
    }
}
