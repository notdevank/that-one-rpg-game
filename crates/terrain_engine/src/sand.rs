//! Procedural desert sand physics.
//!
//! Three deterministic, `std`-only pieces that the Bevy terrain adapter and the static
//! preview tools share:
//!
//! * [`DuneField`] — a seeded procedural dune height field (asymmetric windward / slip
//!   faces, curved crests, large dunes plus secondary dunelets and interdune basins).
//!   The same pure function paints the baked desert ground and seeds the live sim.
//! * [`SandSim`] — a local world-space 1 px heightfield over the desert cells. Wind
//!   transport (erosion on exposed windward faces, downwind deposition), avalanche
//!   relaxation at the angle of repose, footprint stamping (carved heel/ball + displaced
//!   rim + compaction) and slow granular creep/refill. Sand volume is conserved by
//!   transport, avalanche and creep; stamping only removes the compacted volume.
//! * [`SandParticles`] — wind-blown saltating grains (hop, drag, gravity, bounce) and
//!   one-shot footstep / landing kicks, rendered as 1 px pixel-art grains.
//!
//! `render_sand_overlay` turns the sim into a world-aligned RGBA overlay texture: dune
//! ramp colours on the interior of desert ground cells, transparent on cliff / ledge /
//! border fringes so the baked terrain detail stays on top, then airborne grains.

use crate::biome::{Biome, Rgb, biome_def};
use crate::hash::{SplitMix64, hash2};
use crate::noise::{fbm, perlin2};
use crate::{CELL_PX, Cell, CellKind, TerrainEngine};

/// Fixed simulation tick, seconds (15 Hz — pixel-art sand does not need 60 Hz physics).
pub const SAND_STEP: f32 = 1.0 / 15.0;
/// Hard cap on airborne grains (ambient wind + kicks).
pub const GRAIN_CAP: usize = 220;
/// Default target for ambient wind grains in a full desert view.
pub const AMBIENT_GRAIN_TARGET: usize = 160;
/// Longest a footprint is tracked for life-cycle stats, seconds.
pub const FOOTPRINT_TTL: f32 = 20.0;
/// How many footprints are kept in the life-cycle list.
pub const FOOTPRINT_MAX: usize = 96;

const UPWIND_PROBE_PX: f32 = 5.0;
const HOP_PX: f32 = 7.0;
/// Per-second erosion strength as a fraction of the exposed windward slope.
const TRANSPORT_RATE: f32 = 0.16;
/// Height difference (px) per px run at which sand avalanches.
const REPOSE: f32 = 1.30;
const AVALANCHE_RATE: f32 = 0.12;
const AVALANCHE_PASSES: usize = 6;
const CREEP_RATE: f32 = 0.85;
const COMPACT_DECAY: f32 = 0.16;
const FOOTPRINT_FLOOR_DEPTH: f32 = 3.4;

/// Airborne grain colours (bright glint, warm body, darker shadowed grain).
pub const GRAIN_COLORS: [Rgb; 3] = [[255, 246, 208], [246, 212, 146], [188, 126, 78]];

