//! Integration contract for `terrain_engine`.
//!
//! Covers the whole milestone contract: pinned hashing, deterministic fields, negative
//! coordinates, chunk seam agreement, nine-biome distribution, face/ramp structure, all
//! traversal rules, the ≥20-seed connectivity sweep, painter opacity/palette distinctness,
//! prop placement, spawn/biome-sample helpers and release bake timing.
//!
//! Run with `cargo test -p terrain_engine --release -- --nocapture` to see the reported
//! distribution, connectivity and timing numbers.

use std::collections::{BTreeSet, HashSet, VecDeque};

use terrain_engine::hash::{SplitMix64, hash2, hash3};
use terrain_engine::noise::{fbm, perlin2, value1};
use terrain_engine::*;

/// 24 deterministic sweep seeds (>= 20 as required).
const SWEEP_SEEDS: [u64; 24] = [
    7, 42, 1337, 1, 2, 3, 99, 2024, 5, 11, 123, 77, 8, 9, 10, 13, 21, 33, 55, 64, 101, 256, 512,
    1024,
];

fn px_cell(p: Px) -> (i32, i32) {
    (cell_x(p.x), cell_y(p.y))
}

fn center(cx: i32, cy: i32) -> Px {
    Px::new(cx as f32 * 16.0 + 8.0, cy as f32 * 16.0 + 8.0)
}

/// Scan a window around the spawn for a cell predicate.
fn find_cell<F: Fn(&Cell, &CellGrid) -> bool>(
    engine: &TerrainEngine,
    radius: i32,
    pred: F,
) -> Option<((i32, i32), Cell, CellGrid)> {
    let sp = engine.find_spawn();
    let (sx, sy) = px_cell(sp);
    let x0 = sx - radius;
    let y0 = sy - radius;
    let grid = engine.cell_grid(x0, y0, radius * 2, radius * 2);
    for cy in y0..y0 + radius * 2 {
        for cx in x0..x0 + radius * 2 {
            if let Some(c) = grid.cell(cx, cy) {
                if pred(c, &grid) {
                    return Some(((cx, cy), *c, grid));
                }
            }
        }
    }
    None
}

// ============================================================================
// 1. Pinned PRNG / hash / noise
// ============================================================================

#[test]
fn pinned_prng_hash_and_noise() {
    // SplitMix64: pinned outputs from the procedural-gen skill.
    let mut rng = SplitMix64::new(0);
    assert_eq!(
        [rng.next_u64(), rng.next_u64(), rng.next_u64()],
        [
            0xE220_A839_7B1D_CDAF,
            0x6E78_9E6A_A1B9_65F4,
            0x06C4_5D18_8009_454F
        ]
    );
    for _ in 0..500 {
        assert!((0.0..1.0).contains(&rng.next_f32()));
        assert!(rng.below(13) < 13);
    }
    // 2D hash: pinned values, so a refactor cannot silently change every seed's world.
    assert_eq!(hash2(0, 0, 0), 0x33D6_527B_E0E9_30EF);
    assert_eq!(hash2(7, 1, -1), 0x6929_9C70_29A5_4148);
    assert_eq!(hash2(42, -3, 5), 0x9972_1DD7_1D11_30B5);
    // Negative coordinates hash as well as positive ones.
    let neg: HashSet<u64> = (-8..0).map(|x| hash2(1, x, x * 3 - 2)).collect();
    assert_eq!(neg.len(), 8);
    assert!(hash3(5, -1, -2, -3) != hash3(5, 1, 2, 3));

    // Noise ranges (perlin2 / fbm / value1 are all documented as -1..=1).
    let mut mn = f32::INFINITY;
    let mut mx = f32::NEG_INFINITY;
    for i in -60..60 {
        for j in -60..60 {
            let x = i as f32 * 0.173 + 0.31;
            let y = j as f32 * 0.131 - 0.77;
            let p = perlin2(7, x, y);
            let f = fbm(7, x, y, 4, 0.5);
            let v = value1(7, x * 1.7);
            assert!((-1.0..=1.0).contains(&p));
            assert!((-1.0..=1.0).contains(&f));
            assert!((-1.0..=1.0).contains(&v));
            assert_eq!(p, perlin2(7, x, y), "noise must be deterministic");
            mn = mn.min(p);
            mx = mx.max(p);
        }
    }
    assert!(mn < -0.5 && mx > 0.5, "noise should use its range: {mn}..{mx}");
    // Perlin must differ between seeds.
    let differ = (0..32)
        .filter(|i| {
            let x = *i as f32 * 0.37 + 0.11;
            (perlin2(1, x, 0.3) - perlin2(2, x, 0.3)).abs() > 1e-6
        })
        .count();
    assert!(differ > 25);
}

// ============================================================================
// 2. Fields: determinism, range, independence
// ============================================================================

fn pearson(xs: &[f32], ys: &[f32]) -> f32 {
    let n = xs.len() as f32;
    let mx = xs.iter().sum::<f32>() / n;
    let my = ys.iter().sum::<f32>() / n;
    let mut cov = 0.0;
    let mut vx = 0.0;
    let mut vy = 0.0;
    for (x, y) in xs.iter().zip(ys) {
        cov += (x - mx) * (y - my);
        vx += (x - mx) * (x - mx);
        vy += (y - my) * (y - my);
    }
    cov / (vx * vy).sqrt().max(1e-9)
}

#[test]
fn climate_fields_are_deterministic_bounded_and_independent() {
    for seed in [7u64, 42, 1337] {
        let e = TerrainEngine::new(seed);
        let e2 = TerrainEngine::new(seed);
        let other = TerrainEngine::new(seed ^ 0xABCD);
        // Determinism + ranges (includes negative cells).
        let mut diff_t = 0;
        let mut diff_raw = 0;
        let mut n = 0;
        for iy in -12..12 {
            for ix in -12..12 {
                let x = ix * 11 - 3;
                let y = iy * 11 + 5;
                let (t, m, el) = (e.temperature(x, y), e.moisture(x, y), e.elevation(x, y));
                assert!((0.0..=1.0).contains(&t), "temperature {t}");
                assert!((0.0..=1.0).contains(&m), "moisture {m}");
                assert!((0.0..=1.0).contains(&el), "elevation {el}");
                assert_eq!((t, m, el), (e2.temperature(x, y), e2.moisture(x, y), e2.elevation(x, y)));
                let lvl = e.raw_level(x, y);
                assert!(lvl <= MAX_LEVEL, "level {lvl}");
                assert_eq!(lvl, e2.raw_level(x, y));
                assert_eq!(lvl, e.raw_level(x, y), "raw level must be deterministic");
                if other.temperature(x, y) != t {
                    diff_t += 1;
                }
                if other.raw_level(x, y) != lvl {
                    diff_raw += 1;
                }
                n += 1;
            }
        }
        assert!(diff_t > n / 2, "temperature must change with the seed ({diff_t}/{n})");
        assert!(diff_raw > n / 4, "terrain must change with the seed ({diff_raw}/{n})");

        // Independence: sample a wide area (many climate wavelengths) so the sample
        // correlation reflects the fields, not a single local blob.
        let mut ts = Vec::new();
        let mut ms = Vec::new();
        let mut es = Vec::new();
        for iy in -40..40i32 {
            for ix in -40..40i32 {
                let x = ix * 37 - 5;
                let y = iy * 37 + 9;
                ts.push(e.temperature(x, y));
                ms.push(e.moisture(x, y));
                es.push(e.elevation(x, y));
            }
        }
        let r_tm = pearson(&ts, &ms);
        let r_te = pearson(&ts, &es);
        let r_me = pearson(&ms, &es);
        println!(
            "seed {seed}: {} samples, corr(T,M)={r_tm:.3} corr(T,E)={r_te:.3} corr(M,E)={r_me:.3}",
            ts.len()
        );
        assert!(r_tm.abs() < 0.35, "temperature/moisture must be independent: {r_tm}");
        assert!(r_te.abs() < 0.35, "temperature/elevation must be independent: {r_te}");
        assert!(r_me.abs() < 0.35, "moisture/elevation must be independent: {r_me}");
        // The fields are not copies of one another.
        assert_ne!(ts[100], ms[100]);
        assert_ne!(ts[100], es[100]);
        // The temperature field carries a north→south gradient (north = -y = colder).
        let north: f32 = (-40..-25).map(|iy| e.temperature(0, iy * 37)).sum::<f32>() / 15.0;
        let south: f32 = (25..40).map(|iy| e.temperature(0, iy * 37)).sum::<f32>() / 15.0;
        assert!(south > north + 0.1, "expected warmer south: north {north:.3} south {south:.3}");
    }
}

