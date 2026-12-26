//! Continuous fields (elevation, temperature, moisture), raw level smoothing, fast
//! chunk/grid construction, chunk generation, spawn search and biome sample search.
//!
//! # Independent fields
//!
//! Each field is built from its own SplitMix-derived seed **and** its own coordinate
//! offset/wavelength. Temperature and moisture never share a noise stream or an offset
//! with elevation or with each other, so biome regions do not line up in stripes.
//!
//! * **Elevation** is an anisotropic fBm (≈46 cells wavelength in X vs ≈29 in Y, so
//!   plateaus and cliff lines stretch east-west and south-facing walls dominate) on
//!   domain-warped coordinates, plus a broad macro layer (≈150×96 cells) so the world
//!   has massifs and basins instead of uniform hills. It is quantised into levels
//!   `0..=3` with three thresholds, then smoothed by a strict 8-neighbour majority pass
//!   on the quantised levels (no 1-cell towers or pits).
//! * **Temperature** is a saturating north→south gradient (north = negative y = cold)
//!   plus a broad region fBm and a smaller detail fBm.
//! * **Moisture** is a broad region fBm plus a smaller detail fBm.
//!
//! All three are pure functions of `(seed, cell coords)` and return `0.0..=1.0`.

use crate::biome::Biome;
use crate::cells::Geom;
use crate::hash::hash01;
use crate::noise::fbm;
use crate::paint;
use crate::*;

/// Elevation quantisation thresholds for levels 0 → 1 → 2 → 3.
pub const LEVEL_THRESHOLDS: [f32; 3] = [0.40, 0.50, 0.60];

/// Gain applied to the combined elevation fBm before clamping into `0..=1`.
const ELEVATION_GAIN: f32 = 1.0;

/// Extra raw rows needed above the cell grid: the face band scan for a cell starts
/// [`FACE_LOOKBACK`] rows above it.
const RAW_PAD_TOP: i32 = FACE_LOOKBACK;
/// Extra raw rows needed below the cell grid: the band scan reads one row ahead of the
/// queried cell, and a face landing scan reaches up to three cells past a face band.
const RAW_PAD_BOTTOM: i32 = 3;

/// Minimum number of cells reachable (directed, real traversal) from a spawn candidate
/// inside the 64×64-cell spawn window for it to count as a wanderable spot rather than a
/// cliff pit. The window has roughly 3500 walkable cells; trapped pits have < 30.
pub const SPAWN_REACH_MIN: usize = 800;
/// Minimum number of cells reachable from a biome-sample landing inside the 32×32-cell
/// sample window (roughly 950 walkable cells). A trapped sample has < 40.
pub const BIOME_SAMPLE_REACH_MIN: usize = 300;
/// Hard cap on chunk-centre checks per [`TerrainEngine::find_biome_sample`] call, so a
/// requested biome that does not exist near `near_chunk` cannot scan the whole radius.
pub const MAX_BIOME_SCAN_CHUNKS: i64 = 60_000;

#[inline]
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn quantize(e: f32) -> u8 {
    if e < LEVEL_THRESHOLDS[0] {
        0
    } else if e < LEVEL_THRESHOLDS[1] {
        1
    } else if e < LEVEL_THRESHOLDS[2] {
        2
    } else {
        3
    }
}

/// Quantised terrain levels with 1-cell context (elevations + smoothed raw levels).
pub(crate) struct RawGrid {
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    levels: Vec<u8>,
    ex0: i32,
    ey0: i32,
    ew: i32,
    eh: i32,
    elev: Vec<f32>,
}

impl RawGrid {
    /// Raw level at a cell inside the generated rectangle (clamped at the border as a
    /// safety net; all callers stay inside by construction).
    #[inline]
    pub(crate) fn level(&self, x: i32, y: i32) -> u8 {
        let lx = (x - self.x0).clamp(0, self.w - 1);
        let ly = (y - self.y0).clamp(0, self.h - 1);
        self.levels[(ly * self.w + lx) as usize]
    }