/// Ground ramp used by both the baked chunk painter and the live overlay (through the
/// desert biome definition, so the palette stays a single source of truth).
#[inline]
pub fn sand_palette() -> [Rgb; 4] {
    biome_def(Biome::SunbakedDesert).ground
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Asymmetric dune profile in `0..=1` for `phase`. The windward side rises as a convex
/// ramp to a crisp crest; the lee (slip) face drops away steeply then flattens at the
/// trough. `windward` is the fraction of the wavelength before the crest.
#[inline]
fn dune_wave(phase: f32, windward: f32) -> f32 {
    let f = phase - phase.floor();
    if f < windward {
        (f / windward).powf(1.32)
    } else {
        let t = (f - windward) / (1.0 - windward);
        (1.0 - t).powf(1.65)
    }
}

/// Seeded procedural dune height field. Pure function of `(world_seed, x, y)` in world
/// pixels (x right, y down).
#[derive(Clone, Debug)]
pub struct DuneField {
    seed: u64,
    seed_warp: u64,
    seed_warp2: u64,
    seed_ridge: u64,
    seed_gap: u64,
    seed_detail: u64,
    seed_wind: u64,
    wind: [f32; 2],
    wind_phase: f32,
    wave_len: f32,
    sub_len: f32,
    warp_amp: f32,
    bow_amp: f32,
    crest_frac: f32,
}

impl DuneField {
    pub fn new(world_seed: u64) -> Self {
        let mut rng = SplitMix64::new(world_seed ^ 0xD00D_5A4D_0001_9E37);
        let seed_warp = rng.next_u64();
        let seed_warp2 = rng.next_u64();
        let seed_ridge = rng.next_u64();
        let seed_gap = rng.next_u64();
        let seed_detail = rng.next_u64();
        let seed_wind = rng.next_u64();
        // Wind blows generally east and slightly south (y DOWN), 10°..42°.
        let angle = 10.0_f32.to_radians() + rng.next_f32() * 32.0_f32.to_radians();
        let wind = [angle.cos(), angle.sin()];
        let wind_phase = rng.next_f32() * std::f32::consts::TAU;
        let wave_len = 136.0 + rng.next_f32() * 46.0;
        let sub_len = wave_len * (0.36 + rng.next_f32() * 0.10);
        let warp_amp = 30.0 + rng.next_f32() * 28.0;
        let bow_amp = 12.0 + rng.next_f32() * 22.0;
        let crest_frac = 0.70 + rng.next_f32() * 0.10;
        Self {
            seed: world_seed,
            seed_warp,
            seed_warp2,
            seed_ridge,
            seed_gap,
            seed_detail,
            seed_wind,
            wind,
            wind_phase,
            wave_len,
            sub_len,
            warp_amp,
            bow_amp,
            crest_frac,
        }
    }

    #[inline]
    pub fn world_seed(&self) -> u64 {
        self.seed
    }

    /// Unit wind direction in world pixels (x right, y DOWN).
    #[inline]
    pub fn wind(&self) -> [f32; 2] {
        self.wind
    }

    /// Slowly varying wind strength in about `0.52..=1.0`.
    #[inline]
    pub fn wind_strength(&self, time: f32) -> f32 {
        let a = (time * 0.53 + self.wind_phase).sin();
        let salt = (self.seed_wind & 0xFFFF) as f32 * (1.0 / 65536.0) * std::f32::consts::TAU;
        let b = (time * 1.19 + self.wind_phase * 1.7 + salt + 0.9).sin();
        (0.76 + 0.16 * a + 0.08 * b).clamp(0.50, 1.0)
    }

    /// Live procedural dune height in pixels (`0..≈21`) at world pixel `(x, y)`.
    pub fn height(&self, x: f32, y: f32) -> f32 {
        let [wx, wy] = self.wind;
        let u = x * wx + y * wy;
        let v = -x * wy + y * wx;

        // Smooth warp: big bowing crescents plus medium waviness. Each seed owns its
        // wavelength, crest curvature, warp amplitude and windward/lee split.
        let w_big = fbm(self.seed_warp, u / 340.0 + 4.7, v / 190.0 - 2.3, 2, 0.5);
        let w_mid = perlin2(self.seed_warp2, u / 118.0 - 7.1, v / 76.0 + 3.9);
        let bow = (v / 165.0 + w_big * 1.35 + 0.7).sin();
        let u_bend = u + w_big * self.warp_amp + w_mid * 10.0 + bow * self.bow_amp;
        let v_bend = v + w_mid * 24.0 + w_big * 20.0;

        // Primary dunes, gated by smooth interdune gaps / amplitude lobes.
        let phase_a = u_bend / self.wave_len + 0.012 * v_bend;
        let a = dune_wave(phase_a, self.crest_frac);
        let amp_n = 0.5 + 0.5 * fbm(self.seed_ridge, u / 430.0 - 5.2, v / 205.0 + 8.4, 2, 0.5);
        let amp_a = 0.30 + 0.70 * smoothstep(0.08, 0.78, amp_n);
        let gap_n = 0.5 + 0.5 * fbm(self.seed_gap, u / 300.0 + 11.3, v / 168.0 - 6.4, 2, 0.5);
        let gap = smoothstep(0.10, 0.58, gap_n);
        let big = a * amp_a * (0.20 + 0.80 * gap);

        // Secondary dunelets: same wind direction, gently bowed, 2–3 px tall. They
        // add bands inside the big windward faces without the chaotic phase noise
        // that used to fold into vertical curtains.
        let phase_b = u_bend / self.sub_len
            + 0.16 * (v_bend / (self.sub_len * 2.1) + (self.seed_detail & 0xFF) as f32 * 0.037).sin()
            + 0.41;
        let b = dune_wave(phase_b, 0.72);
        let amp_b = 0.36 + 0.34 * (0.5 + 0.5 * w_big);
        let med = b * amp_b * smoothstep(0.02, 0.45, gap_n);

        // Broad gentle swell so even interdune basins are not dead flat.
        let swell = 0.9 + 0.9 * fbm(self.seed_ridge ^ 0x9E37_79B9, u / 620.0 + 2.0, v / 430.0 - 3.0, 2, 0.5);
        (15.5 * big + 2.7 * med + swell).max(0.0)
    }

    /// Central-difference gradient `(dh/dx, dh/dy)` at a world pixel.
    pub fn gradient(&self, x: f32, y: f32) -> (f32, f32) {
        let dx = (self.height(x + 1.0, y) - self.height(x - 1.0, y)) * 0.5;
        let dy = (self.height(x, y + 1.0) - self.height(x, y - 1.0)) * 0.5;
        (dx, dy)
    }

    /// Shaded cel tone (index into [`sand_palette`]) at a world pixel.
    #[inline]
    pub fn tone_at(&self, x: i32, y: i32) -> u8 {
        let fx = x as f32;
        let fy = y as f32;
        let h = self.height(fx, fy);
        let dx = (self.height(fx + 1.0, fy) - self.height(fx - 1.0, fy)) * 0.5;
        let dy = (self.height(fx, fy + 1.0) - self.height(fx, fy - 1.0)) * 0.5;
        dune_tone(h, dx, dy)
    }

    /// Palette colour for the dune at a world pixel.
    #[inline]
    pub fn color_at(&self, x: i32, y: i32) -> Rgb {
        sand_palette()[self.tone_at(x, y) as usize]
    }
}

/// Shared dune cel-shading rule: top-left sun, so slopes rising toward +x / +y (facing
/// the upper-left light) lighten, slip faces fall into shade, and height lifts the crest.
/// The thresholds give 4 flat tone bands (deep shade → base → light → crest highlight).
#[inline]
pub fn dune_tone(height_px: f32, dhdx: f32, dhdy: f32) -> u8 {
    let v = dhdx + dhdy + height_px * 0.012;
    if v > 0.30 {
        3
    } else if v > 0.10 {
        2
    } else if v > -0.17 {
        1
    } else {
        0
    }
}

/// Dune tone with compacted-sand darkening (footprints read one tone darker).
#[inline]
pub fn dune_tone_compacted(height_px: f32, dhdx: f32, dhdy: f32, compact: f32) -> u8 {
    let mut tone = dune_tone(height_px, dhdx, dhdy);
    if compact > 0.60 {
        tone = 0;
    } else if compact > 0.30 {
        tone = tone.min(1);
    }
    tone
}

// ============================================================================
// Sand region (mask + baked-detail fringes)
// ============================================================================

/// Per-pixel classification of a world-aligned rectangle (origin multiple of 16 px,
/// size multiple of 16 px).
///
/// * `mask` — true on Sunbaked Desert ground cells (the sim owns these pixels).
/// * `draw` — true where the live overlay may paint dune shading. False on the 1–5 px
///   strips that the baked painter uses for ledge lips, cool shadows, cliff contacts and
///   biome-border tongues, so those details always stay on top.
#[derive(Clone, Debug)]
pub struct SandRegion {
    pub mask: Vec<bool>,
    pub draw: Vec<bool>,
}

/// Build the sand mask / overlay-safe interior for a world-aligned rectangle.
pub fn sand_region(engine: &TerrainEngine, origin_x: i32, origin_y: i32, w: i32, h: i32) -> SandRegion {
    assert!(origin_x.rem_euclid(CELL_PX) == 0 && origin_y.rem_euclid(CELL_PX) == 0);
    assert!(w > 0 && h > 0 && w.rem_euclid(CELL_PX) == 0 && h.rem_euclid(CELL_PX) == 0);
    let wu = w as usize;
    let hu = h as usize;
    let mut mask = vec![false; wu * hu];
    let mut draw = vec![false; wu * hu];
    let cw = w / CELL_PX;
    let ch = h / CELL_PX;
    let cx0 = origin_x / CELL_PX;
    let cy0 = origin_y / CELL_PX;
    let look = |cx: i32, cy: i32| -> Cell {
        let c = engine.cell(cx, cy);
        c
    };
    for ly in 0..ch {
        for lx in 0..cw {
            let cx = cx0 + lx;
            let cy = cy0 + ly;
            let own = look(cx, cy);
            if own.kind != CellKind::Ground || own.biome != Biome::SunbakedDesert {
                continue;
            }
            let west = look(cx - 1, cy);
            let east = look(cx + 1, cy);
            let north = look(cx, cy - 1);
            let south = look(cx, cy + 1);
            // Fringe widths of baked detail on each side of this cell (see paint.rs).
            let mut fringe_l = 0i32;
            if west.kind == CellKind::Ground {
                if west.level < own.level {
                    fringe_l = fringe_l.max(2);
                } else if west.level > own.level {
                    fringe_l = fringe_l.max(3);
                }
                if west.biome != own.biome {
                    fringe_l = fringe_l.max(5);
                }
            }
            let mut fringe_r = 0i32;
            if east.kind == CellKind::Ground {
                if east.level < own.level {
                    fringe_r = fringe_r.max(1);
                } else if east.level > own.level {
                    fringe_r = fringe_r.max(3);
                }
            }
            let mut fringe_t = 0i32;
            if north.kind == CellKind::Ground {
                if north.level < own.level {
                    fringe_t = fringe_t.max(2);
                }
                if north.biome != own.biome {
                    fringe_t = fringe_t.max(5);
                }
            } else if (north.kind == CellKind::Face || north.kind == CellKind::Ramp)
                && north.row == north.band_depth
            {
                fringe_t = fringe_t.max(3);
            }
            let mut fringe_b = 0i32;
            if south.kind == CellKind::Ground && south.level > own.level {
                fringe_b = fringe_b.max(3);
            }
            for py in 0..CELL_PX {
                for px in 0..CELL_PX {
                    let ix = lx * CELL_PX + px;
                    let iy = ly * CELL_PX + py;
                    let idx = iy as usize * wu + ix as usize;
                    mask[idx] = true;
                    draw[idx] = px >= fringe_l
                        && px < CELL_PX - fringe_r
                        && py >= fringe_t
                        && py < CELL_PX - fringe_b;
                }
            }
        }
    }
    SandRegion { mask, draw }
}

// ============================================================================
// Sand heightfield simulation
// ============================================================================

/// A footprint recorded by [`SandSim::stamp_footprint`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    pub x: f32,
    pub y: f32,
    pub dir: [f32; 2],
    pub side: f32,
    pub strength: f32,
    pub age: f32,
    pub ttl: f32,
}

/// Result of one footprint stamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FootprintStamp {
    /// Sand volume compacted away (px·cells), not counting displaced rim sand.
    pub removed: f32,
    /// Displaced sand added to the rim (px·cells).
    pub rim: f32,
    /// Pixel cells touched by print + rim.
    pub cells: u32,
    /// Deepest carve applied to any cell (px).
    pub depth: f32,
}

