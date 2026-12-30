//! Reachability gating on a sampled, directed walk graph (no gameplay cells).
//!
//! A grid of samples (default 4 px spacing) over a window around a point is linked into
//! a directed graph: an edge `A → B` exists when the **graph rule** allows walking from
//! `A` toward `B` (height rise within `STEP_UP + slope_limit · step`, wall destinations
//! only entered downhill — the same structural wall predicate and walk allowance as
//! [`crate::movement::try_step`], minus the feet box and at 4 px sample spacing). Drops
//! are one-way, so reachability is directed; flood-fill from the sample nearest the query
//! point gives the reachable set.
//!
//! **This graph is an optimistic approximation of the real walker.** It ignores the 9×5
//! feet box, resolves a drop at the neighbouring sample rather than at the real landing,
//! and only inspects slopes at the sample points. [`real_reach_count`] runs the same
//! flood-fill with the *real* [`crate::movement::advance_explorer`] (substeps, corner
//! vetoes, drops); the contract tests check that every spawn / biome-sample landing also
//! has a large real-walker component, and the gating thresholds sit far below both
//! numbers. `ReachReport::unreachable_standable` is informational only.
//!
//! [`SmoothTerrain::find_spawn`] and [`SmoothTerrain::find_biome_sample`] enforce their
//! gates in code (strict candidates are tracked separately from fallbacks), so no
//! teleport lands in a trap.

use crate::biome::Biome;
use crate::field::{
    MAX_Z, NodeGrid, Sample, SmoothTerrain, TILE_PX, height_of, in_transition, is_water,
    ramp_mask_from_trail, slope_mag_of, tier_of_z, STEP_UP,
};
use crate::movement::{GridField, HeightField, Px};

/// Spacing of the reachability sample grid in px.
pub const REACH_STEP: f32 = 4.0;
/// Half-size (in samples) of the spawn reachability window: 97×97 samples ≈ 384 px.
pub const SPAWN_HALF: i32 = 48;
/// Half-size (in samples) of the biome-sample reachability window: 81×81 ≈ 320 px.
pub const SAMPLE_HALF: i32 = 40;
/// Minimum reachable samples required for a spawn (× 16 px² each ≈ 24 000 px²).
pub const SPAWN_REACH_MIN: usize = 1500;
/// Minimum reachable samples required for a biome sample landing.
pub const SAMPLE_REACH_MIN: usize = 1500;
/// Minimum reachable ramp-slope samples near a spawn.
pub const SPAWN_RAMP_MIN: usize = 6;
/// Minimum reachable cliff-lip samples near a spawn.
pub const SPAWN_CLIFF_MIN: usize = 3;
/// Minimum number of distinct height tiers reachable from a spawn.
pub const SPAWN_TIERS_MIN: u32 = 2;
/// Minimum reachable share (percent) of the biome-sample reach window.
pub const SAMPLE_REACH_SHARE_MIN: usize = 60;
/// Hard cap on reachability reports evaluated by [`SmoothTerrain::find_spawn`].
pub const SPAWN_MAX_EVALS: usize = 70;
/// Spawn candidates must lie within this many px of a trail (so a ramp corridor and
/// a tier crossing are usually inside the reachability window).
pub const SPAWN_NEAR_TRAIL: f32 = 190.0;
/// A sample is "standable ground" when its local gradient is at most this (px/px).
pub const STANDABLE_SLOPE: f32 = 1.0;

/// Reachability statistics around one point.
#[derive(Clone, Debug)]
pub struct ReachReport {
    pub center: Px,
    pub step: f32,
    pub half: i32,
    /// Total samples in the window.
    pub samples: usize,
    /// Samples reachable from the sample nearest `center` in the sampled graph (an
    /// optimistic approximation of the real walker; see the module docs).
    pub reachable: usize,
    /// Samples on ground gentle enough to stand on (gradient ≤ `STANDABLE_SLOPE`).
    pub standable: usize,
    /// Standable samples the graph does not reach (informational; the graph and the
    /// real walker can differ by a few percent).
    pub unreachable_standable: usize,
    /// Bitmask of height tiers among reachable samples (`1 << tier`).
    pub tier_mask: u16,
    /// Tier of the sample nearest `center`.
    pub start_tier: u8,
    /// Reachable samples standing on a ramp slope inside a ramp strip.
    pub ramp_samples: usize,
    /// Reachable samples with a drop of > 8 px within one sample step to the south.
    pub cliff_lips: usize,
    /// Reachable samples with a drop of > 8 px to any 4-neighbour.
    pub cliffs: usize,
}

