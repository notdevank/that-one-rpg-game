use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::water::{
    CharReflectionUniform, FishStartleQueue, PERSPECTIVE_Y_SCALE, SIM_FIXED_HZ, TileKind,
    VIEW_HEIGHT, VIEW_WIDTH, WaterCanvasSprite, WaterSceneKind, WaterSim,
};

// ============================================================================
// WATER & SHORELINE CRITTERS (Surface, Amphibious & Aerial Layer at z = 0.65)
//
// Strictly pixel-locked `ImageFilterMode::Nearest` rendering ABOVE lily pads
// and the water surface (`z = 0.65 > FishCanvasSprite z = 0.5`), BELOW the
// wading player (`z = 1.5`) and world-FX shadows (`z = 50.0`):
//   - Procedural, area-scaled ecosystems: small water bodies stay calm and
//     sparse, and each pool rolls a natural subset of critters suited to its
//     actual measured habitat rather than cramming everything everywhere.
//   - Lily-pad Frogs: outlined 3/4 silhouette, folded thighs, golden eye
//     turrets with catchlights, croaking vocal sac + ribbit arcs, parabolic
//     hop arc with water-plop PDE ripple & fish startle, gentle swim back.
//   - Pond & Bog Turtles: scute-mosaic domed carapace, alternating paddle
//     flippers, cheek-striped head that tucks & dives smoothly when startled.
//   - Water Striders: delicate 6-legged surface skaters with tension-dimple
//     halos, flick-glide bursts, and twin trailing V-wake pixels.
//   - Dragonflies: banded 5-segment jewel abdomen, compound-eye head, 4 veined
//     translucent wings, altitude-scaled shadow, and occasional water taps.
//   - Coastal Sand Crabs (Beach only, strictly on dry/wet sand): Forage along
//     the damp tide rim, Threat posture raising wide pincers, zig-zag sideways
//     Flee toward a DrySand burrow refuge, Burrow hiding inside a sand crater,
//     surf avoidance, and crab-to-crab social sidesteps. Zero water overlays.
// ============================================================================

const CRITTERS_CANVAS_Z: f32 = 0.65;
const TAU: f32 = std::f32::consts::TAU;
const PI: f32 = std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CritterKind {
    Frog,
    Turtle,
    Strider,
    Dragonfly,
    Crab,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CritterState {
    Idle,
    Croak,
    Hop,
    Swim,
    Move,
    Forage,
    Threat,
    Burrow,
    Hover,
    Dash,
    Flee,
}

#[derive(Clone, Copy, Debug)]
pub struct Critter {
    pub kind: CritterKind,
    pub state: CritterState,
    pub variant: u8,
    pub pos: Vec2,
    pub home: Vec2,
    pub burrow_pos: Vec2,
    pub vel: Vec2,
    pub target: Vec2,
    pub heading: f32,
    pub timer: f32,
    pub anim_phase: f32,
    pub hop_height: f32,
    pub hop_duration: f32,
    pub hop_start: Vec2,
    pub hop_end: Vec2,
    /// Height above water/ground (`0` = resting, `>0` = airborne/hop).
    pub altitude: f32,
    /// Vertical submersion (`0` = surface/basking, `1` = submerged turtle escaping).
    pub submerge: f32,
    /// Remaining croak puff duration (>0 shows animated ribbit arcs beside frog).
    pub croak_timer: f32,
    /// Crab burrow depth (`0` = on surface, `1` = tucked underground in crater).
    pub burrow_depth: f32,
    /// Crab foraging pincer dip animation phase/timer.
    pub crab_peck: f32,
    /// Brief sand-grain puff timer (crab dig-in, pop-out, or sprint burst).
    pub crab_puff: f32,
    /// Sideways scuttle sign (`-1.0` or `+1.0`) for crisp crab jukes.
    pub zig_dir: f32,
    /// Seconds until next crab zig-zag juke or foraging pause.
    pub zig_timer: f32,
    pub ripple_cd: f32,
    pub startle_cd: f32,
}

#[derive(Resource)]
pub struct CritterWorld {
    pub scene_revision: u64,
    pub scene_kind: WaterSceneKind,
    pub critters: Vec<Critter>,
    pub lily_centers: Vec<Vec2>,
    pub elapsed: f32,
    pub rng_state: u64,
    pub image_handle: Handle<Image>,
}

#[derive(Component)]
pub struct CrittersCanvasSprite;

pub struct CrittersPlugin;

impl Plugin for CrittersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, setup_critters)
            .add_systems(
                FixedUpdate,
                step_critters_system.before(crate::waterflock::step_fish_simulation),
            )
            .add_systems(Update, render_critters_layer);
    }
}

#[inline]
fn next_rand(rng: &mut u64) -> f32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *rng = x;
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn wrap_angle(a: f32) -> f32 {
    let mut r = (a + PI) % TAU;
    if r < 0.0 {
        r += TAU;
    }
    r - PI
}

