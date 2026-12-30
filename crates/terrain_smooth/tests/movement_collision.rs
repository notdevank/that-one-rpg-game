//! Collision / traversal regression checks that do not depend on terrain art contracts:
//! drop landings must never strand the 9×5 feet box, and a narrow pit with no clear
//! landing must be refused like a wall instead of swallowing the explorer.

use terrain_smooth::{
    CliffField, FEET_HALF_H, FEET_HALF_W, HeightField, Px, SLOPE_MAX, SmoothTerrain, StepOutcome,
    WALK_SLOPE_MAX, advance_explorer, is_cliff_sample, try_step,
};

/// A circular pit in a flat high plateau: z=0 inside `radius`, rising over `steep` px to
/// `plateau` outside. Narrower than the 9×5 feet box, so there is no valid landing inside.
struct PitField {
    cx: f32,
    cy: f32,
    plateau: f32,
    radius: f32,
    steep: f32,
}

impl HeightField for PitField {
    fn height_at(&self, x: f32, y: f32) -> f32 {
        let r = ((x - self.cx).powi(2) + (y - self.cy).powi(2)).sqrt();
        let t = ((r - self.radius) / self.steep).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        self.plateau * s
    }
}

/// The 12 sample offsets covering the 9×5 feet box (same intent as the engine's drop
/// clearance: corners, edge midpoints and quarter-diagonal points).
fn feet_samples(p: Px) -> impl Iterator<Item = Px> {
    let w = FEET_HALF_W;
    let h = FEET_HALF_H;
    [
        (-w, -h),
        (w, -h),
        (-w, h),
        (w, h),
        (-w, 0.0),
        (w, 0.0),
        (0.0, -h),
        (0.0, h),
        (-w * 0.5, -h * 0.5),
        (w * 0.5, -h * 0.5),
        (-w * 0.5, h * 0.5),
        (w * 0.5, h * 0.5),
    ]
    .into_iter()
    .map(move |(dx, dy)| Px::new(p.x + dx, p.y + dy))
}

/// Count the legal 8-way moves of one walking frame (~1.13 px) from `p`.
fn free_walk_dirs(t: &SmoothTerrain, p: Px) -> usize {
    let step = 68.0 / 60.0;
    (0..8)
        .filter(|i| {
            let a = *i as f32 * std::f32::consts::TAU / 8.0;
            let out = advance_explorer(t, p, (a.cos() * step, a.sin() * step));
            (out.pos.x - p.x).hypot(out.pos.y - p.y) > 0.05 || out.drop.is_some()
        })
        .count()
}

#[test]
fn drop_landings_on_generated_terrain_are_clear_and_never_trapped() {
    // Regression: cliff drops used to land on steep faces or in narrow feet-box pockets
    // where every subsequent move was blocked. Drop landings now clear the 9×5 feet box
    // and are guaranteed at least one legal walking exit.
    let mut total_drops = 0usize;
    for seed in [7u64, 2025] {
        let t = SmoothTerrain::new(seed);
        let spawn = t.find_spawn();
        for gy in (-180..=180).step_by(8) {
            for gx in (-180..=180).step_by(8) {
                let x = spawn.x + gx as f32;
                let y = spawn.y + gy as f32;
                if t.slope_at(x, y) > 1.2 {
                    continue;
                }
                let p = Px::new(x, y);
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::TAU / 8.0;
                    let out = advance_explorer(&t, p, (a.cos() * 5.0, a.sin() * 5.0));
                    let Some(drop) = out.drop else { continue };
                    total_drops += 1;
                    let lp = drop.landing;
                    assert!(
                        !t.is_cliff_at(lp.x, lp.y),
                        "seed {seed}: landing {lp:?} sits on a wall (slope {:.2})",
                        t.slope_at(lp.x, lp.y)
                    );
                    for q in feet_samples(lp) {
                        let slope = t.slope_at(q.x, q.y);
                        assert!(
                            !t.is_cliff_at(q.x, q.y) && slope <= WALK_SLOPE_MAX,
                            "seed {seed}: landing {lp:?} feet box hits a wall at {q:?} (slope {slope:.2})"
                        );
                    }
                    let free = free_walk_dirs(&t, lp);
                    assert!(
                        free > 0,
                        "seed {seed}: drop landing {lp:?} is boxed in (no legal walk direction)"
                    );
                }
            }
        }
    }
    // All scans above must have exercised real drops on at least one seed; otherwise the
    // test would silently stop covering the trap regression.
    assert!(total_drops > 0, "drop scan found no cliffs near the sampled spawn areas");
}