/// Height-only reachability sweep; works on any [`HeightField`].
///
/// `field.ramp_mask_at` supplies the ramp-strip mask (0 for synthetic fields).
pub fn reach_report_on<H: HeightField + ?Sized>(
    field: &H,
    center: Px,
    step: f32,
    half: i32,
) -> ReachReport {
    let n = (2 * half + 1) as usize;
    let ox = center.x - half as f32 * step;
    let oy = center.y - half as f32 * step;

    // 1. Sample heights.
    let mut hz = vec![0.0f32; n * n];
    let mut steep = vec![false; n * n];
    for j in 0..n {
        let y = oy + j as f32 * step;
        for i in 0..n {
            let x = ox + i as f32 * step;
            hz[j * n + i] = field.height_at(x, y);
            steep[j * n + i] = field.is_cliff_at(x, y);
        }
    }

    // 2. Local gradient per sample (central differences on the sample grid).
    let mut slope = vec![0.0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let il = i.saturating_sub(1);
            let ir = (i + 1).min(n - 1);
            let ju = j.saturating_sub(1);
            let jd = (j + 1).min(n - 1);
            let sx = (hz[j * n + ir] - hz[j * n + il]) / ((ir - il).max(1) as f32 * step);
            let sy = (hz[jd * n + i] - hz[ju * n + i]) / ((jd - ju).max(1) as f32 * step);
            slope[j * n + i] = (sx * sx + sy * sy).sqrt();
        }
    }

    // 3. Directed flood fill from the sample nearest to `center`.
    let si = ((center.x - ox) / step).round().clamp(0.0, (n - 1) as f32) as usize;
    let sj = ((center.y - oy) / step).round().clamp(0.0, (n - 1) as f32) as usize;
    let start = sj * n + si;
    let mut visited = vec![false; n * n];
    let mut queue: Vec<u32> = Vec::with_capacity(n * n);
    visited[start] = true;
    queue.push(start as u32);
    let mut head = 0usize;
    while head < queue.len() {
        let idx = queue[head] as usize;
        head += 1;
        let j = idx / n;
        let i = idx % n;
        let z0 = hz[idx];
        let x0 = ox + i as f32 * step;
        let y0 = oy + j as f32 * step;
        for (di, dj) in [(0i32, 1i32), (0, -1), (1, 0), (-1, 0)] {
            let ni = i as i32 + di;
            let nj = j as i32 + dj;
            if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                continue;
            }
            let nidx = nj as usize * n + ni as usize;
            let z1 = hz[nidx];
            // Height tolerances scale with the field's walk slope limit, exactly like
            // `try_step`: walkable soft/ramp banks are not cut off by the absolute
            // STEP_UP curb allowance.
            let lim = field
                .slope_limit_at(x0, y0)
                .max(field.slope_limit_at(ox + ni as f32 * step, oy + nj as f32 * step));
            if z1 > z0 + STEP_UP + lim * step {
                continue;
            }
            // A higher wall between the two samples still blocks (sample the midpoint).
            let zm = field.height_at(
                x0 + di as f32 * step * 0.5,
                y0 + dj as f32 * step * 0.5,
            );
            if zm > z0 + STEP_UP + lim * step * 0.5 {
                continue;
            }
            // Wall destinations only accept a fall into them.
            if steep[nidx] && !(z1 < z0 - 0.75) {
                continue;
            }
            if !visited[nidx] {
                visited[nidx] = true;
                queue.push(nidx as u32);
            }
        }
    }

    // 4. Statistics.
    let mut rep = ReachReport {
        center,
        step,
        half,
        samples: n * n,
        reachable: queue.len(),
        standable: 0,
        unreachable_standable: 0,
        tier_mask: 0,
        start_tier: 0,
        ramp_samples: 0,
        cliff_lips: 0,
        cliffs: 0,
    };
    // Height = base ± micro + TIER_PX·tier, so floor(z / TIER_PX) is the tier.
    let tier_of = |z: f32| -> u8 { tier_of_z(z) };
    rep.start_tier = tier_of(hz[start]);
    for j in 0..n {
        for i in 0..n {
            let idx = j * n + i;
            let stand = slope[idx] <= STANDABLE_SLOPE;
            if stand {
                rep.standable += 1;
                if !visited[idx] {
                    rep.unreachable_standable += 1;
                }
            }
            if !visited[idx] {
                continue;
            }
            let tier = tier_of(hz[idx]);
            rep.tier_mask |= 1u16 << tier;
            if stand {
                let wx = ox + i as f32 * step;
                let wy = oy + j as f32 * step;
                if field.ramp_mask_at(wx, wy) > 0.6 && slope[idx] > 0.12 {
                    rep.ramp_samples += 1;
                }
            }
            let mut drop_any = false;
            for (di, dj) in [(0i32, 1i32), (0, -1), (1, 0), (-1, 0)] {
                let ni = i as i32 + di;
                let nj = j as i32 + dj;
                if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                    continue;
                }
                let dz = hz[idx] - hz[nj as usize * n + ni as usize];
                if dz > 8.0 {
                    drop_any = true;
                    if dj == 1 && di == 0 {
                        rep.cliff_lips += 1;
                    }
                }
            }
            if drop_any {
                rep.cliffs += 1;
            }
        }
    }
    rep
}

