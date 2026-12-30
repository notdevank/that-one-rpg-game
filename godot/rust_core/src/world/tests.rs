//! Headless (no Godot) tests for the world core's pure logic: tile baking, point queries,
//! water depth, movement and seed generation. Run with
//! `cargo test --manifest-path godot/rust_core/Cargo.toml world::tests`.

use super::*;
use std::sync::OnceLock;
use terrain_smooth::{
    MAX_Z, Px, advance_explorer, in_transition, ramp_mask_from_trail, slope_mag_of, tier_of_z,
};

fn shared_world() -> &'static WorldState {
    static W: OnceLock<WorldState> = OnceLock::new();
    W.get_or_init(|| WorldState::for_seed(DEFAULT_SEED))
}

fn tile_of_x(x: f32) -> i32 {
    (x / TILE_SIZE as f32).floor() as i32
}

fn tile_of_y(y: f32) -> i32 {
    (y / TILE_SIZE as f32).floor() as i32
}

#[test]
fn bake_tile_pixels_props_and_relief_are_sane() {
    let w = shared_world();
    let p = w.spawn;
    let (ctx, cty) = (tile_of_x(p.x), tile_of_y(p.y));
    // 3×3 tiles around the spawn tile, including negative tile coordinates.
    let mut prop_total = 0usize;
    for dy in -1..=1i32 {
        for dx in -1..=1i32 {
            let tx = ctx + dx;
            let ty = cty + dy;
            let (baked, relief) = w.bake_tile(tx, ty);
            assert_eq!(baked.tx, tx);
            assert_eq!(baked.ty, ty);
            assert_eq!(baked.pixels.len(), 256 * 256 * 4, "RGBA8 tile must be 262144 bytes");
            assert_eq!(relief.len(), 256 * 256 * 4, "relief map must be 262144 bytes");
            assert!(
                baked.pixels.chunks_exact(4).all(|px| px[3] == 255),
                "baked tile pixels must be fully opaque RGBA8"
            );
            let x0 = (tx * TILE_SIZE) as f32;
            let y0 = (ty * TILE_SIZE) as f32;
            for prop in &baked.props {
                assert!((prop.kind as usize) < PROP_KIND_COUNT, "kind {}", prop.kind as usize);
                assert!(
                    prop.variant < prop.kind.variant_count(),
                    "variant {} >= {} for {:?}",
                    prop.variant,
                    prop.kind.variant_count(),
                    prop.kind
                );
                assert!(
                    prop.biome.index() < BIOME_COUNT,
                    "biome index {} out of range",
                    prop.biome.index()
                );
                assert!(
                    prop.x >= x0 && prop.x < x0 + TILE_SIZE as f32,
                    "prop x {} not in tile column [{x0}, {})",
                    prop.x,
                    x0 + TILE_SIZE as f32
                );
                let row = prop.screen_y.round();
                assert!(
                    row >= y0 && row < y0 + TILE_SIZE as f32,
                    "prop screen_y {} (row {row}) not in tile rows [{y0}, {})",
                    prop.screen_y,
                    y0 + TILE_SIZE as f32
                );
                let z = w.height_at(prop.x, prop.y);
                assert!(
                    (prop.screen_y - (prop.y - z)).abs() < 0.05,
                    "prop screen_y {} != y - z = {}",
                    prop.screen_y,
                    prop.y - z
                );
                assert!(prop.x.is_finite() && prop.y.is_finite() && prop.screen_y.is_finite());
            }
            prop_total += baked.props.len();
        }
    }
    assert!(prop_total > 0, "3x3 tiles around the spawn must contain some props");
}

#[test]
fn bake_tile_is_deterministic_across_instances_and_calls() {
    let w = shared_world();
    let (tx, ty) = (1, -2);
    let a = w.bake_tile(tx, ty);
    let a2 = w.bake_tile(tx, ty);
    assert_eq!(a.0.pixels, a2.0.pixels);
    assert_eq!(a.0.props, a2.0.props);
    assert_eq!(a.1, a2.1);
    // A second, independent terrain instance must bake byte-identical output.
    let w2 = WorldState::for_seed(DEFAULT_SEED);
    let b = w2.bake_tile(tx, ty);
    assert_eq!(a.0.pixels, b.0.pixels, "tile pixels must be deterministic across instances");
    assert_eq!(a.0.props, b.0.props, "tile props must be deterministic across instances");
    assert_eq!(a.1, b.1, "tile relief must be deterministic across instances");
}