/// Local world-space sand simulation. All heights are in px above the flat ground
/// datum; `base` is the pure [`DuneField`] height, `height` the live sand surface.
#[derive(Clone, Debug)]
pub struct SandSim {
    field: DuneField,
    origin_x: i32,
    origin_y: i32,
    w: i32,
    h: i32,
    base: Vec<f32>,
    height: Vec<f32>,
    compact: Vec<f32>,
    mask: Vec<bool>,
    draw: Vec<bool>,
    delta: Vec<f32>,
    footprints: Vec<Footprint>,
    time: f32,
}

impl SandSim {
    /// Empty sim (no sand mask) over a world-aligned rectangle. Heights start at the
    /// procedural dune field so [`Self::set_all_sand`] yields a ready sand field.
    pub fn new(field: DuneField, origin_x: i32, origin_y: i32, w: i32, h: i32) -> Self {
        assert!(w > 0 && h > 0);
        let n = (w as usize) * (h as usize);
        let mut base = vec![0.0f32; n];
        for iy in 0..h {
            for ix in 0..w {
                base[iy as usize * w as usize + ix as usize] =
                    field.height((origin_x + ix) as f32, (origin_y + iy) as f32);
            }
        }
        let height = base.clone();
        Self {
            field,
            origin_x,
            origin_y,
            w,
            h,
            base,
            height,
            compact: vec![0.0; n],
            mask: vec![false; n],
            draw: vec![false; n],
            delta: vec![0.0; n],
            footprints: Vec::new(),
            time: 0.0,
        }
    }

    /// Sim for a world-aligned rectangle, masked to Sunbaked Desert ground cells.
    pub fn for_engine(engine: &TerrainEngine, origin_x: i32, origin_y: i32, w: i32, h: i32) -> Self {
        let field = DuneField::new(engine.seed());
        let mut sim = Self::new(field, origin_x, origin_y, w, h);
        let region = sand_region(engine, origin_x, origin_y, w, h);
        sim.mask = region.mask;
        sim.draw = region.draw;
        sim
    }

    /// Mark every pixel as sand and overlay-drawable (preview/test sandbox).
    pub fn set_all_sand(&mut self) {
        self.mask.fill(true);
        self.draw.fill(true);
    }

    /// Mark one pixel as sand (or not) for focused tests.
    pub fn set_sand_pixel(&mut self, ix: i32, iy: i32, sand: bool) {
        if let Some(i) = self.idx(ix, iy) {
            self.mask[i] = sand;
            self.draw[i] = sand;
        }
    }

    #[inline]
    pub fn field(&self) -> &DuneField {
        &self.field
    }

    #[inline]
    pub fn origin(&self) -> (i32, i32) {
        (self.origin_x, self.origin_y)
    }

