//! The chunk painter: turns cells into a 256×256 RGBA pixel-art texture.
//!
//! Every pixel is a pure function of `(seed, world pixel, padded cell context)`: the
//! painter only uses world coordinates, the padded cell context and the biome data, so
//! adjacent chunks line up seamlessly. There is no chunk-local filtering, dither, grain
//! or per-pixel hash texture anywhere: the look is clean flat cel shapes.
//!
//! Rendering order:
//! 1. **Ground** (per pixel): one smooth, world-space cluster field
//!    `0.5 + 0.54·(0.90·perlin(/160) + 0.10·perlin(/64))` (std ≈ 0.15) sampled on a
//!    world-aligned grid and thresholded per biome (`tone_thresholds =
//!    [dark_max, light_min, clean_k]`). Before tones are assigned, the light and dark
//!    masks each get a world-space *clean-up*: a separable 1D run opening over a padded
//!    map — only pixels in runs of ≥ `2·clean_k + 1` px survive, first along rows, then
//!    along columns. Islands, dots and thin tendrils thinner than that vanish, so every
//!    tone patch is a large smooth shape (this is a pure function of world space, the
//!    padded map only provides the context). Tones: base 1 (~75% of the ground), light
//!    patches 2 with one clean 1 px sunlit top rim (tone 3), dark patches 0. With
//!    [`RIM_AND_CAST_SHADOW`] a light patch also casts a continuous 1 px shadow (tone 0)
//!    along its south edge. Where a ground cell borders another biome, the west/north
//!    neighbour's colour seeps in as a coherent 0–5 px tongue (two smooth `value1`
//!    waves along the border, no clumps or stray pixels). Bright 1–2 px lips on the high
//!    side of E/W/N ledges and flat 3-step cool shadows on the low side / under cliffs
//!    and ramps.
//! 2. **Cliff faces** (per pixel): a smooth scalloped lip of the upper material (top
//!    highlight row, flat body, shaded underside row), a dark under-lip line, then 2–3
//!    flat rock strata with wavy boundaries (top stratum and lit strata get a bright top
//!    row, every stratum ends in a shadow row), a few deliberate long vertical seams
//!    through the whole rock body (none on most short faces), a 2 px dark base contact,
//!    and clean 1 px outlines at run ends and the foot. Skin-specific hanging
//!    vines / roots / icicles (2–3 px curtains from the lip) and contiguous foot-moss
//!    mats keep the biome variety. No pits, chips, cracks or dotted texture.
//! 3. **Ramps** (per pixel): clean 8 px stairs — 2 px bright nosing, 2 px tread body,
//!    3 px dark riser, 1 px bottom outline, 1 px side outlines at ramp ends and a 1 px
//!    side-check highlight. Style variety uses only long coherent elements: wood plank
//!    seams, cut-block seams on cell boundaries, a snow nose overhang wave, a root band
//!    across the tread, moss on the ramp sides.
//!
//! There are no ground detail stamps: the ground is the tone map only (see the task
//! note "tile-clean" — tiny tufts / pebbles / flowers read as noise at 1×).

use crate::biome::{BiomeDef, CliffSkin, Rgb, biome_def};
use crate::fields::ChunkContext;
use crate::hash::hash2;
use crate::noise::{perlin2, value1};
use crate::*;
use crate::{CellKind, TerrainEngine};

/// Broad cluster-field octave: sampled every 2 px (`bits = 1`) on a world-aligned grid.
const BROAD_BITS: i32 = 1;
/// Secondary lobe octave: sampled every 4 px (`bits = 2`).
const LOBE_BITS: i32 = 2;
/// Wavelengths (px) of the two octaves.
const BROAD_WAVELENGTH: f32 = 160.0;
const LOBE_WAVELENGTH: f32 = 64.0;
/// Weight of the lobe octave in the cluster field.
const LOBE_WEIGHT: f32 = 0.10;
/// Field amplitude: `field = 0.5 + FIELD_GAIN·((1−LOBE_WEIGHT)·broad + LOBE_WEIGHT·lobe)`,
/// roughly `0.5 ± 0.15`. Biome thresholds are quantiles of this distribution.
const FIELD_GAIN: f32 = 0.54;

/// Optional 1 px sunlit rim on the top edge of light patches plus a continuous 1 px
/// cast shadow along their south edge. Off: the ground is pure flat 3-tone cel patches
/// (dark / base / light) — the cleanest look, with no thin lines inside the ground.
const RIM_AND_CAST_SHADOW: bool = false;

/// Deepest neighbour-colour tongue at a biome border (px); tongues are 0/2/4/6 px deep.
const BORDER_MAX: i32 = 6;

const SHADOW_ROWS: i32 = 3;
const LIP_ROWS: i32 = 2;

const F_W_LIP: u8 = 1 << 0;
const F_E_LIP: u8 = 1 << 1;
const F_N_LIP: u8 = 1 << 2;
const F_W_SHADOW: u8 = 1 << 3;
const F_E_SHADOW: u8 = 1 << 4;
const F_S_SHADOW: u8 = 1 << 5;
const F_N_CONTACT: u8 = 1 << 6;

const NONE_NB: u8 = 255;

/// Per-cell paint info, precomputed once per chunk.
#[derive(Clone, Copy)]
struct CellPaint {
    cell: Cell,
    /// Biome index used for painting. For ground and ramps this is the cell's own biome;
    /// for faces it is the biome of the high ground at the top of the whole face run, so
    /// a tall stacked cliff is painted as one rock face in one material.
    biome: u8,
    /// For faces: the maximal face run in this column (`face_top + 1 ..= face_top +
    /// face_depth` are all faces, `face_top` and `face_top + face_depth + 1` are not).
    face_top: i32,
    face_depth: u8,
    flags: u8,
    /// Neighbouring ground biome index per side (N, E, S, W) when it differs, else 255.
    nb: [u8; 4],
    /// Outline at the cell's west / east pixel column (band/run does not continue).
    edge_l: bool,
    edge_r: bool,
}