#[test]
fn spawn_is_walkable_dry_gentle_ground() {
    let w = shared_world();
    let p = w.spawn;
    let s = w.terrain.sample_at(p.x, p.y);
    // Same gates as `SmoothTerrain::gentle_ground_at(_, 0.5)` + dry land.
    assert!(ramp_mask_from_trail(s.trail) <= 0.3, "spawn inside a ramp core");
    assert!(slope_mag_of(&s) <= 0.5 + 1e-4, "spawn slope {} too steep", slope_mag_of(&s));
    assert!(!in_transition(&s, 0.03, 0.97), "spawn in a tier transition");
    assert!(!w.is_cliff_at(p.x, p.y), "spawn on a cliff wall");
    assert_eq!(w.water_depth_at(p.x, p.y), 0.0, "spawn must be dry");
    let z = w.height_at(p.x, p.y);
    assert!(z.is_finite() && (0.0..=MAX_Z).contains(&z), "spawn z {z} out of range");
    for d in [(2.0f32, 0.0), (-2.0, 0.0), (0.0, 2.0), (0.0, -2.0)] {
        let out = advance_explorer(&w.terrain, p, d);
        assert!(out.drop.is_none(), "spawn must not immediately drop in direction {d:?}");
    }
    // Spawn is near the origin (search window ≤ 1760 px).
    assert!(p.x.abs() <= 1800.0 && p.y.abs() <= 1800.0);
}

#[test]
fn point_queries_are_consistent() {
    let w = shared_world();
    let p = w.spawn;
    for i in 0..25 {
        for j in 0..25 {
            let x = p.x + (i as f32 - 12.0) * 13.7 + 0.31;
            let y = p.y + (j as f32 - 12.0) * 13.7 + 0.57;
            let s = w.sample(x, y);
            let z = w.height_at(x, y);
            assert!(z.is_finite() && (0.0..=MAX_Z).contains(&z), "z {z} at ({x},{y})");
            assert_eq!(s.z, z);
            assert_eq!(s.screen_y, y - z, "screen_y must be y - height");
            assert_eq!(w.screen_y_at(x, y), y - z);
            assert!(s.biome.index() < BIOME_COUNT);
            assert_eq!(s.biome, w.biome_at(x, y));
            assert_eq!(s.cliff, w.is_cliff_at(x, y));
            assert_eq!(s.cliff, <SmoothTerrain as HeightField>::is_cliff_at(&w.terrain, x, y));
            assert_eq!(s.tier, tier_of_z(z));
            assert_eq!(s.tier, w.tier_at(x, y));
            assert!(s.tier <= 8);
            assert!(s.water_depth == 0.0 || (0.01..=1.0).contains(&s.water_depth));
            assert_eq!(s.water_depth, w.water_depth_at(x, y));
        }
    }
}

#[test]
fn water_depth_is_zero_dry_and_normalized_in_water() {
    let w = shared_world();
    let p = w.spawn;
    assert_eq!(w.water_depth_at(p.x, p.y), 0.0, "spawn dry");
    let mut dry = 0usize;
    let mut river: Option<(f32, f32, f32)> = None;
    let mut coast: Option<(f32, f32, f32)> = None;
    'scan: for iy in -90..=90i32 {
        for ix in -90..=90i32 {
            let x = ix as f32 * 23.0 + 0.37;
            let y = iy as f32 * 23.0 + 0.61;
            let d = w.water_depth_at(x, y);
            if d == 0.0 {
                dry += 1;
                continue;
            }
            assert!((0.01..=1.0).contains(&d), "water depth {d} at ({x},{y}) out of range");
            let s = w.terrain.sample_at(x, y);
            // Well away from the coast (coast < -0.16) so the adaptive coast cover
            // cannot route this sample through the coast branch.
            if river.is_none() && s.river < 0.94 && s.coast < -0.2 {
                river = Some((x, y, d));
            }
            if coast.is_none() && s.coast > 0.06 {
                coast = Some((x, y, d));
            }
            if river.is_some() && coast.is_some() {
                break 'scan;
            }
        }
    }
    assert!(dry > 100, "expected plenty of dry land in the scan, got {dry}");
    assert!(river.is_some(), "expected a river sample within the scan window");
    assert!(coast.is_some(), "expected an ocean/lake sample within the scan window");
    // A river centreline sample must be deeper than its shallow rim.
    if let (Some((rx, ry, rd)), _) = (river, coast) {
        let s = w.terrain.sample_at(rx, ry);
        let centre_depth = ((1.0 - s.river / 0.94).clamp(0.0, 1.0)).clamp(0.01, 1.0);
        assert!(
            rd + 1e-4 >= centre_depth && rd <= centre_depth + 0.06 + 1e-4,
            "inland river depth {rd} should equal the river formula around {centre_depth}"
        );
    }
}