    #[inline]
    pub fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }

    /// Seconds of simulated time.
    #[inline]
    pub fn time(&self) -> f32 {
        self.time
    }

    #[inline]
    pub fn idx(&self, ix: i32, iy: i32) -> Option<usize> {
        if ix < 0 || iy < 0 || ix >= self.w || iy >= self.h {
            None
        } else {
            Some(iy as usize * self.w as usize + ix as usize)
        }
    }

    #[inline]
    pub fn mask_at(&self, ix: i32, iy: i32) -> bool {
        self.idx(ix, iy).is_some_and(|i| self.mask[i])
    }

    #[inline]
    pub fn draw_at(&self, ix: i32, iy: i32) -> bool {
        self.idx(ix, iy).is_some_and(|i| self.draw[i])
    }

    #[inline]
    pub fn base_at(&self, ix: i32, iy: i32) -> f32 {
        self.idx(ix, iy).map_or(0.0, |i| self.base[i])
    }

    #[inline]
    pub fn height_at(&self, ix: i32, iy: i32) -> f32 {
        self.idx(ix, iy).map_or(0.0, |i| self.height[i])
    }

    #[inline]
    pub fn compact_at(&self, ix: i32, iy: i32) -> f32 {
        self.idx(ix, iy).map_or(0.0, |i| self.compact[i])
    }

    /// Height at world px (within the sim grid uses the live grid cell, outside falls
    /// back to the procedural field).
    #[inline]
    pub fn height_at_world(&self, x: f32, y: f32) -> f32 {
        let ix = (x - self.origin_x as f32).floor() as i32;
        let iy = (y - self.origin_y as f32).floor() as i32;
        match self.idx(ix, iy) {
            Some(i) => self.height[i],
            None => self.field.height(x, y),
        }
    }

    /// Is the world pixel a sand cell inside this sim?
    #[inline]
    pub fn sand_at_world(&self, x: f32, y: f32) -> bool {
        let ix = (x - self.origin_x as f32).floor() as i32;
        let iy = (y - self.origin_y as f32).floor() as i32;
        self.mask_at(ix, iy)
    }

    #[inline]
    pub fn sand_pixels(&self) -> usize {
        self.mask.iter().filter(|&&m| m).count()
    }

    #[inline]
    pub fn has_sand(&self) -> bool {
        self.mask.iter().any(|&m| m)
    }

    /// Total sand volume over masked cells (px·cells).
    pub fn total_sand(&self) -> f32 {
        self.height
            .iter()
            .zip(self.mask.iter())
            .filter(|&(_, &m)| m)
            .map(|(h, _)| *h)
            .sum()
    }

    /// Steepest 8-neighbour slope (px height per px run) between sand cells.
    pub fn max_slope(&self) -> f32 {
        let w = self.w as usize;
        let (wu, hu) = (self.w, self.h);
        let mut max = 0.0f32;
        for iy in 0..hu {
            for ix in 0..wu {
                let i = iy as usize * w + ix as usize;
                if !self.mask[i] {
                    continue;
                }
                for (dx, dy) in [(1, 0), (0, 1), (1, 1), (-1, 1)] {
                    let Some(j) = self.idx(ix + dx, iy + dy) else { continue };
                    if !self.mask[j] {
                        continue;
                    }
                    let dist = if dx != 0 && dy != 0 {
                        std::f32::consts::SQRT_2
                    } else {
                        1.0
                    };
                    let s = (self.height[i] - self.height[j]).abs() / dist;
                    if s > max {
                        max = s;
                    }
                }
            }
        }
        max
    }

    #[inline]
    pub fn footprint_count(&self) -> usize {
        self.footprints.len()
    }

    #[inline]
    pub fn footprints(&self) -> &[Footprint] {
        &self.footprints
    }

    /// Re-center / resize the sim around new world bounds (camera follow), preserving
    /// live height, compaction and footprints in the overlapping region. New cells seed
    /// from the procedural dune field; the sand mask is rebuilt from the terrain engine.
    pub fn recenter(&mut self, engine: &TerrainEngine, origin_x: i32, origin_y: i32, w: i32, h: i32) {
        assert!(origin_x.rem_euclid(CELL_PX) == 0 && origin_y.rem_euclid(CELL_PX) == 0);
        assert!(w > 0 && h > 0 && w.rem_euclid(CELL_PX) == 0 && h.rem_euclid(CELL_PX) == 0);
        let old_origin = (self.origin_x, self.origin_y);
        let old_size = (self.w, self.h);
        let region = sand_region(engine, origin_x, origin_y, w, h);
        let mut next = Self::new(self.field.clone(), origin_x, origin_y, w, h);
        next.mask = region.mask;
        next.draw = region.draw;
        next.time = self.time;
        next.footprints = self.footprints.clone();
        let old_w = old_size.0 as usize;
        for iy in 0..h {
            for ix in 0..w {
                let wx = origin_x + ix;
                let wy = origin_y + iy;
                let ox = wx - old_origin.0;
                let oy = wy - old_origin.1;
                if ox < 0 || oy < 0 || ox >= old_size.0 || oy >= old_size.1 {
                    continue;
                }
                let old_i = oy as usize * old_w + ox as usize;
                let new_i = iy as usize * w as usize + ix as usize;
                if self.mask[old_i] && next.mask[new_i] {
                    next.height[new_i] = self.height[old_i];
                    next.compact[new_i] = self.compact[old_i];
                }
            }
        }
        *self = next;
    }

    #[inline]
    fn sample_sand_height(&self, fx: f32, fy: f32, fallback: f32) -> f32 {
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let mut sum = 0.0f32;
        let mut wsum = 0.0f32;
        for (dx, dy, w) in [
            (0, 0, (1.0 - tx) * (1.0 - ty)),
            (1, 0, tx * (1.0 - ty)),
            (0, 1, (1.0 - tx) * ty),
            (1, 1, tx * ty),
        ] {
            if let Some(i) = self.idx(x0 + dx, y0 + dy) {
                if self.mask[i] {
                    sum += self.height[i] * w;
                    wsum += w;
                }
            }
        }
        if wsum > 0.35 {
            sum / wsum
        } else {
            fallback
        }
    }

    /// Advance the sand simulation by `dt` seconds.
    pub fn tick(&mut self, dt: f32) {
        if !self.has_sand() || dt <= 0.0 {
            return;
        }
        let dt = dt.min(0.1);
        self.time += dt;
        for fp in &mut self.footprints {
            fp.age += dt;
        }
        self.footprints.retain(|fp| fp.age < fp.ttl);

        self.transport(dt);
        self.creep(dt);
        for _ in 0..AVALANCHE_PASSES {
            self.avalanche_pass();
        }
        let decay = (-COMPACT_DECAY * dt).exp();
        for c in &mut self.compact {
            if *c > 0.0 {
                *c *= decay;
                if *c < 0.002 {
                    *c = 0.0;
                }
            }
        }
    }

    /// Wind transport: exposed windward faces erode; the sand is deposited a saltation
    /// hop downwind. Flat sand and lee faces do not erode, so dunes migrate instead of
    /// smoothing away. Out-of-mask / off-grid targets cancel the lift (no sand leaves).
    fn transport(&mut self, dt: f32) {
        let w = self.w as usize;
        let (wu, hu) = (self.w, self.h);
        let wind = self.field.wind();
        let strength = self.field.wind_strength(self.time);
        self.delta.fill(0.0);
        for iy in 0..hu {
            for ix in 0..wu {
                let i = iy as usize * w + ix as usize;
                if !self.mask[i] {
                    continue;
                }
                let hc = self.height[i];
                let up = self.sample_sand_height(
                    ix as f32 - wind[0] * UPWIND_PROBE_PX,
                    iy as f32 - wind[1] * UPWIND_PROBE_PX,
                    hc,
                );
                let slope = hc - up;
                if slope <= 0.03 {
                    continue;
                }
                // Deposit targets at the downwind hop position (bilinear, sand only).
                let fx = ix as f32 + wind[0] * HOP_PX;
                let fy = iy as f32 + wind[1] * HOP_PX;
                let x0 = fx.floor() as i32;
                let y0 = fy.floor() as i32;
                let tx = fx - x0 as f32;
                let ty = fy - y0 as f32;
                let mut targets = [(0usize, 0.0f32); 4];
                let mut total_w = 0.0f32;
                let mut n = 0usize;
                for (dx, dy, wt) in [
                    (0, 0, (1.0 - tx) * (1.0 - ty)),
                    (1, 0, tx * (1.0 - ty)),
                    (0, 1, (1.0 - tx) * ty),
                    (1, 1, tx * ty),
                ] {
                    if let Some(j) = self.idx(x0 + dx, y0 + dy) {
                        if self.mask[j] && wt > 0.0 {
                            targets[n] = (j, wt);
                            n += 1;
                            total_w += wt;
                        }
                    }
                }
                if total_w < 0.25 {
                    continue;
                }
                // Only lift the fraction that can actually land on sand (weights sum to
                // total_w ≤ 1); the remainder stays put instead of piling up at edges.
                let amount = ((slope - 0.03) * TRANSPORT_RATE * strength * dt)
                    .min(0.25)
                    .min(slope * 0.5)
                    * total_w;
                if amount <= 0.0 {
                    continue;
                }
                self.delta[i] -= amount;
                for &(j, wt) in &targets[..n] {
                    self.delta[j] += amount * wt / total_w;
                }
            }
        }
        for i in 0..self.height.len() {
            if self.mask[i] {
                self.height[i] += self.delta[i];
            }
        }
    }

    /// Slow granular creep / refill around compacted footprints: disturbed cells relax
    /// toward their sand neighbours' average, conserving sand. Fades as compaction does.
    fn creep(&mut self, dt: f32) {
        let w = self.w as usize;
        let (wu, hu) = (self.w, self.h);
        self.delta.fill(0.0);
        for iy in 0..hu {
            for ix in 0..wu {
                let i = iy as usize * w + ix as usize;
                if !self.mask[i] {
                    continue;
                }
                let mut c = self.compact[i];
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    if let Some(j) = self.idx(ix + dx, iy + dy) {
                        if self.mask[j] {
                            c = c.max(self.compact[j] * 0.55);
                        }
                    }
                }
                if c < 0.01 {
                    continue;
                }
                let mut sum = 0.0f32;
                let mut n = 0u32;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    if let Some(j) = self.idx(ix + dx, iy + dy) {
                        if self.mask[j] {
                            sum += self.height[j];
                            n += 1;
                        }
                    }
                }
                if n == 0 {
                    continue;
                }
                let avg = sum / n as f32;
                let flow = (avg - self.height[i]) * (CREEP_RATE * c * dt).min(0.24);
                self.delta[i] += flow;
                let share = flow / n as f32;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    if let Some(j) = self.idx(ix + dx, iy + dy) {
                        if self.mask[j] {
                            self.delta[j] -= share;
                        }
                    }
                }
            }
        }
        for i in 0..self.height.len() {
            if self.mask[i] {
                self.height[i] += self.delta[i];
            }
        }
    }

    /// One pairwise avalanche relaxation pass over the 8-neighbourhood, conserving sand.
    fn avalanche_pass(&mut self) {
        let w = self.w as usize;
        let (wu, hu) = (self.w, self.h);
        self.delta.fill(0.0);
        for iy in 0..hu {
            for ix in 0..wu {
                let i = iy as usize * w + ix as usize;
                if !self.mask[i] {
                    continue;
                }
                for (dx, dy, dist) in [
                    (1, 0, 1.0f32),
                    (0, 1, 1.0f32),
                    (1, 1, std::f32::consts::SQRT_2),
                    (-1, 1, std::f32::consts::SQRT_2),
                ] {
                    let Some(j) = self.idx(ix + dx, iy + dy) else { continue };
                    if !self.mask[j] {
                        continue;
                    }
                    let diff = self.height[i] - self.height[j];
                    let limit = REPOSE * dist;
                    if diff > limit {
                        let flow = (diff - limit) * AVALANCHE_RATE;
                        self.delta[i] -= flow;
                        self.delta[j] += flow;
                    } else if -diff > limit {
                        let flow = (-diff - limit) * AVALANCHE_RATE;
                        self.delta[j] -= flow;
                        self.delta[i] += flow;
                    }
                }
            }
        }
        for i in 0..self.height.len() {
            if self.mask[i] {
                self.height[i] += self.delta[i];
            }
        }
    }

    /// Stamp a shaped boot print into the sand.
    ///
    /// `dir` is the movement direction (need not be normalized), `side` ±1 is the foot
    /// side (kept for tracking), `strength` scales depth (walk ≈ 1.0, sprint ≈ 1.35,
    /// landing ≈ 1.65). The print carves heel + ball with a narrower arch, compacts the
    /// core (darkens its tone, slowly decays) and pushes 42% of the carved volume onto a
    /// soft rim around the boot. Returns `None` when the footprint centre is not sand.
    pub fn stamp_footprint(
        &mut self,
        world_x: f32,
        world_y: f32,
        dir_x: f32,
        dir_y: f32,
        side: f32,
        strength: f32,
    ) -> Option<FootprintStamp> {
        let len = (dir_x * dir_x + dir_y * dir_y).sqrt();
        if len < 1e-5 {
            return None;
        }
        let dx = dir_x / len;
        let dy = dir_y / len;
        let px_perp = -dy;
        let py_perp = dx;
        if !self.sand_at_world(world_x, world_y) {
            return None;
        }
        let strength = strength.clamp(0.4, 2.2);
        let depth = (0.95 + 0.55 * strength).clamp(0.95, 2.3);
        let cx = (world_x - self.origin_x as f32).round() as i32;
        let cy = (world_y - self.origin_y as f32).round() as i32;
        let radius = 9i32;
        // (index, core_weight, rim_weight, take)
        let mut local: Vec<(usize, f32, f32, f32)> = Vec::new();
        let mut total_removed = 0.0f32;
        let mut rim_sum = 0.0f32;
        let mut max_depth = 0.0f32;
        for oy in -radius..=radius {
            for ox in -radius..=radius {
                let ix = cx + ox;
                let iy = cy + oy;
                let Some(i) = self.idx(ix, iy) else { continue };
                if !self.mask[i] {
                    continue;
                }
                let wx = self.origin_x as f32 + ix as f32;
                let wy = self.origin_y as f32 + iy as f32;
                let rx = wx - world_x;
                let ry = wy - world_y;
                let a = rx * dx + ry * dy;
                let b = rx * px_perp + ry * py_perp;
                let heel = ((a + 3.1) / 2.25).powi(2) + (b / 1.85).powi(2);
                let ball = ((a - 2.0) / 2.65).powi(2) + (b / 2.25).powi(2);
                let arch = ((a + 0.5) / 2.6).powi(2) + (b / 1.25).powi(2);
                let d = heel.min(ball).min(arch);
                let core = 1.0 - smoothstep(0.86, 1.05, d);
                let rim = (1.0 - smoothstep(1.38, 2.18, d)) * (1.0 - core);
                if core <= 0.004 && rim <= 0.004 {
                    continue;
                }
                let mut take = 0.0f32;
                if core > 0.004 {
                    let floor = self.base[i] - FOOTPRINT_FLOOR_DEPTH;
                    let want = depth * core;
                    take = want.min((self.height[i] - floor).max(0.0));
                    total_removed += take;
                    max_depth = max_depth.max(take);
                }
                rim_sum += rim;
                local.push((i, core, rim, take));
            }
        }
        if local.is_empty() || total_removed <= 1e-4 {
            return None;
        }
        let add_total = total_removed * 0.42;
        let mut touched = 0u32;
        for &(i, core, rim, take) in &local {
            if core > 0.004 {
                self.height[i] -= take;
                let target = 0.92 * core;
                if target > self.compact[i] {
                    self.compact[i] = target;
                }
                touched += 1;
            }
            if rim > 0.004 && rim_sum > 0.0 {
                self.height[i] += add_total * rim / rim_sum;
                if self.compact[i] < 0.18 * rim {
                    self.compact[i] = 0.18 * rim;
                }
                if core <= 0.004 {
                    touched += 1;
                }
            }
        }
        if self.footprints.len() >= FOOTPRINT_MAX {
            // Recycle the oldest print (largest age) so recent tracks always survive.
            let oldest = self
                .footprints
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.age.total_cmp(&b.1.age))
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.footprints.swap_remove(oldest);
        }
        self.footprints.push(Footprint {
            x: world_x,
            y: world_y,
            dir: [dx, dy],
            side,
            strength,
            age: 0.0,
            ttl: FOOTPRINT_TTL,
        });
        Some(FootprintStamp {
            removed: total_removed,
            rim: add_total,
            cells: touched,
            depth: max_depth,
        })
    }
}

