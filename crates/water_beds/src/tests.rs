//! Contract tests for the water-bed painter, plus a few ignored diagnostics.
//!
//! Run with `cargo test -p water_beds --release`. The ignored tests write PPM previews to
//! `/tmp/water_beds_previews` or print release timings/coverage tables and never run by
//! default.

use crate::{BedKind, BedPalette, Rgb, paint_rect, palette, pixel};
use std::collections::HashSet;

const SEED: u64 = 7;

/// Paint an `w × h` grid of pixels on a world-anchored origin.
fn sample(seed: u64, kind: BedKind, x0: f32, y0: f32, w: usize, h: usize, depth: f32) -> Vec<[u8; 4]> {
    let mut out = Vec::with_capacity(w * h);
    for row in 0..h {
        for col in 0..w {
            out.push(pixel(seed, kind, x0 + col as f32, y0 + row as f32, depth));
        }
    }
    out
}

fn count_colour(pixels: &[[u8; 4]], colour: Rgb) -> usize {
    pixels
        .iter()
        .filter(|p| [p[0], p[1], p[2]] == colour)
        .count()
}

fn count_ramp(pixels: &[[u8; 4]], ramp: &[Rgb]) -> usize {
    ramp.iter().map(|&c| count_colour(pixels, c)).sum()
}

fn luma(px: [u8; 4]) -> f32 {
    0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32
}

fn luma_rgb(c: Rgb) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

// ---------------------------------------------------------------------------------------
// 1. Determinism
// ---------------------------------------------------------------------------------------

#[test]
fn pixel_is_deterministic_including_negative_and_fractional_coords() {
    let coords: [(f32, f32); 10] = [
        (0.0, 0.0),
        (-123.75, -45.25),
        (17.5, -0.5),
        (-0.01, 3.99),
        (-0.25, -0.25),
        (-64.0, -32.0),
        (1000.25, -777.5),
        (255.999, 256.001),
        (-31.5, 0.5),
        (0.5, -0.5),
    ];
    for kind in BedKind::ALL {
        for &(x, y) in &coords {
            for &depth in &[0.0f32, 0.05, 0.25, 0.6, 0.85, 1.4, -0.3] {
                let a = pixel(SEED, kind, x, y, depth);
                let b = pixel(SEED, kind, x, y, depth);
                assert_eq!(a, b, "{kind:?} at ({x}, {y}) depth {depth}");
                assert_eq!(a[3], 255);
            }
        }
        // Nearby fractional samples are deterministic too and do not blow up to NaN/black.
        let mut seen = HashSet::new();
        for i in -40..=40 {
            let t = i as f32 * 0.83;
            let p = pixel(SEED, kind, -17.3 + t, -9.7 - t * 0.5, 0.3);
            assert_eq!(p, pixel(SEED, kind, -17.3 + t, -9.7 - t * 0.5, 0.3));
            let palette_set: HashSet<[u8; 3]> = palette(kind).colors().into_iter().collect();
            assert!(palette_set.contains(&[p[0], p[1], p[2]]));
            seen.insert(p);
        }
        assert!(seen.len() >= 2, "{kind:?}: fractional sweep collapsed to one colour");
    }
}