fn make_critters_image() -> Image {
    let mut img = Image::new_fill(
        Extent3d {
            width: VIEW_WIDTH as u32,
            height: VIEW_HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("critters_layer_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    img
}

/// Measured habitat features of a `WaterSim` scene for procedural, area-scaled critter spawning.
pub struct CritterHabitat {
    pub open_water_px: usize,
    pub lily_pad_px: usize,
    pub sand_px: usize,
    pub lily_centers: Vec<Vec2>,
    open_water_pts: Vec<Vec2>,
    edge_water_pts: Vec<Vec2>,
    dry_sand_pts: Vec<Vec2>,
    tide_rim_pts: Vec<Vec2>,
    pub geometry_hash: u64,
}

#[inline]
fn is_sand_tile(sim: &WaterSim, ix: i32, iy: i32) -> bool {
    if !sim.in_view_bounds(ix, iy) {
        return false;
    }
    let k = sim.view_kinds[sim.vidx(ix as usize, iy as usize)];
    matches!(k, TileKind::DrySand | TileKind::WetSand)
}

#[inline]
fn is_dry_sand_tile(sim: &WaterSim, ix: i32, iy: i32) -> bool {
    if !sim.in_view_bounds(ix, iy) {
        return false;
    }
    sim.view_kinds[sim.vidx(ix as usize, iy as usize)] == TileKind::DrySand
}

#[inline]
fn is_water_tile(sim: &WaterSim, ix: i32, iy: i32) -> bool {
    if !sim.in_view_bounds(ix, iy) {
        return false;
    }
    let idx = sim.vidx(ix as usize, iy as usize);
    sim.view_kinds[idx] == TileKind::Water && !sim.view_solid[idx]
}

fn near_tile_kind(
    sim: &WaterSim,
    x: i32,
    y: i32,
    radius: i32,
    check: impl Fn(&WaterSim, i32, i32) -> bool,
) -> bool {
    let mut dy = -radius;
    while dy <= radius {
        let mut dx = -radius;
        while dx <= radius {
            if check(sim, x + dx, y + dy) {
                return true;
            }
            dx += 3;
        }
        dy += 3;
    }
    false
}

/// Finds well-spaced centers of broad `TileKind::LilyPad` clusters so frogs perch squarely on pads.
fn collect_lily_pad_centers(sim: &WaterSim, max_count: usize) -> Vec<Vec2> {
    let mut scored: Vec<(i32, Vec2)> = Vec::new();
    let step = 4usize;
    for y in (8..sim.view_h.saturating_sub(8)).step_by(step) {
        for x in (8..sim.view_w.saturating_sub(8)).step_by(step) {
            if sim.view_kinds[sim.vidx(x, y)] != TileKind::LilyPad {
                continue;
            }
            let mut score = 0i32;
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if sim.in_view_bounds(nx, ny)
                        && sim.view_kinds[sim.vidx(nx as usize, ny as usize)] == TileKind::LilyPad
                    {
                        score += 1;
                    }
                }
            }
            if score >= 14 {
                scored.push((score, Vec2::new(x as f32, y as f32)));
            }
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));

    let mut centers = Vec::new();
    let min_sep_sq = 26.0 * 26.0;
    for (_, p) in scored {
        if centers
            .iter()
            .all(|q: &Vec2| (*q - p).length_squared() >= min_sep_sq)
        {
            centers.push(p);
            if centers.len() >= max_count {
                break;
            }
        }
    }
    centers
}

pub fn measure_critter_habitat(sim: &WaterSim) -> CritterHabitat {
    let mut open_water_px = 0usize;
    let mut lily_pad_px = 0usize;
    let mut sand_px = 0usize;
    let mut open_water_pts = Vec::new();
    let mut edge_water_pts = Vec::new();
    let mut dry_sand_pts = Vec::new();
    let mut tide_rim_pts = Vec::new();

    let stride = 2usize;
    let weight = stride * stride;
    let mut hash = 0xD1B5_4A32_D192_ED03_u64 ^ ((sim.scene_kind as u64).wrapping_mul(0x9E37_79B9));

    for y in (12..sim.view_h.saturating_sub(12)).step_by(stride) {
        for x in (12..sim.view_w.saturating_sub(12)).step_by(stride) {
            let idx = sim.vidx(x, y);
            let k = sim.view_kinds[idx];
            let d = sim.view_depth[idx];
            if k == TileKind::LilyPad {
                lily_pad_px += weight;
            }
            if matches!(k, TileKind::DrySand | TileKind::WetSand) {
                sand_px += weight;
                if x % 8 == 0 && y % 8 == 0 {
                    let p = Vec2::new(x as f32, y as f32);
                    let near_water = near_tile_kind(sim, x as i32, y as i32, 14, is_water_tile);
                    if k == TileKind::DrySand
                        && !near_tile_kind(sim, x as i32, y as i32, 4, is_water_tile)
                    {
                        dry_sand_pts.push(p);
                    }
                    if near_water {
                        tide_rim_pts.push(p);
                    }
                }
            }
            if !sim.view_solid[idx] && d >= 0.08 {
                open_water_px += weight;
                if x % 8 == 0 && y % 8 == 0 && k == TileKind::Water {
                    let p = Vec2::new(x as f32, y as f32);
                    open_water_pts.push(p);
                    if d <= 0.36
                        || near_tile_kind(sim, x as i32, y as i32, 10, |s, nx, ny| {
                            !s.in_view_bounds(nx, ny)
                                || s.view_solid[s.vidx(nx as usize, ny as usize)]
                        })
                    {
                        edge_water_pts.push(p);
                    }
                    if open_water_pts.len() < 24 {
                        hash = hash
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(((x as u64) << 12) ^ (y as u64));
                    }
                }
            }
        }
    }

    let lily_centers = collect_lily_pad_centers(sim, 8);
    hash ^= (open_water_px as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    hash ^= (sand_px as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
    hash ^= (lily_centers.len() as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash ^= sim.scene_revision.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    if hash == 0 {
        hash = 0xC417_7E5F_9A21_4D3B;
    }

    CritterHabitat {
        open_water_px,
        lily_pad_px,
        sand_px,
        lily_centers,
        open_water_pts,
        edge_water_pts,
        dry_sand_pts,
        tide_rim_pts,
        geometry_hash: hash,
    }
}

/// Area-scaled carrying capacity `(max_critters, max_kinds)` for inland water bodies.
/// Small ponds stay quiet and uncrowded with only 1–2 kinds of critters.
pub fn critter_capacity_for_area(open_water_px: usize) -> (usize, usize) {
    if open_water_px < 1_200 {
        (0, 0)
    } else if open_water_px < 2_500 {
        (1, 1)
    } else if open_water_px < 6_500 {
        (3, 2)
    } else if open_water_px < 11_000 {
        (5, 2)
    } else if open_water_px < 16_500 {
        (7, 3)
    } else {
        (9, 3)
    }
}

fn pick_spaced(
    candidates: &[Vec2],
    chosen: &[Vec2],
    min_sep: f32,
    rng: &mut u64,
) -> Option<Vec2> {
    if candidates.is_empty() {
        return None;
    }
    let min_sep_sq = min_sep * min_sep;
    for _ in 0..30 {
        let idx = (next_rand(rng) * candidates.len() as f32) as usize % candidates.len();
        let p = candidates[idx];
        if chosen.iter().all(|q| (*q - p).length_squared() >= min_sep_sq) {
            return Some(p);
        }
    }
    let mut best: Option<(f32, Vec2)> = None;
    for _ in 0..18 {
        let idx = (next_rand(rng) * candidates.len() as f32) as usize % candidates.len();
        let p = candidates[idx];
        let d2 = chosen
            .iter()
            .map(|q| (*q - p).length_squared())
            .fold(f32::INFINITY, f32::min);
        if best.is_none_or(|(bd, _)| d2 > bd) {
            best = Some((d2, p));
        }
    }
    best.and_then(|(d2, p)| {
        if d2 >= (min_sep * 0.55).powi(2) || chosen.is_empty() {
            Some(p)
        } else {
            None
        }
    })
}

/// Finds a nearby water-free DrySand burrow anchor for a coastal crab.
fn find_dry_burrow(sim: &WaterSim, start: Vec2, dry_candidates: &[Vec2], rng: &mut u64) -> Vec2 {
    let mut best: Option<(f32, Vec2)> = None;
    for &p in dry_candidates {
        let d = (p - start).length();
        if !(10.0..=54.0).contains(&d) {
            continue;
        }
        let jitter = (next_rand(rng) - 0.5) * 8.0;
        let score = d + jitter;
        if best.is_none_or(|(bd, _)| score < bd) {
            best = Some((score, p));
        }
    }
    if let Some((_, p)) = best {
        return p;
    }
    let ix = start.x.round() as i32;
    let iy = start.y.round() as i32;
    for r in 2..=32 {
        if is_dry_sand_tile(sim, ix, iy - r) {
            return Vec2::new(ix as f32, (iy - r) as f32);
        }
    }
    start
}

/// Returns a unit vector pointing away from nearby water tiles (Ocean surf or tide pool edge).
fn nearby_water_away(sim: &WaterSim, pos: Vec2, radius: i32) -> Option<Vec2> {
    let ix = pos.x.round() as i32;
    let iy = pos.y.round() as i32;
    let mut sum = Vec2::ZERO;
    let mut hits = 0;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx == 0 && dy == 0 {
                continue;
            }
            if is_water_tile(sim, ix + dx, iy + dy) {
                let d2 = (dx * dx + dy * dy) as f32;
                if d2 <= (radius * radius) as f32 {
                    sum -= Vec2::new(dx as f32, dy as f32) / d2.sqrt();
                    hits += 1;
                }
            }
        }
    }
    if hits > 0 {
        Some(sum.normalize_or(Vec2::NEG_Y))
    } else {
        None
    }
}

fn make_critter(
    kind: CritterKind,
    pos: Vec2,
    burrow_pos: Vec2,
    variant: u8,
    heading: f32,
    rng: &mut u64,
) -> Critter {
    let (state, timer, altitude) = match kind {
        CritterKind::Frog => (CritterState::Idle, 1.4 + next_rand(rng) * 3.0, 0.0),
        CritterKind::Turtle => (CritterState::Idle, 2.5 + next_rand(rng) * 3.5, 0.0),
        CritterKind::Strider => (CritterState::Idle, 0.6 + next_rand(rng) * 1.4, 0.0),
        CritterKind::Dragonfly => (
            CritterState::Hover,
            1.1 + next_rand(rng) * 1.8,
            11.0 + next_rand(rng) * 6.0,
        ),
        CritterKind::Crab => (CritterState::Forage, 0.8 + next_rand(rng) * 1.8, 0.0),
    };
    Critter {
        kind,
        state,
        variant,
        pos,
        home: pos,
        burrow_pos,
        vel: Vec2::ZERO,
        target: pos,
        heading,
        timer,
        anim_phase: next_rand(rng) * TAU,
        hop_height: 0.0,
        hop_duration: 0.42,
        hop_start: pos,
        hop_end: pos,
        altitude,
        submerge: 0.0,
        croak_timer: 0.0,
        burrow_depth: 0.0,
        crab_peck: next_rand(rng) * TAU,
        crab_puff: 0.0,
        zig_dir: if next_rand(rng) < 0.5 { -1.0 } else { 1.0 },
        zig_timer: 0.45 + next_rand(rng) * 0.5,
        ripple_cd: 0.4 + next_rand(rng) * 0.8,
        startle_cd: 0.0,
    }
}

impl CritterWorld {
    pub fn spawn_default(sim: &WaterSim, image_handle: Handle<Image>) -> Self {
        let hab = measure_critter_habitat(sim);
        let seed = hab.geometry_hash;
        Self::spawn_from_habitat(sim, image_handle, &hab, seed)
    }

    pub fn spawn_with_seed(sim: &WaterSim, image_handle: Handle<Image>, seed: u64) -> Self {
        let hab = measure_critter_habitat(sim);
        Self::spawn_from_habitat(sim, image_handle, &hab, seed.max(1))
    }

    fn spawn_from_habitat(
        sim: &WaterSim,
        image_handle: Handle<Image>,
        hab: &CritterHabitat,
        seed: u64,
    ) -> Self {
        let mut rng = seed ^ 0x5EED_CAFE_1234_5678_u64;
        if rng == 0 {
            rng = 0xC417_7E5F_9A21_4D3B_u64;
        }
        let _ = next_rand(&mut rng);
        let _ = next_rand(&mut rng);

        let mut critters = Vec::new();
        let mut used_pts: Vec<Vec2> = Vec::new();

        match sim.scene_kind {
            WaterSceneKind::Ocean => {
                // Dedicated open-water ocean shot stays pure open sea — zero critters.
            }
            WaterSceneKind::Beach => {
                // Coastal sand crabs only — scaled to actual sand area, well-spaced near tide line,
                // each owning a personal DrySand burrow refuge above the surf.
                let max_crabs = (hab.sand_px / 9_000).clamp(2, 4);
                let count = if max_crabs <= 2 {
                    max_crabs
                } else {
                    2 + (next_rand(&mut rng) * (max_crabs - 1) as f32).floor() as usize
                };
                let pool = if !hab.tide_rim_pts.is_empty() {
                    &hab.tide_rim_pts
                } else {
                    &hab.dry_sand_pts
                };
                for _ in 0..count {
                    let Some(pos) = pick_spaced(pool, &used_pts, 48.0, &mut rng) else {
                        break;
                    };
                    if !is_sand_tile(sim, pos.x.round() as i32, pos.y.round() as i32) {
                        continue;
                    }
                    used_pts.push(pos);
                    let burrow = find_dry_burrow(sim, pos, &hab.dry_sand_pts, &mut rng);
                    let variant = (next_rand(&mut rng) * 3.0) as u8 % 3;
                    let ang = next_rand(&mut rng) * TAU;
                    critters.push(make_critter(
                        CritterKind::Crab,
                        pos,
                        burrow,
                        variant,
                        ang,
                        &mut rng,
                    ));
                }
            }
            WaterSceneKind::River => {
                // Flowing river: sparse calm-edge striders &/or dragonflies (no frogs/turtles/fish).
                let (cap, max_kinds) = critter_capacity_for_area(hab.open_water_px);
                let river_cap = cap.min(4);
                let mut eligible = Vec::new();
                if !hab.edge_water_pts.is_empty() {
                    eligible.push((CritterKind::Strider, 1.0_f32));
                }
                if !hab.open_water_pts.is_empty() {
                    eligible.push((CritterKind::Dragonfly, 1.1_f32));
                }
                let mut scored: Vec<(f32, CritterKind)> = eligible
                    .into_iter()
                    .map(|(k, w)| (next_rand(&mut rng).max(1e-4).powf(1.0 / w), k))
                    .collect();
                scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                let pick_kinds = max_kinds.clamp(1, 2).min(scored.len());
                let mut remaining = river_cap.max(2);
                for (_, kind) in scored.into_iter().take(pick_kinds) {
                    if remaining == 0 {
                        break;
                    }
                    let want = (1 + (next_rand(&mut rng) > 0.45) as usize).min(remaining);
                    let pool = if kind == CritterKind::Strider && !hab.edge_water_pts.is_empty() {
                        &hab.edge_water_pts
                    } else {
                        &hab.open_water_pts
                    };
                    for i in 0..want {
                        let Some(p) = pick_spaced(pool, &used_pts, 44.0, &mut rng) else {
                            break;
                        };
                        used_pts.push(p);
                        critters.push(make_critter(
                            kind,
                            p,
                            p,
                            i as u8 % 2,
                            next_rand(&mut rng) * TAU,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
            }
            WaterSceneKind::Cenote | WaterSceneKind::Pond | WaterSceneKind::Swamp => {
                let (max_critters, max_kinds) = critter_capacity_for_area(hab.open_water_px);
                if max_critters == 0 || max_kinds == 0 {
                    return Self {
                        scene_revision: sim.scene_revision,
                        scene_kind: sim.scene_kind,
                        critters,
                        lily_centers: hab.lily_centers.clone(),
                        elapsed: 0.0,
                        rng_state: rng,
                        image_handle,
                    };
                }
                let is_swamp = sim.scene_kind == WaterSceneKind::Swamp;

                // Habitat-gated critter guild: only spawn critters whose habitat actually exists,
                // and pick a natural subset so small/medium ponds don't host every critter at once.
                let mut eligible: Vec<(CritterKind, f32)> = Vec::new();
                if !hab.lily_centers.is_empty() && hab.lily_pad_px >= 120 {
                    eligible.push((CritterKind::Frog, if is_swamp { 1.45 } else { 1.25 }));
                }
                if hab.open_water_px >= 6_500 && !hab.open_water_pts.is_empty() {
                    eligible.push((CritterKind::Turtle, if is_swamp { 0.55 } else { 0.72 }));
                }
                if hab.open_water_px >= 2_000 && !hab.edge_water_pts.is_empty() {
                    eligible.push((CritterKind::Strider, 1.05));
                }
                if hab.open_water_px >= 1_800 && !hab.open_water_pts.is_empty() {
                    eligible.push((CritterKind::Dragonfly, if is_swamp { 1.20 } else { 0.95 }));
                }

                let mut scored: Vec<(f32, CritterKind)> = eligible
                    .into_iter()
                    .map(|(k, w)| (next_rand(&mut rng).max(1e-4).powf(1.0 / w), k))
                    .collect();
                scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

                let desired_kinds = if max_kinds <= 1 {
                    max_kinds
                } else {
                    let min_k = 2.min(scored.len());
                    let hi = max_kinds.min(scored.len());
                    let span = (hi - min_k) as f32;
                    min_k + (next_rand(&mut rng) * (span + 0.99)).floor() as usize
                }
                .min(scored.len());

                let mut remaining = max_critters;
                for (_, kind) in scored.into_iter().take(desired_kinds) {
                    if remaining == 0 {
                        break;
                    }
                    match kind {
                        CritterKind::Frog => {
                            let max_here = if is_swamp && hab.open_water_px >= 16_500 {
                                4
                            } else if hab.open_water_px >= 10_000 {
                                3
                            } else {
                                2
                            }
                            .min(hab.lily_centers.len())
                            .min(remaining);
                            let want = if max_here <= 1 {
                                max_here
                            } else {
                                1 + (next_rand(&mut rng) * max_here as f32).floor() as usize
                            }
                            .min(max_here);

                            let mut pads = hab.lily_centers.clone();
                            for idx in (1..pads.len()).rev() {
                                let j =
                                    (next_rand(&mut rng) * (idx + 1) as f32) as usize % (idx + 1);
                                pads.swap(idx, j);
                            }
                            for (i, pad) in pads.into_iter().take(want).enumerate() {
                                used_pts.push(pad);
                                let variant = if is_swamp {
                                    2
                                } else {
                                    ((i as u8) + (next_rand(&mut rng) * 2.0) as u8) % 2
                                };
                                critters.push(make_critter(
                                    CritterKind::Frog,
                                    pad,
                                    pad,
                                    variant,
                                    next_rand(&mut rng) * TAU,
                                    &mut rng,
                                ));
                                remaining -= 1;
                            }
                        }
                        CritterKind::Turtle => {
                            let want = if hab.open_water_px >= 16_500 && next_rand(&mut rng) < 0.35
                            {
                                2
                            } else {
                                1
                            }
                            .min(remaining);
                            for i in 0..want {
                                let Some(p) =
                                    pick_spaced(&hab.open_water_pts, &used_pts, 54.0, &mut rng)
                                else {
                                    break;
                                };
                                used_pts.push(p);
                                let variant = if is_swamp { 2 } else { i as u8 % 2 };
                                critters.push(make_critter(
                                    CritterKind::Turtle,
                                    p,
                                    p,
                                    variant,
                                    next_rand(&mut rng) * TAU,
                                    &mut rng,
                                ));
                                remaining -= 1;
                            }
                        }
                        CritterKind::Strider => {
                            let max_s = if hab.open_water_px >= 12_000 { 3 } else { 2 };
                            let want = (1 + (next_rand(&mut rng) * max_s as f32).floor() as usize)
                                .min(max_s)
                                .min(remaining);
                            let pool = if !hab.edge_water_pts.is_empty() {
                                &hab.edge_water_pts
                            } else {
                                &hab.open_water_pts
                            };
                            for i in 0..want {
                                let Some(p) = pick_spaced(pool, &used_pts, 36.0, &mut rng) else {
                                    break;
                                };
                                used_pts.push(p);
                                critters.push(make_critter(
                                    CritterKind::Strider,
                                    p,
                                    p,
                                    i as u8 % 2,
                                    next_rand(&mut rng) * TAU,
                                    &mut rng,
                                ));
                                remaining -= 1;
                            }
                        }
                        CritterKind::Dragonfly => {
                            let max_d = if is_swamp && hab.open_water_px >= 16_500 {
                                3
                            } else {
                                2
                            };
                            let want = (1 + (next_rand(&mut rng) > 0.45) as usize)
                                .min(max_d)
                                .min(remaining);
                            for i in 0..want {
                                let Some(p) =
                                    pick_spaced(&hab.open_water_pts, &used_pts, 46.0, &mut rng)
                                else {
                                    break;
                                };
                                used_pts.push(p);
                                let variant = if is_swamp {
                                    2 + (i as u8 % 2)
                                } else {
                                    (i as u8 + (next_rand(&mut rng) > 0.5) as u8) % 2
                                };
                                critters.push(make_critter(
                                    CritterKind::Dragonfly,
                                    p,
                                    p,
                                    variant,
                                    next_rand(&mut rng) * TAU,
                                    &mut rng,
                                ));
                                remaining -= 1;
                            }
                        }
                        CritterKind::Crab => {}
                    }
                }
            }
        }

        Self {
            scene_revision: sim.scene_revision,
            scene_kind: sim.scene_kind,
            critters,
            lily_centers: hab.lily_centers.clone(),
            elapsed: 0.0,
            rng_state: rng,
            image_handle,
        }
    }

    pub fn step(
        &mut self,
        dt: f32,
        sim: &mut WaterSim,
        player_pos: Vec2,
        player_wading: bool,
        startles: &[(f32, f32, f32)],
        out_fish_startles: &mut Vec<(f32, f32, f32)>,
    ) {
        self.elapsed += dt;
        let inv_y = 1.0 / PERSPECTIVE_Y_SCALE;
        let lily_centers = self.lily_centers.clone();

        let crab_snapshot: Vec<(usize, Vec2)> = self
            .critters
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == CritterKind::Crab && c.state != CritterState::Burrow)
            .map(|(i, c)| (i, c.pos))
            .collect();

        for i in 0..self.critters.len() {
            let mut c = self.critters[i];
            c.timer = (c.timer - dt).max(0.0);
            c.ripple_cd = (c.ripple_cd - dt).max(0.0);
            c.startle_cd = (c.startle_cd - dt).max(0.0);
            c.croak_timer = (c.croak_timer - dt).max(0.0);
            c.crab_puff = (c.crab_puff - dt).max(0.0);
            c.zig_timer = (c.zig_timer - dt).max(0.0);

            let p_diff = c.pos - player_pos;
            let p_dist = (p_diff.x * p_diff.x + (p_diff.y * inv_y) * (p_diff.y * inv_y)).sqrt();
            let mut startled_away: Option<Vec2> = None;
            if player_pos != Vec2::ZERO {
                let trig_r = match c.kind {
                    CritterKind::Frog => {
                        if player_wading {
                            36.0
                        } else {
                            26.0
                        }
                    }
                    CritterKind::Turtle => 32.0,
                    CritterKind::Strider => 34.0,
                    CritterKind::Dragonfly => 28.0,
                    CritterKind::Crab => 28.0,
                };
                if p_dist < trig_r && p_dist > 0.1 {
                    startled_away = Some(p_diff.normalize());
                }
            }
            if startled_away.is_none() && c.kind != CritterKind::Crab {
                for &(sx, sy, srad) in startles {
                    let sd = c.pos - Vec2::new(sx, sy);
                    let dist = (sd.x * sd.x + (sd.y * inv_y) * (sd.y * inv_y)).sqrt();
                    if dist < srad * 1.1 && dist > 0.1 {
                        startled_away = Some(sd.normalize());
                        break;
                    }
                }
            }

            match c.kind {
                CritterKind::Frog => {
                    c.anim_phase += dt
                        * match c.state {
                            CritterState::Swim => 9.5,
                            CritterState::Croak => 12.0,
                            _ => 2.6,
                        };
                    match c.state {
                        CritterState::Hop => {
                            let dur = c.hop_duration.max(0.1);
                            let prog = (1.0 - c.timer / dur).clamp(0.0, 1.0);
                            c.pos = c.hop_start.lerp(c.hop_end, prog);
                            c.altitude = 4.0 * c.hop_height * prog * (1.0 - prog);
                            if prog >= 1.0 {
                                c.altitude = 0.0;
                                let ix = c.pos.x.round() as i32;
                                let iy = c.pos.y.round() as i32;
                                if sim.in_view_bounds(ix, iy) {
                                    let idx = sim.vidx(ix as usize, iy as usize);
                                    if sim.view_kinds[idx] == TileKind::Water
                                        && sim.view_depth[idx] > 0.07
                                    {
                                        sim.inject_disturbance_view(c.pos.x, c.pos.y, 2.4, -0.58);
                                        out_fish_startles.push((c.pos.x, c.pos.y, 26.0));
                                        c.state = CritterState::Swim;
                                        c.timer = 1.6 + next_rand(&mut self.rng_state) * 1.2;
                                        c.target = lily_centers
                                            .iter()
                                            .min_by(|a, b| {
                                                let da = (**a - c.pos).length_squared();
                                                let db = (**b - c.pos).length_squared();
                                                da.partial_cmp(&db)
                                                    .unwrap_or(std::cmp::Ordering::Equal)
                                            })
                                            .copied()
                                            .unwrap_or(c.home);
                                    } else {
                                        c.state = CritterState::Idle;
                                        c.timer = 1.8 + next_rand(&mut self.rng_state) * 3.0;
                                    }
                                } else {
                                    c.state = CritterState::Idle;
                                    c.timer = 2.0;
                                }
                            }
                        }
                        CritterState::Swim => {
                            let to_t = c.target - c.pos;
                            let d = to_t.length();
                            if d < 5.0 {
                                let ix = c.target.x.round() as i32;
                                let iy = c.target.y.round() as i32;
                                if sim.in_view_bounds(ix, iy)
                                    && sim.view_kinds[sim.vidx(ix as usize, iy as usize)]
                                        == TileKind::LilyPad
                                {
                                    c.pos = c.target;
                                    c.state = CritterState::Idle;
                                    c.timer = 2.0 + next_rand(&mut self.rng_state) * 2.5;
                                    c.altitude = 0.0;
                                } else {
                                    c.state = CritterState::Idle;
                                    c.timer = 1.2;
                                }
                            } else {
                                let dir = to_t / d;
                                c.heading = dir.y.atan2(dir.x);
                                let step_p = c.pos + dir * (22.0 * dt);
                                let sx = step_p.x.round() as i32;
                                let sy = step_p.y.round() as i32;
                                if sim.in_view_bounds(sx, sy)
                                    && !sim.view_solid[sim.vidx(sx as usize, sy as usize)]
                                {
                                    c.pos = step_p;
                                    if c.ripple_cd <= 0.0 {
                                        sim.inject_disturbance_view(c.pos.x, c.pos.y, 1.5, -0.18);
                                        c.ripple_cd = 0.36;
                                    }
                                } else {
                                    c.target = c.home;
                                }
                            }
                            if c.timer <= 0.0 {
                                c.target = lily_centers
                                    .iter()
                                    .min_by(|a, b| {
                                        let da = (**a - c.pos).length_squared();
                                        let db = (**b - c.pos).length_squared();
                                        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                                    })
                                    .copied()
                                    .unwrap_or(c.home);
                                c.timer = 2.0;
                            }
                        }
                        CritterState::Croak => {
                            if c.timer <= 0.0 {
                                c.state = CritterState::Idle;
                                c.timer = 2.2 + next_rand(&mut self.rng_state) * 3.4;
                            }
                            if let Some(away) = startled_away
                                && c.startle_cd <= 0.0
                            {
                                Self::launch_frog_hop(
                                    &mut c,
                                    sim,
                                    away,
                                    26.0,
                                    9.5,
                                    &mut self.rng_state,
                                );
                            }
                        }
                        _ => {
                            if let Some(away) = startled_away
                                && c.startle_cd <= 0.0
                            {
                                Self::launch_frog_hop(
                                    &mut c,
                                    sim,
                                    away,
                                    28.0,
                                    10.0,
                                    &mut self.rng_state,
                                );
                            } else if c.timer <= 0.0 {
                                let roll = next_rand(&mut self.rng_state);
                                if roll < 0.44 {
                                    c.state = CritterState::Croak;
                                    c.timer = 0.68;
                                    c.croak_timer = 0.66;
                                } else if roll < 0.78 {
                                    let hop_dir = if !lily_centers.is_empty()
                                        && next_rand(&mut self.rng_state) < 0.52
                                    {
                                        let pick = lily_centers[(next_rand(&mut self.rng_state)
                                            * lily_centers.len() as f32)
                                            as usize
                                            % lily_centers.len()];
                                        let d = pick - c.pos;
                                        if d.length() > 8.0 && d.length() < 46.0 {
                                            d.normalize()
                                        } else {
                                            let a = next_rand(&mut self.rng_state) * TAU;
                                            Vec2::new(a.cos(), a.sin() * PERSPECTIVE_Y_SCALE)
                                                .normalize_or(Vec2::X)
                                        }
                                    } else {
                                        let a = next_rand(&mut self.rng_state) * TAU;
                                        Vec2::new(a.cos(), a.sin() * PERSPECTIVE_Y_SCALE)
                                            .normalize_or(Vec2::X)
                                    };
                                    Self::launch_frog_hop(
                                        &mut c,
                                        sim,
                                        hop_dir,
                                        18.0 + next_rand(&mut self.rng_state) * 10.0,
                                        8.5,
                                        &mut self.rng_state,
                                    );
                                } else {
                                    c.heading = wrap_angle(
                                        c.heading + (next_rand(&mut self.rng_state) - 0.5) * 2.2,
                                    );
                                    c.timer = 1.6 + next_rand(&mut self.rng_state) * 2.8;
                                }
                            }
                        }
                    }
                }
                CritterKind::Turtle => {
                    c.anim_phase += dt
                        * match c.state {
                            CritterState::Flee => 7.0,
                            CritterState::Swim => 3.8,
                            _ => 1.0,
                        };
                    if let Some(away) = startled_away {
                        c.state = CritterState::Flee;
                        c.timer = 1.8;
                        c.target = c.pos + away * 28.0;
                    }
                    match c.state {
                        CritterState::Idle => {
                            c.submerge = lerp(c.submerge, 0.0, (dt * 2.0).clamp(0.0, 1.0));
                            if c.timer <= 0.0 {
                                let a = next_rand(&mut self.rng_state) * TAU;
                                let d = Vec2::new(a.cos(), a.sin() * PERSPECTIVE_Y_SCALE)
                                    .normalize_or(Vec2::X);
                                c.target =
                                    c.home + d * (18.0 + next_rand(&mut self.rng_state) * 26.0);
                                c.state = CritterState::Swim;
                                c.timer = 4.0 + next_rand(&mut self.rng_state) * 3.5;
                            }
                        }
                        CritterState::Swim | CritterState::Flee => {
                            let is_flee = c.state == CritterState::Flee;
                            let target_sub = if is_flee { 0.85 } else { 0.10 };
                            c.submerge = lerp(c.submerge, target_sub, (dt * 2.6).clamp(0.0, 1.0));
                            let spd = if is_flee { 16.0 } else { 6.2 };
                            let to_t = c.target - c.pos;
                            let d = to_t.length();
                            if d > 3.0 {
                                let des_ang = to_t.y.atan2(to_t.x);
                                let err = wrap_angle(des_ang - c.heading);
                                c.heading =
                                    wrap_angle(c.heading + err.clamp(-1.8 * dt, 1.8 * dt));
                            }
                            let step_p =
                                c.pos + Vec2::new(c.heading.cos(), c.heading.sin()) * (spd * dt);
                            let sx = step_p.x.round() as i32;
                            let sy = step_p.y.round() as i32;
                            if sim.in_view_bounds(sx, sy)
                                && !sim.view_solid[sim.vidx(sx as usize, sy as usize)]
                            {
                                c.pos = step_p;
                                if c.ripple_cd <= 0.0 && c.submerge < 0.55 {
                                    sim.inject_disturbance_view(c.pos.x, c.pos.y, 1.6, -0.14);
                                    c.ripple_cd = 0.65;
                                }
                            } else {
                                c.target = c.home;
                                c.heading = (c.home - c.pos).y.atan2((c.home - c.pos).x);
                            }
                            if c.timer <= 0.0 || d <= 3.0 {
                                c.state = CritterState::Idle;
                                c.timer = 2.8 + next_rand(&mut self.rng_state) * 3.8;
                            }
                        }
                        _ => c.state = CritterState::Idle,
                    }
                }
                CritterKind::Strider => {
                    c.anim_phase += dt * 4.2;
                    if let Some(away) = startled_away
                        && c.state != CritterState::Dash
                    {
                        c.state = CritterState::Dash;
                        c.vel = away * 62.0;
                        c.heading = away.y.atan2(away.x);
                        c.timer = 0.28;
                    }
                    match c.state {
                        CritterState::Dash => {
                            let step_p = c.pos + c.vel * dt;
                            c.vel *= (1.0 - dt * 3.6).max(0.0);
                            let sx = step_p.x.round() as i32;
                            let sy = step_p.y.round() as i32;
                            if sim.in_view_bounds(sx, sy)
                                && !sim.view_solid[sim.vidx(sx as usize, sy as usize)]
                                && sim.view_depth[sim.vidx(sx as usize, sy as usize)] >= 0.08
                            {
                                c.pos = step_p;
                                if c.ripple_cd <= 0.0 {
                                    sim.inject_disturbance_view(c.pos.x, c.pos.y, 1.2, -0.11);
                                    c.ripple_cd = 0.14;
                                }
                            } else {
                                let to_h = (c.home - c.pos).normalize_or(-c.vel.normalize_or(Vec2::X));
                                c.vel = to_h * 26.0;
                                c.heading = to_h.y.atan2(to_h.x);
                            }
                            if c.timer <= 0.0 {
                                c.state = CritterState::Idle;
                                c.vel = Vec2::ZERO;
                                c.timer = 0.55 + next_rand(&mut self.rng_state) * 1.4;
                            }
                        }
                        _ => {
                            if c.timer <= 0.0 {
                                let to_h = c.home - c.pos;
                                let dir = if to_h.length() > 38.0 {
                                    to_h.normalize()
                                } else {
                                    let a = next_rand(&mut self.rng_state) * TAU;
                                    Vec2::new(a.cos(), a.sin() * PERSPECTIVE_Y_SCALE)
                                        .normalize_or(Vec2::X)
                                };
                                c.state = CritterState::Dash;
                                c.vel = dir * (44.0 + next_rand(&mut self.rng_state) * 18.0);
                                c.heading = dir.y.atan2(dir.x);
                                c.timer = 0.24 + next_rand(&mut self.rng_state) * 0.16;
                            }
                        }
                    }
                }
                CritterKind::Dragonfly => {
                    c.anim_phase += dt * 42.0;
                    if let Some(away) = startled_away
                        && c.state != CritterState::Dash
                    {
                        c.state = CritterState::Dash;
                        c.target = c.pos + away * 48.0;
                        c.heading = away.y.atan2(away.x);
                        c.timer = 0.45;
                    }
                    match c.state {
                        CritterState::Dash => {
                            let to_t = c.target - c.pos;
                            let d = to_t.length();
                            let spd = 92.0;
                            if d <= 4.0 || c.timer <= 0.0 {
                                c.state = CritterState::Hover;
                                c.timer = 1.0 + next_rand(&mut self.rng_state) * 2.2;
                            } else {
                                let dir = to_t / d;
                                c.heading = dir.y.atan2(dir.x);
                                let next_p = c.pos + dir * (spd * dt);
                                c.pos.x = next_p.x.clamp(24.0, (VIEW_WIDTH - 24) as f32);
                                c.pos.y = next_p.y.clamp(24.0, (VIEW_HEIGHT - 24) as f32);
                                c.altitude = lerp(c.altitude, 13.5, (dt * 4.0).clamp(0.0, 1.0));
                            }
                        }
                        _ => {
                            c.altitude = lerp(
                                c.altitude,
                                12.0 + (c.anim_phase * 0.08).sin() * 1.4,
                                (dt * 5.0).clamp(0.0, 1.0),
                            );
                            if c.timer <= 0.0 {
                                if next_rand(&mut self.rng_state) < 0.22 && c.ripple_cd <= 0.0 {
                                    let ix = c.pos.x.round() as i32;
                                    let iy = c.pos.y.round() as i32;
                                    if sim.in_view_bounds(ix, iy)
                                        && sim.view_kinds[sim.vidx(ix as usize, iy as usize)]
                                            == TileKind::Water
                                    {
                                        sim.inject_disturbance_view(c.pos.x, c.pos.y, 1.2, -0.14);
                                        c.ripple_cd = 3.2;
                                        c.altitude = 4.0;
                                    }
                                }
                                let pick = if !lily_centers.is_empty()
                                    && next_rand(&mut self.rng_state) < 0.48
                                {
                                    lily_centers[(next_rand(&mut self.rng_state)
                                        * lily_centers.len() as f32)
                                        as usize
                                        % lily_centers.len()]
                                        + Vec2::new(
                                            (next_rand(&mut self.rng_state) - 0.5) * 20.0,
                                            (next_rand(&mut self.rng_state) - 0.5) * 12.0,
                                        )
                                } else {
                                    let a = next_rand(&mut self.rng_state) * TAU;
                                    c.home
                                        + Vec2::new(a.cos(), a.sin() * PERSPECTIVE_Y_SCALE)
                                            * (26.0 + next_rand(&mut self.rng_state) * 44.0)
                                };
                                c.target = Vec2::new(
                                    pick.x.clamp(28.0, (VIEW_WIDTH - 28) as f32),
                                    pick.y.clamp(28.0, (VIEW_HEIGHT - 28) as f32),
                                );
                                c.state = CritterState::Dash;
                                c.timer = 0.65;
                            }
                        }
                    }
                }
                CritterKind::Crab => {
                    Self::step_crab(
                        &mut c,
                        i,
                        dt,
                        sim,
                        player_pos,
                        p_dist,
                        &crab_snapshot,
                        &mut self.rng_state,
                    );
                }
            }

            self.critters[i] = c;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step_crab(
        c: &mut Critter,
        my_idx: usize,
        dt: f32,
        sim: &WaterSim,
        player_pos: Vec2,
        p_dist: f32,
        crab_snapshot: &[(usize, Vec2)],
        rng: &mut u64,
    ) {
        c.anim_phase += dt
            * match c.state {
                CritterState::Flee => 24.0,
                CritterState::Move => 16.0,
                CritterState::Forage => 7.5,
                CritterState::Threat => 10.5,
                CritterState::Burrow => 6.0,
                _ => 2.2,
            };
        c.crab_peck += dt * if c.state == CritterState::Forage { 9.0 } else { 2.0 };

        let player_present = player_pos != Vec2::ZERO;
        let to_player = if player_present {
            (player_pos - c.pos).normalize_or(Vec2::Y)
        } else {
            Vec2::Y
        };
        let away_from_player = -to_player;

        // Water/surf edge avoidance: crabs never march into waves or tide pools!
        let surf_away = nearby_water_away(sim, c.pos, 4);

        // Lightweight social awareness with nearby crabs
        let mut social_away: Option<Vec2> = None;
        if c.state != CritterState::Burrow {
            for &(other_idx, other_pos) in crab_snapshot {
                if other_idx == my_idx {
                    continue;
                }
                let diff = c.pos - other_pos;
                let d = diff.length();
                if d < 14.0 && d > 0.05 {
                    social_away = Some(diff / d);
                    break;
                }
            }
        }

        // State escalation from player proximity (unless already buried in burrow)
        if player_present && c.state != CritterState::Burrow {
            if p_dist < 19.0 && c.startle_cd <= 0.0 {
                // Player right on top of the crab -> rapid burrow dive!
                c.state = CritterState::Burrow;
                c.timer = 2.8 + next_rand(rng) * 2.0;
                c.crab_puff = 0.45;
                c.vel = Vec2::ZERO;
            } else if p_dist < 28.0 && c.state != CritterState::Flee {
                // Close approach -> fast sideways zig-zag sprint toward dry-sand burrow!
                c.state = CritterState::Flee;
                c.timer = 0.85 + next_rand(rng) * 0.45;
                c.zig_timer = 0.24 + next_rand(rng) * 0.16;
                c.zig_dir = if next_rand(rng) < 0.5 { -1.0 } else { 1.0 };
                c.crab_puff = 0.30;
                let to_burrow = (c.burrow_pos - c.pos).normalize_or(away_from_player);
                let perp = Vec2::new(-away_from_player.y, away_from_player.x) * c.zig_dir;
                let flee_dir = (away_from_player * 0.55 + to_burrow * 0.45 + perp * 0.35)
                    .normalize_or(away_from_player);
                c.vel = flee_dir * 38.0;
                c.heading = to_player.y.atan2(to_player.x);
            } else if (28.0..54.0).contains(&p_dist)
                && matches!(c.state, CritterState::Idle | CritterState::Forage | CritterState::Move)
                && c.startle_cd <= 0.0
            {
                // Mid-range warning -> defiant claw-raise Threat stance!
                c.state = CritterState::Threat;
                c.timer = 0.95 + next_rand(rng) * 0.6;
                c.heading = to_player.y.atan2(to_player.x);
                c.zig_dir = if next_rand(rng) < 0.5 { -1.0 } else { 1.0 };
                c.vel = Vec2::ZERO;
                c.startle_cd = 1.4;
            }
        }

        // Brief territorial claw-wave sidestep when two crabs cross paths
        if social_away.is_some()
            && matches!(c.state, CritterState::Idle | CritterState::Forage)
            && c.startle_cd <= 0.0
        {
            c.state = CritterState::Threat;
            c.timer = 0.48;
            c.zig_dir = -c.zig_dir;
            c.startle_cd = 2.0;
        }

        match c.state {
            CritterState::Burrow => {
                let danger_close = player_present && p_dist < 42.0;
                let target_depth = if c.timer > 0.7 || danger_close {
                    1.0
                } else {
                    0.42
                };
                c.burrow_depth = lerp(c.burrow_depth, target_depth, (dt * 6.5).clamp(0.0, 1.0));
                if c.timer <= 0.0 && !danger_close {
                    c.state = CritterState::Idle;
                    c.burrow_depth = 0.0;
                    c.crab_puff = 0.35;
                    c.timer = 1.0 + next_rand(rng) * 1.4;
                    c.startle_cd = 1.6;
                }
            }
            CritterState::Threat => {
                c.burrow_depth = lerp(c.burrow_depth, 0.0, (dt * 7.0).clamp(0.0, 1.0));
                if player_present {
                    c.heading = to_player.y.atan2(to_player.x);
                }
                let side_dir = if let Some(sa) = social_away {
                    sa
                } else {
                    let perp = Vec2::new(-to_player.y, to_player.x);
                    perp * c.zig_dir
                };
                let step_p = c.pos + side_dir * (7.0 * dt);
                if is_sand_tile(sim, step_p.x.round() as i32, step_p.y.round() as i32) {
                    c.pos = step_p;
                }
                if c.timer <= 0.0 {
                    if player_present && p_dist < 44.0 {
                        c.state = CritterState::Flee;
                        c.timer = 0.85;
                        c.crab_puff = 0.25;
                        let to_burrow = (c.burrow_pos - c.pos).normalize_or(away_from_player);
                        c.vel = (away_from_player * 0.5 + to_burrow * 0.5)
                            .normalize_or(away_from_player)
                            * 36.0;
                    } else {
                        c.state = CritterState::Forage;
                        c.timer = 1.4 + next_rand(rng) * 1.8;
                    }
                }
            }
            CritterState::Flee => {
                c.burrow_depth = lerp(c.burrow_depth, 0.0, (dt * 7.0).clamp(0.0, 1.0));
                if c.zig_timer <= 0.0 {
                    c.zig_dir = -c.zig_dir;
                    c.zig_timer = 0.22 + next_rand(rng) * 0.16;
                    let base = (c.burrow_pos - c.pos).normalize_or(away_from_player) * 0.55
                        + away_from_player * 0.45;
                    let base_n = base.normalize_or(Vec2::NEG_Y);
                    let perp = Vec2::new(-base_n.y, base_n.x) * c.zig_dir * 0.42;
                    c.vel = (base_n + perp).normalize_or(base_n) * 38.0;
                    c.crab_puff = 0.18;
                }
                if let Some(away_w) = surf_away {
                    c.vel = (c.vel.normalize_or(away_w) * 0.65 + away_w * 0.35)
                        .normalize_or(away_w)
                        * 38.0;
                }
                let step_p = c.pos + c.vel * dt;
                if is_sand_tile(sim, step_p.x.round() as i32, step_p.y.round() as i32) {
                    c.pos = step_p;
                } else {
                    let back = (c.burrow_pos - c.pos).normalize_or(Vec2::NEG_Y);
                    c.vel = back * 26.0;
                    c.timer = c.timer.min(0.45);
                }
                if (c.pos - c.burrow_pos).length() < 7.0 && player_present && p_dist < 56.0 {
                    c.pos = c.burrow_pos;
                    c.state = CritterState::Burrow;
                    c.timer = 2.8 + next_rand(rng) * 2.2;
                    c.crab_puff = 0.45;
                    c.vel = Vec2::ZERO;
                } else if c.timer <= 0.0 {
                    c.state = CritterState::Idle;
                    c.vel = Vec2::ZERO;
                    c.timer = 0.9 + next_rand(rng) * 1.4;
                }
            }
            CritterState::Forage => {
                c.burrow_depth = lerp(c.burrow_depth, 0.0, (dt * 6.0).clamp(0.0, 1.0));
                if c.zig_timer <= 0.0 {
                    if c.vel.length_squared() > 1.0 {
                        c.vel = Vec2::ZERO;
                        c.zig_timer = 0.45 + next_rand(rng) * 0.65;
                    } else {
                        let side = if next_rand(rng) < 0.35 {
                            -c.zig_dir
                        } else {
                            c.zig_dir
                        };
                        c.zig_dir = side;
                        let mut dir =
                            Vec2::new(side, (next_rand(rng) - 0.5) * 0.55).normalize_or(Vec2::X);
                        if let Some(away_w) = surf_away {
                            dir = (dir * 0.55 + away_w * 0.45).normalize_or(away_w);
                        } else if (c.pos - c.burrow_pos).length() > 42.0 {
                            dir = (c.burrow_pos - c.pos).normalize_or(dir);
                        }
                        if let Some(sa) = social_away {
                            dir = (dir * 0.4 + sa * 0.6).normalize_or(sa);
                        }
                        c.vel = dir * 10.5;
                        c.zig_timer = 0.30 + next_rand(rng) * 0.35;
                    }
                }
                if c.vel.length_squared() > 0.1 {
                    let step_p = c.pos + c.vel * dt;
                    if is_sand_tile(sim, step_p.x.round() as i32, step_p.y.round() as i32) {
                        c.pos = step_p;
                    } else {
                        c.vel = -c.vel;
                        c.zig_dir = -c.zig_dir;
                    }
                }
                if c.timer <= 0.0 {
                    c.state = if next_rand(rng) < 0.52 {
                        CritterState::Move
                    } else {
                        CritterState::Idle
                    };
                    c.vel = Vec2::ZERO;
                    c.timer = if c.state == CritterState::Move {
                        0.55 + next_rand(rng) * 0.55
                    } else {
                        0.9 + next_rand(rng) * 1.8
                    };
                    if c.state == CritterState::Move {
                        let mut d = Vec2::new(c.zig_dir, (next_rand(rng) - 0.5) * 0.42)
                            .normalize_or(Vec2::X);
                        if let Some(away_w) = surf_away {
                            d = (d * 0.5 + away_w * 0.5).normalize_or(away_w);
                        } else if (c.pos - c.burrow_pos).length() > 38.0 {
                            d = (c.burrow_pos - c.pos).normalize_or(d);
                        }
                        c.vel = d * 21.0;
                    }
                }
            }
            CritterState::Move => {
                c.burrow_depth = lerp(c.burrow_depth, 0.0, (dt * 6.0).clamp(0.0, 1.0));
                if let Some(away_w) = surf_away {
                    c.vel = (c.vel.normalize_or(away_w) * 0.6 + away_w * 0.4)
                        .normalize_or(away_w)
                        * 21.0;
                }
                let step_p = c.pos + c.vel * dt;
                if is_sand_tile(sim, step_p.x.round() as i32, step_p.y.round() as i32) {
                    c.pos = step_p;
                } else {
                    c.vel = (c.burrow_pos - c.pos).normalize_or(-c.vel.normalize_or(Vec2::X))
                        * 18.0;
                    c.timer = c.timer.min(0.45);
                }
                if c.timer <= 0.0 {
                    c.state = if next_rand(rng) < 0.65 {
                        CritterState::Forage
                    } else {
                        CritterState::Idle
                    };
                    c.vel = Vec2::ZERO;
                    c.timer = 1.4 + next_rand(rng) * 2.2;
                }
            }
            _ => {
                c.burrow_depth = lerp(c.burrow_depth, 0.0, (dt * 6.0).clamp(0.0, 1.0));
                if let Some(away_w) = surf_away {
                    c.state = CritterState::Move;
                    c.vel = away_w * 18.0;
                    c.timer = 0.42;
                } else if c.timer <= 0.0 {
                    let roll = next_rand(rng);
                    if roll < 0.62 {
                        c.state = CritterState::Forage;
                        c.timer = 1.8 + next_rand(rng) * 2.6;
                        c.zig_timer = 0.25;
                    } else {
                        c.zig_dir = if next_rand(rng) < 0.5 { -1.0 } else { 1.0 };
                        let mut d = Vec2::new(c.zig_dir, (next_rand(rng) - 0.5) * 0.45)
                            .normalize_or(Vec2::X);
                        if (c.pos - c.burrow_pos).length() > 36.0 {
                            d = (c.burrow_pos - c.pos).normalize_or(d);
                        }
                        c.state = CritterState::Move;
                        c.vel = d * 20.0;
                        c.timer = 0.45 + next_rand(rng) * 0.55;
                    }
                }
            }
        }

        if !is_sand_tile(sim, c.pos.x.round() as i32, c.pos.y.round() as i32)
            && is_sand_tile(
                sim,
                c.burrow_pos.x.round() as i32,
                c.burrow_pos.y.round() as i32,
            )
        {
            c.pos = c.burrow_pos;
            c.vel = Vec2::ZERO;
        }
    }

    fn launch_frog_hop(
        c: &mut Critter,
        sim: &WaterSim,
        dir: Vec2,
        dist: f32,
        height: f32,
        rng: &mut u64,
    ) {
        let mut end = c.pos + dir * dist;
        end.x = end.x.clamp(24.0, (VIEW_WIDTH - 24) as f32);
        end.y = end.y.clamp(24.0, (VIEW_HEIGHT - 24) as f32);
        let ix = end.x.round() as i32;
        let iy = end.y.round() as i32;
        if !sim.in_view_bounds(ix, iy) || sim.view_solid[sim.vidx(ix as usize, iy as usize)] {
            end = c.home;
        }
        c.hop_start = c.pos;
        c.hop_end = end;
        c.hop_height = height;
        c.hop_duration = 0.36 + next_rand(rng) * 0.14;
        c.timer = c.hop_duration;
        c.heading = (end - c.pos).y.atan2((end - c.pos).x);
        c.state = CritterState::Hop;
        c.startle_cd = 1.4;
    }
}

fn setup_critters(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    sim: Res<WaterSim>,
    canvas_q: Query<Entity, With<WaterCanvasSprite>>,
) {
    let image_handle = images.add(make_critters_image());
    let world = CritterWorld::spawn_default(&sim, image_handle.clone());
    if let Ok(canvas) = canvas_q.single() {
        commands.entity(canvas).with_children(|parent| {
            parent.spawn((
                CrittersCanvasSprite,
                Sprite::from_image(image_handle),
                Transform::from_xyz(0.0, 0.0, CRITTERS_CANVAS_Z),
            ));
        });
    }
    commands.insert_resource(world);
}

fn step_critters_system(
    time: Res<Time<Fixed>>,
    mut sim: ResMut<WaterSim>,
    char_refl: Res<CharReflectionUniform>,
    mut startle_q: ResMut<FishStartleQueue>,
    world: Option<ResMut<CritterWorld>>,
) {
    let Some(mut world) = world else { return };
    if world.scene_revision != sim.scene_revision {
        let img = world.image_handle.clone();
        *world = CritterWorld::spawn_default(&sim, img);
    }
    let dt = time.delta_secs().min(1.0 / SIM_FIXED_HZ as f32 * 2.0);
    let player_pos = Vec2::new(char_refl.view_x, char_refl.view_y);
    let player_wading = char_refl.wading;
    let startles = startle_q.events.clone();
    let mut frog_splashes = Vec::new();
    world.step(
        dt,
        &mut sim,
        player_pos,
        player_wading,
        &startles,
        &mut frog_splashes,
    );
    startle_q.events.extend(frog_splashes);
}

// ============================================================================
// CRISP PIXEL-ART CRITTERS RASTERIZER
// ============================================================================

fn render_critters_layer(world: Option<Res<CritterWorld>>, mut images: ResMut<Assets<Image>>) {
    let Some(world) = world else { return };
    let Some(mut img) = images.get_mut(&world.image_handle) else {
        return;
    };
    let Some(rgba) = img.data.as_mut() else {
        return;
    };
    render_critters_into_buffer(rgba, &world);
}

/// Render a single critter onto a transparent `canvas_w × canvas_h` RGBA buffer using
/// the project's own `critters.rs` pixel drawers.
pub fn render_critter_sprite(
    kind: CritterKind,
    variant: u8,
    heading: f32,
    anim_phase: f32,
    croak: bool,
    canvas_w: usize,
    canvas_h: usize,
) -> Vec<u8> {
    let mut rgba = vec![0u8; canvas_w * canvas_h * 4];
    let set_px = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x < 0 || y < 0 || (x as usize) >= canvas_w || (y as usize) >= canvas_h {
            return;
        }
        let off = (y as usize * canvas_w + x as usize) * 4;
        if c[3] == 255 || buf[off + 3] == 0 {
            buf[off..off + 4].copy_from_slice(&c);
        } else {
            let a = c[3] as f32 / 255.0;
            buf[off] = (buf[off] as f32 * (1.0 - a) + c[0] as f32 * a).round() as u8;
            buf[off + 1] = (buf[off + 1] as f32 * (1.0 - a) + c[1] as f32 * a).round() as u8;
            buf[off + 2] = (buf[off + 2] as f32 * (1.0 - a) + c[2] as f32 * a).round() as u8;
            buf[off + 3] = buf[off + 3].max(c[3]);
        }
    };
    let cx = (canvas_w / 2) as f32;
    let cy = (canvas_h / 2) as f32;
    let c = Critter {
        kind,
        state: if croak {
            CritterState::Croak
        } else if kind == CritterKind::Dragonfly {
            CritterState::Hover
        } else {
            CritterState::Idle
        },
        variant,
        pos: Vec2::new(cx, cy),
        home: Vec2::new(cx, cy),
        burrow_pos: Vec2::new(cx, cy),
        vel: Vec2::new(heading.cos() * 4.0, heading.sin() * 4.0),
        target: Vec2::new(cx, cy),
        heading,
        timer: 1.0,
        anim_phase,
        hop_height: 0.0,
        hop_duration: 0.3,
        hop_start: Vec2::new(cx, cy),
        hop_end: Vec2::new(cx, cy),
        altitude: if kind == CritterKind::Dragonfly { 8.0 } else { 0.0 },
        submerge: 0.0,
        croak_timer: if croak { 0.25 } else { 0.0 },
        burrow_depth: 0.0,
        crab_peck: 0.0,
        crab_puff: 0.0,
        zig_dir: 1.0,
        zig_timer: 1.0,
        ripple_cd: 0.5,
        startle_cd: 0.0,
    };
    match kind {
        CritterKind::Frog => draw_frog(&mut rgba, &c, &set_px),
        CritterKind::Turtle => draw_turtle(&mut rgba, &c, &set_px),
        CritterKind::Strider => draw_strider(&mut rgba, &c, &set_px),
        CritterKind::Crab => draw_crab(&mut rgba, &c, &set_px),
        CritterKind::Dragonfly => draw_dragonfly(&mut rgba, &c, &set_px),
    }
    rgba
}

pub fn render_critters_into_buffer(rgba: &mut [u8], world: &CritterWorld) {
    rgba.fill(0);

    let set_px = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x < 0 || y < 0 || (x as usize) >= VIEW_WIDTH || (y as usize) >= VIEW_HEIGHT {
            return;
        }
        let off = (y as usize * VIEW_WIDTH + x as usize) * 4;
        if c[3] == 255 || buf[off + 3] == 0 {
            buf[off..off + 4].copy_from_slice(&c);
        } else {
            let a = c[3] as f32 / 255.0;
            buf[off] = (buf[off] as f32 * (1.0 - a) + c[0] as f32 * a).round() as u8;
            buf[off + 1] = (buf[off + 1] as f32 * (1.0 - a) + c[1] as f32 * a).round() as u8;
            buf[off + 2] = (buf[off + 2] as f32 * (1.0 - a) + c[2] as f32 * a).round() as u8;
            buf[off + 3] = buf[off + 3].max(c[3]);
        }
    };

    // Pass 1: Surface / amphibious critters (Turtles -> Crabs -> Striders -> Frogs)
    for c in &world.critters {
        if c.kind == CritterKind::Dragonfly {
            continue;
        }
        match c.kind {
            CritterKind::Turtle => draw_turtle(rgba, c, &set_px),
            CritterKind::Crab => draw_crab(rgba, c, &set_px),
            CritterKind::Strider => draw_strider(rgba, c, &set_px),
            CritterKind::Frog => draw_frog(rgba, c, &set_px),
            CritterKind::Dragonfly => {}
        }
    }

    // Pass 2: Airborne dragonflies (shadow below, jewel body & veined wings above)
    for c in &world.critters {
        if c.kind == CritterKind::Dragonfly {
            draw_dragonfly(rgba, c, &set_px);
        }
    }
}

fn draw_frog<F: Fn(&mut [u8], i32, i32, [u8; 4])>(rgba: &mut [u8], c: &Critter, set_px: &F) {
    let gx = c.pos.x.round() as i32;
    let gy = c.pos.y.round() as i32;
    let fy = gy - c.altitude.round() as i32;
    let bullfrog = c.variant == 2;

    // Grounded soft shadow on lily pad / water (shrinks as frog leaps higher)
    let sh_a = (118.0 - c.altitude * 5.2).clamp(38.0, 118.0) as u8;
    let sh_r = if c.altitude > 4.0 { 1 } else { 3 };
    for dx in -sh_r..=sh_r {
        set_px(rgba, gx + dx, gy + 2, [12, 30, 38, sh_a]);
    }
    if sh_r >= 2 {
        for dx in -1..=1 {
            set_px(rgba, gx + dx, gy + 3, [12, 30, 38, (sh_a / 2).max(20)]);
        }
    }

    let (outline, dark, mid, hi, spot, belly, eye_ring) = match c.variant {
        0 => (
            [20, 56, 30, 255],
            [42, 114, 54, 255],
            [82, 184, 78, 255],
            [158, 232, 108, 255],
            [52, 134, 58, 255],
            [248, 240, 202, 255],
            [252, 218, 86, 255],
        ),
        1 => (
            [24, 62, 42, 255],
            [50, 124, 78, 255],
            [98, 202, 132, 255],
            [184, 244, 166, 255],
            [58, 148, 92, 255],
            [254, 236, 188, 255],
            [255, 204, 96, 255],
        ),
        _ => (
            [22, 38, 24, 255],
            [48, 72, 40, 255],
            [86, 118, 62, 255],
            [138, 170, 88, 255],
            [54, 74, 42, 255],
            [220, 208, 154, 255],
            [236, 196, 82, 255],
        ),
    };

    let dir_x = if c.heading.cos() >= 0.0 { 1 } else { -1 };
    let hopping = matches!(c.state, CritterState::Hop | CritterState::Swim);
    let breath = if (c.anim_phase.sin() > 0.55) && !hopping {
        1
    } else {
        0
    };

    // Articulated hind legs (folded thighs when perched, kicked back with webbed toes on leap/swim)
    if hopping {
        let kick = if c.state == CritterState::Swim && c.anim_phase.sin() > 0.0 {
            1
        } else {
            0
        };
        set_px(rgba, gx - dir_x * 2, fy + 1 + kick, dark);
        set_px(rgba, gx - dir_x * 3, fy + 1 + kick, mid);
        set_px(rgba, gx - dir_x * 3, fy + 2 + kick, outline);
        set_px(rgba, gx - dir_x * 4, fy + 2 + kick, dark);
        set_px(rgba, gx - dir_x * 4, fy + 3 + kick, hi);
        set_px(rgba, gx - dir_x * 1, fy + 2 + kick, dark);
    } else {
        for side in [-1, 1] {
            let hx = gx + side * 3;
            set_px(rgba, hx, fy, outline);
            set_px(rgba, hx, fy + 1, dark);
            set_px(rgba, gx + side * 2, fy, mid);
            set_px(rgba, gx + side * 2, fy + 1, dark);
            set_px(rgba, gx + side * 2, fy + 2, outline);
            set_px(rgba, gx + side * 3, fy + 2, mid);
        }
        set_px(rgba, gx - 1, fy + 2, dark);
        set_px(rgba, gx + 1, fy + 2, dark);
    }

    // Crisp outlined rounded torso
    let rx: i32 = if bullfrog { 3 } else { 2 };
    for dy in -1..=1 {
        for dx in -rx..=rx {
            if dy == -1 && dx.abs() == rx {
                continue;
            }
            let col = if dy == -1 && dx == 0 {
                hi
            } else if dy == -1 {
                mid
            } else if dy == 0 && dx == 0 {
                hi
            } else if dy == 0 && dx.abs() == 1 {
                spot
            } else if dy == 1 {
                dark
            } else {
                mid
            };
            set_px(rgba, gx + dx, fy + dy, col);
        }
    }
    set_px(rgba, gx - 1, fy + 2, outline);
    set_px(rgba, gx, fy + 2, outline);
    set_px(rgba, gx + 1, fy + 2, outline);
    set_px(rgba, gx, fy - 2, outline);
    set_px(rgba, gx, fy - 1, hi);

    // Fixed protruding golden eye turrets with dark pupils & tiny catchlights
    for side in [-1, 1] {
        let ex = gx + side;
        let ey = fy - 2;
        set_px(rgba, ex, ey - 1, outline);
        set_px(rgba, ex + side, ey, outline);
        set_px(rgba, ex, ey, eye_ring);
    }
    set_px(rgba, gx + dir_x, fy - 2, [16, 22, 24, 255]);
    set_px(rgba, gx - dir_x, fy - 2, eye_ring);
    set_px(rgba, gx - dir_x, fy - 3, [252, 254, 242, 180]);

    // Inflated pale throat vocal sac + curved ribbit arcs when croaking
    if c.croak_timer > 0.0 {
        let puff = if c.croak_timer > 0.34 { 1 } else { 0 };
        set_px(rgba, gx + dir_x * 2, fy, belly);
        set_px(rgba, gx + dir_x * 2, fy + 1, belly);
        if puff == 1 {
            set_px(rgba, gx + dir_x * 3, fy, belly);
        }
        let ax = gx + dir_x * (4 + (1 - puff));
        set_px(rgba, ax, fy - 2, [242, 254, 248, 215]);
        set_px(rgba, ax + dir_x, fy - 1, [242, 254, 248, 175]);
        set_px(rgba, ax + dir_x, fy - 3, [242, 254, 248, 145]);
    } else if breath == 1 {
        set_px(rgba, gx + dir_x * 2, fy, belly);
    }
}

fn draw_turtle<F: Fn(&mut [u8], i32, i32, [u8; 4])>(rgba: &mut [u8], c: &Critter, set_px: &F) {
    let cx = c.pos.x.round() as i32;
    let cy = c.pos.y.round() as i32;
    let fwd = Vec2::new(c.heading.cos(), c.heading.sin());
    let right = Vec2::new(-fwd.y, fwd.x);
    let alpha = ((1.0 - c.submerge * 0.48) * 255.0).clamp(110.0, 255.0) as u8;

    let (outline, rim, shell_dark, shell_mid, shell_hi, skin, cheek) = if c.variant == 2 {
        (
            [20, 34, 26, alpha],
            [42, 66, 44, alpha],
            [52, 74, 46, alpha],
            [78, 108, 64, alpha],
            [132, 156, 92, alpha],
            [62, 92, 56, alpha],
            [184, 174, 96, alpha],
        )
    } else if c.variant == 1 {
        (
            [24, 44, 34, alpha],
            [56, 86, 56, alpha],
            [62, 96, 58, alpha],
            [92, 138, 76, alpha],
            [168, 198, 106, alpha],
            [94, 154, 82, alpha],
            [244, 198, 86, alpha],
        )
    } else {
        (
            [26, 48, 36, alpha],
            [58, 92, 56, alpha],
            [64, 102, 56, alpha],
            [94, 144, 72, alpha],
            [182, 208, 108, alpha],
            [98, 160, 84, alpha],
            [236, 126, 92, alpha],
        )
    };

    // Soft underwater drop shadow
    for dy in -3..=4 {
        for dx in -4..=4 {
            if dx * dx + dy * dy <= 17 {
                set_px(
                    rgba,
                    cx + dx + 1,
                    cy + dy + 2,
                    [10, 32, 54, (64.0 * (1.0 - c.submerge * 0.4)) as u8],
                );
            }
        }
    }

    // Subtle crisp water meniscus ring around carapace when swimming shallow
    if c.submerge < 0.35 && matches!(c.state, CritterState::Swim | CritterState::Idle) {
        let rim_a = ((0.35 - c.submerge) * 260.0).clamp(0.0, 95.0) as u8;
        for a in 0..10 {
            let ang = a as f32 * (TAU / 10.0);
            let rx = cx + (ang.cos() * 4.8).round() as i32;
            let ry = cy + (ang.sin() * 3.9).round() as i32;
            set_px(rgba, rx, ry, [216, 248, 246, rim_a]);
        }
    }

    // Tiny pointed tail peeking behind
    let tx = cx - (fwd.x * 4.7).round() as i32;
    let ty = cy - (fwd.y * 4.7).round() as i32;
    set_px(rgba, tx, ty, skin);

    // 4 articulated 2px paddle flippers alternating smoothly
    let stroke = if matches!(c.state, CritterState::Swim | CritterState::Flee) {
        c.anim_phase.sin()
    } else {
        0.0
    };
    for &(ax, sy, phase_s, wide) in &[
        (2.4_f32, 3.6_f32, 1.0_f32, true),
        (2.4, -3.6, -1.0, true),
        (-2.5, 3.3, -1.0, false),
        (-2.5, -3.3, 1.0, false),
    ] {
        let swing = stroke * phase_s * 1.4;
        let p0x = cx + (fwd.x * (ax * 0.65 + swing * 0.4) + right.x * (sy * 0.72)).round() as i32;
        let p0y = cy + (fwd.y * (ax * 0.65 + swing * 0.4) + right.y * (sy * 0.72)).round() as i32;
        let p1x = cx + (fwd.x * (ax + swing) + right.x * sy).round() as i32;
        let p1y = cy + (fwd.y * (ax + swing) + right.y * sy).round() as i32;
        set_px(rgba, p0x, p0y, outline);
        set_px(rgba, p1x, p1y, skin);
        if wide {
            let p2x = cx + (fwd.x * (ax + swing - 0.8) + right.x * (sy * 1.05)).round() as i32;
            let p2y = cy + (fwd.y * (ax + swing - 0.8) + right.y * (sy * 1.05)).round() as i32;
            set_px(rgba, p2x, p2y, outline);
        }
    }

    // Sculpted neck + head with two tiny eyes & warm cheek stripe (retracts on Flee)
    let head_dist = if c.state == CritterState::Flee { 3.4 } else { 5.2 };
    let nx = cx + (fwd.x * (head_dist - 1.1)).round() as i32;
    let ny = cy + (fwd.y * (head_dist - 1.1)).round() as i32;
    let hx = cx + (fwd.x * head_dist).round() as i32;
    let hy = cy + (fwd.y * head_dist).round() as i32;
    set_px(rgba, nx, ny, skin);
    set_px(rgba, hx, hy, skin);
    set_px(rgba, hx + right.x.round() as i32, hy + right.y.round() as i32, cheek);
    set_px(rgba, hx - right.x.round() as i32, hy - right.y.round() as i32, cheek);
    set_px(
        rgba,
        hx + (fwd.x * 0.8 + right.x * 0.5).round() as i32,
        hy + (fwd.y * 0.8 + right.y * 0.5).round() as i32,
        [16, 22, 20, alpha],
    );
    set_px(
        rgba,
        hx + (fwd.x * 0.8 - right.x * 0.5).round() as i32,
        hy + (fwd.y * 0.8 - right.y * 0.5).round() as i32,
        [16, 22, 20, alpha],
    );

    // Domed carapace with crisp scute mosaic tiles & sunlit marginal rim
    for dy in -5..=5 {
        for dx in -5..=5 {
            let along = dx as f32 * fwd.x + dy as f32 * fwd.y;
            let perp = dx as f32 * right.x + dy as f32 * right.y;
            let r2 = (along / 4.2).powi(2) + (perp / 3.4).powi(2);
            if r2 <= 1.0 {
                let col = if r2 > 0.78 {
                    outline
                } else if r2 > 0.58 {
                    if ((along * 1.4).round() as i32 + (perp * 1.4).round() as i32) % 2 == 0 {
                        rim
                    } else {
                        shell_dark
                    }
                } else {
                    let on_seam = (along.abs() - 1.35).abs() < 0.28
                        || (perp.abs() - 1.15).abs() < 0.28;
                    if on_seam {
                        shell_dark
                    } else if (along.abs() < 1.1 && perp < 0.9) || perp < -0.2 {
                        shell_hi
                    } else {
                        shell_mid
                    }
                };
                set_px(rgba, cx + dx, cy + dy, col);
            }
        }
    }
}

fn draw_strider<F: Fn(&mut [u8], i32, i32, [u8; 4])>(rgba: &mut [u8], c: &Critter, set_px: &F) {
    let cx = c.pos.x.round() as i32;
    let cy = c.pos.y.round() as i32;
    let fwd = Vec2::new(c.heading.cos(), c.heading.sin());
    let right = Vec2::new(-fwd.y, fwd.x);
    let bob = if c.state == CritterState::Idle && c.anim_phase.sin() > 0.55 {
        1
    } else {
        0
    };

    // Soft offset shadow directly beneath body on water surface
    set_px(rgba, cx + 1, cy + 2, [10, 32, 48, 72]);
    set_px(
        rgba,
        cx + 1 + fwd.x.round() as i32,
        cy + 2 + fwd.y.round() as i32,
        [10, 32, 48, 52],
    );

    // Subtle V-wake glint trailing during dash glides
    if c.state == CritterState::Dash {
        for side in [-1.0_f32, 1.0] {
            for r in 2..=4 {
                let wx =
                    cx + (-fwd.x * r as f32 + right.x * side * (r as f32 * 0.55)).round() as i32;
                let wy =
                    cy + (-fwd.y * r as f32 + right.y * side * (r as f32 * 0.55)).round() as i32;
                let wa = (140 - r * 26).max(40) as u8;
                set_px(rgba, wx, wy, [224, 250, 252, wa]);
            }
        }
    }

    let dimple_hi = [224, 252, 250, 175];
    let dimple_sh = [16, 46, 62, 105];
    let leg = [34, 52, 66, 230];

    // 2 short tucked front legs
    for side in [-1.0_f32, 1.0] {
        let fx = cx + (fwd.x * 2.4 + right.x * side * 1.4).round() as i32;
        let fy = cy + (fwd.y * 2.4 + right.y * side * 1.4).round() as i32 - bob;
        set_px(rgba, fx, fy, leg);
    }

    // 4 long graceful sweeping skating legs (wide mid pair + trailing hind pair)
    let legs: &[(f32, f32, f32, f32)] = &[
        (0.8, 4.6, 0.6, 2.3),
        (0.8, -4.6, 0.6, -2.3),
        (-3.6, 3.6, -1.7, 1.9),
        (-3.6, -3.6, -1.7, -1.9),
    ];
    for &(ax, sy, mx, my) in legs {
        let fx = cx + (fwd.x * ax + right.x * sy).round() as i32;
        let fy = cy + (fwd.y * ax + right.y * sy).round() as i32;
        set_px(rgba, fx, fy, dimple_hi);
        set_px(rgba, fx, fy + 1, dimple_sh);
        let kx = cx + (fwd.x * mx + right.x * my).round() as i32;
        let ky = cy + (fwd.y * mx + right.y * my).round() as i32 - bob;
        set_px(rgba, kx, ky, leg);
        set_px(rgba, (kx + fx) / 2, (ky + fy) / 2, [56, 78, 92, 190]);
    }

    // Sleek dark-slate thorax/abdomen with iridescent aqua specular glint
    set_px(rgba, cx, cy - bob, [22, 34, 46, 255]);
    set_px(
        rgba,
        cx + fwd.x.round() as i32,
        cy + fwd.y.round() as i32 - bob,
        [168, 224, 232, 255],
    );
    set_px(
        rgba,
        cx + (fwd.x * 2.0).round() as i32,
        cy + (fwd.y * 2.0).round() as i32 - bob,
        [28, 40, 52, 255],
    );
    set_px(
        rgba,
        cx - fwd.x.round() as i32,
        cy - fwd.y.round() as i32 - bob,
        [34, 48, 60, 255],
    );
    set_px(
        rgba,
        cx - (fwd.x * 2.0).round() as i32,
        cy - (fwd.y * 2.0).round() as i32 - bob,
        [52, 74, 86, 240],
    );
}

fn draw_dragonfly<F: Fn(&mut [u8], i32, i32, [u8; 4])>(rgba: &mut [u8], c: &Critter, set_px: &F) {
    let gx = c.pos.x.round() as i32;
    let gy = c.pos.y.round() as i32;
    let alt = c.altitude.round() as i32;
    let fy = gy - alt;
    let fwd = Vec2::new(c.heading.cos(), c.heading.sin());
    let right = Vec2::new(-fwd.y, fwd.x);

    // Altitude-scaled offset ground/water shadow clearly below flying dragonfly
    let sh_a = (84.0 - c.altitude * 2.0).clamp(36.0, 84.0) as u8;
    set_px(rgba, gx + 2, gy + 2, [12, 34, 62, sh_a]);
    set_px(
        rgba,
        gx + 2 + fwd.x.round() as i32,
        gy + 2 + fwd.y.round() as i32,
        [12, 34, 62, (sh_a * 3 / 4).max(24)],
    );
    set_px(
        rgba,
        gx + 2 - fwd.x.round() as i32,
        gy + 2 - fwd.y.round() as i32,
        [12, 34, 62, (sh_a / 2).max(18)],
    );
    if c.altitude < 6.0 {
        set_px(rgba, gx, gy, [236, 254, 255, 165]);
        set_px(rgba, gx + 1, gy, [224, 250, 255, 120]);
        set_px(rgba, gx - 1, gy, [224, 250, 255, 120]);
    }

    let (body_hi, body_mid, body_dark, wing_tint) = match c.variant {
        0 => (
            [114, 246, 255, 255],
            [42, 186, 232, 255],
            [20, 74, 118, 255],
            [236, 254, 255, 200],
        ),
        1 => (
            [255, 228, 102, 255],
            [228, 158, 46, 255],
            [114, 68, 24, 255],
            [255, 248, 222, 195],
        ),
        2 => (
            [255, 124, 108, 255],
            [196, 62, 74, 255],
            [92, 28, 40, 255],
            [255, 236, 236, 195],
        ),
        _ => (
            [138, 242, 148, 255],
            [54, 174, 98, 255],
            [24, 78, 52, 255],
            [234, 255, 240, 195],
        ),
    };

    // 4 distinct translucent veined wings (swept back on Dash, rapid flutter on Hover)
    let is_dash = c.state == CritterState::Dash;
    let wing_flap = if is_dash {
        0.78
    } else if c.anim_phase.sin() >= 0.0 {
        1.0
    } else {
        0.48
    };
    let sweep = if is_dash { -0.55 } else { 0.25 };
    for side in [-1.0_f32, 1.0] {
        for r in 1..=4 {
            let spread = r as f32 * wing_flap;
            let wx =
                gx + (right.x * side * spread + fwd.x * (sweep * r as f32 * 0.28)).round() as i32;
            let wy =
                fy + (right.y * side * spread + fwd.y * (sweep * r as f32 * 0.28)).round() as i32;
            let c_w = if r == 4 {
                [255, 255, 255, 165]
            } else {
                wing_tint
            };
            set_px(rgba, wx, wy, c_w);
        }
        for r in 1..=3 {
            let spread = r as f32 * wing_flap * 0.85;
            let wx2 =
                gx + (right.x * side * spread - fwd.x * (0.95 + r as f32 * 0.25)).round() as i32;
            let wy2 =
                fy + (right.y * side * spread - fwd.y * (0.95 + r as f32 * 0.25)).round() as i32;
            set_px(rgba, wx2, wy2, [wing_tint[0], wing_tint[1], wing_tint[2], 145]);
        }
    }

    // Iridescent thorax + compound-eye head
    set_px(rgba, gx, fy, body_hi);
    let hx = gx + fwd.x.round() as i32;
    let hy = fy + fwd.y.round() as i32;
    set_px(rgba, hx, hy, body_dark);
    set_px(
        rgba,
        hx + (right.x * 0.6).round() as i32,
        hy + (right.y * 0.6).round() as i32,
        [20, 32, 46, 255],
    );
    set_px(
        rgba,
        hx - (right.x * 0.6).round() as i32,
        hy - (right.y * 0.6).round() as i32,
        [20, 32, 46, 255],
    );

    // 5-segment slender banded abdomen with dark tip
    for seg in 1..=5 {
        let tx = gx - (fwd.x * seg as f32).round() as i32;
        let ty = fy - (fwd.y * seg as f32).round() as i32;
        let col = if seg == 5 {
            body_dark
        } else if seg % 2 == 0 {
            body_hi
        } else {
            body_mid
        };
        set_px(rgba, tx, ty, col);
    }
}

fn draw_crab<F: Fn(&mut [u8], i32, i32, [u8; 4])>(rgba: &mut [u8], c: &Critter, set_px: &F) {
    let cx = c.pos.x.round() as i32;
    let cy = c.pos.y.round() as i32;

    // Personal dry-sand burrow crater (visible when near home or burrowed)
    let bx = c.burrow_pos.x.round() as i32;
    let by = c.burrow_pos.y.round() as i32;
    if c.burrow_depth > 0.05 || (c.pos - c.burrow_pos).length() < 16.0 {
        set_px(rgba, bx - 2, by + 1, [238, 224, 186, 145]);
        set_px(rgba, bx + 2, by + 1, [238, 224, 186, 145]);
        set_px(rgba, bx - 1, by + 2, [224, 206, 166, 125]);
        set_px(rgba, bx, by + 2, [224, 206, 166, 125]);
        set_px(rgba, bx + 1, by + 2, [224, 206, 166, 125]);
        for dx in -1..=1 {
            set_px(rgba, bx + dx, by, [92, 68, 44, 185]);
        }
        set_px(rgba, bx - 2, by, [118, 92, 62, 130]);
        set_px(rgba, bx + 2, by, [118, 92, 62, 130]);
        set_px(rgba, bx, by + 1, [66, 48, 30, 195]);
    }

    // Brief sand-grain puff when diving in, popping out, or launching a sprint
    if c.crab_puff > 0.0 {
        let p_a = (c.crab_puff / 0.45 * 220.0).clamp(60.0, 220.0) as u8;
        let lift = if c.crab_puff < 0.2 { -1 } else { 0 };
        set_px(rgba, cx - 3, cy - 1 + lift, [252, 240, 210, p_a]);
        set_px(rgba, cx + 3, cy + lift, [246, 228, 192, p_a]);
        set_px(rgba, cx - 2, cy - 2 + lift, [248, 234, 198, p_a / 2]);
        set_px(rgba, cx + 2, cy - 2 + lift, [248, 234, 198, p_a / 2]);
    }

    // 3 sunlit coastal palettes: Coral Ghost, Warm Amber Shore, Sand-Pearl
    let (outline, shell, hi, mottle, dark, claw_tip) = match c.variant {
        0 => (
            [92, 34, 28, 255],
            [236, 102, 72, 255],
            [255, 184, 136, 255],
            [196, 72, 54, 255],
            [152, 56, 44, 255],
            [255, 222, 192, 255],
        ),
        1 => (
            [88, 50, 30, 255],
            [228, 146, 88, 255],
            [254, 210, 152, 255],
            [184, 106, 58, 255],
            [144, 78, 44, 255],
            [255, 234, 200, 255],
        ),
        _ => (
            [102, 80, 62, 255],
            [234, 192, 156, 255],
            [255, 236, 214, 255],
            [202, 152, 118, 255],
            [156, 114, 88, 255],
            [255, 246, 232, 255],
        ),
    };

    if c.burrow_depth > 0.72 {
        return;
    }
    if c.burrow_depth > 0.25 {
        set_px(rgba, cx - 1, cy, [26, 20, 22, 255]);
        set_px(rgba, cx + 1, cy, [26, 20, 22, 255]);
        set_px(rgba, cx, cy, hi);
        return;
    }

    let bob = if c.state == CritterState::Threat && c.anim_phase.sin() > 0.0 {
        -1
    } else {
        0
    };
    let scuttling = matches!(
        c.state,
        CritterState::Move | CritterState::Flee | CritterState::Forage
    ) && c.vel.length_squared() > 1.0;
    let gait = if scuttling && c.anim_phase.sin() > 0.0 {
        1
    } else {
        0
    };

    // Soft sand shadow
    for dx in -3..=3 {
        set_px(rgba, cx + dx, cy + 2, [92, 72, 48, 92]);
    }

    // 3 articulated bent legs per side with alternating sideways scuttle cycle
    for side in [-1, 1] {
        let g = if side < 0 { gait } else { 1 - gait };
        set_px(rgba, cx + side * 3, cy - 1 + g, dark);
        set_px(rgba, cx + side * 4, cy + g, outline);
        set_px(rgba, cx + side * 3, cy + 1 - g, dark);
        set_px(rgba, cx + side * 4, cy + 1 - g, outline);
        set_px(rgba, cx + side * 3, cy + 2 - g, outline);
    }

    // Crisp outlined rounded carapace dome with dorsal highlight & mottling
    for dx in -2i32..=2 {
        let top_c = if dx.abs() <= 1 { hi } else { shell };
        set_px(rgba, cx + dx, cy - 1 + bob, top_c);
        set_px(
            rgba,
            cx + dx,
            cy + bob,
            if dx == 0 {
                mottle
            } else if dx.abs() == 2 {
                dark
            } else {
                shell
            },
        );
        set_px(
            rgba,
            cx + dx,
            cy + 1 + bob,
            if dx.abs() == 2 { outline } else { dark },
        );
    }
    set_px(rgba, cx - 3, cy + bob, outline);
    set_px(rgba, cx + 3, cy + bob, outline);
    set_px(rgba, cx - 1, cy + 2 + bob, outline);
    set_px(rgba, cx, cy + 2 + bob, outline);
    set_px(rgba, cx + 1, cy + 2 + bob, outline);

    // Expressive hinged pincers reacting cleanly to state
    match c.state {
        CritterState::Threat => {
            let wave = if c.anim_phase.cos() > 0.0 { -1 } else { 0 };
            for side in [-1, 1] {
                set_px(rgba, cx + side * 3, cy - 1 + bob, shell);
                set_px(rgba, cx + side * 3, cy - 2 + bob + wave, hi);
                set_px(rgba, cx + side * 4, cy - 2 + bob + wave, claw_tip);
                set_px(rgba, cx + side * 2, cy - 3 + bob + wave, claw_tip);
            }
        }
        CritterState::Forage => {
            let left_dip = c.crab_peck.sin() > 0.25;
            let right_dip = c.crab_peck.sin() < -0.25;
            let ly = cy + bob + if left_dip { 1 } else { -1 };
            let ry = cy + bob + if right_dip { 1 } else { -1 };
            set_px(rgba, cx - 3, ly, shell);
            set_px(rgba, cx - 3, ly - 1, claw_tip);
            set_px(rgba, cx + 3, ry, shell);
            set_px(rgba, cx + 3, ry - 1, claw_tip);
            if left_dip {
                set_px(rgba, cx - 4, cy + 2, [246, 232, 198, 175]);
            } else if right_dip {
                set_px(rgba, cx + 4, cy + 2, [246, 232, 198, 175]);
            }
        }
        CritterState::Flee => {
            set_px(rgba, cx - 2, cy - 2 + bob, hi);
            set_px(rgba, cx - 3, cy - 2 + bob, claw_tip);
            set_px(rgba, cx + 2, cy - 2 + bob, hi);
            set_px(rgba, cx + 3, cy - 2 + bob, claw_tip);
        }
        _ => {
            set_px(rgba, cx - 2, cy - 2 + bob, shell);
            set_px(rgba, cx - 3, cy - 1 + bob, claw_tip);
            set_px(rgba, cx + 2, cy - 2 + bob, shell);
            set_px(rgba, cx + 3, cy - 1 + bob, claw_tip);
        }
    }

    // Crisp raised eye stalks with dark pupils & tiny catchlight
    set_px(rgba, cx - 1, cy - 2 + bob, [26, 20, 22, 255]);
    set_px(rgba, cx + 1, cy - 2 + bob, [26, 20, 22, 255]);
    set_px(rgba, cx - 1, cy - 1 + bob, hi);
    set_px(rgba, cx + 1, cy - 1 + bob, hi);
}

// ============================================================================
// HEADLESS CRITTERS TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::water::{POND_CX, POND_CY, SIM_HEIGHT, SIM_WIDTH};

    fn test_scene(kind: WaterSceneKind) -> WaterSim {
        WaterSim::new_with_scene(
            kind,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn ocean_stays_free_of_critters() {
        let sim = test_scene(WaterSceneKind::Ocean);
        let world = CritterWorld::spawn_default(&sim, Handle::default());
        assert!(world.critters.is_empty(), "Ocean shot must stay pure open water");
    }

    #[test]
    fn small_bodies_stay_sparse_and_critter_guilds_vary_procedurally() {
        assert_eq!(critter_capacity_for_area(800), (0, 0));
        assert!(critter_capacity_for_area(1_800).0 <= 1);
        assert!(critter_capacity_for_area(5_000).0 <= 3);
        assert!(critter_capacity_for_area(14_000).0 <= 7);

        for kind in [
            WaterSceneKind::Cenote,
            WaterSceneKind::Pond,
            WaterSceneKind::Swamp,
        ] {
            let sim = test_scene(kind);
            let hab = measure_critter_habitat(&sim);
            let (max_c, max_k) = critter_capacity_for_area(hab.open_water_px);
            let mut distinct_guilds = std::collections::HashSet::new();

            for seed in 1u64..=24 {
                let world = CritterWorld::spawn_with_seed(&sim, Handle::default(), seed);
                assert!(
                    !world.critters.is_empty() && world.critters.len() <= max_c,
                    "{kind:?} seed {seed}: {} critters exceeded cap {max_c}",
                    world.critters.len()
                );
                let mut mask = 0u8;
                for c in &world.critters {
                    mask |= 1u8 << (c.kind as u8);
                    assert_ne!(c.kind, CritterKind::Crab, "no crabs in {kind:?}");
                }
                assert!(
                    mask.count_ones() as usize <= max_k && mask.count_ones() < 4,
                    "{kind:?} seed {seed}: expected subset (<= {max_k} and < 4), got {}",
                    mask.count_ones()
                );
                distinct_guilds.insert(mask);
            }
            assert!(
                distinct_guilds.len() >= 3,
                "{kind:?}: expected procedural critter guild variety across seeds, got {}",
                distinct_guilds.len()
            );

            let world = CritterWorld::spawn_default(&sim, Handle::default());
            let mut buf = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
            render_critters_into_buffer(&mut buf, &world);
            let px = buf.chunks_exact(4).filter(|p| p[3] > 0).count();
            assert!(
                px > 90,
                "expected crisp rendered critter pixels in {kind:?}, got {px}"
            );
        }
    }

    #[test]
    fn beach_spawns_sand_crabs_with_dry_burrows_and_river_stays_sparse() {
        let beach = test_scene(WaterSceneKind::Beach);
        let bw = CritterWorld::spawn_default(&beach, Handle::default());
        assert!(
            !bw.critters.is_empty()
                && bw.critters.len() <= 4
                && bw.critters.iter().all(|c| c.kind == CritterKind::Crab),
            "expected 2..=4 sand crabs on Beach, got {}",
            bw.critters.len()
        );
        for c in &bw.critters {
            let k = beach.view_kinds[beach.vidx(c.pos.x.round() as usize, c.pos.y.round() as usize)];
            assert!(
                matches!(k, TileKind::DrySand | TileKind::WetSand),
                "crab spawned off sand on {:?}",
                k
            );
            let bk = beach.view_kinds
                [beach.vidx(c.burrow_pos.x.round() as usize, c.burrow_pos.y.round() as usize)];
            assert!(
                matches!(bk, TileKind::DrySand | TileKind::WetSand),
                "crab burrow off sand on {:?}",
                bk
            );
        }

        let river = test_scene(WaterSceneKind::River);
        let rw = CritterWorld::spawn_default(&river, Handle::default());
        assert!(
            rw.critters
                .iter()
                .all(|c| matches!(c.kind, CritterKind::Strider | CritterKind::Dragonfly)),
            "expected only striders & dragonflies on River"
        );
        assert!(
            !rw.critters.is_empty() && rw.critters.len() <= 4,
            "expected sparse River critters (1..=4), got {}",
            rw.critters.len()
        );
    }

    #[test]
    fn crab_threat_flee_and_burrow_lifecycle_stays_on_sand() {
        let mut sim = test_scene(WaterSceneKind::Beach);
        let mut world = CritterWorld::spawn_default(&sim, Handle::default());
        let crab_pos = world.critters[0].pos;
        let crab_burrow = world.critters[0].burrow_pos;
        world.critters[0].state = CritterState::Forage;
        world.critters[0].startle_cd = 0.0;
        world.critters[0].timer = 5.0;

        let mut fish_startles = Vec::new();
        world.step(
            1.0 / 60.0,
            &mut sim,
            crab_pos + Vec2::new(38.0, 0.0),
            false,
            &[],
            &mut fish_startles,
        );
        assert_eq!(
            world.critters[0].state,
            CritterState::Threat,
            "expected crab to raise pincers in Threat stance at mid-range"
        );

        world.critters[0].startle_cd = 0.0;
        world.step(
            1.0 / 60.0,
            &mut sim,
            crab_pos + Vec2::new(23.0, 0.0),
            false,
            &[],
            &mut fish_startles,
        );
        assert_eq!(
            world.critters[0].state,
            CritterState::Flee,
            "expected crab to flee sideways when player pushes closer"
        );

        world.critters[0].pos = crab_burrow;
        world.critters[0].startle_cd = 0.0;
        world.step(
            1.0 / 60.0,
            &mut sim,
            crab_burrow + Vec2::new(12.0, 0.0),
            false,
            &[],
            &mut fish_startles,
        );
        assert_eq!(
            world.critters[0].state,
            CritterState::Burrow,
            "expected cornered crab to dive into burrow"
        );
        for _ in 0..30 {
            world.step(
                1.0 / 60.0,
                &mut sim,
                crab_burrow + Vec2::new(12.0, 0.0),
                false,
                &[],
                &mut fish_startles,
            );
        }
        assert!(
            world.critters[0].burrow_depth > 0.7,
            "expected crab to tuck into sand crater, depth={}",
            world.critters[0].burrow_depth
        );

        assert!(fish_startles.is_empty());
        for c in &world.critters {
            let k = sim.view_kinds[sim.vidx(c.pos.x.round() as usize, c.pos.y.round() as usize)];
            assert!(
                matches!(k, TileKind::DrySand | TileKind::WetSand),
                "crab stepped off sand onto {:?}",
                k
            );
        }
    }

    #[test]
    fn startled_frog_launches_parabolic_hop_and_splashes_when_landing_in_water() {
        let mut sim = test_scene(WaterSceneKind::Pond);
        let mut world = CritterWorld::spawn_default(&sim, Handle::default());
        let test_frog = make_critter(
            CritterKind::Frog,
            Vec2::new(POND_CX, POND_CY),
            Vec2::new(POND_CX, POND_CY),
            0,
            0.0,
            &mut world.rng_state,
        );
        world.critters.push(test_frog);
        let frog_idx = world.critters.len() - 1;
        world.critters[frog_idx].state = CritterState::Idle;
        world.critters[frog_idx].timer = 5.0;

        let mut fish_startles = Vec::new();
        world.step(
            1.0 / 60.0,
            &mut sim,
            Vec2::new(POND_CX - 14.0, POND_CY),
            true,
            &[],
            &mut fish_startles,
        );
        assert_eq!(
            world.critters[frog_idx].state,
            CritterState::Hop,
            "frog should leap away when startled"
        );

        let mut saw_airborne = false;
        for _ in 0..45 {
            world.step(
                1.0 / 60.0,
                &mut sim,
                Vec2::ZERO,
                false,
                &[],
                &mut fish_startles,
            );
            if world.critters[frog_idx].altitude > 4.0 {
                saw_airborne = true;
            }
        }
        assert!(saw_airborne, "expected frog hop arc to rise above water");
        assert!(
            !fish_startles.is_empty(),
            "expected frog landing in open water to emit a fish startle splash"
        );
    }
}
