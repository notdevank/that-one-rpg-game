//! Cell geometry (face/ramp resolution), cached cell grids, traversal and directed
//! reachability.
//!
//! # Structural model
//!
//! * `raw(x, y) ∈ 0..=3` is the smoothed terrain level, a pure function of world space.
//! * **Bands never overlap.** A cell is a **Face** only when a *Ground* cell within three
//!   rows above owns a cliff band covering it. The owner is found by a north→south band
//!   scan: starting from a ground cell `g`, if `raw(g+1) < raw(g)` then the band
//!   `(top = g, H = raw(g), B = raw(g+1), depth d = H - B)` owns cells `g+1 ..= g+d`
//!   (rows 1..=d) and the next candidate ground cell is `g+d+1`; otherwise the next cell
//!   is ground itself. Face cells never start another band, so every maximal Face run is
//!   exactly one band of depth `1..=3` (≤ [`MAX_FACE_RUN`]). This removes the hidden
//!   inner bands ("swallowed bumps") of a purely raw-driven rule, which could chain into
//!   arbitrarily long runs.
//!
//!   The scan for cell `y` starts at `y - FACE_LOOKBACK` (that cell is treated as
//!   ground). For generated terrain every lookback ≥ 8 gives the same classification
//!   (pinned by the lookback-convergence unit test in this module), so chunk contexts,
//!   [`CellGrid`] and [`TerrainEngine::cell`] all agree exactly.
//! * A face band becomes a **Ramp** when its top cell is walkable ground at `H`, the cell
//!   just south of the band (`top + d + 1`) is walkable ground at `S < H`, the drop is
//!   gentle enough (`2·(H - S) <= 3·d`, i.e. at most 1.5 tiers per cell; the runtime's
//!   ≤ 2 px movement substeps then change z by at most 3 px, inside the 4 px tolerance),
//!   and the column passes the world-space pattern `(x - offset(top, d, S)) mod 9 < 2`
//!   (≈ one stair every 144 px of cliff). Ramp cells carry `level = H`, `low_level = S`,
//!   `band_top_y = top`, `band_depth = d`, `row = y - top`, so z interpolates from
//!   `H·16` at the band's north pixel edge to `S·16` at its south edge. In the common
//!   case `S == B` and the run is exactly the band with a 1 tier/cell slope. A short
//!   shelf at the cliff foot (`S > B`) gives a gentler ramp; a deeper zone right below
//!   the band (`S < B`) gives a steeper ramp up to the 1.5 tiers/cell limit, and cliffs
//!   steeper than that simply get no stairs at that column.
//! * Every other cell is **Ground** at its raw level. When a band covers a cell that
//!   would previously have been a hidden inner face, that cell is Ground at its raw
//!   level (a short shelf at the cliff foot).
//!
//! # Traversal
//!
//! Ground height is `level · 16`. A ramp interpolates z linearly with pixel y from
//! `low_level·16` at the south pixel edge of the band to `level·16` at its north edge.
//! `try_step` compares the current z with the target z using a 4 px tolerance; anything
//! lower than the feet by more than 4 px is a `Drop` (to the target, or to the ground
//! south of a face band).

use crate::hash::hash3;
use crate::props::FALLBACK_CELL;
use crate::*;

/// Geometry of a cell before biome lookup (and before the ramp flag).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Geom {
    pub kind: CellKind,
    pub level: u8,
    pub low: u8,
    pub top_y: i32,
    pub depth: u8,
    pub row: u8,
}

/// One cliff band slice owning the face cells `top + 1 ..= top + depth`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FaceBand {
    pub top: i32,
    pub high: u8,
    pub low: u8,
    pub depth: u8,
    pub row: u8,
}