#[test]
fn narrow_pit_without_a_clear_landing_is_refused_like_a_wall() {
    let pit = PitField {
        cx: 0.0,
        cy: 0.0,
        plateau: 30.0,
        radius: 1.5,
        steep: 2.5,
    };
    // The shaft is ~5 px wide at the top, far narrower than the 9×5 feet box: every point
    // in it is cliff-steep and no clear landing exists within reach.
    let q = Px::new(0.0, -2.0);
    assert!(pit.slope_at(q.x, q.y) > SLOPE_MAX, "test pit must have steep walls");
    assert!(
        matches!(try_step(&pit, Px::new(0.0, -6.0), q), StepOutcome::Blocked),
        "a drop into an inescapable narrow pit must be refused"
    );

    // Walking toward the pit with the real mover must stop at the rim, never drop in.
    let mut pos = Px::new(0.0, -8.0);
    for step in 0..40 {
        let out = advance_explorer(&pit, pos, (0.0, 0.4));
        assert!(out.drop.is_none(), "step {step}: dropped into a hole with no landing");
        pos = out.pos;
    }
    assert!(pos.y < -2.0, "walker must stop on the plateau rim, got {pos:?}");
}

#[test]
fn a_clear_cliff_drop_still_lands_and_can_walk_away() {
    // Sanity counterpart to the narrow-pit refusal: a normal cliff face still drops to a
    // feet-box-clear landing at its base and never climbs back up.
    let cliff = CliffField {
        y_cliff: 100.0,
        height: 22.0,
        width: 2.6,
    };
    let mut pos = Px::new(0.0, 94.0);
    let mut landing = None;
    for _ in 0..40 {
        let out = advance_explorer(&cliff, pos, (0.0, 1.2));
        pos = out.pos;
        if let Some(drop) = out.drop {
            landing = Some(drop.landing);
            break;
        }
    }
    let landing = landing.expect("walking off a clear cliff must drop");
    assert!(cliff.height_at(landing.x, landing.y) < 1.0, "lands at the cliff base");
    for q in feet_samples(landing) {
        assert!(
            cliff.slope_at(q.x, q.y) <= SLOPE_MAX,
            "feet box at {landing:?} touches steep ground at {q:?}"
        );
    }
    // Moving away (south) is unobstructed; walking north into the cliff is blocked.
    let south = advance_explorer(&cliff, landing, (0.0, 4.0));
    assert!(south.drop.is_none());
    assert!(south.pos.y - landing.y > 3.5, "must be able to walk away from the cliff");
    let north = advance_explorer(&cliff, landing, (0.0, -4.0));
    assert!(north.drop.is_none());
    assert!(north.pos.y > 100.4, "cliff blocks climbing back: {:?}", north.pos);
}

/// A constant steep slope rising north; `ramp` is its ramp-corridor mask.
struct SteepRampField {
    slope: f32,
    ramp: f32,
}

impl HeightField for SteepRampField {
    fn height_at(&self, _x: f32, y: f32) -> f32 {
        (200.0 - y) * self.slope
    }

    fn ramp_mask_at(&self, _x: f32, _y: f32) -> f32 {
        self.ramp
    }
}

#[test]
fn steep_ramp_band_is_walkable_inside_corridor_but_cliffs_stay_walls() {
    // Trail ramp cuts crossing clustered tiers peak around 1.1-1.6 px/px once gully
    // detail is added: inside the ramp corridor that moderate band must be walkable.
    let trail = SteepRampField {
        slope: 1.5,
        ramp: 1.0,
    };
    let start = Px::new(0.0, 180.0);
    let mut pos = start;
    let step = 68.0 / 60.0;
    for _ in 0..24 {
        let out = advance_explorer(&trail, pos, (0.0, -step));
        assert!(out.drop.is_none(), "steep trail band must not drop");
        pos = out.pos;
    }
    assert!(
        start.y - pos.y > 20.0,
        "the steep band inside the ramp corridor must be walkable: {start:?} -> {pos:?}"
    );

    // The same slope outside a ramp corridor keeps the ordinary SLOPE_MAX wall rule.
    let off_ramp = SteepRampField {
        slope: 1.5,
        ramp: 0.0,
    };
    let blocked = advance_explorer(&off_ramp, start, (0.0, -step));
    assert!(
        (blocked.pos.y - start.y).abs() < 1e-4,
        "off-corridor slope 1.5 must remain a wall: {:?}",
        blocked.pos
    );

    // A real cliff (far above RAMP_SLOPE_MAX) stays a wall even under a full ramp mask,
    // so ramp cuts can never be used to climb an actual cliff face.
    let cliff_on_ramp = SteepRampField {
        slope: 8.0,
        ramp: 1.0,
    };
    let blocked = advance_explorer(&cliff_on_ramp, start, (0.0, -step));
    assert!(
        (blocked.pos.y - start.y).abs() < 1e-4,
        "real cliff slope must stay blocked inside a ramp corridor: {:?}",
        blocked.pos
    );
}