/// Find a step that walks off a cliff and drops, scanning gentle points near the origin.
fn find_cliff_drop(w: &WorldState) -> Option<(Px, (f32, f32))> {
    for iy in -50..=50 {
        for ix in -50..=50 {
            let x = ix as f32 * 29.0 + 0.5;
            let y = iy as f32 * 29.0 + 0.5;
            let z0 = w.height_at(x, y);
            for d in [(0.0f32, 2.0f32), (2.0, 0.0), (-2.0, 0.0), (0.0, -2.0)] {
                let z1 = w.height_at(x + d.0, y + d.1);
                if z0 - z1 < 6.0 {
                    continue;
                }
                let from = Px::new(x, y);
                let out = advance_explorer(&w.terrain, from, d);
                if out.drop.is_some() {
                    return Some((from, d));
                }
            }
        }
    }
    None
}

/// Find a step whose whole move is blocked by a cliff wall while the ground rises.
fn find_blocked_climb(w: &WorldState) -> Option<(Px, (f32, f32))> {
    for iy in -50..=50 {
        for ix in -50..=50 {
            let x = ix as f32 * 29.0 + 0.5;
            let y = iy as f32 * 29.0 + 0.5;
            let from = Px::new(x, y);
            let z0 = w.height_at(x, y);
            for d in [(0.0f32, -2.0f32), (0.0, 2.0), (2.0, 0.0), (-2.0, 0.0)] {
                let z1 = w.height_at(x + d.0, y + d.1);
                if z1 - z0 < 6.0 {
                    continue;
                }
                let out = advance_explorer(&w.terrain, from, d);
                if out.drop.is_none()
                    && out.pos.x == from.x
                    && out.pos.y == from.y
                    && w.is_cliff_at(x + d.0, y + d.1)
                {
                    return Some((from, d));
                }
            }
        }
    }
    None
}

/// Find a steep-but-walkable ramp step near the origin (trail cut across a tier cliff).
fn find_ramp_climb(w: &WorldState) -> Option<(Px, (f32, f32), f32)> {
    for iy in -60..=60 {
        for ix in -60..=60 {
            let x = ix as f32 * 17.0 + 0.31;
            let y = iy as f32 * 17.0 + 0.47;
            if w.terrain.ramp_mask_at(x, y) < 0.9 {
                continue;
            }
            let from = Px::new(x, y);
            let z0 = w.height_at(x, y);
            let mut best: Option<((f32, f32), f32)> = None;
            for d in [(0.0f32, -2.0f32), (0.0, 2.0), (2.0, 0.0), (-2.0, 0.0)] {
                let gain = w.height_at(x + d.0, y + d.1) - z0;
                if gain > 1.6 && best.is_none_or(|b| gain > b.1) {
                    best = Some((d, gain));
                }
            }
            let Some((d, gain)) = best else { continue };
            let len = (d.0 * d.0 + d.1 * d.1).sqrt();
            let out = advance_explorer(&w.terrain, from, d);
            let moved = ((out.pos.x - from.x).powi(2) + (out.pos.y - from.y).powi(2)).sqrt();
            if out.drop.is_none() && moved >= len * 0.9 {
                return Some((from, d, gain));
            }
        }
    }
    None
}