// ============================================================================
// Wind-blown sand particles
// ============================================================================

/// One airborne sand grain (saltating wind grain or one-shot kick grain).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SandGrain {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub age: f32,
    pub ttl: f32,
    pub ambient: bool,
    pub shade: u8,
    pub bounces: u8,
}

impl SandGrain {
    #[inline]
    pub fn color(&self) -> Rgb {
        GRAIN_COLORS[(self.shade as usize).min(GRAIN_COLORS.len() - 1)]
    }
}

/// Deterministic saltation particle pool. Grains hop, get dragged by the wind, fall
/// under gravity, bounce on the live sand surface, and recycle while the wind blows;
/// footstep/landing kicks are one-shot grains (short lifetime, no recycle).
#[derive(Clone, Debug)]
pub struct SandParticles {
    grains: Vec<SandGrain>,
    rng: SplitMix64,
}

impl SandParticles {
    pub fn new(world_seed: u64) -> Self {
        Self {
            grains: Vec::new(),
            rng: SplitMix64::new(world_seed ^ 0x5A4D_9A47_1CE5_0001),
        }
    }

    pub fn clear(&mut self) {
        self.grains.clear();
    }

    #[inline]
    pub fn grains(&self) -> &[SandGrain] {
        &self.grains
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.grains.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.grains.is_empty()
    }

    #[inline]
    pub fn ambient_count(&self) -> usize {
        self.grains.iter().filter(|g| g.ambient).count()
    }

    #[inline]
    pub fn kick_count(&self) -> usize {
        self.grains.iter().filter(|g| !g.ambient).count()
    }

    fn spawn_ambient(
        &mut self,
        sim: &SandSim,
        bounds: [f32; 4],
        time: f32,
    ) -> Option<SandGrain> {
        let [min_x, min_y, max_x, max_y] = bounds;
        let span_x = (max_x - min_x).max(1.0);
        let span_y = (max_y - min_y).max(1.0);
        let wind = sim.field.wind();
        let strength = sim.field.wind_strength(time);
        for _ in 0..10 {
            let x = min_x + self.rng.next_f32() * span_x;
            let y = min_y + self.rng.next_f32() * span_y;
            if !sim.sand_at_world(x, y) {
                continue;
            }
            let hs = sim.height_at_world(x, y);
            let speed = 44.0 + 48.0 * strength + self.rng.next_f32() * 16.0;
            let lat = (self.rng.next_f32() - 0.5) * 22.0;
            let vx = wind[0] * speed - wind[1] * lat;
            let vy = wind[1] * speed + wind[0] * lat;
            let z = hs + 0.8 + self.rng.next_f32() * 6.5;
            let vz = 4.0 + self.rng.next_f32() * 20.0;
            let shade = if self.rng.next_f32() < 0.58 {
                0
            } else if self.rng.next_f32() < 0.72 {
                1
            } else {
                2
            };
            return Some(SandGrain {
                x,
                y,
                z,
                vx,
                vy,
                vz,
                age: 0.0,
                ttl: 2.0 + self.rng.next_f32() * 3.2,
                ambient: true,
                shade,
                bounces: 0,
            });
        }
        None
    }

    /// Fill the pool with ambient wind grains (call after a reset / entering the desert).
    pub fn populate(&mut self, sim: &SandSim, bounds: [f32; 4], target: usize) {
        let target = target.min(GRAIN_CAP);
        while self.ambient_count() < target && self.grains.len() < GRAIN_CAP {
            match self.spawn_ambient(sim, bounds, sim.time()) {
                Some(g) => self.grains.push(g),
                None => break,
            }
        }
    }