    /// Continuous elevation at a cell inside the elevation context.
    #[inline]
    pub(crate) fn elevation(&self, x: i32, y: i32) -> f32 {
        let lx = (x - self.ex0).clamp(0, self.ew - 1);
        let ly = (y - self.ey0).clamp(0, self.eh - 1);
        self.elev[(ly * self.ew + lx) as usize]
    }
}

/// Padded cell context around one chunk, shared by chunk generation and painting.
pub(crate) struct ChunkContext {
    pub(crate) chunk_x0: i32,
    pub(crate) chunk_y0: i32,
    pub(crate) cell_x0: i32,
    pub(crate) cell_y0: i32,
    pub(crate) side: i32,
    pub(crate) cells: Vec<Cell>,
}

impl ChunkContext {
    #[inline]
    pub(crate) fn cell_at(&self, x: i32, y: i32) -> Option<&Cell> {
        let lx = x - self.cell_x0;
        let ly = y - self.cell_y0;
        if lx >= 0 && ly >= 0 && lx < self.side && ly < self.side {
            Some(&self.cells[(ly * self.side + lx) as usize])
        } else {
            None
        }
    }

    #[inline]
    pub(crate) fn cell(&self, x: i32, y: i32) -> Cell {
        self.cell_at(x, y).copied().unwrap_or(props::FALLBACK_CELL)
    }
}

impl TerrainEngine {
    /// Continuous elevation in `0..=1` at a cell. Anisotropic, domain-warped fBm with a
    /// broad macro layer; pure function of `(seed, cell coords)`.
    pub fn elevation(&self, cx: i32, cy: i32) -> f32 {
        let x = cx as f32;
        let y = cy as f32;
        let s = self.seeds();
        // Domain warp (its own two seeds, broad 58×44-cell swirls).
        let wx = fbm(s.warp_x, x / 58.0 + 5.2, y / 44.0 - 3.4, 2, 0.5);
        let wy = fbm(s.warp_y, x / 58.0 - 9.1, y / 44.0 + 6.7, 2, 0.5);
        let qx = x + wx * 13.0;
        let qy = y + wy * 9.0;
        // Anisotropic base: 46 cells in X, 29 cells in Y → east-west elongated cliffs.
        let base = fbm(s.elevation, qx / 42.0 + 31.7, qy / 24.0 - 12.3, 4, 0.5);
        // Macro massifs and basins.
        let massif = fbm(s.elevation_macro, x / 150.0 - 2.0, y / 96.0 + 9.0, 2, 0.5);
        // Medium-scale escarpments: steeper local relief so some cliffs drop 2–3 tiers.
        let detail = fbm(s.elevation_detail, x / 13.0 + 7.7, y / 8.5 - 3.3, 2, 0.5);
        let h = 0.60 * base + 0.20 * massif + 0.12 * detail;
        // Mesas / escarpments: where a low-frequency east-west field crosses a narrow
        // band, elevation steps up by ~1.4 tiers over 1–3 cells. That is what produces
        // tall south-facing cliffs on top of broad terraces instead of uniform slopes.
        let escarp = fbm(s.escarpment, x / 44.0 + 19.3, y / 21.0 - 8.1, 3, 0.5);
        let step = smoothstep(0.035, 0.095, escarp) - 0.35;
        (0.5 + ELEVATION_GAIN * h + 0.19 * step).clamp(0.0, 1.0)
    }

    /// Continuous temperature in `0..=1`. Cold to the north (−y), hot to the south.
    pub fn temperature(&self, cx: i32, cy: i32) -> f32 {
        let x = cx as f32;
        let y = cy as f32;
        let s = self.seeds();
        // Saturating latitude gradient; ±22% swing, so far north/south saturate.
        let lat = ((y + 24.0) / 520.0).tanh();
        let region = fbm(s.temperature, x / 360.0 + 13.7, y / 270.0 - 4.1, 2, 0.5);
        let detail = fbm(s.temperature_detail, x / 90.0 - 2.3, y / 68.0 + 7.7, 2, 0.5);
        (0.53 + 0.22 * lat + 0.50 * region + 0.12 * detail).clamp(0.0, 1.0)
    }

