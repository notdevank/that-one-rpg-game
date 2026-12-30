//! The chunk painter: turns cells into a 256×256 RGBA Pixel Crawler-style pixel-art texture.
//!
//! Look (v4 "Pixel Crawler" direction, 2026-12-26): the ground is built from the actual
//! **Pixel Crawler Free Pack** (by Anokolisa) floor tiles embedded in [`crate::pack`]
//! — bright saturated classic 16-bit fills with subtle 16 px patch variation, packed
//! blob transition tiles where biomes meet, and per-biome grading of the pack pixels so
//! the pack's nature props (trees, bushes, flowers) sit on ground made for them.
//! Cliffs and ramps stay procedural (the pack has no outdoor cliffs) and are restyled
//! to match: crisp faceted planes, warm-umber 1 px outlines, bright pack-like rock and
//! earth colours, pack-green grass ledges.
//!
//! Every pixel is a pure function of `(seed, world pixel, padded cell context)`: tiles
//! are addressed by world-aligned 16 px cell coordinates, so adjacent chunks always
//! line up seamlessly. There is no runtime file I/O (the pack sheet is embedded as
//! raw RGBA in [`crate::pack`]), no per-pixel hash salt, no ditherting.
//!
//! Rendering order:
//! 1. **Ground — pack fills** (per pixel). Each ground cell samples one 16 px flat fill
//!    tile from its biome's pack material (grass / clay / snow / sand), graded by the
//!    biome's integer tint (meadow exact pack grass, autumn warm amber, taiga cool
//!    teal, marsh dark olive-teal, savanna golden clay, rainforest deep green,
//!    highland cool grey-olive, snowy pack snow, desert pack sand). A slow perlin
//!    tone field (plus per-cell jitter) selects a bright / mid / deep shade factor per
//!    16 px cell, and the fill variant per cell is hashed — the pack's own tiled grass
//!    variation from its village mockup.
//! 2. **Biome borders — pack blob transition tiles.** A cell draws a ragged edge when
//!    its E, SE or S neighbour is a different ground biome (single-sided, so the
//!    north/west cell of each boundary draws it): the 5×5 blob template of its own
//!    material supplies the tile (edge / corner / notch), opaque pixels are the tile's
//!    own pack pixels (graded + tone-shaded), transparent pixels are filled with the
//!    differing neighbour's graded fill (per-pixel E/SE/S choice). Sunbaked Desert
//!    cells never draw transitions so the live sand overlay's interior guarantee holds.
//! 3. **Ledges** (per pixel, all ground biomes): crisp 1–2 px warm lip (pack pixels
//!    multiplied by 1.17 / 1.06) on the high side of N/W/E steps and flat 3-step
//!    darkened shadows (×0.74 / 0.84 / 0.91) on the low side / under cliffs and ramps.
//! 4. **Cliffs** (per pixel): 1–3 strata (one chunky facet band on short faces, up to
//!    three on tall runs / sandstone) with stepped wavy boundaries and 1 px warm-umber
//!    contour lines, chunky 45° facets shaded hi/mid/shadow with a lit top row and
//!    shaded bottom row, a bright 2–3 px grass/snow lip overhang, hanging vines /
//!    roots / icicles, 1 px outline at run ends and foot.
//! 5. **Ramps** (per pixel): 8 px stairs — bright tread top row + 3 rows of tread body
//!    (style seams: wood planks / stone blocks / moss mats / snow overhang / root
//!    bands), shaded tread front row, riser, deep riser foot and 1 px umber contour
//!    per step, plus side-check shading and run-end outlines.
//! 6. **Sunbaked Desert**: ground pixels use the shared `sand::dune_tone` rule mapped
//!    to pack sand tiles shaded by [`pack::DUNE_K8`] (`pack::sand_pixel`); the same
//!    function paints the live `sand::render_sand_overlay`, so both agree at rest.

use crate::biome::{Biome, CliffSkin, RampStyle, Rgb, biome_def};
use crate::fields::ChunkContext;
use crate::hash::hash2;
use crate::noise::value1;
use crate::pack;
use crate::sand::{DuneBase, DuneField, dune_tone};
use crate::*;
use crate::{CellKind, TerrainEngine};

const SHADOW_ROWS: i32 = 3;
const LIP_ROWS: i32 = 2;