#[test]
fn movement_across_ramp_and_cliff_matches_the_crate_walker() {
    let w = shared_world();

    // --- walking off a cliff: a drop matching `advance_explorer` -------
    let (from, d) = find_cliff_drop(w).expect("seed 7 should have a cliff drop near the origin");
    let direct = advance_explorer(&w.terrain, from, d);
    let drop = direct.drop.expect("direct step drops");
    let r = w.move_explorer(from, d, &[], true, None, true);
    assert_eq!(r.pos, direct.pos, "drop landing must match advance_explorer");
    assert_eq!(r.drop, Some(drop));
    assert_eq!(r.pos, drop.landing);
    assert!(!r.blocked, "a drop is not a blocked move");
    assert_eq!(r.blocked_axes, 0);
    assert!(w.height_at(drop.landing.x, drop.landing.y) + 1.0 < w.height_at(from.x, from.y));
    // steer=false returns the exact crate outcome too
    let r_nosteer = w.move_explorer(from, d, &[], true, None, false);
    assert_eq!(r_nosteer.pos, direct.pos);
    assert_eq!(r_nosteer.drop, Some(drop));
    // allow_fall=false: the same ledge step never drops
    let nofall = w.move_explorer(from, d, &[], false, None, true);
    assert!(nofall.drop.is_none(), "allow_fall=false must not drop");
    assert_ne!(nofall.pos, drop.landing);
    assert!(
        w.height_at(nofall.pos.x, nofall.pos.y) > w.height_at(drop.landing.x, drop.landing.y) + 1.0,
        "without allow_fall the explorer stays on the ledge, not at the cliff base"
    );

    // --- climbing into a cliff wall: blocked, matching `advance_explorer` ---
    let (from, d) = find_blocked_climb(w).expect("seed 7 should have a blocked cliff climb near the origin");
    let direct = advance_explorer(&w.terrain, from, d);
    assert_eq!(direct.pos, from);
    assert!(direct.drop.is_none());
    let r = w.move_explorer(from, d, &[], true, None, false);
    assert_eq!(r.pos, from);
    assert!(r.drop.is_none());
    assert!(r.blocked);
    assert_eq!(r.blocked_axes, if d.0 != 0.0 { 1 } else { 2 });
    assert!(!r.steered);
    // with steering on, the fan may slide sideways but can never climb the cliff or drop here
    let rs = w.move_explorer(from, d, &[], true, None, true);
    assert!(rs.drop.is_none());
    assert!(
        w.height_at(rs.pos.x, rs.pos.y) <= w.height_at(from.x, from.y) + 4.5 + 1e-3,
        "steered move climbed the cliff: z {} from {}",
        w.height_at(rs.pos.x, rs.pos.y),
        w.height_at(from.x, from.y)
    );

    // --- steep walkable ramp: climbs without drop/block, matches the crate ---
    let (from, d, gain) = find_ramp_climb(w).expect("seed 7 should have a steep trail ramp near the origin");
    let direct = advance_explorer(&w.terrain, from, d);
    let r = w.move_explorer(from, d, &[], true, None, true);
    assert_eq!(r.pos, direct.pos, "ramp walk must match advance_explorer");
    assert!(r.drop.is_none());
    assert!(!r.blocked, "full ramp step should not be blocked");
    let r_nosteer = w.move_explorer(from, d, &[], true, None, false);
    assert_eq!(r_nosteer.pos, direct.pos);
    assert!(gain > 1.6, "ramp step must be steep (gain {gain})");
}