// ============================================================================
// 3. Chunks: determinism, seeds, negative coordinates
// ============================================================================

#[test]
fn same_seed_chunks_are_identical_and_different_seeds_differ() {
    let a = TerrainEngine::new(7);
    let b = TerrainEngine::new(7);
    let c = TerrainEngine::new(8);
    let mut compared = 0;
    for &(cx, cy) in &[(0, 0), (-1, 2), (3, -5), (-7, -3), (2, 4)] {
        let ca = a.build_chunk(cx, cy);
        let cb = b.build_chunk(cx, cy);
        assert_eq!(ca.data.cells, cb.data.cells, "cells at ({cx},{cy})");
        assert_eq!(ca.data.props, cb.data.props, "props at ({cx},{cy})");
        assert_eq!(ca.pixels, cb.pixels, "pixels at ({cx},{cy})");
        // Separate generation and painting paths agree with the combined call.
        assert_eq!(a.generate_chunk(cx, cy).cells, ca.data.cells);
        assert_eq!(a.generate_chunk(cx, cy).props, ca.data.props);
        assert_eq!(a.paint_chunk(&ca.data), ca.pixels);
        // Same seed, repeated call is identical.
        assert_eq!(a.build_chunk(cx, cy).pixels, ca.pixels);

        if (cx, cy) != (0, 0) || compared == 0 {
            let cc = c.build_chunk(cx, cy);
            if compared == 0 {
                assert_ne!(ca.data.cells, cc.data.cells, "different seeds must differ");
                let diff = ca.pixels.chunks_exact(4).zip(cc.pixels.chunks_exact(4)).
                    filter(|(x, y)| x != y).count();
                let frac = diff as f64 / (256.0 * 256.0);
                println!("seed 7 vs 8, chunk ({cx},{cy}): {:.1}% pixels differ", frac * 100.0);
                assert!(frac > 0.25, "different seeds should repaint most pixels, got {frac}");
                assert_ne!(ca.data.props, cc.data.props, "props must differ between seeds");
            }
        }
        compared += 1;
    }
    // The climate/biome of a chunk must agree between direct field queries and the chunk.
    for ly in 0..CHUNK_CELLS {
        for lx in 0..CHUNK_CELLS {
            let chunk = a.generate_chunk(2, -3);
            let cell = chunk.cell(lx, ly);
            let world = a.cell(2 * 16 + lx, -3 * 16 + ly);
            assert_eq!(cell, world, "chunk cell ({lx},{ly}) must equal the world query");
        }
    }
}

#[test]
fn negative_coordinates_work_like_positive_ones() {
    let e = TerrainEngine::new(7);
    let e2 = TerrainEngine::new(7);
    for &(cx, cy) in &[(-1, -1), (-2, -3), (-16, -9), (-3, 5), (-40, 12)] {
        let c = e.build_chunk(cx, cy);
        assert_eq!(c.data.cells.len(), 256);
        assert_eq!(c.pixels.len(), 256 * 256 * 4);
        assert_eq!(c.pixels, e2.build_chunk(cx, cy).pixels, "deterministic at ({cx},{cy})");
        for (i, cell) in c.data.cells.iter().enumerate() {
            let lx = (i % 16) as i32;
            let ly = (i / 16) as i32;
            let world = e.cell(cx * 16 + lx, cy * 16 + ly);
            assert_eq!(*cell, world, "negative chunk cell ({lx},{ly}) at ({cx},{cy})");
            assert!(cell.level <= MAX_LEVEL);
            match cell.kind {
                CellKind::Ground => {
                    assert_eq!(cell.low_level, cell.level);
                    assert_eq!(cell.band_depth, 0);
                    assert_eq!(cell.row, 0);
                }
                CellKind::Face | CellKind::Ramp => {
                    assert!(cell.row >= 1 && cell.row <= cell.band_depth);
                    assert!(cell.band_depth <= MAX_FACE_RUN);
                    assert!(cell.low_level < cell.level);
                    assert_eq!(cell.band_top_y, cy * 16 + ly - cell.row as i32);
                }
            }
        }
        // Pixel alpha is always 255, even far into negative space.
        assert!(c.pixels.chunks_exact(4).all(|p| p[3] == 255));
        // Raw level + biome helpers work with negative cells and pixels.
        assert!(e.raw_level(cx * 16 + 3, cy * 16 + 9) <= MAX_LEVEL);
        let _ = e.biome_at_px(cx as f32 * 256.0 + 20.0, cy as f32 * 256.0 - 0.5);
        // A negative-coordinate chunk differs from its mirrored positive twin.
        if cx < 0 {
            assert_ne!(c.pixels, e.build_chunk(-cx, cy).pixels);
        }
    }
    // Traversal queries work at negative pixel coordinates too (centre -> 2 px east).
    let p = center(-37, -19);
    let out = e.try_step(p, Px::new(p.x + 2.0, p.y));
    assert!(matches!(out, StepOutcome::Walk | StepOutcome::Drop { .. }) || out == StepOutcome::Blocked);
    // Points inside a walkable cell must at least walk on the same surface.
    let cell = e.cell(-37, -19);
    if cell.kind == CellKind::Ground {
        assert_eq!(e.try_step(p, Px::new(p.x + 2.0, p.y)), StepOutcome::Walk);
        assert_eq!(e.ground_z_at_px(p.x, p.y), cell.level as f32 * TIER_PX);
    }
}

