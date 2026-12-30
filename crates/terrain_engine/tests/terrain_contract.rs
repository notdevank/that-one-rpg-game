//! Integration contract for `terrain_engine`.
//!
//! Covers the whole milestone contract: pinned hashing, deterministic fields, negative
//! coordinates, chunk seam agreement, nine-biome distribution, face/ramp structure, all
//! traversal rules, the ≥20-seed connectivity sweep, painter opacity/palette distinctness,
//! prop placement, spawn/biome-sample helpers and release bake timing.
//!
//! Run with `cargo test -p terrain_engine --release -- --nocapture` to see the reported
//! distribution, connectivity and timing numbers.

use std::collections::{BTreeSet, HashSet};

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
    // Traversal queries work at negative pixel coordinates too: a 2 px step east stays
    // inside the same cell, so it is a Walk on ground or ramp (same y -> same z) and
    // Blocked only when that cell is a Face.
    let p = center(-37, -19);
    let out = e.try_step(p, Px::new(p.x + 2.0, p.y));
    let cell = e.cell(-37, -19);
    if cell.kind == CellKind::Face {
        assert_eq!(out, StepOutcome::Blocked);
        assert_eq!(e.try_step(p, Px::new(p.x + 1.0, p.y)), StepOutcome::Blocked);
        // A face is never a valid source either.
        assert_eq!(
            e.try_step(Px::new(p.x, p.y + 1.0), Px::new(p.x + 1.0, p.y + 1.0)),
            StepOutcome::Blocked
        );
    } else {
        assert_eq!(out, StepOutcome::Walk, "2 px within one cell must walk");
        assert_eq!(e.ground_z_at_px(p.x, p.y), e.ground_z_at_px(p.x + 2.0, p.y));
        if cell.kind == CellKind::Ground {
            assert_eq!(e.ground_z_at_px(p.x, p.y), cell.level as f32 * TIER_PX);
        }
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

/// Independent oracle for the face-band rule: a north→south band scan from
/// `y - FACE_LOOKBACK` over the engine's raw levels returns the band covering `(x, y)`
/// as `(top, H, B_first_low, depth, row)`, or `None` when the cell is Ground. Only ground
/// cells own bands, so bands never overlap.
fn raw_face_band(e: &TerrainEngine, x: i32, y: i32) -> Option<(i32, u8, u8, u8, u8)> {
    let mut g = y - FACE_LOOKBACK;
    while g <= y {
        let h = e.raw_level(x, g);
        let l = e.raw_level(x, g + 1);
        if l < h {
            let d = (h - l) as i32;
            if y > g && y <= g + d {
                return Some((g, h, l, d as u8, (y - g) as u8));
            }
            g += d + 1;
        } else {
            g += 1;
        }
    }
    None
}

#[test]
fn face_and_ramp_structure_is_valid_over_a_sweep() {
    assert_eq!(MAX_FACE_RUN, 3, "the documented face-run cap is one band of MAX_LEVEL tiers");
    assert_eq!(MAX_FACE_RUN as u8, MAX_LEVEL);
    let mut face_cells = 0u64;
    let mut ramp_cells = 0u64;
    let mut steep_ramps = 0u64;
    let mut worst_run = 0u8;
    let mut ramp_depths = [0u64; 6];
    let mut face_depths = [0u64; 6];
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
                        assert!(
                            raw_face_band(&e, cx, cy).is_none(),
                            "ground ({cx},{cy}) inside a band (seed {seed})"
                        );
                    }
                    CellKind::Face | CellKind::Ramp => {
                        // 1. The cell is covered by exactly the oracle's band.
                        let (top, h, b_first, d, row) = raw_face_band(&e, cx, cy).unwrap_or_else(|| {
                            panic!("{:?} ({cx},{cy}) has no band (seed {seed})", c.kind)
                        });
                        assert_eq!(c.band_top_y, top, "band top at ({cx},{cy})");
                        assert_eq!(c.level, h, "high level at ({cx},{cy})");
                        assert_eq!(c.band_depth, d, "band depth at ({cx},{cy})");
                        assert_eq!(c.row, row, "row = cy - top at ({cx},{cy})");
                        assert!(c.row >= 1 && c.row <= c.band_depth);
                        assert!(c.band_depth <= MAX_FACE_RUN, "band deeper than MAX_FACE_RUN");
                        assert!(c.low_level < c.level);
                        assert_eq!(c.band_depth, c.level - b_first, "d = H - B_first");
                        // 2. The band's top cell is Ground at H, the cell after the band
                        //    is Ground; every band cell shares the same kind and context.
                        let top_cell = *grid.cell(cx, top).expect("band top in grid");
                        assert_eq!(top_cell.kind, CellKind::Ground, "band top must be ground at ({cx},{cy})");
                        assert_eq!(top_cell.level, c.level, "band top level = H");
                        let south_y = top + d as i32 + 1;
                        let south = *grid.cell(cx, south_y).expect("south ground in grid");
                        assert_eq!(south.kind, CellKind::Ground, "cell after the band must be ground");
                        // (A band can also cut a trench into a plateau: its south ground
                        // may sit at or above H. Only ramps require a lower south end.)
                        if c.kind == CellKind::Ramp {
                            assert!(south.level < c.level, "ramp south ground must be lower than H");
                        }
                        for j in 1..=d as i32 {
                            let bc = *grid.cell(cx, top + j).unwrap();
                            assert_eq!(bc.kind, c.kind, "band cell ({cx},{}) has a different kind", top + j);
                            assert_eq!(bc.band_top_y, top);
                            assert_eq!(bc.band_depth, d);
                            assert_eq!(bc.level, c.level);
                            assert_eq!(bc.row as i32, j);
                            assert_eq!(bc.low_level, c.low_level);
                        }
                        worst_run = worst_run.max(c.band_depth);
                        if c.kind == CellKind::Face {
                            face_cells += 1;
                            face_depths[c.band_depth as usize] += 1;
                            assert_eq!(c.low_level, b_first, "face low_level = first low boundary B");
                            assert!(!c.is_walkable());
                        } else {
                            ramp_cells += 1;
                            ramp_depths[c.band_depth as usize] += 1;
                            // Ramp low_level is the level of the ground south of the band.
                            assert_eq!(c.low_level, south.level, "ramp low_level = south ground level");
                            let drop = (c.level - south.level) as u32;
                            // Climbable slope: at most 1.5 tiers per band cell.
                            assert!(
                                2 * drop <= 3 * c.band_depth as u32,
                                "ramp ({cx},{cy}) steeper than 1.5 tiers/cell"
                            );
                            if drop > c.band_depth as u32 {
                                steep_ramps += 1;
                            }
                            // The world-space candidate pattern: (x - phase) mod 9 < 2.
                            let off = e.ramp_phase(top, c.band_depth, south.level);
                            assert!(
                                (cx - off).rem_euclid(RAMP_PERIOD) < RAMP_WIDTH,
                                "ramp ({cx},{cy}) violates the candidate pattern"
                            );
                            // 1 px steps along the whole ramp are Walk both ways, and no
                            // single 1 px step changes z by more than the 4 px tolerance.
                            let x = cx as f32 * 16.0 + 8.0;
                            let y_top = (top + 1) as f32 * 16.0;
                            let y_bottom = south_y as f32 * 16.0;
                            let mut y = y_top + 0.5;
                            let mut prev = grid.ground_z_at_px(x, y);
                            while y < y_bottom - 0.5 {
                                let z = grid.ground_z_at_px(x, y + 1.0);
                                assert!((z - prev).abs() <= 4.0, "ramp z step > 4 px at ({cx},{cy})");
                                assert_eq!(
                                    grid.try_step(Px::new(x, y), Px::new(x, y + 1.0)),
                                    StepOutcome::Walk
                                );
                                assert_eq!(
                                    grid.try_step(Px::new(x, y + 1.0), Px::new(x, y)),
                                    StepOutcome::Walk
                                );
                                prev = z;
                                y += 1.0;
                            }
                            assert_eq!(
                                grid.try_step(Px::new(x, y_top - 0.5), Px::new(x, y_top + 0.5)),
                                StepOutcome::Walk
                            );
                            assert_eq!(
                                grid.try_step(Px::new(x, y_bottom - 0.5), Px::new(x, y_bottom + 0.5)),
                                StepOutcome::Walk
                            );
                        }
                    }
                }
                // A maximal face run is exactly one band of depth ≤ MAX_FACE_RUN.
                if c.kind == CellKind::Face {
                    let north_face = grid.cell(cx, cy - 1).map_or(false, |n| n.kind == CellKind::Face);
                    if !north_face {
                        let mut len = 0i32;
                        while grid.cell(cx, cy + len).map_or(false, |n| n.kind == CellKind::Face) {
                            len += 1;
                        }
                        assert_eq!(
                            len as u8, c.band_depth,
                            "face run at ({cx},{cy}) is not exactly one band"
                        );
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
        "structure sweep: {face_cells} face cells, {ramp_cells} ramp cells ({steep_ramps} steeper than 1 tier/cell), longest band/run {worst_run}; face depths {face_depths:?}; ramp depths {ramp_depths:?}"
    );
    assert!(face_cells > 500, "expected plenty of cliff faces, got {face_cells}");
    assert!(ramp_cells > 100, "expected plenty of ramps, got {ramp_cells}");
    assert!(ramp_depths[2] > 0, "expected some multi-cell ramps");
    assert!(worst_run >= 2, "expected some tall cliffs");
    assert!(worst_run <= MAX_FACE_RUN);
}