/// A terrain-rich sample found for one biome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeSample {
    pub biome: Biome,
    pub tile_x: i32,
    pub tile_y: i32,
    /// Walkable landing point (world px) inside the tile.
    pub pos: Px,
    pub z: f32,
    /// Share of the tile's probes that are this biome (`0..=1`).
    pub biome_share: f32,
    /// Reachable samples in the 81×81 reach window around `pos`.
    pub reachable: usize,
    pub tier_mask: u16,
    pub ramp_samples: usize,
    pub cliff_lips: usize,
    /// Tier changes among the tile's coarse probes (richness).
    pub cliffs: u32,
    /// Reachable ramp-slope samples around the landing.
    pub ramps: u32,
    pub tiles_scanned: u32,
}

/// Grid offset of the `k`-th tile on the Chebyshev ring `ring` around the origin.
fn ring_offset(ring: i32, k: i32) -> (i32, i32) {
    if ring == 0 {
        return (0, 0);
    }
    let side = k / (2 * ring);
    let t = k % (2 * ring);
    match side {
        0 => (t - ring, -ring),
        1 => (ring, t - ring),
        2 => (ring - t, ring),
        _ => (-ring, ring - t),
    }
}

/// Screen tile `(tx, ty)` that a world point `(x, y)` is drawn in: columns are world x,
/// rows are the projected `screen_y = y − z`. Floor semantics work for negative values.
#[inline]
pub fn tile_of_point(x: f32, screen_y: f32) -> (i32, i32) {
    (
        (x / TILE_PX as f32).floor() as i32,
        (screen_y / TILE_PX as f32).floor() as i32,
    )
}