/// The cliff band covering cell `(x, y)` under the non-overlapping band rule, or `None`
/// when the cell is Ground.
///
/// The north→south scan starts [`FACE_LOOKBACK`] cells above `y` (that cell is treated
/// as ground) and follows a single "next ground" pointer: from ground `g`, a drop
/// `d = raw(g) - raw(g+1) > 0` makes `g+1 ..= g+d` the band owned by `g` and continues
/// at `g+d+1`; otherwise the scan continues at `g+1`. Only one band can cover a cell.
#[inline]
pub(crate) fn face_band<R: Fn(i32, i32) -> u8>(raw: &R, x: i32, y: i32) -> Option<FaceBand> {
    let mut g = y - FACE_LOOKBACK;
    while g <= y {
        let high = raw(x, g);
        let low = raw(x, g + 1);
        if low < high {
            let d = (high - low) as i32;
            if y > g && y <= g + d {
                return Some(FaceBand {
                    top: g,
                    high,
                    low,
                    depth: d as u8,
                    row: (y - g) as u8,
                });
            }
            g += d + 1;
        } else {
            g += 1;
        }
    }
    None
}

impl TerrainEngine {
    /// World-space ramp pattern offset for a band, shared by every column of that band.
    #[inline]
    pub(crate) fn ramp_offset(&self, top_y: i32, depth: u8, low: u8) -> i32 {
        (hash3(self.seeds().ramp, top_y, depth as i32, low as i32) % RAMP_PERIOD as u64) as i32
    }

    /// Phase of a band's ramp pattern: a column `x` is a ramp candidate when
    /// `(x - ramp_phase(top_y, depth, low)).rem_euclid(RAMP_PERIOD) < RAMP_WIDTH`.
    /// Public so tests and tools can verify the world-space stair pattern.
    #[inline]
    pub fn ramp_phase(&self, top_y: i32, depth: u8, low: u8) -> i32 {
        self.ramp_offset(top_y, depth, low)
    }

    #[inline]
    pub(crate) fn ramp_candidate(&self, x: i32, top_y: i32, depth: u8, low: u8) -> bool {
        let off = self.ramp_offset(top_y, depth, low);
        (x - off).rem_euclid(RAMP_PERIOD) < RAMP_WIDTH
    }

    /// Can band `band` in column `x` be turned into stairs? Its south ground cell
    /// (`south_y`, level `south_level`) must exist, be lower than the band's high side,
    /// and the drop must be gentle enough for the walker.
    ///
    /// The slope limit is up to 1.5 tiers per band cell (`2·(H - S) <= 3·d`): crossing
    /// a ramp a pixel at a time changes z by at most 1.5 px, and the runtime's ≤ 2 px
    /// movement substeps change z by at most 3 px — inside the 4 px step tolerance.
    /// Steeper compressed cliffs get no stairs. A flat-footed band (`S == B = H - d`)
    /// obeys the stricter classic 1 tier/cell bound.
    pub(crate) fn ramp_eligible_band<R: Fn(i32, i32) -> u8>(
        &self,
        raw: &R,
        x: i32,
        band: &FaceBand,
        south_y: i32,
        south_level: u8,
    ) -> bool {
        let drop = band.high.saturating_sub(south_level) as i32;
        if south_level >= band.high
            || 2 * drop > 3 * band.depth as i32
            || band.depth == 0
            || band.depth > MAX_FACE_RUN
        {
            return false;
        }
        // North end: walkable ground at the band's high level.
        if face_band(raw, x, band.top).is_some() || raw(x, band.top) != band.high {
            return false;
        }
        // South end: walkable ground at its own level.
        if face_band(raw, x, south_y).is_some() || raw(x, south_y) != south_level {
            return false;
        }
        true
    }