/// Maximal run of consecutive face cells in a column containing `(x, y)`:
/// returns `(face_top, face_depth)` where the run occupies rows
/// `face_top + 1 ..= face_top + face_depth` and `face_top` is the ground row above it.
fn face_run(ctx: &ChunkContext, x: i32, y: i32) -> (i32, u8) {
    let mut ys = y;
    for _ in 0..3 {
        if ctx.cell(x, ys - 1).kind == CellKind::Face {
            ys -= 1;
        } else {
            break;
        }
    }
    let mut ye = y;
    for _ in 0..3 {
        if ctx.cell(x, ye + 1).kind == CellKind::Face {
            ye += 1;
        } else {
            break;
        }
    }
    (ys - 1, (ye - ys + 1) as u8)
}

/// One octave of the cluster field sampled on a world-aligned grid of `1 << bits` px.
struct Grid {
    v: Vec<f32>,
    /// Grid origin offset before the chunk origin (px); a multiple of the grid step.
    off: i32,
    n: i32,
    bits: i32,
}

impl Grid {
    /// Bilinear sample at `(fx, fy)` px relative to the chunk origin (negative allowed).
    #[inline]
    fn sample(&self, fx: i32, fy: i32) -> f32 {
        let step = 1 << self.bits;
        let mask = step - 1;
        // `off` keeps both coordinates non-negative for every sample the painter asks for.
        let ux = fx + self.off;
        let uy = fy + self.off;
        let ix = ux >> self.bits;
        let iy = uy >> self.bits;
        let tx = (ux & mask) as f32 / step as f32;
        let ty = (uy & mask) as f32 / step as f32;
        let i0 = (iy * self.n + ix) as usize;
        let i1 = i0 + self.n as usize;
        let a = self.v[i0] + (self.v[i0 + 1] - self.v[i0]) * tx;
        let b = self.v[i1] + (self.v[i1 + 1] - self.v[i1]) * tx;
        a + (b - a) * ty
    }
}

/// Origin offset and sample count per side for a field grid of step `1 << bits` that
/// safely covers every pixel the raw map (padded by `raw_pad`) samples, including the
/// +1 neighbour read by bilinear interpolation. The offset is a multiple of the step,
/// so the grid is world-aligned for every chunk and never shifts at chunk seams.
fn grid_dims(raw_pad: i32, bits: i32) -> (i32, i32) {
    let step = 1 << bits;
    let off = (raw_pad + 3 + step - 1) & !(step - 1);
    let need = CHUNK_PX + raw_pad + 4;
    let last = (need + step - 1) & !(step - 1);
    (off, (last + off) / step + 1)
}

/// Sample one Perlin octave on its world-aligned grid.
fn build_grid(
    seed: u64,
    px0: i32,
    py0: i32,
    off: i32,
    n: i32,
    bits: i32,
    wavelength: f32,
    ox: f32,
    oy: f32,
) -> Grid {
    let step = 1 << bits;
    let n_us = n as usize;
    let mut v = vec![0.0f32; n_us * n_us];
    for j in 0..n_us {
        let wy = (py0 - off + j as i32 * step) as f32;
        for i in 0..n_us {
            let wx = (px0 - off + i as i32 * step) as f32;
            v[j * n_us + i] = perlin2(seed, wx / wavelength + ox, wy / wavelength + oy);
        }
    }
    Grid { v, off, n, bits }
}

/// Precomputed ground maps.
struct GroundMaps {
    /// Ground tone per chunk pixel (`0..=3`, index into `BiomeDef::ground`).
    tone: Vec<u8>,
    /// Cleaned (run-opened) light / dark masks on the padded raw map, one pair per biome
    /// that occurs in the chunk or borders it; `slot[biome]` indexes this list.
    opened: Vec<(Vec<u8>, Vec<u8>)>,
    slot: [usize; 9],
    /// Raw-map padding in px around the chunk (world px `px0 − raw_pad .. px0 + CHUNK_PX + raw_pad`).
    raw_pad: i32,
    map_side: i32,
}

struct Painter {
    fringe_seed: u64,
    strata_seed: u64,
    lip_seed: u64,
    ramp_seed: u64,
    infos: Vec<CellPaint>,
    g: GroundMaps,
}

#[inline]
fn cool_shadow(c: Rgb, t: f32) -> Rgb {
    let inv = 1.0 - t;
    [
        (c[0] as f32 * inv + 26.0 * t) as u8,
        (c[1] as f32 * inv + 30.0 * t) as u8,
        (c[2] as f32 * inv + 48.0 * t) as u8,
    ]
}

/// Blend two palette colours (in-between cel tones: rock bodies, seams, grain-free mats).
#[inline]
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let inv = 1.0 - t;
    [
        (a[0] as f32 * inv + b[0] as f32 * t) as u8,
        (a[1] as f32 * inv + b[1] as f32 * t) as u8,
        (a[2] as f32 * inv + b[2] as f32 * t) as u8,
    ]
}

/// Clean-up radius (px) of a biome's ground masks: `tone_thresholds[2]`.
#[inline]
fn clean_k(v: f32) -> i32 {
    (v.round() as i32).clamp(1, 10)
}

/// Largest clean-up radius used by any biome (sizes the raw map; computed once).
fn max_clean_k() -> i32 {
    Biome::ALL
        .iter()
        .map(|b| clean_k(biome_def(*b).tone_thresholds[2]))
        .max()
        .unwrap_or(7)
}