/// Flood-fill the sample grid `[center ± half·step]` using the **real walker**
/// ([`crate::movement::advance_explorer`]: 2 px substeps, 9×5 feet box, drop landings)
/// instead of the graph rule. An edge `A → B` counts only when walking from `A` toward
/// the neighbouring sample `B` really ends on `B`, or when a drop carries the walker at
/// least as far as `B` along the same axis. This is a conservative lower bound of what
/// the player can reach; it returns the number of reachable samples.
pub fn real_reach_count<H: HeightField + ?Sized>(
    field: &H,
    center: Px,
    step: f32,
    half: i32,
) -> usize {
    let n = (2 * half + 1) as usize;
    let ox = center.x - half as f32 * step;
    let oy = center.y - half as f32 * step;
    let si = ((center.x - ox) / step).round().clamp(0.0, (n - 1) as f32) as usize;
    let sj = ((center.y - oy) / step).round().clamp(0.0, (n - 1) as f32) as usize;
    let start = sj * n + si;
    let mut visited = vec![false; n * n];
    let mut queue: Vec<u32> = Vec::with_capacity(n * n);
    visited[start] = true;
    queue.push(start as u32);
    let mut head = 0usize;
    while head < queue.len() {
        let idx = queue[head] as usize;
        head += 1;
        let j = idx / n;
        let i = idx % n;
        let a = Px::new(ox + i as f32 * step, oy + j as f32 * step);
        for (di, dj) in [(0i32, 1i32), (0, -1), (1, 0), (-1, 0)] {
            let ni = i as i32 + di;
            let nj = j as i32 + dj;
            if ni < 0 || nj < 0 || ni >= n as i32 || nj >= n as i32 {
                continue;
            }
            let nidx = nj as usize * n + ni as usize;
            if visited[nidx] {
                continue;
            }
            let out = crate::movement::advance_explorer(
                field,
                a,
                (di as f32 * step, dj as f32 * step),
            );
            let reached = match out.drop {
                // A drop carries the walker along (di, dj): it must end at or past B.
                Some(d) => {
                    (d.landing.x - a.x) * di as f32 + (d.landing.y - a.y) * dj as f32
                        >= step - 0.75
                }
                None => (out.pos.x - (a.x + di as f32 * step)).abs()
                    + (out.pos.y - (a.y + dj as f32 * step)).abs()
                    <= 0.75,
            };
            if reached {
                visited[nidx] = true;
                queue.push(nidx as u32);
            }
        }
    }
    queue.len()
}

impl SmoothTerrain {
    /// Reachability report on the terrain, using a precomputed lattice block for speed.
    pub fn reach_report(&self, center: Px, step: f32, half: i32) -> ReachReport {
        let m = half as f32 * step + step + 8.0;
        let nodes = NodeGrid::new(self, center.x - m, center.y - m, center.x + m, center.y + m);
        let gf = GridField { nodes: &nodes };
        reach_report_on(&gf, center, step, half)
    }

    /// Reachability measured with the real walker (`advance_explorer`) on the same
    /// sample grid; conservative lower bound of [`SmoothTerrain::reach_report`].
    pub fn real_reach_count(&self, center: Px, step: f32, half: i32) -> usize {
        let m = half as f32 * step + step + 8.0;
        let nodes = NodeGrid::new(self, center.x - m, center.y - m, center.x + m, center.y + m);
        let gf = GridField { nodes: &nodes };
        real_reach_count(&gf, center, step, half)
    }

    /// Sample at `(x, y)` if it is gentle, dry, standable ground (not on a cliff
    /// transition, trail/ramp corridor or steep slope).
    pub fn gentle_ground_at(&self, x: f32, y: f32, max_slope: f32) -> Option<Sample> {
        let s = self.sample_at(x, y);
        if ramp_mask_from_trail(s.trail) > 0.3 {
            return None;
        }
        if slope_mag_of(&s) > max_slope {
            return None;
        }
        if in_transition(&s, 0.03, 0.97) {
            return None;
        }
        if height_of(&s) > MAX_Z - 8.0 {
            return None;
        }
        Some(s)
    }