    /// Resolve the geometry of one cell using a raw-level oracle.
    pub(crate) fn geom_with<R: Fn(i32, i32) -> u8>(&self, raw: &R, x: i32, y: i32) -> Geom {
        let Some(band) = face_band(raw, x, y) else {
            let level = raw(x, y);
            return Geom {
                kind: CellKind::Ground,
                level,
                low: level,
                top_y: y,
                depth: 0,
                row: 0,
            };
        };
        // The cell right after the band is walkable ground at its own raw level (which
        // can be lower or higher than the band's low boundary: a compressed cliff or a
        // short shelf). It is the only possible south end of a ramp.
        let south_y = band.top + band.depth as i32 + 1;
        let south_level = raw(x, south_y);
        if self.ramp_candidate(x, band.top, band.depth, south_level)
            && self.ramp_eligible_band(raw, x, &band, south_y, south_level)
        {
            return Geom {
                kind: CellKind::Ramp,
                level: band.high,
                low: south_level,
                top_y: band.top,
                depth: band.depth,
                row: band.row,
            };
        }
        // Not climbable here: a plain face slice of its band.
        Geom {
            kind: CellKind::Face,
            level: band.high,
            low: band.low,
            top_y: band.top,
            depth: band.depth,
            row: band.row,
        }
    }

    #[inline]
    pub(crate) fn make_cell(kind: CellKind, biome: Biome, g: Geom) -> Cell {
        Cell {
            kind,
            biome,
            level: g.level,
            low_level: g.low,
            band_top_y: g.top_y,
            band_depth: g.depth,
            row: g.row,
        }
    }

    /// Full cell description at world cell coordinates. Exact (uncached): each call
    /// recomputes the small raw-level neighbourhood it needs.
    pub fn cell(&self, cx: i32, cy: i32) -> Cell {
        let raw = |x: i32, y: i32| self.raw_level(x, y);
        let g = self.geom_with(&raw, cx, cy);
        let top = g.top_y;
        let biome = self.biome_at_climate(cx, top);
        Self::make_cell(g.kind, biome, g)
    }

    /// Cell containing a world pixel point.
    pub fn cell_at_px(&self, x: f32, y: f32) -> Cell {
        self.cell(cell_x(x), cell_y(y))
    }
}

impl CellSource for TerrainEngine {
    fn cell_at(&self, cx: i32, cy: i32) -> Cell {
        self.cell(cx, cy)
    }
}

impl CellSource for ChunkData {
    fn cell_at(&self, cx: i32, cy: i32) -> Cell {
        let lx = cx - self.cx * CHUNK_CELLS;
        let ly = cy - self.cy * CHUNK_CELLS;
        if lx >= 0 && ly >= 0 && lx < CHUNK_CELLS && ly < CHUNK_CELLS {
            self.cells[(ly * CHUNK_CELLS + lx) as usize]
        } else {
            FALLBACK_CELL
        }
    }
}

/// A cached rectangle of cells for fast sweeps, AI or tests.
///
/// The core rectangle `(core_x0, core_y0, core_w, core_h)` is exact, as is a margin of
/// [`CELL_GRID_PAD`] cells around it. Traversal queries should target cells inside the
/// core so their landing scan stays within the generated margin.
#[derive(Clone, Debug)]
pub struct CellGrid {
    core_x0: i32,
    core_y0: i32,
    core_w: i32,
    core_h: i32,
    gx0: i32,
    gy0: i32,
    gw: i32,
    gh: i32,
    cells: Vec<Cell>,
}

impl CellGrid {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_parts(
        core_x0: i32,
        core_y0: i32,
        core_w: i32,
        core_h: i32,
        gx0: i32,
        gy0: i32,
        gw: i32,
        gh: i32,
        cells: Vec<Cell>,
    ) -> Self {
        Self { core_x0, core_y0, core_w, core_h, gx0, gy0, gw, gh, cells }
    }

    /// Any generated cell (core plus the [`CELL_GRID_PAD`] margin), if present.
    #[inline]
    pub fn cell(&self, cx: i32, cy: i32) -> Option<&Cell> {
        let lx = cx - self.gx0;
        let ly = cy - self.gy0;
        if lx >= 0 && ly >= 0 && lx < self.gw && ly < self.gh {
            Some(&self.cells[(ly * self.gw + lx) as usize])
        } else {
            None
        }
    }

