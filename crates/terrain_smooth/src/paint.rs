//! Height-projected pixel painter: screen-space 256×256 tiles, painter's algorithm.
//!
//! For every world column `x` the tile scans world `y` north → south (up to
//! `TILE_PX + MAX_Z`), projects each surface point to `screen_y = y − z(x, y)` and
//! paints, back to front:
//!
//! * **Ground** at the projected row (nearer rows overwrite farther ones → natural
//!   occlusion and foreshortening). The tone comes from a **height hierarchy** rather
//!   than slope shading: lowlands rest on the cool base tone (`ground[1]`, basin floors
//!   on `ground[0]`), plateaus and mountain benches step up one tone per tier, and
//!   sunlit patches / small clumps add ±1. Rolling-hill regions (and only they) get
//!   rounded light/shade bands from the hill gradient. There is no global hillshade.
//! * **Cliff walls** in the rows skipped when the surface drops steeply toward the
//!   camera (see [`find_wall_runs`]): a bright overhanging sod/snow lip cap, a 1 px
//!   warm-umber outline under the lip, a face of chunky staggered stone blocks in
//!   several rock tones (lit top-left / shaded bottom-right bevels, dark seams, light
//!   catching top course, dark foot), a 1 px dark base outline, and a 2–4 row deep
//!   cast shadow on the ground below. Tall walls occasionally open into a dark
//!   cave-arch recess at their foot. The silhouette is outlined left/right in the
//!   second pass. A wall always fills its full tier drop (1/2/3+ tiers).
//! * **Rising / sideways cliffs** — north-facing edges get a bright rim with a dark
//!   outline row just above it; E/W-facing edges (contours running north–south) are
//!   painted as a bright high-side rim, 1 px dark outline and cast shadow bands.
//! * **Trails**: the trail network ([`crate::field::TrailIndex`]) is painted as a
//!   narrow winding dirt/gravel path (core half-width ≈ 4.2 ± 1.1 px plus a ≈ 3 px
//!   ragged worn edge per side, ≈ 12–17 px total) in the biome's ramp palette; trails
//!   climb cliffs as ramps (soft-slope bands with the path running up the sloped cut).
//! * **Biome blending**: blend weights pick between the two strongest biomes through a
//!   coherent multi-octave "clump" field (54 / 24 / 10 px lobes shaped into three
//!   nested quantised terraces, never an ordered Bayer lattice or per-pixel dither):
//!   borders form scalloped lobe bands, and the dominant palette is mixed with the
//!   runner-up in quantised fringe steps across ground tones, cliff lip/stone tones,
//!   trail ramp and detail accents (stamp style and biome identity stay dominant).
//! * **Surface texture**: every material gets procedural texture from the same noise
//!   field (clumps/drifts at 8 px, streaks/ripples at 4 px, grain/sparkle at 2 px) in
//!   hard palette tones: drifts + sparkle on snow, ripple dashes + grain on sand,
//!   clumps/blade dabs/flowers on grass, needle streaks on taiga, moss mats on marsh,
//!   slabs + lichen on rock.
//! * **Details**: sparse world-anchored stamps (grass tufts, blossoms, pebbles, leaf
//!   litter, ripples, lichen) with tones relative to the local ground tone.
//!
//! Tiles are pure functions of `(seed, tx, ty)`; the scan starts one row north and
//! never reads neighbouring tiles, so tiles are seamless.

use crate::biome::{Biome, BiomeDef, DetailStyle, Rgb, biome_def, biome_weights_coupled};
use crate::field::{
    ClimateGrid, MAX_Z, NodeGrid, PLAIN_BASE, RAMP_HALF, Sample, SmoothTerrain, TIER_COUNT,
    TILE_PX, TRAIL_CORE_HALF, TRAIL_EDGE, TrailIndex, height_of,
    is_pool_water,
};
use crate::hash::{hash01, hash2};
use crate::noise::{perlin2, smoothstep, value1};
use crate::props::PropSpawn;
use water_beds::BedKind;

/// A cliff step is a 1 px world-y descent steeper than this (px of z per px of y).
pub const CLIFF_STEP: f32 = 1.8;
/// World-anchored detail stamp cell (px); stamps are not confined to gameplay cells.
pub const DETAIL_CELL: i32 = 16;

/// Result of baking one screen-space tile.
#[derive(Clone, Debug)]
pub struct BakedTile {
    pub tx: i32,
    pub ty: i32,
    /// `TILE_PX * TILE_PX * 4` RGBA bytes, row-major, fully opaque.
    pub pixels: Vec<u8>,
    /// Props whose projected base row belongs to this tile.
    pub props: Vec<PropSpawn>,
}

// ============================================================================
// Colour helpers
// ============================================================================

#[inline]
pub fn lighten(c: Rgb, t: f32) -> Rgb {
    [
        (c[0] as f32 + (255.0 - c[0] as f32) * t).min(255.0) as u8,
        (c[1] as f32 + (255.0 - c[1] as f32) * t).min(255.0) as u8,
        (c[2] as f32 + (255.0 - c[2] as f32) * t).min(255.0) as u8,
    ]
}

#[inline]
pub fn darken(c: Rgb, t: f32) -> Rgb {
    [
        (c[0] as f32 * (1.0 - t)) as u8,
        (c[1] as f32 * (1.0 - t)) as u8,
        (c[2] as f32 * (1.0 - t)) as u8,
    ]
}

#[inline]
pub fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}

/// Base ground tone by tier: lowland `1` (cool, with `0/2` patches), uplands jump to
/// the warm upland tones (`3` and up) so flat plateau tops read clearly brighter than
/// the lowland around them — the height cue is the flat bright top + the wall, not
/// slope shading.
const TIER_TONE: [i32; 9] = [1, 3, 4, 4, 5, 5, 5, 5, 5];

// ============================================================================
// Detail stamp tables
// ============================================================================

/// Colour code inside a stamp:
/// * `0..=6` → ground tone offset `code − 3` (`-3..=+3`) relative to the local tone,
/// * `7` → `detail_a` accent, `8` → `detail_b` accent,
/// * `9` → bright highlight, `10` → deep shade.
type Stamp = &'static [(i8, i8, u8)];

fn detail_prob(style: DetailStyle) -> f32 {
    match style {
        DetailStyle::GrassTufts => 0.14,
        DetailStyle::LeafLitter => 0.14,
        DetailStyle::PineNeedles => 0.13,
        DetailStyle::SnowDrifts => 0.12,
        DetailStyle::MarshTufts => 0.14,
        DetailStyle::DryGrass => 0.12,
        DetailStyle::SandRipples => 0.10,
        DetailStyle::JungleTufts => 0.15,
        DetailStyle::RockLichen => 0.10,
    }
}

fn detail_shape(style: DetailStyle, variant: usize) -> Stamp {
    // Cohesive micro-clusters: mostly +1/-1 relative to local ground so tufts read
    // softly like Pixel Crawler grass/flowers instead of bright isolated speckles.
    const GRASS: [Stamp; 3] = [
        &[(-1, -1, 4), (0, -1, 4), (0, -2, 5), (1, -1, 2)],
        &[(-1, -1, 2), (0, -1, 4), (0, -2, 5), (1, -1, 4), (1, -2, 4)],
        &[(-1, -1, 4), (0, -1, 5), (1, -1, 4), (0, -2, 7)],
    ];
    const LEAF: [Stamp; 3] = [
        &[(-1, -1, 4), (0, -1, 5), (1, -1, 2)],
        &[(0, -1, 5), (1, -1, 4), (1, -2, 2)],
        &[(-1, -1, 7), (0, -1, 2), (1, -1, 8)],
    ];
    const PINE: [Stamp; 3] = [
        &[(-1, -1, 4), (0, -1, 2), (0, -2, 4), (1, -1, 4)],
        &[(0, -1, 4), (0, -2, 5), (1, -1, 2)],
        &[(-1, -1, 2), (0, -1, 4), (1, -1, 2)],
    ];
    const SNOW: [Stamp; 3] = [
        &[(-2, -1, 5), (-1, -1, 5), (0, -1, 6), (1, 0, 2)],
        &[(-1, -1, 5), (0, -1, 6), (0, 0, 2)],
        &[(-1, -1, 4), (0, -1, 5), (1, -1, 4)],
    ];
    const MARSH: [Stamp; 3] = [
        &[(-1, -1, 4), (0, -1, 4), (0, -2, 5), (1, -1, 2)],
        &[(0, -1, 4), (0, -2, 5), (-1, -1, 2), (1, -1, 4)],
        &[(-1, -1, 4), (0, -1, 5), (0, -2, 7)],
    ];
    const DRY: [Stamp; 3] = [
        &[(-1, -1, 4), (0, -1, 5), (1, -1, 4), (0, -2, 4)],
        &[(0, -1, 4), (0, -2, 5), (1, -1, 2), (1, -2, 7)],
        &[(-1, -1, 5), (0, -1, 4), (1, -1, 4)],
    ];
    const SAND: [Stamp; 3] = [
        &[(-2, -1, 4), (-1, -1, 4), (0, -1, 4), (1, 0, 2)],
        &[(-1, -1, 4), (0, -1, 4), (0, 0, 2)],
        &[(0, -1, 4), (1, -1, 4), (1, 0, 2), (2, -1, 4)],
    ];
    const JUNGLE: [Stamp; 3] = [
        &[(-1, -1, 4), (0, -1, 5), (0, -2, 4), (1, -1, 2), (1, -2, 5)],
        &[(-1, -1, 4), (-1, -2, 7), (0, -1, 4), (1, -1, 2)],
        &[(-1, -1, 4), (0, -1, 4), (0, -2, 5), (1, -1, 4)],
    ];
    const LICHEN: [Stamp; 3] = [
        &[(-1, -1, 7), (0, -1, 7), (-1, 0, 4), (0, 0, 2)],
        &[(-1, -1, 8), (0, -1, 2), (1, -1, 7), (1, 0, 2)],
        &[(-1, -1, 2), (0, -1, 4), (1, -1, 2)],
    ];
    let v = variant % 3;
    match style {
        DetailStyle::GrassTufts => GRASS[v],
        DetailStyle::LeafLitter => LEAF[v],
        DetailStyle::PineNeedles => PINE[v],
        DetailStyle::SnowDrifts => SNOW[v],
        DetailStyle::MarshTufts => MARSH[v],
        DetailStyle::DryGrass => DRY[v],
        DetailStyle::SandRipples => SAND[v],
        DetailStyle::JungleTufts => JUNGLE[v],
        DetailStyle::RockLichen => LICHEN[v],
    }
}

/// Colour of a detail stamp code relative to the local ground `tone` (`0..=5`).
#[inline]
fn code_color(def: &BiomeDef, code: u8, tone: i32) -> Rgb {
    match code {
        0..=6 => {
            let t = (tone + code as i32 - 3).clamp(0, 5) as usize;
            def.ground[t]
        }
        7 => def.detail_a,
        8 => def.detail_b,
        9 => lighten(def.ground[5], 0.20),
        _ => darken(def.ground[0], 0.28),
    }
}

/// Precomputed detail-anchor cells covering one tile (16 px world-anchored cells).
struct DetailMap {
    cx0: i32,
    cy0: i32,
    nx: i32,
    ny: i32,
    /// `(presence roll, anchor x, anchor y, variant)` per cell.
    cells: Vec<(f32, i32, i32, u8)>,
}

impl DetailMap {
    fn build(seeds: &crate::field::Seeds, x0: i32, y0: i32) -> Self {
        let cx0 = (x0 - 2).div_euclid(DETAIL_CELL);
        let cx1 = (x0 + TILE_PX - 1 + 2).div_euclid(DETAIL_CELL);
        let cy0 = y0.div_euclid(DETAIL_CELL);
        let cy1 = (y0 + TILE_PX + MAX_Z as i32 + 4).div_euclid(DETAIL_CELL);
        let nx = cx1 - cx0 + 1;
        let ny = cy1 - cy0 + 1;
        let mut cells = Vec::with_capacity((nx * ny) as usize);
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let h = hash2(seeds.detail_cell, cx, cy);
                let roll = (h & 0xFFFF) as f32 * (1.0 / 65536.0);
                let ax = cx * DETAIL_CELL + 2 + ((h >> 16) % 12) as i32;
                let ay = cy * DETAIL_CELL + 2 + ((h >> 24) % 12) as i32;
                let variant = ((h >> 32) % 3) as u8;
                cells.push((roll, ax, ay, variant));
            }
        }
        Self {
            cx0,
            cy0,
            nx,
            ny,
            cells,
        }
    }

    #[inline]
    fn get(&self, cx: i32, cy: i32) -> (f32, i32, i32, u8) {
        let lx = (cx - self.cx0).clamp(0, self.nx - 1) as usize;
        let ly = (cy - self.cy0).clamp(0, self.ny - 1) as usize;
        self.cells[ly * self.nx as usize + lx]
    }
}

/// Sparse world-anchored detail at pixel `(xi, yi)`, if any stamp covers it.
#[inline]
fn detail_pixel(def: &BiomeDef, xi: i32, yi: i32, map: &DetailMap, tone: i32) -> Option<Rgb> {
    let prob = detail_prob(def.detail);
    let cx0 = (xi - 2).div_euclid(DETAIL_CELL);
    let cx1 = (xi + 2).div_euclid(DETAIL_CELL);
    let cy0 = yi.div_euclid(DETAIL_CELL);
    let cy1 = (yi + 4).div_euclid(DETAIL_CELL);
    let mut cy = cy0;
    while cy <= cy1 {
        let mut cx = cx0;
        while cx <= cx1 {
            let (roll, ax, ay, variant) = map.get(cx, cy);
            if roll < prob {
                let dx = (xi - ax) as i8;
                let dy = (yi - ay) as i8;
                if (-2..=2).contains(&dx) && (-4..=0).contains(&dy) {
                    for &(tx, ty, code) in detail_shape(def.detail, variant as usize) {
                        if tx == dx && ty == dy {
                            return Some(code_color(def, code, tone));
                        }
                    }
                }
            }
            cx += 1;
        }
        cy += 1;
    }
    None
}

// ============================================================================
// Biome dithering
// ============================================================================

/// Smooth bilinear value noise on a world-anchored lattice of `scale` px cells
/// (smoothstep interpolation). Lattice points sit at multiples of `scale` in world
/// space, so neighbouring tiles agree along seams.
#[inline]
fn lattice_noise(seed: u64, x: i32, y: i32, scale: i32) -> f32 {
    let cx = x.div_euclid(scale);
    let cy = y.div_euclid(scale);
    let fx = (x - cx * scale) as f32 * (1.0 / scale as f32);
    let fy = (y - cy * scale) as f32 * (1.0 / scale as f32);
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let a = hash01(seed, cx, cy);
    let b = hash01(seed, cx + 1, cy);
    let c = hash01(seed, cx, cy + 1);
    let d = hash01(seed, cx + 1, cy + 1);
    let l = a + (b - a) * u;
    let r = c + (d - c) * u;
    l + (r - l) * v
}

/// Procedural-noise threshold in `0..=1`: a 16 px value-noise drift (big clumps), an
/// 8 px and a 4 px octave (medium structure) and a little per-pixel hash jitter
/// (sparse specks), expanded so the distribution spans the whole range (biome weights
/// stay unbiased, blend edges meander organically in big clusters instead of a static
/// checker — no ordered Bayer lattice, no grid periodicity, hard per-pixel choices).
#[inline]
fn dither_value(
    x: i32,
    y: i32,
    seeds: &crate::field::Seeds,
    n16: f32,
    n8: f32,
    n4: f32,
) -> f32 {
    let j = hash01(seeds.stipple ^ 0xD19, x, y);
    let v = 0.52 * n16 + 0.26 * n8 + 0.14 * n4 + 0.08 * j;
    (0.5 + (v - 0.5) * 2.4).clamp(0.0, 1.0)
}

/// Procedural-noise dither value in `0..=1` for world pixel `(x, y)` (identical to
/// [`NoiseField::dither`]; computed on the fly for callers outside a tile bake).
#[inline]
pub(crate) fn dither_u(x: i32, y: i32, seeds: &crate::field::Seeds) -> f32 {
    let n16 = lattice_noise(seeds.stipple ^ 0xD16, x, y, 16);
    let n8 = lattice_noise(seeds.stipple ^ 0xD17, x, y, 8);
    let n4 = lattice_noise(seeds.stipple ^ 0xD18, x, y, 4);
    dither_value(x, y, seeds, n16, n8, n4)
}

/// Domain-warp the climate inputs used for biome classification: temperature,
/// moisture and the elevation (snowline) threshold each get a low-frequency noise
/// displacement (≈ 300–600 px wavelengths) so biome borders meander in broad organic
/// sweeps. The earlier ~50 px octave has been removed — it made borders wobble faster
/// than a walk and is a prime source of "biomes change too fast" along a trail.
#[inline]
fn biome_warp(
    seeds: &crate::field::Seeds,
    x: f32,
    y: f32,
    temp: f32,
    moist: f32,
    elev: f32,
) -> (f32, f32, f32) {
    let nt = 0.70 * perlin2(seeds.warp1 ^ 0xB1A1, x * 0.0022 + y * 0.0010 + 1.9, y * 0.0025 - 0.7)
        + 0.30 * perlin2(seeds.warp2 ^ 0xB1A2, x * 0.0068 - y * 0.0041 - 3.4, y * 0.0057 + 2.2);
    let nm = 0.70 * perlin2(seeds.warp2 ^ 0xB1B1, x * 0.0020 - y * 0.0011 + 5.2, y * 0.0024 + 1.4)
        + 0.30 * perlin2(seeds.warp1 ^ 0xB1B2, x * 0.0064 + y * 0.0044 + 2.6, y * 0.0055 - 3.1);
    let ne = 0.70 * perlin2(seeds.warp1 ^ 0xB1C1, x * 0.0024 + y * 0.0012 - 6.3, y * 0.0022 + 2.8)
        + 0.30 * perlin2(seeds.warp2 ^ 0xB1C2, x * 0.0072 - y * 0.0048 + 4.4, y * 0.0061 - 1.7);
    (
        temp + 0.024 * nt,
        moist + 0.024 * nm,
        (elev + 0.020 * ne).clamp(0.0, 1.0),
    )
}