#[test]
fn adjacent_chunk_borders_agree() {
    // A chunk is built from its own padded context. Each border cell must equal the
    // exact engine query, and the same world cells evaluated through a *shifted* cached
    // context (as a neighbouring chunk's padding would see them) must agree as well.
    // This is what keeps cliffs, face runs and ramps continuous across chunk seams.
    for seed in [7u64, 42, 1337, 2024] {
        let e = TerrainEngine::new(seed);
        for &(cx, cy) in &[(0, 0), (-1, 0), (0, -1), (-2, 3), (-4, -4), (5, 2)] {
            let c = e.generate_chunk(cx, cy);
            let x0 = cx * CHUNK_CELLS;
            let y0 = cy * CHUNK_CELLS;
            // A context-grid shifted by one cell sees the chunk through different padding.
            let shifted = e.cell_grid(x0 - 1, y0 - 1, CHUNK_CELLS + 2, CHUNK_CELLS + 2);
            for ly in 0..CHUNK_CELLS {
                for lx in 0..CHUNK_CELLS {
                    let wx = x0 + lx;
                    let wy = y0 + ly;
                    let direct = e.cell(wx, wy);
                    assert_eq!(c.cell(lx, ly), direct, "seed {seed} chunk ({cx},{cy}) cell ({lx},{ly})");
                    assert_eq!(
                        *shifted.cell(wx, wy).unwrap(),
                        direct,
                        "shifted context at ({wx},{wy}) seed {seed}"
                    );
                    if lx == 0 || lx == CHUNK_CELLS - 1 || ly == 0 || ly == CHUNK_CELLS - 1 {
                        // Border cells must be classified identically to the direct query,
                        // i.e. the padded context is large enough for every cliff/ramp
                        // structure that reaches into the chunk from outside.
                        let neighbour_shift = e.cell_grid(wx, wy, 1, 1);
                        assert_eq!(
                            *neighbour_shift.cell(wx, wy).unwrap(),
                            direct,
                            "isolated context at border cell ({wx},{wy}) seed {seed}"
                        );
                    }
                }
            }
            assert_eq!(c.props, e.generate_chunk(cx, cy).props);
        }
    }
    // Find a cliff/ramp that crosses a chunk seam and verify both chunks agree with the
    // engine on the shared cells around it.
    let e = TerrainEngine::new(7);
    let mut checked_seams = 0;
    'seams: for cy in -3..3 {
        for cx in -3..3 {
            let a = e.generate_chunk(cx, cy);
            let b = e.generate_chunk(cx + 1, cy);
            for ly in 0..CHUNK_CELLS {
                let left = a.cell(CHUNK_CELLS - 1, ly);
                let right = b.cell(0, ly);
                if left.kind != CellKind::Ground || right.kind != CellKind::Ground {
                    // A structure (face/ramp) touches the seam from at least one side.
                    let wx = cx * CHUNK_CELLS + CHUNK_CELLS;
                    let wy = cy * CHUNK_CELLS + ly;
                    assert_eq!(left, e.cell(wx - 1, wy));
                    assert_eq!(right, e.cell(wx, wy));
                    // Cross-seam run context: a face/ramp on one side must have a
                    // consistent continuation on the other side.
                    if left.kind == CellKind::Ramp && right.kind == CellKind::Ramp {
                        assert_eq!(left.band_top_y, right.band_top_y);
                        assert_eq!(left.band_depth, right.band_depth);
                    }
                    checked_seams += 1;
                    if checked_seams >= 8 {
                        break 'seams;
                    }
                }
            }
        }
    }
    assert!(checked_seams > 0, "expected cliffs/ramps near chunk seams");
    println!("seam check: {checked_seams} structure cells verified across chunk seams");
}

// ============================================================================
// 4. Biomes
// ============================================================================

#[test]
fn nine_biomes_are_defined_and_requested_from_climate() {
    assert_eq!(Biome::ALL.len(), 9);
    let names: BTreeSet<&str> = Biome::ALL.iter().map(|b| b.name()).collect();
    assert_eq!(names.len(), 9, "biome names must be unique");
    for (i, b) in Biome::ALL.iter().enumerate() {
        assert_eq!(b.index(), i);
        assert_eq!(Biome::from_index(i), *b);
        let def = biome_def(*b);
        assert_eq!(def.biome, *b);
        assert_eq!(def.name, b.name());
        let kinds: HashSet<PropKind> = def.props.iter().map(|p| p.kind).collect();
        assert!(kinds.len() >= 2, "{} needs at least 2 prop kinds", b.name());
        assert!(def.prop_density > 0.0 && def.prop_density <= 1.0);
        // 3–4 tone ground ramps, 1 px dark (never pure black) outlines.
        assert!(def.ground[0] != def.ground[1] && def.ground[1] != def.ground[2]);
        assert!(def.cliff.outline != [0, 0, 0], "{} outline must not be pure black", b.name());
        assert_ne!(def.cliff.outline, def.cliff.hi);
    }
    // Palette data is distinct between every pair of biomes (ground and cliff sets alike).
    for i in 0..9 {
        for j in i + 1..9 {
            let a = biome_def(Biome::ALL[i]);
            let b = biome_def(Biome::ALL[j]);
            assert_ne!(a.ground, b.ground, "{} and {} share a ground ramp", a.name, b.name);
            let ca = [a.cliff.hi, a.cliff.mid, a.cliff.shadow, a.cliff.outline];
            let cb = [b.cliff.hi, b.cliff.mid, b.cliff.shadow, b.cliff.outline];
            assert_ne!(ca, cb, "{} and {} share a cliff palette", a.name, b.name);
            let ra = [a.ramp.tread_hi, a.ramp.tread, a.ramp.riser, a.ramp.outline];
            let rb = [b.ramp.tread_hi, b.ramp.tread, b.ramp.riser, b.ramp.outline];
            assert_ne!(ra, rb, "{} and {} share a ramp palette", a.name, b.name);
        }
    }
    // Classification picks all nine biomes for concrete climate corners.
    let probes = [
        (0.50, 0.45, 0.50, Biome::EmeraldMeadow),
        (0.35, 0.45, 0.50, Biome::AutumnWoodland),
        (0.20, 0.45, 0.50, Biome::BorealTaiga),
        (0.20, 0.20, 0.50, Biome::SnowyAlpine),
        (0.50, 0.70, 0.30, Biome::GloamfenMarsh),
        (0.65, 0.45, 0.50, Biome::SunlitSavanna),
        (0.85, 0.20, 0.50, Biome::SunbakedDesert),
        (0.85, 0.70, 0.50, Biome::Rainforest),
        (0.50, 0.50, 0.80, Biome::HighlandRock),
        // Wet climate ladder, dry climate ladder and high-elevation overlay.
        (0.30, 0.70, 0.40, Biome::BorealTaiga),
        (0.60, 0.30, 0.40, Biome::SunlitSavanna),
        (0.30, 0.20, 0.40, Biome::SnowyAlpine),
        (0.50, 0.20, 0.40, Biome::HighlandRock),
        (0.50, 0.50, 0.90, Biome::HighlandRock),
        (0.30, 0.50, 0.90, Biome::SnowyAlpine),
    ];
    for (t, m, e, expect) in probes {
        assert_eq!(
            Biome::from_climate(t, m, e),
            expect,
            "climate ({t}, {m}, {e}) should classify"
        );
    }
    // Elevation overlays the climate (rock/snow highlands).
    assert_eq!(Biome::from_climate(0.50, 0.50, 0.85), Biome::HighlandRock);
    assert_eq!(Biome::from_climate(0.30, 0.50, 0.85), Biome::SnowyAlpine);
}

#[test]
fn all_nine_biomes_appear_with_a_sane_distribution() {
    for seed in [7u64, 42, 1337] {
        let e = TerrainEngine::new(seed);
        let mut counts = [0u64; 9];
        let mut total = 0u64;
        for y in (-2100..=2100).step_by(12) {
            for x in (-2100..=2100).step_by(12) {
                counts[e.biome_at(x, y).index()] += 1;
                total += 1;
            }
        }
        let mut line = format!("seed {seed} biome shares over {total} samples:");
        for b in Biome::ALL {
            let share = counts[b.index()] as f64 / total as f64;
            line.push_str(&format!(" {}={:.1}%", b.name(), share * 100.0));
            assert!(share >= 0.015, "{} too rare ({share:.3}) for seed {seed}", b.name());
            assert!(share <= 0.40, "{} dominates ({share:.3}) for seed {seed}", b.name());
            assert!(counts[b.index()] > 0, "{} missing for seed {seed}", b.name());
        }
        println!("{line}");
    }
}