    /// Is this cell inside the requested core rectangle?
    #[inline]
    pub fn in_core(&self, cx: i32, cy: i32) -> bool {
        cx >= self.core_x0
            && cy >= self.core_y0
            && cx < self.core_x0 + self.core_w
            && cy < self.core_y0 + self.core_h
    }

    pub fn core_origin(&self) -> (i32, i32) {
        (self.core_x0, self.core_y0)
    }

    pub fn core_size(&self) -> (i32, i32) {
        (self.core_w, self.core_h)
    }
}

impl CellSource for CellGrid {
    fn cell_at(&self, cx: i32, cy: i32) -> Cell {
        self.cell(cx, cy).copied().unwrap_or(FALLBACK_CELL)
    }
}

/// World-pixel height of a cell's walkable surface at pixel row `y_px`.
///
/// Ground: `level · 16`. Ramp: linear from `H·16` at the band's north pixel edge to
/// `B·16` at its south pixel edge. Face: its low level (not walkable; only used as a
/// fallback value).
#[inline]
pub fn cell_surface_z(cell: &Cell, y_px: f32) -> f32 {
    match cell.kind {
        CellKind::Ground => cell.level as f32 * TIER_PX,
        CellKind::Ramp => {
            let top_px = (cell.band_top_y as f32 + 1.0) * CELL_PX_F;
            let depth = cell.band_depth.max(1) as f32;
            let span = depth * CELL_PX_F;
            let t = ((y_px - top_px) / span).clamp(0.0, 1.0);
            (cell.level as f32 * (1.0 - t) + cell.low_level as f32 * t) * TIER_PX
        }
        CellKind::Face => cell.low_level as f32 * TIER_PX,
    }
}

/// Logical ground height (px) under a world pixel point, from any cell source.
pub fn ground_z_at_px<S: CellSource + ?Sized>(src: &S, x: f32, y: f32) -> f32 {
    let cell = src.cell_at(cell_x(x), cell_y(y));
    cell_surface_z(&cell, y)
}

/// Traversal query from one feet point to another, from any cell source.
///
/// * Target ground/ramp: `z_target <= z_current + 4` is allowed; a target more than 4 px
///   below the feet becomes a `Drop`; a higher target is `Blocked`.
/// * Target face: `Blocked` unless `z_current > band_low_z + 4`, in which case the
///   landing is the first ground/ramp cell straight south of the band (through any
///   consecutive face cells), at the target's x and that cell's centre y. The outcome is
///   a `Drop` when that landing is really lower than the feet; if the ground south of the
///   band is at (or above) the feet it is `Blocked` (walking into a wall, not a drop).
///
/// Standing on a face cell as the *source* is never valid (`Blocked`).
pub fn try_step<S: CellSource + ?Sized>(src: &S, from: Px, to: Px) -> StepOutcome {
    let from_cell = src.cell_at(cell_x(from.x), cell_y(from.y));
    if from_cell.kind == CellKind::Face {
        return StepOutcome::Blocked;
    }
    let z_from = cell_surface_z(&from_cell, from.y);
    let to_cell = src.cell_at(cell_x(to.x), cell_y(to.y));
    match to_cell.kind {
        CellKind::Ground | CellKind::Ramp => {
            let z_to = cell_surface_z(&to_cell, to.y);
            if z_to > z_from + STEP_TOLERANCE_PX {
                StepOutcome::Blocked
            } else if z_from - z_to > STEP_TOLERANCE_PX {
                StepOutcome::Drop { landing_px: to }
            } else {
                StepOutcome::Walk
            }
        }
        CellKind::Face => {
            let low_z = to_cell.low_level as f32 * TIER_PX;
            if z_from <= low_z + STEP_TOLERANCE_PX {
                return StepOutcome::Blocked;
            }
            // Land on the first ground/ramp cell south of this face band, scanning
            // through consecutive face cells. A face run is at most 3 cells tall
            // (levels 0..=3), so this loop is bounded in practice.
            let tx = cell_x(to.x);
            let mut ly = to_cell.band_top_y + to_cell.band_depth as i32 + 1;
            for _ in 0..8 {
                let c = src.cell_at(tx, ly);
                if c.kind != CellKind::Face {
                    let landing_px = Px::new(to.x, (ly as f32 + 0.5) * CELL_PX_F);
                    // Only a real drop if the landing is actually lower than the feet.
                    // A band can end on ground higher than its low boundary (a ledge
                    // inside a cliff); walking into such a face is simply blocked.
                    let z_land = cell_surface_z(&c, landing_px.y);
                    return if z_from - z_land > STEP_TOLERANCE_PX {
                        StepOutcome::Drop { landing_px }
                    } else {
                        StepOutcome::Blocked
                    };
                }
                ly += 1;
            }
            StepOutcome::Blocked
        }
    }
}