    /// One-shot grains kicked backward / outward by a footstep.
    #[allow(clippy::too_many_arguments)]
    pub fn kick_footprint(
        &mut self,
        x: f32,
        y: f32,
        dir_x: f32,
        dir_y: f32,
        side: f32,
        strength: f32,
        ground_h: f32,
    ) {
        let len = (dir_x * dir_x + dir_y * dir_y).sqrt();
        if len < 1e-5 {
            return;
        }
        let dx = dir_x / len;
        let dy = dir_y / len;
        let perp = [-dy, dx];
        let count = if strength > 1.25 { 3 } else if self.rng.next_f32() < 0.65 { 2 } else { 1 };
        for i in 0..count {
            let back = 12.0 + self.rng.next_f32() * 20.0 + 5.0 * strength;
            let lateral = side * (if i == 0 { 1.0 } else { -0.6 }) * (3.0 + self.rng.next_f32() * 6.0);
            let vx = -dx * back + perp[0] * lateral;
            let vy = (-dy * back + perp[1] * lateral) * 0.78;
            let vz = 22.0 + self.rng.next_f32() * 22.0 + 4.0 * strength;
            let shade = if self.rng.next_f32() < 0.55 { 0 } else if self.rng.next_f32() < 0.70 { 1 } else { 2 };
            let gx = x + (self.rng.next_f32() - 0.5) * 2.0;
            let gy = y + (self.rng.next_f32() - 0.5) * 2.0;
            let ttl = 0.55 + self.rng.next_f32() * 0.5;
            let grain = SandGrain {
                x: gx,
                y: gy,
                z: ground_h + 0.4,
                vx,
                vy,
                vz,
                age: 0.0,
                ttl,
                ambient: false,
                shade,
                bounces: 0,
            };
            self.push_kick(grain);
        }
    }

    /// A ring of kicked grains for a landing (hop / fall) on sand.
    pub fn kick_landing(&mut self, x: f32, y: f32, count: usize, ground_h: f32) {
        let base_ang = self.rng.next_f32() * std::f32::consts::TAU;
        for i in 0..count {
            let ang = base_ang + i as f32 * std::f32::consts::TAU / count.max(1) as f32
                + (self.rng.next_f32() - 0.5) * 0.35;
            let speed = 10.0 + self.rng.next_f32() * 24.0;
            let vz = 18.0 + self.rng.next_f32() * 24.0;
            let shade = if self.rng.next_f32() < 0.55 { 0 } else if self.rng.next_f32() < 0.70 { 1 } else { 2 };
            let gx = x + (self.rng.next_f32() - 0.5) * 5.0;
            let gy = y + (self.rng.next_f32() - 0.5) * 2.0;
            let ttl = 0.6 + self.rng.next_f32() * 0.55;
            let grain = SandGrain {
                x: gx,
                y: gy,
                z: ground_h + 0.4,
                vx: ang.cos() * speed,
                vy: ang.sin() * speed * 0.72,
                vz,
                age: 0.0,
                ttl,
                ambient: false,
                shade,
                bounces: 0,
            };
            self.push_kick(grain);
        }
    }

    fn push_kick(&mut self, grain: SandGrain) {
        if self.grains.len() >= GRAIN_CAP {
            // Drop the oldest kick grain; ambient wind grains are never displaced.
            if let Some((i, _)) = self
                .grains
                .iter()
                .enumerate()
                .filter(|(_, g)| !g.ambient)
                .max_by(|a, b| a.1.age.total_cmp(&b.1.age))
            {
                self.grains.swap_remove(i);
            } else {
                return;
            }
        }
        self.grains.push(grain);
    }

    /// Advance all grains by `dt` seconds. Ambient grains recycle in place to keep
    /// `target` wind grains alive; kick grains disappear when their short life ends.
    pub fn step(&mut self, dt: f32, sim: &SandSim, bounds: [f32; 4], target: usize, time: f32) {
        if dt <= 0.0 {
            return;
        }
        let dt = dt.min(0.1);
        let wind = sim.field.wind();
        let strength = sim.field.wind_strength(time);
        let gravity = 84.0f32;
        let [min_x, min_y, max_x, max_y] = bounds;
        {
            let rng = &mut self.rng;
            let grains = &mut self.grains;
            for g in grains.iter_mut() {
                g.age += dt;
                let target_speed = (48.0 + 42.0 * strength) * if g.ambient { 1.0 } else { 0.62 };
                let tfx = wind[0] * target_speed;
                let tfy = wind[1] * target_speed;
                let drag = ((if g.ambient { 1.9 } else { 0.9 }) * dt).min(0.5);
                g.vx += (tfx - g.vx) * drag;
                g.vy += (tfy - g.vy) * drag;
                g.vz -= gravity * dt;
                g.x += g.vx * dt;
                g.y += g.vy * dt;
                g.z += g.vz * dt;
                let hs = sim.height_at_world(g.x, g.y);
                if g.z <= hs {
                    let impact = -g.vz;
                    if g.ambient {
                        if impact > 12.0 && g.age + 0.15 < g.ttl {
                            g.z = hs;
                            g.vz = impact * 0.34 + 6.0 + rng.next_f32() * 9.0;
                            g.vx *= 0.72;
                            g.vy *= 0.72;
                            g.bounces = g.bounces.saturating_add(1);
                        } else {
                            g.age = g.ttl;
                        }
                    } else if impact > 16.0 && g.bounces < 2 {
                        g.z = hs;
                        g.vz = impact * 0.32 + 3.0;
                        g.vx *= 0.55;
                        g.vy *= 0.55;
                        g.bounces = g.bounces.saturating_add(1);
                    } else {
                        g.age = g.ttl;
                    }
                }
                if g.x < min_x - 8.0 || g.x > max_x + 8.0 || g.y < min_y - 8.0 || g.y > max_y + 8.0 {
                    g.age = g.ttl;
                }
            }
        }

        // Recycle dead ambient grains, drop dead kicks, then top the wind pool up.
        let target = target.min(GRAIN_CAP);
        let mut alive_ambient = self.grains.iter().filter(|g| g.ambient && g.age < g.ttl).count();
        let mut i = 0usize;
        while i < self.grains.len() {
            let dead = self.grains[i].age >= self.grains[i].ttl;
            if !dead {
                i += 1;
                continue;
            }
            if self.grains[i].ambient && alive_ambient < target && self.grains.len() <= GRAIN_CAP {
                if let Some(ng) = self.spawn_ambient(sim, bounds, time) {
                    self.grains[i] = ng;
                    alive_ambient += 1;
                    i += 1;
                    continue;
                }
            }
            if self.grains[i].ambient {
                alive_ambient = alive_ambient.saturating_sub(1);
            }
            self.grains.swap_remove(i);
        }
        while alive_ambient < target && self.grains.len() < GRAIN_CAP {
            match self.spawn_ambient(sim, bounds, time) {
                Some(g) => {
                    self.grains.push(g);
                    alive_ambient += 1;
                }
                None => break,
            }
        }
    }
}

// ============================================================================
// Overlay rendering
// ============================================================================

/// Render the sand overlay for `sim` (dune ramp shading + compacted prints) and, when
/// supplied, airborne grains on top. Returns `w * h * 4` RGBA bytes: opaque only on
/// drawable sand cells / grains, transparent everywhere else.
pub fn render_sand_overlay(sim: &SandSim, particles: Option<&SandParticles>) -> Vec<u8> {
    let w = sim.w as usize;
    let h = sim.h as usize;
    let palette = sand_palette();
    let mut out = vec![0u8; w * h * 4];
    for iy in 0..sim.h {
        for ix in 0..sim.w {
            let i = iy as usize * w + ix as usize;
            if !sim.draw[i] {
                continue;
            }
            let hc = sim.height[i];
            let hl = if ix > 0 { sim.height[i - 1] } else { hc };
            let hr = if ix + 1 < sim.w { sim.height[i + 1] } else { hc };
            let hu = if iy > 0 { sim.height[i - w] } else { hc };
            let hd = if iy + 1 < sim.h { sim.height[i + w] } else { hc };
            let dhdx = (hr - hl) * 0.5;
            let dhdy = (hd - hu) * 0.5;
            let tone = dune_tone_compacted(hc, dhdx, dhdy, sim.compact[i]);
            let rgb = palette[tone as usize];
            let o = i * 4;
            out[o] = rgb[0];
            out[o + 1] = rgb[1];
            out[o + 2] = rgb[2];
            out[o + 3] = 255;
        }
    }
    if let Some(particles) = particles {
        for g in particles.grains() {
            let hs = sim.height_at_world(g.x, g.y);
            let air = ((g.z - hs) * 0.85).clamp(0.0, 16.0);
            let px = (g.x - sim.origin_x as f32).round() as i32;
            let py = (g.y - air - sim.origin_y as f32).round() as i32;
            let Some(i) = sim.idx(px, py) else { continue };
            // Airborne grains may fly over a fringe pixel, but only while over sand.
            if !sim.mask[i] {
                continue;
            }
            let rgb = g.color();
            let o = i * 4;
            out[o] = rgb[0];
            out[o + 1] = rgb[1];
            out[o + 2] = rgb[2];
            out[o + 3] = 255;
        }
    }
    out
}