#[test]
fn paint_rect_is_repeatable() {
    for kind in BedKind::ALL {
        let depth_at = |x: f32, y: f32| ((x * 0.021 + y * 0.013).sin() * 0.5 + 0.5).clamp(0.0, 1.0) * 0.9;
        let a = paint_rect(SEED, kind, -48.5, 23.25, 48, 37, depth_at);
        let b = paint_rect(SEED, kind, -48.5, 23.25, 48, 37, depth_at);
        assert_eq!(a, b);
        assert_eq!(a.len(), 48 * 37 * 4);
        // Every pixel is opaque.
        assert!(a.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        // paint_rect agrees with pixel() point for point.
        for row in 0..37usize {
            for col in 0..48usize {
                let x = -48.5 + col as f32;
                let y = 23.25 + row as f32;
                let p = pixel(SEED, kind, x, y, depth_at(x, y));
                let off = (row * 48 + col) * 4;
                assert_eq!(&a[off..off + 4], &p[..]);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// 2. Chunk seam: sub-rects stitch exactly into the full rect (positive and negative origin)
// ---------------------------------------------------------------------------------------

#[test]
fn chunks_stitch_without_seams() {
    let depth_at = |x: f32, y: f32| ((x * 0.031 + y * 0.017).sin().abs() * 0.65).min(1.0);
    for kind in BedKind::ALL {
        for (ox, oy) in [(0.0f32, 0.0f32), (-64.0, -96.0), (13.0, -21.0)] {
            let whole = paint_rect(SEED, kind, ox, oy, 64, 64, depth_at);
            let mut stitched = vec![0u8; 64 * 64 * 4];
            for (sx, sy) in [(0usize, 0usize), (32, 0), (0, 32), (32, 32)] {
                let sub = paint_rect(
                    SEED,
                    kind,
                    ox + sx as f32,
                    oy + sy as f32,
                    32,
                    32,
                    depth_at,
                );
                for row in 0..32 {
                    let dst = ((sy + row) * 64 + sx) * 4;
                    let src = row * 32 * 4;
                    stitched[dst..dst + 32 * 4].copy_from_slice(&sub[src..src + 32 * 4]);
                }
            }
            assert_eq!(whole, stitched, "{kind:?} seam at ({ox}, {oy})");
        }
    }
}

// ---------------------------------------------------------------------------------------
// 3. Palette purity & opacity
// ---------------------------------------------------------------------------------------

#[test]
fn every_pixel_is_opaque_and_inside_its_palette() {
    for kind in BedKind::ALL {
        let allowed: HashSet<[u8; 3]> = palette(kind).colors().into_iter().collect();
        assert_eq!(allowed.len(), palette(kind).colors().len());
        for &depth in &[0.0f32, 0.05, 0.2, 0.45, 0.8] {
            for row in 0..96usize {
                for col in 0..96usize {
                    // negative, fractional origin exercises floor-cell handling too
                    let x = -37.5 + col as f32;
                    let y = -51.25 + row as f32;
                    let px = pixel(SEED, kind, x, y, depth);
                    assert_eq!(px[3], 255, "{kind:?} depth {depth} not opaque at ({x}, {y})");
                    let rgb = [px[0], px[1], px[2]];
                    assert!(
                        allowed.contains(&rgb),
                        "{kind:?} depth {depth}: colour {rgb:?} at ({x}, {y}) not in palette"
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// 4. All 14 palettes distinct + 9. palette quality
// ---------------------------------------------------------------------------------------

#[test]
fn all_palettes_are_distinct_and_well_formed() {
    let mut grounds = HashSet::new();
    let mut stones = HashSet::new();
    let mut wholes = HashSet::new();
    for kind in BedKind::ALL {
        let p = palette(kind);
        assert!(
            grounds.insert(p.ground[2]),
            "{kind:?}: duplicate ground[2] {:?}",
            p.ground[2]
        );
        assert!(
            stones.insert(p.stone[2]),
            "{kind:?}: duplicate stone[2] {:?}",
            p.stone[2]
        );
        assert!(wholes.insert(p.colors()), "{kind:?}: duplicate palette");
    }
    assert_eq!(grounds.len(), BedKind::COUNT);
    assert_eq!(stones.len(), BedKind::COUNT);
    assert_eq!(wholes.len(), BedKind::COUNT);

    for kind in BedKind::ALL {
        let p = palette(kind);
        // Every role colour inside one palette is distinct, so role-count tests mean what
        // they say.
        let colors = p.colors();
        let unique: HashSet<Rgb> = colors.iter().copied().collect();
        assert_eq!(unique.len(), colors.len(), "{kind:?}: duplicate colours in palette");

        // Ramps run dark -> light in luminance, adjacent tones are never identical.
        let ordered = |label: &str, ramp: &[Rgb]| {
            for pair in ramp.windows(2) {
                assert!(
                    luma_rgb(pair[0]) < luma_rgb(pair[1]),
                    "{kind:?}: {label} ramp not dark->light: {:?} then {:?}",
                    pair[0],
                    pair[1]
                );
            }
        };
        ordered("ground", &p.ground);
        ordered("stone", &p.stone);
        for way in &p.pebble {
            ordered("pebble", way);
        }
        ordered("moss", &p.moss);
        ordered("plant", &p.plant);
        ordered("plant_alt", &p.plant_alt);
        ordered("leaf", &p.leaf);
        ordered("wood", &p.wood);
        ordered("accent", &p.accent);

        // Deep tones stay coloured (not black); only the outline sits in the darkest slot.
        for &c in &colors {
            let sum = c[0] as u32 + c[1] as u32 + c[2] as u32;
            if c == p.outline {
                assert!(sum >= 70, "{kind:?}: outline {c:?} too black");
            } else {
                assert!(sum >= 100, "{kind:?}: colour {c:?} too close to black");
            }
        }
        // Warm-umber contour: red > green > blue and inside the project's umber band.
        let o = p.outline;
        assert!(o[0] > o[1] && o[1] > o[2], "{kind:?}: outline {o:?} is not warm umber");
        assert!(
            (40..=60).contains(&o[0]) && (24..=38).contains(&o[1]) && (12..=30).contains(&o[2]),
            "{kind:?}: outline {o:?} outside the umber range"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 5. Seed variation
// ---------------------------------------------------------------------------------------

#[test]
fn different_seeds_change_more_than_eight_percent_of_pixels() {
    const W: usize = 64;
    for kind in BedKind::ALL {
        let a = sample(7, kind, -16.0, -16.0, W, W, 0.25);
        let b = sample(42, kind, -16.0, -16.0, W, W, 0.25);
        let diff = a.iter().zip(&b).filter(|(x, y)| x != y).count();
        let pct = diff as f32 * 100.0 / (W * W) as f32;
        assert!(
            diff * 100 > W * W * 8,
            "{kind:?}: seeds 7 vs 42 differ on only {diff} px ({pct:.1}%)"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 6. Signature coverage at showroom depth (0.25) + 8. render sanity
// ---------------------------------------------------------------------------------------

/// Expected signature roles (role name, colours, minimum pixel count) for a 256×256 sample
/// at depth 0.25. Levels are set well below the measured counts so the test demands
/// generous, readable motifs rather than lucky single pixels.
fn signature_roles(kind: BedKind, pal: &'static BedPalette) -> Vec<(&'static str, &'static [Rgb], usize)> {
    match kind {
        BedKind::Riverbed => vec![
            ("moss", &pal.moss[..], 40),
            ("plant", &pal.plant[..], 40),
            ("wood", &pal.wood[..], 40),
            ("leaf", &pal.leaf[..], 30),
        ],
        BedKind::Creekbed => vec![
            ("plant", &pal.plant[..], 40),
            ("leaf", &pal.leaf[..], 20),
            ("wood", &pal.wood[..], 10),
            ("glint", std::slice::from_ref(&pal.glint), 4),
        ],
        BedKind::PondFloor => vec![
            ("plant", &pal.plant[..], 40),
            ("accent", &pal.accent[..], 20),
            ("leaf", &pal.leaf[..], 30),
            ("wood", &pal.wood[..], 20),
            ("moss", &pal.moss[..], 20),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
        BedKind::TarnBed => vec![
            ("plant", &pal.plant[..], 20),
            ("plant_alt", &pal.plant_alt[..], 40),
            ("accent", &pal.accent[..], 40),
            ("glint", std::slice::from_ref(&pal.glint), 4),
        ],
        BedKind::SwampBed => vec![
            ("wood", &pal.wood[..], 80),
            ("plant", &pal.plant[..], 20),
            ("leaf", &pal.leaf[..], 30),
            ("accent", &pal.accent[..], 20),
            ("moss", &pal.moss[..], 40),
        ],
        BedKind::MarshBed => vec![
            ("plant", &pal.plant[..], 15),
            ("plant_alt", &pal.plant_alt[..], 40),
            ("wood", &pal.wood[..], 20),
            ("accent", &pal.accent[..], 8),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
        BedKind::BeachShore => vec![
            ("accent", &pal.accent[..], 60),
            ("wood", &pal.wood[..], 30),
            ("leaf", &pal.leaf[..], 15),
            ("plant_alt", &pal.plant_alt[..], 15),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
        BedKind::OceanSeabed => vec![
            ("plant", &pal.plant[..], 60),
            ("plant_alt", &pal.plant_alt[..], 20),
            ("accent", &pal.accent[..], 30),
            ("glint", std::slice::from_ref(&pal.glint), 2),
        ],
        BedKind::TidePoolBed => vec![
            ("accent", &pal.accent[..], 60),
            ("plant", &pal.plant[..], 30),
            ("plant_alt", &pal.plant_alt[..], 20),
            ("leaf", &pal.leaf[..], 10),
            ("moss", &pal.moss[..], 30),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
        BedKind::CenoteFloor => vec![
            ("plant", &pal.plant[..], 40),
            ("plant_alt", &pal.plant_alt[..], 20),
            ("wood", &pal.wood[..], 20),
            ("accent", &pal.accent[..], 15),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
        BedKind::OasisBed => vec![
            ("wood", &pal.wood[..], 40),
            ("plant", &pal.plant[..], 15),
            ("plant_alt", &pal.plant_alt[..], 20),
            ("accent", &pal.accent[..], 15),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
        BedKind::PlungePoolBed => vec![
            ("moss", &pal.moss[..], 30),
            ("plant", &pal.plant[..], 10),
            ("wood", &pal.wood[..], 10),
            ("glint", std::slice::from_ref(&pal.glint), 4),
        ],
        BedKind::HotSpringBed => vec![
            ("accent", &pal.accent[..], 200),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
        BedKind::FrozenLakeBed => vec![
            ("plant_alt", &pal.plant_alt[..], 30),
            ("wood", &pal.wood[..], 20),
            ("leaf", &pal.leaf[..], 10),
            ("glint", std::slice::from_ref(&pal.glint), 3),
        ],
    }
}

#[test]
fn signature_roles_render_generously_at_showroom_depth() {
    const SIZE: usize = 256;
    for kind in BedKind::ALL {
        let pal = palette(kind);
        let px = sample(SEED, kind, -40.0, -24.0, SIZE, SIZE, 0.25);

        // Stones: generous stone / pebble tone coverage.
        let stones = count_ramp(&px, &pal.stone)
            + count_ramp(&px, &pal.pebble[0])
            + count_ramp(&px, &pal.pebble[1])
            + count_ramp(&px, &pal.pebble[2]);
        assert!(stones > 400, "{kind:?}: only {stones} stone/pebble pixels");
        // 1px umber contours on the hard forms.
        let outlines = count_colour(&px, pal.outline);
        assert!(outlines > 40, "{kind:?}: only {outlines} outline pixels");

        // Ground variation: at least 3 ground tones (Hot Spring: bands use ground + accent).
        if kind == BedKind::HotSpringBed {
            let mut tones: HashSet<Rgb> = HashSet::new();
            for &c in pal.ground.iter().chain(pal.accent.iter()) {
                if count_colour(&px, c) > 0 {
                    tones.insert(c);
                }
            }
            assert!(tones.len() >= 3, "Hot Spring: only {} band tones", tones.len());
        } else {
            let tones = pal
                .ground
                .iter()
                .filter(|&&c| count_colour(&px, c) > 0)
                .count();
            assert!(tones >= 3, "{kind:?}: only {tones} ground tones in 256x256");
        }

        // Signature motif coverage.
        for (name, ramp, min) in signature_roles(kind, pal) {
            let n = count_ramp(&px, ramp);
            assert!(
                n >= min,
                "{kind:?}: signature role `{name}` rendered {n} px, expected at least {min}"
            );
        }
    }
}

#[test]
fn renders_are_varied_and_never_uniform() {
    const SIZE: usize = 256;
    for kind in BedKind::ALL {
        let pal = palette(kind);
        let px = sample(SEED, kind, 16.0, 32.0, SIZE, SIZE, 0.25);
        let distinct: HashSet<Rgb> = px.iter().map(|p| [p[0], p[1], p[2]]).collect();
        assert!(
            distinct.len() >= 10,
            "{kind:?}: only {} distinct colours in 256x256",
            distinct.len()
        );
        let allowed: HashSet<Rgb> = pal.colors().into_iter().collect();
        assert!(distinct.is_subset(&allowed), "{kind:?}: colour outside palette");
        // Palette utilisation: lively use of the palette at showroom depth. Hot Spring
        // deliberately leaves its plant/leaf/wood roles unused, so it has a lower floor.
        let min_colours = if kind == BedKind::HotSpringBed { 14 } else { 20 };
        assert!(
            distinct.len() >= min_colours,
            "{kind:?}: only {} of {} palette colours used",
            distinct.len(),
            allowed.len()
        );
        let ground_tones = pal.ground.iter().filter(|c| distinct.contains(*c)).count();
        assert!(
            ground_tones >= 2,
            "{kind:?}: ground collapsed to {ground_tones} tone(s)"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 7. Depth response
// ---------------------------------------------------------------------------------------

#[test]
fn deep_beds_get_darker_and_lose_their_details() {
    const W: usize = 128;
    for kind in BedKind::ALL {
        let pal = palette(kind);
        let shallow = sample(SEED, kind, -32.0, -16.0, W, W, 0.10);
        let show = sample(SEED, kind, -32.0, -16.0, W, W, 0.12);
        let deep = sample(SEED, kind, -32.0, -16.0, W, W, 0.85);
        let mean = |p: &[[u8; 4]]| p.iter().map(|&x| luma(x)).sum::<f32>() / p.len() as f32;
        let m_shallow = mean(&shallow);
        let m_deep = mean(&deep);
        assert!(
            m_shallow > m_deep + 4.0,
            "{kind:?}: mean luminance shallow {m_shallow:.1} vs deep {m_deep:.1}"
        );

        // Detail colours: signature accent/plant/leaf/wood roles vanish in the deep zone.
        let detail_set: HashSet<Rgb> = pal
            .accent
            .iter()
            .chain(pal.leaf.iter())
            .chain(pal.plant.iter())
            .chain(pal.plant_alt.iter())
            .chain(pal.wood.iter())
            .copied()
            .collect();
        let count_details = |pixels: &[[u8; 4]]| {
            pixels
                .iter()
                .filter(|p| detail_set.contains(&[p[0], p[1], p[2]]))
                .count()
        };
        let d_show = count_details(&show);
        let d_deep = count_details(&deep);
        assert!(
            d_show > 0,
            "{kind:?}: no signature detail pixels at depth 0.12"
        );
        assert!(
            d_deep < d_show / 4,
            "{kind:?}: detail pixels shallow {d_show} vs deep {d_deep}"
        );
        assert_eq!(d_deep, 0, "{kind:?}: details survive at depth 0.85 ({d_deep} px)");
    }
}

#[test]
fn hot_spring_and_frozen_lake_respect_their_art_rules() {
    // Hot Spring: no plants, leaves or wood anywhere (stone plates, pools, bands, glints only).
    let hot = palette(BedKind::HotSpringBed);
    for &depth in &[0.05f32, 0.25, 0.5] {
        let px = sample(SEED, BedKind::HotSpringBed, -24.0, -24.0, 192, 192, depth);
        for (name, ramp) in [
            ("plant", &hot.plant[..]),
            ("plant_alt", &hot.plant_alt[..]),
            ("leaf", &hot.leaf[..]),
            ("wood", &hot.wood[..]),
            ("moss", &hot.moss[..]),
        ] {
            assert_eq!(
                count_ramp(&px, ramp),
                0,
                "Hot Spring renders `{name}` pixels at depth {depth}"
            );
        }
        // Stone plates and glints are present.
        assert!(count_ramp(&px, &hot.stone) > 200);
        assert!(count_colour(&px, hot.glint) > 0);
    }

    // Frozen lake: no lush greens (`plant` role is never painted).
    let frozen = palette(BedKind::FrozenLakeBed);
    for &depth in &[0.05f32, 0.25, 0.5] {
        let px = sample(SEED, BedKind::FrozenLakeBed, -24.0, 7.0, 192, 192, depth);
        assert_eq!(
            count_ramp(&px, &frozen.plant),
            0,
            "Frozen lake renders lush plant pixels at depth {depth}"
        );
        assert!(count_ramp(&px, &frozen.plant_alt) > 0);
    }
}

#[test]
fn beach_wet_margin_uses_darker_wet_sand_only() {
    let pal = palette(BedKind::BeachShore);
    let wet = sample(SEED, BedKind::BeachShore, -20.0, 13.0, 128, 128, 0.04);
    let n = wet.len();
    // Wet margin: calm damp golden sand. No dry-sand light tone; mostly ground[1]/[2];
    // ground[0] only in sparse damp pockets (<15% of the band).
    assert_eq!(count_colour(&wet, pal.ground[3]), 0);
    let g0 = count_colour(&wet, pal.ground[0]);
    let g1 = count_colour(&wet, pal.ground[1]);
    let g2 = count_colour(&wet, pal.ground[2]);
    assert!(g1 > 0 && g2 > 0, "wet margin needs both damp tones");
    assert!(
        g0 * 100 < n * 15,
        "damp ground[0] pockets should stay under 15% of the wet band: {g0} of {n}"
    );
    assert!(
        (g1 + g2) * 100 > n * 75,
        "wet margin should be mostly ground[1]/[2]: {} of {n}",
        g1 + g2
    );
    // Glints stay sparse (no dense white dots): present, but under 2% of the band.
    let glints = count_colour(&wet, pal.glint);
    assert!(glints > 0, "wet margin should still catch a few glints");
    assert!(
        glints * 100 < n * 2,
        "wet-margin glints too dense: {glints} of {n}"
    );
    // Dry sand a little further up the beach has the light tones again.
    let dry = sample(SEED, BedKind::BeachShore, -20.0, 13.0, 128, 128, 0.25);
    assert!(count_colour(&dry, pal.ground[3]) > 0);
    assert!(count_colour(&dry, pal.ground[2]) > 0);
}

// ---------------------------------------------------------------------------------------
// Ignored diagnostics (never run by default)
// ---------------------------------------------------------------------------------------

#[test]
#[ignore = "diagnostic: prints role coverage per kind at depth 0.25"]
fn coverage_report() {
    const SIZE: usize = 256;
    println!(
        "{:<14} {:>6} {:>6} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} | {:>5} {:>5} {:>5} {:>4} {:>5}",
        "kind", "gnd%", "stone%", "det%", "moss", "acc", "plant", "p_alt", "leaf", "wood", "glint", "outl%", "nw%", "clust", "gton", "cols"
    );
    for kind in BedKind::ALL {
        let pal = palette(kind);
        let px = sample(SEED, kind, -40.0, -24.0, SIZE, SIZE, 0.25);
        let n = px.len() as f32;
        let ground_px: usize = if kind == BedKind::HotSpringBed {
            count_ramp(&px, &pal.ground) + count_ramp(&px, &pal.accent) + count_ramp(&px, &pal.pebble[0])
        } else {
            count_ramp(&px, &pal.ground)
        };
        let stone_px = count_ramp(&px, &pal.stone)
            + count_ramp(&px, &pal.pebble[0])
            + count_ramp(&px, &pal.pebble[1])
            + count_ramp(&px, &pal.pebble[2]);
        let detail_set: HashSet<Rgb> = pal
            .accent
            .iter()
            .chain(pal.leaf.iter())
            .chain(pal.plant.iter())
            .chain(pal.plant_alt.iter())
            .chain(pal.wood.iter())
            .chain(pal.moss.iter())
            .copied()
            .collect();
        let mut blocks = [0usize; 16 * 16];
        let mut detail_px = 0usize;
        let mut near_white = 0usize;
        for (i, p) in px.iter().enumerate() {
            let rgb = [p[0], p[1], p[2]];
            if detail_set.contains(&rgb) && kind != BedKind::HotSpringBed {
                detail_px += 1;
                let (c, r) = (i % SIZE, i / SIZE);
                blocks[(r / 16) * 16 + c / 16] += 1;
            }
            if luma(*p) > 215.0 && rgb != pal.glint {
                near_white += 1;
            }
        }
        blocks.sort_unstable_by(|a, b| b.cmp(a));
        let top_share = blocks[..64].iter().sum::<usize>() as f32 / detail_px.max(1) as f32;
        let ground_tones = pal.ground.iter().filter(|&&c| count_colour(&px, c) > 0).count();
        let distinct: HashSet<Rgb> = px.iter().map(|p| [p[0], p[1], p[2]]).collect();
        println!(
            "{:<14} {:>6.1} {:>6.1} {:>6.1} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} | {:>5.1} {:>5.1} {:>5.2} {:>4} {:>5}",
            kind.slug(),
            100.0 * ground_px as f32 / n,
            100.0 * stone_px as f32 / n,
            100.0 * detail_px as f32 / n,
            count_ramp(&px, &pal.moss),
            count_ramp(&px, &pal.accent),
            count_ramp(&px, &pal.plant),
            count_ramp(&px, &pal.plant_alt),
            count_ramp(&px, &pal.leaf),
            count_ramp(&px, &pal.wood),
            count_colour(&px, pal.glint),
            100.0 * count_colour(&px, pal.outline) as f32 / n,
            100.0 * near_white as f32 / n,
            top_share,
            ground_tones,
            distinct.len()
        );
    }
}

#[test]
#[ignore = "diagnostic: release timing for 480x270 frames"]
fn bench_frames() {
    use std::time::Instant;
    let (w, h) = (480usize, 270usize);
    for kind in BedKind::ALL {
        let mut line = format!("{:<15}", kind.slug());
        for depth in [0.25f32, 0.12, 0.85] {
            // warm-up
            std::hint::black_box(paint_rect(SEED, kind, 0.0, 0.0, w, h, |_, _| depth));
            let iters = 12;
            let mut best = f64::INFINITY;
            for _ in 0..7 {
                let mut checksum = 0u64;
                let t = Instant::now();
                for _ in 0..iters {
                    let img = paint_rect(SEED, kind, 0.0, 0.0, w, h, |_, _| depth);
                    checksum = checksum.wrapping_add(img[0] as u64);
                }
                let ms = t.elapsed().as_secs_f64() * 1000.0 / iters as f64;
                std::hint::black_box(checksum);
                if ms < best {
                    best = ms;
                }
            }
            line.push_str(&format!("  d={depth:.2}: {best:6.2}ms"));
        }
        println!("{line}");
    }
}

#[test]
#[ignore = "diagnostic: writes PPM previews to /tmp/water_beds_previews"]
fn write_previews() {
    use std::io::Write;
    fn write_ppm(path: &std::path::Path, w: usize, h: usize, rgba: &[u8]) {
        let mut f = std::fs::File::create(path).unwrap();
        write!(f, "P6\n{w} {h}\n255\n").unwrap();
        let mut rgb = Vec::with_capacity(w * h * 3);
        for px in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[..3]);
        }
        f.write_all(&rgb).unwrap();
    }
    let dir = std::path::Path::new("/tmp/water_beds_previews");
    std::fs::create_dir_all(dir).unwrap();

    // Showroom tiles 320×256 at depth 0.25.
    let (tw, th) = (320usize, 256usize);
    for kind in BedKind::ALL {
        let img = paint_rect(SEED, kind, -48.0, -24.0, tw, th, |_, _| 0.25);
        write_ppm(&dir.join(format!("{}_showroom.ppm", kind.slug())), tw, th, &img);
    }

    // Contact sheet: 4 cols × 4 rows, 256×256 tiles (with a 2px gutter), depth 0.25.
    let (tile, gutter) = (256usize, 2usize);
    let cell = tile + gutter;
    let (sheet_w, sheet_h) = (cell * 4, cell * 4);
    let mut sheet = vec![0u8; sheet_w * sheet_h * 4];
    for (i, kind) in BedKind::ALL.iter().enumerate() {
        let t = paint_rect(SEED, *kind, -40.0, -24.0, tile, tile, |_, _| 0.25);
        let ox = (i % 4) * cell + 1;
        let oy = (i / 4) * cell + 1;
        for row in 0..tile {
            let dst = ((oy + row) * sheet_w + ox) * 4;
            let src = row * tile * 4;
            sheet[dst..dst + tile * 4].copy_from_slice(&t[src..src + tile * 4]);
        }
    }
    write_ppm(&dir.join("sheet_showroom.ppm"), sheet_w, sheet_h, &sheet);

    // Depth strips: five 192×192 tiles at depths [0.03, 0.12, 0.25, 0.5, 0.85].
    let depths = [0.03f32, 0.12, 0.25, 0.5, 0.85];
    let (dw, dh) = (192usize, 192usize);
    let sw = dw * depths.len();
    for kind in BedKind::ALL {
        let mut strip = vec![0u8; sw * dh * 4];
        for (di, &d) in depths.iter().enumerate() {
            let t = paint_rect(SEED, kind, -36.0, -28.0, dw, dh, |_, _| d);
            for row in 0..dh {
                let dst = (row * sw + di * dw) * 4;
                let src = row * dw * 4;
                strip[dst..dst + dw * 4].copy_from_slice(&t[src..src + dw * 4]);
            }
        }
        write_ppm(&dir.join(format!("{}_depths.ppm", kind.slug())), sw, dh, &strip);
    }

    // A full 480×270 frame sample (riverbed) at depth 0.25, and one at negative origin.
    for (name, ox, oy) in [("frame_riverbed_025", 0.0f32, 0.0f32), ("frame_riverbed_neg", -960.0, -540.0)] {
        let img = paint_rect(SEED, BedKind::Riverbed, ox, oy, 480, 270, |_, _| 0.25);
        write_ppm(&dir.join(format!("{name}.ppm")), 480, 270, &img);
    }
}


#[test]
#[ignore = "diagnostic: pixel() ns/px per kind"]
fn pixel_bench() {
    use std::time::Instant;
    let n = 128 * 128;
    let pts: Vec<(f32, f32)> = (0..n)
        .map(|i| ((i % 128) as f32 - 40.0, (i / 128) as f32 - 24.0))
        .collect();
    for kind in BedKind::ALL {
        for depth in [0.25f32, 0.85] {
            let mut best = f64::INFINITY;
            for _ in 0..9 {
                let t = Instant::now();
                let mut acc = 0u64;
                for &(x, y) in &pts {
                    let c = pixel(SEED, kind, x, y, depth);
                    acc = acc.wrapping_add(c[0] as u64 + c[1] as u64 + c[2] as u64);
                }
                std::hint::black_box(acc);
                let ns = t.elapsed().as_nanos() as f64 / n as f64;
                if ns < best {
                    best = ns;
                }
            }
            println!("{:<15} depth {:.2}: {:.1} ns/px", kind.slug(), depth, best);
        }
    }
}


// ---------------------------------------------------------------------------------------
// v2 art-direction mix tests (calm ground, stones, clustered details, restrained whites)
// ---------------------------------------------------------------------------------------

#[test]
fn showroom_mix_is_calm_clustered_and_not_overbright() {
    const SIZE: usize = 256;
    for kind in BedKind::ALL {
        let pal = palette(kind);
        let px = sample(SEED, kind, -40.0, -24.0, SIZE, SIZE, 0.25);
        let n = px.len();
        let ground_px = if kind == BedKind::HotSpringBed {
            count_ramp(&px, &pal.ground) + count_ramp(&px, &pal.accent) + count_ramp(&px, &pal.pebble[0])
        } else {
            count_ramp(&px, &pal.ground)
        };
        let stone_px = if kind == BedKind::HotSpringBed {
            // pebble[0] is the aqua pool floor, not stone
            count_ramp(&px, &pal.stone)
                + count_ramp(&px, &pal.pebble[1])
                + count_ramp(&px, &pal.pebble[2])
        } else {
            count_ramp(&px, &pal.stone)
                + count_ramp(&px, &pal.pebble[0])
                + count_ramp(&px, &pal.pebble[1])
                + count_ramp(&px, &pal.pebble[2])
        };
        let ground_share = ground_px as f32 / n as f32;
        let stone_share = stone_px as f32 / n as f32;

        // Calm ground dominates everywhere; rock-dominant families (tide pool, hot spring)
        // are allowed a smaller ground share.
        let min_ground = match kind {
            BedKind::TidePoolBed => 0.42,
            BedKind::HotSpringBed => 0.70,
            _ => 0.55,
        };
        assert!(
            ground_share >= min_ground,
            "{kind:?}: calm ground share {:.3} < {min_ground:.2}",
            ground_share
        );
        // Stones stay a supporting layer, never the whole tile.
        assert!(
            stone_share <= 0.45,
            "{kind:?}: stones share too high: {:.3}",
            stone_share
        );

        // Near-white (luma > 215, glint excluded) stays a hero-level highlight, not ground fill.
        let near_white = px
            .iter()
            .filter(|p| luma(**p) > 215.0 && [p[0], p[1], p[2]] != pal.glint)
            .count();
        let nw_share = near_white as f32 / n as f32;
        assert!(
            nw_share <= 0.06,
            "{kind:?}: near-white share {:.3} > 0.06",
            nw_share
        );

        // Signature detail colours (plants/leaf/accent/wood/moss) stay a modest share and
        // cluster into beds: the busiest quarter of 16×16px blocks holds at least half of
        // all detail pixels (Hot Spring's accent is terraced ground, so it is exempt).
        if kind != BedKind::HotSpringBed {
            let detail_set: HashSet<Rgb> = pal
                .accent
                .iter()
                .chain(pal.leaf.iter())
                .chain(pal.plant.iter())
                .chain(pal.plant_alt.iter())
                .chain(pal.wood.iter())
                .chain(pal.moss.iter())
                .copied()
                .collect();
            let mut blocks = [0usize; 16 * 16];
            let mut detail_px = 0usize;
            for (i, p) in px.iter().enumerate() {
                if detail_set.contains(&[p[0], p[1], p[2]]) {
                    detail_px += 1;
                    let (c, r) = (i % SIZE, i / SIZE);
                    blocks[(r / 16) * 16 + c / 16] += 1;
                }
            }
            let detail_share = detail_px as f32 / n as f32;
            assert!(
                (0.015..=0.22).contains(&detail_share),
                "{kind:?}: detail share {detail_share:.3} outside 0.015..=0.22"
            );
            blocks.sort_unstable_by(|a, b| b.cmp(a));
            let top_share = blocks[..64].iter().sum::<usize>() as f32 / detail_px.max(1) as f32;
            assert!(
                top_share >= 0.50,
                "{kind:?}: details are not clustered (top-quarter block share {top_share:.2})"
            );
        }
    }
}

#[test]
fn wet_margin_is_quieter_than_the_showroom_zone() {
    // The bare wet waterline (depth < 0.12) carries visibly fewer detail pixels than the
    // showroom depth 0.25 band, and past the shallow zone pebbles/logs drop out.
    let count_details = |px: &[[u8; 4]], pal: &BedPalette| {
        let detail_set: HashSet<Rgb> = pal
            .accent
            .iter()
            .chain(pal.leaf.iter())
            .chain(pal.plant.iter())
            .chain(pal.plant_alt.iter())
            .chain(pal.wood.iter())
            .chain(pal.moss.iter())
            .copied()
            .collect();
        px.iter()
            .filter(|p| detail_set.contains(&[p[0], p[1], p[2]]))
            .count()
    };
    for kind in [
        BedKind::Riverbed,
        BedKind::PondFloor,
        BedKind::SwampBed,
        BedKind::OceanSeabed,
        BedKind::CenoteFloor,
        BedKind::OasisBed,
        BedKind::FrozenLakeBed,
    ] {
        let pal = palette(kind);
        let shore = sample(SEED, kind, 211.0, 97.0, 160, 160, 0.05);
        let show = sample(SEED, kind, 211.0, 97.0, 160, 160, 0.25);
        let q = count_details(&shore, pal) as f32;
        let s = count_details(&show, pal) as f32;
        assert!(s > 0.0, "{kind:?}: no details at showroom depth");
        assert!(
            q <= s * 0.8,
            "{kind:?}: wet margin not quieter (shore {q} vs showroom {s} detail px)"
        );
    }
    // Stones are absent on the bare waterline; past depth 0.45 pebbles/gravel are gone but
    // focal stones still silhouette in deep tones.
    let pal = palette(BedKind::Riverbed);
    let shore = sample(SEED, BedKind::Riverbed, -12.0, 30.0, 160, 160, 0.03);
    let stone_px = count_ramp(&shore, &pal.stone)
        + count_ramp(&shore, &pal.pebble[0])
        + count_ramp(&shore, &pal.pebble[1])
        + count_ramp(&shore, &pal.pebble[2]);
    assert_eq!(stone_px, 0, "bare waterline should carry no stones");
    let deep = sample(SEED, BedKind::Riverbed, -12.0, 30.0, 160, 160, 0.55);
    let deep_stones = count_ramp(&deep, &pal.stone)
        + count_ramp(&deep, &pal.pebble[0])
        + count_ramp(&deep, &pal.pebble[1])
        + count_ramp(&deep, &pal.pebble[2]);
    assert!(
        count_ramp(&deep, &pal.stone) > 20,
        "focal stones should still silhouette at depth 0.55 (got {deep_stones} stone-family px)"
    );
}