impl TerrainEngine {
    /// Logical ground height (px) under a world pixel point.
    pub fn ground_z_at_px(&self, x: f32, y: f32) -> f32 {
        ground_z_at_px(self, x, y)
    }

    /// Traversal query (see [`try_step`]).
    pub fn try_step(&self, from: Px, to: Px) -> StepOutcome {
        try_step(self, from, to)
    }
}

impl CellGrid {
    /// Logical ground height (px) under a world pixel point, using cached cells.
    pub fn ground_z_at_px(&self, x: f32, y: f32) -> f32 {
        ground_z_at_px(self, x, y)
    }

    /// Traversal query (see [`try_step`]), using cached cells.
    pub fn try_step(&self, from: Px, to: Px) -> StepOutcome {
        try_step(self, from, to)
    }
}

// ============================================================================
// Directed reachability (real traversal, not an undirected walkability flood)
// ============================================================================

/// Result of a directed reachability query from one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReachStats {
    /// Walkable cells (Ground or Ramp) reachable from the start with real traversal.
    pub reachable: usize,
    /// Walkable cells in the queried rectangle.
    pub walkable: usize,
    /// Reachable ramp cells.
    pub ramps: usize,
    /// Bitmask of Ground levels present among the reachable cells.
    pub levels_mask: u8,
}

impl ReachStats {
    /// `reachable / walkable` (0 when the rectangle has no walkable cells).
    pub fn ratio(&self) -> f32 {
        self.reachable as f32 / self.walkable.max(1) as f32
    }

    pub fn distinct_levels(&self) -> u32 {
        self.levels_mask.count_ones()
    }
}

impl Default for ReachStats {
    fn default() -> Self {
        Self { reachable: 0, walkable: 0, ramps: 0, levels_mask: 0 }
    }
}

/// Directed walkability graph over a cell rectangle, built from real [`try_step`]
/// queries across shared cell edges.
///
/// * Nodes are walkable (Ground/Ramp) cells; non-walkable cells are never entered.
/// * An edge `u → v` exists when the explorer can cross the shared edge of `u` and `v`
///   at one of three sample points (4, 8 or 12 px along the edge): `try_step` from a
///   point 0.5 px inside `u` to the matching point 0.5 px inside `v` must return `Walk`
///   or `Drop`. Both directions are tested separately, so:
///   * drops are one-way (a lower cell never gets an edge back up),
///   * ramps connect their north and south ground cells in both directions,
///   * higher Ground or a Face next to the walkable cell never yields an edge.
///
/// The graph is exact for the sampled crossings; passing `pos` of a sample search is
/// the same test the runtime uses. Built once and reusable for many BFS starts.
#[derive(Clone, Debug)]
pub struct ReachMap {
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    cells: Vec<Cell>,
    index: Vec<u32>,
    walkable: Vec<(i32, i32)>,
    adj: Vec<Vec<u32>>,
}