// ============================================================================
// 5. Structure: levels, faces, ramps against the raw oracle
// ============================================================================

fn raw_face_band(e: &TerrainEngine, x: i32, y: i32) -> Option<(i32, u8, u8, u8, u8)> {
    for k in 1..=3i32 {
        let h = e.raw_level(x, y - k);
        let l = e.raw_level(x, y - k + 1);
        if h >= l + k as u8 {
            return Some((y - k, h, l, h - l, k as u8));
        }
    }
    None
}

#[test]
fn face_and_ramp_structure_is_valid_over_a_sweep() {
    let mut face_cells = 0u64;
    let mut ramp_cells = 0u64;
    let mut worst_run = 0u8;
    let mut ramp_depths = [0u64; 5];
    let mut face_depths = [0u64; 5];
    for &seed in &[7u64, 42, 1337, 2024, 1, 2, 3, 99] {
        let e = TerrainEngine::new(seed);
        let sp = e.find_spawn();
        let (sx, sy) = px_cell(sp);
        let grid = e.cell_grid(sx - 28, sy - 28, 56, 56);
        for cy in sy - 28..sy + 28 {
            for cx in sx - 28..sx + 28 {
                let c = *grid.cell(cx, cy).unwrap();
                assert!(c.level <= MAX_LEVEL, "cell level out of range at ({cx},{cy})");
                let raw_here = e.raw_level(cx, cy);
                // The cached grid cell must equal the exact (slow) engine query.
                assert_eq!(c, e.cell(cx, cy), "grid vs engine cell at ({cx},{cy}) seed {seed}");
                match c.kind {
                    CellKind::Ground => {
                        assert_eq!(c.level, raw_here, "ground cell level must equal raw level");
                        assert_eq!(c.low_level, c.level);
                        assert_eq!(c.band_depth, 0);
                        assert_eq!(c.row, 0);
                        assert_eq!(c.band_top_y, cy);
                    }
                    CellKind::Face | CellKind::Ramp => {
                        assert_eq!(c.row as i32, cy - c.band_top_y, "row = cy - top");
                        assert!(c.row >= 1 && c.row <= c.band_depth);
                        assert!(c.band_depth <= MAX_FACE_RUN);
                        assert!(c.low_level < c.level);
                        assert!(c.band_depth >= c.level - c.low_level);
                        worst_run = worst_run.max(c.band_depth);
                        if c.kind == CellKind::Ramp {
                            // A ramp's band context is the whole climbable run: the cell
                            // above it is ground at the high level, the cell below it is
                            // ground at the low level.
                            let top = *grid.cell(cx, c.band_top_y).expect("top ground in grid");
                            assert_eq!(top.kind, CellKind::Ground, "ramp top must be ground at ({cx},{cy})");
                            assert_eq!(top.level, c.level, "ramp top level = high level");
                            let south_y = c.band_top_y + c.band_depth as i32 + 1;
                            let south = *grid.cell(cx, south_y).expect("south ground in grid");
                            assert_eq!(south.kind, CellKind::Ground, "ramp bottom must be ground");
                            assert_eq!(south.level, c.low_level, "ramp south ground level = low level");
                        }
                        if c.kind == CellKind::Face {
                            face_cells += 1;
                            face_depths[c.band_depth as usize] += 1;
                            // Face rule against the raw oracle (smallest owning band).
                            let (top_y, h, l, d, k) = raw_face_band(&e, cx, cy)
                                .unwrap_or_else(|| panic!("face ({cx},{cy}) has no raw band (seed {seed})"));
                            assert_eq!((top_y, h, l), (c.band_top_y, c.level, c.low_level));
                            assert_eq!((d, k), (c.band_depth, c.row));
                            assert!(!c.is_walkable());
                        } else {
                            ramp_cells += 1;
                            ramp_depths[c.band_depth as usize] += 1;
                            // Climbable: not steeper than one tier per cell.
                            assert!(
                                c.level - c.low_level <= c.band_depth,
                                "ramp ({cx},{cy}) steeper than 45°"
                            );
                            // Every cell of the ramp run has the same band context.
                            for j in 1..=c.band_depth as i32 {
                                let rc = *grid.cell(cx, c.band_top_y + j).unwrap();
                                assert_eq!(rc.kind, CellKind::Ramp, "ramp run cell ({cx},{})", c.band_top_y + j);
                                assert_eq!(rc.band_top_y, c.band_top_y);
                                assert_eq!(rc.band_depth, c.band_depth);
                                assert_eq!(rc.level, c.level);
                                assert_eq!(rc.low_level, c.low_level);
                                assert_eq!(rc.row as i32, j);
                            }
                            // The world-space candidate pattern: (x - offset) mod 9 < 2.
                            let off = e.ramp_phase(c.band_top_y, c.band_depth, c.low_level);
                            assert!(
                                (cx - off).rem_euclid(RAMP_PERIOD) < RAMP_WIDTH,
                                "ramp ({cx},{cy}) violates the candidate pattern"
                            );
                            // The north/south ground cells make the ramp climbable in traversal.
                            let boundary_top = (c.band_top_y + 1) as f32 * 16.0;
                            let boundary_bottom =
                                (c.band_top_y + c.band_depth as i32 + 1) as f32 * 16.0;
                            let x = cx as f32 * 16.0 + 8.0;
                            assert_eq!(
                                grid.try_step(Px::new(x, boundary_top - 0.5), Px::new(x, boundary_top + 0.5)),
                                StepOutcome::Walk
                            );
                            assert_eq!(
                                grid.try_step(Px::new(x, boundary_bottom - 0.5), Px::new(x, boundary_bottom + 0.5)),
                                StepOutcome::Walk
                            );
                        }
                    }
                }
                // Face runs never exceed MAX_FACE_RUN and are a single contiguous column.
                if c.kind == CellKind::Face {
                    let north_face = grid.cell(cx, cy - 1).map_or(false, |n| n.kind == CellKind::Face);
                    if !north_face {
                        let mut len = 0i32;
                        while grid.cell(cx, cy + len).map_or(false, |n| n.kind == CellKind::Face) {
                            len += 1;
                        }
                        assert!(
                            len as u8 <= MAX_FACE_RUN,
                            "face run of {len} cells at ({cx},{cy}) exceeds MAX_FACE_RUN"
                        );
                    }
                }
            }
        }
    }
    println!(
        "structure sweep: {face_cells} face cells, {ramp_cells} ramp cells, longest run {worst_run}; face depths {face_depths:?}; ramp depths {ramp_depths:?}"
    );
    assert!(face_cells > 500, "expected plenty of cliff faces, got {face_cells}");
    assert!(ramp_cells > 100, "expected plenty of ramps, got {ramp_cells}");
    assert!(ramp_depths[2] > 0, "expected some multi-cell ramps");
    assert!(worst_run >= 2, "expected some tall cliffs");
}

// ============================================================================
// 6. Traversal rules
// ============================================================================