/// Deterministic per-cell hash in `0..1` for particles / preview variety.
#[inline]
pub fn sand_hash01(seed: u64, x: i32, y: i32) -> f32 {
    (hash2(seed, x, y) >> 40) as f32 * (1.0 / 16_777_216.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dune_field_seed_sweep_is_deterministic_bounded_and_varied() {
        let mut signatures = std::collections::HashSet::new();
        let mut tone_hits = [0u32; 4];
        let mut wind_sigs = std::collections::HashSet::new();
        let seeds = 200u64;
        let mut min_relief = f32::INFINITY;
        let mut max_relief = 0.0f32;
        let mut global_max = 0.0f32;
        for seed in 0..seeds {
            let f = DuneField::new(seed);
            let g = DuneField::new(seed);
            assert_eq!(f.wind(), g.wind());
            assert_eq!(f.height(12.3, -4.7), g.height(12.3, -4.7));
            let [wx, wy] = f.wind();
            assert!((wx * wx + wy * wy - 1.0).abs() < 1e-4);
            assert!(wy > 0.0 && wx > 0.0, "wind should blow east/south, got {wx},{wy}");
            assert!(f.wind_strength(0.0) >= 0.50 && f.wind_strength(3.7) <= 1.0);
            wind_sigs.insert((f.wind()[0] * 10_000.0).round() as i64);
            let mut sig = 0u64;
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for gy in 0..18 {
                for gx in 0..24 {
                    let x = gx as f32 * 37.3 + 5.1;
                    let y = gy as f32 * 29.7 - 11.3;
                    let h = f.height(x, y);
                    assert!(h.is_finite(), "seed {seed}: non-finite height");
                    assert!((0.0..=24.0).contains(&h), "seed {seed}: dune height {h} out of range");
                    lo = lo.min(h);
                    hi = hi.max(h);
                    sig = sig.wrapping_mul(131).wrapping_add(h.to_bits() as u64);
                }
            }
            let relief = hi - lo;
            assert!(relief > 4.0, "seed {seed}: flat dunes (relief {relief})");
            min_relief = min_relief.min(relief);
            max_relief = max_relief.max(relief);
            global_max = global_max.max(hi);
            signatures.insert(sig);
            for (i, (x, y)) in [(9, 5), (21, 14), (38, 27), (64, 11), (80, 33), (112, 47)].into_iter().enumerate() {
                let t = f.tone_at(x + (seed as i32 % 7), y - (seed as i32 % 5));
                assert!(t < 4);
                tone_hits[t as usize] += 1;
                let _ = i;
            }
        }
        assert_eq!(signatures.len() as u64, seeds, "every seed should produce a distinct dune field");
        assert!(wind_sigs.len() >= 20, "wind direction should vary across seeds");
        assert!(tone_hits.iter().all(|&h| h > 0), "tone classes missing: {tone_hits:?}");
        println!(
            "dune seed sweep: {seeds} seeds, {} distinct fields, {} distinct winds, relief {:.1}..{:.1} px (max {:.1}), tone hits {:?}",
            signatures.len(), wind_sigs.len(), min_relief, max_relief, global_max, tone_hits
        );
    }

    #[test]
    fn transport_and_avalanche_conserve_sand_and_stay_bounded() {
        let field = DuneField::new(7);
        let mut a = SandSim::new(field.clone(), 0, 0, 96, 64);
        a.set_all_sand();
        let mut b = a.clone();
        let before = a.total_sand();
        let base: Vec<f32> = a.base.clone();
        for _ in 0..480 {
            a.tick(SAND_STEP);
            b.tick(SAND_STEP);
        }
        assert_eq!(a.height, b.height, "sand sim must be deterministic");
        let after = a.total_sand();
        assert!(
            (after - before).abs() <= before * 0.002 + 0.01,
            "transport/avalanche changed total sand: {before:.2} -> {after:.2}"
        );
        let slope = a.max_slope();
        assert!(slope <= REPOSE * 1.12 + 0.05, "slope {slope:.3} far above repose {REPOSE}");
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut moved = 0.0f32;
        for (i, &h) in a.height.iter().enumerate() {
            assert!(h.is_finite());
            lo = lo.min(h);
            hi = hi.max(h);
            moved += (h - base[i]).abs();
        }
        let moved_avg = moved / a.height.len() as f32;
        assert!((lo > -3.0) && (hi < 30.0), "heights out of range: {lo:.2}..{hi:.2}");
        assert!(moved_avg > 0.02, "wind did not move any sand ({moved_avg:.4} px avg)");
        assert!(moved_avg < 6.0, "dunes degraded too far ({moved_avg:.2} px avg)");
        println!(
            "32 s sand sim: total sand {before:.1} -> {after:.1} (Δ{:+.3}), max slope {slope:.2} (repose {REPOSE}), height {lo:.2}..{hi:.2}, avg change {moved_avg:.2} px",
            after - before
        );
    }

    #[test]
    fn oversteep_pile_avalanches_to_repose_and_conserves_sand() {
        let field = DuneField::new(11);
        let mut sim = SandSim::new(field, 0, 0, 48, 32);
        sim.set_all_sand();
        sim.height.fill(5.0);
        let center = 16 * 48 + 24;
        sim.height[center] = 27.0;
        let before: f32 = sim.total_sand();
        for _ in 0..45 {
            sim.tick(SAND_STEP);
        }
        let after = sim.total_sand();
        assert!((after - before).abs() < 0.05, "avalanche lost sand: {before} -> {after}");
        assert!(sim.max_slope() <= REPOSE * 1.06 + 0.03, "slope {} after avalanche", sim.max_slope());
        let peak = sim.height_at(24, 16);
        assert!(peak < 13.0, "pile should have spread, peak {peak}");
        assert!(peak > 5.0);
        println!("pile avalanche: peak {peak:.2}, max slope {:.2}, total conserved", sim.max_slope());
    }

    #[test]
    fn footprint_carves_rims_compacts_and_refills() {
        let field = DuneField::new(7);
        let mut sim = SandSim::new(field, 0, 0, 96, 64);
        sim.set_all_sand();
        for _ in 0..30 {
            sim.tick(SAND_STEP);
        }
        let cx = 48;
        let cy = 34;
        let wx = sim.origin().0 as f32 + cx as f32;
        let wy = sim.origin().1 as f32 + cy as f32;
        let base_center = sim.base_at(cx, cy);
        let pre: Vec<f32> = sim.height.clone();
        let total_before = sim.total_sand();
        let stamp = sim
            .stamp_footprint(wx, wy, 1.0, 0.0, 1.0, 1.0)
            .expect("footprint should stamp on sand");
        assert!(stamp.removed > 10.0, "carve too shallow: {}", stamp.removed);
        assert!(stamp.rim > 0.0 && stamp.cells > 25, "stamp {stamp:?}");
        let carve0 = sim.base_at(cx, cy) - sim.height_at(cx, cy);
        assert!(carve0 > 0.8, "center carve only {carve0:.2} px (base {base_center:.2})");
        assert!(sim.compact_at(cx, cy) > 0.6, "print core not compacted");
        assert_eq!(sim.footprint_count(), 1);
        let total_after_stamp = sim.total_sand();
        let expected = total_before - (stamp.removed - stamp.rim);
        assert!(
            (total_after_stamp - expected).abs() < 0.05,
            "stamp volume mismatch: {total_after_stamp:.2} vs {expected:.2}"
        );
        // Some rim cell should be higher than before the stamp.
        let mut rim_raised = 0.0f32;
        for oy in -6..=6 {
            for ox in -6..=6 {
                let Some(i) = sim.idx(cx + ox, cy + oy) else { continue };
                rim_raised = rim_raised.max(sim.height[i] - pre[i]);
            }
        }
        assert!(rim_raised > 0.08, "no displaced rim above sand: {rim_raised:.3}");

        let compact0 = sim.compact_at(cx, cy);
        for _ in 0..30 {
            sim.tick(SAND_STEP);
        }
        let carve2 = sim.base_at(cx, cy) - sim.height_at(cx, cy);
        assert!(sim.compact_at(cx, cy) < compact0, "compaction should decay");
        assert!(carve2 < carve0 + 0.02, "print should not deepen over time ({carve0:.2} -> {carve2:.2})");
        for _ in 0..240 {
            sim.tick(SAND_STEP);
        }
        let carve22 = sim.base_at(cx, cy) - sim.height_at(cx, cy);
        let compact22 = sim.compact_at(cx, cy);
        assert!(compact22 < compact0 * 0.35, "compaction failed to fade: {compact0:.2} -> {compact22:.2}");
        assert!(carve22 < carve0 * 0.85, "footprint failed to refill: {carve0:.2} -> {carve22:.2}");
        assert_eq!(sim.footprint_count(), 1, "footprint should still be tracked at {:.1}s", sim.time());
        for _ in 0..60 {
            sim.tick(SAND_STEP);
        }
        assert_eq!(sim.footprint_count(), 0, "footprint should expire after its TTL");
        println!(
            "footprint: carve {carve0:.2} -> {carve2:.2} (2 s) -> {carve22:.2} px (18 s); compact {compact0:.2} -> {compact22:.2}; removed {:.1}, rim {:.1}, {} cells",
            stamp.removed, stamp.rim, stamp.cells
        );
    }

    #[test]
    fn footprint_skips_non_sand_and_respects_lifecycle_cap() {
        let field = DuneField::new(9);
        let mut sim = SandSim::new(field, 0, 0, 96, 64);
        // No sand yet: stamping must be refused.
        assert!(sim.stamp_footprint(48.0, 32.0, 1.0, 0.0, 1.0, 1.0).is_none());
        sim.set_all_sand();
        sim.set_sand_pixel(20, 20, false);
        assert!(sim.stamp_footprint(20.0, 20.0, 1.0, 0.0, 1.0, 1.0).is_none());
        for i in 0..(FOOTPRINT_MAX + 12) {
            let x = 16.0 + (i as f32 * 3.1) % 60.0;
            let y = 16.0 + (i as f32 * 5.3) % 32.0;
            let _ = sim.stamp_footprint(x, y, 1.0, 0.4, if i % 2 == 0 { -1.0 } else { 1.0 }, 1.0);
        }
        assert!(sim.footprint_count() <= FOOTPRINT_MAX, "footprint cap exceeded: {}", sim.footprint_count());
        // Age everything past the TTL and confirm the trail is recycled.
        for _ in 0..((FOOTPRINT_TTL + 1.0) * 15.0) as usize {
            sim.tick(SAND_STEP);
        }
        assert_eq!(sim.footprint_count(), 0);
    }

    #[test]
    fn wind_particles_saltate_bounce_and_are_deterministic() {
        let field = DuneField::new(7);
        let mut sim = SandSim::new(field, 0, 0, 160, 96);
        sim.set_all_sand();
        let bounds = [0.0, 0.0, 160.0, 96.0];
        let mut a = SandParticles::new(7);
        let mut b = SandParticles::new(7);
        a.populate(&sim, bounds, 48);
        b.populate(&sim, bounds, 48);
        assert_eq!(a.len(), 48);
        assert_eq!(a.grains(), b.grains());
        let mut max_z = 0.0f32;
        let mut min_air = f32::INFINITY;
        let mut saw_bounce = false;
        for _ in 0..90 {
            a.step(SAND_STEP, &sim, bounds, 48, 0.0);
            b.step(SAND_STEP, &sim, bounds, 48, 0.0);
            for g in a.grains() {
                assert!(g.x.is_finite() && g.y.is_finite() && g.z.is_finite());
                let hs = sim.height_at_world(g.x, g.y);
                max_z = max_z.max(g.z - hs);
                min_air = min_air.min(g.z - hs);
                if g.bounces > 0 {
                    saw_bounce = true;
                }
            }
        }
        assert_eq!(a.grains(), b.grains(), "particle stream must be deterministic");
        assert_eq!(a.len(), 48, "wind pool should stay full while sand exists");
        assert!(saw_bounce, "no grain bounced during 6 s");
        assert!(min_air > -2.5, "grains sank far below the sand: {min_air:.2}");
        assert!(max_z < 40.0, "grain flew absurdly high: {max_z:.2}");

        let before = a.len();
        let h = sim.height_at_world(70.0, 50.0);
        a.kick_footprint(70.0, 50.0, 1.0, 0.2, 1.0, 1.1, h);
        a.kick_landing(72.0, 52.0, 6, h);
        assert!(a.kick_count() >= 7, "kicks missing: {}", a.kick_count());
        assert!(a.len() <= GRAIN_CAP && a.len() > before);
        // Push far more kicks than the cap and make sure wind grains are protected.
        for _ in 0..80 {
            a.kick_footprint(70.0, 50.0, 1.0, 0.2, -1.0, 1.8, h);
            a.kick_landing(72.0, 52.0, 6, h);
        }
        assert!(a.len() <= GRAIN_CAP, "grain cap exceeded: {}", a.len());
        assert_eq!(a.ambient_count(), 48, "kicks must never evict ambient wind grains");
        println!(
            "particles: 48 wind grains stable 6 s, bounce={saw_bounce}, air range {:.2}..{:.2} px, cap {}",
            min_air.max(0.0), max_z, GRAIN_CAP
        );
    }

    #[test]
    fn tmp_dump_footprint() {
        let field = DuneField::new(7);
        let mut sim = SandSim::new(field, 0, 0, 96, 64);
        sim.set_all_sand();
        let cx = 48;
        let cy = 34;
        sim.stamp_footprint(cx as f32, cy as f32, 1.0, 0.0, 1.0, 1.0).unwrap();
        println!("compaction grid (x along print, right):");
        for oy in -6..=6 {
            let mut row = String::new();
            for ox in -8..=8 {
                let c = sim.compact_at(cx + ox, cy + oy);
                row.push(if c > 0.6 { '#' } else if c > 0.25 { '+' } else if c > 0.05 { '.' } else { ' ' });
            }
            println!("{row}|");
        }
        println!("tone grid:");
        for oy in -6..=6 {
            let mut row = String::new();
            for ox in -8..=8 {
                let ix = cx + ox;
                let iy = cy + oy;
                let h = sim.height_at(ix, iy);
                let hl = sim.height_at(ix - 1, iy);
                let hr = sim.height_at(ix + 1, iy);
                let hu = sim.height_at(ix, iy - 1);
                let hd = sim.height_at(ix, iy + 1);
                let t = dune_tone_compacted(h, (hr - hl) * 0.5, (hd - hu) * 0.5, sim.compact_at(ix, iy));
                row.push(char::from_digit(t as u32, 10).unwrap());
            }
            println!("{row}|");
        }
    }
}