/// The two strongest biomes of a blend-weight vector plus the runner-up's share of the
/// pair (`0..=0.5`): how far the pixel has moved across the border zone (0 = pure
/// dominant biome, 0.5 = exact 50/50 line).
#[inline]
fn top_two_weights(weights: &[f32; Biome::COUNT]) -> (usize, usize, f32) {
    let mut hi = 0usize;
    let mut w_hi = -1.0f32;
    let mut lo = 0usize;
    let mut w_lo = -1.0f32;
    for (k, &wk) in weights.iter().enumerate() {
        if wk > w_hi {
            lo = hi;
            w_lo = w_hi;
            hi = k;
            w_hi = wk;
        } else if wk > w_lo {
            lo = k;
            w_lo = wk;
        }
    }
    (
        hi,
        lo,
        (w_lo / (w_hi + w_lo).max(1e-5)).clamp(0.0, 0.5),
    )
}

/// Smooth stepped biome-border blend for one world pixel:
/// `(dominant biome, other biome, runner-up pair share, quantised mix)`.
///
/// The runner-up share raises the palette mix through twelve fine quantized steps
/// (≈ 0 → 4.2 % → 8.3 % → … → 50 %) across the **entire** weight-transition zone.
/// The contour is bent only by the low-frequency climate warp; there is no clump
/// field or local wobble picking whole patches of the runner-up biome, so a border
/// reads as one long, calm gradient rather than interlocking islands of palette.
/// Shared by ground, cliff-wall, lip and outline callers so every material crosses a
/// biome border on the same geometry.
#[inline]
fn biome_fringe(
    seeds: &crate::field::Seeds,
    weights: &[f32; Biome::COUNT],
    xi: i32,
    yi: i32,
) -> (Biome, Biome, f32, f32) {
    let _ = (seeds, xi, yi);
    let (hi, lo, frac_lo) = top_two_weights(weights);
    if frac_lo <= 0.0 {
        return (Biome::ALL[hi], Biome::ALL[lo], 0.0, 0.0);
    }
    // Twelve fine steps of 1/24 (≈ 4.2 % each, up to 50 %): small palette shifts
    // across the whole wide transition zone. No local wobble here — the climate warp
    // already bends the contours gently, and extra pixel-scale wobble turned slow
    // gradients into camo blobs along coasts and flat borders.
    let step = (frac_lo * 24.0).clamp(0.0, 12.0).floor();
    let mix = step / 24.0;
    (Biome::ALL[hi], Biome::ALL[lo], frac_lo, mix)
}

/// Blend the dominant biome's material palette with the runner-up on a quantised
/// border fringe: ground tones, cliff lip tones, the whole cliff face palette
/// (`hi/mid/shadow/deep/outline/accent`), trail ramp and the detail accents. Identity
/// (`biome`), detail-stamp style, prop table, lip depth and cave chance stay the
/// dominant def's so stamp sets and wall shapes never mix weirdly.
#[inline]
fn blend_biome_def(own: &BiomeDef, other: &BiomeDef, mix: f32) -> BiomeDef {
    let mut out = *own;
    if mix <= 0.0 || own.biome == other.biome {
        return out;
    }
    for k in 0..6 {
        out.ground[k] = mix_rgb(own.ground[k], other.ground[k], mix);
    }
    out.cliff.lip_hi = mix_rgb(own.cliff.lip_hi, other.cliff.lip_hi, mix);
    out.cliff.lip_mid = mix_rgb(own.cliff.lip_mid, other.cliff.lip_mid, mix);
    out.cliff.lip_shadow = mix_rgb(own.cliff.lip_shadow, other.cliff.lip_shadow, mix);
    out.cliff.hi = mix_rgb(own.cliff.hi, other.cliff.hi, mix);
    out.cliff.mid = mix_rgb(own.cliff.mid, other.cliff.mid, mix);
    out.cliff.shadow = mix_rgb(own.cliff.shadow, other.cliff.shadow, mix);
    out.cliff.deep = mix_rgb(own.cliff.deep, other.cliff.deep, mix);
    out.cliff.outline = mix_rgb(own.cliff.outline, other.cliff.outline, mix);
    out.cliff.accent = mix_rgb(own.cliff.accent, other.cliff.accent, mix);
    out.ramp.hi = mix_rgb(own.ramp.hi, other.ramp.hi, mix);
    out.ramp.mid = mix_rgb(own.ramp.mid, other.ramp.mid, mix);
    out.ramp.shadow = mix_rgb(own.ramp.shadow, other.ramp.shadow, mix);
    out.ramp.edge = mix_rgb(own.ramp.edge, other.ramp.edge, mix);
    out.detail_a = mix_rgb(own.detail_a, other.detail_a, mix);
    out.detail_b = mix_rgb(own.detail_b, other.detail_b, mix);
    out
}

/// Calm surface for soft-slope hills: a few broad perlin clumps and occasional blade
/// dabs, thinning out toward the region edge. The cel tone bands carry the form; no
/// dense per-pixel speckle and no square lattice chunks.
#[inline]
fn soft_texture_pixel(
    def: &BiomeDef,
    xi: i32,
    yi: i32,
    tone: i32,
    nf: &NoiseField,
    seeds: &crate::field::Seeds,
    edge: f32,
) -> Option<Rgb> {
    let x = xi as f32;
    let y = yi as f32;
    let (_t8, t4, t2) = nf.tex(xi, yi);
    let t = |off: i32| -> Rgb {
        let k = tone + off;
        if k < 0 {
            darken(def.ground[0], (-k as f32) * 0.12)
        } else if k > 5 {
            lighten(def.ground[5], (k - 5) as f32 * 0.14)
        } else {
            def.ground[k as usize]
        }
    };
    // Soft-hill surface: mostly the clean cel tone itself. Only a few broad, low-contrast
    // light/shade swells survive (and they thin toward the region edge); the old dense
    // 36 px dark/light blobs read as stains on Taiga/Alpine/Highland slopes. Tiny blade
    // dabs and blossom clusters remain as sparse accents.
    let big = perlin2(seeds.pat1 ^ 0x50F1, x * 0.022 + 2.1, y * 0.020 - 1.3);
    let med = perlin2(seeds.pat2 ^ 0x50F2, x * 0.050 - 4.2, y * 0.046 + 3.3);
    let fine = value1(seeds.stipple ^ 0x50F3, x * 0.14 + y * 0.17 + 1.3);
    let sparse = 0.04 + 0.24 * edge;
    if big > 0.50 - 1.8 * sparse && med > 0.32 {
        return Some(t(1));
    }
    if big < -0.56 + 0.8 * sparse && med < -0.16 {
        return Some(t(-1));
    }
    if med > 0.66 && fine > 0.74 {
        return Some(t(1));
    }
    // Rare clustered 2–4 px blossom dab: a 2 px-grain peak gated by the 4 px octave,
    // not a 1 px hash fleck.
    if t2 > 0.90 && t4 > 0.64 {
        return Some(def.detail_a);
    }
    None
}

/// Precomputed per-tile noise lattices: the procedural dither field (shared with
/// [`dither_u`]) and the material surface-texture fields, sampled bilinearly at 8 px,
/// 4 px and 2 px scales. Built once per baked tile; covers the whole scan area
/// (`TILE_PX` wide, `TILE_PX + MAX_Z` rows plus margins).
struct NoiseField {
    ox: i32,
    oy: i32,
    w16: usize,
    h16: usize,
    w8: usize,
    h8: usize,
    w4: usize,
    h4: usize,
    w2: usize,
    h2: usize,
    d16: Vec<f32>,
    d8: Vec<f32>,
    d4: Vec<f32>,
    t8: Vec<f32>,
    t4: Vec<f32>,
    t2: Vec<f32>,
}