    /// Find a pleasant spawn point near the world origin.
    ///
    /// Candidates are checked on expanding rings (44 px steps, up to 1760 px) around
    /// `(0, 0)`; the first eligible ones (gentle, dry, standable ground) get a full
    /// reachability report. The hard gates are enforced *by construction*: candidates
    /// that pass them (reachable samples ≥ [`SPAWN_REACH_MIN`], ≥ [`SPAWN_TIERS_MIN`]
    /// distinct tiers, ≥ [`SPAWN_RAMP_MIN`] reachable ramp-slope samples, ≥
    /// [`SPAWN_CLIFF_MIN`] reachable cliff lips) are tracked separately from fallbacks
    /// and the best strict candidate is always returned when one exists (the search
    /// stops after 6 strict candidates or [`SPAWN_MAX_EVALS`] reports). Only when the
    /// whole window holds no strict candidate does it fall back to the best validated
    /// candidate that still has a large reachable component (≥ [`SPAWN_REACH_MIN`]);
    /// the origin is the last resort. Deterministic per seed.
    pub fn find_spawn(&self) -> Px {
        use std::f32::consts::TAU;
        let mut cands: Vec<Px> = Vec::new();
        cands.push(Px::new(0.0, 0.0));
        for ring in 1..=40 {
            let radius = ring as f32 * 44.0;
            let count = 6 + ring * 4;
            for k in 0..count {
                let ang = (k as f32 / count as f32) * TAU + ring as f32 * 0.618 + 0.37;
                cands.push(Px::new(radius * ang.cos(), radius * ang.sin()));
            }
        }
        let mut best_strict: Option<(f32, Px)> = None;
        let mut best_fallback: Option<(f32, usize, Px)> = None;
        let mut evals = 0usize;
        let mut strict_found = 0usize;
        for cand in cands {
            if strict_found >= 3 || evals >= SPAWN_MAX_EVALS {
                break;
            }
            if self.gentle_ground_at(cand.x, cand.y, 0.5).is_none() {
                continue;
            }
            let cs = self.sample_at(cand.x, cand.y);
            if is_water(self.biome_at(cand.x, cand.y), &cs) || cs.river < 1.25 {
                continue;
            }
            // Cheap promise check: a tier boundary crossed north–south within the reach
            // window (i.e. a south-facing cliff with lips nearby). Skipping open flats
            // keeps the number of expensive reach reports small.
            let q_n = self.land_q(cand.x, cand.y - 150.0);
            let q_s = self.land_q(cand.x, cand.y + 150.0);
            if (q_n - q_s).abs() < 0.9 {
                continue;
            }
            let rep = self.reach_report(cand, REACH_STEP, SPAWN_HALF);
            evals += 1;
            let tiers = rep.tier_mask.count_ones();
            let score = rep.reachable as f32
                + 70.0 * rep.ramp_samples.min(80) as f32
                + 55.0 * rep.cliff_lips.min(80) as f32
                + 900.0 * tiers as f32
                + if rep.start_tier == 0 { 600.0 } else { 0.0 };
            let strict = rep.reachable >= SPAWN_REACH_MIN
                && tiers >= SPAWN_TIERS_MIN
                && rep.ramp_samples >= SPAWN_RAMP_MIN
                && rep.cliff_lips >= SPAWN_CLIFF_MIN;
            if strict {
                strict_found += 1;
                if best_strict.as_ref().is_none_or(|b| score > b.0) {
                    best_strict = Some((score, cand));
                }
            } else if best_fallback
                .as_ref()
                .is_none_or(|b| score > b.0 || (score == b.0 && rep.reachable > b.1))
            {
                best_fallback = Some((score, rep.reachable, cand));
            }
        }
        if let Some((_, p)) = best_strict {
            return p;
        }
        // No strictly gated candidate in the whole window: best validated fallback with a
        // large reachable component, else the origin (last resort only).
        if let Some((_, reachable, p)) = best_fallback {
            if reachable >= SPAWN_REACH_MIN {
                return p;
            }
        }
        // Never drop the player in the ocean at `(0, 0)`: pick the closest dry, gentle
        // land point when no cliff-adjacent spawn candidate passed in this window.
        let mut fallback_dry = Px::new(0.0, 0.0);
        for ring in 0..=40 {
            let radius = ring as f32 * 44.0;
            let count = if ring == 0 { 1 } else { 6 + ring * 4 };
            for k in 0..count {
                let ang = (k as f32 / count as f32) * TAU + ring as f32 * 0.618 + 0.37;
                let p = Px::new(radius * ang.cos(), radius * ang.sin());
                if self.gentle_ground_at(p.x, p.y, 0.5).is_some() {
                    let cs = self.sample_at(p.x, p.y);
                    if !is_water(self.biome_at(p.x, p.y), &cs) && cs.river >= 1.25 {
                        fallback_dry = p;
                        return fallback_dry;
                    }
                }
            }
        }
        fallback_dry
    }