#[test]
fn face_runs_never_exceed_max_face_run_over_a_large_column_sweep() {
    // Sweep every column in a 160×160-cell window around spawn for 16 seeds (plus the
    // 5-run regression column of seed 42): count maximal Face runs and assert that none
    // is longer than MAX_FACE_RUN (= 3) and that every run is one complete band.
    let seeds = [
        7u64, 42, 1337, 2025, 31, 9001, 123_456, 5, 33, 1, 2, 3, 99, 77, 10, 13,
    ];
    let mut runs = 0u64;
    let mut cells = 0u64;
    let mut worst = 0u8;
    let mut worst_at = (0u64, 0, 0);
    for &seed in &seeds {
        let e = TerrainEngine::new(seed);
        let sp = e.find_spawn();
        let (sx, sy) = px_cell(sp);
        let half = 80;
        let grid = e.cell_grid(sx - half, sy - half, half * 2, half * 2);
        for cy in sy - half..sy + half {
            for cx in sx - half..sx + half {
                let c = *grid.cell(cx, cy).unwrap();
                cells += 1;
                if c.kind != CellKind::Face {
                    continue;
                }
                let north_face = grid.cell(cx, cy - 1).map_or(false, |n| n.kind == CellKind::Face);
                if north_face {
                    continue;
                }
                runs += 1;
                let mut len = 0i32;
                while grid.cell(cx, cy + len).map_or(false, |n| n.kind == CellKind::Face) {
                    len += 1;
                }
                // Every face run is one band: length = depth of the top cell's band.
                assert_eq!(len as u8, c.band_depth, "run at ({cx},{cy}) seed {seed} is not one band");
                assert!(
                    len as u8 <= MAX_FACE_RUN,
                    "seed {seed}: face run of {len} cells at ({cx},{cy}) exceeds MAX_FACE_RUN"
                );
                if len as u8 > worst {
                    worst = len as u8;
                    worst_at = (seed, cx, cy);
                }
            }
        }
    }
    println!(
        "face-run sweep: {} cells over {} seeds (160x160 around each spawn), {runs} maximal Face runs, max run length {worst} at {worst_at:?}",
        cells, seeds.len()
    );
    assert!(runs > 5000, "expected thousands of maximal runs, got {runs}");
    assert_eq!(worst, MAX_FACE_RUN, "the sweep should show that 3-cell runs do occur");

    // Regression from the adversarial review: seed 42, column x = -187 used to contain a
    // 5-cell maximal Face run at y = 0..=4 (raw 3,1,3,2,0,0,0). It must be gone, and the
    // whole column must honour the cap.
    let e = TerrainEngine::new(42);
    let grid = e.cell_grid(-192, -16, 16, 40);
    let mut col = String::new();
    let mut raws = String::new();
    for y in -8..16 {
        let c = *grid.cell(-187, y).unwrap();
        let ch = match c.kind {
            CellKind::Ground => char::from_digit(c.level as u32, 10).unwrap(),
            CellKind::Face => 'F',
            CellKind::Ramp => 'R',
        };
        col.push(ch);
        raws.push(char::from_digit(e.raw_level(-187, y) as u32, 10).unwrap());
    }
    println!("seed 42 x=-187 kinds y=-8..16: {col} | raw: {raws}");
    let mut run = 0i32;
    for y in -8..16 {
        if grid.cell(-187, y).unwrap().kind == CellKind::Face {
            run += 1;
            assert!(run <= MAX_FACE_RUN as i32, "seed 42 x=-187 still has a run > {MAX_FACE_RUN}");
        } else {
            run = 0;
        }
    }
    // The old 5-run covered y = 0..=4; that exact span cannot be all Face any more.
    let five = (0..=4).all(|y| grid.cell(-187, y).unwrap().kind == CellKind::Face);
    assert!(!five, "seed 42 x=-187: the old 5-cell face run y=0..=4 is back");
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
// 7. Directed connectivity sweep (real traversal, >= 20 seeds)
// ============================================================================

/// Summary of a directed reachability query from the spawn cell inside a window.
#[derive(Clone, Copy, Debug)]
struct DirectedStats {
    reachable: usize,
    walkable: usize,
    ratio: f64,
    ramps: usize,
    levels: u32,
    max_interior_island: usize,
    clipped_components: usize,
}

/// Directed reachability (real traversal: drops one-way, ramps both ways, higher ground
/// never climbable) from the spawn cell inside a `(2·half)²`-cell window around it.
/// Unreachable walkable components that touch the window border are reported separately:
/// they may continue outside the window (their ramp can be beyond it) and are counted as
/// "clipped"; components fully inside the window are real islands.
fn directed_stats(e: &TerrainEngine, half: i32) -> (DirectedStats, Px) {
    let sp = e.find_spawn();
    let (sx, sy) = px_cell(sp);
    let (x0, y0, side) = (sx - half, sy - half, half * 2);
    let map = e.reach_map(x0, y0, side, side);
    let start = map.cell(sx, sy).copied().expect("spawn cell inside the window");
    assert!(start.is_walkable(), "spawn must be on walkable ground");
    let stats = map.stats_from((sx, sy));
    let reach: HashSet<(i32, i32)> = map.reachable_cells((sx, sy)).into_iter().collect();
    let unreachable: HashSet<(i32, i32)> = map
        .walkable_cells()
        .iter()
        .copied()
        .filter(|c| !reach.contains(c))
        .collect();
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    let mut max_interior_island = 0usize;
    let mut clipped_components = 0usize;
    for &cell in &unreachable {
        if !seen.insert(cell) {
            continue;
        }
        let mut stack = vec![cell];
        let mut n = 0usize;
        let mut touches_edge = false;
        while let Some((cx, cy)) = stack.pop() {
            n += 1;
            if cx == x0 || cy == y0 || cx == x0 + side - 1 || cy == y0 + side - 1 {
                touches_edge = true;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let q = (cx + dx, cy + dy);
                if unreachable.contains(&q) && seen.insert(q) {
                    stack.push(q);
                }
            }
        }
        if touches_edge {
            clipped_components += 1;
        } else {
            max_interior_island = max_interior_island.max(n);
        }
    }
    let ds = DirectedStats {
        reachable: stats.reachable,
        walkable: stats.walkable,
        ratio: stats.ratio() as f64,
        ramps: stats.ramps,
        levels: stats.distinct_levels(),
        max_interior_island,
        clipped_components,
    };
    (ds, sp)
}

/// The nine seeds the runtime can boot or cycle to with `N` plus seed 33 (which used to
/// spawn in a 10-cell cliff pit).
const RUNTIME_SEEDS: [u64; 9] = [7, 42, 1337, 2025, 31, 9001, 123_456, 5, 33];
/// Minimum directed-reachable cell count for a spawn inside a 96×96-cell window.
/// Measured minimum over 28 seeds: 5244 (the threshold leaves headroom; trapped pit
/// spawns reach < 50 cells and are rejected by `find_spawn` itself).
const SPAWN_REACH_MIN_96: usize = 4000;
/// Largest allowed unreachable walkable component that does NOT touch the window border.
/// Measured maximum over 28 seeds: 43 cells; 64 is the documented bound.
const INTERIOR_ISLAND_MAX: usize = 64;
/// Lowest accepted reachable/walkable ratio in the 96×96 window. The ratio is honest but
/// window-limited: a large plateau whose only ramps lie outside the window is counted
/// unreachable even though it is reachable in the open world (measured minimum 0.604 for
/// seed 2). The real "no trapped region" guarantees are the reachable-count floor and the
/// interior-island bound; this ratio floor only catches catastrophic regressions.
const WINDOW_RATIO_FLOOR: f64 = 0.55;

#[test]
fn directed_connectivity_sweep_from_spawn() {
    // Report the nine runtime / extra seeds in full.
    for &seed in &RUNTIME_SEEDS {
        let e = TerrainEngine::new(seed);
        let t = std::time::Instant::now();
        let (ds, sp) = directed_stats(&e, 48);
        println!(
            "directed reach seed {seed:>6}: spawn ({:>4},{:>4}) reachable {}/{} = {:.4}; reachable ramps {}, ground levels {}, largest interior island {} cell(s), {} clipped edge component(s) — {:.0} ms",
            cell_x(sp.x), cell_y(sp.y), ds.reachable, ds.walkable, ds.ratio, ds.ramps, ds.levels, ds.max_interior_island, ds.clipped_components,
            t.elapsed().as_secs_f64() * 1000.0
        );
        assert!(ds.walkable > 7000, "window too small: {}", ds.walkable);
        assert!(
            ds.reachable >= SPAWN_REACH_MIN_96,
            "seed {seed}: spawn component only reaches {} cells in a 96×96 window",
            ds.reachable
        );
        assert!(ds.ramps >= 1, "seed {seed}: no ramp is reachable from spawn");
        assert!(ds.levels >= 2, "seed {seed}: spawn component has only one ground level");
        assert!(
            ds.max_interior_island <= INTERIOR_ISLAND_MAX,
            "seed {seed}: unreachable island of {} cells inside the window",
            ds.max_interior_island
        );
        assert!(ds.ratio >= WINDOW_RATIO_FLOOR, "seed {seed}: reachable ratio {:.3} below floor", ds.ratio);
    }

    // Full sweep: runtime seeds ∪ 24-seed list (deduplicated) = 28 seeds.
    let mut all: Vec<u64> = RUNTIME_SEEDS.to_vec();
    for s in SWEEP_SEEDS {
        if !all.contains(&s) {
            all.push(s);
        }
    }
    let mut min_ratio = (1.0f64, 0u64);
    let mut min_reach = (usize::MAX, 0u64);
    let mut max_island = (0usize, 0u64);
    let mut max_reachable_ramps = 0usize;
    for &seed in &all {
        let e = TerrainEngine::new(seed);
        let (ds, _) = directed_stats(&e, 48);
        assert!(ds.reachable >= SPAWN_REACH_MIN_96, "seed {seed}: reachable {}", ds.reachable);
        assert!(ds.ramps >= 1, "seed {seed}: no reachable ramp");
        assert!(ds.levels >= 2, "seed {seed}: single-level spawn component");
        assert!(ds.max_interior_island <= INTERIOR_ISLAND_MAX, "seed {seed}: interior island {}", ds.max_interior_island);
        assert!(ds.ratio >= WINDOW_RATIO_FLOOR, "seed {seed}: ratio {:.3}", ds.ratio);
        if ds.ratio < min_ratio.0 {
            min_ratio = (ds.ratio, seed);
        }
        if ds.reachable < min_reach.0 {
            min_reach = (ds.reachable, seed);
        }
        if ds.max_interior_island > max_island.0 {
            max_island = (ds.max_interior_island, seed);
        }
        max_reachable_ramps = max_reachable_ramps.max(ds.ramps);
    }
    println!(
        "directed connectivity sweep: {} seeds, 96×96-cell window around spawn: min reachable {} cells (seed {}), min ratio {:.4} (seed {}; window-limited when a plateau's ramp lies outside the window), largest interior unreachable island {} cell(s) (seed {}). Thresholds: reachable ≥ {SPAWN_REACH_MIN_96}, interior island ≤ {INTERIOR_ISLAND_MAX}, ratio ≥ {WINDOW_RATIO_FLOOR}.",
        all.len(), min_reach.0, min_reach.1, min_ratio.0, min_ratio.1, max_island.0, max_island.1
    );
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
    // --- spawns: every seed gets a large directed-reachable component with verticality ---
    for seed in RUNTIME_SEEDS.into_iter().chain(SWEEP_SEEDS) {
        let e = TerrainEngine::new(seed);
        let sp = e.find_spawn();
        assert_eq!(sp, e.find_spawn(), "spawn must be deterministic");
        let cell = e.cell_at_px(sp.x, sp.y);
        assert_eq!(cell.kind, CellKind::Ground, "spawn cell must be ground for seed {seed}");
        let (ccx, ccy) = px_cell(sp);
        assert!((-9..=24).contains(&ccx) && (-9..=24).contains(&ccy), "spawn drifted: {sp:?}");
        // Independent check of the spawn component in a 64×64-cell window.
        let map = e.reach_map(ccx - 32, ccy - 32, 64, 64);
        let stats = map.stats_from((ccx, ccy));
        assert!(
            stats.reachable >= terrain_engine::SPAWN_REACH_MIN,
            "seed {seed}: spawn ({ccx},{ccy}) only reaches {} cells in a 64×64 window",
            stats.reachable
        );
        assert!(stats.ramps >= 1, "seed {seed}: spawn component has no ramp");
        assert!(stats.distinct_levels() >= 2, "seed {seed}: spawn component has one ground level");
        // The spawn component must be spread out, not a small enclosed shelf.
        assert!(stats.ratio() > 0.5, "seed {seed}: spawn reach ratio {:.3}", stats.ratio());
    }

    // --- B-key biome samples: never trapped, deterministic, and mostly the biome ---
    let mut worst = (u32::MAX, 0u64, "");
    let mut samples_checked = 0;
    let t = std::time::Instant::now();
    for seed in RUNTIME_SEEDS {
        let e = TerrainEngine::new(seed);
        for biome in Biome::ALL {
            let s = e
                .find_biome_sample(biome, (0, 0), 400)
                .unwrap_or_else(|| panic!("no sample for {} within 400 chunks (seed {seed})", biome.name()));
            let pos = s.pos_px;
            let cell = e.cell_at_px(pos.x, pos.y);
            assert_eq!(cell.kind, CellKind::Ground, "{} sample must be on ground", biome.name());
            assert_eq!(cell.biome, biome, "{} sample pos must be in the biome", biome.name());
            assert_eq!(e.biome_at(s.chunk_x * 16 + 8, s.chunk_y * 16 + 8), biome);
            assert!(
                s.biome_cells >= 100,
                "{} sample chunk only has {} biome cells",
                biome.name(),
                s.biome_cells
            );
            assert!(s.ramps > 0 && s.faces > 0, "{} sample should show cliffs/ramps", biome.name());
            assert!(s.max_depth >= 1);
            // Directed reachability of the landing in a 32×32-cell window around the chunk.
            let stats = e.reachable_stats(
                pos,
                s.chunk_x * 16 + 8 - 16,
                s.chunk_y * 16 + 8 - 16,
                32,
                32,
            );
            assert_eq!(
                stats.reachable as u32, s.reachable_cells,
                "sample.reachable_cells must equal an independent directed query"
            );
            assert!(
                stats.reachable >= terrain_engine::BIOME_SAMPLE_REACH_MIN,
                "seed {seed} {}: landing only reaches {} cells — trapped sample!",
                biome.name(),
                stats.reachable
            );
            // The landing component should contain a ramp (verticality is usable, not
            // just visible on a shelf behind walls).
            assert!(
                stats.ramps >= 1,
                "seed {seed} {}: sample component has no reachable ramp ({} reachable cells)",
                biome.name(),
                stats.reachable
            );
            if s.reachable_cells < worst.0 {
                worst = (s.reachable_cells, seed, biome.name());
            }
            samples_checked += 1;
        }
    }
    println!(
        "spawn checks passed on {} seeds; B samples: {samples_checked} (9 biomes × 9 runtime seeds) all non-trapped, worst landing component {} reachable cells (seed {}, {}); search+checks took {:.0} ms",
        RUNTIME_SEEDS.len() + SWEEP_SEEDS.len(),
        worst.0, worst.1, worst.2,
        t.elapsed().as_secs_f64() * 1000.0
    );

    // Determinism of the sample search (and the B-key targets) for one seed.
    let e = TerrainEngine::new(7);
    for biome in Biome::ALL {
        let s1 = e.find_biome_sample(biome, (0, 0), 400);
        let s2 = e.find_biome_sample(biome, (0, 0), 400);
        assert_eq!(s1, s2, "sample search must be deterministic for {}", biome.name());
        let s = s1.unwrap();
        println!(
            "sample {:16} chunk ({:4},{:4}) pos ({:6.0},{:6.0}) biome_cells {} reachable_cells {} ramps {} faces {} depth {}",
            biome.name(), s.chunk_x, s.chunk_y, s.pos_px.x, s.pos_px.y, s.biome_cells, s.reachable_cells, s.ramps, s.faces, s.max_depth
        );
    }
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