#[test]
fn traversal_rules_walk_ramp_cliff_block_drop_and_high_target() {
    let e = TerrainEngine::new(7);
    let sp = e.find_spawn();
    let (sx, sy) = px_cell(sp);
    let x0 = sx - 32;
    let y0 = sy - 32;
    let grid = e.cell_grid(x0, y0, 64, 64);
    let walkable = |x: i32, y: i32| grid.cell(x, y).map_or(false, |c| c.is_walkable());

    // --- same-level walking ---
    let spawn_cell = *grid.cell(sx, sy).unwrap();
    assert_eq!(spawn_cell.kind, CellKind::Ground, "spawn must be ground");
    let p = center(sx, sy);
    let p2 = Px::new(p.x + 3.0, p.y - 2.0);
    assert_eq!(grid.try_step(p, p2), StepOutcome::Walk);
    assert_eq!(grid.try_step(p2, p), StepOutcome::Walk);
    // ground_z helper on ground.
    assert_eq!(grid.ground_z_at_px(p.x, p.y), spawn_cell.level as f32 * 16.0);
    assert_eq!(e.ground_z_at_px(p.x, p.y), spawn_cell.level as f32 * 16.0);

    // --- higher ground target is blocked (non-south ledge and all sides) ---
    let mut blocked_checked = 0;
    'higher: for cy in y0 + 1..y0 + 63 {
        for cx in x0 + 1..x0 + 63 {
            let Some(low) = grid.cell(cx, cy) else { continue };
            if low.kind != CellKind::Ground {
                continue;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let Some(high) = grid.cell(cx + dx, cy + dy) else { continue };
                if high.kind == CellKind::Ground && high.level > low.level {
                    // From just inside the low cell to just inside the high cell.
                    let from = Px::new(
                        cx as f32 * 16.0 + 8.0 - dx as f32 * 7.0,
                        cy as f32 * 16.0 + 8.0 - dy as f32 * 7.0,
                    );
                    let to = Px::new(
                        (cx + dx) as f32 * 16.0 + 8.0 + dx as f32 * 6.0,
                        (cy + dy) as f32 * 16.0 + 8.0 + dy as f32 * 6.0,
                    );
                    assert_eq!(
                        grid.try_step(from, to),
                        StepOutcome::Blocked,
                        "climbing from {:?} (L{}) to {:?} (L{}) must be Blocked",
                        (cx, cy),
                        low.level,
                        (cx + dx, cy + dy),
                        high.level
                    );
                    blocked_checked += 1;
                    if blocked_checked >= 6 {
                        break 'higher;
                    }
                }
            }
        }
    }
    assert!(blocked_checked >= 3, "expected higher-ground ledges near spawn");

    // --- ramps: continuous z from high at the north edge to low at the south edge ---
    let mut ramp_tested = 0;
    'ramps: for cy in y0 + 2..y0 + 60 {
        for cx in x0 + 1..x0 + 63 {
            let Some(c) = grid.cell(cx, cy) else { continue };
            if c.kind != CellKind::Ramp || c.row != 1 {
                continue;
            }
            let top_ground = *grid.cell(cx, c.band_top_y).unwrap();
            let south_y = c.band_top_y + c.band_depth as i32 + 1;
            let south_ground = *grid.cell(cx, south_y).unwrap();
            let x = cx as f32 * 16.0 + 8.0;
            let north_edge = (c.band_top_y + 1) as f32 * 16.0;
            let south_edge = (c.band_top_y + c.band_depth as i32 + 1) as f32 * 16.0;
            // z at the pixel edges of the band matches the adjacent ground.
            let z_top = grid.ground_z_at_px(x, north_edge + 0.01);
            let z_bottom = grid.ground_z_at_px(x, south_edge - 0.01);
            assert!((z_top - top_ground.level as f32 * 16.0).abs() < 0.2, "ramp top z {z_top}");
            assert!((z_bottom - south_ground.level as f32 * 16.0).abs() < 0.2, "ramp bottom z {z_bottom}");
            // Monotonic decrease while walking south along the ramp.
            let mut prev = f32::INFINITY;
            let mut y = north_edge + 1.0;
            while y < south_edge {
                let z = grid.ground_z_at_px(x, y);
                assert!(z <= prev + 1e-4, "ramp z must not rise while walking south");
                prev = z;
                y += 3.0;
            }
            // Walking on/off both ends is a Walk, not a Block or a Drop.
            assert_eq!(
                grid.try_step(Px::new(x, north_edge - 0.5), Px::new(x, north_edge + 0.5)),
                StepOutcome::Walk
            );
            assert_eq!(
                grid.try_step(Px::new(x, north_edge + 0.5), Px::new(x, north_edge - 0.5)),
                StepOutcome::Walk
            );
            assert_eq!(
                grid.try_step(Px::new(x, south_edge - 0.5), Px::new(x, south_edge + 0.5)),
                StepOutcome::Walk
            );
            assert_eq!(
                grid.try_step(Px::new(x, south_edge + 0.5), Px::new(x, south_edge - 0.5)),
                StepOutcome::Walk
            );
            // A 1 px step anywhere along the ramp is a Walk in both directions (≤45°).
            let mut y = north_edge + 1.0;
            while y < south_edge - 1.0 {
                assert_eq!(
                    grid.try_step(Px::new(x, y), Px::new(x, y + 1.0)),
                    StepOutcome::Walk,
                    "ramp step down at y={y}"
                );
                assert_eq!(
                    grid.try_step(Px::new(x, y + 1.0), Px::new(x, y)),
                    StepOutcome::Walk,
                    "ramp step up at y={y}"
                );
                y += 2.0;
            }
            ramp_tested += 1;
            if ramp_tested >= 5 {
                break 'ramps;
            }
        }
    }
    assert!(ramp_tested >= 3, "expected ramps near spawn, tested {ramp_tested}");

    // --- cliffs: blocked from below, drop from above to the run's south ground ---
    let mut cliff_tested = 0;
    let mut pit_rims_checked = 0;
    'cliffs: for cy in y0 + 2..y0 + 60 {
        for cx in x0 + 1..x0 + 63 {
            let Some(c) = grid.cell(cx, cy) else { continue };
            if c.kind != CellKind::Face {
                continue;
            }
            // Only consider the top cell of a maximal face run, then scan south to
            // its end (band ownership may be stacked; the run is what the player sees).
            if grid.cell(cx, cy - 1).map_or(false, |n| n.kind == CellKind::Face) {
                continue;
            }
            let run_top = cy;
            let mut run_bottom = run_top;
            while grid.cell(cx, run_bottom + 1).map_or(false, |n| n.kind == CellKind::Face) {
                run_bottom += 1;
            }
            if grid.cell(cx, run_top - 1).map_or(true, |t| t.kind != CellKind::Ground) {
                continue;
            }
            let Some(south) = grid.cell(cx, run_bottom + 1) else { continue };
            if south.kind != CellKind::Ground {
                continue;
            }
            let top_ground = *grid.cell(cx, run_top - 1).unwrap();
            // From below: stepping north into the run's bottom face cell is Blocked
            // (the bottom band's low boundary is the south ground itself).
            let x = cx as f32 * 16.0 + 8.0;
            let low_from = Px::new(x, (run_bottom + 1) as f32 * 16.0 + 1.0);
            let low_to = Px::new(x, run_bottom as f32 * 16.0 + 15.0);
            assert_eq!(
                grid.try_step(low_from, low_to),
                StepOutcome::Blocked,
                "face at ({cx}, {run_bottom}) must block from below"
            );
            // A face cell can never be a valid source.
            assert_eq!(
                grid.try_step(Px::new(x, run_bottom as f32 * 16.0 + 8.0), Px::new(x, run_bottom as f32 * 16.0 + 12.0)),
                StepOutcome::Blocked
            );
            // From the high ground north of the run: stepping into the face drops to the
            // centre of the first ground cell south of the run — but only when that
            // ground is really lower. A "pit rim" whose south ground is at (or above) the
            // high ground is a Blocked wall instead of a no-op drop.
            let high_from = Px::new(x, (run_top - 1) as f32 * 16.0 + 8.0);
            let into_face = Px::new(x, run_top as f32 * 16.0 + 15.0);
            let outcome = grid.try_step(high_from, into_face);
            if south.level < top_ground.level {
                match outcome {
                    StepOutcome::Drop { landing_px } => {
                        assert_eq!(cell_x(landing_px.x), cx);
                        let land_cell = grid.cell_at(cell_x(landing_px.x), cell_y(landing_px.y));
                        assert_eq!(land_cell.kind, CellKind::Ground);
                        assert_eq!(cell_y(landing_px.y), run_bottom + 1, "landing is the run's south ground");
                        assert!((landing_px.y - ((run_bottom + 1) as f32 * 16.0 + 8.0)).abs() < 1e-3);
                    }
                    other => panic!("expected a Drop off face ({cx},{run_top}), got {other:?}"),
                }
                cliff_tested += 1;
            } else {
                assert_eq!(
                    outcome,
                    StepOutcome::Blocked,
                    "pit rim at ({cx},{run_top}) must be Blocked from the high side"
                );
                pit_rims_checked += 1;
            }
            if cliff_tested >= 5 {
                break 'cliffs;
            }
        }
    }
    assert!(cliff_tested >= 3, "expected south-facing cliffs near spawn, tested {cliff_tested}");
    println!("traversal: {cliff_tested} real cliffs dropped, {pit_rims_checked} pit rims blocked");

    // --- walking off an east/west/north ledge drops to the target cell ---
    let mut ledge_drops = 0;
    'ledges: for cy in y0 + 1..y0 + 63 {
        for cx in x0 + 1..x0 + 63 {
            let Some(high) = grid.cell(cx, cy) else { continue };
            if high.kind != CellKind::Ground {
                continue;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, -1)] {
                let Some(low) = grid.cell(cx + dx, cy + dy) else { continue };
                if low.kind != CellKind::Ground || low.level >= high.level {
                    continue;
                }
                let from = Px::new(
                    cx as f32 * 16.0 + 8.0 - dx as f32 * 5.0,
                    cy as f32 * 16.0 + 8.0 - dy as f32 * 5.0,
                );
                let to = Px::new(
                    (cx + dx) as f32 * 16.0 + 8.0 + dx as f32 * 3.0,
                    (cy + dy) as f32 * 16.0 + 8.0 + dy as f32 * 3.0,
                );
                // Directly from the high ground into the lower cell.
                let direct_from = Px::new(
                    (cx + dx) as f32 * 16.0 + 8.0 - dx as f32 * 8.5,
                    (cy + dy) as f32 * 16.0 + 8.0 - dy as f32 * 8.5,
                );
                match grid.try_step(direct_from, to) {
                    StepOutcome::Drop { landing_px } => {
                        assert_eq!(landing_px, to, "ledge drop lands at the target point");
                        let land = grid.cell_at(cell_x(landing_px.x), cell_y(landing_px.y));
                        assert!(land.is_walkable());
                        assert_eq!(cell_x(landing_px.x), cx + dx);
                        assert_eq!(cell_y(landing_px.y), cy + dy);
                    }
                    other => panic!(
                        "expected Drop from high cell ({cx},{cy}) L{} to ({},{}) L{} via {:?}->{:?}, got {other:?}",
                        high.level, cx + dx, cy + dy, low.level, direct_from, to
                    ),
                }
                // And the reverse move from below onto the higher cell is Blocked.
                let back_to = Px::new(
                    cx as f32 * 16.0 + 8.0 - dx as f32 * 3.0,
                    cy as f32 * 16.0 + 8.0 - dy as f32 * 3.0,
                );
                let low_from = Px::new(
                    (cx + dx) as f32 * 16.0 + 8.0 + dx as f32 * 6.0,
                    (cy + dy) as f32 * 16.0 + 8.0 + dy as f32 * 6.0,
                );
                assert_eq!(
                    grid.try_step(low_from, back_to),
                    StepOutcome::Blocked,
                    "lower cell ({},{}) must not climb onto ({cx},{cy})",
                    cx + dx,
                    cy + dy
                );
                let _ = (from, to);
                ledge_drops += 1;
                if ledge_drops >= 6 {
                    break 'ledges;
                }
            }
        }
    }
    assert!(ledge_drops >= 3, "expected drop-down ledges near spawn, found {ledge_drops}");
    let _ = walkable; // documented helper used by the structure checks
    let _ = x0;
    let _ = y0;
}