    /// Coarse probe of one tile: biome share and tier changes (cliffs) from direct
    /// field evaluation (no lattice blocks, no trail distance), so scanning thousands
    /// of tiles stays cheap.
    fn tile_biome_probe(&self, tx: i32, ty: i32, biome: Biome) -> (f32, u32) {
        const N: usize = 5;
        let x0 = (tx * TILE_PX) as f32;
        let y0 = (ty * TILE_PX) as f32;
        let mut hits = 0u32;
        let mut tiers = [[0u8; N]; N];
        for j in 0..N {
            for i in 0..N {
                let x = x0 + 28.0 + i as f32 * 50.0;
                let y = y0 + 28.0 + j as f32 * 50.0;
                let (b, tier, _) = self.probe_at(x, y);
                if b == biome && (tier > 0 || self.coast_fast_at(x, y) <= 0.0) {
                    hits += 1;
                }
                tiers[j][i] = tier;
            }
        }
        let mut cliffs = 0u32;
        for j in 0..N - 1 {
            for i in 0..N {
                if tiers[j][i] != tiers[j + 1][i] {
                    cliffs += 1;
                }
            }
        }
        for j in 0..N {
            for i in 0..N - 1 {
                if tiers[j][i] != tiers[j][i + 1] {
                    cliffs += 1;
                }
            }
        }
        (hits as f32 / (N * N) as f32, cliffs)
    }