#[test]
fn seed7_trail_ramp_at_screenshot_spot_is_walkable() {
    // Regression for the reported invisible wall: seed 7, screen tile (-5,-3), z≈42 px.
    // The trail climbs a clustered tier cut whose local slope peaks ~1.4 px/px; the
    // mover used to stop dead at the foot of that band despite the visible dirt path.
    let t = SmoothTerrain::new(7);
    let start = Px::new(-1041.0, -701.0);
    let mut pos = start;
    let step = 68.0 / 60.0;
    for _ in 0..30 {
        let out = advance_explorer(&t, pos, (0.0, -step));
        assert!(out.drop.is_none(), "the trail band must not drop");
        pos = out.pos;
    }
    assert!(
        start.y - pos.y > 15.0,
        "seed-7 trail band must be walkable, moved only {:.2} px from {start:?} to {pos:?}",
        start.y - pos.y
    );
    assert!(
        t.height_at(pos.x, pos.y) > t.height_at(start.x, start.y) + 8.0,
        "explorer should climb over the steep band: {start:?} z {:.1} -> {pos:?} z {:.1}",
        t.height_at(start.x, start.y),
        t.height_at(pos.x, pos.y)
    );
}

#[test]
fn soft_bank_at_seed7_snow_boundary_is_walkable_but_crisp_cliffs_stay_walls() {
    // Reported regression (screenshot): seed 7 at the edge of the snowfield around
    // (-915, -1090), holding Left / Up-Left. The bank is the outer blend of the trail
    // ramp corridor + soft-slope geology: z rises 143 -> 171 over ~27 px with local
    // slopes 1.15-3.4, and the old raw-gradient cliff rule (1.15, or 1.8 only at ramp
    // mask >= 0.4) stopped the walker dead on a smooth painted snow bank. The structural
    // walker must cross it, while crisp cliff faces a few px away stay unclimbable.
    let t = SmoothTerrain::new(7);
    let step = 68.0 / 60.0;

    // Straight west: climb from the green slope onto the snow terrace.
    let start = Px::new(-895.0, -1090.0);
    let mut pos = start;
    for frame in 0..60 {
        let out = advance_explorer(&t, pos, (-step, 0.0));
        assert!(out.drop.is_none(), "frame {frame}: soft bank must not trigger a fall");
        pos = out.pos;
    }
    assert!(
        start.x - pos.x > 60.0,
        "soft bank must be walkable west: {start:?} -> {pos:?}"
    );
    assert!(
        t.height_at(pos.x, pos.y) > t.height_at(start.x, start.y) + 20.0,
        "walker should climb the bank onto the snow terrace: z {:.1} -> {:.1}",
        t.height_at(start.x, start.y),
        t.height_at(pos.x, pos.y)
    );

    // Diagonal W+A held: the exact facing direction in the report.
    let start2 = Px::new(-845.0, -1075.0);
    let mut p2 = start2;
    for frame in 0..90 {
        let out = advance_explorer(&t, p2, (-0.707_106_77 * step, -0.707_106_77 * step));
        assert!(out.drop.is_none(), "frame {frame}: diagonal soft-bank crossing must not fall");
        p2 = out.pos;
    }
    assert!(
        (p2.x - start2.x).hypot(p2.y - start2.y) > 75.0,
        "diagonal held input must climb the soft bank: {start2:?} -> {p2:?}"
    );

    // Structural invariant near the spot: a crisp cliff face east of the snowfield (the
    // only nearby non-lip crisp wall around (-1155, -887)) must stay unclimbable even
    // though the walker now crosses steep soft/ramp banks freely.
    let mut crisp_samples = 0usize;
    let mut blocked_crisp = 0usize;
    let mut y = -900.0f32;
    while y <= -875.0 {
        let mut x = -1180.0f32;
        while x <= -1135.0 {
            let s = t.sample_at(x, y);
            if is_cliff_sample(&s) {
                // Direction of steepest ascent from the sample.
                let e = 0.5f32;
                let gx = (t.height_at(x + e, y) - t.height_at(x - e, y)) / (2.0 * e);
                let gy = (t.height_at(x, y + e) - t.height_at(x, y - e)) / (2.0 * e);
                let g = (gx * gx + gy * gy).sqrt();
                if g > 1.0 {
                    crisp_samples += 1;
                    let (ux, uy) = (gx / g, gy / g);
                    let below = Px::new(x - ux * 6.0, y - uy * 6.0);
                    let above = Px::new(x + ux * 6.0, y + uy * 6.0);
                    if try_step(&t, below, above) == StepOutcome::Blocked {
                        blocked_crisp += 1;
                    }
                }
            }
            x += 4.0;
        }
        y += 4.0;
    }
    assert!(crisp_samples >= 3, "expected crisp cliff samples near the spot, found {crisp_samples}");
    assert_eq!(
        blocked_crisp, crisp_samples,
        "every crisp cliff sample must stay a wall: {blocked_crisp}/{crisp_samples} blocked"
    );
}