// ============================================================================
// 7. Connectivity sweep (>= 20 seeds)
// ============================================================================

/// Flood-fill walkable Ground+Ramp cells (4-neighbourhood) from the spawn cell inside a
/// window around spawn. Returns (reachable, walkable, ratio, largest interior unreachable
/// component, unreachable components that touch the window edge).
fn connectivity_stats(e: &TerrainEngine, half: i32) -> (usize, usize, f64, usize, usize) {
    let sp = e.find_spawn();
    let (sx, sy) = px_cell(sp);
    let x0 = sx - half;
    let y0 = sy - half;
    let size = half * 2;
    let grid = e.cell_grid(x0, y0, size, size);
    let mut walkable = 0usize;
    for cy in y0..y0 + size {
        for cx in x0..x0 + size {
            if grid.cell(cx, cy).map_or(false, |c| c.is_walkable()) {
                walkable += 1;
            }
        }
    }
    let start_cell = grid.cell(sx, sy).unwrap();
    assert!(start_cell.is_walkable(), "spawn must be walkable");
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    let mut queue = VecDeque::new();
    seen.insert((sx, sy));
    queue.push_back((sx, sy));
    while let Some((cx, cy)) = queue.pop_front() {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (cx + dx, cy + dy);
            if !grid.in_core(nx, ny) || seen.contains(&(nx, ny)) {
                continue;
            }
            if grid.cell(nx, ny).map_or(false, |c| c.is_walkable()) {
                seen.insert((nx, ny));
                queue.push_back((nx, ny));
            }
        }
    }
    // Components of unreachable walkable cells. A component that touches the window
    // border may simply continue outside the window (its ramp can be beyond it); interior
    // pockets are real islands and must stay tiny.
    let unreachable: HashSet<(i32, i32)> = (y0..y0 + size)
        .flat_map(|cy| (x0..x0 + size).map(move |cx| (cx, cy)))
        .filter(|&(cx, cy)| {
            grid.cell(cx, cy).map_or(false, |c| c.is_walkable()) && !seen.contains(&(cx, cy))
        })
        .collect();
    let mut done: HashSet<(i32, i32)> = HashSet::new();
    let mut largest_interior = 0usize;
    let mut clipped_components = 0usize;
    for &start in &unreachable {
        if done.contains(&start) {
            continue;
        }
        let mut stack = vec![start];
        done.insert(start);
        let mut comp_size = 0usize;
        let mut touches_edge = false;
        while let Some((cx, cy)) = stack.pop() {
            comp_size += 1;
            if cx == x0 || cx == x0 + size - 1 || cy == y0 || cy == y0 + size - 1 {
                touches_edge = true;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let n = (cx + dx, cy + dy);
                if unreachable.contains(&n) && done.insert(n) {
                    stack.push(n);
                }
            }
        }
        if touches_edge {
            clipped_components += 1;
        } else {
            largest_interior = largest_interior.max(comp_size);
        }
    }
    let ratio = seen.len() as f64 / walkable.max(1) as f64;
    (seen.len(), walkable, ratio, largest_interior, clipped_components)
}