impl ReachMap {
    /// `(x0, y0, width, height)` of the cell rectangle.
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        (self.x0, self.y0, self.w, self.h)
    }

    pub fn walkable_cells(&self) -> &[(i32, i32)] {
        &self.walkable
    }

    #[inline]
    pub fn cell(&self, cx: i32, cy: i32) -> Option<&Cell> {
        let lx = cx - self.x0;
        let ly = cy - self.y0;
        if lx >= 0 && ly >= 0 && lx < self.w && ly < self.h {
            Some(&self.cells[(ly * self.w + lx) as usize])
        } else {
            None
        }
    }

    #[inline]
    fn index_of(&self, cx: i32, cy: i32) -> Option<usize> {
        let lx = cx - self.x0;
        let ly = cy - self.y0;
        if lx >= 0 && ly >= 0 && lx < self.w && ly < self.h {
            let i = self.index[(ly * self.w + lx) as usize];
            if i != u32::MAX { Some(i as usize) } else { None }
        } else {
            None
        }
    }

    fn visited(&self, start: (i32, i32)) -> Vec<bool> {
        let n = self.walkable.len();
        let mut seen = vec![false; n];
        let Some(s) = self.index_of(start.0, start.1) else {
            return seen;
        };
        let mut queue = std::collections::VecDeque::with_capacity(64);
        seen[s] = true;
        queue.push_back(s as u32);
        while let Some(u) = queue.pop_front() {
            for &v in &self.adj[u as usize] {
                let vi = v as usize;
                if !seen[vi] {
                    seen[vi] = true;
                    queue.push_back(v);
                }
            }
        }
        seen
    }

    /// Reachable walkable cells from `start`, sorted row-major (deterministic).
    pub fn reachable_cells(&self, start: (i32, i32)) -> Vec<(i32, i32)> {
        let seen = self.visited(start);
        let mut out: Vec<(i32, i32)> = self
            .walkable
            .iter()
            .zip(seen.iter())
            .filter_map(|(&(cx, cy), &s)| if s { Some((cx, cy)) } else { None })
            .collect();
        out.sort_unstable_by_key(|&(cx, cy)| (cy, cx));
        out
    }

    /// Directed reachability statistics from the cell containing the world pixel point
    /// `start_px` (feet position). A point in a non-walkable cell yields an all-zero
    /// `reachable`.
    pub fn stats_from_px(&self, start_px: Px) -> ReachStats {
        self.stats_from((cell_x(start_px.x), cell_y(start_px.y)))
    }

    /// Directed reachability statistics from a start cell.
    pub fn stats_from(&self, start: (i32, i32)) -> ReachStats {
        let seen = self.visited(start);
        let mut stats = ReachStats { walkable: self.walkable.len(), ..Default::default() };
        for (&(cx, cy), &s) in self.walkable.iter().zip(seen.iter()) {
            if !s {
                continue;
            }
            stats.reachable += 1;
            let c = &self.cells[((cy - self.y0) * self.w + (cx - self.x0)) as usize];
            match c.kind {
                CellKind::Ramp => stats.ramps += 1,
                CellKind::Ground => stats.levels_mask |= 1 << c.level,
                CellKind::Face => {}
            }
        }
        stats
    }
}