#[test]
fn movement_on_clean_steps_matches_advance_explorer() {
    let w = shared_world();
    let p = w.spawn;
    let mut checked = 0usize;
    let deltas = [
        (1.4f32, 0.0f32),
        (-1.4, 0.0),
        (0.0, 1.4),
        (0.0, -1.4),
        (1.2, 1.2),
        (-1.1, 0.9),
        (0.8, -1.3),
    ];
    for i in -12..=12i32 {
        for j in -12..=12i32 {
            let from = Px::new(p.x + i as f32 * 11.0 + 0.13, p.y + j as f32 * 11.0 + 0.29);
            for d in deltas {
                let direct = advance_explorer(&w.terrain, from, d);
                let len = (d.0 * d.0 + d.1 * d.1).sqrt();
                let moved = ((direct.pos.x - from.x).powi(2) + (direct.pos.y - from.y).powi(2)).sqrt();
                let clean = direct.drop.is_some() || moved >= len * movement::STEER_DIRECT_ACCEPT - 1e-4;
                if !clean {
                    continue;
                }
                let r0 = w.move_explorer(from, d, &[], true, None, false);
                assert_eq!(r0.pos, direct.pos);
                assert_eq!(r0.drop, direct.drop);
                let r1 = w.move_explorer(from, d, &[], true, None, true);
                assert_eq!(r1.pos, direct.pos, "clean step ({from:?} + {d:?}) must match");
                assert_eq!(r1.drop, direct.drop);
                assert!(!r1.steered);
                if direct.drop.is_some() {
                    assert!(!r1.blocked);
                } else {
                    assert!(!r1.blocked, "clean full walk must not be blocked");
                    assert_eq!(r1.blocked_axes, 0);
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 200, "too few clean steps checked: {checked}");
}

#[test]
fn colliders_block_entry_and_allow_escape_from_inside() {
    let w = shared_world();
    let p = w.spawn;
    // Collider 12 px to the right of the open spawn point: expanded by the 4.5×2.6 feet
    // half extents it spans x ∈ [p.x + 3.5, p.x + 20.5], y ∈ [p.y − 6.6, p.y + 6.6].
    let c = Collider {
        x: p.x + 12.0,
        y: p.y,
        rx: 4.0,
        ry: 4.0,
    };
    let colliders = [c];
    assert!(movement::solid_blocked(&[c], p, Px::new(p.x + 4.0, p.y)));
    assert!(!movement::solid_blocked(&[c], p, Px::new(p.x - 2.0, p.y)));

    // Moving straight into the collider: refused without steering, slid around with it.
    let r = w.move_explorer(p, (4.0, 0.0), &colliders, true, None, false);
    assert_eq!(r.pos, p, "collider entry refused in non-steer mode");
    assert!(r.blocked);
    assert!(r.collider_blocked);
    assert_eq!(r.blocked_axes, 1);
    let rs = w.move_explorer(p, (4.0, 0.0), &colliders, true, None, true);
    assert!(!movement::solid_blocked(&colliders, p, rs.pos), "never ends inside a collider");
    assert!(rs.collider_blocked, "collider blocked at least one candidate");
    assert!(rs.pos.x >= p.x - 1e-3);

    // Moving away from/out of the footprint is always allowed.
    let inside = Px::new(c.x - 2.0, c.y);
    let out = w.move_explorer(inside, (10.0, 0.0), &colliders, true, None, true);
    assert!(!out.blocked, "moving out of a footprint must be allowed");
    assert!(!out.collider_blocked);
    assert!((out.pos.x - (inside.x + 10.0)).abs() < 0.05);
    assert_eq!(out.drop, None);

    // Without the collider the same step walks freely.
    let free = w.move_explorer(p, (4.0, 0.0), &[], true, None, true);
    assert!(!free.blocked);
    assert!((free.pos.x - (p.x + 4.0)).abs() < 0.05);
}

#[test]
fn enum_names_and_helpers() {
    assert_eq!(biome_name(0), "Emerald Meadow");
    assert_eq!(biome_name(1), "Autumn Woodland");
    assert_eq!(biome_name(2), "Boreal Taiga");
    assert_eq!(biome_name(3), "Snowy Alpine");
    assert_eq!(biome_name(4), "Gloamfen Marsh");
    assert_eq!(biome_name(5), "Sunlit Savanna");
    assert_eq!(biome_name(6), "Sunbaked Desert");
    assert_eq!(biome_name(7), "Rainforest");
    assert_eq!(biome_name(8), "Highland Rock");
    assert_eq!(biome_name(9), "Unknown");
    assert_eq!(biome_name(-1), "Unknown");
    assert_eq!(prop_kind_name_str(0), "Oak");
    assert_eq!(prop_kind_name_str(1), "Autumn Oak");
    assert_eq!(prop_kind_name_str(3), "Snow Pine");
    assert_eq!(prop_kind_name_str(8), "Rock");
    assert_eq!(prop_kind_name_str(13), "Glowcap");
    assert_eq!(prop_kind_name_str(14), "Unknown");
    assert_eq!(prop_variant_count(0), 12);
    assert_eq!(prop_variant_count(7), 8); // Cactus
    assert_eq!(prop_variant_count(8), 20); // Rock
    assert_eq!(prop_variant_count(99), 0);
    assert_eq!(BIOME_COUNT, 9);
    assert_eq!(PROP_KIND_COUNT, 14);
    assert_eq!(TILE_SIZE, 256);
}

#[test]
fn other_seed_rebuilds_a_different_world() {
    let a = shared_world();
    let b = WorldState::for_seed(42);
    assert_eq!(a.seed, 7);
    assert_eq!(b.seed, 42);
    assert_ne!(a.spawn, b.spawn, "spawn should be seed-specific");
    let differs = (0..48).any(|i| {
        let x = i as f32 * 17.0 - 400.0;
        a.height_at(x, 40.0) != b.height_at(x, 40.0)
    });
    assert!(differs, "heights must differ between seeds 7 and 42");
}

#[test]
fn timing_report() {
    let t0 = std::time::Instant::now();
    let w = WorldState::for_seed(DEFAULT_SEED);
    let build_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let p = w.spawn;
    let tx = tile_of_x(p.x);
    let ty = tile_of_y(p.y);
    let t = std::time::Instant::now();
    let sp = w.terrain.find_spawn();
    let spawn_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(sp, p, "find_spawn is deterministic");
    // Warm bakes (first call builds block caches / trail indices).
    let t = std::time::Instant::now();
    let _ = w.bake_tile(tx, ty);
    let first_bake_ms = t.elapsed().as_secs_f64() * 1000.0;
    let mut total = 0.0;
    let mut n = 0usize;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let t = std::time::Instant::now();
            let (b, _) = w.bake_tile(tx + dx, ty + dy);
            assert_eq!(b.pixels.len(), 256 * 256 * 4);
            total += t.elapsed().as_secs_f64() * 1000.0;
            n += 1;
        }
    }
    println!(
        "TIMING world: WorldState::for_seed(7) {build_ms:.1} ms | find_spawn {spawn_ms:.1} ms | \
         first bake_tile({tx},{ty}) {first_bake_ms:.2} ms | {n} tile bakes {total:.1} ms = {:.2} ms/tile",
        total / n as f64
    );
}

#[test]
fn water_flow_matches_river_and_still_water_rules() {
    let w = shared_world();
    let p = w.spawn;
    assert!(w.water_sample_at(p.x, p.y).is_none(), "spawn is dry (no water sample)");
    let mut river: Option<(f32, f32, crate::world::water::WaterSample)> = None;
    'scan: for iy in -90..=90i32 {
        for ix in -90..=90i32 {
            let x = ix as f32 * 23.0 + 0.37;
            let y = iy as f32 * 23.0 + 0.61;
            let Some(ws) = w.water_sample_at(x, y) else { continue };
            let s = w.terrain.sample_at(x, y);
            if s.river < 0.94 && s.coast < -0.2 {
                river = Some((x, y, ws));
                break 'scan;
            }
        }
    }
    let (x, y, ws) = river.expect("expected an inland river sample in the scan window");
    let s = w.terrain.sample_at(x, y);
    // Inland river (coast < -0.16): estuary = 0, so depth is the pure river formula and
    // speed is the river-branch formula.
    let t = 1.0f32; // river < 0.94 < river_edge => clamped to 1
    let river_depth = ((1.0 - s.river / 0.94).clamp(0.0, 1.0) + t * 0.06).clamp(0.01, 1.0);
    assert!((ws.depth - river_depth).abs() < 1e-5, "river depth {} vs formula {river_depth}", ws.depth);
    let expected_speed = (0.30 + 0.70 * river_depth).clamp(0.25, 1.0);
    assert!((ws.speed - expected_speed).abs() < 1e-5, "river speed {} vs {expected_speed}", ws.speed);
    let flen = (s.flow_x * s.flow_x + s.flow_y * s.flow_y).sqrt();
    assert!(flen > 0.01, "river sample has a flow vector");
    let (ex, ey) = (s.flow_x / flen, s.flow_y / flen);
    assert!((ws.fx - ex).abs() < 1e-4 && (ws.fy - ey).abs() < 1e-4, "flow direction matches Sample flow");
    let nlen = (ws.fx * ws.fx + ws.fy * ws.fy).sqrt();
    assert!((nlen - 1.0).abs() < 1e-3, "unit flow direction, len {nlen}");
    assert!(ws.speed >= 0.25 && ws.speed <= 1.0);
    // The depth-only query is the same number.
    assert_eq!(w.water_depth_at(x, y), ws.depth);
}