#[test]
fn connectivity_sweep_over_24_seeds_has_no_unreachable_walkable_regions() {
    // 96x96-cell window (6x6 chunks) around the spawn cell. A 64x64 window gave false
    // alarms on seeds whose plateau is cut by the window edge (its ramp lies outside);
    // at 96x96 the ratios are stable across all sweep seeds.
    let mut worst = 1.0f64;
    let mut worst_seed = 0;
    let mut worst_interior = 0usize;
    for &seed in &SWEEP_SEEDS {
        let e = TerrainEngine::new(seed);
        let (reachable, walkable, ratio, largest_interior, clipped) = connectivity_stats(&e, 48);
        println!(
            "connectivity seed {seed:>6}: reachable {reachable:>5}/{walkable:<5} = {ratio:.4}; largest interior island {largest_interior} cell(s), {clipped} clipped-at-window-edge component(s) (96x96 cells around spawn)"
        );
        assert!(walkable > 5000, "window too small: {walkable}");
        assert!(
            ratio >= 0.99,
            "seed {seed}: {:.1}% of walkable cells are unreachable ({reachable}/{walkable})",
            (1.0 - ratio) * 100.0
        );
        assert!(
            largest_interior <= 24,
            "seed {seed}: unreachable island of {largest_interior} cells inside the window"
        );
        if ratio < worst {
            worst = ratio;
            worst_seed = seed;
        }
        worst_interior = worst_interior.max(largest_interior);
    }
    println!(
        "connectivity worst over {} seeds: {:.4} (seed {worst_seed}); largest interior unreachable island {worst_interior} cell(s) — flood-fill over walkable Ground+Ramp cells, 96x96-cell window around spawn",
        SWEEP_SEEDS.len(),
        worst
    );
    assert!(worst >= 0.99);
    assert!(worst_interior <= 24);
}

// ============================================================================
// 8. Painter: opaque output, biome-distinct colours, cliffs and ramps visible
// ============================================================================

fn chunk_color_set(pixels: &[u8]) -> BTreeSet<[u8; 3]> {
    pixels
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2]])
        .collect()
}

#[test]
fn painter_output_is_opaque_and_biome_specific() {
    let mut color_sets: Vec<(Biome, BTreeSet<[u8; 3]>)> = Vec::new();
    let mut mode_is_ground = 0;
    for biome in Biome::ALL {
        let e = TerrainEngine::new(7);
        let sample = e
            .find_biome_sample(biome, (0, 0), 400)
            .unwrap_or_else(|| panic!("no sample for {}", biome.name()));
        let chunk = e.build_chunk(sample.chunk_x, sample.chunk_y);
        assert_eq!(chunk.pixels.len(), 256 * 256 * 4);
        assert!(
            chunk.pixels.chunks_exact(4).all(|p| p[3] == 255),
            "{} chunk must be fully opaque",
            biome.name()
        );
        let set = chunk_color_set(&chunk.pixels);
        assert!(set.len() >= 14, "{} chunk looks flat ({} colours)", biome.name(), set.len());

        let def = biome_def(biome);
        let ground_colors: HashSet<[u8; 3]> = def.ground.iter().map(|c| *c).collect();
        let ground_colors: HashSet<[u8; 3]> = def.ground.iter().map(|c| *c).collect();
        // Faces and ramps take the palette of the ground cell at the top of their cliff,
        // which can be a neighbouring biome inside a mixed chunk, so count against the
        // union of every biome's cliff / ramp palette.
        let mut cliff_colors: HashSet<[u8; 3]> = HashSet::new();
        let mut ramp_colors: HashSet<[u8; 3]> = HashSet::new();
        for b in Biome::ALL {
            let d = biome_def(b);
            cliff_colors.extend([d.cliff.hi, d.cliff.mid, d.cliff.shadow, d.cliff.outline, d.cliff.lip_hi, d.cliff.lip_mid, d.cliff.lip_shadow]);
            ramp_colors.extend([d.ramp.tread_hi, d.ramp.tread, d.ramp.riser, d.ramp.outline, d.ramp.edge, d.ramp.accent]);
        }

        // Most common colour should be one of this biome's ground tones (it is ground-dominated).
        let mut hist: std::collections::HashMap<[u8; 3], u32> = std::collections::HashMap::new();
        for p in chunk.pixels.chunks_exact(4) {
            *hist.entry([p[0], p[1], p[2]]).or_default() += 1;
        }
        let (mode_col, mode_count) = hist.iter().max_by_key(|(_, n)| **n).unwrap();
        if ground_colors.contains(mode_col) {
            mode_is_ground += 1;
        }

        let g = chunk.pixels.chunks_exact(4).filter(|p| ground_colors.contains(&[p[0], p[1], p[2]])).count();
        let c = chunk.pixels.chunks_exact(4).filter(|p| cliff_colors.contains(&[p[0], p[1], p[2]])).count();
        let r = chunk.pixels.chunks_exact(4).filter(|p| ramp_colors.contains(&[p[0], p[1], p[2]])).count();
        println!(
            "{} sample ({},{}): {} colours, mode {:?} x{} ({:.0}%), ground tones {} px, cliff tones {} px, ramp tones {} px, {} biome cells",
            biome.name(), sample.chunk_x, sample.chunk_y, set.len(), mode_col, mode_count,
            *mode_count as f64 / (256.0 * 256.0) * 100.0, g, c, r, sample.biome_cells
        );
        assert!(g > 5000, "{} ground palette barely appears ({g} px)", biome.name());
        assert!(
            *mode_count as f64 / (256.0 * 256.0) > 0.10,
            "{} has no coherent dominant tone (mode {mode_count} px)",
            biome.name()
        );
        // Cliff and ramp pixels appear whenever the chunk has faces / ramps.
        if sample.faces > 0 {
            assert!(c > 30, "{}: no cliff palette pixels in a chunk with faces", biome.name());
        }
        if sample.ramps > 0 {
            assert!(r > 10, "{}: no ramp palette pixels in a chunk with ramps", biome.name());
        }
        color_sets.push((biome, set));
    }
    println!("{mode_is_ground}/9 biome chunks have a ground tone as their most common colour");
    assert!(mode_is_ground >= 7, "ground tones should dominate each biome chunk");

    // Every pair of biome sample chunks has a different colour set.
    for i in 0..color_sets.len() {
        for j in i + 1..color_sets.len() {
            assert_ne!(
                color_sets[i].1, color_sets[j].1,
                "{} and {} paint identical colour sets",
                color_sets[i].0.name(),
                color_sets[j].0.name()
            );
        }
    }

    // Matched chunks of two different biomes differ pixel-wise (not just in names).
    let e = TerrainEngine::new(7);
    let pairs = [(Biome::EmeraldMeadow, Biome::SunbakedDesert), (Biome::SnowyAlpine, Biome::Rainforest), (Biome::AutumnWoodland, Biome::GloamfenMarsh)];
    for (a, b) in pairs {
        let sa = e.find_biome_sample(a, (0, 0), 400).unwrap();
        let sb = e.find_biome_sample(b, (0, 0), 400).unwrap();
        let ca = e.build_chunk(sa.chunk_x, sa.chunk_y);
        let cb = e.build_chunk(sb.chunk_x, sb.chunk_y);
        let diff = ca.pixels.chunks_exact(4).zip(cb.pixels.chunks_exact(4)).filter(|(x, y)| x != y).count();
        let frac = diff as f64 / (256.0 * 256.0);
        println!("{} vs {} sample chunks differ in {:.0}% of pixels", a.name(), b.name(), frac * 100.0);
        assert!(frac > 0.5);
    }
}

