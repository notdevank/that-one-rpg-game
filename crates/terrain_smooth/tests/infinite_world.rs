//! Infinite-world contract tests for the smooth terrain.
//!
//! The world is an endless grid of 10,240 px macro regions. Each region gets its own
//! deterministic MacroWorld (contours, rivers, lakes, climate-driven biomes) and joins
//! its neighbours in a guaranteed deep-ocean seam, so walking in any direction forever
//! keeps producing new land without borders, walls or discontinuities.

use std::sync::Arc;

use terrain_smooth::*;

/// One full macro-region edge in px (10,240).
const SPAN: f32 = REGION_SPAN;

fn region_center(rx: i32, ry: i32) -> (f32, f32) {
    // Region (0, 0) is centred on the origin; each region centre is one full span apart.
    (rx as f32 * SPAN, ry as f32 * SPAN)
}

#[test]
fn seams_are_identical_deep_ocean_on_every_side() {
    // Region boundaries sit at ±WORLD_HALF + k·REGION_SPAN. Check both the origin's
    // four edges and deeper boundaries in both directions (and a corner).
    for seed in [7u64, 42, 1337] {
        let t = SmoothTerrain::new(seed);
        let seams = [
            WORLD_HALF,                 // 0 ↔ 1 (east)
            -WORLD_HALF,                // 0 ↔ -1 (west)
            WORLD_HALF + SPAN,          // 1 ↔ 2
            -WORLD_HALF - SPAN,         // -1 ↔ -2
        ];
        for &seam in &seams {
            for k in 0..24 {
                let v = -4800.0 + k as f32 * 420.0;
                for (x0, y0, x1, y1, axis_x) in [
                    (seam - 0.5, v, seam + 0.5, v, true),
                    (v, seam - 0.5, v, seam + 0.5, false),
                ] {
                    let r0 = region_of(x0, y0);
                    let r1 = region_of(x1, y1);
                    if axis_x {
                        assert_ne!(r0.0, r1.0, "x seam {seam} did not change region row");
                        assert_eq!(r0.1, r1.1);
                    } else {
                        assert_ne!(r0.1, r1.1, "y seam {seam} did not change region column");
                        assert_eq!(r0.0, r1.0);
                    }
                    let z0 = t.height_at(x0, y0);
                    let z1 = t.height_at(x1, y1);
                    assert!((z0 - z1).abs() < 0.01, "seed {seed}: height jumps across seam {seam}: {z0} vs {z1}");
                    let c0 = t.coast_signed_at(x0, y0);
                    let c1 = t.coast_signed_at(x1, y1);
                    assert!((c0 - c1).abs() < 1e-3, "seed {seed}: coast jumps across seam {seam}: {c0} vs {c1}");
                    assert!(c0 > 0.2 && c1 > 0.2, "seed {seed}: seam {seam} is not deep ocean ({c0}, {c1})");
                    assert!(z0 < 2.0 && z1 < 2.0, "seed {seed}: seam {seam} floor is not flat ocean ({z0}, {z1})");
                    assert!(t.river_at(x0, y0).norm > 3.0, "seed {seed}: river bleeds into seam {seam}");
                    let ((t0, m0), (t1, m1)) = (t.climate_point(x0, y0), t.climate_point(x1, y1));
                    assert!(
                        (t0 - t1).abs() < 0.01 && (m0 - m1).abs() < 0.01,
                        "seed {seed}: climate jumps across seam {seam}: ({t0},{m0}) vs ({t1},{m1})"
                    );
                }
            }
        }
        // Corner where four regions meet.
        let cx = WORLD_HALF;
        let cy = -WORLD_HALF;
        let zc = t.height_at(cx - 0.5, cy - 0.5);
        for (dx, dy) in [(-0.5, 0.5), (0.5, -0.5), (0.5, 0.5)] {
            let z = t.height_at(cx + dx, cy + dy);
            assert!((z - zc).abs() < 0.01, "seed {seed}: corner seam height jump {zc} vs {z}");
        }
    }
}