    /// Find a terrain-rich sample of `biome` around `near_tile` (ring search in
    /// **screen-tile** coordinates, capped at `max_tiles` scanned tiles). With the
    /// region-scale biomes a biome can span thousands of px, so pass a generous
    /// `max_tiles` (e.g. 4000–6000) to find every biome of a seed.
    ///
    /// Candidates are first scored by a coarse probe (biome share of a 5×5 world-point
    /// grid over the tile, tier changes = cliffs); the best ones are verified in code:
    /// the landing must be gentle ground (slope ≤ 0.5, not in a transition or trail
    /// corridor) of the target biome whose **projected screen tile** equals the
    /// returned tile, and its reachability report must pass both gates — at least
    /// [`SAMPLE_REACH_MIN`] reachable samples and at least [`SAMPLE_REACH_SHARE_MIN`]
    /// percent of the `(2·SAMPLE_HALF+1)²` window (never a trap).
    pub fn find_biome_sample(
        &self,
        biome: Biome,
        near_tile: (i32, i32),
        max_tiles: u32,
    ) -> Option<BiomeSample> {
        let (ntx, nty) = near_tile;
        let mut scanned = 0u32;
        let mut ring = 0i32;
        let mut cands: Vec<(f32, i32, i32)> = Vec::new();
        'rings: loop {
            let ring_tiles = if ring == 0 { 1 } else { ring * 8 };
            for k in 0..ring_tiles {
                if scanned >= max_tiles {
                    break 'rings;
                }
                let (dx, dy) = ring_offset(ring, k);
                let (tx, ty) = (ntx + dx, nty + dy);
                scanned += 1;
                // 5×5 coarse probe per tile (25 field probes ≈ a few µs): captures even
                // small biome patches that miss a single tile-centre point.
                let (share, cliffs) = self.tile_biome_probe(tx, ty, biome);
                if share >= 0.22 {
                    let score = match biome {
                        Biome::HighlandRock | Biome::SnowyAlpine => share * 100.0 + cliffs as f32 * 5.0,
                        // Flat, calm showcase tiles for plains / forests / deserts etc.
                        _ => share * 100.0 - cliffs.saturating_sub(4) as f32 * 1.5,
                    };
                    cands.push((score, tx, ty));
                    if cands.len() >= 4 && ring >= 4 {
                        cands.sort_by(|a, b| {
                            b.0.partial_cmp(&a.0)
                                .unwrap_or(std::cmp::Ordering::Equal)
                                .then((a.2, a.1).cmp(&(b.2, b.1)))
                        });
                        let top: Vec<(i32, i32)> = cands.iter().take(4).map(|c| (c.1, c.2)).collect();
                        if let Some(s) = self.verify_tiles(&top, biome, scanned) {
                            return Some(s);
                        }
                        cands.drain(..);
                    }
                }
            }
            ring += 1;
            if ring > 800 {
                break;
            }
        }
        cands.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then((a.2, a.1).cmp(&(b.2, b.1)))
        });
        let tiles: Vec<(i32, i32)> = cands.iter().take(24).map(|c| (c.1, c.2)).collect();
        self.verify_tiles(&tiles, biome, scanned)
    }

    /// Verify candidate tiles in order: first one passing every gate wins (share ≥ 0.45,
    /// gentle non-water landing of the target biome drawn inside the tile, reachability
    /// ≥ min and ≥ share of the window).
    fn verify_tiles(&self, tiles: &[(i32, i32)], biome: Biome, scanned: u32) -> Option<BiomeSample> {
        for &(tx, ty) in tiles {
            let mut one = vec![(tx, ty)];
            if let Some(s) = self.verify_biome_tiles(&mut one, biome, scanned) {
                return Some(s);
            }
        }
        None
    }

    /// Probe the 5×5 biome share of a batch of candidate tiles and verify the first one
    /// that passes every gate (share ≥ 0.45, gentle non-water landing of the target
    /// biome drawn inside the tile, reachability ≥ min and ≥ share of the window).
    fn verify_biome_tiles(
        &self,
        pending: &mut Vec<(i32, i32)>,
        biome: Biome,
        scanned: u32,
    ) -> Option<BiomeSample> {
        let batch: Vec<(i32, i32)> = pending.drain(..).collect();
        for (tx, ty) in batch {
            let (share, cliffs) = self.tile_biome_probe(tx, ty, biome);
            if share < 0.45 {
                continue;
            }
            let x0 = (tx * TILE_PX) as f32;
            let y0 = (ty * TILE_PX) as f32;
            let (nodes, climate, _trails) = self.tile_grids(tx, ty);
            let mut landings: Vec<Px> = Vec::new();
            for j in 0..8 {
                for i in 0..8 {
                    let x = x0 + 16.0 + i as f32 * 32.0;
                    let y = y0 + 16.0 + j as f32 * 32.0;
                    let s = nodes.sample_xy(x, y);
                    if ramp_mask_from_trail(s.trail) > 0.3 {
                        continue;
                    }
                    if slope_mag_of(&s) > 0.5 {
                        continue;
                    }
                    if in_transition(&s, 0.03, 0.97) {
                        continue;
                    }
                    let (t, m) = climate.at(x, y);
                    if Biome::from_climate(t, m, s.elev) != biome {
                        continue;
                    }
                    if is_water(biome, &s) {
                        continue;
                    }
                    let z = height_of(&s);
                    if z > MAX_Z - 8.0 {
                        continue;
                    }
                    // The landing must be drawn inside this screen tile (its projected
                    // row, not its world y, decides the tile).
                    if tile_of_point(x, y - z) != (tx, ty) {
                        continue;
                    }
                    landings.push(Px::new(x, y));
                }
            }
            landings.sort_by(|a, b| {
                let da = (a.x - x0 - 128.0).abs() + (a.y - y0 - 128.0).abs();
                let db = (b.x - x0 - 128.0).abs() + (b.y - y0 - 128.0).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });
            for land in landings.into_iter().take(3) {
                let rep = self.reach_report(land, REACH_STEP, SAMPLE_HALF);
                if rep.reachable >= SAMPLE_REACH_MIN
                    && rep.reachable * 100 >= SAMPLE_REACH_SHARE_MIN * rep.samples
                    && rep.tier_mask != 0
                {
                    let z = self.height_at(land.x, land.y);
                    return Some(BiomeSample {
                        biome,
                        tile_x: tx,
                        tile_y: ty,
                        pos: land,
                        z,
                        biome_share: share,
                        reachable: rep.reachable,
                        tier_mask: rep.tier_mask,
                        ramp_samples: rep.ramp_samples,
                        cliff_lips: rep.cliff_lips,
                        cliffs,
                        ramps: rep.ramp_samples as u32,
                        tiles_scanned: scanned,
                    });
                }
            }
        }
        None
    }
}

/// True when `(x, y)` is in a trail/ramp corridor (ramp mask above 0.85).
#[inline]
pub fn in_ramp_core(terrain: &SmoothTerrain, x: f32, y: f32) -> bool {
    terrain.ramp_mask_at(x, y) > 0.85
}