#[test]
fn walkable_ground_never_refuses_a_step_without_a_wall_or_overlimit_slope() {
    // General anti-invisible-wall invariant: on every walkable, non-wall sample near each
    // curated spawn, a one-frame held-key step may only be refused when a wall (crisp
    // cliff / lip) or an over-limit slope actually exists within the feet box's forward
    // reach along that direction. Smooth soft-hill / ramp banks can no longer dead-stop
    // the walker with nothing visible in the way.
    let frame = 68.0 / 60.0;
    let mut checked = 0usize;
    let mut refused = 0usize;
    for seed in [7u64, 42, 1337, 2025, 31, 9001] {
        let t = SmoothTerrain::new(seed);
        let sp = t.find_spawn();
        let mut gy = -160.0f32;
        while gy <= 160.0 {
            let mut gx = -160.0f32;
            while gx <= 160.0 {
                let x = sp.x + gx;
                let y = sp.y + gy;
                gx += 6.0;
                if t.slope_at(x, y) > WALK_SLOPE_MAX || t.is_cliff_at(x, y) {
                    continue;
                }
                let p = Px::new(x, y);
                checked += 1;
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::TAU / 8.0;
                    let (ux, uy) = (a.cos(), a.sin());
                    let out = advance_explorer(&t, p, (ux * frame, uy * frame));
                    if (out.pos.x - p.x).hypot(out.pos.y - p.y) >= 0.05 {
                        continue;
                    }
                    refused += 1;
                    // Explain the refusal: a wall (crisp cliff/lip or over-limit slope)
                    // must exist inside the swept feet-box region of the axis-separated
                    // substeps (x-only, y-only, and both), corners included.
                    let mut explained = false;
                    let candidates = [
                        (p.x + ux * frame, p.y),
                        (p.x, p.y + uy * frame),
                        (p.x + ux * frame, p.y + uy * frame),
                    ];
                    'cand: for (cx, cy) in candidates {
                        let mut oy = -FEET_HALF_H - 1.0;
                        while oy <= FEET_HALF_H + 1.0 && !explained {
                            let mut ox = -FEET_HALF_W - 1.0;
                            while ox <= FEET_HALF_W + 1.0 {
                                if t.is_cliff_at(cx + ox, cy + oy) {
                                    explained = true;
                                    break;
                                }
                                ox += 0.5;
                            }
                            oy += 0.5;
                        }
                        if explained {
                            break 'cand;
                        }
                    }
                    assert!(
                        explained,
                        "seed {seed}: refused step at ({x:.1},{y:.1}) dir {i} ({ux:.2},{uy:.2}) with no wall/over-limit slope in reach (slope {:.2})",
                        t.slope_at(x, y)
                    );
                }
            }
            gy += 6.0;
        }
    }
    assert!(checked > 5000, "sweep covered too few walkable points: {checked}");
    println!("blocked-step invariant: {refused} refused steps / {checked} walkable points, all explained");
}