impl NoiseField {
    fn build(seeds: &crate::field::Seeds, x0: i32, y0: i32) -> Self {
        // Lattice origin 16 px left / above the tile (all scale origins are world
        // multiples of 16, 8, 4 and 2 respectively) so every painted pixel stays inside.
        let ox = x0 - 16;
        let oy = y0 - 16;
        let x1 = x0 + TILE_PX as i32 + 16;
        let y1 = y0 + TILE_PX as i32 + MAX_Z as i32 + 16;
        let w16 = ((x1 - ox) / 16 + 1) as usize;
        let h16 = ((y1 - oy) / 16 + 1) as usize;
        let w8 = ((x1 - ox) / 8 + 1) as usize;
        let h8 = ((y1 - oy) / 8 + 1) as usize;
        let w4 = ((x1 - ox) / 4 + 1) as usize;
        let h4 = ((y1 - oy) / 4 + 1) as usize;
        let w2 = ((x1 - ox) / 2 + 1) as usize;
        let h2 = ((y1 - oy) / 2 + 1) as usize;
        let fill = |seed: u64, scale: i32, nx: usize, ny: usize| -> Vec<f32> {
            let bx = ox.div_euclid(scale);
            let by = oy.div_euclid(scale);
            let mut v = vec![0.0f32; nx * ny];
            for j in 0..ny {
                for i in 0..nx {
                    v[j * nx + i] = hash01(seed, bx + i as i32, by + j as i32);
                }
            }
            v
        };
        NoiseField {
            ox,
            oy,
            w16,
            h16,
            w8,
            h8,
            w4,
            h4,
            w2,
            h2,
            d16: fill(seeds.stipple ^ 0xD16, 16, w16, h16),
            d8: fill(seeds.stipple ^ 0xD17, 8, w8, h8),
            d4: fill(seeds.stipple ^ 0xD18, 4, w4, h4),
            t8: fill(seeds.stipple ^ 0x7E11, 8, w8, h8),
            t4: fill(seeds.stipple ^ 0x7E12, 4, w4, h4),
            t2: fill(seeds.stipple ^ 0x7E13, 2, w2, h2),
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn lat(vals: &[f32], nx: usize, ny: usize, ox: i32, oy: i32, scale: i32, x: i32, y: i32) -> f32 {
        let lx = x - ox;
        let ly = y - oy;
        let i = (lx.div_euclid(scale) as usize).min(nx - 2);
        let j = (ly.div_euclid(scale) as usize).min(ny - 2);
        let fx = (lx - (i as i32) * scale) as f32 * (1.0 / scale as f32);
        let fy = (ly - (j as i32) * scale) as f32 * (1.0 / scale as f32);
        let u = fx * fx * (3.0 - 2.0 * fx);
        let v = fy * fy * (3.0 - 2.0 * fy);
        let row0 = j * nx + i;
        let row1 = row0 + nx;
        let a = vals[row0];
        let b = vals[row0 + 1];
        let c = vals[row1];
        let d = vals[row1 + 1];
        let l = a + (b - a) * u;
        let r = c + (d - c) * u;
        l + (r - l) * v
    }

    /// Procedural-noise dither threshold (`0..=1`) for world pixel `(x, y)` —
    /// identical to [`dither_u`] for the same coordinates.
    #[inline]
    fn dither(&self, x: i32, y: i32, seeds: &crate::field::Seeds) -> f32 {
        let n16 = Self::lat(&self.d16, self.w16, self.h16, self.ox, self.oy, 16, x, y);
        let n8 = Self::lat(&self.d8, self.w8, self.h8, self.ox, self.oy, 8, x, y);
        let n4 = Self::lat(&self.d4, self.w4, self.h4, self.ox, self.oy, 4, x, y);
        dither_value(x, y, seeds, n16, n8, n4)
    }

    /// Surface-texture octaves `(8 px drifts, 4 px mid noise, 2 px grain)` in `0..=1`.
    #[inline]
    fn tex(&self, x: i32, y: i32) -> (f32, f32, f32) {
        (
            Self::lat(&self.t8, self.w8, self.h8, self.ox, self.oy, 8, x, y),
            Self::lat(&self.t4, self.w4, self.h4, self.ox, self.oy, 4, x, y),
            Self::lat(&self.t2, self.w2, self.h2, self.ox, self.oy, 2, x, y),
        )
    }
}

/// Procedural surface texture for every terrain material: large drift/clump patches
/// (8 px noise) → medium streaks/ripples (4 px noise) → grain/sparkle (2 px noise).
/// Rare accents are coherent 2–4 px dabs (2 px-grain peaks gated by the 4 px octave),
/// never 1 px hash confetti. Every pick is a hard palette colour (no alpha blending,
/// no new loose colours outside the biome's `ground` tones and `detail_a`/`detail_b`
/// accents). Returns `None` when the base tone is already the right pick.
#[inline]
fn texture_pixel(
    def: &BiomeDef,
    xi: i32,
    yi: i32,
    tone: i32,
    nf: &NoiseField,
    seeds: &crate::field::Seeds,
) -> Option<Rgb> {
    let (a, b, c) = nf.tex(xi, yi);
    let xf = xi as f32;
    let yf = yi as f32;
    // Coherent 2–4 px accent dabs: a 2 px-grain peak gated by the 4 px octave (a
    // hash-per-pixel threshold here would print 1 px confetti). The two helpers are
    // the bright and dark tails of the same grain field.
    let bright_dab = c > 0.80 && b > 0.55;
    let dark_dab = c < 0.20 && b < 0.45;
    // One palette step around the local tone. Beyond the palette's ends the step
    // brightens / darkens the end tone instead of clamping to a duplicate, so bright
    // materials (snow, sunlit savanna, sand) still show clumps and darks.
    let t = |off: i32| -> Rgb {
        let k = tone + off;
        if k < 0 {
            darken(def.ground[0], (-k as f32) * 0.12)
        } else if k > 5 {
            lighten(def.ground[5], (k - 5) as f32 * 0.14)
        } else {
            def.ground[k as usize]
        }
    };
    match def.detail {
        DetailStyle::GrassTufts => {
            // Bright grass clumps over deeper turf, blade dabs, rare flower specks.
            if a > 0.62 && b > 0.34 {
                return Some(t(1));
            }
            if a < 0.36 {
                return Some(t(-1));
            }
            if b > 0.78 && c > 0.66 {
                return Some(t(2));
            }
            if b < 0.32 && a < 0.5 {
                return Some(t(-1));
            }
            if bright_dab {
                return Some(def.detail_a);
            }
            None
        }
        DetailStyle::LeafLitter => {
            // Leafy clumps with rust/ochre flecks and bright specks.
            if a > 0.60 {
                return Some(t(1));
            }
            if a < 0.38 {
                return Some(t(-1));
            }
            // Bright 2–4 px dab cores inside the leaf clumps.
            if bright_dab {
                return Some(t(2));
            }
            if b > 0.68 && c > 0.58 {
                // Coherent rust/ochre patch pick (value noise), never a per-pixel coin.
                let pick = value1(seeds.stipple ^ 0x7E97, xf * 0.085 + yf * 0.061 + 2.4);
                return Some(if pick > 0.0 { def.detail_a } else { def.detail_b });
            }
            None
        }
        DetailStyle::PineNeedles => {
            // Needle streaks over darker duff.
            if b > 0.66 && c > 0.55 {
                return Some(t(1));
            }
            if a < 0.40 {
                return Some(t(-1));
            }
            if b < 0.30 {
                return Some(t(-2));
            }
            if bright_dab {
                return Some(def.detail_a);
            }
            None
        }
        DetailStyle::SnowDrifts => {
            // Soft blue-white wind drifts, cooler hollows, sparse sparkle.
            if a > 0.62 && b > 0.36 {
                return Some(lighten(def.ground[4], 0.35));
            }
            if a < 0.34 {
                return Some(def.ground[3]);
            }
            // Drift sparkle caps (warm white) and cool hollow dabs, both 2–4 px clusters.
            if bright_dab {
                return Some(def.ground[5]);
            }
            if dark_dab {
                return Some(def.ground[2]);
            }
            if b > 0.64 && c > 0.55 {
                return Some(def.ground[4]);
            }
            None
        }
        DetailStyle::MarshTufts => {
            // Mottled moss/algae mats with sunlit scum, deep wet hollows and reed dabs.
            if a > 0.70 && b > 0.46 {
                return Some(lighten(def.ground[4], 0.18));
            }
            if a < 0.23 && b < 0.56 {
                return Some(darken(def.ground[2], 0.12));
            }
            if a > 0.58 {
                return Some(t(1));
            }
            if a < 0.36 {
                return Some(t(-1));
            }
            if b > 0.68 && c > 0.60 {
                // Coherent reed/seed-head patch pick, clustered on the 4 px clump.
                let pick = value1(seeds.stipple ^ 0x7E96, xf * 0.10 + yf * 0.07 - 2.1);
                return Some(if pick > 0.0 { def.detail_a } else { def.detail_b });
            }
            if dark_dab {
                return Some(def.detail_b);
            }
            None
        }
        DetailStyle::DryGrass => {
            // Straw clumps, sun-bleached tops, bare-earth gaps and dry seed-head flecks.
            if a > 0.70 && b > 0.46 {
                return Some(lighten(def.ground[4], 0.15));
            }
            if a < 0.22 && b < 0.56 {
                return Some(darken(def.ground[1], 0.12));
            }
            if a > 0.60 {
                return Some(t(1));
            }
            if a < 0.36 {
                return Some(t(-1));
            }
            // Sun-bleached seed-head clumps (tone +2) and dry-earth accent dabs.
            if bright_dab {
                return Some(t(2));
            }
            if dark_dab {
                return Some(def.detail_a);
            }
            if b > 0.64 {
                return Some(t(1));
            }
            if b < 0.30 {
                return Some(t(-1));
            }
            None
        }
        DetailStyle::SandRipples => {
            // Wind-ripple dashes warped by the drift field, sunlit dune crests, damp
            // hollows, grain glints and pebble flecks.
            if a > 0.70 && b > 0.46 {
                return Some(lighten(def.ground[4], 0.15));
            }
            if a < 0.22 && b < 0.56 {
                return Some(darken(def.ground[1], 0.12));
            }
            let ripple = (xi as f32 * 0.52 + yi as f32 * 0.24 + a * 7.5).sin() * 0.5 + 0.5;
            if ripple > 0.74 && b > 0.42 {
                return Some(t(1));
            }
            if ripple < 0.26 && b > 0.44 {
                return Some(t(-1));
            }
            // Grain glints as coherent 2–4 px dabs on the ripple crests.
            if c > 0.80 && b > 0.54 {
                return Some(t(1));
            }
            if dark_dab {
                return Some(def.detail_b);
            }
            None
        }
        DetailStyle::JungleTufts => {
            // Dense layered jungle clumps, bright leaves, rare bloom.
            if a > 0.56 {
                return Some(t(1));
            }
            if a < 0.34 {
                return Some(t(-1));
            }
            // Bright leaf / bloom dabs (2–4 px clusters) on the clump crests.
            if bright_dab {
                return Some(def.detail_a);
            }
            if b > 0.62 && c > 0.50 {
                return Some(t(2));
            }
            if b < 0.30 {
                return Some(t(-1));
            }
            None
        }
        DetailStyle::RockLichen => {
            // Slab patches, dark cracks, lichen flecks.
            if a > 0.60 {
                return Some(t(1));
            }
            if a < 0.38 {
                return Some(t(-1));
            }
            // Lichen dabs and dark mineral clusters (2–4 px), never 1 px hash flecks.
            if bright_dab {
                return Some(def.detail_a);
            }
            if b > 0.70 && c > 0.62 {
                return Some(t(-1));
            }
            if dark_dab {
                return Some(def.detail_b);
            }
            None
        }
    }
}

// ============================================================================
// Trail path pixels
// ============================================================================

/// Worn dirt/gravel path colour at a ground pixel, or `None` if the pixel is off the
/// trail. `td` is the exact trail-centreline distance (px); `shadow` is the cliff cast
/// shadow level (0..=2) falling on the ground.
#[inline]
fn path_pixel(
    def: &BiomeDef,
    seeds: &crate::field::Seeds,
    nf: &NoiseField,
    xi: i32,
    yi: i32,
    td: f32,
    shadow: u8,
) -> Option<Rgb> {
    let xf = xi as f32;
    let yf = yi as f32;
    // Winding width wobble; core half-width ≈ 3.9 ± 0.9 px (≈ 7–10 px footpath).
    let half = TRAIL_CORE_HALF - 0.3
        + 0.7 * value1(seeds.trail_tex, xf * 0.041 + yf * 0.032 + 1.7)
        + 0.4 * value1(seeds.trail_tex ^ 0x33, xf * 0.13 - yf * 0.11 - 3.1);
    let reach = half + TRAIL_EDGE + 0.8;
    if td > reach {
        return None;
    }
    // Coherent path wear: 4 px clod noise over 8 px drift (2–4 px clusters) replaces
    // the old per-pixel hash flecks, so the path never reads as 1 px confetti.
    let (t8, t4, t2) = nf.tex(xi, yi);
    let core = td <= half;
    if !core {
        let e = (td - half) / (reach - half);
        let clump = 0.60 * t4 + 0.40 * t8;
        if clump < 0.30 + 0.64 * e {
            return None;
        }
    }
    let rp = &def.ramp;
    let v = 0.62 * t4 + 0.38 * t8;
    let mut col = if v < 0.22 {
        rp.shadow
    } else if v > 0.84 {
        rp.hi
    } else {
        rp.mid
    };
    // Subtle worn edge just inside the footpath core.
    if td > half - 1.0 && v < 0.52 {
        col = rp.shadow;
    }
    // Occasional sunlit clod / pebble: coherent 2–4 px dabs on the 2 px grain.
    if t2 > 0.80 && t4 > 0.54 {
        col = rp.hi;
    } else if t2 < 0.18 && t4 < 0.46 {
        col = rp.edge;
    }
    if !core {
        col = if v < 0.58 { rp.shadow } else { rp.mid };
    }
    if shadow > 0 {
        col = darken(col, if shadow >= 2 { 0.24 } else { 0.12 });
    }
    Some(col)
}

// ============================================================================
// Wall (cliff face) pixels
// ============================================================================

/// Map a terrain biome + coastal depth to its `water_beds` family (from `docs/water-beds.md`).
#[inline]
fn coast_bed_kind(biome: Biome, depth: f32) -> BedKind {
    match biome {
        Biome::GloamfenMarsh => BedKind::SwampBed,
        Biome::SnowyAlpine => {
            if depth < 0.24 {
                BedKind::TarnBed
            } else {
                BedKind::FrozenLakeBed
            }
        }
        Biome::BorealTaiga => BedKind::TarnBed,
        _ => {
            if depth < 0.28 {
                BedKind::BeachShore
            } else {
                BedKind::OceanSeabed
            }
        }
    }
}

/// Map a terrain biome + river/plunge context to its `water_beds` family.
#[inline]
fn river_bed_kind(biome: Biome, depth: f32, plunge: bool) -> BedKind {
    if plunge {
        return BedKind::PlungePoolBed;
    }
    match biome {
        Biome::Rainforest => BedKind::CenoteFloor,
        Biome::SnowyAlpine | Biome::BorealTaiga => BedKind::TarnBed,
        Biome::GloamfenMarsh => BedKind::SwampBed,
        Biome::SunbakedDesert => BedKind::OasisBed,
        _ => {
            if depth < 0.22 {
                BedKind::Creekbed
            } else {
                BedKind::Riverbed
            }
        }
    }
}

/// Map an inland bog / swamp / oasis / pond pool to its `water_beds` family.
#[inline]
fn pool_bed_kind(biome: Biome) -> BedKind {
    match biome {
        Biome::GloamfenMarsh => BedKind::SwampBed,
        Biome::SunbakedDesert => BedKind::OasisBed,
        Biome::Rainforest => BedKind::CenoteFloor,
        _ => BedKind::PondFloor,
    }
}

/// Project's curated water absorption colour per `BedKind` (retained for future shader hookup).
#[allow(dead_code)]
#[inline]
fn bed_water_rgb(kind: BedKind) -> Rgb {
    match kind {
        BedKind::Riverbed => [48, 122, 158],
        BedKind::Creekbed => [70, 150, 140],
        BedKind::PondFloor => [64, 150, 128],
        BedKind::TarnBed => [96, 150, 186],
        BedKind::SwampBed => [44, 52, 30],
        BedKind::MarshBed => [92, 104, 58],
        BedKind::BeachShore => [66, 176, 180],
        BedKind::OceanSeabed => [38, 110, 176],
        BedKind::TidePoolBed => [64, 186, 192],
        BedKind::CenoteFloor => [48, 190, 184],
        BedKind::OasisBed => [52, 160, 178],
        BedKind::PlungePoolBed => [120, 168, 196],
        BedKind::HotSpringBed => [128, 196, 188],
        BedKind::FrozenLakeBed => [134, 170, 198],
    }
}

// --- Project's approved 5-band Sea of Stars / Eastward water palette (mirrors `src/water.rs`) ---
const W_FOAM: Rgb = [235, 253, 251];
const W_SHOAL: Rgb = [148, 240, 220];
const W_SHALLOW: Rgb = [60, 194, 200];
const W_MID: Rgb = [27, 138, 184];
const W_DEEP: Rgb = [20, 80, 144];
const W_ABYSS: Rgb = [11, 36, 84];

// Clean swamp/marsh water palette (rich jade-moss → deep teal).
const SW_FOAM: Rgb = [148, 196, 152];
const SW_SHOAL: Rgb = [72, 134, 108];
const SW_SHALLOW: Rgb = [46, 102, 86];
const SW_MID: Rgb = [32, 76, 68];
const SW_DEEP: Rgb = [20, 52, 50];
const SW_ABYSS: Rgb = [14, 36, 38];

// Clear alpine spring / glacial tarn water (cold, bright turquoise → cobalt depth).
const T_FOAM: Rgb = [244, 252, 255];
const T_SHOAL: Rgb = [178, 232, 234];
const T_SHALLOW: Rgb = [104, 198, 210];
const T_MID: Rgb = [54, 146, 186];
const T_DEEP: Rgb = [28, 92, 144];

// River-mouth estuary detail: surf foam, delta-island sand/gravel, pebbles & grass.
const MOUTH_FOAM: Rgb = [246, 254, 255];
const BAR_HI: Rgb = [232, 204, 142];
const BAR_MID: Rgb = [204, 172, 112];
const BAR_WET: Rgb = [152, 122, 84];
const BAR_PEBBLE: Rgb = [118, 104, 92];
const BAR_GRASS: Rgb = [84, 134, 68];
const BAR_GRASS_D: Rgb = [58, 104, 52];

/// World-space Voronoi cellular caustic edge strength (`0..=1`, mirrors `water_pixel.wesl`).
#[inline]
fn caustic_edge(x: f32, y: f32) -> f32 {
    let sx = x * 0.082;
    let sy = y * 0.082;
    let ix = sx.floor() as i32;
    let iy = sy.floor() as i32;
    let fx = sx - ix as f32;
    let fy = sy - iy as f32;
    let mut f1 = 9.0f32;
    let mut f2 = 9.0f32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let h = hash2(0xCA05_71C5, ix + ox, iy + oy);
            let px = ox as f32 + 0.18 + ((h & 255) as f32 / 255.0) * 0.64;
            let py = oy as f32 + 0.18 + (((h >> 8) & 255) as f32 / 255.0) * 0.64;
            let dx = px - fx;
            let dy = py - fy;
            let d = (dx * dx + dy * dy).sqrt();
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (1.0 - ((f2 - f1) * 5.2).clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

/// Paint a crisp, luminous **Sea of Stars / Eastward** 5-band stepped water pixel:
/// procedural-noise dither at band transitions, shallow Voronoi caustics (+1 band lift),
/// shoreline foam rim, and subtle calm `water_beds` silhouettes showing through only the
/// clearest shallows (NO muddy gravel tint, NO swell-arc overlays on beaches/ocean!).
#[inline]
fn river_or_sea_pixel(
    seeds: &crate::field::Seeds,
    xi: i32,
    yi: i32,
    depth: f32,
    kind: BedKind,
    inland_lily: bool,
    swamp: bool,
    dither: f32,
) -> Rgb {
    let pal = if swamp {
        [SW_SHOAL, SW_SHALLOW, SW_MID, SW_DEEP, SW_ABYSS]
    } else {
        [W_SHOAL, W_SHALLOW, W_MID, W_DEEP, W_ABYSS]
    };
    let foam = if swamp { SW_FOAM } else { W_FOAM };

    // Crisp shoreline foam collar (no repeating wave arcs!).
    if depth < 0.036 {
        return foam;
    }

    // 5-band stepped depth with procedural-noise dither at narrow transitions
    // (organic meandering bands, no ordered Bayer checker).
    let d_eff = (depth + (dither - 0.5) * 0.038).clamp(0.0, 1.0);
    let mut band: i32 = if d_eff < 0.14 {
        0
    } else if d_eff < 0.32 {
        1
    } else if d_eff < 0.54 {
        2
    } else if d_eff < 0.78 {
        3
    } else {
        4
    };

    // Depth-stepped Voronoi caustics in clear shallows (shifts palette up +1 step).
    if !swamp && depth < 0.42 && caustic_edge(xi as f32, yi as f32) > 0.62 {
        band = (band - 1).max(0);
    }

    let mut col = pal[band as usize];

    // Subtle calm seabed silhouettes visible only through the clearest shallows (never muddy soup!).
    if depth < 0.28 {
        let bed_seed = seeds.detail_cell ^ 0xBED5_0001;
        let b = water_beds::pixel(bed_seed, kind, xi as f32, yi as f32, depth.max(0.08));
        let bed_mix = ((1.0 - depth / 0.28) * 0.24).clamp(0.0, 0.24);
        col = mix_rgb(col, [b[0], b[1], b[2]], bed_mix);
    }

    // Optional floating lily pads / duckweed in calm inland rivers and swamp pools.
    if inland_lily && depth > 0.14 && depth < 0.78 {
        let cell = 16i32;
        let lx = xi.div_euclid(cell);
        let ly = yi.div_euclid(cell);
        let h = hash2(seeds.detail_cell ^ 0x1117, lx, ly);
        let chance = if swamp { 32 } else { 10 };
        if (h & 255) < chance {
            let cx = lx * cell + 4 + ((h >> 8) % 8) as i32;
            let cy = ly * cell + 4 + ((h >> 16) % 8) as i32;
            let dx = xi - cx;
            let dy = yi - cy;
            let d2 = dx * dx + dy * dy;
            if d2 <= 9 && !(dx >= 1 && dy == 0) {
                if d2 >= 5 {
                    return [34, 82, 48];
                }
                if ((h >> 24) & 7) == 0 && dx == -1 && dy == -1 {
                    return [246, 156, 186]; // rare blossom dot
                }
                return if dx <= 0 && dy <= 0 {
                    [116, 192, 88]
                } else {
                    [74, 146, 70]
                };
            }
        }
    }
    col
}

/// Paint one pixel of flowing river water: 5 stepped depth bands across the channel
/// (shallow turquoise edges → deep centre), flow-aligned current streaks, riffle dabs in
/// narrow upland reaches, a crisp foam collar at the waterline, calm lilies in slow
/// reaches, froth in a plunge apron below waterfalls, and clear alpine-tarn colours at
/// high mountain springs. `s.river` is the normalized distance from the centreline
/// (`< 0.94` = water) and `s.half_w`/`s.rdist` give the real px position in the channel.
#[allow(clippy::too_many_arguments)]
fn river_water_pixel(
    seeds: &crate::field::Seeds,
    biome: Biome,
    xi: i32,
    yi: i32,
    s: &Sample,
    dither: f32,
    nf: &NoiseField,
    plunge: bool,
    coastal: f32,
) -> Rgb {
    let swap = biome == Biome::GloamfenMarsh;
    let alpine = s.elev >= 0.46;
    let pal = if swap {
        [SW_SHOAL, SW_SHALLOW, SW_MID, SW_DEEP, SW_ABYSS]
    } else if alpine {
        [T_SHOAL, T_SHALLOW, T_MID, T_DEEP, W_DEEP]
    } else {
        [W_SHOAL, W_SHALLOW, W_MID, W_DEEP, W_ABYSS]
    };
    let foam = if swap {
        SW_FOAM
    } else if alpine {
        T_FOAM
    } else {
        W_FOAM
    };
    let n = s.river.clamp(0.0, 0.94);
    let hw = s.half_w.max(0.5);
    // Estuary shallows: toward the shoreline the channel becomes shallow, clear
    // estuarine water (depth shrinks) so it can merge seamlessly into the sea palette.
    let depth = ((1.0 - n / 0.94).clamp(0.0, 1.0) * (1.0 - 0.72 * coastal)).clamp(0.0, 1.0);
    let d_in = ((0.94 - n) * hw).max(0.0); // px inside the waterline
    let fx = s.flow_x;
    let fy = s.flow_y;
    let u = xi as f32 * fx + yi as f32 * fy; // downstream coordinate
    let w = -xi as f32 * fy + yi as f32 * fx; // cross-stream coordinate
    let (t8, t4, t2) = nf.tex(xi, yi);
    let _ = t2;

    // Plunge apron beneath a waterfall: coherent billowing foam puffs with turquoise gaps.
    if plunge {
        let puff = 0.58 * t8 + 0.42 * value1(seeds.detail_cell ^ 0xF0A3, u * 0.22 + w * 0.19);
        if puff > 0.48 || (t4 > 0.62 && t8 > 0.36) || depth < 0.32 {
            return if puff > 0.72 || t8 > 0.74 {
                [246, 254, 255]
            } else {
                foam
            };
        }
    }
    // Crisp foam collar along the waterline (1–2 px, broken by noise).
    if d_in < 1.55 + 0.7 * t4 {
        return foam;
    }
    // Depth bands with noise dither, shifted by flow-aligned current streaks.
    let streak = 0.62 * value1(seeds.river_warp ^ 0x51, u * 0.024 - w * 0.050 + 3.0)
        + 0.38 * value1(seeds.river_warp ^ 0x52, u * 0.068 + w * 0.115 - 1.7);
    let mut d_eff = (depth + (dither - 0.5) * 0.075).clamp(0.0, 1.0);
    if streak > 0.63 && n < 0.86 {
        d_eff = (d_eff - 0.10).clamp(0.0, 1.0); // sunlit shallower current filament
    } else if streak < 0.35 {
        d_eff = (d_eff + 0.10).clamp(0.0, 1.0); // deeper scoured thread
    }
    let mut band: usize = if d_eff < 0.18 {
        0
    } else if d_eff < 0.40 {
        1
    } else if d_eff < 0.64 {
        2
    } else if d_eff < 0.88 {
        3
    } else {
        4
    };
    // Riffle dabs in narrow or upland reaches (fast broken water).
    if !swap && (hw < 7.5 || s.elev > 0.34) && n < 0.82 {
        let rf = value1(seeds.river_warp ^ 0x5F, u * 0.105 + w * 0.26);
        if rf > 0.58 && dither > 0.32 && band <= 2 {
            return if dither > 0.70 { [244, 253, 255] } else { pal[0] };
        }
    }
    // Flow-aligned calm ripple highlight lines.
    if band >= 1 && band <= 3 && value1(seeds.river_warp ^ 0x33, u * 0.032 - w * 0.066 + 1.0) > 0.665 {
        band -= 1;
    }
    let mut col = pal[band];
    // Calm deep-centre highlight in wide lowland trunks (a soft sunlit band through
    // the darkest thread, never a black hole).
    if hw >= 16.0 && n < 0.36 && streak < 0.52 && t8 < 0.55 && band >= 3 {
        col = lighten(pal[band], 0.07);
    }
    // Gravel / seabed silhouettes only through the clearest shallows.
    if depth < 0.26 {
        let kind = river_bed_kind(biome, depth, false);
        let bed_seed = seeds.detail_cell ^ 0xBED5_0001;
        let b = water_beds::pixel(bed_seed, kind, xi as f32, yi as f32, depth.max(0.08));
        let mix = ((1.0 - depth / 0.26) * 0.22).clamp(0.0, 0.22);
        col = mix_rgb(col, [b[0], b[1], b[2]], mix);
    }
    // Floating lily pads / duckweed in slow calm reaches (not in the brackish mouth).
    if !plunge && coastal < 0.35 && depth > 0.20 && depth < 0.80 && streak < 0.55 {
        let cell = 16i32;
        let lx = xi.div_euclid(cell);
        let ly = yi.div_euclid(cell);
        let h = hash2(seeds.detail_cell ^ 0x1117, lx, ly);
        let chance = if swap { 21 } else { 7 };
        if (h & 255) < chance {
            let cx = lx * cell + 4 + ((h >> 8) % 8) as i32;
            let cy = ly * cell + 4 + ((h >> 16) % 8) as i32;
            let dx = xi - cx;
            let dy = yi - cy;
            let d2 = dx * dx + dy * dy;
            if d2 <= 9 && !(dx >= 1 && dy == 0) {
                if d2 >= 5 {
                    return [34, 82, 48];
                }
                if ((h >> 24) & 7) == 0 && dx == -1 && dy == -1 {
                    return [246, 156, 186];
                }
                return if dx <= 0 && dy <= 0 {
                    [116, 192, 88]
                } else {
                    [74, 146, 70]
                };
            }
        }
    }
    col
}

/// Layered river bank beside the waterline: wet dark rim → gravel / pebble bar that
/// bulges out in point-bar patches along the river → damp mossy/soil fringe fading into
/// the ground. Palette-only tones from the biome's ramp + ground palettes; snowy
/// stones on alpine rivers, pale sand bars in deserts/savanna, mossy stones in forests
/// and marsh. Returns `None` beyond the bank (normal ground takes over).
#[allow(clippy::too_many_arguments)]
fn river_bank_pixel(
    seeds: &crate::field::Seeds,
    def: &BiomeDef,
    biome: Biome,
    s: &Sample,
    xi: i32,
    yi: i32,
    nf: &NoiseField,
) -> Option<Rgb> {
    let hw = s.half_w;
    if hw < 0.35 {
        return None;
    }
    let d = s.rdist - 0.94 * hw; // px beyond the waterline
    if d < 0.0 || d > 16.0 * (hw / 13.0).clamp(0.22, 1.35) + 2.0 {
        return None;
    }
    let (a, b, c) = nf.tex(xi, yi);
    let rp = &def.ramp;
    let cp = &def.cliff;
    let u = xi as f32 * s.flow_x + yi as f32 * s.flow_y;
    let bar = 0.62 * value1(seeds.river_warp ^ 0xB0, u * 0.016 + 2.0) + 0.38 * a;
    let sandy = matches!(biome, Biome::SunbakedDesert | Biome::SunlitSavanna | Biome::GloamfenMarsh);
    let cold = matches!(biome, Biome::SnowyAlpine | Biome::BorealTaiga);
    let mossy = matches!(
        biome,
        Biome::EmeraldMeadow | Biome::AutumnWoodland | Biome::Rainforest | Biome::GloamfenMarsh
    );
    // Bank width scales with river size (thin brooks keep a narrow rim; big trunks get
    // broad gravel bars and a damp fringe; estuary banks near the sea are the widest
    // and pebblier, cutting a clean gravel channel through the beach).
    let coastal = smoothstep((s.coast + 0.12) / 0.12);
    let scale = (hw / 13.0).clamp(0.22, 1.35);
    let wet_w = 0.75 + 0.55 * b * (0.4 + 0.6 * scale);
    let bar_w = scale
        * (1.0 + 0.30 * coastal)
        * (2.1 + 1.8 * b + if sandy { 1.6 } else { 0.0 } + 4.5 * smoothstep((bar - 0.55) / 0.25));
    let damp_w = scale * (2.2 + 1.6 * c) * (1.0 - 0.30 * coastal);
    // 1) wet waterline rim.
    if d < wet_w {
        return Some(darken(rp.shadow, if cold { 0.08 } else { 0.20 }));
    }
    // 2) gravel / pebble bar.
    if d < wet_w + bar_w {
        let lt = (d - wet_w) / bar_w;
        let mut col = if lt < 0.34 {
            darken(rp.mid, if cold { 0.04 } else { 0.12 })
        } else if lt > 0.72 {
            lighten(rp.mid, 0.08)
        } else {
            rp.mid
        };
        // Coherent 2–4 px pebble/stone dabs (no per-pixel white hash confetti).
        let pebble = 0.55 * c + 0.45 * b;
        if pebble > 0.78 - 0.08 * coastal {
            col = darken(rp.shadow, 0.05);
        } else if pebble < 0.22 {
            col = lighten(rp.hi, 0.10);
        } else if c > 0.74 {
            col = mix_rgb(col, rp.hi, 0.5);
        }
        if cold && b > 0.56 {
            col = if c > 0.46 { lighten(cp.lip_hi, 0.05) } else { cp.lip_hi };
        }
        if sandy && bar > 0.64 && lt > 0.28 {
            col = mix_rgb(col, def.ground[4], 0.45);
        }
        return Some(col);
    }
    // 3) damp soil / moss fringe blending into the ground.
    if d < wet_w + bar_w + damp_w {
        let lt = (d - wet_w - bar_w) / damp_w;
        let base = if mossy && b > 0.42 {
            mix_rgb(darken(rp.shadow, 0.06), def.ground[1], 0.50)
        } else {
            mix_rgb(rp.shadow, def.ground[1], 0.38)
        };
        return Some(if lt < 0.55 {
            base
        } else {
            mix_rgb(base, def.ground[3], 0.35)
        });
    }
    None
}

/// Golden beach / snow shore / marsh mud shoreline palette: `[dry hi, dry mid, wet,
/// shoreline rim]`.
#[inline]
fn beach_palette(biome: Biome) -> [Rgb; 4] {
    match biome {
        Biome::SnowyAlpine | Biome::BorealTaiga => [
            [216, 214, 206],
            [184, 182, 174],
            [136, 138, 138],
            [84, 86, 94],
        ],
        Biome::GloamfenMarsh => [[96, 112, 70], [78, 72, 52], [56, 46, 36], [34, 28, 24]],
        _ => [[242, 214, 152], [212, 178, 118], [154, 122, 82], [104, 80, 56]],
    }
}

/// A low sandy/gravel delta island sitting mid-mouth of a major river: only where the
/// channel is wide (>= 32 px half-width), inside the open-sea band just past the
/// shoreline, and narrow enough that clear water channels remain on both sides
/// (`rdist < ~0.4 × half_w`). Deterministic from world noise + the mouth's flow axes.
#[inline]
fn mouth_bar_pixel(
    seeds: &crate::field::Seeds,
    biome: Biome,
    xi: i32,
    yi: i32,
    s: &Sample,
    nf: &NoiseField,
) -> Option<Rgb> {
    let hw = s.half_w;
    if hw < 32.0 || s.river > 0.9 || s.coast <= 0.0 {
        return None;
    }
    let u = xi as f32 * s.flow_x + yi as f32 * s.flow_y;
    let wob = value1(seeds.river_warp ^ 0xBA21, u * 0.010 + 2.0);
    let c_mid = 0.050 + 0.018 * wob;
    let span = 0.015 + 0.013 * value1(seeds.river_warp ^ 0xBA22, u * 0.014 + 5.0);
    let dc = (s.coast - c_mid) / span;
    if dc.abs() >= 1.0 {
        return None;
    }
    let rr = s.rdist / hw;
    let half = 0.34 + 0.12 * value1(seeds.river_warp ^ 0xBA23, u * 0.021 + 7.0);
    let ir = (half * (1.0 - dc * dc).sqrt()).max(0.06);
    if rr >= ir {
        return None;
    }
    let (_t8, t4, t2) = nf.tex(xi, yi);
    let pebble = 0.55 * t2 + 0.45 * t4;
    let cold = matches!(biome, Biome::SnowyAlpine | Biome::BorealTaiga);
    let swamp = biome == Biome::GloamfenMarsh;
    // Wet rim: outer edge of the bar and the coast-wise tips, broken by noise.
    let wet = rr / ir > 0.74
        || dc.abs() > 0.78
        || value1(seeds.river_warp ^ 0xBA25, xi as f32 * 0.13 + yi as f32 * 0.09) > 0.72;
    if wet {
        return Some(if cold {
            [126, 128, 132]
        } else if swamp {
            [70, 66, 46]
        } else {
            BAR_WET
        });
    }
    // Dry sand / gravel body with pebbles and grass tufts.
    let (hi, mid) = if cold {
        ([236, 234, 228], [198, 196, 190])
    } else if swamp {
        ([176, 160, 98], [142, 128, 76])
    } else {
        (BAR_HI, BAR_MID)
    };
    let lt = value1(seeds.river_warp ^ 0xBA26, xi as f32 * 0.08 + yi as f32 * 0.11 + 1.0);
    let mut col = if pebble < 0.24 {
        if cold {
            [140, 142, 148]
        } else {
            BAR_PEBBLE
        }
    } else if pebble > 0.78 {
        darken(mid, 0.14)
    } else if lt > 0.62 {
        hi
    } else {
        mid
    };
    if !cold
        && !swamp
        && rr < ir * 0.62
        && dc.abs() < 0.55
        && t4 > 0.52
        && value1(seeds.river_warp ^ 0xBA27, u * 0.33 + 4.0) > 0.58
    {
        col = if pebble > 0.52 { BAR_GRASS } else { BAR_GRASS_D };
    }
    Some(col)
}

/// Mouth water where the river channel overlaps open sea: a shallow turquoise estuary
/// plume that blends by calm depth steps into the same sea palette as the surrounding
/// bay (no abrupt rectangle, no surf arcs), with the river's foam collar continuing
/// along the waterline, an along-flow sediment plume gently lifting the band, sparse
/// plume riffles, and froth where a sea-cliff waterfall plunges into the sea.
#[allow(clippy::too_many_arguments)]
fn mouth_sea_pixel(
    seeds: &crate::field::Seeds,
    biome: Biome,
    xi: i32,
    yi: i32,
    s: &Sample,
    dither: f32,
    nf: &NoiseField,
    plunge: bool,
) -> Rgb {
    let swap = biome == Biome::GloamfenMarsh;
    let pal = if swap {
        [SW_SHOAL, SW_SHALLOW, SW_MID, SW_DEEP, SW_ABYSS]
    } else {
        [W_SHOAL, W_SHALLOW, W_MID, W_DEEP, W_ABYSS]
    };
    let foam = if swap { SW_FOAM } else { W_FOAM };
    let hw = s.half_w.max(1.0);
    let n = s.river.clamp(0.0, 1.1);
    let d_in = (0.94 * hw - s.rdist).max(0.0);
    let depth_sea = (s.coast * 4.2).clamp(0.0, 1.0);
    // Estuary plume: shallow clear water in the channel core near the shore, fading
    // into the bay's own depth profile at the channel edge and further offshore.
    let core = smoothstep((1.0 - n) / 0.30);
    let far = smoothstep((s.coast - 0.05) / 0.16);
    let est = (0.075 + 0.20 * (1.0 - n.min(0.92))).clamp(0.07, 0.30);
    let depth = depth_sea + (est - depth_sea) * core * (1.0 - far * 0.55);
    let u = xi as f32 * s.flow_x + yi as f32 * s.flow_y;
    let w = -xi as f32 * s.flow_y + yi as f32 * s.flow_x;
    let (t8, t4, _t2) = nf.tex(xi, yi);
    // Foam collar continuing the river's waterline foam along the estuary edge — only
    // near the shore; further offshore the plume edge dissolves into the sea palette
    // (no ring around the channel where both sides are open water).
    let collar = 1.0 - smoothstep((s.coast - 0.008) / 0.045);
    if s.river < 0.94 && d_in < (1.35 + 0.65 * t4) * collar {
        return foam;
    }
    // Calm estuary bands (NO surf arcs): flow-aligned current streaks gently lift or
    // sink the band, and the outflow's sediment plume nudges the core shallower on
    // silent quantised depth steps instead of drawing rolling wave lines.
    let streak = 0.62 * value1(seeds.river_warp ^ 0x51, u * 0.024 - w * 0.050 + 3.0)
        + 0.38 * value1(seeds.river_warp ^ 0x52, u * 0.068 + w * 0.115 - 1.7);
    let plume = core * (1.0 - far * 0.72) * smoothstep((streak - 0.28) / 0.36);
    let mut d_eff = (depth + (dither - 0.5) * 0.075 - 0.085 * plume).clamp(0.0, 1.0);
    if streak > 0.63 && n < 0.80 {
        d_eff = (d_eff - 0.09 * (1.0 - far)).clamp(0.0, 1.0);
    } else if streak < 0.35 {
        d_eff = (d_eff + 0.09 * (1.0 - far)).clamp(0.0, 1.0);
    }
    let band: usize = if d_eff < 0.18 {
        0
    } else if d_eff < 0.40 {
        1
    } else if d_eff < 0.64 {
        2
    } else if d_eff < 0.88 {
        3
    } else {
        4
    };
    // Sparse plume riffles / flecks around the river mouth.
    if s.river < 0.85
        && far < 0.6
        && value1(seeds.river_warp ^ 0x5F, u * 0.105 + w * 0.26) > 0.68
        && dither > 0.36
        && band <= 2
    {
        return if dither > 0.74 { [244, 253, 255] } else { pal[0] };
    }
    let mut col = pal[band];
    // Clear shallows near the shore show the estuary bed.
    if depth < 0.26 && s.river < 0.9 {
        let kind = coast_bed_kind(biome, depth);
        let bed_seed = seeds.detail_cell ^ 0xBED5_0003;
        let b = water_beds::pixel(bed_seed, kind, xi as f32, yi as f32, depth.max(0.08));
        let mix = ((1.0 - depth / 0.26) * 0.22).clamp(0.0, 0.22);
        col = mix_rgb(col, [b[0], b[1], b[2]], mix);
    }
    // Plunge froth only at the foot of an actual sea-cliff waterfall (coherent puffs).
    if plunge && s.river < 0.9 && s.coast < 0.18 {
        let puff = 0.58 * t8 + 0.42 * value1(seeds.detail_cell ^ 0xF0A3, u * 0.22 + w * 0.19);
        if puff > 0.50 || (t4 > 0.64 && t8 > 0.38) {
            return if puff > 0.74 || t8 > 0.78 {
                MOUTH_FOAM
            } else {
                foam
            };
        }
    }
    col
}

/// Vertical whitewater waterfall pixel down a south-facing cliff wall where a river
/// cuts across the lip: brightest over the channel core, cyan/white ribbons falling
/// down the face, wet darker rock at the flanks, and a froth/mist apron at the base.
/// `river_norm` is the lip's normalized river distance (0 at the channel centre,
/// → 0.94 at the water's edge), so the fall width follows the local river width.
#[inline]
fn waterfall_pixel(
    seeds: &crate::field::Seeds,
    x: i32,
    v: i32,
    h: i32,
    river_norm: f32,
) -> Rgb {
    let edge = smoothstep((river_norm - 0.72) / 0.20); // wet rock flanks
    let core = 1.0 - smoothstep(river_norm / 0.42); // fast bright core
    // Rounded foaming crest pouring over the cliff lip.
    if v == 1 {
        return [246, 253, 255];
    }
    let xf = x as f32;
    let vf = v as f32;
    // Clean vertical cel-shaded flow ribbons: 2.7 px lanes that keep their own tone,
    // pulse gently down the fall, and carry a lit left bevel / shaded right edge.
    // (Parity checkers and 1 px hash flecks are deliberately absent.)
    let wob = 1.5 * value1(seeds.lip ^ 0x77, vf * 0.05 + 1.0) * (vf * 0.02).min(1.0);
    let lane_f = (xf + wob) / 2.7;
    let lane = lane_f.floor() as i32;
    let lf = lane_f - lane as f32;
    let lane_tone = hash01(seeds.strata ^ 0x0FF0, lane, 3);
    let pulse = value1(seeds.strata ^ 0x33, vf * 0.17 + lane as f32 * 0.71 + 2.0);
    let mut bright = lane_tone * 0.62 + (pulse * 0.5 + 0.5) * 0.38;
    if lf < 0.28 {
        bright += 0.07;
    } else if lf > 0.78 {
        bright -= 0.08;
    }
    if v <= 3 {
        // Clustered foam caps pouring over the lip (2–4 px bright clumps riding the
        // ribbon crests, broken by a slow pulse — never 1 px parity checker).
        let cap = value1(seeds.lip ^ 0x71, xf * 0.33 + vf * 0.21 + 1.5);
        return if river_norm > 0.82 {
            [150, 208, 230]
        } else if (cap > 0.18 && bright > 0.40) || core > 0.55 {
            [240, 251, 255]
        } else {
            [150, 218, 244]
        };
    }
    // Base splash / mist apron right above the plunge pool: clustered mist puffs
    // (value noise on 2–4 px scales) instead of per-pixel hash dust.
    if v >= h - 4 {
        let mist = 0.55 * (0.5 + 0.5 * value1(seeds.strata ^ 0xFA12, xf * 0.41 + vf * 0.73))
            + 0.45
                * (0.5
                    + 0.5
                        * value1(seeds.lip ^ 0xFA13, xf * 0.19 - vf * 0.27 + 2.0));
        if v >= h - 1 || mist > 0.42 {
            return if mist > 0.72 { [248, 254, 255] } else { [216, 240, 250] };
        }
        return [150, 212, 238];
    }
    if edge > 0.55 {
        // Wet dark rock flanking the cascade, streaked with running water.
        if river_norm > 0.88 {
            return if lf < 0.30 && bright > 0.42 {
                [76, 136, 168]
            } else {
                [38, 58, 78]
            };
        }
        return if bright > 0.46 {
            [112, 176, 212]
        } else {
            [52, 118, 164]
        };
    }
    // Falling whitewater ribbons: wide cel-shaded streaks with cyan shadow gaps.
    if core > 0.45 {
        // Channel core: dense white water with cyan shadows between the ribbons.
        if bright > 0.58 {
            [240, 251, 255]
        } else if bright > 0.38 {
            [168, 226, 246]
        } else {
            [92, 180, 226]
        }
    } else if bright > 0.66 {
        [232, 248, 255]
    } else if bright > 0.42 {
        [128, 206, 238]
    } else if river_norm < 0.55 {
        [74, 164, 214]
    } else {
        [50, 128, 190]
    }
}

/// Paint one pixel of a cliff wall: `v` is 1-based from the wall top row, `h` is the
/// total wall height in rows, `x` is the world column.
///
/// Layout top → bottom: bright overhanging lip cap (2–5 rows + drips), 1 px warm-umber
/// outline, chunky staggered stone blocks in six rock tones (seams, lit top-left /
/// shaded bottom-right bevels, light-catching top course, darker foot), an optional
/// dark cave-arch recess at the foot of tall walls, and a 1 px dark base outline (the
/// cast shadow is painted on the ground rows below).
/// Hanging-cap thickness of a wall column: varies organically along `x`, with rounded
/// scalloped drips; shared by the boulder and smooth cliff styles.
#[inline]
fn wall_lip_th(seeds: &crate::field::Seeds, def: &BiomeDef, x: i32, h: i32) -> i32 {
    let lv = value1(seeds.lip, x as f32 * 0.085 + 0.9) * 0.5 + 0.5;
    let lmin = def.lip_depth[0] as i32;
    let lmax = def.lip_depth[1] as i32;
    let mut lip_th = lmin + ((lv * (lmax - lmin + 1) as f32) as i32).min(lmax - lmin);
    let drip = value1(seeds.lip ^ 0x77, x as f32 * 0.27 + 2.0);
    if drip > 0.58 {
        lip_th += 1;
    }
    if value1(seeds.lip ^ 0xAA55, x as f32 * 0.13 - 4.0) > 0.78 {
        lip_th += 2;
    }
    lip_th.min((h - 5).max(2))
}

fn wall_pixel(seeds: &crate::field::Seeds, def: &BiomeDef, x: i32, v: i32, h: i32) -> Rgb {
    let cp = &def.cliff;
    if h < 3 {
        return cp.outline;
    }
    let lip_end = wall_lip_th(seeds, def, x, h);
    if v == 1 {
        return lighten(cp.lip_hi, 0.12);
    }
    if v <= lip_end {
        return match v {
            2 => cp.lip_hi,
            _ if v == lip_end => cp.lip_shadow,
            _ => cp.lip_mid,
        };
    }
    // 1 px warm-umber outline under the lip.
    if v == lip_end + 1 {
        return cp.outline;
    }
    // 1 px dark base outline.
    if v >= h {
        return cp.outline;
    }

    let face_top = lip_end + 2;
    let face_bot = h - 1;
    let fy = (v - face_top).max(0);
    let face_h = (face_bot - face_top + 1).max(1);

    // Wavy staggered courses of chunky, organic boulders (matches height-reference.png).
    let wave = 1.6 * value1(seeds.strata, x as f32 * 0.075 + 3.0)
        + 0.7 * value1(seeds.strata ^ 0x77, x as f32 * 0.19 - 5.0);
    let ch = 7.6f32;
    let q = fy as f32 + wave;
    let ci = (q / ch).floor() as i32;
    let cy = q - ci as f32 * ch;
    // Per-course varied block width (8.5..12.5 px) and proper hash01 row offset (fixes
    // the old hash2→u64 f32 precision overflow that collapsed boulders into stripes/holes).
    let bw = 10.5 + 5.5 * hash01(seeds.strata ^ 0x2468, ci, 3);
    let off = hash01(seeds.strata ^ 0x1234, ci, 7) * bw;
    let bxf = (x as f32 + off) / bw;
    let bi = bxf.floor() as i32;
    let cxf = (bxf - bi as f32) * bw;
    let hb = hash2(seeds.strata ^ 0xB4, ci, bi);
    // Slightly rounded boulder corners so stone faces look piled, not brick masonry.
    let corner_tl = cy < 1.8 && cxf < 1.8;
    let corner_tr = cy < 1.8 && cxf > bw - 1.8;
    let corner_bl = cy > ch - 1.8 && cxf < 1.8;
    let corner_br = cy > ch - 1.8 && cxf > bw - 1.8;
    // High-altitude snow ledges: snow caught on the horizontal course seams of
    // alpine cliffs (a broken white streak along the top of each boulder course).
    if def.biome == Biome::SnowyAlpine
        && ((cy < 0.9 && cxf >= 0.9 && cxf <= bw - 0.9) || corner_tl || corner_tr)
        && hash01(seeds.crack ^ 0x5A0, bi, ci) > 0.42
    {
        return cp.lip_hi;
    }
    if cy < 0.9 || cxf < 0.9 || corner_tl || corner_tr || corner_bl || corner_br {
        return cp.deep;
    }
    let mut ti: i32 = match (hb & 15) as i32 {
        0..=4 => 0,  // lit boulder
        5..=11 => 1, // mid stone
        _ => 2,      // cool shaded boulder
    };
    // Crisp top-left sun bevel + shaded bottom-right underside.
    if cy < 2.2 {
        ti -= 1;
    } else if cy > ch - 1.9 {
        ti += 1;
    }
    if cxf < 2.1 {
        ti -= 1;
    } else if cxf > bw - 1.9 {
        ti += 1;
    }
    // Occasional hairline crack inside wider boulders.
    if bw > 10.0 && ((hb >> 8) & 7) == 0 && (cxf - bw * 0.52).abs() < 0.55 && cy > 2.2 && cy < ch - 1.4 {
        return cp.deep;
    }
    // Large-scale shading: bright top ledge catching sun, grounded shaded foot.
    let rel = fy as f32 / face_h as f32;
    if fy == 0 && face_h >= 4 {
        ti -= 1;
    }
    if rel > 0.76 {
        ti += 1;
    }
    if rel > 0.91 {
        ti += 1;
    }
    // Coherent mineral grain as 2–4 px cel-shaded dabs / short streaks from smooth
    // value noise (the old 2×2 hash churn read as checkerboard grain, not rock):
    // shaded flecks deepen a course, lit flecks brighten it, and rare bright dabs
    // catch the accent glint.
    let g = 0.62 * value1(seeds.crack ^ 0x99, x as f32 * 0.20 + v as f32 * 0.13 + 1.0)
        + 0.38 * value1(seeds.crack ^ 0x9A, x as f32 * 0.52 - v as f32 * 0.31 - 2.0);
    if g < -0.62 {
        ti += 1;
    } else if g > 0.58 {
        ti -= 1;
    }
    if g > 0.80 {
        return lighten(cp.accent, 0.05);
    }
    match ti {
        ..=-2 => lighten(cp.hi, 0.14),
        -1 => lighten(cp.hi, 0.06),
        0 => cp.hi,
        1 => cp.mid,
        2 => mix_rgb(cp.mid, cp.shadow, 0.48),
        3 => cp.shadow,
        _ => darken(cp.shadow, 0.16),
    }
}

/// Paint one pixel of a **smooth-cliff** face (geology smooth style): a seamless
/// sculpted rock wall with NO boulder blocks — long warped strata ribbons in four
/// cel-shaded rock tones (`hi`/`mid`/`shadow`/`deep`), broad organic facets, a sunlit
/// shoulder under the lip, a deep shaded foot, hairline cracks, sparse mineral veins and
/// (alpine) snow caps / ledge snow. `x` is the world column, `row` the world screen row,
/// `v` the 1-based row from the wall top and `h` the wall height. Lip cap, lip outline
/// and base outline match the boulder wall so both styles share the same silhouette.
fn smooth_wall_pixel(
    seeds: &crate::field::Seeds,
    def: &BiomeDef,
    x: i32,
    row: i32,
    v: i32,
    h: i32,
) -> Rgb {
    let cp = &def.cliff;
    if h < 3 {
        return cp.outline;
    }
    let lip_end = wall_lip_th(seeds, def, x, h);
    if v == 1 {
        return lighten(cp.lip_hi, 0.12);
    }
    if v <= lip_end {
        return match v {
            2 => cp.lip_hi,
            _ if v == lip_end => cp.lip_shadow,
            _ => cp.lip_mid,
        };
    }
    if v == lip_end + 1 || v >= h {
        return cp.outline;
    }
    let face_top = lip_end + 2;
    let face_bot = h - 1;
    let fy = (v - face_top).max(0) as f32;
    let face_h = (face_bot - face_top + 1).max(1) as f32;
    let rel = fy / face_h; // 0 shoulder .. 1 foot
    let xf = x as f32;
    let rf = row as f32;
    let alpine = def.biome == Biome::SnowyAlpine;

    // Snow cap: an irregular white fringe hanging below the lip on alpine cliffs.
    if alpine {
        let cap = 2.0
            + 3.2 * value1(seeds.lip ^ 0x5A, xf * 0.07 + 2.0)
            + 2.0 * value1(seeds.lip ^ 0x5B, xf * 0.21 - 1.0);
        if fy < cap {
            return if fy + 0.5 < cap * 0.55 {
                lighten(cp.lip_hi, 0.08)
            } else {
                cp.lip_hi
            };
        }
    }

    // Long warped strata / flow bands: a wavy vertical coordinate anchored in the world
    // row (so ribbons line up across neighbouring columns), ~14 rows per ribbon.
    let wave = 3.6 * value1(seeds.strata, xf * 0.018 + 3.0)
        + 1.7 * value1(seeds.strata ^ 0x77, xf * 0.052 - 5.0)
        + 0.7 * value1(seeds.strata ^ 0x33, xf * 0.17 + 1.0);
    let band_h = 14.0f32;
    let u = (rf + wave) / band_h;
    let bi = u.floor() as i32;
    let lf = u - bi as f32; // 0..1 across a ribbon

    // Broad organic facets (~70–100 px blobs) + slow horizontal drift along the band.
    let facet = perlin2(seeds.crack, xf * 0.0125 + 2.0, rf * 0.0185 - 1.0);
    let drift = value1(seeds.crack ^ 0x55, xf * 0.0105 + u * 0.21 + 4.0) * 0.65
        + 0.35 * hash01(seeds.strata ^ 0x5E, bi, (x >> 5) + 17);

    // Cel-shaded rock level (low = lit, high = deep shade). Vertical light: sunlit
    // shoulder under the lip → deep shaded foot.
    let mut lvl = 1.32 + 2.1 * (0.5 - drift) - 1.7 * facet + 1.5 * (rel - 0.34);
    // Ribbon bevel: bright top edge, shaded underside of each band (1–2 rows).
    if lf < 0.14 {
        lvl -= 0.9;
    } else if lf > 0.86 {
        lvl += 0.85;
    }
    // Sunlit shoulder just under the lip.
    if fy < 2.0 + 1.2 * value1(seeds.lip ^ 0x3A, xf * 0.10 + 1.0) {
        lvl -= 1.0;
    }
    // Alpine ledge snow: snow caught on ribbon tops higher on the face.
    if alpine && lf < 0.15 && rel < 0.62 {
        let sn = value1(seeds.crack ^ 0x71, xf * 0.045 + u * 0.33 + 2.0);
        if sn > 0.55 {
            return cp.lip_hi;
        }
    }
    let mut tone = if lvl < 0.55 {
        0
    } else if lvl < 1.55 {
        1
    } else if lvl < 2.55 {
        2
    } else {
        3
    };
    // Hairline cracks: broken zero-crossings of a slow warped noise (curved fractures
    // that appear in segments rather than full drawn loops).
    let ck = perlin2(seeds.crack ^ 0x99, xf * 0.0084 + 4.0, rf * 0.0165 - 2.0);
    if ck.abs() < 0.008
        && tone < 3
        && value1(seeds.crack ^ 0x4D, xf * 0.019 + rf * 0.027 + 5.0) > 0.42
    {
        return if ck.abs() < 0.0035 { cp.outline } else { cp.deep };
    }
    // Mineral veins: sparse bright seams following a second warped noise.
    let vn = perlin2(seeds.crack ^ 0x2B, xf * 0.013 + 9.0, rf * 0.021 + 3.0);
    if vn.abs() < 0.011 && lf > 0.2 && lf < 0.82 && rel < 0.80 {
        return lighten(cp.hi, 0.10);
    }
    // Mineral glints / cool dabs as coherent 2–4 px clusters from smooth value noise
    // (a per-pixel hash here printed 1 px glint confetti on the sculpted face).
    let g = 0.60 * value1(seeds.crack ^ 0x3C, xf * 0.23 + rf * 0.17 + 1.4)
        + 0.40 * value1(seeds.crack ^ 0x3D, xf * 0.55 - rf * 0.31 - 2.2);
    if g > 0.78 {
        return lighten(cp.accent, 0.04);
    } else if g < -0.70 && tone < 3 {
        tone += 1;
    }
    match tone {
        0 => lighten(cp.hi, 0.06),
        1 => cp.mid,
        2 => cp.shadow,
        _ => cp.deep,
    }
}

/// One cliff run in a scanned column: the steps `i0 → i0+1 … i1 → i1+1` are all steep
/// (each drops more than [`CLIFF_STEP`] px). Index `i0` is the lip ground point and
/// `i1 + 1` the base ground point; the wall occupies screen rows
/// `top_row + 1 ..= base_row - 1` (height `base_row - top_row - 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallRun {
    pub i0: usize,
    pub i1: usize,
    pub top_row: i32,
    pub base_row: i32,
}

impl WallRun {
    /// Number of wall rows painted for this run.
    #[inline]
    pub fn wall_height(&self) -> i32 {
        self.base_row - self.top_row - 1
    }

    /// Total height dropped between the lip point and the base point (px).
    #[inline]
    pub fn drop_px(&self, zs: &[f32]) -> f32 {
        zs[self.i0] - zs[self.i1 + 1]
    }
}

/// Find the cliff wall runs of one scanned column from its heights `zs` and projected
/// screen rows `rows` (see [`paint_tile`]). A run is a maximal sequence of consecutive
/// steep steps; its wall fills every row skipped by the projection, so a 1-tier drop
/// yields a wall of about `TIER_PX + y-span − 1` rows (≈ 24 rows), a 2-tier drop ≈ 46
/// rows and a 3-tier drop ≈ 69 rows.
pub fn find_wall_runs(zs: &[f32], rows: &[i32], k_max: usize) -> Vec<WallRun> {
    let mut runs = Vec::new();
    let mut k = 1usize;
    while k < k_max {
        if zs[k] - zs[k + 1] > CLIFF_STEP {
            let i0 = k;
            let mut i1 = k;
            while i1 + 1 < k_max && zs[i1 + 1] - zs[i1 + 2] > CLIFF_STEP {
                i1 += 1;
            }
            let top_row = rows[i0];
            let base_row = rows[i1 + 1];
            if base_row >= top_row + 4 {
                runs.push(WallRun {
                    i0,
                    i1,
                    top_row,
                    base_row,
                });
            }
            k = i1 + 2;
        } else {
            k += 1;
        }
    }
    runs
}

/// Cast shadow depth (rows below the wall base) for a wall `h` rows tall.
#[inline]
fn cast_depth(h: i32) -> i32 {
    // Deep cast shadow below every wall: 2–3 rows under a 1-tier wall, up to 8 under
    // the tallest 4–5-tier massif walls.
    (1 + h / 22).clamp(2, 8)
}

impl SmoothTerrain {
    /// Bake screen-space tile `(tx, ty)`: RGBA pixels + belonging props.
    pub fn bake_tile(&self, tx: i32, ty: i32) -> BakedTile {
        let (nodes, climate, trails) = self.tile_grids(tx, ty);
        let pixels = self.paint_tile(tx, ty, &nodes, &climate, &trails);
        let props = self.scatter_props_in_tile(tx, ty, &nodes, &climate, &trails);
        BakedTile {
            tx,
            ty,
            pixels,
            props,
        }
    }

    /// Bake only the pixels of screen-space tile `(tx, ty)`.
    pub fn bake_pixels(&self, tx: i32, ty: i32) -> Vec<u8> {
        let (nodes, climate, trails) = self.tile_grids(tx, ty);
        self.paint_tile(tx, ty, &nodes, &climate, &trails)
    }

    /// Paint one 256×256 tile using prebuilt lattice/climate/trail grids.
    pub fn paint_tile(
        &self,
        tx: i32,
        ty: i32,
        nodes: &NodeGrid,
        climate: &ClimateGrid,
        trails: &TrailIndex,
    ) -> Vec<u8> {
        self.paint_tile_impl(tx, ty, nodes, climate, trails).0
    }

    /// Diagnostics: paint tile `(tx, ty)` and also return the final wall-pixel mask
    /// (`0` = not a cliff-wall pixel, otherwise `biome_index + 1`, with `200 +`
    /// marking waterfall pixels). Used by the contract tests to check that walls fill
    /// their full tier drop and are not overwritten by ground.
    pub fn paint_tile_with_mask(&self, tx: i32, ty: i32) -> (Vec<u8>, Vec<u8>) {
        let (nodes, climate, trails) = self.tile_grids(tx, ty);
        let (pixels, mask, _smooth, _relief) =
            self.paint_tile_impl(tx, ty, &nodes, &climate, &trails);
        (pixels, mask)
    }

    /// Diagnostics: paint tile `(tx, ty)` and return `(pixels, wall_mask, smooth_mask)`.
    /// `smooth_mask` is `1` for wall pixels painted in the smooth-cliff geology style
    /// (continuous sculpted rock face) and `0` otherwise; used by the contract tests to
    /// verify smooth-cliff fill, boulder/smooth variety and geology style blending.
    pub fn paint_tile_with_style_mask(&self, tx: i32, ty: i32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let (nodes, climate, trails) = self.tile_grids(tx, ty);
        let (pixels, mask, smooth, _relief) =
            self.paint_tile_impl(tx, ty, &nodes, &climate, &trails);
        (pixels, mask, smooth)
    }

    /// Bake one screen-space tile's pixels AND its world-relief data (`R` = absolute surface
    /// elevation px, `G` = gloss/wetness, `B` = surface kind 0 ground / 2 rock-cliff, `A` =
    /// elevated flag) in the SAME height scan, for the game's real-time 3D light/shadow overlay.
    pub fn bake_tile_relief(&self, tx: i32, ty: i32) -> (BakedTile, Vec<u8>) {
        let (nodes, climate, trails) = self.tile_grids(tx, ty);
        let (pixels, _wall, _smooth, relief) =
            self.paint_tile_impl(tx, ty, &nodes, &climate, &trails);
        let props = self.scatter_props_in_tile(tx, ty, &nodes, &climate, &trails);
        (
            BakedTile {
                tx,
                ty,
                pixels,
                props,
            },
            relief,
        )
    }

    /// Diagnostics: procedural-noise dither threshold (`0..=1`) at world pixel `(x, y)`
    /// for this terrain's seed — the same field the painter uses for biome weights,
    /// cliff skins, shore blends and outlines (exposed for noise-quality tests).
    #[inline]
    pub fn noise_dither_at(&self, x: i32, y: i32) -> f32 {
        dither_u(x, y, &self.seeds)
    }

    /// Diagnostics: cliff wall runs of tile `(tx, ty)` as `(column, WallRun)` pairs
    /// (screen rows; the same scan the painter uses).
    pub fn tile_wall_runs(&self, tx: i32, ty: i32) -> Vec<(i32, WallRun)> {
        let x0 = tx * TILE_PX;
        let y0 = ty * TILE_PX;
        let z_lo = y0 - 1;
        let k_max = TILE_PX as usize + MAX_Z as usize + 1;
        let n = k_max + 2;
        let (nodes, _climate, _trails) = self.tile_grids(tx, ty);
        let mut zs = vec![0.0f32; n];
        let mut rows = vec![0i32; n];
        let mut out = Vec::new();
        for c in 0..TILE_PX {
            let x = (x0 + c) as f32;
            for k in 0..n {
                let y = (z_lo + k as i32) as f32;
                let z = nodes.height_at(x, y);
                zs[k] = z;
                rows[k] = (y - z).round() as i32;
            }
            for run in find_wall_runs(&zs, &rows, k_max) {
                out.push((c, run));
            }
        }
        out
    }

    fn paint_tile_impl(
        &self,
        tx: i32,
        ty: i32,
        nodes: &NodeGrid,
        climate: &ClimateGrid,
        trails: &TrailIndex,
    ) -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
        let x0 = tx * TILE_PX;
        let y0 = ty * TILE_PX;
        let z_lo = y0 - 1;
        let mut out = vec![0u8; (TILE_PX * TILE_PX * 4) as usize];
        let mut wall_mask = vec![0u8; (TILE_PX * TILE_PX) as usize];
        // 1 where the wall pixel was painted in the smooth-cliff style (cave arches are
        // only carved into boulder walls; diagnostics).
        let mut smooth_mask = vec![0u8; (TILE_PX * TILE_PX) as usize];
        // World-relief data for the game's real-time 3D lighting/shadow overlay:
        // R = absolute surface elevation in px (terrain z; cliff-wall pixels store a ramp
        // from the lip elevation down to the base), G = gloss/wetness (0 for now), B =
        // surface kind (0 ground, 2 rock/cliff wall), A = elevated flag (1 on cliff-rock
        // pixels: form shading + sun catch).
        let mut relief = vec![0u8; (TILE_PX * TILE_PX * 4) as usize];

        // Scan indices: k = 0..N-1 ↔ world y = z_lo + k. Painted k = 1..=K_MAX.
        const TILE: usize = TILE_PX as usize;
        const K_MAX: usize = TILE + MAX_Z as usize + 1; // 513
        const N: usize = K_MAX + 2; // 515
        let tile_row0 = y0;
        let tile_row1 = y0 + TILE_PX - 1;

        let mut samples = vec![Sample::default(); N];
        let mut zs = vec![0.0f32; N];
        let mut rows = vec![0i32; N];
        let mut steep = [false; N];
        let mut rise = [false; N];
        let mut role = [0u8; N];
        let mut run_top = [0i32; N];
        let mut run_h = [0i32; N];
        let mut run_top_idx = [0u16; N];
        // Base sample index of each wall run (for the per-row wall elevation ramp).
        let mut run_base_idx = [0u16; N];
        let dmap = DetailMap::build(&self.seeds, x0, y0);
        let nf = NoiseField::build(&self.seeds, x0, y0);

        for c in 0..TILE {
            let x = (x0 + c as i32) as f32;
            let xi = x as i32;

            // 1. Column heights and projected screen rows.
            for k in 0..N {
                let y = (z_lo + k as i32) as f32;
                let s = nodes.sample_xy(x, y);
                let z = height_of(&s);
                samples[k] = s;
                zs[k] = z;
                rows[k] = (y - z).round() as i32;
            }

            // 2. Steep descents (south-facing cliff walls) and steep rises (north rims).
            steep.fill(false);
            rise.fill(false);
            role.fill(0);
            for k in 1..K_MAX {
                steep[k] = zs[k] - zs[k + 1] > CLIFF_STEP;
            }
            for k in 1..=K_MAX {
                rise[k] = k >= 2 && zs[k] - zs[k - 1] > CLIFF_STEP && zs[k] - zs[k - 2] > 5.2;
            }
            for run in find_wall_runs(&zs, &rows, K_MAX) {
                // Ramp-corridor banks: inside a slope cut the tier transition is
                // deliberately wider than the cliff threshold, so a run there is only
                // a partial-height sliver (the old sawtooth "picket" walls). Drop runs
                // whose transition is bank-wide; the ground pass paints those rows as
                // slope (steep samples render as cel-shaded rock bank, gentle ones as
                // grassy shoulder).
                if (run.i0..=run.i1 + 1).any(|kk| {
                    crate::field::ramp_mask_of(&samples[kk]) > 0.004
                        && crate::field::tier_width(&samples[kk]) > 14.0
                }) {
                    for kk in run.i0..=run.i1 + 1 {
                        steep[kk] = false;
                        rise[kk] = false;
                    }
                    continue;
                }
                let top_row = run.top_row;
                let h = run.wall_height();
                for kk in (run.i0 + 1)..=run.i1 {
                    role[kk] = 1;
                    run_top[kk] = top_row;
                    run_h[kk] = h;
                    run_top_idx[kk] = run.i0 as u16;
                    run_base_idx[kk] = (run.i1 + 1) as u16;
                }
                role[run.i1 + 1] = 2;
                run_top[run.i1 + 1] = top_row;
                run_h[run.i1 + 1] = h;
                run_top_idx[run.i1 + 1] = run.i0 as u16;
                run_base_idx[run.i1 + 1] = (run.i1 + 1) as u16;
            }

            // 3. Painter's scan: north → south.
            let mut prev_row = rows[0];
            let mut shadow_lo = i32::MIN;
            let mut shadow_hi = i32::MIN;
            // Row through which the active shadow belongs to an actual waterfall
            // wall's plunge apron (i32::MIN = ordinary cliff shadow, never froth).
            let mut plunge_hi = i32::MIN;

            for k in 1..=K_MAX {
                let row = rows[k];
                let y = (z_lo + k as i32) as f32;
                let role_k = role[k];
                if role_k != 0 {
                    let top = run_top[k];
                    let h = run_h[k];
                    let top_idx = run_top_idx[k] as usize;
                    let y_lip = (z_lo + top_idx as i32) as f32;
                    let s_lip = &samples[top_idx];
                    let (tt, mm) = climate.at(x, y_lip);
                    let (wt, wm, we) = biome_warp(&self.seeds, x, y_lip, tt, mm, s_lip.elev);
                    // The steep-rock gate uses the same 0.35 reference as the hard biome
                    // classification (`biome_weights`), so painted blends stay aligned with
                    // prop tables; the hydrology water table drives azonal marsh paint.
                    let wlip = biome_weights_coupled(wt, wm, we, 0.35, s_lip.water_table);
                    // A river lip over any cliff wall (including sea cliffs at the coast)
                    // becomes a waterfall pouring down the face into the sea / pool below.
                    let is_wf = s_lip.river < 0.95 && s_lip.half_w > 0.0;
                    // Geology style is picked once per wall run at the lip sample (never
                    // flips mid-run). The lip selector gets a noise-dither jitter so the
                    // boulder/smooth boundary along a cliff is ragged; inside the narrow
                    // transition band blocks dissolve into smooth rock in noise clusters.
                    let lip_style = s_lip.smooth;
                    let smooth_sel = if is_wf {
                        0.0
                    } else if lip_style <= 0.06 {
                        0.0 // pure boulder interior: no dither noise at all
                    } else if lip_style >= 0.94 {
                        1.0 // pure smooth-cliff interior: solid sculpted face, zero pinholes
                    } else {
                        (lip_style + (nf.dither(xi, top, &self.seeds) - 0.5) * 0.22).clamp(0.0, 1.0)
                    };
                    let wall_end = if role_k == 1 { row } else { row - 1 };
                    let r0 = (prev_row + 1).max(tile_row0);
                    let r1 = wall_end.min(tile_row1);
                    let mut r = r0;
                    while r <= r1 {
                        // Biome border blending for the wall face: same scalloped fringe
                        // as the ground, mixing the rock palette roles (hi/mid/shadow/
                        // deep/outline/accent + lip) instead of hard-switching palettes
                        // row by row. Identity and lip shape stay the dominant biome's.
                        let (wall_biome, wall_other, _wfrac, wmix) =
                            biome_fringe(&self.seeds, &wlip, xi, r);
                        let wown = biome_def(wall_biome);
                        let wblend = if wmix > 0.0 && wall_other != wall_biome {
                            Some(blend_biome_def(wown, biome_def(wall_other), wmix))
                        } else {
                            None
                        };
                        let def = wblend.as_ref().unwrap_or(wown);
                        let smooth_px = !is_wf
                            && (smooth_sel >= 1.0
                                || (smooth_sel > 0.0 && nf.tex(xi, r).0 < smooth_sel));
                        let px = if is_wf {
                            waterfall_pixel(&self.seeds, xi, r - top, h, s_lip.river)
                        } else if smooth_px {
                            smooth_wall_pixel(&self.seeds, def, xi, r, r - top, h)
                        } else {
                            wall_pixel(&self.seeds, def, xi, r - top, h)
                        };
                        let ridx = (r - tile_row0) as usize;
                        let off = (ridx * TILE + c) * 4;
                        out[off] = px[0];
                        out[off + 1] = px[1];
                        out[off + 2] = px[2];
                        out[off + 3] = 255;
                        // Cliff walls store a per-row elevation ramp from the lip down to
                        // the base sample (a sloped/leaning rock face in this 3/4 projection,
                        // so both the heightfield shadow march and the form-shading normal
                        // see a real rock face instead of a flat lip-height slab).
                        let base_z = zs[run_base_idx[k] as usize];
                        let lip_z = zs[top_idx];
                        let span = (h + 1).max(1) as f32;
                        let t = ((r - top) as f32 / span).clamp(0.0, 1.0);
                        let wall_z = lip_z + (base_z - lip_z) * t;
                        relief[off] = wall_z.round().clamp(0.0, 255.0) as u8;
                        relief[off + 2] = if is_wf { 0 } else { 2 };
                        relief[off + 3] = if is_wf { 0 } else { 1 };
                        smooth_mask[ridx * TILE + c] = smooth_px as u8;
                        // Waterfall pixels are marked `200 +` so the silhouette pass leaves
                        // them un-outlined (they blend cleanly into water) while the
                        // diagnostics still count them as wall rows.
                        wall_mask[ridx * TILE + c] = if is_wf {
                            200 + def.biome.index() as u8
                        } else {
                            def.biome.index() as u8 + 1
                        };
                        r += 1;
                    }
                    if role_k == 2 {
                        // Base ground row (foamy plunge pool beneath waterfalls, contact shadow on dry walls).
                        if (tile_row0..=tile_row1).contains(&row) {
                            let px = if is_wf {
                                [238, 250, 255]
                            } else {
                                self.ground_pixel(
                                    nodes,
                                    climate,
                                    trails,
                                    &dmap,
                                    &nf,
                                    x,
                                    y,
                                    &samples[k],
                                    GroundFlags {
                                        lip: false,
                                        rim: rise[k],
                                        shadow: 3,
                                        waterfall_foot: false,
                                    },
                                )
                            };
                            put(&mut out, c, (row - tile_row0) as usize, px);
                            let idx = (row - tile_row0) as usize * TILE + c;
                            wall_mask[idx] = 0;
                            smooth_mask[idx] = 0;
                            let rr = (row - tile_row0) as usize;
                            relief[(rr * TILE + c) * 4] =
                                zs[k].round().clamp(0.0, 255.0) as u8;
                        }
                        shadow_lo = row;
                        shadow_hi = row + cast_depth(h);
                        plunge_hi = if is_wf { shadow_hi } else { i32::MIN };
                    }
                    prev_row = row;
                    continue;
                }

                let s = &samples[k];
                let sh = |r: i32| -> u8 {
                    if r >= shadow_lo && r <= shadow_hi {
                        if r == shadow_lo {
                            3
                        } else if r <= shadow_lo + 2 {
                            2
                        } else {
                            1
                        }
                    } else {
                        0
                    }
                };

                // Stretched ground over skipped rows on gentle slopes / ramps.
                if row > prev_row + 1 {
                    let r0 = (prev_row + 1).max(tile_row0);
                    let r1 = (row - 1).min(tile_row1);
                    let mut r = r0;
                    while r <= r1 {
                        let px = self.ground_pixel(
                            nodes,
                            climate,
                            trails,
                            &dmap,
                            &nf,
                            x,
                            y,
                            s,
                            GroundFlags {
                                lip: false,
                                rim: false,
                                shadow: sh(r),
                                waterfall_foot: r <= plunge_hi && r >= shadow_lo,
                            },
                        );
                        put(&mut out, c, (r - tile_row0) as usize, px);
                        let idx = (r - tile_row0) as usize * TILE + c;
                        wall_mask[idx] = 0;
                        smooth_mask[idx] = 0;
                        let rr = (r - tile_row0) as usize;
                        relief[(rr * TILE + c) * 4] =
                            zs[k].round().clamp(0.0, 255.0) as u8;
                        r += 1;
                    }
                }
                // Ground at the projected row (overwrites farther rows).
                if (tile_row0..=tile_row1).contains(&row) {
                    let px = self.ground_pixel(
                        nodes,
                        climate,
                        trails,
                        &dmap,
                        &nf,
                        x,
                        y,
                        s,
                        GroundFlags {
                            lip: steep[k],
                            rim: rise[k],
                            shadow: sh(row),
                            waterfall_foot: row <= plunge_hi && row >= shadow_lo,
                        },
                    );
                    put(&mut out, c, (row - tile_row0) as usize, px);
                    let idx = (row - tile_row0) as usize * TILE + c;
                    wall_mask[idx] = 0;
                    smooth_mask[idx] = 0;
                    let rr = (row - tile_row0) as usize;
                    relief[(rr * TILE + c) * 4] = zs[k].round().clamp(0.0, 255.0) as u8;
                    // A north-facing cliff top gets a dark outline row just above its
                    // bright rim (skipped over rivers/sea so water stays hairline-free).
                    let outline_row = row - 1;
                    if rise[k]
                        && s.river >= 0.96
                        && s.coast <= 0.0
                        && (tile_row0..=tile_row1).contains(&outline_row)
                    {
                        let (tt, mm) = climate.at(x, y);
                        let (wt, wm, we) = biome_warp(&self.seeds, x, outline_row as f32, tt, mm, s.elev);
                        let w = biome_weights_coupled(wt, wm, we, 0.35, s.water_table);
                        let (ol_biome, ol_other, _ol_frac, ol_mix) =
                            biome_fringe(&self.seeds, &w, xi, outline_row);
                        let ol_own = biome_def(ol_biome);
                        let ol_blend = if ol_mix > 0.0 && ol_other != ol_biome {
                            Some(blend_biome_def(ol_own, biome_def(ol_other), ol_mix))
                        } else {
                            None
                        };
                        let def = ol_blend.as_ref().unwrap_or(ol_own);
                        put(&mut out, c, (outline_row - tile_row0) as usize, def.cliff.outline);
                        let idx = (outline_row - tile_row0) as usize * TILE + c;
                        wall_mask[idx] = 0;
                        smooth_mask[idx] = 0;
                        let rr = (outline_row - tile_row0) as usize;
                        relief[(rr * TILE + c) * 4] = zs[k].round().clamp(0.0, 255.0) as u8;
                    }
                }
                prev_row = row;
            }
        }

        // Neighbour columns just outside this tile: the silhouette outline needs to
        // know whether the wall continues into the adjacent tile, otherwise a cliff
        // crossing a vertical tile seam would get a spurious 1 px outline column at
        // every tile edge. Their wall rows are recomputed from the same world height
        // field (each world column is owned by exactly one tile; this only reads).
        let neighbour_wall_rows = |xq: i32, flags: &mut [bool; TILE]| {
            let mut wz = [0.0f32; N];
            let mut wr = [0i32; N];
            let xf = xq as f32;
            for k in 0..N {
                let y = (z_lo + k as i32) as f32;
                let z = height_of(&nodes.sample_xy(xf, y));
                wz[k] = z;
                wr[k] = (y - z).round() as i32;
            }
            for run in find_wall_runs(&wz, &wr, K_MAX) {
                let r0 = (run.top_row + 1).max(tile_row0);
                let r1 = (run.base_row - 1).min(tile_row1);
                let mut r = r0;
                while r <= r1 {
                    flags[(r - tile_row0) as usize] = true;
                    r += 1;
                }
            }
        };
        let mut left_col = [false; TILE];
        let mut right_col = [false; TILE];
        neighbour_wall_rows(x0 - 1, &mut left_col);
        neighbour_wall_rows(x0 + TILE_PX as i32, &mut right_col);

        // 4. Silhouette outline + safe cave arches:
        //    First track wall base rows & heights so cave arches only carve inside wide,
        //    uninterrupted tall walls (never sticking out a thin diagonal edge).
        let mut wall_h_at = vec![0i32; TILE * TILE];
        for c in 0..TILE {
            let mut r = 0usize;
            while r < TILE {
                if wall_mask[r * TILE + c] == 0 {
                    r += 1;
                    continue;
                }
                let start = r;
                while r < TILE && wall_mask[r * TILE + c] != 0 {
                    r += 1;
                }
                let span = (r - start) as i32;
                for rr in start..r {
                    wall_h_at[rr * TILE + c] = span;
                }
            }
        }
        // Carve cave arches on continuous tall walls (checked in world x cells of 96 px).
        let cc0 = x0.div_euclid(96);
        let cc1 = (x0 + TILE_PX - 1).div_euclid(96);
        for cc in cc0..=cc1 {
            let xc = cc * 96 + 24 + (hash01(self.seeds.cave, cc, 12) * 48.0) as i32;
            let lc = xc - x0;
            let r_arch = 7.5 + 3.5 * hash01(self.seeds.cave, cc, 13);
            let arch_h = 14.0 + 4.0 * hash01(self.seeds.cave, cc, 14);
            let pad = (r_arch.ceil() as i32) + 4;
            if lc - pad < 0 || lc + pad >= TILE as i32 {
                continue;
            }
            // Find the lowest wall base row in the centre column and confirm the wall
            // stays tall across the whole arch footprint.
            let mut base_r: Option<usize> = None;
            let mut m_centre = 0u8;
            for r in (0..TILE).rev() {
                let m = wall_mask[r * TILE + lc as usize];
                if m != 0 && wall_h_at[r * TILE + lc as usize] >= 36 {
                    base_r = Some(r);
                    m_centre = m;
                    break;
                }
            }
            let Some(br) = base_r else { continue };
            if m_centre == 0 || m_centre > 9 {
                continue;
            }
            if smooth_mask[br * TILE + lc as usize] != 0 {
                continue; // no cave recesses carved into smooth sculpted faces
            }
            let def = biome_def(Biome::from_index((m_centre - 1) as usize));
            if hash01(self.seeds.cave, cc, 11) >= def.cave_chance {
                continue;
            }
            let floor_r = br as i32 - 1;
            let top_r = floor_r - arch_h.ceil() as i32;
            if top_r < 2 {
                continue;
            }
            let mut wide_ok = true;
            for dx in -pad..=pad {
                let ccx = (lc + dx) as usize;
                let h_here = wall_h_at[br.saturating_sub(2) * TILE + ccx];
                if h_here < 28
                    || wall_mask[top_r as usize * TILE + ccx] == 0
                    || smooth_mask[top_r as usize * TILE + ccx] != 0
                {
                    wide_ok = false;
                    break;
                }
            }
            if !wide_ok {
                continue;
            }
            let cp = &def.cliff;
            for dy in 0..=arch_h.ceil() as i32 {
                let rr = floor_r - dy;
                if rr < 0 || rr >= TILE as i32 {
                    continue;
                }
                let u = dy as f32 / arch_h;
                let halfw = r_arch * (1.0 - u * u).max(0.0).sqrt();
                for dx in -(halfw.ceil() as i32)..=(halfw.ceil() as i32) {
                    let ccx = lc + dx;
                    if ccx < 0 || ccx >= TILE as i32 {
                        continue;
                    }
                    let dist = (dx as f32).abs();
                    if dist >= halfw {
                        continue;
                    }
                    let rim = halfw - dist;
                    let col = if rim < 1.35 || dy == 0 {
                        cp.outline
                    } else if u > 0.65 || rim < 2.4 {
                        darken(cp.deep, 0.68)
                    } else {
                        darken(cp.deep, 0.50)
                    };
                    put(&mut out, ccx as usize, rr as usize, col);
                    // Cave mouth is open ground (not a shaded rock face) for the relief pass.
                    let roff = (rr as usize * TILE + ccx as usize) * 4;
                    relief[roff + 2] = 0;
                    relief[roff + 3] = 0;
                }
            }
        }
        // Silhouette outline: wall pixels on a real left/right boundary (`left != right`)
        // get a 1 px warm-umber outline. Isolated 1 px vertical slivers (`!left && !right`)
        // stay toned stone instead of turning into solid black needles.
        for r in 0..TILE {
            for c in 0..TILE {
                let idx = r * TILE + c;
                let m = wall_mask[idx];
                if m == 0 {
                    continue;
                }
                if m >= 200 {
                    continue; // waterfall pixel: never outlined
                }
                let left = if c > 0 {
                    wall_mask[idx - 1] != 0
                } else {
                    left_col[r]
                };
                let right = if c + 1 < TILE {
                    wall_mask[idx + 1] != 0
                } else {
                    right_col[r]
                };
                if left != right {
                    let def = biome_def(Biome::from_index((m - 1) as usize));
                    let off = idx * 4;
                    out[off] = def.cliff.outline[0];
                    out[off + 1] = def.cliff.outline[1];
                    out[off + 2] = def.cliff.outline[2];
                }
            }
        }
        (out, wall_mask, smooth_mask, relief)
    }

    /// Colour of one ground pixel (world `x, y`; the projected row is already handled).
    #[allow(clippy::too_many_arguments)]
    fn ground_pixel(
        &self,
        nodes: &NodeGrid,
        climate: &ClimateGrid,
        trails: &TrailIndex,
        dmap: &DetailMap,
        nf: &NoiseField,
        x: f32,
        y: f32,
        s: &Sample,
        flags: GroundFlags,
    ) -> Rgb {
        let seeds = &self.seeds;
        let xi = x as i32;
        let yi = y as i32;
        let (temp, moist) = climate.at(x, y);
        let (wtemp, wmoist, welev) = biome_warp(seeds, x, y, temp, moist, s.elev);
        let weights = biome_weights_coupled(wtemp, wmoist, welev, 0.35, s.water_table);
        let du = nf.dither(xi, yi, seeds);
        // Organic biome blend: the two strongest biomes are split by the coherent
        // terraced "clump" field (scalloped ~20–60 px lobes), then their palettes are
        // mixed on three nested quantised fringe steps (17% → 33% → 50%) along each
        // lobe's rim — ground, cliff lip/stone tones, trail ramp and detail accents all
        // blend while the dominant identity and detail-stamp style stay in charge.
        let (biome, other_biome, frac_lo, mix) = biome_fringe(seeds, &weights, xi, yi);
        let own_def = biome_def(biome);
        let blend_def = if mix > 0.0 && other_biome != biome {
            Some(blend_biome_def(own_def, biome_def(other_biome), mix))
        } else {
            None
        };
        let def = blend_def.as_ref().unwrap_or(own_def);

        // --- 1. Coastal sea / lakes (backed by luminous 5-band water + Voronoi caustics; NO swell arcs!) ---
        if s.coast > 0.0 {
            let depth = (s.coast * 4.2).clamp(0.0, 1.0);
            let is_swamp = biome == Biome::GloamfenMarsh;
            // River mouth / estuary: where the extended river channel overlaps open sea
            // the water blends into the bay on calm depth bands (sediment plume, no surf
            // arcs), and big mouths grow a sandbar island mid-channel.
            if s.half_w > 0.0 && s.river < 1.05 {
                if let Some(bar) = mouth_bar_pixel(seeds, biome, xi, yi, s, nf) {
                    return bar;
                }
                return mouth_sea_pixel(seeds, biome, xi, yi, s, du, nf, flags.waterfall_foot);
            }
            let kind = coast_bed_kind(biome, depth);
            // Coastal sea/lake water never grows inland river lily pads (even in marsh).
            return river_or_sea_pixel(seeds, xi, yi, depth, kind, false, is_swamp, du);
        }

        // --- 2. Winding rivers: flowing water + layered gravel/soil banks (checked BEFORE beach sand so estuaries carve cleanly to the sea!) ---
        if s.river < 0.94 && s.half_w > 0.0 {
            // Plunge froth only under an actual waterfall wall's apron — ordinary cliff
            // cast shadows over a river must leave the water calm.
            let plunge = flags.waterfall_foot;
            let coastal = smoothstep((s.coast + 0.10) / 0.10);
            return river_water_pixel(seeds, biome, xi, yi, s, du, nf, plunge, coastal);
        }
        if s.river < 1.36 || s.rdist < 40.0 {
            if let Some(col) = river_bank_pixel(seeds, def, biome, s, xi, yi, nf) {
                return if flags.shadow > 0 {
                    darken(col, [0.0, 0.10, 0.18, 0.26][flags.shadow.min(3) as usize])
                } else {
                    col
                };
            }
        }
        if s.river < 1.02 && s.half_w <= 0.0 {
            return [62, 40, 26]; // warm-umber earthen lip when no width is resolved
        }

        // --- 3. Clean Pixel Crawler golden beaches (zero busy gravel speckle, zero swell arcs!) ---
        if s.coast <= 0.0 && s.coast > -0.078 {
            // Beach material blends smoothly between the two biomes across a transition
            // (golden sand → pale snow shore in 2–3 quantised steps, never lobes of
            // patchwork sand).
            let mut bpal = beach_palette(biome);
            // Use the same smooth 12-step palette mix as the inland border so the sand
            // hands over gradually between biomes instead of jumping palette steps.
            let bmix = mix;
            if bmix > 0.0 && other_biome != biome {
                let op = beach_palette(other_biome);
                for k in 0..4 {
                    bpal[k] = mix_rgb(bpal[k], op[k], bmix);
                }
            }
            let (sand_hi, sand_mid, sand_wet, shore_line) = (bpal[0], bpal[1], bpal[2], bpal[3]);
            if s.coast > -0.0024 && matches!(biome, Biome::SnowyAlpine | Biome::BorealTaiga | Biome::GloamfenMarsh) {
                return shore_line;
            }
            // Shore-parallel sand bands: wet lip, dry body, brighter dune field inland.
            // A slow along-shore wobble meanders those edges; no cluster/pat blob mixing.
            let shore_wobble = value1(seeds.pat2 ^ 0x0BE2, x * 0.011 + y * 0.008 + 2.6) - 0.5;
            let sand_col = if s.coast > -0.014 {
                sand_wet
            } else if s.coast > -0.038 + 0.010 * shore_wobble {
                sand_mid
            } else {
                sand_hi
            };
            // Procedural beach texture on the dry sand: wind-ripple dashes (4 px noise
            // gated, warped by the drift field) plus coherent 2–4 px pebble/shell dabs
            // (never scattered 1 px hash flecks).
            let sand_tex = |col: Rgb| -> Rgb {
                if s.coast > -0.014 {
                    return col;
                }
                let (a, b, c) = nf.tex(xi, yi);
                let ripple = (xi as f32 * 0.52 + yi as f32 * 0.24 + a * 7.5).sin() * 0.5 + 0.5;
                if c > 0.86 && b > 0.58 {
                    return darken(col, 0.30);
                }
                if c < 0.14 && b < 0.44 {
                    return lighten(col, 0.18);
                }
                if ripple > 0.74 && b > 0.44 && c > 0.40 {
                    return lighten(col, 0.12);
                }
                if ripple < 0.26 && b > 0.46 && c > 0.40 {
                    return darken(col, 0.09);
                }
                col
            };
            if s.coast < -0.056 {
                // Scalloped dune edge: a coherent low-frequency noise contour instead
                // of a per-pixel dithered dissolve into the grass.
                let fade = ((s.coast + 0.078) / 0.022).clamp(0.0, 1.0);
                if fade >= 1.0 {
                    return sand_tex(sand_col);
                }
                let scallop = 0.60
                    * (0.5
                        + 0.5
                            * value1(
                                seeds.pat1 ^ 0x0BE1,
                                xi as f32 * 0.085 + yi as f32 * 0.060 + 1.7,
                            ))
                    + 0.40 * nf.tex(xi, yi).0;
                if fade + (scallop - 0.5) * 0.85 > 0.5 {
                    return sand_tex(sand_col);
                }
            } else {
                return sand_tex(sand_col);
            }
        }

        // --- 3. Shallow swamp / bog / desert-oasis pools (use un-dithered biome so trails/seams never leak into pools) ---
        let pool_biome = Biome::from_climate(temp, moist, s.elev);
        let pool_th = match pool_biome {
            Biome::GloamfenMarsh => 0.20,
            Biome::SunbakedDesert => 0.44,
            Biome::Rainforest => 0.34,
            Biome::EmeraldMeadow => 0.46,
            _ => 99.0,
        };
        if s.pool > pool_th - 0.08 && !flags.lip && !flags.rim {
            if is_pool_water(pool_biome, s) {
                let depth = ((s.pool - pool_th) * 2.2).clamp(0.06, 0.72);
                let swamp = pool_biome == Biome::GloamfenMarsh;
                let kind = pool_bed_kind(pool_biome);
                return river_or_sea_pixel(seeds, xi, yi, depth, kind, true, swamp, du);
            }
            if s.pool > pool_th - 0.025 {
                return match pool_biome {
                    Biome::SunbakedDesert => [102, 162, 74], // lush green oasis rim
                    _ => [58, 42, 30], // muddy bank outline
                };
            }
            if pool_biome == Biome::SunbakedDesert {
                // Bright lush oasis ring around desert pools!
                return if s.pat > 0.2 {
                    [136, 198, 92]
                } else {
                    [98, 164, 78]
                };
            }
            if pool_biome == Biome::GloamfenMarsh {
                return [76, 62, 44]; // damp peat edge
            }
        }

        // Crisp bright rims at cliff lips / north-facing ledges.
        if flags.lip {
            return lighten(def.cliff.lip_hi, 0.06);
        }
        if flags.rim {
            return lighten(def.cliff.lip_hi, 0.10);
        }

        // Worn trail path (kept off snowy high peaks, beaches, and rivers; in
        // soft-slope regions a trail climbs the whole walkable hill). `s.trail` is
        // exact up to TRAIL_MAX_D (68 px) while the worn path is only ~9 px wide.
        // Keep trails across mid-tier benches up to the snowline (old `d[2] <= 0` left blunt stubs).
        if s.trail < 12.0 && (s.elev < 0.52 || s.soft > 0.55) {
            let td = trails.dist(x, y);
            if let Some(col) = path_pixel(def, seeds, nf, xi, yi, td, flags.shadow) {
                return col;
            }
        }

        // E/W-facing cliff edges (contours running north–south): thicker rocky side-rim
        // (bright high-side turf rim, stone bevel, 1 px warm-umber outline, cast shadow)
        // so curved plateaus wrap smoothly instead of snapping to a 1 px line.
        let mut extra_shadow = 0u8;
        let mut nearest_k = usize::MAX;
        let mut nearest_d = 6.4f32;
        for k in 0..TIER_COUNT {
            let a = s.d[k].abs();
            if a < nearest_d {
                nearest_d = a;
                nearest_k = k;
            }
        }
        if nearest_k != usize::MAX && s.trail > RAMP_HALF + 3.0 {
            let sp = 1.6f32;
            let sl = nodes.sample_xy(x - sp, y);
            let sr = nodes.sample_xy(x + sp, y);
            let su = nodes.sample_xy(x, y - sp);
            let sd = nodes.sample_xy(x, y + sp);
            let zx = (height_of(&sr) - height_of(&sl)) / (2.0 * sp);
            let zy = (height_of(&sd) - height_of(&su)) / (2.0 * sp);
            if zx.abs() > 1.5 && zy.abs() <= 2.2 {
                let d = s.d[nearest_k];
                if d > 1.4 && d <= 2.8 {
                    return lighten(def.cliff.lip_hi, 0.08);
                }
                if d > 0.2 && d <= 1.4 {
                    return def.cliff.lip_mid;
                }
                if d > -1.4 && d <= 0.2 {
                    // Slab variation from the 8 px noise field (no 2-px stripe pattern).
                    return if nf.tex(xi, yi).0 > 0.5 {
                        def.cliff.hi
                    } else {
                        def.cliff.mid
                    };
                }
                if d > -2.6 && d <= -1.4 {
                    return def.cliff.outline;
                }
                if d <= -2.6 && d > -5.8 {
                    extra_shadow = 1;
                }
            }
        }

        // Ground tone from the height hierarchy: calm cohesive flats with gentle patch
        // variation, uplands step up one tone per tier.
        let mut tier = 0usize;
        for k in 0..TIER_COUNT {
            if s.d[k] > 0.0 {
                tier += 1;
            }
        }
        // Geology style — soft slopes AND trail ramp cuts paint as broad cel-shaded
        // hillside bands. The soft region mask is a coherent noise-warped contour and
        // the ramp corridor mask is already noise-meandered in the field (no per-pixel
        // dither); the tone bands come from the continuous hill light (directional sun
        // on the slope normal + a broad local-rise cue) quantised to wide steps whose
        // boundaries are warped by low-frequency noise. A ramp cut therefore reads as
        // a sunlit/shaded hillside (light side, shadow side, bright crown, dark foot)
        // with the worn trail winding up it — never a flat green strip.
        let soft_warp = 0.62 * value1(seeds.warp1 ^ 0x5F71, x * 0.0046 + y * 0.0019 + 2.3)
            + 0.38 * value1(seeds.warp2 ^ 0x5F72, x * 0.0108 - y * 0.0062 - 4.1);
        let soft_sel = s.soft + soft_warp * 0.26;
        let ramp = crate::field::ramp_mask_of(s);
        let use_soft = soft_sel > 0.46 || ramp > 0.30;
        let mut tone;
        let mut soft_band = false;
        let mut soft_edge = 0.0f32;
        if use_soft {
            let (tp, _w) = crate::field::tier_profile(s);
            let mut fz = 0.0f32;
            for k in 0..TIER_COUNT {
                let tk = tp[k];
                if tk > 0.0 {
                    fz += if tk >= 1.0 {
                        1.0
                    } else {
                        tk * tk * (3.0 - 2.0 * tk)
                    };
                }
            }
            tier = (fz + 0.5).floor().clamp(0.0, 8.0) as usize;
            // Calm hill paint: one soft light side and one soft shade side from the
            // sun direction (wide 12 px gradient stencil), over a continuous upland
            // base. The old tier-progress "rise" sine added an alternating stripe per
            // tier and made hillsides look rippled; it is gone. Shade boundaries get
            // only a slow low-frequency meander so they read as broad painted planes.
            const GS: f32 = 6.0;
            let gx = (nodes.height_at(x + GS, y) - nodes.height_at(x - GS, y)) / (2.0 * GS);
            let gy = (nodes.height_at(x, y + GS) - nodes.height_at(x, y - GS)) / (2.0 * GS);
            let gm = (gx * gx + gy * gy).sqrt();
            let rise_w = smoothstep((gm - 0.02) / 0.10);
            let sun = if gm > 1e-4 {
                let dir = (0.55 * gx - 0.68 * gy) / (0.875 * gm);
                dir * rise_w
            } else {
                0.0
            };
            let shade_warp = 0.46 * (value1(seeds.warp1 ^ 0x5F81, x * 0.0030 + y * 0.0014 - 3.7) - 0.5)
                + 0.18 * (value1(seeds.warp2 ^ 0x5F82, x * 0.0068 - y * 0.0038 + 1.9) - 0.5);
            // Continuous upland base for the soft belt, aligned with the tier tones.
            let base_c = 1.0
                + 2.0 * smoothstep((fz - 0.35) / 0.90)
                + 1.0 * smoothstep((fz - 1.45) / 0.90)
                + 1.0 * smoothstep((fz - 3.40) / 1.20);
            let light = 0.98 * sun + shade_warp;
            tone = (base_c + light + 0.5).floor().clamp(0.0, 5.0) as i32;
            soft_band = true;
            let soft_fade = (1.0 - smoothstep((soft_sel - 0.46) / 0.22)).clamp(0.0, 1.0);
            let ramp_fade = (1.0 - smoothstep((ramp - 0.30) / 0.28)).clamp(0.0, 1.0);
            soft_edge = if soft_sel > 0.46 {
                soft_fade.min(ramp_fade)
            } else {
                ramp_fade
            };
        } else {
            let basin = tier == 0 && s.base < PLAIN_BASE - 1.5;
            let base_tone: i32 = if basin { 0 } else { TIER_TONE[tier.min(8)] };
            let mut tb = base_tone;
            // Calm floor: a single broad patch field, used sparingly, with no second
            // overlapping pat/hshade jump. Flat ground stays mostly base-tone; tone
            // steps happen as a few large readable drifts instead of a camo quilt.
            // Inside a biome blend zone (frac_lo > 0.06) the floor tone stays flat so
            // the palette gradient itself carries the transition without patch islands.
            let blending = frac_lo > 0.06;
            if s.hgrad > 0.05 {
                // Rolling-hill region: only a clear sun/shade flank steps the tone.
                if s.hshade > 0.11 {
                    tb += 1;
                } else if s.hshade < -0.11 {
                    tb -= 1;
                }
            } else if !blending {
                if s.cluster > 0.46 {
                    tb += 1;
                } else if s.cluster < -0.50 && (tier == 0 || tier >= 2) {
                    // Uplands only darken on tier 2+ (never down into the lowland tones),
                    // so a plateau top always stays brighter than the flats below it.
                    tb -= 1;
                }
            }
            tone = tb;
        }
        // Lush valley-floor / floodplain grass beside big carved river valleys. The
        // boundary is a smooth valley contour meandered by low-frequency noise, not a
        // per-pixel dither: a dithered tone step read as speckle once the floor texture
        // was cleaned up.
        if s.valley > 0.24 && s.coast <= -0.10 && tone > 0 {
            let v = ((s.valley - 0.24) * 2.4).min(1.0);
            let vwobble = value1(seeds.pat1 ^ 0x0A11, x * 0.012 + y * 0.008 + 1.7) - 0.5;
            if v + 0.28 * vwobble > 0.52
                && matches!(
                    biome,
                    Biome::EmeraldMeadow
                        | Biome::AutumnWoodland
                        | Biome::Rainforest
                        | Biome::SunlitSavanna
                        | Biome::GloamfenMarsh
                )
            {
                tone -= 1;
            }
        }
        // Ramp-corridor bank faces: steep flank rows of a cut (where the widened tier
        // transition is too broad to be a clean cliff wall) paint as a cel-shaded rock
        // bank — three wide sun/shade bands with coherent noise-warped edges, no
        // boulder cells and no per-pixel speckle — so the corridor rim reads as thick
        // clean stone tapering into grassy shoulders instead of a stretched turf wall.
        let rm_bank = crate::field::ramp_mask_of(s);
        if rm_bank > 0.004 && rm_bank < 0.999 && crate::field::slope_mag_of(s) > 1.75 {
            let (tp, _w) = crate::field::tier_profile(s);
            let mut fz = 0.0f32;
            for k in 0..TIER_COUNT {
                let tk = tp[k];
                if tk > 0.0 {
                    fz += if tk >= 1.0 {
                        1.0
                    } else {
                        tk * tk * (3.0 - 2.0 * tk)
                    };
                }
            }
            const BS: f32 = 4.0;
            let gx = (nodes.height_at(x + BS, y) - nodes.height_at(x - BS, y)) / (2.0 * BS);
            let gy = (nodes.height_at(x, y + BS) - nodes.height_at(x, y - BS)) / (2.0 * BS);
            let gm = (gx * gx + gy * gy).sqrt();
            let sun = if gm > 1e-4 {
                ((0.55 * gx - 0.68 * gy) / (0.875 * gm)) * smoothstep((gm - 0.2) / 0.6)
            } else {
                0.0
            };
            let frac = fz - fz.floor();
            // `value1` is already zero-centered in `[-1, 1]` (subtracting 0.5 biased
            // every ramp rock bank into solid flat `cp.deep`).
            let bank_n = 0.65 * value1(seeds.warp1 ^ 0xBA27, x * 0.023 + y * 0.015 - 1.7)
                + 0.35 * value1(seeds.warp2 ^ 0xBA28, x * 0.052 - y * 0.037 + 4.1);
            let band = 0.60 * sun + 0.45 * (frac - 0.5) + 0.75 * bank_n;
            let cp = &def.cliff;
            let mut col = if band > 0.38 {
                cp.hi
            } else if band > -0.04 {
                cp.mid
            } else if band > -0.48 {
                cp.shadow
            } else {
                cp.deep
            };
            let sh_b = flags.shadow.saturating_add(extra_shadow).min(3);
            if sh_b > 0 {
                col = darken(col, [0.0, 0.08, 0.16, 0.24][sh_b as usize]);
            }
            return col;
        }
        let shadow = flags.shadow.saturating_add(extra_shadow).min(3);
        if shadow > 0 {
            let t = (tone - shadow as i32).clamp(0, 5) as usize;
            let mut col = def.ground[t];
            col = darken(col, [0.0, 0.07, 0.14, 0.22][shadow.min(3) as usize]);
            return col;
        }
        let mut tone = tone.clamp(0, 5);
        // G1 curated grass floors (default ON, runtime-switchable): the five grassy
        // styles use world-anchored ground stamps + a softened turf tone instead of the
        // old per-pixel texture. The classic path below stays intact for other styles
        // and whenever the G1 floor is switched off.
        let grassy_floor = crate::grass_paint::g1_ground_enabled()
            && matches!(
                def.detail,
                DetailStyle::GrassTufts
                    | DetailStyle::LeafLitter
                    | DetailStyle::MarshTufts
                    | DetailStyle::DryGrass
                    | DetailStyle::JungleTufts
            );
        // Terrain-type accents: wildflower field patches in flat meadows, wind-swept
        // dune bands in flat deserts, low olive scrub patches in savanna shrubland. The
        // savanna scrub and desert dunes shift the base tone and fall through to the
        // procedural surface texture below (no flat single-tone patches).
        if biome == Biome::EmeraldMeadow && !grassy_floor && !soft_band && tier == 0 && s.hgrad <= 0.05 && s.cluster > -0.10 {
            let fc = 22i32;
            let fx = xi.div_euclid(fc);
            let fy = yi.div_euclid(fc);
            let fh = hash2(seeds.detail_cell ^ 0xF10E, fx, fy);
            if (fh & 15) < 5 {
                let lx = fx * fc + 3 + ((fh >> 8) % 14) as i32;
                let ly = fy * fc + 3 + ((fh >> 16) % 14) as i32;
                let dx = xi - lx;
                let dy = yi - ly;
                if dx.abs() <= 4 && dy.abs() <= 3 {
                    // Coherent 2–3 px blossom pairs anchored in the patch (no 1 px hash confetti).
                    let bx = ((fh >> 20) % 3) as i32 - 1;
                    let by = ((fh >> 22) % 3) as i32 - 1;
                    let blossom_a = (dx == 0 && (dy == 0 || dy == 1)) || (dx == 1 && dy == 0);
                    let blossom_b = (dx == bx + 2 && dy == by) || (dx == bx + 3 && dy == by + 1);
                    if blossom_a || blossom_b {
                        return match (fh >> 24) & 3 {
                            0 => [248, 232, 118], // buttercup
                            1 => [248, 246, 236], // daisy
                            2 => [234, 96, 112],  // poppy
                            _ => [116, 184, 248], // cornflower
                        };
                    }
                }
            }
        }
        let mut grassy_scrub = false;
        if biome == Biome::SunlitSavanna && !soft_band && tier == 0 && s.pat > 0.56 {
            // Low olive-green shrubland scrub patches between tall props: shift to the
            // savanna's darker grass tones and let the dry-grass texture carry detail.
            tone = if s.pat > 0.68 { 2 } else { 1 };
            grassy_scrub = true;
        }
        if biome == Biome::SunbakedDesert && !soft_band && s.hgrad <= 0.05 {
            // Sweeping wind-aligned dune bands (calm calligraphic strokes) that still
            // pick up the sand ripple/grain texture below.
            let wave = ((xi as f32 * 0.045 + yi as f32 * 0.018)
                + s.cluster * 1.4
                + 0.4 * value1(seeds.pat1, xi as f32 * 0.014))
            .sin();
            if wave > 0.62 {
                tone = (tone + 1).min(5);
            } else if wave < -0.72 {
                tone = (tone - 1).max(0);
            }
        }
        if grassy_floor {
            // G1 grassy floor: lift raw tone-0 troughs to 1 (no hard dark stains once
            // the per-pixel texture is replaced) and keep the sunlit tone-2 patches
            // plus every upland / soft-band tone. Savanna scrub keeps a dark olive
            // core (tone 0) with its edge blending into the flat turf (tone 1).
            let turf_tone = if grassy_scrub {
                if s.pat > 0.68 { 0 } else { 1 }
            } else {
                tone.max(1)
            };
            if let Some(c) = crate::grass_paint::grass_ground_pixel(
                def,
                seeds.detail_cell,
                xi,
                yi,
                turf_tone,
                def.detail,
            ) {
                return c;
            }
            return def.ground[turf_tone as usize];
        }
        if soft_band {
            // Soft slopes: calm surface — sparse broad clumps / blade dabs only; the
            // dense world-anchored detail stamps stay at the region fringe and on the
            // textured floors outside.
            if let Some(c) = soft_texture_pixel(def, xi, yi, tone, nf, seeds, soft_edge) {
                return c;
            }
            if soft_edge > 0.55 {
                if let Some(c) = detail_pixel(def, xi, yi, dmap, tone) {
                    return c;
                }
            }
        } else {
            if let Some(c) = texture_pixel(def, xi, yi, tone, nf, seeds) {
                return c;
            }
            if let Some(c) = detail_pixel(def, xi, yi, dmap, tone) {
                return c;
            }
        }
        def.ground[tone as usize]
    }
}

struct GroundFlags {
    lip: bool,
    rim: bool,
    shadow: u8,
    /// True only on ground rows inside an actual waterfall wall run's plunge apron
    /// (base row + its cast shadow). Ordinary cliff cast shadows leave this `false`
    /// so they never turn river water into waterfall froth.
    waterfall_foot: bool,
}

#[inline]
fn put(out: &mut [u8], c: usize, row: usize, px: Rgb) {
    let off = (row * TILE_PX as usize + c) * 4;
    out[off] = px[0];
    out[off + 1] = px[1];
    out[off + 2] = px[2];
    out[off + 3] = 255;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build one synthetic column: flat shelves separated by smooth drops of the first
    /// five tiers of the non-uniform ladder (14 / 30 / 48 / 68 / 90 px) over 3–4 rows each.
    fn synthetic_column() -> (Vec<f32>, Vec<i32>) {
        let n = 96usize;
        let drops = [(14.0f32, 3usize), (30.0, 3), (48.0, 3), (68.0, 4), (90.0, 4)];
        let mut zs = vec![150.0f32; n];
        let mut z = 150.0f32;
        let mut k = 10usize;
        for &(d, span) in &drops {
            let base = z - d;
            for t in 1..=span {
                zs[k + t] = z - d * (t as f32 / span as f32);
            }
            for v in zs.iter_mut().skip(k + span + 1) {
                *v = base;
            }
            k += span + 4; // a 4-row shelf before the next drop
            z = base;
        }
        // Verify the synthetic column never rises (a climb would not be a cliff).
        for j in 1..n {
            assert!(zs[j] <= zs[j - 1]);
        }
        let rows: Vec<i32> = (0..n).map(|k| k as i32 - zs[k].round() as i32).collect();
        (zs, rows)
    }

    #[test]
    fn wall_run_planner_fills_one_to_five_tier_drops() {
        let (zs, rows) = synthetic_column();
        let runs = find_wall_runs(&zs, &rows, 94);
        assert_eq!(runs.len(), 5, "expected five runs, got {runs:?}");
        let drops: Vec<f32> = runs.iter().map(|r| r.drop_px(&zs)).collect();
        assert_eq!(drops, vec![14.0, 30.0, 48.0, 68.0, 90.0], "drop heights");
        let heights: Vec<i32> = runs.iter().map(|r| r.wall_height()).collect();
        // span + drop − 1: 3+14−1, 3+30−1, 3+48−1, 4+68−1, 4+90−1.
        assert_eq!(heights, vec![16, 32, 50, 71, 93], "wall heights");
        // Every row skipped by the projection between lip and base is a wall row:
        // wall_height = (base index − lip index) + drop − 1. Each run must fill its
        // full tier drop with nothing truncated (1..=5 tiers, ~80–90 px for 3 tiers,
        // ~130–150 px for 5 tiers).
        for (i, r) in runs.iter().enumerate() {
            let span = (r.i1 + 1 - r.i0) as f32;
            assert_eq!(
                r.wall_height() as f32,
                span + r.drop_px(&zs) - 1.0,
                "wall rows must cover the full drop plus the y-span"
            );
            let tiers = drops[i] / crate::field::TIER_PX;
            assert_eq!(drops[i], crate::field::tier_z(i + 1));
            assert!(tiers > 0.0);
            assert!(r.base_row - r.top_row - 1 >= drops[i] as i32, "wall thinner than its drop: {r:?}");
            assert!(r.drop_px(&zs) / CLIFF_STEP > (r.i1 - r.i0) as f32, "not all steps steep: {r:?}");
        }
        assert_eq!(runs.iter().map(|r| r.i0).collect::<Vec<_>>(), vec![10, 17, 24, 31, 39]);
    }

    #[test]
    fn noise_field_matches_dither_u_and_is_world_anchored() {
        let t = SmoothTerrain::new(42);
        let seeds = &t.seeds;
        // Tile (0, 0) and tile (-1, -1) cover negative coordinates too.
        for &(tx, ty) in &[(0i32, 0i32), (-1, -1), (3, -2)] {
            let x0 = tx * TILE_PX;
            let y0 = ty * TILE_PX;
            let nf = NoiseField::build(seeds, x0, y0);
            for y in (y0 - 1..y0 + TILE_PX + MAX_Z as i32).step_by(7) {
                for x in (x0..x0 + TILE_PX).step_by(5) {
                    let a = nf.dither(x, y, seeds);
                    let b = dither_u(x, y, seeds);
                    assert_eq!(a, b, "NoiseField::dither != dither_u at ({x},{y})");
                    // The texture octaves stay in 0..=1.
                    let (t8, t4, t2) = nf.tex(x, y);
                    for v in [t8, t4, t2] {
                        assert!((0.0..=1.0).contains(&v), "texture octave out of range: {v}");
                    }
                }
            }
        }
        // Same world pixel gives the same dither value from neighbouring tiles' fields.
        let nfa = NoiseField::build(seeds, 0, 0);
        let nfb = NoiseField::build(seeds, TILE_PX, 0);
        for y in (0..TILE_PX).step_by(3) {
            assert_eq!(nfa.dither(TILE_PX - 1, y, seeds), dither_u(TILE_PX - 1, y, seeds));
            assert_eq!(nfb.dither(TILE_PX, y, seeds), dither_u(TILE_PX, y, seeds));
        }
    }

    #[test]
    fn surface_texture_is_palette_only_and_never_flat() {
        // Every material style must produce several palette tones over a patch and
        // never new loose colours: every returned colour is one of the biome's ground
        // tones, its detail accents, or a lightened ground tone (snow drift).
        let t = SmoothTerrain::new(7);
        let seeds = &t.seeds;
        let nf = NoiseField::build(seeds, 0, 0);
        for biome in Biome::ALL {
            let def = biome_def(biome);
            let mut allowed: Vec<Rgb> = Vec::new();
            for g in def.ground {
                allowed.push(g);
                allowed.push(lighten(g, 0.35));
                allowed.push(lighten(g, 0.18));
                allowed.push(lighten(g, 0.14));
                allowed.push(lighten(g, 0.15));
                allowed.push(lighten(g, 0.28));
                allowed.push(darken(g, 0.12));
                allowed.push(darken(g, 0.24));
            }
            allowed.push(def.detail_a);
            allowed.push(def.detail_b);
            let mut distinct: std::collections::HashSet<[u8; 3]> = Default::default();
            let mut textured = 0usize;
            let mut total = 0usize;
            for tone in 0..6 {
                for yi in 0..40 {
                    for xi in 0..40 {
                        total += 1;
                        if let Some(c) = texture_pixel(def, xi, yi, tone, &nf, seeds) {
                            textured += 1;
                            distinct.insert(c);
                            assert!(
                                allowed.contains(&c),
                                "biome {biome:?}: texture produced loose colour {c:?}"
                            );
                        }
                    }
                }
            }
            assert!(
                textured * 100 >= total * 30,
                "biome {biome:?}: texture rarely changes the base tone ({textured}/{total} px)"
            );
            assert!(
                distinct.len() >= 4,
                "biome {biome:?}: texture too flat ({} distinct palette colours)",
                distinct.len()
            );
        }
    }
}