/// Keep only pixels that sit in a run of at least `l` consecutive 1s along their row.
/// Everything thinner than `l` horizontally is cleared (out-of-place into `dst`).
/// Implemented as erode-by-run + dilate-by-run over prefix sums (no data-dependent
/// branches): a run of `l` ones starting at `s` marks `[s, s + l)` in a difference
/// array whose prefix sum is non-zero exactly on pixels covered by such a run.
fn keep_long_runs_rows(src: &[u8], dst: &mut [u8], n: usize, l: usize, pref: &mut [i32], diff: &mut [i32]) {
    let l = l.min(n).max(1);
    let li = l as i32;
    for y in 0..n {
        let row = &src[y * n..(y + 1) * n];
        let out = &mut dst[y * n..(y + 1) * n];
        pref[0] = 0;
        for x in 0..n {
            pref[x + 1] = pref[x] + row[x] as i32;
        }
        diff[..=n].fill(0);
        for s in 0..=n - l {
            if pref[s + l] - pref[s] == li {
                diff[s] += 1;
                diff[s + l] -= 1;
            }
        }
        let mut acc = 0i32;
        for x in 0..n {
            acc += diff[x];
            out[x] = (acc > 0) as u8;
        }
    }
}

/// Keep only pixels that sit in a run of at least `l` consecutive 1s along their column.
fn keep_long_runs_cols(src: &[u8], dst: &mut [u8], n: usize, l: usize, pref: &mut [i32], diff: &mut [i32]) {
    let l = l.min(n).max(1);
    let li = l as i32;
    for x in 0..n {
        pref[0] = 0;
        for y in 0..n {
            pref[y + 1] = pref[y] + src[y * n + x] as i32;
        }
        diff[..=n].fill(0);
        for s in 0..=n - l {
            if pref[s + l] - pref[s] == li {
                diff[s] += 1;
                diff[s + l] -= 1;
            }
        }
        let mut acc = 0i32;
        for y in 0..n {
            acc += diff[y];
            dst[y * n + x] = (acc > 0) as u8;
        }
    }
}

/// Build the padded cluster field, the cleaned (dot-free) light/dark masks per biome
/// present in the chunk, and the per-pixel ground tone map.
///
/// Clean-up: a separable 1D run opening over the padded map. Pass 1 keeps pixels in
/// horizontal runs of ≥ `2k+1`; pass 2 keeps those in vertical runs of ≥ `2k+1` of the
/// result. Any island, dot or tendril thinner than `2k+1` px in either direction is
/// removed; surviving patches keep their smooth threshold contour. Because every step
/// only depends on world-space field values within `k` px of the chunk (the raw map is
/// padded by `k_max + 1`), chunks agree across seams.
fn build_ground_maps(
    engine: &TerrainEngine,
    px0: i32,
    py0: i32,
    infos: &[CellPaint],
) -> GroundMaps {
    let s = engine.seeds();
    let k_max = max_clean_k();
    let raw_pad = k_max + 1; // +1: rim / cast-shadow lookup of the north neighbour row
    let map_side = CHUNK_PX + 2 * raw_pad;
    let n_us = map_side as usize;
    let map_n = n_us * n_us;

    // Two smooth octaves on world-aligned grids, combined per padded pixel.
    let (o1, n1) = grid_dims(raw_pad, BROAD_BITS);
    let g1 = build_grid(s.cluster_big, px0, py0, o1, n1, BROAD_BITS, BROAD_WAVELENGTH, 1.7, -3.1);
    let (o2, n2) = grid_dims(raw_pad, LOBE_BITS);
    let g2 = build_grid(s.cluster_mid, px0, py0, o2, n2, LOBE_BITS, LOBE_WAVELENGTH, -4.3, 2.9);
    let w1 = 1.0 - LOBE_WEIGHT;
    let mut cl = vec![0.0f32; map_n];
    for my in 0..map_side {
        let fy = my - raw_pad;
        for mx in 0..map_side {
            let fx = mx - raw_pad;
            let f = 0.5 + FIELD_GAIN * (w1 * g1.sample(fx, fy) + LOBE_WEIGHT * g2.sample(fx, fy));
            cl[(my * map_side + mx) as usize] = f.clamp(0.0, 1.0);
        }
    }

    // Distinct biomes among the chunk's cells and their border neighbours; only they
    // need cleaned masks (border tongues take the neighbour's real cleaned tones).
    let mut ids: Vec<u8> = Vec::with_capacity(24);
    for i in infos {
        if i.cell.kind == CellKind::Ground {
            ids.push(i.biome);
        }
        for nb in i.nb {
            if nb != NONE_NB {
                ids.push(nb);
            }
        }
    }
    ids.sort_unstable();
    ids.dedup();
    let mut slot = [usize::MAX; 9];
    let mut raw_buf = vec![0u8; map_n];
    let mut tmp_buf = vec![0u8; map_n];
    let mut pref = vec![0i32; n_us + 1];
    let mut diff = vec![0i32; n_us + 1];
    let mut opened: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(ids.len());
    for &id in &ids {
        let th = biome_def(Biome::from_index(id as usize)).tone_thresholds;
        let l = (2 * clean_k(th[2]) + 1) as usize;
        let mut light = vec![0u8; map_n];
        for i in 0..map_n {
            raw_buf[i] = (cl[i] > th[1]) as u8;
        }
        keep_long_runs_rows(&raw_buf, &mut tmp_buf, n_us, l, &mut pref, &mut diff);
        keep_long_runs_cols(&tmp_buf, &mut light, n_us, l, &mut pref, &mut diff);
        let mut dark = vec![0u8; map_n];
        for i in 0..map_n {
            raw_buf[i] = (cl[i] < th[0]) as u8;
        }
        keep_long_runs_rows(&raw_buf, &mut tmp_buf, n_us, l, &mut pref, &mut diff);
        keep_long_runs_cols(&tmp_buf, &mut dark, n_us, l, &mut pref, &mut diff);
        slot[id as usize] = opened.len();
        opened.push((light, dark));
    }

    // Per-pixel ground tone: base 1, light patch 2 (+ clean 1 px top rim 3), dark patch 0
    // (+ continuous 1 px cast shadow under the south edge of a light patch).
    let mut tone = vec![0u8; (CHUNK_PX * CHUNK_PX) as usize];
    for py in 0..CHUNK_PX {
        for px in 0..CHUNK_PX {
            let info = &infos[((py >> 4) * CHUNK_CELLS + (px >> 4)) as usize];
            if info.cell.kind != CellKind::Ground {
                continue;
            }
            let (light_m, dark_m) = &opened[slot[info.biome as usize]];
            let i = ((py + raw_pad) * map_side + (px + raw_pad)) as usize;
            let light = light_m[i] != 0;
            let t = if light {
                let north_light = light_m[i - n_us] != 0;
                if RIM_AND_CAST_SHADOW && !north_light {
                    3
                } else {
                    2
                }
            } else if dark_m[i] != 0 {
                0
            } else if RIM_AND_CAST_SHADOW && light_m[i - n_us] != 0 {
                0
            } else {
                1
            };
            tone[(py * CHUNK_PX + px) as usize] = t;
        }
    }
    GroundMaps {
        tone,
        opened,
        slot,
        raw_pad,
        map_side,
    }
}