/// Crisp shade factors (×256) for ledge shadows (`d = 1` deepest) and lips (`d = 1`
/// outermost/brightest).
const SHADOW_K8: [u32; 4] = [0, 190, 214, 234];
const LIP_K8: [u32; 3] = [0, 286, 262];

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
    /// Ground border mask: bit 0 = E neighbour is a different ground biome, bit 1 = SE,
    /// bit 2 = S. Only the north/west cell of a boundary carries a transition.
    mask3: u8,
    /// Ground transition template variant (0/1).
    tpl: u8,
    /// Ground transition template tile `(col, row)` in the embedded pack sheet, or
    /// `(-1, -1)` when this cell uses a plain fill.
    trans: [i32; 2],
    /// Biomes of the E, SE and S neighbours (valid when the matching mask bit is set).
    nb: [u8; 3],
    /// Ground tone level (0 bright, 1 mid, 2 deep) for pack fill shading.
    tone: u8,
    /// Ground fill-tile variant index.
    variant: u8,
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

/// Build the per-cell paint table from the padded chunk context.
fn build_infos(ctx: &ChunkContext, paint_seed: u64) -> Vec<CellPaint> {
    let x0 = ctx.chunk_x0;
    let y0 = ctx.chunk_y0;
    let desert = Biome::SunbakedDesert.index() as u8;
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
                mask3: 0,
                tpl: 0,
                trans: [-1, -1],
                nb: [NONE_NB; 3],
                tone: 0,
                variant: 0,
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
                    let own_b = cell.biome;
                    let mut mask3 = 0u8;
                    if e.kind == CellKind::Ground && e.biome != own_b {
                        mask3 |= 1;
                        info.nb[0] = e.biome.index() as u8;
                    }
                    let se = ctx.cell(x + 1, y + 1);
                    if se.kind == CellKind::Ground && se.biome != own_b {
                        mask3 |= 2;
                        info.nb[1] = se.biome.index() as u8;
                    }
                    if s.kind == CellKind::Ground && s.biome != own_b {
                        mask3 |= 4;
                        info.nb[2] = s.biome.index() as u8;
                    }
                    // Sunbaked Desert cells never draw transition tiles: the live sand
                    // overlay owns their interior and keeps it `sand_pixel` on `draw`.
                    if own_b.index() as u8 != desert && mask3 != 0 {
                        let mat = pack::material(info.biome);
                        let h = hash2(paint_seed ^ 0x5452_414E, x, y);
                        let tpl = (h & 1) as u8;
                        if let Some((tc, tr)) = pack::trans_tile(mat, tpl, mask3) {
                            info.mask3 = mask3;
                            info.tpl = tpl;
                            info.trans = [tc, tr];
                        }
                    }
                    if info.biome != desert {
                        info.tone = pack::tone_level(x, y);
                        info.variant = pack::fill_variant(pack::material(info.biome), x, y);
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

struct Painter {
    strata_seed: u64,
    lip_seed: u64,
    desert: u8,
    infos: Vec<CellPaint>,
    /// Dune tone map for the whole chunk (empty when the chunk has no desert ground
    /// and no transition showing desert fill).
    dune_tones: Vec<u8>,
}

impl Painter {
    // ------------------------------------------------------------------ ground

    /// Pack fill pixel for `biome` at world pixel `(wx, wy)` (graded + tone-shaded),
    /// or dune-shaded pack sand when `biome` is Sunbaked Desert.
    #[inline]
    fn fill_biome_pixel(&self, biome: u8, wx: i32, wy: i32, px: i32, py: i32) -> Rgb {
        if biome == self.desert {
            let tone = self.dune_tones[(py * CHUNK_PX + px) as usize];
            pack::sand_pixel(tone, wx, wy)
        } else {
            let cx = wx.div_euclid(CELL_PX);
            let cy = wy.div_euclid(CELL_PX);
            let mat = pack::material(biome);
            let tone = pack::tone_level(cx, cy);
            let variant = pack::fill_variant_at(mat, cx, cy);
            pack::fill_pixel(biome, wx, wy, tone, variant)
        }
    }

    /// Which differing neighbour fills a transparent pixel of a transition tile:
    /// bottom-right corner takes SE when it differs, right band takes E, bottom band
    /// takes S (diagonal split at `ly > lx` for E+S corners).
    #[inline]
    fn pick_nb(&self, info: &CellPaint, lx: i32, ly: i32) -> u8 {
        let e = info.mask3 & 1 != 0;
        let se = info.mask3 & 2 != 0;
        let s = info.mask3 & 4 != 0;
        if lx >= 10 && ly >= 10 && se {
            return info.nb[1];
        }
        if e && s {
            return if ly > lx { info.nb[2] } else { info.nb[0] };
        }
        if e {
            info.nb[0]
        } else if s {
            info.nb[2]
        } else {
            info.nb[1]
        }
    }

    fn ground_pixel(&self, info: &CellPaint, wx: i32, wy: i32, px: i32, py: i32) -> Rgb {
        let lx = px & 15;
        let ly = py & 15;
        let mut col: Rgb;
        if info.biome == self.desert {
            col = pack::sand_pixel(self.dune_tones[(py * CHUNK_PX + px) as usize], wx, wy);
        } else if info.trans[0] >= 0 {
            let (tc, tr) = (info.trans[0], info.trans[1]);
            if pack::tile_alpha(tc, tr, lx, ly) >= 128 {
                let raw = pack::tile_rgb(tc, tr, lx, ly);
                col = pack::shade(
                    pack::grade(info.biome, raw),
                    pack::SHADE_K8[(info.tone as usize).min(2)],
                );
            } else {
                let nb = self.pick_nb(info, lx, ly);
                col = self.fill_biome_pixel(nb, wx, wy, px, py);
            }
        } else {
            col = pack::fill_pixel(info.biome, wx, wy, info.tone, info.variant);
        }

        // ---- ledge / contact shadows: flat 3-step darkening, no dither ----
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
            col = pack::shade(col, SHADOW_K8[sh_d.min(3) as usize]);
        }

        // ---- crisp warm lips on the high side of ledges (N/W 2 px, E 1 px) ----
        let lip_d = if f & F_N_LIP != 0 && ly < LIP_ROWS {
            Some(ly + 1)
        } else if f & F_W_LIP != 0 && lx < LIP_ROWS {
            Some(lx + 1)
        } else if f & F_E_LIP != 0 && lx >= 15 {
            Some(1)
        } else {
            None
        };
        if let Some(d) = lip_d {
            col = pack::shade(col, LIP_K8[d.min(2) as usize]);
        }
        col
    }

    // ------------------------------------------------------------------ cliffs

    /// Pixel Crawler cliff face: 2–3 faceted strata, 1 px warm-umber contours, bright
    /// sunlit top-left facets and shaded lower-right facets, grass/snow lip overhang,
    /// hanging vines / roots / icicles, 1 px outline at run ends and foot.
    fn face_pixel(&self, info: &CellPaint, wx: i32, wy: i32, px: i32) -> Rgb {
        let def = biome_def(Biome::from_index(info.biome as usize));
        let c = &def.cliff;
        let lx = px & 15;
        let face_top = info.face_top;
        let band_h = info.face_depth as i32 * CELL_PX;
        let by = wy - (face_top + 1) * CELL_PX;

        // 1 px outline at run ends.
        if (lx == 0 && info.edge_l) || (lx == 15 && info.edge_r) {
            return c.outline;
        }

        // Ragged upper-material lip overhang: 2–3 px of grass / earth / snow sod.
        let lip_wave = value1(self.lip_seed ^ 0x11, wx as f32 / 9.0 + 0.3);
        let lip_h = 2 + i32::from(lip_wave > 0.25);
        if by < lip_h {
            return match by {
                0 => c.lip_hi,
                1 => c.lip_mid,
                _ => c.lip_shadow,
            };
        }

        // Foot: 1 px outline + dark contact row at the bottom of the whole run.
        if by >= band_h - 1 {
            return c.outline;
        }

        // Strata: 1 chunky facet band on short faces (< 1.5 cells), 2 on medium
        // runs, 3 on tall runs (≥ 3 cells) or thin-bedded sandstone.
        let n_strata = if band_h >= 44 {
            3
        } else if band_h >= 22 {
            2
        } else {
            1
        };
        let wob = |k: u64| -> i32 {
            let v = value1(self.strata_seed ^ k, wx as f32 / 12.0 + 0.4);
            ((v * 2.0).round() as i32) * 2
        };
        let top = lip_h + 1;
        let body_h = (band_h - 1 - top).max(1);
        let (mut y0, mut y1, s_idx) = if n_strata == 1 {
            (top, band_h - 1, 0)
        } else if n_strata == 2 {
            let b = (top + body_h / 2 + wob(0x21)).clamp(top + 3, band_h - 4);
            if by < b {
                (top, b, 0)
            } else {
                (b, band_h - 1, 1)
            }
        } else {
            let b1 = (top + body_h / 3 + wob(0x21)).clamp(top + 3, band_h - 8);
            let b2 = (top + body_h * 2 / 3 + wob(0x37)).clamp(b1 + 3, band_h - 4);
            if by < b1 {
                (top, b1, 0)
            } else if by < b2 {
                (b1, b2, 1)
            } else {
                (b2, band_h - 1, 2)
            }
        };
        if y0 < top {
            y0 = top;
        }
        if y1 > band_h - 1 {
            y1 = band_h - 1;
        }
        let y_in = by - y0;
        let sh = (y1 - y0).max(1);

        // 1 px warm-umber contour between strata.
        if y_in == 0 && s_idx > 0 {
            return c.outline;
        }

        // Chunky diagonal facets (45°-ish planes) shaded hi / mid / shadow.
        let u = (wx + by).div_euclid(8);
        let v = (wx - by).div_euclid(7);
        let fh = hash2(self.strata_seed ^ 0xFAC3_0000 ^ ((s_idx as u64) << 8), u, v);
        let f = (fh % 100) as i32;
        let frac = y_in * 4 / sh;
        let mut tone: i32 = if f < 34 {
            2 // lit facet
        } else if f < 70 {
            1 // mid facet
        } else {
            0 // shadow facet
        };
        if frac == 0 {
            tone += 1;
        } else if frac == 3 {
            tone -= 1;
        }
        let mut col: Rgb = if tone <= 0 {
            c.shadow
        } else if tone == 1 {
            c.mid
        } else {
            c.hi
        };

        // Bright cap row on the sunlit top edge of each stratum (left-biased).
        if y_in == 1 && f < 58 && (wx & 1) == 0 {
            col = c.hi;
        }

        // Hanging vines / roots / icicles from the top lip (a few columns per run).
        let hv = hash2(self.strata_seed ^ 0x91, wx.div_euclid(3), face_top);
        if hv % 11 == 0 {
            let len = 3 + ((hv >> 8) % 5) as i32;
            if by >= lip_h && by < lip_h + len {
                col = if (by & 1) == 0 { c.vine } else { c.vine_hi };
                if by == lip_h + len - 1 && !matches!(def.skin, CliffSkin::SnowSlate) {
                    col = c.vine_hi;
                }
            }
        }

        // Small grass / moss tufts on ledges of some strata (pack-green accent).
        let tuft_x = hash2(self.strata_seed ^ 0x3C, wx.div_euclid(5), s_idx as i32);
        if y_in == 1 && tuft_x % 4 == 0 && !matches!(def.skin, CliffSkin::Sandstone) {
            col = c.lip_shadow;
        }
        col
    }

    // ------------------------------------------------------------------ ramps

    /// Pixel Crawler stairs: 8 px steps with a bright top row, tread body + style
    /// seams, shaded front edge, riser, deep riser foot and 1 px umber contour per
    /// step; side-check shading and run-end outlines.
    fn ramp_pixel(&self, info: &CellPaint, wx: i32, wy: i32, px: i32) -> Rgb {
        let cell = &info.cell;
        let def = biome_def(Biome::from_index(info.biome as usize));
        let rc = &def.ramp;
        let lx = px & 15;
        let by = wy - (cell.band_top_y + 1) * CELL_PX;

        if (lx == 0 && info.edge_l) || (lx == 15 && info.edge_r) {
            return rc.outline;
        }

        let sr = by & 7; // 0..=7 inside one 8 px step
        let step = by >> 3;
        if sr >= 7 {
            return rc.outline;
        }

        let style = def.ramp_style;
        let wood = matches!(style, RampStyle::Wood | RampStyle::PeatPlank);
        let block = matches!(style, RampStyle::SandstoneBlock | RampStyle::GraniteStone);
        let mossy = matches!(style, RampStyle::MossStone);
        let snowy = matches!(style, RampStyle::FrozenStone);
        let rooty = matches!(style, RampStyle::RootEarth);

        // Vertical seams: wood planks every 6 px, stone blocks every 8 px, moss mats 5 px.
        let seam_x = if wood {
            (wx + step * 3).rem_euclid(6) == 0
        } else if block {
            (wx + (step & 1) * 4).rem_euclid(8) == 0
        } else if mossy {
            (wx + step * 2).rem_euclid(5) == 0
        } else {
            false
        };

        let mut col: Rgb = match sr {
            0 => rc.tread_hi,
            1 | 2 => {
                if seam_x {
                    rc.edge
                } else {
                    rc.tread
                }
            }
            3 => {
                if seam_x {
                    rc.edge
                } else if (wood || block) && (wx + step * 5).rem_euclid(7) == 2 {
                    rc.accent
                } else {
                    rc.tread
                }
            }
            4 => {
                if seam_x {
                    rc.riser
                } else {
                    rc.edge
                }
            }
            5 => {
                if snowy && (wx + step * 3).rem_euclid(9) < 2 {
                    rc.tread_hi
                } else if mossy && (wx + step * 2).rem_euclid(7) < 2 {
                    rc.accent
                } else {
                    rc.riser
                }
            }
            _ => rc.edge,
        };

        // Wavy root bands across the tread.
        if rooty && sr <= 3 && (wx + step * 2 + sr).rem_euclid(9) < 2 {
            col = rc.edge;
        }

        // Side checks: a lit top row and shaded body along the stair's open sides.
        if (info.edge_l && lx == 1) || (info.edge_r && lx == 14) {
            col = match sr {
                0 => rc.tread_hi,
                1..=3 => rc.edge,
                4 => rc.tread,
                _ => rc.edge,
            };
        }
        col
    }
}

/// Precompute the dune-shaded tone for every pixel of a chunk that contains (or borders
/// through a transition) Sunbaked Desert ground. Heights are sampled once per pixel
/// on a 2 px padded grid (260×260) and shaded with the same ±2 px gradient +
/// `dune_tone` rule the live overlay uses, so baked and live sand agree exactly at rest.
fn build_dune_tones(engine: &TerrainEngine, px0: i32, py0: i32) -> Vec<u8> {
    let pad = 2i32;
    let n = (CHUNK_PX + 2 * pad) as usize;
    let field = DuneField::new(engine.seed());
    let lattice = DuneBase::new(
        &field,
        px0 - pad,
        py0 - pad,
        px0 + CHUNK_PX + pad - 1,
        py0 + CHUNK_PX + pad - 1,
    );
    let mut heights = vec![0.0f32; n * n];
    for j in 0..(CHUNK_PX + 2 * pad) {
        let wy = py0 + j - pad;
        for i in 0..(CHUNK_PX + 2 * pad) {
            let wx = px0 + i - pad;
            heights[j as usize * n + i as usize] = lattice.sample(wx, wy);
        }
    }
    let mut tones = vec![0u8; (CHUNK_PX * CHUNK_PX) as usize];
    for py in 0..CHUNK_PX {
        for px in 0..CHUNK_PX {
            let i = (py as usize + pad as usize) * n + (px as usize + pad as usize);
            let h = heights[i];
            let dx = (heights[i + 2] - heights[i - 2]) * 0.25;
            let dy = (heights[i + 2 * n] - heights[i - 2 * n]) * 0.25;
            tones[(py * CHUNK_PX + px) as usize] = dune_tone(h, dx, dy);
        }
    }
    tones
}

/// Paint a chunk from its padded cell context. Returns 256×256 RGBA, fully opaque.
pub(crate) fn paint_chunk(engine: &TerrainEngine, ctx: &ChunkContext) -> Vec<u8> {
    let s = engine.seeds();
    let px0 = ctx.chunk_x0 * CELL_PX;
    let py0 = ctx.chunk_y0 * CELL_PX;
    let infos = build_infos(ctx, s.paint);
    let desert = Biome::SunbakedDesert.index() as u8;
    let has_desert = infos.iter().any(|i| {
        (i.cell.kind == CellKind::Ground && i.biome == desert)
            || (i.mask3 != 0 && i.nb.iter().any(|&b| b == desert))
    });
    let dune_tones = if has_desert {
        build_dune_tones(engine, px0, py0)
    } else {
        Vec::new()
    };
    // Seeds kept in `Seeds` for data stability; the pack-tile painter no longer uses
    // the painterly cluster/fringe/detail fields.
    let _ = (s.cluster_big, s.cluster_mid, s.fringe, s.details, s.ramp_grain);
    let painter = Painter {
        strata_seed: s.strata,
        lip_seed: s.lip,
        desert,
        infos,
        dune_tones,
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