#[test]
fn seam_moat_is_a_wide_gentle_ocean_band() {
    // Land is impossible within 465 px of a region edge (the seam falloff + constant
    // core), so each seam has a ~930 px ocean moat. Check it stays positive-coast,
    // low and gentle on both sides (no abrupt step out of the world).
    for seed in [7u64, 42] {
        let t = SmoothTerrain::new(seed);
        let seam = WORLD_HALF;
        for k in 0..16 {
            let y = -4200.0 + k as f32 * 560.0;
            let mut prev = t.height_at(seam - 460.0, y);
            let mut x = seam - 440.0;
            while x <= seam + 460.0 {
                let z = t.height_at(x, y);
                assert!(
                    (z - prev).abs() < 0.75,
                    "seed {seed}: seam moat height step {prev} -> {z} at ({x:.1}, {y:.1})"
                );
                assert!(z < 2.5, "seed {seed}: seam moat ground rises to {z} px at ({x:.1}, {y:.1})");
                let coast = t.coast_signed_at(x, y);
                assert!(coast > 0.0, "seed {seed}: land ({coast}) inside seam moat at ({x:.1}, {y:.1})");
                prev = z;
                x += 20.0;
            }
        }
    }
}

#[test]
fn far_regions_generate_varied_land_and_all_biomes() {
    // Nothing exists "outside the map": regions far from the origin still have large
    // landmasses, tall mountains, all nine biomes between them, and climate that keeps
    // varying instead of saturating.
    let t = SmoothTerrain::new(7);
    let regions = [(1, 0), (0, 1), (1, 1), (-1, 0), (2, -2), (5, 3)];
    let mut biomes = [0usize; 9];
    let mut land = 0usize;
    let mut total = 0usize;
    let mut max_z = 0.0f32;
    let mut temp_min = 1.0f32;
    let mut temp_max = 0.0f32;
    let mut moist_min = 1.0f32;
    let mut moist_max = 0.0f32;
    for &(rx, ry) in &regions {
        assert_eq!(region_of(rx as f32 * SPAN, ry as f32 * SPAN), (rx, ry));
        for j in 0..48 {
            for i in 0..48 {
                let x = rx as f32 * SPAN - WORLD_HALF + (i as f32 + 0.5) * SPAN / 48.0;
                let y = ry as f32 * SPAN - WORLD_HALF + (j as f32 + 0.5) * SPAN / 48.0;
                let (tt, mm) = t.climate_point(x, y);
                temp_min = temp_min.min(tt);
                temp_max = temp_max.max(tt);
                moist_min = moist_min.min(mm);
                moist_max = moist_max.max(mm);
                if t.coast_signed_at(x, y) <= 0.0 {
                    total += 1;
                    let (biome, _tier, _) = t.probe_at(x, y);
                    biomes[biome.index()] += 1;
                    let z = t.height_at(x, y);
                    assert!(z.is_finite() && (0.0..=MAX_Z).contains(&z), "bad z {z} at ({x},{y})");
                    max_z = max_z.max(z);
                    if z > 4.0 {
                        land += 1;
                    }
                }
            }
        }
    }
    assert!(total >= 400, "far regions have too little land: {total} samples");
    assert!(land >= 200, "far regions lack real land above the shore: {land} samples");
    assert!(max_z > 5.5 * TIER_PX, "far regions lack high mountains (max z {max_z:.1})");
    let present = biomes.iter().filter(|&&n| n > 0).count();
    assert_eq!(present, Biome::COUNT, "far regions only show {present}/9 biomes: {biomes:?}");
    assert!(temp_max - temp_min > 0.5, "far climate temperature saturates ({temp_min:.2}..{temp_max:.2})");
    assert!(moist_max - moist_min > 0.4, "far climate moisture saturates ({moist_min:.2}..{moist_max:.2})");
}