#[test]
fn gradient_matches_central_differences() {
    let w = shared_world();
    let p = w.spawn;
    let e = 0.25f32;
    for i in -5..=5 {
        for j in -5..=5 {
            let x = p.x + i as f32 * 9.3 + 0.17;
            let y = p.y + j as f32 * 9.3 + 0.41;
            let (gx, gy) = w.gradient_at(x, y);
            let ex = (w.height_at(x + e, y) - w.height_at(x - e, y)) / (2.0 * e);
            let ey = (w.height_at(x, y + e) - w.height_at(x, y - e)) / (2.0 * e);
            assert!((gx - ex).abs() < 1e-4, "gx {gx} vs {ex}");
            assert!((gy - ey).abs() < 1e-4, "gy {gy} vs {ey}");
            assert!(gx.is_finite() && gy.is_finite());
        }
    }
    // Non-finite coordinates yield (0, 0), never NaN.
    assert_eq!(w.gradient_at(f32::NAN, 0.0), (0.0, 0.0));
    assert_eq!(w.gradient_at(0.0, f32::INFINITY), (0.0, 0.0));
}

/// Manual profiling probe (not part of the default test run):
/// `cargo test --release world::tests::probe_costs -- --ignored --nocapture`.
#[test]
#[ignore]
fn probe_costs() {
    let w = shared_world();
    for &(tx, ty) in &[(0i32, 0i32), (1, 0), (-3, -4), (5, 3), (-10, 2), (20, -7)] {
        let t = std::time::Instant::now();
        let g = w.terrain.tile_grids(tx, ty);
        let grid_ms = t.elapsed().as_secs_f64() * 1000.0;
        drop(g);
        let t = std::time::Instant::now();
        let (baked, _) = w.terrain.bake_tile_relief(tx, ty);
        let bake_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let (baked2, _) = w.terrain.bake_tile_relief(tx, ty);
        let rebake_ms = t.elapsed().as_secs_f64() * 1000.0;
        println!(
            "tile ({tx},{ty}): tile_grids {grid_ms:.1} ms | bake {bake_ms:.1} ms | rebake {rebake_ms:.1} ms | props {} / {}",
            baked.props.len(),
            baked2.props.len()
        );
    }
    let t = std::time::Instant::now();
    let mut acc = 0.0f32;
    for i in 0..1000 {
        acc += w.terrain.height_at(i as f32 * 0.5, 40.0);
    }
    println!("1000 height_at: {:.2} ms (acc {acc:.1})", t.elapsed().as_secs_f64() * 1000.0);
    let t = std::time::Instant::now();
    for i in 0..1000 {
        acc += w.terrain.biome_at(i as f32 * 0.5, 40.0).index() as f32;
    }
    println!("1000 biome_at: {:.2} ms (acc {acc:.1})", t.elapsed().as_secs_f64() * 1000.0);
    let t = std::time::Instant::now();
    for i in 0..1000 {
        acc += w.water_depth_at(i as f32 * 0.5, 40.0);
    }
    println!("1000 water_depth_at: {:.2} ms (acc {acc:.1})", t.elapsed().as_secs_f64() * 1000.0);
    let t = std::time::Instant::now();
    for i in 0..1000 {
        acc += if w.is_cliff_at(i as f32 * 0.5, 40.0) { 1.0 } else { 0.0 };
    }
    println!("1000 is_cliff_at: {:.2} ms (acc {acc:.1})", t.elapsed().as_secs_f64() * 1000.0);
}