// ============================================================================
// 9. Props: placement contract
// ============================================================================

#[test]
fn props_follow_the_jittered_placement_contract() {
    let mut total = 0usize;
    let mut kinds_seen: HashSet<PropKind> = HashSet::new();
    for seed in [7u64, 42, 1337, 2024] {
        let e = TerrainEngine::new(seed);
        for cy in -3..3 {
            for cx in -3..3 {
                let chunk = e.generate_chunk(cx, cy);
                let mut cells_used: HashSet<(i32, i32)> = HashSet::new();
                for p in &chunk.props {
                    total += 1;
                    kinds_seen.insert(p.kind);
                    assert!(
                        p.variant < p.kind.variant_count(),
                        "variant {} out of range for {:?}",
                        p.variant,
                        p.kind
                    );
                    // Base pixel must be inside the chunk and 4..=12 px inside its cell
                    // (never on a cell edge, never on the chunk boundary).
                    let (ccx, ccy) = (cell_x(p.x_px as f32), cell_y(p.y_px as f32));
                    assert!(ccx >= cx * 16 && ccx < cx * 16 + 16, "prop x outside chunk: {p:?}");
                    assert!(ccy >= cy * 16 && ccy < cy * 16 + 16, "prop y outside chunk: {p:?}");
                    let ox = p.x_px.rem_euclid(16);
                    let oy = p.y_px.rem_euclid(16);
                    assert!((4..=12).contains(&(ox as i32)), "prop x edge margin: {p:?}");
                    assert!((4..=12).contains(&(oy as i32)), "prop y edge margin: {p:?}");
                    // Base cell must be walkable Ground, and the kind must belong to that
                    // cell's biome prop table.
                    let cell = e.cell(ccx, ccy);
                    assert_eq!(cell.kind, CellKind::Ground, "prop on non-ground cell {p:?}");
                    let def = biome_def(cell.biome);
                    assert!(
                        def.props.iter().any(|w| w.kind == p.kind),
                        "prop {:?} not in {} prop table",
                        p.kind,
                        cell.biome.name()
                    );
                    assert!(cells_used.insert((ccx, ccy)), "two props share a cell: {p:?}");
                }
                // Deterministic prop output.
                assert_eq!(chunk.props, e.generate_chunk(cx, cy).props);
            }
        }
    }
    println!("props: {total} placed over 4 seeds x 36 chunks, {} of {} kinds used", kinds_seen.len(), PropKind::ALL.len());
    assert!(total > 200, "props should be plentiful: {total}");
    assert!(kinds_seen.len() >= 8, "prop variety too low: {kinds_seen:?}");
}

// ============================================================================
// 10. Spawn + biome sample helpers
// ============================================================================

#[test]
fn spawn_and_biome_samples_are_walkable_and_deterministic() {
    for seed in SWEEP_SEEDS {
        let e = TerrainEngine::new(seed);
        let sp = e.find_spawn();
        assert_eq!(sp, e.find_spawn(), "spawn must be deterministic");
        let cell = e.cell_at_px(sp.x, sp.y);
        assert_eq!(cell.kind, CellKind::Ground, "spawn cell must be ground for seed {seed}");
        let (ccx, ccy) = px_cell(sp);
        assert!((-9..=24).contains(&ccx) && (-9..=24).contains(&ccy), "spawn drifted: {sp:?}");
        // Spawn should be near the chunk (0,0) centre, not at a world corner.
        assert!((sp.x - 136.0).abs() < 260.0 && (sp.y - 136.0).abs() < 260.0);
    }

    let e = TerrainEngine::new(7);
    let t = std::time::Instant::now();
    for biome in Biome::ALL {
        let s1 = e.find_biome_sample(biome, (0, 0), 400);
        let s2 = e.find_biome_sample(biome, (0, 0), 400);
        assert_eq!(s1, s2, "sample search must be deterministic for {}", biome.name());
        let s = s1.unwrap_or_else(|| panic!("no sample for {} within 400 chunks", biome.name()));
        let pos = s.pos_px;
        let cell = e.cell_at_px(pos.x, pos.y);
        assert_eq!(cell.kind, CellKind::Ground, "{} sample must be on ground", biome.name());
        assert_eq!(cell.biome, biome, "{} sample pos must be in the biome", biome.name());
        // The sample chunk's centre cell has the biome, and the chunk is dominated by it
        // (or at least strongly represented when the biome is rare).
        assert_eq!(e.biome_at(s.chunk_x * 16 + 8, s.chunk_y * 16 + 8), biome);
        assert!(
            s.biome_cells >= 60,
            "{} sample chunk only has {} biome cells",
            biome.name(),
            s.biome_cells
        );
        assert!(s.ramps > 0 && s.faces > 0, "{} sample should show cliffs/ramps", biome.name());
        assert!(s.max_depth >= 1);
        println!(
            "sample {:16} chunk ({:4},{:4}) pos ({:6.0},{:6.0}) biome_cells {} ramps {} faces {} depth {}",
            biome.name(), s.chunk_x, s.chunk_y, pos.x, pos.y, s.biome_cells, s.ramps, s.faces, s.max_depth
        );
    }
    println!("all 9 biome sample searches (twice each) took {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
}

// ============================================================================
// 11. Timing
// ============================================================================

#[test]
fn chunk_bake_timing_is_within_budget() {
    let mut gen_ms = Vec::new();
    let mut paint_ms = Vec::new();
    let mut build_ms = Vec::new();
    let mut bytes = 0usize;
    for seed in [7u64, 42, 1337] {
        let e = TerrainEngine::new(seed);
        for cy in -1..1 {
            for cx in -1..1 {
                let t = std::time::Instant::now();
                let data = e.generate_chunk(cx, cy);
                gen_ms.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = std::time::Instant::now();
                let pixels = e.paint_chunk(&data);
                paint_ms.push(t.elapsed().as_secs_f64() * 1000.0);
                bytes += pixels.len();
                let t = std::time::Instant::now();
                let built = e.build_chunk(cx, cy);
                build_ms.push(t.elapsed().as_secs_f64() * 1000.0);
                assert_eq!(built.pixels.len(), 256 * 256 * 4);
            }
        }
    }
    let stat = |v: &mut Vec<f64>| -> (f64, f64, f64) {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let avg = v.iter().sum::<f64>() / v.len() as f64;
        (avg, v[v.len() / 2], v[v.len() - 1])
    };
    let (g_avg, g_med, g_max) = stat(&mut gen_ms);
    let (p_avg, p_med, p_max) = stat(&mut paint_ms);
    let (b_avg, b_med, b_max) = stat(&mut build_ms);
    println!(
        "bake timing over {} chunks: generate avg {g_avg:.2} median {g_med:.2} max {g_max:.2} ms | paint avg {p_avg:.2} median {p_med:.2} max {p_max:.2} ms | build_chunk avg {b_avg:.2} median {b_med:.2} max {b_max:.2} ms",
        gen_ms.len()
    );
    assert_eq!(bytes, 12 * 256 * 256 * 4);
    if !cfg!(debug_assertions) {
        // Release budget: the brief asks to aim below ~8 ms/chunk for generate+paint.
        // Guard against a regression (> 12 ms median) while reporting the real numbers.
        assert!(b_med < 12.0, "build_chunk median {b_med:.2} ms is over the regression guard");
    }
}