#[test]
fn region_cache_stays_bounded_and_deterministic() {
    let a = SmoothTerrain::new(7);
    let b = SmoothTerrain::new(7);
    assert!(Arc::ptr_eq(&a.region_hydro(0, 0), &a.hydro), "origin region must be the eager hydro");
    assert_eq!(region_seed(7, 0, 0), 7);
    assert_ne!(region_seed(7, 1, 0), 7);
    assert_ne!(region_seed(7, 1, 0), region_seed(7, 0, 1));

    // Same seed → identical worlds far from the origin (point + tile + biome).
    for &(rx, ry) in &[(1, 0), (0, 1), (1, 1), (-2, 3), (7, -4)] {
        let (cx, cy) = region_center(rx, ry);
        for d in [0.0f32, 37.5, -410.25, 900.0] {
            let (x, y) = (cx + d, cy - d * 0.7);
            assert_eq!(a.height_at(x, y), b.height_at(x, y), "non-deterministic height at region ({rx},{ry})");
            assert_eq!(a.coast_signed_at(x, y), b.coast_signed_at(x, y));
            assert_eq!(a.biome_at(x, y), b.biome_at(x, y));
        }
    }
    // Different regions have genuinely different terrain (not a repeated tile).
    let mut diff = 0.0f32;
    for k in 0..120 {
        let d = k as f32 * 71.0 - 4200.0;
        let h1 = a.height_at(10240.0 + d, d * 0.3); // region (1, 0) center area
        let h2 = a.height_at(-10240.0 + d, d * 0.3); // region (-1, 0)
        diff += (h1 - h2).abs();
    }
    assert!(diff / 120.0 > 0.5, "neighbour regions look identical (mean height diff {:.3})", diff / 120.0);

    // Visiting many regions must stay bounded by the region-cache cap (16).
    for k in 0..24 {
        let (x, y) = (WORLD_HALF + k as f32 * 0.5, 0.0);
        let _ = a.height_at(x, y);
        let rx = 1 + k / 2;
        let _ = a.height_at(rx as f32 * SPAN, 200.0);
    }
    assert!(a.cached_region_count() <= 16, "region cache grew unbounded: {}", a.cached_region_count());
}

#[test]
fn tiles_stitch_across_a_region_seam() {
    // Tiles that straddle the seam use different region hydrology on either side; the
    // shared border row/column must line up exactly (ocean floor), and baking/painting
    // them must work far from the origin.
    let t = SmoothTerrain::new(7);
    let seam = WORLD_HALF;
    let seam_tile = (seam / TILE_PX as f32).floor() as i32; // first tile right of the seam
    let ty = -6;
    let (left, ..) = t.tile_grids(seam_tile - 1, ty);
    let (right, ..) = t.tile_grids(seam_tile, ty);
    let x0 = seam_tile as f32 * TILE_PX as f32;
    for k in 0..128 {
        let y = ty as f32 * TILE_PX as f32 + 4.0 + k as f32 * 2.0;
        let a = left.sample_xy(x0, y);
        let b = right.sample_xy(x0, y);
        assert!((a.base - b.base).abs() < 0.01, "tile seam base jump at y {y}: {} vs {}", a.base, b.base);
        assert!((a.coast - b.coast).abs() < 0.01, "tile seam coast jump at y {y}: {} vs {}", a.coast, b.coast);
        assert!((a.river - b.river).abs() < 0.01, "tile seam river jump at y {y}");
        let g = t.sample_at(x0, y);
        assert!((g.base - a.base).abs() < 0.05, "world sample diverges from tile grid at seam");
    }
    // Real painting works on both sides of the seam and in a far region.
    for &(tx, ty) in &[(seam_tile - 1, ty), (seam_tile, ty), (100, -37), (-83, 52)] {
        let px = t.bake_pixels(tx, ty);
        assert_eq!(px.len(), (TILE_PX * TILE_PX * 4) as usize, "bad paint size at ({tx},{ty})");
        let bright = px
            .chunks_exact(4)
            .filter(|p| p[0] > 24 || p[1] > 24 || p[2] > 24)
            .count();
        assert!(bright > (TILE_PX * TILE_PX) as usize / 4, "far tile ({tx},{ty}) painted almost black/empty");
    }
}