/// True when the explorer can cross the shared edge from `from_cell` to `to_cell`
/// (adjacent cells) at one of three sample points along that edge.
fn edge_open(grid: &CellGrid, from_cell: (i32, i32), to_cell: (i32, i32)) -> bool {
    let (cx, cy) = from_cell;
    let dx = to_cell.0 - cx;
    let dy = to_cell.1 - cy;
    for t in [4.0f32, 8.0, 12.0] {
        let (from, to) = if dx != 0 {
            let bx = if dx > 0 { (cx + 1) as f32 * CELL_PX_F } else { cx as f32 * CELL_PX_F };
            let y = cy as f32 * CELL_PX_F + t;
            (Px::new(bx - dx as f32 * 0.5, y), Px::new(bx + dx as f32 * 0.5, y))
        } else {
            let by = if dy > 0 { (cy + 1) as f32 * CELL_PX_F } else { cy as f32 * CELL_PX_F };
            let x = cx as f32 * CELL_PX_F + t;
            (Px::new(x, by - dy as f32 * 0.5), Px::new(x, by + dy as f32 * 0.5))
        };
        if grid.try_step(from, to) != StepOutcome::Blocked {
            return true;
        }
    }
    false
}

impl TerrainEngine {
    /// Build the directed reachability graph for the cell rectangle
    /// `(x0, y0, width, height)`. The rectangle is the graph's node set; traversal
    /// queries stay inside it (the cached grid carries [`CELL_GRID_PAD`] cells of exact
    /// margin for face landing scans).
    pub fn reach_map(&self, x0: i32, y0: i32, w: i32, h: i32) -> ReachMap {
        let w = w.max(0);
        let h = h.max(0);
        let grid = self.cell_grid(x0, y0, w, h);
        let count = (w * h) as usize;
        let mut cells = Vec::with_capacity(count);
        let mut index = vec![u32::MAX; count];
        let mut walkable: Vec<(i32, i32)> = Vec::new();
        for ly in 0..h {
            for lx in 0..w {
                let c = grid.cell(x0 + lx, y0 + ly).copied().unwrap_or(FALLBACK_CELL);
                cells.push(c);
                if c.is_walkable() {
                    index[(ly * w + lx) as usize] = walkable.len() as u32;
                    walkable.push((x0 + lx, y0 + ly));
                }
            }
        }
        let mut adj = vec![Vec::new(); walkable.len()];
        for (i, &(cx, cy)) in walkable.iter().enumerate() {
            // East and south neighbours only; both directions are tested per pair.
            for (dx, dy) in [(1, 0), (0, 1)] {
                let (nx, ny) = (cx + dx, cy + dy);
                if nx >= x0 + w || ny >= y0 + h {
                    continue;
                }
                let j = index[((ny - y0) * w + (nx - x0)) as usize];
                if j == u32::MAX {
                    continue;
                }
                if edge_open(&grid, (cx, cy), (nx, ny)) {
                    adj[i].push(j);
                }
                if edge_open(&grid, (nx, ny), (cx, cy)) {
                    adj[j as usize].push(i as u32);
                }
            }
        }
        ReachMap { x0, y0, w, h, cells, index, walkable, adj }
    }

    /// Reachable walkable cells from the feet point `start_px` inside the rectangle
    /// `(x0, y0, w, h)`, using real traversal (directed: drops are one-way).
    pub fn reachable_cells(&self, start_px: Px, x0: i32, y0: i32, w: i32, h: i32) -> Vec<(i32, i32)> {
        let map = self.reach_map(x0, y0, w, h);
        map.reachable_cells((cell_x(start_px.x), cell_y(start_px.y)))
    }