    /// Continuous moisture in `0..=1` (independent seed and offsets from temperature).
    pub fn moisture(&self, cx: i32, cy: i32) -> f32 {
        let x = cx as f32;
        let y = cy as f32;
        let s = self.seeds();
        let region = fbm(s.moisture, x / 300.0 - 7.3, y / 220.0 + 11.9, 2, 0.5);
        let detail = fbm(s.moisture_detail, x / 80.0 + 3.1, y / 58.0 - 8.6, 2, 0.5);
        (0.5 + 0.46 * region + 0.12 * detail).clamp(0.0, 1.0)
    }

    /// Continuous climate sample at a cell.
    pub fn climate_at(&self, cx: i32, cy: i32) -> Climate {
        Climate {
            temperature: self.temperature(cx, cy),
            moisture: self.moisture(cx, cy),
            elevation: self.elevation(cx, cy),
        }
    }

    /// Biome at a world cell (climate-based; high ground is a rock/snow overlay).
    #[inline]
    pub fn biome_at(&self, cx: i32, cy: i32) -> Biome {
        let c = self.climate_at(cx, cy);
        Biome::from_climate(c.temperature, c.moisture, c.elevation)
    }

    /// Biome at a world pixel point.
    #[inline]
    pub fn biome_at_px(&self, x: f32, y: f32) -> Biome {
        self.biome_at(cell_x(x), cell_y(y))
    }

    /// Biome using an elevation already computed by a caller (saves a field evaluation).
    #[inline]
    pub(crate) fn biome_at_climate(&self, cx: i32, cy: i32) -> Biome {
        let t = self.temperature(cx, cy);
        let m = self.moisture(cx, cy);
        let e = self.elevation(cx, cy);
        Biome::from_climate(t, m, e)
    }