/// Depth (0, 2, 4 or 6 px) of the neighbour-colour tongue at `along` on a border line.
///
/// Pure function of world space: `kind` 0 = vertical border (a cell's west edge,
/// `line_id` is the world x of the border, `along` is world y), `kind` 1 = horizontal
/// border (north edge, `line_id` is world y, `along` is world x). Two smooth `value1`
/// waves give coherent lobes (gaps where the depth is 0, so the two grounds touch
/// directly), quantised to 2 px steps: tongues are always 2+ px thick, never 1 px
/// whiskers or stray tips.
#[inline]
fn border_depth(seed: u64, kind: u8, line_id: i32, along: i32) -> i32 {
    let sd = seed
        ^ (kind as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (line_id as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    // Evaluate both waves on world-aligned 2 px pairs along the border, so depth is
    // constant over each 2 px stretch: every step of a tongue is at least 2 px wide and
    // 2 px deep (no 1 px whiskers at the tips), and cell edges (16 px) stay aligned.
    let a = (along & !1) as f32;
    let lobe = value1(sd, a / 6.5 + 0.37);
    let swell = value1(sd ^ 0x51D3_0B1E_5EED, a / 17.0 + 1.91);
    let raw = 2.0 + lobe * 1.9 + swell * 1.7;
    let even = 2 * ((raw * 0.5).round() as i32);
    even.clamp(0, BORDER_MAX)
}

fn build_infos(ctx: &ChunkContext) -> Vec<CellPaint> {
    let x0 = ctx.chunk_x0;
    let y0 = ctx.chunk_y0;
    let mut infos = Vec::with_capacity((CHUNK_CELLS * CHUNK_CELLS) as usize);
    for ly in 0..CHUNK_CELLS {
        for lx in 0..CHUNK_CELLS {
            let x = x0 + lx;
            let y = y0 + ly;
            let cell = ctx.cell(x, y);
            let mut info = CellPaint {
                cell,
                biome: cell.biome.index() as u8,
                face_top: y,
                face_depth: 0,
                flags: 0,
                nb: [NONE_NB; 4],
                edge_l: true,
                edge_r: true,
            };
            match cell.kind {
                CellKind::Ground => {
                    let n = ctx.cell(x, y - 1);
                    let e = ctx.cell(x + 1, y);
                    let s = ctx.cell(x, y + 1);
                    let w = ctx.cell(x - 1, y);
                    if w.kind == CellKind::Ground {
                        if w.level < cell.level {
                            info.flags |= F_W_LIP;
                        } else if w.level > cell.level {
                            info.flags |= F_W_SHADOW;
                        }
                    }
                    if e.kind == CellKind::Ground {
                        if e.level < cell.level {
                            info.flags |= F_E_LIP;
                        } else if e.level > cell.level {
                            info.flags |= F_E_SHADOW;
                        }
                    }
                    if n.kind == CellKind::Ground && n.level < cell.level {
                        info.flags |= F_N_LIP;
                    }
                    if s.kind == CellKind::Ground && s.level > cell.level {
                        info.flags |= F_S_SHADOW;
                    }
                    if (n.kind == CellKind::Face || n.kind == CellKind::Ramp)
                        && n.row == n.band_depth
                    {
                        info.flags |= F_N_CONTACT;
                    }
                    if n.kind == CellKind::Ground && n.biome != cell.biome {
                        info.nb[0] = n.biome.index() as u8;
                    }
                    if e.kind == CellKind::Ground && e.biome != cell.biome {
                        info.nb[1] = e.biome.index() as u8;
                    }
                    if s.kind == CellKind::Ground && s.biome != cell.biome {
                        info.nb[2] = s.biome.index() as u8;
                    }
                    if w.kind == CellKind::Ground && w.biome != cell.biome {
                        info.nb[3] = w.biome.index() as u8;
                    }
                }
                CellKind::Face => {
                    let (top, depth) = face_run(ctx, x, y);
                    info.face_top = top;
                    info.face_depth = depth;
                    // The cliff is one rock face in the material of the ground above it.
                    info.biome = ctx.cell(x, top).biome.index() as u8;
                    let l = ctx.cell(x - 1, y);
                    let r = ctx.cell(x + 1, y);
                    let (lt, ld) = if l.kind == CellKind::Face {
                        face_run(ctx, x - 1, y)
                    } else {
                        (0, 0)
                    };
                    let (rt, rd) = if r.kind == CellKind::Face {
                        face_run(ctx, x + 1, y)
                    } else {
                        (0, 0)
                    };
                    info.edge_l = !(l.kind == CellKind::Face && lt == top && ld == depth);
                    info.edge_r = !(r.kind == CellKind::Face && rt == top && rd == depth);
                }
                CellKind::Ramp => {
                    let l = ctx.cell(x - 1, y);
                    let r = ctx.cell(x + 1, y);
                    let same = |c: &Cell| {
                        c.kind == CellKind::Ramp
                            && c.band_top_y == cell.band_top_y
                            && c.band_depth == cell.band_depth
                            && c.level == cell.level
                            && c.low_level == cell.low_level
                    };
                    info.edge_l = !same(&l);
                    info.edge_r = !same(&r);
                }
            }
            infos.push(info);
        }
    }
    infos
}

/// Cliff rock skin parameters: big clean shapes only, no per-block noise.
#[derive(Clone, Copy)]
struct SkinParams {
    /// Nominal long-seam spacing on short faces (band ≤ 16 px); 0 = no seams there.
    seam_short: i32,
    /// Nominal long-seam spacing on tall faces (band ≥ 32 px); 0 = no seams.
    seam_tall: i32,
    /// Waviness of the boundaries between strata (± px).
    wobble: f32,
    /// Nominal top-lip thickness (rows).
    lip: i32,
    /// Chance (%) per 3 px clump for hanging vines / roots / icicles.
    vine_pct: i32,
    icicles: bool,
    /// Foot-moss coverage (%): contiguous mats along the cliff foot.
    foot_moss_pct: i32,
    /// 0..=2: how often strata carry a lighter or darker body bias (out of 10).
    bias: i32,
    /// Minimum strata bands per face: 2 normally, 3 for thin-bedded rock (sandstone).
    strata: i32,
}

fn skin_params(skin: CliffSkin) -> SkinParams {
    match skin {
        CliffSkin::EarthRock => SkinParams {
            seam_short: 48,
            seam_tall: 28,
            wobble: 1.4,
            lip: 5,
            vine_pct: 22,
            icicles: false,
            foot_moss_pct: 35,
            bias: 1,
            strata: 2,
        },
        CliffSkin::RootEarth => SkinParams {
            seam_short: 0,
            seam_tall: 30,
            wobble: 1.8,
            lip: 4,
            vine_pct: 40,
            icicles: false,
            foot_moss_pct: 25,
            bias: 2,
            strata: 2,
        },
        CliffSkin::TaigaSlate => SkinParams {
            seam_short: 44,
            seam_tall: 26,
            wobble: 1.1,
            lip: 4,
            vine_pct: 16,
            icicles: false,
            foot_moss_pct: 40,
            bias: 1,
            strata: 2,
        },
        CliffSkin::SnowSlate => SkinParams {
            seam_short: 0,
            seam_tall: 32,
            wobble: 0.9,
            lip: 7,
            vine_pct: 26,
            icicles: true,
            foot_moss_pct: 0,
            bias: 0,
            strata: 2,
        },
        CliffSkin::PeatBank => SkinParams {
            seam_short: 0,
            seam_tall: 34,
            wobble: 2.0,
            lip: 4,
            vine_pct: 34,
            icicles: false,
            foot_moss_pct: 45,
            bias: 2,
            strata: 2,
        },
        CliffSkin::DryClay => SkinParams {
            seam_short: 0,
            seam_tall: 36,
            wobble: 1.9,
            lip: 3,
            vine_pct: 0,
            icicles: false,
            foot_moss_pct: 15,
            bias: 1,
            strata: 2,
        },
        CliffSkin::Sandstone => SkinParams {
            seam_short: 0,
            seam_tall: 40,
            wobble: 2.2,
            lip: 4,
            vine_pct: 0,
            icicles: false,
            foot_moss_pct: 0,
            bias: 1,
            strata: 3,
        },
        CliffSkin::MossRoot => SkinParams {
            seam_short: 40,
            seam_tall: 26,
            wobble: 1.5,
            lip: 5,
            vine_pct: 50,
            icicles: false,
            foot_moss_pct: 55,
            bias: 2,
            strata: 2,
        },
        CliffSkin::Granite => SkinParams {
            seam_short: 44,
            seam_tall: 28,
            wobble: 0.8,
            lip: 3,
            vine_pct: 10,
            icicles: false,
            foot_moss_pct: 22,
            bias: 1,
            strata: 2,
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RampKind {
    Stone,
    Wood,
    Root,
    Snow,
    Block,
    Moss,
}

#[derive(Clone, Copy)]
struct RampParams {
    kind: RampKind,
    joint_w: i32,
}

fn ramp_params(style: RampStyle) -> RampParams {
    match style {
        RampStyle::EarthStone | RampStyle::Clay => RampParams {
            kind: RampKind::Stone,
            joint_w: 0,
        },
        RampStyle::Wood | RampStyle::PeatPlank => RampParams {
            kind: RampKind::Wood,
            joint_w: 10,
        },
        RampStyle::RootEarth => RampParams {
            kind: RampKind::Root,
            joint_w: 0,
        },
        RampStyle::FrozenStone => RampParams {
            kind: RampKind::Snow,
            joint_w: 0,
        },
        RampStyle::SandstoneBlock | RampStyle::GraniteStone => RampParams {
            kind: RampKind::Block,
            joint_w: 16,
        },
        RampStyle::MossStone => RampParams {
            kind: RampKind::Moss,
            joint_w: 0,
        },
    }
}

impl Painter {
    // ------------------------------------------------------------------ ground

    /// Ground colour of a neighbouring biome for a tongue pixel: the neighbour's palette
    /// tone taken from its own cleaned masks at the map pixel directly *across* the
    /// border (`mi`), flat and without rim / shadow. Every pixel of a tongue therefore
    /// carries the tone of the neighbour ground it flows out of — coherent along the
    /// whole border, and never picking up a ghost patch hidden under this cell.
    #[inline]
    fn border_colour(&self, nb: u8, mi: usize) -> Rgb {
        let g = &self.g;
        let (light_m, dark_m) = &g.opened[g.slot[nb as usize]];
        let tone = if light_m[mi] != 0 {
            2
        } else if dark_m[mi] != 0 {
            0
        } else {
            1
        };
        biome_def(Biome::from_index(nb as usize)).ground[tone]
    }

    fn ground_pixel(&self, info: &CellPaint, wx: i32, wy: i32, px: i32, py: i32) -> Rgb {
        let lx = px & 15;
        let ly = py & 15;
        let own = biome_def(Biome::from_index(info.biome as usize));
        let g = &self.g;
        let mi = ((py + g.raw_pad) * g.map_side + (px + g.raw_pad)) as usize;
        let mut col = own.ground[g.tone[(py * CHUNK_PX + px) as usize] as usize];

        // ---- biome border: the west / north neighbour seeps in as a coherent tongue ----
        // Only the west and north edges of a cell take a band, so each boundary between
        // two biomes is painted once, by the cell south / east of it. Both edges are
        // tested independently (a corner takes the union of the two tongues, so no 1 px
        // bites appear where they meet); the north edge wins where both hit. The band is
        // flat neighbour-palette colour: no rim, no cast shadow, no detached clumps.
        if info.nb[3] != NONE_NB && lx < BORDER_MAX {
            // West border: d = lx + 1, along = world y, line = world x of the edge; the
            // tone is read from the neighbour ground `lx + 1` px further west.
            if lx + 1 <= border_depth(self.fringe_seed, 0, wx - lx, wy) {
                col = self.border_colour(info.nb[3], mi - lx as usize - 1);
            }
        }
        if info.nb[0] != NONE_NB && ly < BORDER_MAX {
            // North border: d = ly + 1, along = world x, line = world y of the edge; the
            // tone is read from the neighbour ground `ly + 1` px further north.
            if ly + 1 <= border_depth(self.fringe_seed, 1, wy - ly, wx) {
                col = self.border_colour(info.nb[0], mi - (ly as usize + 1) * g.map_side as usize);
            }
        }

        // ---- ledge / contact shadows: flat 3-step cool band, no dither ----
        let f = info.flags;
        let mut sh_d = 999i32;
        if f & F_W_SHADOW != 0 && lx < SHADOW_ROWS {
            sh_d = sh_d.min(lx + 1);
        }
        if f & F_E_SHADOW != 0 && lx >= 16 - SHADOW_ROWS {
            sh_d = sh_d.min(16 - lx);
        }
        if f & F_S_SHADOW != 0 && ly >= 16 - SHADOW_ROWS {
            sh_d = sh_d.min(16 - ly);
        }
        if f & F_N_CONTACT != 0 && ly < SHADOW_ROWS {
            sh_d = sh_d.min(ly + 1);
        }
        if sh_d < 999 {
            let t = match sh_d {
                1 => 0.52,
                2 => 0.34,
                _ => 0.20,
            };
            col = cool_shadow(own.ground[0], t);
        }

        // ---- bright lips on the high side of ledges (N 2 px, W 2 px, E 1 px) ----
        let mut lip_d = 999i32;
        let mut lip_side = 0u8;
        if f & F_N_LIP != 0 && ly < LIP_ROWS {
            let d = ly + 1;
            if d < lip_d {
                lip_d = d;
                lip_side = 0;
            }
        }
        if f & F_W_LIP != 0 && lx < LIP_ROWS {
            let d = lx + 1;
            if d < lip_d {
                lip_d = d;
                lip_side = 1;
            }
        }
        if f & F_E_LIP != 0 && lx >= 15 {
            let d = 16 - lx;
            if d < lip_d {
                lip_d = d;
                lip_side = 2;
            }
        }
        if lip_d < 999 {
            col = match (lip_side, lip_d) {
                (0, 1) => own.ground[3],
                (0, _) => own.ground[2],
                (1, 1) => own.ground[3],
                (1, _) => own.ground[2],
                (2, 1) => own.ground[2],
                _ => col,
            };
        }
        col
    }

    // ------------------------------------------------------------------ cliffs

    fn face_pixel(&self, info: &CellPaint, wx: i32, wy: i32, px: i32) -> Rgb {
        let def = biome_def(Biome::from_index(info.biome as usize));
        let cl = &def.cliff;
        let lx = px & 15;
        let face_top = info.face_top;
        let band_h = info.face_depth as i32 * CELL_PX;
        let by = wy - (face_top + 1) * CELL_PX;

        // 1 px dark outlines: run ends and the wall foot.
        if lx == 0 && info.edge_l {
            return cl.outline;
        }
        if lx == 15 && info.edge_r {
            return cl.outline;
        }
        if by == band_h - 1 {
            return cl.outline;
        }

        let p = skin_params(def.skin);

        // ---- top lip: smooth scalloped band of the upper material, three flat rows ----
        // Leave at least 9 px (lip excluded) for two rock strata, base contact + outline.
        let max_lip = (band_h - 9).max(2);
        let wave = value1(self.lip_seed, wx as f32 / 7.0 + face_top as f32 * 0.37);
        let lip = (p.lip + (wave * 1.3).round() as i32).clamp(2, max_lip);
        if by < lip {
            return if by == 0 {
                cl.lip_hi
            } else if by == lip - 1 {
                cl.lip_shadow
            } else {
                cl.lip_mid
            };
        }
        if by == lip {
            return mix(cl.shadow, cl.outline, 0.50); // dark underside of the lip
        }

        // ---- rock body: 2–3 flat strata + long seams; 2 px base contact above the foot ----
        let mut c = if by == band_h - 2 {
            mix(cl.shadow, cl.outline, 0.55)
        } else {
            self.rock_pixel(def, &p, wx, by, face_top, lip, band_h)
        };

        // ---- hanging vines / roots / icicles: 2–3 px curtains from the lip ----
        if p.vine_pct > 0 {
            if let Some(vc) = self.vine_pixel(def, &p, wx, by, face_top, lip, info.face_depth) {
                c = vc;
            }
        }

        // ---- foot moss: contiguous mats along the base (smooth waves, no dots) ----
        if p.foot_moss_pct > 0 && by < band_h - 1 && by >= band_h - 3 {
            let lvl = band_h - 1 - by; // 2 = last rock row, 1 = base contact row
            let pct = p.foot_moss_pct as f32;
            let thr = if lvl == 1 { 1.0 - pct / 50.0 } else { 1.25 - pct / 50.0 };
            let w = value1(
                self.strata_seed ^ 0xF007,
                wx as f32 / 9.0 + face_top as f32 * 1.9 + lvl as f32 * 5.3,
            );
            if w > thr {
                let tone = value1(
                    self.strata_seed ^ 0xF008,
                    wx as f32 / 6.0 + face_top as f32 * 1.3 + lvl as f32 * 2.7,
                );
                c = if tone > 0.0 { cl.vine_hi } else { cl.vine };
            }
        }
        c
    }

    /// One rock pixel of a face in `by` rows from the top of the face run.
    ///
    /// The rock body below the lip is split into 2 strata (faces up to 16 px) or 3
    /// strata (taller faces, always for Sandstone) with wavy boundaries. Each stratum is
    /// a flat cel band: bright top row (top stratum / lit-biased strata), flat body
    /// (normal, lighter or darker bias) and a shadow bottom row. The only vertical
    /// marks are a few deliberate long seams that run through the whole rock body.
    fn rock_pixel(
        &self,
        def: &BiomeDef,
        p: &SkinParams,
        wx: i32,
        by: i32,
        face_top: i32,
        lip: i32,
        band_h: i32,
    ) -> Rgb {
        let cl = &def.cliff;
        let rock_top = lip + 1;
        let avail = band_h - 2 - rock_top; // rows of rock body (>= 3)
        let n = if avail >= 18 || p.strata >= 3 { 3 } else { 2 };
        let split = hash2(self.strata_seed ^ 0x51A7, face_top, def.skin as i32);
        let base = avail / n;
        let d0 = (split % 3) as i32 - 1;
        let d1 = ((split >> 8) % 3) as i32 - 1;

        let (k, top, h) = if n == 2 {
            let w1 = (value1(
                self.strata_seed ^ 0xA1B2,
                wx as f32 / 8.5 + face_top as f32 * 1.37,
            ) * p.wobble)
                .round() as i32;
            let b1 = ((base + d0) + w1).clamp(2, (avail - 2).max(2));
            let r = by - rock_top;
            if r < b1 {
                (0, 0, b1)
            } else {
                (1, b1, avail - b1)
            }
        } else {
            let w1 = (value1(
                self.strata_seed ^ 0xA1B2,
                wx as f32 / 8.5 + face_top as f32 * 1.37,
            ) * p.wobble)
                .round() as i32;
            let b1 = ((base + d0) + w1).clamp(2, (avail - 5).max(2));
            let w2 = (value1(
                self.strata_seed ^ 0xC3D4,
                wx as f32 / 8.5 + 5.71 + face_top as f32 * 1.37,
            ) * p.wobble)
                .round() as i32;
            let b2 = (b1 + base + d1 + w2).clamp(b1 + 2, (avail - 2).max(b1 + 2));
            let r = by - rock_top;
            if r < b1 {
                (0, 0, b1)
            } else if r < b2 {
                (1, b1, b2 - b1)
            } else {
                (2, b2, avail - b2)
            }
        };
        let ly = by - rock_top - top;

        // Whole-stratum cel bias: some strata read lighter, some darker (flat bands).
        let sb = (hash3_local(self.strata_seed ^ 0x5B1A5, face_top, k, def.skin as i32) % 10) as i32;
        let bias = if sb < p.bias * 3 {
            if sb & 1 == 0 {
                1
            } else {
                2
            }
        } else {
            0
        };
        let mid_hi = mix(cl.mid, cl.hi, 0.48);
        let mid_lo = mix(cl.mid, cl.shadow, 0.40);
        let mut c = if ly == 0 {
            if k == 0 || bias == 1 {
                cl.hi
            } else {
                mid_hi
            }
        } else if ly == h - 1 {
            cl.shadow
        } else {
            match bias {
                1 => mid_hi,
                2 => mid_lo,
                _ => cl.mid,
            }
        };

        // Deliberate long seams: one world-aligned column every `seam_w` px, offset per
        // face run, drawn through the whole rock body (all strata).
        let seam_w = if band_h <= 16 { p.seam_short } else { p.seam_tall };
        if seam_w > 0 {
            let off =
                (hash2(self.strata_seed ^ 0x5EA5, face_top, def.skin as i32) % seam_w as u64) as i32;
            if (wx + off).rem_euclid(seam_w) == 0 {
                c = mix(cl.shadow, cl.outline, 0.35);
            }
        }
        c
    }

    /// Hanging strand pixel (vines, roots, icicles) for one face pixel, if any. Clumps of
    /// 3 px columns yield 2–3 px wide curtains (icicles: 1–2 px spikes), so strands are
    /// coherent strips rather than single stray pixels.
    fn vine_pixel(
        &self,
        def: &BiomeDef,
        p: &SkinParams,
        wx: i32,
        by: i32,
        face_top: i32,
        lip: i32,
        face_depth: u8,
    ) -> Option<Rgb> {
        let cl = &def.cliff;
        let clump_x = wx.div_euclid(3);
        let off = wx.rem_euclid(3);
        let hc = hash2(self.strata_seed ^ 0x71E5_A11E, clump_x, face_top);
        if (hc % 100) as i32 >= p.vine_pct {
            return None;
        }
        let strand = if p.icicles {
            match off {
                1 => true,
                0 | 2 => (hc >> (16 + off as u32)) & 1 == 0,
                _ => false,
            }
        } else {
            off < 2 || (hc >> 18) & 1 == 0
        };
        if !strand {
            return None;
        }
        let hs = hash2(self.strata_seed ^ 0x71E6, wx, face_top);
        let len = 3 + ((hc >> 8) & 7) as i32 + ((hs >> 3) & 1) as i32 + face_depth as i32 * 2;
        if by < lip || by >= lip + len {
            return None;
        }
        let tip = by + 2 >= lip + len;
        Some(if p.icicles {
            if tip {
                cl.vine_hi
            } else {
                cl.vine
            }
        } else if off == 0 || tip {
            cl.vine_hi
        } else {
            cl.vine
        })
    }

    // ------------------------------------------------------------------ ramps

    fn ramp_pixel(&self, info: &CellPaint, wx: i32, wy: i32, px: i32) -> Rgb {
        let cell = &info.cell;
        let def = biome_def(Biome::from_index(info.biome as usize));
        let rp = &def.ramp;
        let lx = px & 15;
        let by = wy - (cell.band_top_y + 1) * CELL_PX;

        // 1 px dark side outlines where a ramp run ends.
        if lx == 0 && info.edge_l {
            return rp.outline;
        }
        if lx == 15 && info.edge_r {
            return rp.outline;
        }

        let sr = by & 7; // 0..=7 inside one 8 px step: the stair rhythm
        let step = by >> 3; // step index from the north (top) end
        if sr == 7 {
            return rp.outline; // 1 px line under every step
        }

        let p = ramp_params(def.ramp_style);
        let side = (info.edge_l && lx == 1) || (info.edge_r && lx == 14);
        let moss_side = (info.edge_l && lx <= 3) || (info.edge_r && lx >= 12);
        let wl = wx as f32;

        // Rows 4–6: the dark riser, the vertical front face of the step.
        if sr >= 4 {
            let mut c = rp.riser;
            match p.kind {
                RampKind::Snow => {
                    // Snow lip hanging over the nose in smooth lobes.
                    if sr == 4 && value1(self.ramp_seed ^ 0x57, wl / 5.0 + step as f32 * 2.1) > 0.38 {
                        c = rp.tread_hi;
                    }
                }
                RampKind::Wood => {
                    // Plank end seam continues down the riser as one coherent line.
                    if (wx + step * 4).rem_euclid(p.joint_w) == 0 {
                        c = if sr == 4 {
                            rp.edge
                        } else {
                            mix(rp.riser, rp.outline, 0.45)
                        };
                    }
                }
                RampKind::Block => {
                    // Cut blocks: one seam on each interior cell boundary.
                    if (wx & 15) == 0 && !info.edge_l && sr <= 5 {
                        c = if sr == 4 {
                            rp.edge
                        } else {
                            mix(rp.riser, rp.outline, 0.45)
                        };
                    }
                }
                RampKind::Moss => {
                    if moss_side && value1(self.ramp_seed ^ 0x79, wl / 7.0 + step as f32 * 1.7) > 0.05 {
                        c = rp.accent;
                    }
                }
                _ => {}
            }
            return c;
        }

        // Rows 0–3: the sunlit tread — 2 px bright nosing (rows 0–1) over a 2 px flat
        // body (rows 2–3). The nosing stays continuous; style seams cut only the body.
        let mut c = if sr <= 1 { rp.tread_hi } else { rp.tread };
        if side && sr <= 3 {
            c = rp.tread_hi; // 1 px side-check highlight inside the outline
        }
        match p.kind {
            RampKind::Stone => {}
            RampKind::Wood => {
                // Plank seams every 10 px: a soft gap in the bright nosing, a dark cut
                // through the body.
                if (wx + step * 4).rem_euclid(p.joint_w) == 0 {
                    c = if sr <= 1 {
                        mix(rp.tread_hi, rp.tread, 0.65)
                    } else {
                        rp.edge
                    };
                }
            }
            RampKind::Block => {
                // Block seams on interior 16 px cell boundaries only.
                if (wx & 15) == 0 && !info.edge_l {
                    c = if sr <= 1 {
                        mix(rp.tread_hi, rp.tread, 0.55)
                    } else {
                        rp.edge
                    };
                }
            }
            RampKind::Root => {
                // One wavy root band crosses the tread in coherent stretches.
                let seg = value1(self.ramp_seed ^ 0x34, wl / 9.0 + step as f32 * 2.7 + 4.0);
                if seg > 0.05 {
                    let wob = value1(self.ramp_seed ^ 0x33, wl / 6.5 + step as f32 * 1.9);
                    let rr = 2 + if wob > 0.0 { 1 } else { 0 };
                    if sr == rr {
                        c = rp.edge;
                    } else if rr == 2 && sr == 3 {
                        c = rp.riser;
                    }
                }
            }
            RampKind::Snow => {}
            RampKind::Moss => {
                // Moss mats on the ramp sides in smooth lobes.
                if moss_side && value1(self.ramp_seed ^ 0x77, wl / 7.0 + step as f32 * 1.9 + 0.5) > 0.0
                {
                    c = rp.accent;
                }
            }
        }
        c
    }
}

/// 3D hash forwarded to the crate hash (kept local so the painter's hashing choices are
/// obvious at the call site).
#[inline]
fn hash3_local(seed: u64, x: i32, y: i32, z: i32) -> u64 {
    crate::hash::hash3(seed, x, y, z)
}

/// Paint a chunk from its padded cell context. Returns 256×256 RGBA, fully opaque.
pub(crate) fn paint_chunk(engine: &TerrainEngine, ctx: &ChunkContext) -> Vec<u8> {
    let s = engine.seeds();
    // Seeds kept alive for the shared schedule though the clean painter no longer uses
    // them: `paint` was the old 2×2 grain seed, `details` the removed ground stamps.
    let _ = (s.paint, s.details);
    let px0 = ctx.chunk_x0 * CELL_PX;
    let py0 = ctx.chunk_y0 * CELL_PX;
    let infos = build_infos(ctx);
    let g = build_ground_maps(engine, px0, py0, &infos);
    let painter = Painter {
        fringe_seed: s.fringe,
        strata_seed: s.strata,
        lip_seed: s.lip,
        ramp_seed: s.ramp_grain,
        infos,
        g,
    };

    let mut buf = vec![0u8; (CHUNK_PX * CHUNK_PX * 4) as usize];
    for py in 0..CHUNK_PX {
        for px in 0..CHUNK_PX {
            let info = &painter.infos[((py >> 4) * CHUNK_CELLS + (px >> 4)) as usize];
            let wx = px0 + px;
            let wy = py0 + py;
            let rgb = match info.cell.kind {
                CellKind::Ground => painter.ground_pixel(info, wx, wy, px, py),
                CellKind::Face => painter.face_pixel(info, wx, wy, px),
                CellKind::Ramp => painter.ramp_pixel(info, wx, wy, px),
            };
            let o = ((py * CHUNK_PX + px) * 4) as usize;
            buf[o] = rgb[0];
            buf[o + 1] = rgb[1];
            buf[o + 2] = rgb[2];
            buf[o + 3] = 255;
        }
    }
    buf
}