    /// Directed reachability statistics from the feet point `start_px` inside the
    /// rectangle `(x0, y0, w, h)`, using real traversal.
    pub fn reachable_stats(&self, start_px: Px, x0: i32, y0: i32, w: i32, h: i32) -> ReachStats {
        let map = self.reach_map(x0, y0, w, h);
        map.stats_from_px(start_px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Face test using an explicit lookback (independent re-implementation of the scan).
    fn scan_face(raw: &dyn Fn(i32, i32) -> u8, x: i32, y: i32, lookback: i32) -> bool {
        let mut g = y - lookback;
        while g <= y {
            let h = raw(x, g);
            let l = raw(x, g + 1);
            if l < h {
                let d = (h - l) as i32;
                if y > g && y <= g + d {
                    return true;
                }
                g += d + 1;
            } else {
                g += 1;
            }
        }
        false
    }

    #[test]
    fn band_scan_is_independent_of_lookback_on_generated_terrain() {
        let mut checked = 0u64;
        let mut mismatches = [0u64; 4];
        let looks = [4i32, 6, 8, 32];
        for seed in [7u64, 42, 1337, 2025, 31, 9001, 123_456, 5] {
            let e = TerrainEngine::new(seed);
            let grid = e.cell_grid(-36, -36, 72, 72);
            let raw = |x: i32, y: i32| e.raw_level(x, y);
            for cy in -30..30 {
                for cx in -30..30 {
                    let is_face = grid.cell(cx, cy).unwrap().kind != CellKind::Ground;
                    checked += 1;
                    for (i, look) in looks.iter().enumerate() {
                        if scan_face(&raw, cx, cy, *look) != is_face {
                            mismatches[i] += 1;
                        }
                    }
                }
            }
        }
        println!(
            "band-scan lookback convergence: {checked} cells over 8 seeds; mismatches vs lookback {looks:?}: {mismatches:?}"
        );
        // FACE_LOOKBACK is 16; generated terrain converges for every lookback >= 8.
        for i in 1..looks.len() {
            assert_eq!(mismatches[i], 0, "classification differs with lookback {}", looks[i]);
        }
        assert_eq!(mismatches[1], 0);
    }

    #[test]
    fn face_bands_do_not_overlap_on_a_bumpy_column() {
        // Reviewer's adversarial column (seed 42, x = -187): raw y=-4..=5 was
        // [2,2,2,3,1,3,2,0,0,0,0] with a 5-cell stacked face run at y=0..=4.
        // Band scan from the ground cell at y=-1 (raw 3):
        //   y=-1..=1 : band top -1, H=3, B=1, depth 2  -> cells 0, 1 are Face
        //   y=2      : Ground at raw 2
        //   y=2..=4  : band top 2, H=2, B=0, depth 2   -> cells 3, 4 are Face
        //   y=5      : Ground at 0
        // So the old run is split into two bands of depth 2; max run length is 2.
        let col = |_x: i32, y: i32| -> u8 {
            match y {
                i32::MIN..=-2 => 2,
                -1 => 3,
                0 => 1,
                1 => 3,
                2 => 2,
                3 => 0,
                4 => 0,
                _ => 0,
            }
        };
        let b0 = face_band(&col, -187, 0).expect("cell 0 is face");
        assert_eq!(
            (b0.top, b0.high, b0.low, b0.depth, b0.row),
            (-1, 3, 1, 2, 1)
        );
        let b1 = face_band(&col, -187, 1).expect("cell 1 is face");
        assert_eq!(
            (b1.top, b1.high, b1.low, b1.depth, b1.row),
            (-1, 3, 1, 2, 2)
        );
        assert!(face_band(&col, -187, 2).is_none(), "cell 2 is the shelf ground");
        let b3 = face_band(&col, -187, 3).expect("cell 3 is face");
        assert_eq!(
            (b3.top, b3.high, b3.low, b3.depth, b3.row),
            (2, 2, 0, 2, 1)
        );
        let b4 = face_band(&col, -187, 4).expect("cell 4 is face");
        assert_eq!((b4.top, b4.depth, b4.row), (2, 2, 2));
        assert!(face_band(&col, -187, 5).is_none(), "cell 5 is ground again");
        // No band can ever cover more than MAX_FACE_RUN cells.
        for y in -8..8 {
            if let Some(b) = face_band(&col, -187, y) {
                assert!(b.depth <= MAX_FACE_RUN, "band depth {} exceeds cap", b.depth);
                assert!(b.row >= 1 && b.row <= b.depth);
                assert_eq!(b.depth, b.high - b.low);
            }
        }
    }
}