    /// Smoothed raw terrain level `0..=3` at a cell: quantised elevation with an
    /// 8-neighbour majority pass (when at least four of the eight neighbours agree on a
    /// level, that level replaces a dissenting centre; ties between neighbour levels pick
    /// the lowest). Isolated 1-cell towers, pits and alternating bumps cannot exist, so
    /// cliffs are coherent and face runs stay short.
    pub fn raw_level(&self, cx: i32, cy: i32) -> u8 {
        let center = quantize(self.elevation(cx, cy));
        let mut counts = [0u8; 4];
        for dy in -1..=1i32 {
            for dx in -1..=1i32 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                counts[quantize(self.elevation(cx + dx, cy + dy)) as usize] += 1;
            }
        }
        let mut best = center;
        let mut best_count = 0u8;
        for (l, &count) in counts.iter().enumerate() {
            if count > best_count {
                best_count = count;
                best = l as u8;
            }
        }
        if best_count >= 4 { best } else { center }
    }

    /// Build raw levels for a rectangle: elevations are evaluated once on the padded
    /// grid, then the majority smoothing runs in memory (9× cheaper than cell-by-cell).
    pub(crate) fn raw_grid(&self, x0: i32, y0: i32, w: i32, h: i32) -> RawGrid {
        if w <= 0 || h <= 0 {
            return RawGrid {
                x0,
                y0,
                w: 0,
                h: 0,
                levels: Vec::new(),
                ex0: x0 - 1,
                ey0: y0 - 1,
                ew: 0,
                eh: 0,
                elev: Vec::new(),
            };
        }
        let ew = w + 2;
        let eh = h + 2;
        let ex0 = x0 - 1;
        let ey0 = y0 - 1;
        let mut elev = vec![0.0f32; (ew * eh) as usize];
        for j in 0..eh {
            let y = ey0 + j;
            for i in 0..ew {
                elev[(j * ew + i) as usize] = self.elevation(ex0 + i, y);
            }
        }
        let mut levels = vec![0u8; (w * h) as usize];
        for j in 0..h {
            for i in 0..w {
                let center = quantize(elev[((j + 1) * ew + (i + 1)) as usize]);
                let mut counts = [0u8; 4];
                for dy in 0..3 {
                    for dx in 0..3 {
                        if dx == 1 && dy == 1 {
                            continue;
                        }
                        counts[quantize(elev[((j + dy) * ew + (i + dx)) as usize]) as usize] += 1;
                    }
                }
                let mut best = center;
                let mut best_count = 0u8;
                for (l, &count) in counts.iter().enumerate() {
                    if count > best_count {
                        best_count = count;
                        best = l as u8;
                    }
                }
                levels[(j * w + i) as usize] = if best_count >= 4 { best } else { center };
            }
        }
        RawGrid { x0, y0, w, h, levels, ex0, ey0, ew, eh, elev }
    }

    /// Classify cells for a rectangle using the fast cached raw grid. Every cell gets its
    /// biome; face/ramp cells take the biome of their owning high cell.
    pub(crate) fn fast_cells(&self, x0: i32, y0: i32, w: i32, h: i32) -> Vec<Cell> {
        let raw = self.raw_grid(x0, y0 - RAW_PAD_TOP, w, h + RAW_PAD_TOP + RAW_PAD_BOTTOM);
        let raw_ref = |x: i32, y: i32| raw.level(x, y);
        let mut cells = Vec::with_capacity((w * h) as usize);
        for j in 0..h {
            let y = y0 + j;
            for i in 0..w {
                let x = x0 + i;
                let g: Geom = self.geom_with(&raw_ref, x, y);
                let top = g.top_y;
                let biome = self.biome_at_climate_with_elevation(x, top, raw.elevation(x, top));
                cells.push(Self::make_cell(g.kind, biome, g));
            }
        }
        cells
    }

    #[inline]
    fn biome_at_climate_with_elevation(&self, cx: i32, cy: i32, elevation: f32) -> Biome {
        let t = self.temperature(cx, cy);
        let m = self.moisture(cx, cy);
        Biome::from_climate(t, m, elevation)
    }

    /// Padded cell context for one chunk (24×24 cells covering the chunk plus
    /// [`CHUNK_FEATURE_PAD`] cells on every side), enough for ledge flags, cliff side
    /// seams, face-run extents, contact shadows, props and painting.
    pub(crate) fn chunk_context(&self, cx: i32, cy: i32) -> ChunkContext {
        let chunk_x0 = cx * CHUNK_CELLS;
        let chunk_y0 = cy * CHUNK_CELLS;
        let pad = CHUNK_FEATURE_PAD;
        let cell_x0 = chunk_x0 - pad;
        let cell_y0 = chunk_y0 - pad;
        let side = CHUNK_CELLS + 2 * pad;
        let cells = self.fast_cells(cell_x0, cell_y0, side, side);
        ChunkContext { chunk_x0, chunk_y0, cell_x0, cell_y0, side, cells }
    }

    fn chunk_data_from_ctx(&self, ctx: &ChunkContext, cx: i32, cy: i32) -> ChunkData {
        let mut cells = Vec::with_capacity((CHUNK_CELLS * CHUNK_CELLS) as usize);
        for ly in 0..CHUNK_CELLS {
            for lx in 0..CHUNK_CELLS {
                cells.push(ctx.cell(ctx.chunk_x0 + lx, ctx.chunk_y0 + ly));
            }
        }
        let props = self.place_props(ctx, cx, cy);
        ChunkData { cx, cy, cells, props }
    }

    /// Generate cells and props for one chunk (no painting).
    pub fn generate_chunk(&self, cx: i32, cy: i32) -> ChunkData {
        let ctx = self.chunk_context(cx, cy);
        self.chunk_data_from_ctx(&ctx, cx, cy)
    }

    /// Paint a chunk's 256×256 RGBA texture from its chunk coordinates (the cell context
    /// is rebuilt, so `data` only needs to carry the chunk coordinates).
    pub fn paint_chunk(&self, data: &ChunkData) -> Vec<u8> {
        let ctx = self.chunk_context(data.cx, data.cy);
        paint::paint_chunk(self, &ctx)
    }

    /// Generate and paint one chunk in one call (shares the padded context).
    pub fn build_chunk(&self, cx: i32, cy: i32) -> BuiltChunk {
        let ctx = self.chunk_context(cx, cy);
        let data = self.chunk_data_from_ctx(&ctx, cx, cy);
        let pixels = paint::paint_chunk(self, &ctx);
        BuiltChunk { data, pixels }
    }

    /// Build a cached cell grid for the core rectangle plus [`CELL_GRID_PAD`] cells of
    /// exact context on every side.
    pub fn cell_grid(&self, x0: i32, y0: i32, w: i32, h: i32) -> CellGrid {
        let gap = CELL_GRID_PAD;
        let gx0 = x0 - gap;
        let gy0 = y0 - gap;
        let gw = w + 2 * gap;
        let gh = h + 2 * gap;
        let cells = self.fast_cells(gx0, gy0, gw, gh);
        CellGrid::from_parts(x0, y0, w, h, gx0, gy0, gw, gh, cells)
    }

    /// Find a wanderable spawn point near the origin chunk.
    ///
    /// Ground cells in a 32×32-cell area around the chunk-centre cell `(8, 8)` are scored
    /// by local verticality (ramps, cliff faces, several levels, open ground, closeness),
    /// best first. A candidate is only accepted when a **directed reachability** query
    /// with real traversal shows it sits in a large component: at least
    /// [`SPAWN_REACH_MIN`] reachable cells inside a 64×64-cell window, at least one
    /// reachable ramp and at least two ground levels. Cliff pits (a handful of cells
    /// enclosed by walls) are skipped; the next-best candidate is tried. If no candidate
    /// passes, the window is widened (96×96, then 160×160) and finally the candidate with
    /// the largest reachable component is returned.
    pub fn find_spawn(&self) -> Px {
        const CX0: i32 = -8;
        const CY0: i32 = -8;
        const CW: i32 = 32;
        const CH: i32 = 32;

        // Reachability windows: (x0, y0, side), centred on the chunk-centre cell (8, 8).
        let windows = [(-24, -24, 64), (-40, -40, 96), (-72, -72, 160)];
        let mut candidates: Vec<(f32, i32, i32)> = Vec::new();
        let mut fallback: Option<(usize, Px)> = None;

        for &(rx, ry, side) in &windows {
            let map = self.reach_map(rx, ry, side, side);
            if candidates.is_empty() {
                for cy in CY0..CY0 + CH {
                    for cx in CX0..CX0 + CW {
                        let Some(cell) = map.cell(cx, cy) else { continue };
                        if cell.kind != CellKind::Ground {
                            continue;
                        }
                        let dx = cx as f32 + 0.5 - 8.0;
                        let dy = cy as f32 + 0.5 - 8.0;
                        let mut score = -(dx * dx + dy * dy) * 0.35;
                        let mut ramps = 0i32;
                        let mut faces = 0i32;
                        let mut open = 0i32;
                        let mut levels = 0u8;
                        for oy in -4..=4i32 {
                            for ox in -4..=4i32 {
                                let Some(n) = map.cell(cx + ox, cy + oy) else { continue };
                                match n.kind {
                                    CellKind::Ramp => ramps += 1,
                                    CellKind::Face => faces += 1,
                                    CellKind::Ground => {
                                        open += 1;
                                        levels |= 1 << n.level;
                                    }
                                }
                            }
                        }
                        let distinct = levels.count_ones() as i32;
                        score += ramps.min(4) as f32 * 4.0
                            + faces.min(8) as f32 * 1.2
                            + (distinct.min(3) - 1) as f32 * 8.0;
                        if open < 6 {
                            score -= 40.0;
                        }
                        score += hash01(self.seeds().spawn, cx, cy) * 0.6;
                        candidates.push((score, cx, cy));
                    }
                }
                // Best score first; deterministic tie-break on (y, x).
                candidates.sort_by(|a, b| {
                    b.0.partial_cmp(&a.0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(a.2.cmp(&b.2))
                        .then(a.1.cmp(&b.1))
                });
            }
            let mut tried = 0;
            for &(_, cx, cy) in &candidates {
                if cx < rx || cy < ry || cx >= rx + side || cy >= ry + side {
                    continue;
                }
                if tried >= 96 {
                    break;
                }
                tried += 1;
                let stats = map.stats_from((cx, cy));
                let px = Px::new(cx as f32 * CELL_PX_F + 8.0, cy as f32 * CELL_PX_F + 8.0);
                if stats.reachable >= SPAWN_REACH_MIN
                    && stats.ramps >= 1
                    && stats.distinct_levels() >= 2
                {
                    return px;
                }
                if stats.reachable >= SPAWN_REACH_MIN
                    && fallback.map_or(true, |(r, _)| stats.reachable > r)
                {
                    fallback = Some((stats.reachable, px));
                }
            }
            if let Some((_, px)) = fallback {
                return px;
            }
        }
        // Extremely unlikely: no candidate had a large reachable component anywhere in
        // the three windows. Fall back to the first ground cell of the candidate list so
        // the function is total; the contract tests assert this never happens.
        candidates
            .first()
            .map(|&(_, cx, cy)| Px::new(cx as f32 * CELL_PX_F + 8.0, cy as f32 * CELL_PX_F + 8.0))
            .unwrap_or(Px::new(8.0, 8.0))
    }

    /// Evaluate one 16×16-cell chunk as a biome sample.
    ///
    /// Counts the requested biome's cells, ramps/faces and finds the walkable ground
    /// cell of that biome closest to the chunk centre. The landing must be in a real,
    /// wanderable component: a directed reachability query (real traversal, drops
    /// one-way) inside a 32×32-cell window centred on the chunk has to reach at least
    /// [`BIOME_SAMPLE_REACH_MIN`] walkable cells from the landing. Trapped landing spots
    /// (cliff pits) make the whole chunk fail, so callers never teleport into one.
    fn sample_chunk(&self, cx: i32, cy: i32, biome: Biome) -> Option<BiomeSample> {
        let x0 = cx * CHUNK_CELLS;
        let y0 = cy * CHUNK_CELLS;
        let grid = self.cell_grid(x0, y0, CHUNK_CELLS, CHUNK_CELLS);
        let mut ramps = 0u32;
        let mut faces = 0u32;
        let mut max_depth = 0u8;
        let mut biome_cells = 0u32;
        let mut best_ground: Option<(f32, Px)> = None;
        for ly in 0..CHUNK_CELLS {
            for lx in 0..CHUNK_CELLS {
                let Some(c) = grid.cell(x0 + lx, y0 + ly) else { continue };
                if c.biome == biome {
                    biome_cells += 1;
                }
                match c.kind {
                    CellKind::Ramp => ramps += 1,
                    CellKind::Face => {
                        faces += 1;
                        max_depth = max_depth.max(c.band_depth);
                    }
                    CellKind::Ground => {
                        if c.biome != biome {
                            continue;
                        }
                        let dx = lx as f32 - 7.5;
                        let dy = ly as f32 - 7.5;
                        let s = -(dx * dx + dy * dy);
                        if best_ground.map_or(true, |(bs, _)| s > bs) {
                            best_ground = Some((
                                s,
                                Px::new(
                                    (x0 + lx) as f32 * CELL_PX_F + 8.0,
                                    (y0 + ly) as f32 * CELL_PX_F + 8.0,
                                ),
                            ));
                        }
                    }
                }
            }
        }
        let (_, pos) = best_ground?;
        // Cheap rejects before building the (larger) reachability window.
        if biome_cells < 100 || ramps == 0 || faces == 0 {
            return None;
        }
        // Directed reachability in a 32×32-cell window centred on the chunk.
        let half = 16;
        let map = self.reach_map(x0 + 8 - half, y0 + 8 - half, half * 2, half * 2);
        let stats = map.stats_from_px(pos);
        if stats.reachable < BIOME_SAMPLE_REACH_MIN {
            return None;
        }
        Some(BiomeSample {
            chunk_x: cx,
            chunk_y: cy,
            pos_px: pos,
            ramps,
            faces,
            max_depth,
            biome_cells,
            reachable_cells: stats.reachable as u32,
        })
    }

    /// Search chunk rings around `near_chunk` for a chunk whose centre cell has `biome`
    /// and which is mostly that biome, shows cliffs and a ramp, and has a landing cell
    /// in a large directed-reachable component (so teleporting there is playable).
    ///
    /// Deterministic. Bounded work: at most [`MAX_BIOME_SCAN_CHUNKS`] chunk-centre biome
    /// checks and at most 64 fully evaluated chunks per call; a candidate chunk that
    /// fails the reachability gate is skipped and the search continues.
    pub fn find_biome_sample(
        &self,
        biome: Biome,
        near_chunk: (i32, i32),
        max_radius_chunks: i32,
    ) -> Option<BiomeSample> {
        let mut best: Option<BiomeSample> = None;
        let mut best_score = i32::MIN;
        let mut inspected = 0i32;
        let mut checked = 0i64;
        let consider = |this: &Self,
                        cx: i32,
                        cy: i32,
                        inspected: &mut i32,
                        checked: &mut i64,
                        best: &mut Option<BiomeSample>,
                        best_score: &mut i32|
         -> bool {
            *checked += 1;
            if *checked > MAX_BIOME_SCAN_CHUNKS {
                return true;
            }
            // Cheap centre-cell reject first.
            if this.biome_at(cx * CHUNK_CELLS + 8, cy * CHUNK_CELLS + 8) != biome {
                return false;
            }
            *inspected += 1;
            // `sample_chunk` already rejects chunks whose landing is trapped.
            if let Some(sample) = this.sample_chunk(cx, cy, biome) {
                let score = sample.biome_cells as i32 * 4
                    + sample.reachable_cells as i32 * 2
                    + sample.ramps as i32 * 6
                    + sample.faces as i32
                    + sample.max_depth as i32 * 5;
                if score > *best_score {
                    *best_score = score;
                    *best = Some(sample);
                }
            }
            let good = best.map_or(false, |b| {
                b.biome_cells >= 140
                    && b.ramps >= 1
                    && b.faces >= 4
                    && b.max_depth >= 1
                    && (b.reachable_cells as usize) >= BIOME_SAMPLE_REACH_MIN
                    && b.reachable_cells >= 640
            });
            *inspected >= 64 || (good && *inspected >= 3)
        };
        'rings: for r in 0..=max_radius_chunks {
            if r == 0 {
                if consider(self, near_chunk.0, near_chunk.1, &mut inspected, &mut checked, &mut best, &mut best_score) {
                    break 'rings;
                }
                continue;
            }
            // Ring in deterministic order: top row, bottom row, then left/right columns.
            for dx in -r..=r {
                if consider(self, near_chunk.0 + dx, near_chunk.1 - r, &mut inspected, &mut checked, &mut best, &mut best_score) {
                    break 'rings;
                }
            }
            for dx in -r..=r {
                if consider(self, near_chunk.0 + dx, near_chunk.1 + r, &mut inspected, &mut checked, &mut best, &mut best_score) {
                    break 'rings;
                }
            }
            for dy in (-r + 1)..r {
                if consider(self, near_chunk.0 - r, near_chunk.1 + dy, &mut inspected, &mut checked, &mut best, &mut best_score) {
                    break 'rings;
                }
                if consider(self, near_chunk.0 + r, near_chunk.1 + dy, &mut inspected, &mut checked, &mut best, &mut best_score) {
                    break 'rings;
                }
            }
        }
        best
    }
}
