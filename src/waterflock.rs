use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::water::{
    CharReflectionUniform, FishStartleQueue, PERSPECTIVE_Y_SCALE, SIM_FIXED_HZ, TileKind,
    VIEW_HEIGHT, VIEW_WIDTH, WATERFALL_BOT_Y, WATERFALL_X, WaterCanvasSprite, WaterSceneKind,
    WaterSim,
};

// ============================================================================
// NATURAL POND FISH SIMULATION & ARTICULATED PIXEL-ART RENDERER
//
// Strictly pixel-locked `ImageFilterMode::Nearest` rendering on the 480×270
// virtual canvas. Fish integrate a continuous speed-coupled travelling wave
// along a turn-curved spine, react to bathymetry gradients / lily pads / cast
// shadows / waterfall plunge currents, display scene-authentic palettes with
// depth-based water absorption, and cycle through lifelike behavioral states.
// ============================================================================

const FISH_CANVAS_Z: f32 = 0.5;
const TAU: f32 = std::f32::consts::TAU;
const PI: f32 = std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FishSpecies {
    /// Solitary / loosely wandering ornamental koi cruising distinct coves.
    ShallowKoi,
    /// Small cohesive group of sunlit minnows darting along a shelf edge.
    Minnow,
    /// Calm deep-water fish drifting lazily through the deepest basin heart.
    DeepKoi,
    /// Chubby ornamental veil-tail goldfish / sunfish with billowing flowing double tail.
    Fantail,
    /// Slender whiskered bottom-dweller (loach / bog catfish) hugging sand & stones.
    Loach,
    /// Long serpentine ribbon eel swimming with a full-body anguilliform wave.
    Eel,
    /// Tiny dark comma-shaped tadpole wriggling in warm lily-pad shallows.
    Tadpole,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FishState {
    /// Serene cove wandering with burst-and-glide swimming cadence.
    Cruise,
    /// Station-keeping / basking in dappled water with gently sculling fins.
    Hover,
    /// Tucking near or partially underneath a floating lily pad / shade edge.
    Shelter,
    /// Bold koi cautiously peeking toward a still, non-threatening wading player.
    Curious,
    /// Shallow koi rising briefly right beneath the surface to kiss a ripple ring.
    SurfaceRise,
    /// Crisp C-start escape burst away from splashes or moving threats.
    Flee,
}

#[derive(Clone, Copy, Debug)]
pub struct FishBoid {
    pub pos: Vec2,
    pub vel: Vec2,
    /// Soft personal territory anchor (spread around the whole lagoon so fish never clump!).
    pub home: Vec2,
    pub species: FishSpecies,
    pub variant: u8,
    /// Static phase offset / seed retained for deterministic variation.
    pub phase: f32,
    /// Timer until next gentle wandering heading update.
    pub turn_timer: f32,
    /// Remaining hover/rest time (kept synced with `state` for clarity & inspection).
    pub hover_timer: f32,
    pub target_dir: Vec2,
    /// Remaining panic/flee duration (read by `particles.rs::track_fish_fx` for splashes).
    pub panic_timer: f32,
    pub ripple_cooldown: f32,
    pub length_px: f32,

    // --- Articulated kinematics & behavioral state ---
    pub state: FishState,
    pub state_timer: f32,
    /// Continuously integrated swim-cycle phase (never jumps across speed changes).
    pub swim_phase: f32,
    /// Smooth nose-forward heading angle (radians, world/view space).
    pub heading: f32,
    /// Smoothed signed angular velocity (rad/s) driving graceful C-bend body curvature.
    pub turn_rate: f32,
    /// Burst-and-glide cycle phase in `0..1`.
    pub glide_phase: f32,
    /// Smoothed pectoral fin flare (`0` = sleek tucked dart, `1` = wide calming fan).
    pub fin_flare: f32,
    /// Vertical position in the water column (`0` = surface skim, `1` = near bed).
    pub z_depth: f32,
    pub target_z: f32,
    /// Staggered alarm delay (>0 counts down then triggers a schooling startle).
    pub alarm_delay: f32,
    pub alarm_dir: Vec2,
    pub surface_cooldown: f32,
    pub shelter_target: Option<Vec2>,
    /// Individual personality trait (`0` = shy, `1` = bold/curious).
    pub boldness: f32,
    /// Per-fish deterministic seed for organic koi/scale patterns.
    pub pattern_seed: u32,
    /// Internal flag so a SurfaceRise emits one crisp crest ripple near its apex.
    surface_rippled: bool,
}

impl FishBoid {
    #[allow(clippy::too_many_arguments)]
    fn new(
        pos: Vec2,
        vel: Vec2,
        home: Vec2,
        species: FishSpecies,
        variant: u8,
        phase: f32,
        turn_timer: f32,
        hover_timer: f32,
        target_dir: Vec2,
        ripple_cooldown: f32,
        length_px: f32,
        boldness: f32,
        pattern_seed: u32,
        rng: &mut u64,
    ) -> Self {
        let heading = target_dir.y.atan2(target_dir.x);
        let base_z = match species {
            FishSpecies::ShallowKoi => 0.22 + next_rand(rng) * 0.22,
            FishSpecies::Minnow => 0.16 + next_rand(rng) * 0.18,
            FishSpecies::DeepKoi => 0.58 + next_rand(rng) * 0.22,
            FishSpecies::Fantail => 0.20 + next_rand(rng) * 0.18,
            FishSpecies::Loach => 0.84 + next_rand(rng) * 0.12,
            FishSpecies::Eel => 0.52 + next_rand(rng) * 0.24,
            FishSpecies::Tadpole => 0.08 + next_rand(rng) * 0.14,
        };
        let state = if hover_timer > 0.0 {
            FishState::Hover
        } else {
            FishState::Cruise
        };
        Self {
            pos,
            vel,
            home,
            species,
            variant,
            phase,
            turn_timer,
            hover_timer,
            target_dir,
            panic_timer: 0.0,
            ripple_cooldown,
            length_px,
            state,
            state_timer: if hover_timer > 0.0 {
                hover_timer
            } else {
                2.0 + next_rand(rng) * 3.0
            },
            swim_phase: phase,
            heading,
            turn_rate: 0.0,
            glide_phase: next_rand(rng),
            fin_flare: if hover_timer > 0.0 { 0.85 } else { 0.45 },
            z_depth: base_z,
            target_z: base_z,
            alarm_delay: 0.0,
            alarm_dir: Vec2::ZERO,
            surface_cooldown: 4.0 + next_rand(rng) * 7.0,
            shelter_target: None,
            boldness: boldness.clamp(0.0, 1.0),
            pattern_seed,
            surface_rippled: false,
        }
    }
}

#[derive(Resource)]
pub struct FishSchool {
    pub scene_revision: u64,
    pub scene_kind: WaterSceneKind,
    pub fish: Vec<FishBoid>,
    pub elapsed: f32,
    pub rng_state: u64,
    pub image_handle: Handle<Image>,
    /// Last seen player position & stillness duration for Curious vs Flee responses.
    pub prev_player_pos: Vec2,
    pub player_still_time: f32,
    /// Pre-sampled valid water points right adjacent to `TileKind::LilyPad` clusters.
    pub lily_spots: Vec<Vec2>,
}

#[derive(Component)]
pub struct FishCanvasSprite;

pub struct FishPlugin;

impl Plugin for FishPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, setup_fish_school)
            .add_systems(FixedUpdate, step_fish_simulation)
            .add_systems(Update, render_fish_pixel_layer);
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
fn next_u32(rng: &mut u64) -> u32 {
    let _ = next_rand(rng);
    (*rng >> 32) as u32
}

#[inline]
fn hash_u32(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

#[inline]
fn wrap_angle(a: f32) -> f32 {
    let mut r = (a + PI) % TAU;
    if r < 0.0 {
        r += TAU;
    }
    r - PI
}

#[inline]
fn rot_vec(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn make_fish_image() -> Image {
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
        label: Some("fish_layer_nearest".into()),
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

/// Scans `WaterSim` once per scene load to find water-edge shelter spots near floating lily pads.
fn collect_lily_spots(sim: &WaterSim) -> Vec<Vec2> {
    let mut spots = Vec::new();
    let step = 8usize;
    let min_sep_sq = 18.0 * 18.0;
    for y in (step..sim.view_h.saturating_sub(step)).step_by(step) {
        for x in (step..sim.view_w.saturating_sub(step)).step_by(step) {
            let idx = sim.vidx(x, y);
            if sim.view_kinds[idx] != TileKind::LilyPad {
                continue;
            }
            let d = sim.view_depth[idx];
            if !(0.10..=0.58).contains(&d) {
                continue;
            }
            let p = Vec2::new(x as f32, y as f32);
            if spots
                .iter()
                .all(|q: &Vec2| (*q - p).length_squared() >= min_sep_sq)
            {
                spots.push(p);
            }
        }
    }
    spots
}

/// Measured habitat profile of a `WaterSim` canvas used for procedural, area-scaled fish spawning.
pub struct WaterHabitat {
    pub open_water_px: usize,
    pub shallow_px: usize,
    pub deep_px: usize,
    pub lily_pad_px: usize,
    shallow_pts: Vec<Vec2>,
    mid_pts: Vec<Vec2>,
    deep_pts: Vec<Vec2>,
    shelf_pts: Vec<Vec2>,
    lily_adj_pts: Vec<Vec2>,
    open_pts: Vec<Vec2>,
    pub geometry_hash: u64,
}

pub fn measure_water_habitat(sim: &WaterSim) -> WaterHabitat {
    let mut open_water_px = 0usize;
    let mut shallow_px = 0usize;
    let mut deep_px = 0usize;
    let mut lily_pad_px = 0usize;

    let mut shallow_pts = Vec::new();
    let mut mid_pts = Vec::new();
    let mut deep_pts = Vec::new();
    let mut shelf_pts = Vec::new();
    let mut lily_adj_pts = Vec::new();
    let mut open_pts = Vec::new();

    // Stride-2 area scan (~32k checks max, <0.2ms). Each hit represents ~4 canvas pixels.
    let stride = 2usize;
    let weight = stride * stride;
    let mut hash = 0x9E37_79B9_7F4A_7C15_u64 ^ ((sim.scene_kind as u64).wrapping_mul(0xBF58_476D));

    let is_near_kind = |x: usize, y: usize, target: TileKind, radius: i32| -> bool {
        let mut dy = -radius;
        while dy <= radius {
            let mut dx = -radius;
            while dx <= radius {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if sim.in_view_bounds(nx, ny)
                    && sim.view_kinds[sim.vidx(nx as usize, ny as usize)] == target
                {
                    return true;
                }
                dx += 3;
            }
            dy += 3;
        }
        false
    };

    for y in (6..sim.view_h.saturating_sub(6)).step_by(stride) {
        for x in (6..sim.view_w.saturating_sub(6)).step_by(stride) {
            let idx = sim.vidx(x, y);
            let k = sim.view_kinds[idx];
            if k == TileKind::LilyPad {
                lily_pad_px += weight;
            }
            if sim.view_solid[idx] {
                continue;
            }
            let d = sim.view_depth[idx];
            if d < 0.08 {
                continue;
            }
            open_water_px += weight;
            if d < 0.34 {
                shallow_px += weight;
            } else if d >= 0.54 {
                deep_px += weight;
            }

            if x % 6 == 0 && y % 6 == 0 {
                let p = Vec2::new(x as f32, y as f32);
                if k == TileKind::Water {
                    open_pts.push(p);
                    if d < 0.36 {
                        shallow_pts.push(p);
                    } else if d >= 0.52 {
                        deep_pts.push(p);
                    } else {
                        mid_pts.push(p);
                    }
                    if (0.14..=0.44).contains(&d) {
                        shelf_pts.push(p);
                    }
                    if d <= 0.48 && is_near_kind(x, y, TileKind::LilyPad, 9) {
                        lily_adj_pts.push(p);
                    }
                }
                if open_pts.len() < 32 {
                    hash = hash
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(((x as u64) << 16) ^ (y as u64) ^ ((d * 100.0) as u64));
                }
            }
        }
    }

    hash ^= (open_water_px as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    hash ^= (lily_pad_px as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
    hash ^= sim.scene_revision.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    if hash == 0 {
        hash = 0x7A4B_3C2D_1E0F_9B8D;
    }

    WaterHabitat {
        open_water_px,
        shallow_px,
        deep_px,
        lily_pad_px,
        shallow_pts,
        mid_pts,
        deep_pts,
        shelf_pts,
        lily_adj_pts,
        open_pts,
        geometry_hash: hash,
    }
}

fn pick_spaced_point(
    candidates: &[Vec2],
    chosen: &[Vec2],
    min_sep: f32,
    rng: &mut u64,
) -> Option<Vec2> {
    if candidates.is_empty() {
        return None;
    }
    let min_sep_sq = min_sep * min_sep;
    for _ in 0..28 {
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

/// Area-based carrying capacity for fish so tiny ponds stay serene and never overcrowded.
pub fn fish_capacity_for_area(open_water_px: usize) -> (usize, usize) {
    if open_water_px < 900 {
        (0, 0)
    } else if open_water_px < 2_500 {
        (2, 1)
    } else if open_water_px < 6_500 {
        (5, 2)
    } else if open_water_px < 11_000 {
        (8, 3)
    } else if open_water_px < 16_500 {
        (11, 4)
    } else {
        (13, 4)
    }
}

impl FishSchool {
    pub fn spawn_default(sim: &WaterSim, image_handle: Handle<Image>) -> Self {
        let habitat = measure_water_habitat(sim);
        let seed = habitat.geometry_hash;
        Self::spawn_from_habitat(sim, image_handle, &habitat, seed)
    }

    pub fn spawn_with_seed(sim: &WaterSim, image_handle: Handle<Image>, seed: u64) -> Self {
        let habitat = measure_water_habitat(sim);
        Self::spawn_from_habitat(sim, image_handle, &habitat, seed.max(1))
    }

    fn spawn_from_habitat(
        sim: &WaterSim,
        image_handle: Handle<Image>,
        habitat: &WaterHabitat,
        seed: u64,
    ) -> Self {
        let mut rng = seed ^ 0xA5A5_5A5A_1F2E_3D4C_u64;
        if rng == 0 {
            rng = 0x7A4B_3C2D_1E0F_9B8D_u64;
        }
        let _ = next_rand(&mut rng);
        let _ = next_rand(&mut rng);

        let lily_spots = collect_lily_spots(sim);
        let (max_fish, max_species) = fish_capacity_for_area(habitat.open_water_px);

        if matches!(
            sim.scene_kind,
            WaterSceneKind::River | WaterSceneKind::Ocean | WaterSceneKind::Beach
        ) || habitat.open_pts.is_empty()
            || max_fish == 0
        {
            return Self {
                scene_revision: sim.scene_revision,
                scene_kind: sim.scene_kind,
                fish: Vec::new(),
                elapsed: 0.0,
                rng_state: rng,
                image_handle,
                prev_player_pos: Vec2::ZERO,
                player_still_time: 0.0,
                lily_spots,
            };
        }

        let area = habitat.open_water_px;
        let is_swamp = sim.scene_kind == WaterSceneKind::Swamp;

        // Habitat-gated biome species pool (never force all species into every water body).
        let mut eligible: Vec<(FishSpecies, f32)> = Vec::new();
        if !is_swamp && habitat.shallow_px >= 900 && !habitat.shallow_pts.is_empty() {
            eligible.push((FishSpecies::ShallowKoi, 1.35));
        }
        if area >= 4_500 && !habitat.open_pts.is_empty() {
            eligible.push((FishSpecies::Minnow, 1.15));
        }
        if habitat.deep_px >= 900 && !habitat.deep_pts.is_empty() {
            eligible.push((FishSpecies::DeepKoi, if is_swamp { 1.25 } else { 0.95 }));
        }
        if !is_swamp && habitat.shallow_px >= 1_200 && !habitat.shallow_pts.is_empty() {
            eligible.push((FishSpecies::Fantail, 0.85));
        }
        if area >= 6_000 && !habitat.shelf_pts.is_empty() {
            eligible.push((FishSpecies::Loach, if is_swamp { 1.25 } else { 0.85 }));
        }
        if habitat.deep_px >= 1_200 && (!habitat.mid_pts.is_empty() || !habitat.deep_pts.is_empty()) {
            eligible.push((FishSpecies::Eel, if is_swamp { 0.85 } else { 0.60 }));
        }
        if habitat.lily_pad_px >= 180 && !habitat.lily_adj_pts.is_empty() {
            eligible.push((FishSpecies::Tadpole, if is_swamp { 1.15 } else { 0.95 }));
        }

        let mut scored: Vec<(f32, FishSpecies)> = eligible
            .into_iter()
            .map(|(sp, w)| {
                let u = next_rand(&mut rng).max(1e-4);
                (u.powf(1.0 / w), sp)
            })
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        let desired_species = if max_species <= 1 {
            max_species
        } else {
            let min_sp = 2.min(scored.len());
            let hi = max_species.min(scored.len());
            let span = (hi - min_sp) as f32;
            min_sp + (next_rand(&mut rng) * (span + 0.99)).floor() as usize
        }
        .min(scored.len());

        let selected: Vec<FishSpecies> = scored
            .into_iter()
            .take(desired_species)
            .map(|(_, sp)| sp)
            .collect();

        let snap_valid = |x: f32, y: f32, fallback: Vec2| -> Vec2 {
            let ix = x.round() as i32;
            let iy = y.round() as i32;
            if sim.in_view_bounds(ix, iy) && !sim.view_solid[sim.vidx(ix as usize, iy as usize)] {
                return Vec2::new(x, y);
            }
            for r in 2..=22 {
                for a in 0..12 {
                    let ang = (a as f32 / 12.0) * TAU;
                    let cx = x + ang.cos() * r as f32;
                    let cy = y + ang.sin() * r as f32;
                    let cix = cx.round() as i32;
                    let ciy = cy.round() as i32;
                    if sim.in_view_bounds(cix, ciy)
                        && !sim.view_solid[sim.vidx(cix as usize, ciy as usize)]
                    {
                        return Vec2::new(cx, cy);
                    }
                }
            }
            fallback
        };

        let mut fish = Vec::with_capacity(max_fish);
        let mut homes: Vec<Vec2> = Vec::with_capacity(max_fish);
        let mut remaining = max_fish;

        for sp in selected {
            if remaining == 0 {
                break;
            }
            match sp {
                FishSpecies::ShallowKoi => {
                    let want = if area >= 11_000 {
                        2 + (next_rand(&mut rng) > 0.45) as usize
                    } else if area >= 5_000 {
                        1 + (next_rand(&mut rng) > 0.55) as usize
                    } else {
                        1
                    }
                    .min(remaining);
                    let var_offset = (next_rand(&mut rng) * 4.0) as u8;
                    for i in 0..want {
                        let pool = if !habitat.shallow_pts.is_empty() {
                            &habitat.shallow_pts
                        } else {
                            &habitat.open_pts
                        };
                        let Some(home) = pick_spaced_point(pool, &homes, 46.0, &mut rng) else {
                            break;
                        };
                        homes.push(home);
                        let ang = next_rand(&mut rng) * TAU;
                        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE)
                            .normalize_or(Vec2::X);
                        let len = 9.8 + next_rand(&mut rng) * 2.0;
                        let bold = 0.25 + next_rand(&mut rng) * 0.65;
                        let fseed = next_u32(&mut rng);
                        fish.push(FishBoid::new(
                            home,
                            dir * 11.5,
                            home,
                            FishSpecies::ShallowKoi,
                            (var_offset + i as u8) % 4,
                            next_rand(&mut rng) * TAU,
                            1.6 + next_rand(&mut rng) * 2.8,
                            if i % 3 == 0 { 0.6 } else { 0.0 },
                            dir,
                            0.9 + next_rand(&mut rng) * 1.4,
                            len,
                            bold,
                            fseed,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
                FishSpecies::Minnow => {
                    if remaining < 2 {
                        continue;
                    }
                    let want = if area >= 10_000 {
                        3 + (next_rand(&mut rng) * 2.5).floor() as usize
                    } else {
                        2 + (next_rand(&mut rng) > 0.5) as usize
                    }
                    .min(remaining);
                    let pool = if !habitat.shelf_pts.is_empty() {
                        &habitat.shelf_pts
                    } else {
                        &habitat.open_pts
                    };
                    let Some(anchor) = pick_spaced_point(pool, &homes, 36.0, &mut rng) else {
                        continue;
                    };
                    homes.push(anchor);
                    let base_ang = next_rand(&mut rng) * TAU;
                    let base_dir = Vec2::new(base_ang.cos(), base_ang.sin() * PERSPECTIVE_Y_SCALE)
                        .normalize_or(Vec2::X);
                    for i in 0..want {
                        let ox = (next_rand(&mut rng) - 0.5) * 22.0;
                        let oy = (next_rand(&mut rng) - 0.5) * 12.0;
                        let p = snap_valid(anchor.x + ox, anchor.y + oy, anchor);
                        let fseed = next_u32(&mut rng);
                        fish.push(FishBoid::new(
                            p,
                            base_dir * (16.5 + next_rand(&mut rng) * 3.0),
                            anchor,
                            FishSpecies::Minnow,
                            i as u8 % 2,
                            next_rand(&mut rng) * TAU,
                            1.2 + next_rand(&mut rng) * 2.0,
                            0.0,
                            base_dir,
                            0.9 + next_rand(&mut rng) * 1.5,
                            6.4 + (i % 2) as f32 * 0.6,
                            0.12 + next_rand(&mut rng) * 0.30,
                            fseed,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
                FishSpecies::DeepKoi => {
                    let want = if area >= 14_000 && next_rand(&mut rng) < 0.45 {
                        2
                    } else {
                        1
                    }
                    .min(remaining);
                    let pool = if !habitat.deep_pts.is_empty() {
                        &habitat.deep_pts
                    } else {
                        &habitat.open_pts
                    };
                    for i in 0..want {
                        let Some(home) = pick_spaced_point(pool, &homes, 42.0, &mut rng) else {
                            break;
                        };
                        homes.push(home);
                        let ang = next_rand(&mut rng) * TAU;
                        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE)
                            .normalize_or(Vec2::X);
                        let fseed = next_u32(&mut rng);
                        fish.push(FishBoid::new(
                            home,
                            dir * 8.2,
                            home,
                            FishSpecies::DeepKoi,
                            ((i as u8) + (next_rand(&mut rng) * 2.0) as u8) % 2,
                            next_rand(&mut rng) * TAU,
                            2.4 + next_rand(&mut rng) * 2.6,
                            0.0,
                            dir,
                            1.8 + next_rand(&mut rng) * 1.2,
                            12.5 + next_rand(&mut rng) * 1.5,
                            0.18 + next_rand(&mut rng) * 0.22,
                            fseed,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
                FishSpecies::Fantail => {
                    let want = if area >= 12_000 && next_rand(&mut rng) < 0.40 {
                        2
                    } else {
                        1
                    }
                    .min(remaining);
                    let pool = if !habitat.shallow_pts.is_empty() {
                        &habitat.shallow_pts
                    } else {
                        &habitat.open_pts
                    };
                    for i in 0..want {
                        let Some(home) = pick_spaced_point(pool, &homes, 40.0, &mut rng) else {
                            break;
                        };
                        homes.push(home);
                        let ang = next_rand(&mut rng) * TAU;
                        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE)
                            .normalize_or(Vec2::X);
                        let fseed = next_u32(&mut rng);
                        fish.push(FishBoid::new(
                            home,
                            dir * 8.0,
                            home,
                            FishSpecies::Fantail,
                            (i as u8 + (next_rand(&mut rng) > 0.5) as u8) % 2,
                            next_rand(&mut rng) * TAU,
                            2.0 + next_rand(&mut rng) * 2.4,
                            0.4,
                            dir,
                            1.5 + next_rand(&mut rng) * 1.0,
                            9.5 + next_rand(&mut rng) * 0.8,
                            0.50 + next_rand(&mut rng) * 0.30,
                            fseed,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
                FishSpecies::Loach => {
                    let want = if is_swamp && area >= 14_000 && next_rand(&mut rng) < 0.45 {
                        2
                    } else {
                        1
                    }
                    .min(remaining);
                    let pool = if !habitat.shelf_pts.is_empty() {
                        &habitat.shelf_pts
                    } else {
                        &habitat.open_pts
                    };
                    for i in 0..want {
                        let Some(home) = pick_spaced_point(pool, &homes, 44.0, &mut rng) else {
                            break;
                        };
                        homes.push(home);
                        let ang = next_rand(&mut rng) * TAU;
                        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE)
                            .normalize_or(Vec2::X);
                        let fseed = next_u32(&mut rng);
                        fish.push(FishBoid::new(
                            home,
                            dir * 7.2,
                            home,
                            FishSpecies::Loach,
                            if is_swamp {
                                i as u8 % 2
                            } else {
                                (next_rand(&mut rng) > 0.5) as u8
                            },
                            next_rand(&mut rng) * TAU,
                            2.4 + next_rand(&mut rng) * 2.4,
                            0.25,
                            dir,
                            2.4 + next_rand(&mut rng) * 1.2,
                            11.0 + next_rand(&mut rng) * 1.2,
                            0.20 + next_rand(&mut rng) * 0.14,
                            fseed,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
                FishSpecies::Eel => {
                    let pool = if !habitat.deep_pts.is_empty() {
                        &habitat.deep_pts
                    } else if !habitat.mid_pts.is_empty() {
                        &habitat.mid_pts
                    } else {
                        &habitat.open_pts
                    };
                    if let Some(home) = pick_spaced_point(pool, &homes, 40.0, &mut rng) {
                        homes.push(home);
                        let ang = next_rand(&mut rng) * TAU;
                        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE)
                            .normalize_or(Vec2::X);
                        let fseed = next_u32(&mut rng);
                        fish.push(FishBoid::new(
                            home,
                            dir * 10.0,
                            home,
                            FishSpecies::Eel,
                            if is_swamp { 1 } else { 0 },
                            next_rand(&mut rng) * TAU,
                            2.6 + next_rand(&mut rng) * 2.0,
                            0.0,
                            dir,
                            2.4 + next_rand(&mut rng) * 1.0,
                            17.0 + next_rand(&mut rng) * 1.5,
                            0.20,
                            fseed,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
                FishSpecies::Tadpole => {
                    if remaining < 2 && area >= 2_500 {
                        continue;
                    }
                    let want = if area >= 10_000 {
                        2 + (next_rand(&mut rng) * 2.2).floor() as usize
                    } else {
                        2
                    }
                    .min(remaining);
                    let pool = if !habitat.lily_adj_pts.is_empty() {
                        &habitat.lily_adj_pts
                    } else {
                        &habitat.shallow_pts
                    };
                    let Some(anchor) = pick_spaced_point(pool, &homes, 32.0, &mut rng) else {
                        continue;
                    };
                    homes.push(anchor);
                    for i in 0..want {
                        let ox = (next_rand(&mut rng) - 0.5) * 16.0;
                        let oy = (next_rand(&mut rng) - 0.5) * 10.0;
                        let p = snap_valid(anchor.x + ox, anchor.y + oy, anchor);
                        let ang = next_rand(&mut rng) * TAU;
                        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE)
                            .normalize_or(Vec2::X);
                        let fseed = next_u32(&mut rng);
                        fish.push(FishBoid::new(
                            p,
                            dir * 11.0,
                            anchor,
                            FishSpecies::Tadpole,
                            i as u8 % 2,
                            next_rand(&mut rng) * TAU,
                            0.8 + next_rand(&mut rng) * 1.4,
                            0.0,
                            dir,
                            2.6,
                            5.2,
                            0.15,
                            fseed,
                            &mut rng,
                        ));
                        remaining -= 1;
                    }
                }
            }
        }

        Self {
            scene_revision: sim.scene_revision,
            scene_kind: sim.scene_kind,
            fish,
            elapsed: 0.0,
            rng_state: rng,
            image_handle,
            prev_player_pos: Vec2::ZERO,
            player_still_time: 0.0,
            lily_spots,
        }
    }

    /// Samples a continuous discomfort scalar (`0` = comfortable open water, `1` = solid/out-of-band)
    /// for smooth bathymetry gradient steering so fish bank naturally along contours.
    fn boundary_penalty(sim: &WaterSim, p: Vec2, min_d: f32, max_d: f32) -> f32 {
        let ix = p.x.round() as i32;
        let iy = p.y.round() as i32;
        if !sim.in_view_bounds(ix, iy) {
            return 1.0;
        }
        let idx = sim.vidx(ix as usize, iy as usize);
        if sim.view_solid[idx] {
            return 1.0;
        }
        let d = sim.view_depth[idx];
        let band_margin = 0.06;
        let low = if d < min_d + band_margin {
            smoothstep(min_d + band_margin, min_d - 0.02, d)
        } else {
            0.0
        };
        let high = if d > max_d - band_margin {
            smoothstep(max_d - band_margin, max_d + 0.03, d)
        } else {
            0.0
        };
        low.max(high)
    }

    /// Picks the closest lily pad shelter spot within range of a fish's personal cove.
    fn find_shelter_spot(&self, home: Vec2, max_dist: f32) -> Option<Vec2> {
        let inv_y = 1.0 / PERSPECTIVE_Y_SCALE;
        let mut best: Option<(f32, Vec2)> = None;
        for &sp in &self.lily_spots {
            let d = sp - home;
            let dist = (d.x * d.x + (d.y * inv_y) * (d.y * inv_y)).sqrt();
            if dist <= max_dist && best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, sp));
            }
        }
        best.map(|(_, p)| p)
    }

    /// Steps natural pond fish: behavioral FSM, burst-and-glide cadence, smooth banking
    /// turn-rate limits, continuous depth-contour + waterfall avoidance, C-start escape
    /// reflex with staggered school alarm cascade, curious peeking, lily-pad shelter,
    /// surface-rise ripple kisses, and speed-coupled articulated spine kinematics.
    pub fn step_boids(
        &mut self,
        dt: f32,
        sim: &mut WaterSim,
        player_pos: Vec2,
        player_wading: bool,
        startles: &[(f32, f32, f32)],
    ) {
        self.elapsed += dt;
        let n = self.fish.len();
        if n == 0 {
            return;
        }

        // Track whether the wading player is moving/splashing or standing still
        let player_speed = if dt > 0.0001 && self.prev_player_pos != Vec2::ZERO {
            (player_pos - self.prev_player_pos).length() / dt
        } else {
            0.0
        };
        self.prev_player_pos = player_pos;
        let player_moving = player_speed > 4.5;
        if player_wading && !player_moving {
            self.player_still_time = (self.player_still_time + dt).min(10.0);
        } else {
            self.player_still_time = 0.0;
        }

        let inv_y = 1.0 / PERSPECTIVE_Y_SCALE;
        let snapshot: Vec<FishBoid> = self.fish.clone();
        // Pending staggered alarm waves triggered this tick: (source_pos, species, escape_dir)
        let mut new_alarms: Vec<(Vec2, FishSpecies, Vec2)> = Vec::new();

        for i in 0..n {
            let me = &snapshot[i];
            let (
                sep_r,
                nbr_r,
                cruise_spd,
                flee_spd,
                min_d,
                max_d,
                w_sep,
                w_ali,
                w_coh,
                home_leash,
                max_turn_cruise,
                max_turn_flee,
                glide_rate,
            ) = match me.species {
                // Koi are solitary territorial cruisers with graceful wide banking turns.
                FishSpecies::ShallowKoi => (
                    24.0, 32.0, 13.5, 58.0, 0.11, 0.56, 2.25, 0.0, 0.0, 48.0, 2.6, 12.8, 0.52,
                ),
                // Tight cohesive minnow quintet with crisp dart-and-flash schooling.
                FishSpecies::Minnow => (
                    11.5, 42.0, 21.5, 76.0, 0.12, 0.52, 1.9, 1.35, 0.88, 72.0, 4.4, 16.5, 0.88,
                ),
                // Calm deep shadows glide smoothly on wide unhurried arcs.
                FishSpecies::DeepKoi => (
                    26.0, 34.0, 9.2, 34.0, 0.50, 1.05, 1.95, 0.0, 0.0, 38.0, 1.85, 8.2, 0.34,
                ),
                // Billowing Fantails drift gracefully with lots of fluttering pauses.
                FishSpecies::Fantail => (
                    20.0, 28.0, 9.6, 42.0, 0.12, 0.48, 2.0, 0.0, 0.0, 42.0, 2.4, 11.0, 0.44,
                ),
                // Bottom-hugging Loaches weave steadily along sandy shelves & stones.
                FishSpecies::Loach => (
                    18.0, 26.0, 8.4, 46.0, 0.10, 0.54, 1.9, 0.0, 0.0, 44.0, 2.9, 13.0, 0.48,
                ),
                // Serpentine Eels sweep gracefully across mid-deep water.
                FishSpecies::Eel => (
                    24.0, 32.0, 11.8, 52.0, 0.32, 0.96, 1.9, 0.0, 0.0, 56.0, 2.2, 10.2, 0.38,
                ),
                // Tadpoles wriggle in lively loose clusters inside warm shallow lily coves.
                FishSpecies::Tadpole => (
                    8.5, 28.0, 13.0, 46.0, 0.08, 0.34, 1.5, 0.65, 0.72, 32.0, 5.4, 16.0, 1.15,
                ),
            };

            let mut state = me.state;
            let mut state_timer = (me.state_timer - dt).max(0.0);
            let mut turn_timer = me.turn_timer - dt;
            let mut hover_timer = (me.hover_timer - dt).max(0.0);
            let mut panic = (me.panic_timer - dt).max(0.0);
            let mut surface_cd = (me.surface_cooldown - dt).max(0.0);
            let mut shelter_target = me.shelter_target;
            let mut surface_rippled = me.surface_rippled;
            let mut target_dir = me.target_dir;
            let mut target_z = me.target_z;
            let mut alarm_delay = me.alarm_delay;
            let alarm_dir = me.alarm_dir;

            let was_panicking = me.panic_timer > 0.05;

            // Process staggered alarm wave countdown
            if alarm_delay > 0.0 {
                alarm_delay -= dt;
                if alarm_delay <= 0.0 && panic <= 0.0 {
                    panic = 0.72 + next_rand(&mut self.rng_state) * 0.45;
                    state = FishState::Flee;
                    state_timer = panic;
                    hover_timer = 0.0;
                    target_dir = alarm_dir.normalize_or(target_dir);
                    target_z = 0.42;
                }
            }

            // 1. Boids neighborhood (separation for all; alignment/cohesion for Minnows)
            let mut sep = Vec2::ZERO;
            let mut ali = Vec2::ZERO;
            let mut coh_sum = Vec2::ZERO;
            let mut sep_count = 0.0_f32;
            let mut nbr_count = 0.0_f32;

            for (j, other) in snapshot.iter().enumerate() {
                if i == j {
                    continue;
                }
                let diff = me.pos - other.pos;
                let dist = (diff.x * diff.x + (diff.y * inv_y) * (diff.y * inv_y)).sqrt();
                if dist < 0.001 {
                    continue;
                }
                if dist < sep_r && other.species == me.species {
                    sep += diff.normalize() * ((sep_r - dist) / sep_r);
                    sep_count += 1.0;
                }
                if w_coh > 0.0 && other.species == me.species && dist < nbr_r {
                    ali += other.vel;
                    coh_sum += other.pos;
                    nbr_count += 1.0;
                }
            }

            let mut steer = Vec2::ZERO;
            let mut escape_dir = Vec2::ZERO;
            let mut triggered_flee_now = false;

            // 2. React to wading player (C-start Flee when close/moving, Curious peek when still!)
            if player_wading {
                let diff = me.pos - player_pos;
                let p_dist = (diff.x * diff.x + (diff.y * inv_y) * (diff.y * inv_y)).sqrt();
                let shy_bonus = (1.0 - me.boldness) * 10.0;
                let move_bonus = if player_moving { 8.0 } else { 0.0 };
                let flee_r = match me.species {
                    FishSpecies::Minnow => 48.0 + shy_bonus + move_bonus,
                    FishSpecies::ShallowKoi => 40.0 + shy_bonus + move_bonus,
                    FishSpecies::DeepKoi => 30.0 + shy_bonus * 0.5,
                    FishSpecies::Fantail => 36.0 + shy_bonus * 0.8 + move_bonus * 0.7,
                    FishSpecies::Loach => 32.0 + shy_bonus * 0.6,
                    FishSpecies::Eel => 38.0 + shy_bonus * 0.7,
                    FishSpecies::Tadpole => 34.0 + shy_bonus * 0.7,
                };
                let curious_outer = 74.0 + me.boldness * 16.0;

                if p_dist < flee_r && p_dist > 0.001 {
                    let urgency = 1.0 - (p_dist / flee_r);
                    let away = diff.normalize();
                    escape_dir += away * (1.0 + urgency);
                    steer += away * (280.0 + urgency * 360.0);
                    panic = panic.max(0.70 + urgency * 0.85);
                    hover_timer = 0.0;
                    state = FishState::Flee;
                    state_timer = panic;
                    target_dir = away;
                    target_z = match me.species {
                        FishSpecies::DeepKoi => 0.72,
                        _ => 0.36,
                    };
                    alarm_delay = 0.0;
                    triggered_flee_now = true;
                } else if me.species == FishSpecies::ShallowKoi
                    && panic <= 0.0
                    && me.boldness > 0.42
                    && self.player_still_time > 1.2
                    && p_dist < curious_outer
                    && p_dist > flee_r + 6.0
                {
                    // Curious koi gently inspects a patient still wader from just outside flee range
                    state = FishState::Curious;
                    state_timer = 0.6;
                    hover_timer = 0.25;
                    let toward = (-diff).normalize_or(target_dir);
                    target_dir = target_dir.lerp(toward, 0.08).normalize_or(toward);
                    target_z = 0.16;
                }
            }

            // 3. React to water clicks / splash landings / jump impacts
            for &(sx, sy, srad) in startles {
                let diff = me.pos - Vec2::new(sx, sy);
                let s_dist = (diff.x * diff.x + (diff.y * inv_y) * (diff.y * inv_y)).sqrt();
                if s_dist < srad && s_dist > 0.001 {
                    let urgency = 1.0 - (s_dist / srad);
                    let away = diff.normalize();
                    escape_dir += away * (1.0 + urgency);
                    steer += away * (320.0 + urgency * 380.0);
                    panic = panic.max(0.88 + urgency * 0.90);
                    hover_timer = 0.0;
                    state = FishState::Flee;
                    state_timer = panic;
                    target_dir = away;
                    target_z = 0.40;
                    alarm_delay = 0.0;
                    triggered_flee_now = true;
                }
            }

            if triggered_flee_now && !was_panicking {
                new_alarms.push((me.pos, me.species, target_dir));
            }

            // 4. Behavioral FSM transitions when calm
            if panic <= 0.0 {
                if state == FishState::Flee {
                    state = FishState::Cruise;
                    state_timer = 2.0 + next_rand(&mut self.rng_state) * 2.5;
                    shelter_target = None;
                    target_z = match me.species {
                        FishSpecies::ShallowKoi => 0.22 + next_rand(&mut self.rng_state) * 0.22,
                        FishSpecies::Minnow => 0.16 + next_rand(&mut self.rng_state) * 0.18,
                        FishSpecies::DeepKoi => 0.58 + next_rand(&mut self.rng_state) * 0.22,
                        FishSpecies::Fantail => 0.20 + next_rand(&mut self.rng_state) * 0.18,
                        FishSpecies::Loach => 0.84 + next_rand(&mut self.rng_state) * 0.12,
                        FishSpecies::Eel => 0.52 + next_rand(&mut self.rng_state) * 0.24,
                        FishSpecies::Tadpole => 0.08 + next_rand(&mut self.rng_state) * 0.14,
                    };
                }

                // Natural state switch when timer ends
                if state_timer <= 0.0 {
                    let roll = next_rand(&mut self.rng_state);
                    match me.species {
                        FishSpecies::ShallowKoi => {
                            if state == FishState::Cruise
                                && surface_cd <= 0.0
                                && sim.wading_depth(me.pos.x, me.pos.y) < 0.42
                                && roll < 0.18
                            {
                                state = FishState::SurfaceRise;
                                state_timer = 1.65;
                                hover_timer = 1.0;
                                target_z = 0.04;
                                surface_cd = 7.5 + next_rand(&mut self.rng_state) * 7.0;
                                surface_rippled = false;
                            } else if state == FishState::Cruise && roll < 0.44 {
                                if let Some(sp) = self.find_shelter_spot(me.home, 58.0) {
                                    state = FishState::Shelter;
                                    shelter_target = Some(sp);
                                    state_timer = 3.2 + next_rand(&mut self.rng_state) * 2.8;
                                    target_z = 0.34;
                                } else {
                                    state = FishState::Hover;
                                    hover_timer = 1.1 + next_rand(&mut self.rng_state) * 1.3;
                                    state_timer = hover_timer;
                                    target_z = 0.24;
                                }
                            } else if state == FishState::Cruise && roll < 0.72 {
                                state = FishState::Hover;
                                hover_timer = 0.9 + next_rand(&mut self.rng_state) * 1.3;
                                state_timer = hover_timer;
                                target_z = 0.18 + next_rand(&mut self.rng_state) * 0.16;
                            } else {
                                state = FishState::Cruise;
                                shelter_target = None;
                                state_timer = 2.8 + next_rand(&mut self.rng_state) * 3.6;
                                target_z = 0.22 + next_rand(&mut self.rng_state) * 0.24;
                            }
                        }
                        FishSpecies::Minnow => {
                            if state == FishState::Cruise && roll < 0.22 {
                                state = FishState::Hover;
                                hover_timer = 0.55 + next_rand(&mut self.rng_state) * 0.65;
                                state_timer = hover_timer;
                            } else {
                                state = FishState::Cruise;
                                state_timer = 1.8 + next_rand(&mut self.rng_state) * 2.4;
                                target_z = 0.14 + next_rand(&mut self.rng_state) * 0.18;
                            }
                        }
                        FishSpecies::DeepKoi => {
                            if state == FishState::Cruise && roll < 0.35 {
                                state = FishState::Hover;
                                hover_timer = 1.4 + next_rand(&mut self.rng_state) * 1.6;
                                state_timer = hover_timer;
                                target_z = 0.68;
                            } else {
                                state = FishState::Cruise;
                                state_timer = 3.2 + next_rand(&mut self.rng_state) * 3.6;
                                target_z = 0.54 + next_rand(&mut self.rng_state) * 0.22;
                            }
                        }
                        FishSpecies::Fantail => {
                            if state == FishState::Cruise && roll < 0.48 {
                                state = FishState::Hover;
                                hover_timer = 1.3 + next_rand(&mut self.rng_state) * 1.6;
                                state_timer = hover_timer;
                                target_z = 0.16 + next_rand(&mut self.rng_state) * 0.16;
                            } else {
                                state = FishState::Cruise;
                                state_timer = 2.2 + next_rand(&mut self.rng_state) * 2.6;
                                target_z = 0.22 + next_rand(&mut self.rng_state) * 0.16;
                            }
                        }
                        FishSpecies::Loach => {
                            if state == FishState::Cruise && roll < 0.30 {
                                state = FishState::Hover;
                                hover_timer = 1.0 + next_rand(&mut self.rng_state) * 1.4;
                                state_timer = hover_timer;
                                target_z = 0.90;
                            } else {
                                state = FishState::Cruise;
                                state_timer = 2.6 + next_rand(&mut self.rng_state) * 3.0;
                                target_z = 0.84 + next_rand(&mut self.rng_state) * 0.12;
                            }
                        }
                        FishSpecies::Eel => {
                            state = FishState::Cruise;
                            state_timer = 3.0 + next_rand(&mut self.rng_state) * 3.5;
                            target_z = 0.48 + next_rand(&mut self.rng_state) * 0.28;
                        }
                        FishSpecies::Tadpole => {
                            if state == FishState::Cruise && roll < 0.32 {
                                state = FishState::Hover;
                                hover_timer = 0.45 + next_rand(&mut self.rng_state) * 0.55;
                                state_timer = hover_timer;
                                target_z = 0.08;
                            } else {
                                state = FishState::Cruise;
                                state_timer = 1.1 + next_rand(&mut self.rng_state) * 1.6;
                                target_z = 0.06 + next_rand(&mut self.rng_state) * 0.14;
                            }
                        }
                    }
                }

                // Gentle forward-biased wander headings (graceful S-curves instead of 180° flips)
                if turn_timer <= 0.0 && state == FishState::Cruise {
                    turn_timer = match me.species {
                        FishSpecies::ShallowKoi => 2.2 + next_rand(&mut self.rng_state) * 3.0,
                        FishSpecies::Minnow => 1.3 + next_rand(&mut self.rng_state) * 2.0,
                        FishSpecies::DeepKoi => 3.0 + next_rand(&mut self.rng_state) * 3.2,
                        FishSpecies::Fantail => 1.8 + next_rand(&mut self.rng_state) * 2.4,
                        FishSpecies::Loach => 2.0 + next_rand(&mut self.rng_state) * 2.8,
                        FishSpecies::Eel => 2.4 + next_rand(&mut self.rng_state) * 2.8,
                        FishSpecies::Tadpole => 0.7 + next_rand(&mut self.rng_state) * 1.2,
                    };
                    let delta_ang = (next_rand(&mut self.rng_state) - 0.5) * 2.4;
                    let ang = me.heading + delta_ang;
                    target_dir =
                        Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE).normalize_or(Vec2::X);
                }

                // Shelter guidance toward nearby lily pad shade
                if state == FishState::Shelter
                    && let Some(sp) = shelter_target
                {
                    let to_sp = sp - me.pos;
                    let dist_sp = to_sp.length();
                    if dist_sp > 8.0 {
                        let d_n = to_sp / dist_sp;
                        target_dir = target_dir.lerp(d_n, 0.14).normalize_or(d_n);
                        steer += d_n * 18.0;
                    } else {
                        hover_timer = hover_timer.max(0.25);
                    }
                }

                // SurfaceRise emits one gentle concentric ripple ring near apex
                if state == FishState::SurfaceRise && !surface_rippled && me.z_depth < 0.13 {
                    let nose = me.pos
                        + Vec2::new(me.heading.cos(), me.heading.sin()) * (me.length_px * 0.45);
                    let d_here = sim.wading_depth(nose.x, nose.y);
                    if d_here > 0.08 && d_here < 0.48 {
                        sim.inject_disturbance_view(nose.x, nose.y, 1.8, -0.26);
                        surface_rippled = true;
                    }
                }
            }

            // 5. Burst-and-glide speed modulation
            let glide_phase = (me.glide_phase + dt * glide_rate).rem_euclid(1.0);
            let burst_kick = if panic > 0.0 {
                1.0
            } else if glide_phase < 0.28 {
                smoothstep(0.0, 0.08, glide_phase) * smoothstep(0.28, 0.14, glide_phase)
            } else {
                0.0
            };

            let desired_spd = if panic > 0.0 {
                flee_spd
            } else {
                match state {
                    FishState::Hover | FishState::SurfaceRise => cruise_spd * 0.22,
                    FishState::Shelter => {
                        if hover_timer > 0.0 {
                            cruise_spd * 0.20
                        } else {
                            cruise_spd * 0.72
                        }
                    }
                    FishState::Curious => cruise_spd * 0.38,
                    FishState::Cruise | FishState::Flee => {
                        let kick_boost = match me.species {
                            FishSpecies::Minnow => 0.24,
                            FishSpecies::ShallowKoi => 0.18,
                            FishSpecies::DeepKoi => 0.12,
                            FishSpecies::Fantail => 0.14,
                            FishSpecies::Loach => 0.20,
                            FishSpecies::Eel => 0.16,
                            FishSpecies::Tadpole => 0.34,
                        };
                        cruise_spd * (0.86 + burst_kick * kick_boost)
                    }
                }
            };

            steer += (target_dir * desired_spd - me.vel) * 1.25;

            // Separation keeps everyone cleanly spaced across coves & within school
            if sep_count > 0.0 {
                steer += (sep / sep_count) * w_sep * 46.0;
            }
            // Cohesive schooling for Minnows
            if nbr_count > 0.0 && panic <= 0.0 {
                let avg_vel = ali / nbr_count;
                if avg_vel.length_squared() > 0.01 {
                    steer += (avg_vel.normalize() * cruise_spd - me.vel) * w_ali;
                }
                let center = coh_sum / nbr_count;
                let to_center = center - me.pos;
                if to_center.length_squared() > 3.5 {
                    steer += to_center.normalize() * w_coh * 22.0;
                }
            }

            // Soft leash toward each fish's personal cove/home territory
            let to_home = me.home - me.pos;
            let home_dist = (to_home.x * to_home.x + (to_home.y * inv_y) * (to_home.y * inv_y)).sqrt();
            if home_dist > home_leash && home_dist > 0.001 && state != FishState::Shelter {
                let pull = ((home_dist - home_leash) / 38.0).clamp(0.0, 1.0);
                steer += to_home.normalize() * (24.0 + pull * 38.0);
                if panic <= 0.0 {
                    target_dir = target_dir.lerp(to_home.normalize(), 0.05).normalize_or(Vec2::X);
                }
            }

            // 6. Continuous bathymetry gradient repulsion + 3-feeler shoreline tangent avoidance
            let probe_r = 9.0;
            let px_p = Self::boundary_penalty(sim, me.pos + Vec2::new(probe_r, 0.0), min_d, max_d);
            let px_n = Self::boundary_penalty(sim, me.pos + Vec2::new(-probe_r, 0.0), min_d, max_d);
            let py_p = Self::boundary_penalty(
                sim,
                me.pos + Vec2::new(0.0, probe_r * PERSPECTIVE_Y_SCALE),
                min_d,
                max_d,
            );
            let py_n = Self::boundary_penalty(
                sim,
                me.pos + Vec2::new(0.0, -probe_r * PERSPECTIVE_Y_SCALE),
                min_d,
                max_d,
            );
            let grad_away = Vec2::new(px_n - px_p, py_n - py_p);
            if grad_away.length_squared() > 0.001 {
                steer += grad_away * 115.0;
            }

            let cur_heading_vec = Vec2::new(me.heading.cos(), me.heading.sin());
            let is_bad =
                |p: Vec2| -> bool { Self::boundary_penalty(sim, p, min_d, max_d) >= 0.92 };
            let look_dist = if panic > 0.0 { 16.0 } else { 21.0 };
            let fwd_pt =
                me.pos + cur_heading_vec * Vec2::new(look_dist, look_dist * PERSPECTIVE_Y_SCALE);
            let left_dir = rot_vec(cur_heading_vec, -0.82);
            let right_dir = rot_vec(cur_heading_vec, 0.82);
            let left_pt = me.pos + left_dir * Vec2::new(look_dist, look_dist * PERSPECTIVE_Y_SCALE);
            let right_pt =
                me.pos + right_dir * Vec2::new(look_dist, look_dist * PERSPECTIVE_Y_SCALE);

            let bad_f = is_bad(fwd_pt);
            let bad_l = is_bad(left_pt);
            let bad_r = is_bad(right_pt);
            if bad_f || bad_l || bad_r {
                let turn_dir = if !bad_l && bad_r {
                    left_dir
                } else if bad_l && !bad_r {
                    right_dir
                } else if !bad_l && !bad_r {
                    let dl = (left_pt - me.home).length_squared();
                    let dr = (right_pt - me.home).length_squared();
                    if dl <= dr { left_dir } else { right_dir }
                } else {
                    (me.home - me.pos).normalize_or(-cur_heading_vec)
                };
                steer += turn_dir * 175.0;
                if panic <= 0.0 {
                    target_dir = turn_dir;
                }
            }

            // 7. Waterfall plunge avoidance & gentle outward drift in Cenote
            if sim.scene_kind == WaterSceneKind::Cenote {
                let plunge = Vec2::new(WATERFALL_X, WATERFALL_BOT_Y + 6.0);
                let to_fish = me.pos - plunge;
                let wdist = (to_fish.x * to_fish.x + (to_fish.y * inv_y) * (to_fish.y * inv_y)).sqrt();
                if wdist < 30.0 && wdist > 0.001 {
                    let push = (1.0 - wdist / 30.0).clamp(0.0, 1.0);
                    steer += (to_fish.normalize() * 0.65 + Vec2::Y * 0.35).normalize()
                        * (push * 95.0);
                }
            }

            // 8. Smooth heading banking turn-rate limit + velocity integration
            let desired_vel = if panic > 0.0 && escape_dir.length_squared() > 0.001 {
                // During active C-start flee, aim sharply along escape vector blended with shore avoidance
                (escape_dir.normalize() * flee_spd + steer * dt * 0.35).normalize_or(target_dir)
                    * flee_spd
            } else {
                me.vel + steer * dt
            };

            let desired_angle = if desired_vel.length_squared() > 0.04 {
                desired_vel.y.atan2(desired_vel.x)
            } else {
                me.heading
            };
            let max_turn = if panic > 0.0 {
                max_turn_flee
            } else {
                max_turn_cruise
            };
            let angle_err = wrap_angle(desired_angle - me.heading);
            let step_ang = angle_err.clamp(-max_turn * dt, max_turn * dt);
            let new_heading = wrap_angle(me.heading + step_ang);
            let inst_turn_rate = if dt > 0.0001 { step_ang / dt } else { 0.0 };
            let turn_rate = lerp(me.turn_rate, inst_turn_rate, (dt * 9.5).clamp(0.0, 1.0));

            let spd_cap = if panic > 0.0 {
                flee_spd
            } else if hover_timer > 0.0 || state == FishState::SurfaceRise {
                cruise_spd * 0.45
            } else if state == FishState::Curious {
                cruise_spd * 0.58
            } else {
                cruise_spd * 1.28
            };
            let fleeing_away = escape_dir.length_squared() > 0.001
                && Vec2::new(new_heading.cos(), new_heading.sin()).dot(escape_dir.normalize())
                    > 0.1;
            let spd_floor = if panic > 0.0 && fleeing_away {
                cruise_spd * 1.55
            } else if hover_timer > 0.0 || state == FishState::SurfaceRise {
                1.4
            } else {
                cruise_spd * 0.52
            };

            let target_spd = desired_vel.length().clamp(spd_floor, spd_cap);
            let cur_spd = me.vel.length();
            let accel = if panic > 0.0 { 8.5 } else { 3.2 };
            let new_spd = lerp(cur_spd, target_spd, (dt * accel).clamp(0.0, 1.0))
                .clamp(spd_floor, spd_cap);
            let mut vel = Vec2::new(new_heading.cos(), new_heading.sin()) * new_spd;

            let candidate = me.pos + vel * dt;
            let valid_cell = |x: i32, y: i32| -> bool {
                sim.in_view_bounds(x, y) && {
                    let idx = sim.vidx(x as usize, y as usize);
                    !sim.view_solid[idx] && sim.view_depth[idx] >= 0.06
                }
            };

            let mut final_pos = me.pos;
            let mut final_heading = new_heading;
            if valid_cell(candidate.x.round() as i32, candidate.y.round() as i32) {
                final_pos = candidate;
            } else {
                let to_home = (me.home - me.pos).normalize_or(-cur_heading_vec);
                vel = to_home * spd_floor.max(8.0);
                final_heading = vel.y.atan2(vel.x);
                let slide = me.pos + vel * dt;
                if valid_cell(slide.x.round() as i32, slide.y.round() as i32) {
                    final_pos = slide;
                }
            }

            // 9. Continuous speed-coupled swim phase, pectoral fin flare & vertical depth bob
            let speed_ratio = (new_spd / cruise_spd.max(1.0)).clamp(0.0, 3.5);
            let swim_freq = if panic > 0.0 {
                match me.species {
                    FishSpecies::Tadpole => 28.0 + speed_ratio * 3.0,
                    FishSpecies::Eel => 15.0 + speed_ratio * 2.0,
                    _ => 17.5 + speed_ratio * 2.2,
                }
            } else if hover_timer > 0.0 || state == FishState::SurfaceRise {
                match me.species {
                    FishSpecies::Tadpole => 10.0,
                    FishSpecies::Fantail => 4.2,
                    _ => 3.6 + speed_ratio * 2.2,
                }
            } else {
                match me.species {
                    FishSpecies::Tadpole => 18.0 + speed_ratio * 6.0,
                    FishSpecies::Eel => 7.2 + speed_ratio * 3.2,
                    _ => 5.4 + speed_ratio * 4.4 + burst_kick * 3.8,
                }
            };
            let swim_phase = (me.swim_phase + dt * swim_freq).rem_euclid(TAU * 64.0);

            let desired_flare = if panic > 0.0 {
                0.15
            } else if hover_timer > 0.0 || state == FishState::Shelter || state == FishState::SurfaceRise {
                0.96
            } else {
                (0.72 - burst_kick * 0.42).clamp(0.22, 0.90)
            };
            let fin_flare = lerp(me.fin_flare, desired_flare, (dt * 6.5).clamp(0.0, 1.0));
            let z_depth = lerp(me.z_depth, target_z, (dt * 1.45).clamp(0.0, 1.0)).clamp(0.02, 1.0);

            // 10. Subtle live PDE surface ripples when darting or casually flicking near the surface
            let mut rc = (me.ripple_cooldown - dt).max(0.0);
            if rc <= 0.0 && me.species != FishSpecies::DeepKoi {
                let d_here = sim.wading_depth(final_pos.x, final_pos.y);
                if d_here > 0.08 && d_here < 0.50 {
                    if panic > 0.15 && new_spd > cruise_spd * 1.35 {
                        sim.inject_disturbance_view(final_pos.x, final_pos.y, 1.9, -0.34);
                        rc = 0.26 + next_rand(&mut self.rng_state) * 0.18;
                    } else if hover_timer <= 0.0
                        && z_depth < 0.34
                        && next_rand(&mut self.rng_state) < 0.06
                    {
                        sim.inject_disturbance_view(final_pos.x, final_pos.y, 1.4, -0.15);
                        rc = 2.1 + next_rand(&mut self.rng_state) * 2.2;
                    }
                }
            }

            let target = &mut self.fish[i];
            target.pos = final_pos;
            target.vel = vel;
            target.turn_timer = turn_timer;
            target.hover_timer = hover_timer;
            target.target_dir = target_dir;
            target.panic_timer = panic;
            target.ripple_cooldown = rc;
            target.state = state;
            target.state_timer = state_timer;
            target.swim_phase = swim_phase;
            target.heading = final_heading;
            target.turn_rate = turn_rate;
            target.glide_phase = glide_phase;
            target.fin_flare = fin_flare;
            target.z_depth = z_depth;
            target.target_z = target_z;
            target.alarm_delay = alarm_delay;
            target.alarm_dir = alarm_dir;
            target.surface_cooldown = surface_cd;
            target.shelter_target = shelter_target;
            target.surface_rippled = surface_rippled;
        }

        // Propagate staggered startle waves across nearby same-species fish (schooling flash!)
        for (src_pos, src_species, src_dir) in new_alarms {
            let alarm_r = match src_species {
                FishSpecies::Minnow => 48.0,
                FishSpecies::Tadpole => 32.0,
                FishSpecies::ShallowKoi => 36.0,
                FishSpecies::DeepKoi => 28.0,
                FishSpecies::Fantail => 30.0,
                FishSpecies::Loach => 24.0,
                FishSpecies::Eel => 28.0,
            };
            for other in &mut self.fish {
                if other.species != src_species || other.panic_timer > 0.05 || other.alarm_delay > 0.0
                {
                    continue;
                }
                let diff = other.pos - src_pos;
                let dist = (diff.x * diff.x + (diff.y * inv_y) * (diff.y * inv_y)).sqrt();
                if dist > 0.5 && dist < alarm_r {
                    other.alarm_delay = 0.05 + (dist / alarm_r) * 0.16;
                    // Fan slightly away from source blended with leader's dart direction
                    other.alarm_dir = (src_dir * 0.65 + diff.normalize() * 0.35).normalize_or(src_dir);
                }
            }
        }
    }
}

fn setup_fish_school(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    sim: Res<WaterSim>,
    canvas_q: Query<Entity, With<WaterCanvasSprite>>,
) {
    let image_handle = images.add(make_fish_image());
    let school = FishSchool::spawn_default(&sim, image_handle.clone());

    if let Ok(canvas) = canvas_q.single() {
        commands.entity(canvas).with_children(|parent| {
            parent.spawn((
                FishCanvasSprite,
                Sprite::from_image(image_handle),
                Transform::from_xyz(0.0, 0.0, FISH_CANVAS_Z),
            ));
        });
    }
    commands.insert_resource(school);
}

pub fn step_fish_simulation(
    time: Res<Time<Fixed>>,
    mut sim: ResMut<WaterSim>,
    char_refl: Res<CharReflectionUniform>,
    mut startle_q: ResMut<FishStartleQueue>,
    school: Option<ResMut<FishSchool>>,
) {
    let Some(mut school) = school else {
        startle_q.events.clear();
        return;
    };
    if school.scene_revision != sim.scene_revision {
        let img = school.image_handle.clone();
        *school = FishSchool::spawn_default(&sim, img);
        startle_q.events.clear();
        return;
    }
    let dt = time.delta_secs().min(1.0 / SIM_FIXED_HZ as f32 * 2.0);
    let startles: Vec<_> = startle_q.events.drain(..).collect();
    school.step_boids(
        dt,
        &mut sim,
        Vec2::new(char_refl.view_x, char_refl.view_y),
        char_refl.wading,
        &startles,
    );
}

// ============================================================================
// ARTICULATED PIXEL-ART RASTERIZER & SCENE-HARMONIZED PALETTES
// ============================================================================

#[derive(Clone, Copy)]
struct FishPalette {
    outline: [u8; 3],
    body_shade: [u8; 3],
    body_mid: [u8; 3],
    body_hi: [u8; 3],
    spot_a: [u8; 3],
    spot_b: [u8; 3],
    has_spot_b: bool,
    fin_base: [u8; 3],
    fin_tip: [u8; 3],
    eye: [u8; 3],
    base_alpha: f32,
}

fn fish_palette(species: FishSpecies, variant: u8, scene_kind: WaterSceneKind) -> FishPalette {
    let is_swamp = scene_kind == WaterSceneKind::Swamp;
    match species {
        FishSpecies::DeepKoi if is_swamp => match variant % 2 {
            // Olive-bronze bog carp blending naturally into murky peat hollows
            0 => FishPalette {
                outline: [28, 48, 50],
                body_shade: [52, 76, 62],
                body_mid: [82, 108, 76],
                body_hi: [122, 142, 92],
                spot_a: [138, 114, 68],
                spot_b: [42, 62, 54],
                has_spot_b: true,
                fin_base: [58, 86, 74],
                fin_tip: [96, 126, 98],
                eye: [20, 32, 30],
                base_alpha: 0.84,
            },
            // Peat-jade carp with muted coppery dorsal markings
            _ => FishPalette {
                outline: [24, 44, 46],
                body_shade: [46, 68, 60],
                body_mid: [68, 96, 78],
                body_hi: [108, 132, 98],
                spot_a: [148, 98, 62],
                spot_b: [38, 54, 48],
                has_spot_b: false,
                fin_base: [54, 78, 70],
                fin_tip: [88, 116, 96],
                eye: [20, 30, 28],
                base_alpha: 0.82,
            },
        },
        FishSpecies::DeepKoi => match variant % 2 {
            // Jewel cobalt-cerulean silhouette koi beneath deep cenote water
            0 => FishPalette {
                outline: [14, 44, 92],
                body_shade: [26, 78, 132],
                body_mid: [42, 118, 168],
                body_hi: [76, 168, 204],
                spot_a: [98, 194, 212],
                spot_b: [22, 62, 112],
                has_spot_b: true,
                fin_base: [32, 86, 138],
                fin_tip: [74, 152, 192],
                eye: [12, 32, 68],
                base_alpha: 0.82,
            },
            // Subtle Asagi deep shadow koi with muted coral hint
            _ => FishPalette {
                outline: [16, 48, 96],
                body_shade: [32, 82, 136],
                body_mid: [50, 126, 174],
                body_hi: [88, 176, 206],
                spot_a: [148, 136, 154],
                spot_b: [28, 70, 120],
                has_spot_b: false,
                fin_base: [36, 92, 144],
                fin_tip: [82, 160, 196],
                eye: [12, 34, 70],
                base_alpha: 0.80,
            },
        },
        FishSpecies::ShallowKoi => match variant % 4 {
            // 0: Kohaku — warm ivory cream with bright vermilion saddles
            0 => FishPalette {
                outline: [96, 56, 48],
                body_shade: [218, 198, 176],
                body_mid: [250, 240, 224],
                body_hi: [255, 252, 244],
                spot_a: [242, 96, 46],
                spot_b: [252, 166, 68],
                has_spot_b: false,
                fin_base: [244, 232, 212],
                fin_tip: [254, 252, 246],
                eye: [28, 30, 42],
                base_alpha: 1.0,
            },
            // 1: Yamabuki Ogon — luminous sunlit gold koi
            1 => FishPalette {
                outline: [118, 74, 34],
                body_shade: [214, 146, 42],
                body_mid: [248, 196, 62],
                body_hi: [255, 236, 138],
                spot_a: [255, 244, 186],
                spot_b: [236, 142, 38],
                has_spot_b: false,
                fin_base: [248, 228, 176],
                fin_tip: [255, 250, 224],
                eye: [30, 28, 34],
                base_alpha: 1.0,
            },
            // 2: Sanke — pearl white with coral-red patches & crisp sumi ink speckles
            2 => FishPalette {
                outline: [54, 72, 92],
                body_shade: [204, 220, 226],
                body_mid: [244, 248, 248],
                body_hi: [255, 255, 255],
                spot_a: [234, 82, 48],
                spot_b: [42, 48, 66],
                has_spot_b: true,
                fin_base: [224, 246, 244],
                fin_tip: [250, 255, 255],
                eye: [22, 28, 42],
                base_alpha: 1.0,
            },
            // 3: Hi Utsuri / Sun-Tangerine — vivid ember koi with cream dorsal glint
            _ => FishPalette {
                outline: [92, 42, 38],
                body_shade: [198, 76, 38],
                body_mid: [244, 118, 48],
                body_hi: [254, 184, 82],
                spot_a: [254, 232, 168],
                spot_b: [56, 38, 44],
                has_spot_b: true,
                fin_base: [250, 212, 164],
                fin_tip: [255, 244, 216],
                eye: [26, 24, 34],
                base_alpha: 1.0,
            },
        },
        FishSpecies::Minnow if is_swamp => match variant % 2 {
            // Lichen-jade bog minnow
            0 => FishPalette {
                outline: [42, 68, 56],
                body_shade: [112, 146, 110],
                body_mid: [158, 188, 138],
                body_hi: [204, 222, 168],
                spot_a: [182, 208, 146],
                spot_b: [86, 112, 82],
                has_spot_b: false,
                fin_base: [164, 196, 152],
                fin_tip: [212, 228, 184],
                eye: [22, 34, 28],
                base_alpha: 0.92,
            },
            // Silt-amber bog minnow
            _ => FishPalette {
                outline: [58, 62, 40],
                body_shade: [142, 138, 86],
                body_mid: [188, 178, 112],
                body_hi: [226, 214, 152],
                spot_a: [214, 184, 104],
                spot_b: [112, 104, 62],
                has_spot_b: false,
                fin_base: [188, 186, 128],
                fin_tip: [232, 224, 174],
                eye: [26, 28, 22],
                base_alpha: 0.92,
            },
        },
        FishSpecies::Minnow => match variant % 2 {
            // Silvery mint-aqua sunlit minnow
            0 => FishPalette {
                outline: [42, 114, 134],
                body_shade: [122, 206, 212],
                body_mid: [192, 240, 236],
                body_hi: [236, 254, 252],
                spot_a: [132, 236, 216],
                spot_b: [74, 158, 178],
                has_spot_b: false,
                fin_base: [198, 244, 242],
                fin_tip: [240, 255, 254],
                eye: [22, 46, 68],
                base_alpha: 0.96,
            },
            // Warm sunlit sand-amber minnow
            _ => FishPalette {
                outline: [92, 108, 78],
                body_shade: [182, 198, 134],
                body_mid: [226, 232, 172],
                body_hi: [252, 248, 210],
                spot_a: [248, 196, 106],
                spot_b: [148, 152, 92],
                has_spot_b: false,
                fin_base: [234, 238, 196],
                fin_tip: [254, 252, 232],
                eye: [34, 42, 42],
                base_alpha: 0.96,
            },
        },
        FishSpecies::Fantail => match variant % 2 {
            // Ruby-pearl veil-tail goldfish with luminous translucent tail drapes
            0 => FishPalette {
                outline: [108, 42, 48],
                body_shade: [204, 72, 64],
                body_mid: [246, 118, 92],
                body_hi: [255, 196, 154],
                spot_a: [254, 244, 232],
                spot_b: [232, 62, 68],
                has_spot_b: true,
                fin_base: [252, 218, 206],
                fin_tip: [255, 252, 248],
                eye: [24, 26, 38],
                base_alpha: 0.98,
            },
            // Turquoise-gold opal fantail shimmering in sunlit shallows
            _ => FishPalette {
                outline: [42, 92, 112],
                body_shade: [74, 176, 192],
                body_mid: [132, 224, 224],
                body_hi: [232, 252, 248],
                spot_a: [248, 196, 86],
                spot_b: [255, 244, 198],
                has_spot_b: false,
                fin_base: [188, 242, 242],
                fin_tip: [248, 255, 255],
                eye: [20, 34, 52],
                base_alpha: 0.98,
            },
        },
        FishSpecies::Loach if is_swamp => match variant % 2 {
            // Dark copper-peat whiskered bog catfish
            0 => FishPalette {
                outline: [28, 36, 34],
                body_shade: [54, 62, 48],
                body_mid: [82, 88, 64],
                body_hi: [124, 118, 82],
                spot_a: [138, 102, 64],
                spot_b: [42, 48, 38],
                has_spot_b: true,
                fin_base: [72, 78, 58],
                fin_tip: [112, 114, 86],
                eye: [18, 24, 22],
                base_alpha: 0.92,
            },
            // Mottled olive-slate swamp loach
            _ => FishPalette {
                outline: [26, 40, 40],
                body_shade: [48, 66, 58],
                body_mid: [72, 94, 76],
                body_hi: [108, 128, 98],
                spot_a: [118, 112, 74],
                spot_b: [36, 50, 46],
                has_spot_b: true,
                fin_base: [66, 86, 72],
                fin_tip: [102, 124, 102],
                eye: [18, 26, 26],
                base_alpha: 0.90,
            },
        },
        FishSpecies::Loach => match variant % 2 {
            // Warm sandy-olive bottom loach matching sunlit gravel beds
            0 => FishPalette {
                outline: [68, 64, 52],
                body_shade: [116, 108, 82],
                body_mid: [158, 144, 108],
                body_hi: [204, 186, 140],
                spot_a: [112, 98, 72],
                spot_b: [78, 72, 56],
                has_spot_b: true,
                fin_base: [164, 152, 122],
                fin_tip: [212, 200, 168],
                eye: [24, 24, 24],
                base_alpha: 0.94,
            },
            // Pale bronze-slate dojo loach
            _ => FishPalette {
                outline: [58, 68, 68],
                body_shade: [98, 114, 108],
                body_mid: [142, 158, 144],
                body_hi: [192, 204, 184],
                spot_a: [118, 112, 88],
                spot_b: [68, 82, 78],
                has_spot_b: true,
                fin_base: [148, 164, 152],
                fin_tip: [198, 212, 198],
                eye: [22, 28, 30],
                base_alpha: 0.94,
            },
        },
        FishSpecies::Eel if is_swamp => FishPalette {
            // Glossy dark olive-amber bog eel
            outline: [18, 32, 30],
            body_shade: [36, 56, 46],
            body_mid: [58, 84, 62],
            body_hi: [108, 128, 82],
            spot_a: [146, 134, 78],
            spot_b: [28, 44, 38],
            has_spot_b: true,
            fin_base: [74, 104, 74],
            fin_tip: [134, 158, 104],
            eye: [216, 206, 128],
            base_alpha: 0.90,
        },
        FishSpecies::Eel => FishPalette {
            // Iridescent emerald-sapphire ribbon eel with bright aqua dorsal ribbon
            outline: [14, 48, 74],
            body_shade: [22, 88, 116],
            body_mid: [38, 138, 158],
            body_hi: [92, 206, 202],
            spot_a: [158, 246, 224],
            spot_b: [24, 68, 104],
            has_spot_b: true,
            fin_base: [76, 196, 198],
            fin_tip: [184, 252, 240],
            eye: [248, 232, 148],
            base_alpha: 0.92,
        },
        FishSpecies::Tadpole if is_swamp => FishPalette {
            outline: [18, 24, 20],
            body_shade: [32, 42, 34],
            body_mid: [48, 62, 46],
            body_hi: [82, 98, 68],
            spot_a: [72, 86, 58],
            spot_b: [24, 32, 26],
            has_spot_b: false,
            fin_base: [64, 78, 60],
            fin_tip: [96, 114, 86],
            eye: [12, 18, 16],
            base_alpha: 0.94,
        },
        FishSpecies::Tadpole => FishPalette {
            outline: [18, 28, 38],
            body_shade: [28, 44, 54],
            body_mid: [44, 66, 74],
            body_hi: [78, 116, 118],
            spot_a: [68, 98, 98],
            spot_b: [22, 34, 42],
            has_spot_b: false,
            fin_base: [64, 102, 108],
            fin_tip: [112, 162, 162],
            eye: [10, 18, 24],
            base_alpha: 0.95,
        },
    }
}

/// Samples approximate water color for depth absorption matching `src/water_pixel.wesl`.
fn water_tint_at(depth: f32, scene_kind: WaterSceneKind) -> [f32; 3] {
    let d = depth.clamp(0.0, 1.0);
    let stops: &[(f32, [f32; 3])] = if scene_kind == WaterSceneKind::Swamp {
        &[
            (0.00, [166.0, 150.0, 86.0]),
            (0.20, [120.0, 142.0, 80.0]),
            (0.40, [78.0, 118.0, 86.0]),
            (0.62, [46.0, 84.0, 82.0]),
            (0.85, [24.0, 46.0, 54.0]),
        ]
    } else {
        &[
            (0.00, [148.0, 240.0, 220.0]),
            (0.20, [60.0, 194.0, 200.0]),
            (0.40, [27.0, 138.0, 184.0]),
            (0.62, [20.0, 80.0, 144.0]),
            (0.85, [11.0, 36.0, 84.0]),
        ]
    };
    for pair in stops.windows(2) {
        let (d0, c0) = pair[0];
        let (d1, c1) = pair[1];
        if d <= d1 {
            let t = ((d - d0) / (d1 - d0)).clamp(0.0, 1.0);
            return [
                lerp(c0[0], c1[0], t),
                lerp(c0[1], c1[1], t),
                lerp(c0[2], c1[2], t),
            ];
        }
    }
    stops[stops.len() - 1].1
}

#[inline]
fn blend_rgb(a: [u8; 3], b: [f32; 3], t: f32) -> [u8; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 * (1.0 - k) + b[0] * k).round() as u8,
        (a[1] as f32 * (1.0 - k) + b[1] * k).round() as u8,
        (a[2] as f32 * (1.0 - k) + b[2] * k).round() as u8,
    ]
}

#[inline]
fn scale_rgb(a: [u8; 3], s: f32) -> [u8; 3] {
    [
        (a[0] as f32 * s).clamp(0.0, 255.0).round() as u8,
        (a[1] as f32 * s).clamp(0.0, 255.0).round() as u8,
        (a[2] as f32 * s).clamp(0.0, 255.0).round() as u8,
    ]
}

/// Strictly pixel-locked integer rasterizer for every fish + depth-scaled drop shadows,
/// water palette absorption, cast-shadow dimming, lily pad occlusion, and duckweed veiling!
fn render_fish_pixel_layer(
    school: Option<Res<FishSchool>>,
    sim: Option<Res<WaterSim>>,
    mut images: ResMut<Assets<Image>>,
) {
    let (Some(school), Some(sim)) = (school, sim) else {
        return;
    };
    let Some(mut img) = images.get_mut(&school.image_handle) else {
        return;
    };
    let Some(rgba) = img.data.as_mut() else {
        return;
    };

    render_fish_into_buffer(rgba, &school, &sim);
}

/// Render a single articulated fish (with depth-offset shadow) onto a transparent
/// `canvas_w × canvas_h` RGBA buffer using the project's own `waterflock.rs` species
/// palettes and wave kinematics.
#[allow(clippy::too_many_arguments)]
pub fn render_fish_sprite(
    species: FishSpecies,
    variant: u8,
    scene: WaterSceneKind,
    heading: f32,
    length_px: f32,
    swim_phase: f32,
    depth: f32,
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
    let cx = (canvas_w / 2) as i32;
    let cy = (canvas_h / 2) as i32;
    let dir = Vec2::new(heading.cos(), heading.sin());
    let local_d = depth.clamp(0.05, 0.90);
    let shadow_rgb: [u8; 3] = if scene == WaterSceneKind::Swamp {
        [18, 36, 40]
    } else {
        [11, 36, 84]
    };
    let wag_amp = match species {
        FishSpecies::Eel => 0.135,
        FishSpecies::Tadpole => 0.27,
        FishSpecies::Fantail => 0.19,
        _ => 0.155,
    };
    draw_articulated_fish_shadow(
        &mut rgba,
        cx + 2,
        cy + 2,
        dir,
        length_px,
        species,
        swim_phase,
        wag_amp,
        0.0,
        0.2,
        [shadow_rgb[0], shadow_rgb[1], shadow_rgb[2], 74],
        &set_px,
    );
    let pal = fish_palette(species, variant, scene);
    let wtint = water_tint_at(local_d, scene);
    let absorb = match species {
        FishSpecies::DeepKoi => (0.30 + local_d * 0.25).clamp(0.28, 0.60),
        FishSpecies::Eel => (0.18 + local_d * 0.22).clamp(0.16, 0.48),
        FishSpecies::Loach => (0.12 + local_d * 0.20).clamp(0.10, 0.42),
        _ => (0.04 + local_d * 0.18).clamp(0.04, 0.34),
    };
    draw_articulated_fish(
        &mut rgba,
        cx,
        cy,
        dir,
        length_px,
        species,
        swim_phase,
        wag_amp,
        0.0,
        0.2,
        (variant as u32).wrapping_mul(19).wrapping_add(7),
        pal,
        wtint,
        absorb,
        1.0,
        local_d < 0.38,
        &set_px,
    );
    rgba
}

/// Pure buffer rasterizer (separated from Bevy `Assets<Image>` so unit tests can inspect pixels!).
pub fn render_fish_into_buffer(rgba: &mut [u8], school: &FishSchool, sim: &WaterSim) {
    rgba.fill(0);

    let is_swamp = school.scene_kind == WaterSceneKind::Swamp;
    let shadow_rgb: [u8; 3] = if is_swamp { [18, 36, 40] } else { [11, 36, 84] };

    let set_px = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x < 0 || y < 0 || (x as usize) >= VIEW_WIDTH || (y as usize) >= VIEW_HEIGHT {
            return;
        }
        let idx = sim.vidx(x as usize, y as usize);
        // Never draw fish or shadows over solid banks/boulders OR on top of floating lily pads!
        if sim.view_solid[idx] || sim.view_kinds[idx] == TileKind::LilyPad {
            return;
        }
        let mut out_c = c;
        // In Gloamfen Swamp, gently veil submerged fish beneath floating duckweed mats.
        if is_swamp && idx < sim.view_swamp_veg.len() && sim.view_swamp_veg[idx][0] > 76 {
            let cov = ((sim.view_swamp_veg[idx][0] as f32 - 76.0) / 179.0).clamp(0.0, 1.0);
            let duck = [84.0, 114.0, 68.0];
            let rgb = blend_rgb([out_c[0], out_c[1], out_c[2]], duck, 0.35 + cov * 0.40);
            out_c = [
                rgb[0],
                rgb[1],
                rgb[2],
                (out_c[3] as f32 * (1.0 - cov * 0.32)).round() as u8,
            ];
        }
        let off = idx * 4;
        if out_c[3] == 255 || buf[off + 3] == 0 {
            buf[off..off + 4].copy_from_slice(&out_c);
        } else {
            let a = out_c[3] as f32 / 255.0;
            buf[off] = (buf[off] as f32 * (1.0 - a) + out_c[0] as f32 * a).round() as u8;
            buf[off + 1] = (buf[off + 1] as f32 * (1.0 - a) + out_c[1] as f32 * a).round() as u8;
            buf[off + 2] = (buf[off + 2] as f32 * (1.0 - a) + out_c[2] as f32 * a).round() as u8;
            buf[off + 3] = buf[off + 3].max(out_c[3]);
        }
    };

    // Pass 1: Depth-scaled offset seabed drop shadows (sunlit top-left -> shadow down-right)
    for f in &school.fish {
        let local_d = sim.wading_depth(f.pos.x, f.pos.y).clamp(0.05, 0.90);
        let float_h = (local_d * 5.8 + 0.8) * (1.0 - f.z_depth * 0.42);
        let sh_ox = (float_h * 0.95).round() as i32;
        let sh_oy = (float_h * 0.80).round() as i32;
        let sh_alpha = match f.species {
            FishSpecies::DeepKoi => (58.0 - local_d * 20.0).clamp(24.0, 60.0) as u8,
            FishSpecies::ShallowKoi => (92.0 - local_d * 46.0 - f.z_depth * 18.0).clamp(32.0, 96.0) as u8,
            FishSpecies::Minnow => (74.0 - local_d * 34.0).clamp(26.0, 76.0) as u8,
            FishSpecies::Fantail => (82.0 - local_d * 40.0).clamp(28.0, 84.0) as u8,
            FishSpecies::Loach => (64.0 - local_d * 18.0).clamp(28.0, 66.0) as u8,
            FishSpecies::Eel => (68.0 - local_d * 24.0).clamp(26.0, 70.0) as u8,
            FishSpecies::Tadpole => (58.0 - local_d * 22.0).clamp(22.0, 60.0) as u8,
        };
        let dir = Vec2::new(f.heading.cos(), f.heading.sin());
        let wag_amp = if f.panic_timer > 0.0 {
            match f.species {
                FishSpecies::Eel => 0.16,
                FishSpecies::Tadpole => 0.30,
                _ => 0.22,
            }
        } else if f.hover_timer > 0.0 {
            match f.species {
                FishSpecies::Eel => 0.10,
                FishSpecies::Tadpole => 0.18,
                _ => 0.09,
            }
        } else {
            match f.species {
                FishSpecies::Eel => 0.13,
                FishSpecies::Tadpole => 0.26,
                FishSpecies::Fantail => 0.18,
                _ => 0.15,
            }
        };
        draw_articulated_fish_shadow(
            rgba,
            f.pos.x.round() as i32 + sh_ox,
            f.pos.y.round() as i32 + sh_oy,
            dir,
            f.length_px * (0.90 + local_d * 0.08),
            f.species,
            f.swim_phase,
            wag_amp,
            f.turn_rate,
            f.fin_flare,
            [shadow_rgb[0], shadow_rgb[1], shadow_rgb[2], sh_alpha],
            &set_px,
        );
    }

    // Pass 2: Deep/Bottom -> Mid -> Shallow/Surface
    for target_species in [
        FishSpecies::Loach,
        FishSpecies::Eel,
        FishSpecies::DeepKoi,
        FishSpecies::ShallowKoi,
        FishSpecies::Fantail,
        FishSpecies::Minnow,
        FishSpecies::Tadpole,
    ] {
        for f in &school.fish {
            if f.species != target_species {
                continue;
            }
            let dir = Vec2::new(f.heading.cos(), f.heading.sin());
            let pal = fish_palette(f.species, f.variant, school.scene_kind);
            let local_d = sim.wading_depth(f.pos.x, f.pos.y).clamp(0.05, 0.90);
            let ix = f.pos.x.round().clamp(0.0, (VIEW_WIDTH - 1) as f32) as usize;
            let iy = f.pos.y.round().clamp(0.0, (VIEW_HEIGHT - 1) as f32) as usize;
            let world_shade = sim.view_shadow[sim.vidx(ix, iy)].clamp(0.0, 1.0);

            // Water absorption shifts submerged fish softly toward the local water band color
            let absorb = match f.species {
                FishSpecies::DeepKoi => (0.34 + local_d * 0.30 + f.z_depth * 0.16).clamp(0.32, 0.68),
                FishSpecies::Eel => (0.20 + local_d * 0.28 + f.z_depth * 0.16).clamp(0.18, 0.56),
                FishSpecies::Loach => (0.14 + local_d * 0.26 + f.z_depth * 0.16).clamp(0.12, 0.48),
                FishSpecies::ShallowKoi | FishSpecies::Fantail => {
                    (0.04 + local_d * 0.24 + f.z_depth * 0.22).clamp(0.04, 0.44)
                }
                FishSpecies::Minnow | FishSpecies::Tadpole => {
                    (0.05 + local_d * 0.22 + f.z_depth * 0.18).clamp(0.04, 0.38)
                }
            };
            let wtint = water_tint_at(local_d, school.scene_kind);
            let shade_mul = 1.0 - world_shade * 0.26;
            let wag_amp = if f.panic_timer > 0.0 {
                match f.species {
                    FishSpecies::Eel => 0.16,
                    FishSpecies::Tadpole => 0.32,
                    _ => 0.24,
                }
            } else if f.hover_timer > 0.0 {
                match f.species {
                    FishSpecies::Eel => 0.10,
                    FishSpecies::Tadpole => 0.20,
                    _ => 0.085,
                }
            } else {
                match f.species {
                    FishSpecies::Eel => 0.135,
                    FishSpecies::Tadpole => 0.27,
                    FishSpecies::Fantail => 0.19,
                    _ => 0.155,
                }
            };
            let show_glint = !matches!(f.species, FishSpecies::DeepKoi | FishSpecies::Loach)
                && ((local_d < 0.32 && f.z_depth < 0.34) || f.state == FishState::SurfaceRise);

            draw_articulated_fish(
                rgba,
                f.pos.x.round() as i32,
                f.pos.y.round() as i32,
                dir,
                f.length_px,
                f.species,
                f.swim_phase,
                wag_amp,
                f.turn_rate,
                f.fin_flare,
                f.pattern_seed,
                pal,
                wtint,
                absorb,
                shade_mul,
                show_glint,
                &set_px,
            );
        }
    }
}

/// Computes signed lateral centerline offset from turn curvature + travelling wave.
/// Uses carangiform wave for fish, anguilliform full-body ribbon wave for eels, and whippy tail for tadpoles.
#[inline]
fn spine_offset_species(
    u: f32,
    len_px: f32,
    species: FishSpecies,
    swim_phase: f32,
    wag_amp: f32,
    turn_rate: f32,
) -> f32 {
    let s = ((1.0 - u) * 0.5).clamp(0.0, 1.15);
    let (env, wave_k) = match species {
        // Serpentine full-body ribbon undulation
        FishSpecies::Eel => (0.28 + 0.72 * s, 7.6),
        // Round quiet head, whipping slender tail
        FishSpecies::Tadpole => {
            let tail_mask = smoothstep(0.15, 0.70, s);
            (0.02 + 0.98 * tail_mask, 5.8)
        }
        _ => (0.03 + 0.97 * s * s * s.sqrt(), 4.2),
    };
    let wave = (swim_phase - s * wave_k).sin() * env * wag_amp * len_px;
    let clamped_turn = turn_rate.clamp(-4.0, 4.0);
    let uc = u.clamp(-1.05, 1.0);
    let bend_curve = clamped_turn * 0.042 * len_px * (uc * uc - 0.15);
    wave + bend_curve
}

#[cfg(test)]
#[inline]
fn spine_offset(u: f32, len_px: f32, swim_phase: f32, wag_amp: f32, turn_rate: f32) -> f32 {
    spine_offset_species(u, len_px, FishSpecies::ShallowKoi, swim_phase, wag_amp, turn_rate)
}

/// Smooth anatomical half-width profile & fin classification per species.
#[inline]
fn body_profile(
    u: f32,
    wp: f32,
    len_px: f32,
    species: FishSpecies,
    fin_flare: f32,
) -> (f32, bool, bool) {
    match species {
        FishSpecies::Eel => {
            // Long slender ribbon tapering gradually from rounded head to pointed tail
            if u > 0.96 || u < -1.16 {
                return (0.0, false, false);
            }
            let t = ((u + 1.16) / 2.12).clamp(0.0, 1.0);
            let bw = len_px * 0.072 * (t.powf(0.45) * PI).sin().max(0.18 * t);
            // Undulating translucent dorsal ribbon fin edge
            let ribbon = u < 0.52 && wp.abs() > bw && wp.abs() <= bw + 0.72;
            (bw, ribbon, u < -0.92)
        }
        FishSpecies::Tadpole => {
            // Plump tiny round head transitioning sharply into a whisper-thin tail
            if u > 0.15 {
                let ht = ((u - 0.15) / 0.85).clamp(0.0, 1.0);
                let bw = len_px * 0.30 * (ht * PI).sin().max(0.0);
                (bw, false, false)
            } else {
                let tt = ((0.15 - u) / 1.32).clamp(0.0, 1.0);
                let bw = (len_px * 0.12 * (1.0 - tt * 0.78)).max(0.45);
                (bw, false, true)
            }
        }
        FishSpecies::Loach => {
            // Elongated cylindrical bottom-dweller + subtle front barbels (whiskers)
            if u > -0.62 {
                let ht = ((u + 0.62) / 1.62).clamp(0.0, 1.0);
                let bw = len_px * 0.145 * (ht.powf(0.55) * PI).sin().max(0.0);
                let pect = (u - 0.28).abs() < 0.16
                    && wp.abs() > bw
                    && wp.abs() <= bw + len_px * lerp(0.07, 0.13, fin_flare);
                // Adorable front whiskers poking sideways near the snout!
                let barbel = u > 0.80 && u < 1.06 && wp.abs() > bw * 0.65 && wp.abs() <= bw + 1.55;
                (bw, pect || barbel, false)
            } else {
                let tt = ((-0.62 - u) / 0.54).clamp(0.0, 1.0);
                let bw = len_px * (0.06 + 0.08 * tt);
                (bw, false, true)
            }
        }
        FishSpecies::Fantail => {
            // Chubby heart/diamond body with extra-long billowing double veil-tail!
            if u > -0.34 {
                let ht = ((u + 0.34) / 1.34).clamp(0.0, 1.0);
                let bw = len_px * 0.33 * (ht.powf(0.68) * PI).sin();
                let pect = (u - 0.16).abs() < 0.24
                    && wp.abs() > bw
                    && wp.abs() <= bw + len_px * lerp(0.14, 0.26, fin_flare);
                (bw, pect, false)
            } else {
                let tt = ((-0.34 - u) / 0.88).clamp(0.0, 1.0);
                let spread = len_px * (0.08 + 0.28 * tt.powf(0.85));
                let in_notch = u < -0.78 && wp.abs() < (-0.78 - u) * len_px * 0.42;
                (if in_notch { 0.0 } else { spread }, false, !in_notch)
            }
        }
        _ => {
            let is_minnow = species == FishSpecies::Minnow;
            let max_half_w = if is_minnow {
                len_px * 0.21
            } else {
                len_px * 0.265
            };
            if u > -0.46 {
                let ht = ((u + 0.46) / 1.46).clamp(0.0, 1.0);
                let shape = (ht.powf(0.72) * PI).sin();
                let bw = max_half_w * shape;

                let sweep = if is_minnow {
                    lerp(0.08, 0.17, fin_flare)
                } else {
                    lerp(0.11, 0.23, fin_flare)
                };
                let pect_center = lerp(0.08, 0.22, fin_flare);
                let pect_len = if is_minnow { 0.16 } else { 0.23 };
                let in_pect = (u - pect_center).abs() < pect_len
                    && wp.abs() > bw
                    && wp.abs()
                        <= bw
                            + len_px
                                * sweep
                                * (0.45 + 0.55 * (1.0 - ((u - pect_center).abs() / pect_len)));

                let in_pelvic = !is_minnow
                    && (u + 0.20).abs() < 0.11
                    && wp.abs() > bw
                    && wp.abs() <= bw + len_px * (0.06 + 0.05 * fin_flare);

                (bw, in_pect || in_pelvic, false)
            } else {
                let tt = ((-0.46 - u) / 0.72).clamp(0.0, 1.0);
                let spread = if is_minnow {
                    len_px * (0.06 + 0.15 * tt)
                } else {
                    len_px * (0.055 + 0.19 * tt.powf(0.92))
                };
                let notch_depth = if is_minnow { -0.90 } else { -0.86 };
                let in_notch = u < notch_depth && wp.abs() < (notch_depth - u) * len_px * 0.34;
                (if in_notch { 0.0 } else { spread }, false, !in_notch)
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_articulated_fish_shadow<F>(
    rgba: &mut [u8],
    cx: i32,
    cy: i32,
    dir: Vec2,
    len_px: f32,
    species: FishSpecies,
    swim_phase: f32,
    wag_amp: f32,
    turn_rate: f32,
    fin_flare: f32,
    color: [u8; 4],
    set_px: &F,
) where
    F: Fn(&mut [u8], i32, i32, [u8; 4]),
{
    let fwd = dir.normalize_or(Vec2::X);
    let right = Vec2::new(-fwd.y, fwd.x);
    let r_bound = (len_px * 0.62).ceil() as i32 + 2;

    for dy in -r_bound..=r_bound {
        for dx in -r_bound..=r_bound {
            let along = dx as f32 * fwd.x + dy as f32 * fwd.y;
            let perp = dx as f32 * right.x + dy as f32 * right.y;
            let u = along / (len_px * 0.5);
            if u < -1.20 || u > 1.02 {
                continue;
            }
            let wp = perp - spine_offset_species(u, len_px, species, swim_phase, wag_amp, turn_rate);
            let (half_w, is_side_fin, is_tail) = body_profile(u, wp, len_px, species, fin_flare);
            if wp.abs() <= half_w.max(0.55) || is_side_fin || (is_tail && wp.abs() <= half_w) {
                set_px(rgba, cx + dx, cy + dy, color);
            }
        }
    }
}

/// Evaluates organic seeded koi markings in body-local `(u, wp_norm)` so spots bend WITH the spine.
fn sample_koi_marking(u: f32, wp_norm: f32, seed: u32, has_spot_b: bool) -> u8 {
    let mut best = 0u8;
    // 2 primary organic saddle blotches
    for k in 0..2u32 {
        let cu = lerp(-0.24, 0.56, hash_u32(seed.wrapping_add(k * 97 + 11)));
        let cw = lerp(-0.34, 0.34, hash_u32(seed.wrapping_add(k * 53 + 29)));
        let ru = lerp(0.24, 0.42, hash_u32(seed.wrapping_add(k * 31 + 7)));
        let rw = lerp(0.48, 0.82, hash_u32(seed.wrapping_add(k * 71 + 43)));
        let du = (u - cu) / ru;
        let dw = (wp_norm - cw) / rw;
        if du * du + dw * dw <= 1.0 {
            best = 1;
        }
    }
    // Optional tiny contrasting sumi/accent speckles
    if has_spot_b {
        for k in 0..2u32 {
            let cu = lerp(-0.28, 0.48, hash_u32(seed.wrapping_add(k * 131 + 211)));
            let cw = lerp(-0.48, 0.48, hash_u32(seed.wrapping_add(k * 89 + 163)));
            let du = (u - cu) / 0.16;
            let dw = (wp_norm - cw) / 0.32;
            if du * du + dw * dw <= 1.0 {
                best = 2;
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn draw_articulated_fish<F>(
    rgba: &mut [u8],
    cx: i32,
    cy: i32,
    dir: Vec2,
    len_px: f32,
    species: FishSpecies,
    swim_phase: f32,
    wag_amp: f32,
    turn_rate: f32,
    fin_flare: f32,
    pattern_seed: u32,
    pal: FishPalette,
    water_tint: [f32; 3],
    absorb: f32,
    shade_mul: f32,
    show_glint: bool,
    set_px: &F,
) where
    F: Fn(&mut [u8], i32, i32, [u8; 4]),
{
    let fwd = dir.normalize_or(Vec2::X);
    let right = Vec2::new(-fwd.y, fwd.x);
    let is_minnow = matches!(species, FishSpecies::Minnow | FishSpecies::Tadpole);
    let r_bound = (len_px * 0.66).ceil() as i32 + 2;
    let sun_dir = Vec2::new(-0.62, -0.78).normalize();
    let alpha_body = (pal.base_alpha * (1.0 - absorb * 0.24) * 255.0)
        .clamp(110.0, 255.0)
        .round() as u8;
    let alpha_fin = (pal.base_alpha * (0.76 - absorb * 0.22) * 255.0)
        .clamp(78.0, 224.0)
        .round() as u8;
    let alpha_outline = (pal.base_alpha * (0.58 - absorb * 0.20) * 255.0)
        .clamp(60.0, 175.0)
        .round() as u8;

    let finish = |rgb: [u8; 3], a: u8| -> [u8; 4] {
        let tinted = blend_rgb(scale_rgb(rgb, shade_mul), water_tint, absorb);
        [tinted[0], tinted[1], tinted[2], a]
    };

    for dy in -r_bound..=r_bound {
        for dx in -r_bound..=r_bound {
            let along = dx as f32 * fwd.x + dy as f32 * fwd.y;
            let perp = dx as f32 * right.x + dy as f32 * right.y;
            let u = along / (len_px * 0.5);
            if u < -1.24 || u > 1.08 {
                continue;
            }
            let wp = perp - spine_offset_species(u, len_px, species, swim_phase, wag_amp, turn_rate);
            let (half_w, is_side_fin, is_tail) = body_profile(u, wp, len_px, species, fin_flare);
            let body_w = half_w.max(0.55);

            // 1. Pectoral / pelvic / barbels / ribbon / forked caudal fins
            if is_side_fin || (is_tail && wp.abs() <= half_w) {
                let fin_t = if is_tail {
                    ((-0.34 - u) / 0.88).clamp(0.0, 1.0)
                } else {
                    ((wp.abs() - half_w) / (len_px * 0.24)).clamp(0.0, 1.0)
                };
                // Subtle delicate ray shimmer on tail
                let ray_hi = is_tail && ((wp * 2.1).sin() > 0.35);
                let base_rgb = if fin_t > 0.52 || ray_hi {
                    pal.fin_tip
                } else {
                    pal.fin_base
                };
                let fa = ((alpha_fin as f32) * (1.0 - fin_t * 0.28)).round() as u8;
                set_px(rgba, cx + dx, cy + dy, finish(base_rgb, fa));
                continue;
            }

            // 2. Solid anatomical body with 3-tone sunlit shading, organic markings, ridge & eyes
            let body_u_min = match species {
                FishSpecies::Eel => -0.95,
                FishSpecies::Loach => -0.62,
                FishSpecies::Fantail => -0.34,
                FishSpecies::Tadpole => 0.12,
                _ => -0.46,
            };
            if u > body_u_min && wp.abs() <= body_w {
                let wp_norm = (wp / body_w.max(0.01)).clamp(-1.0, 1.0);
                let flank_world = right * wp_norm;
                let sun_dot = flank_world.dot(sun_dir);

                // Crisp tiny eyes positioned symmetrically near snout
                let eye_u = match species {
                    FishSpecies::Eel => 0.78,
                    FishSpecies::Loach => 0.68,
                    FishSpecies::Tadpole => 0.58,
                    FishSpecies::Minnow => 0.56,
                    _ => 0.62,
                };
                let eye_w = if is_minnow { 0.42 } else { 0.56 };
                if !is_minnow
                    && (u - eye_u).abs() < 0.13
                    && wp_norm.abs() > 0.30
                    && (wp_norm.abs() - eye_w).abs() < 0.30
                {
                    set_px(rgba, cx + dx, cy + dy, finish(pal.eye, alpha_body));
                    continue;
                }
                if is_minnow && (u - eye_u).abs() < 0.17 && wp_norm.abs() > 0.34 && len_px >= 6.5 {
                    set_px(rgba, cx + dx, cy + dy, finish(pal.eye, alpha_body));
                    continue;
                }

                // Determine pigment layer before directional shading
                let mut rgb = if sun_dot > 0.22 || wp_norm.abs() < 0.28 {
                    pal.body_hi
                } else if sun_dot > -0.28 {
                    pal.body_mid
                } else {
                    pal.body_shade
                };

                if species == FishSpecies::Minnow {
                    // Subtle shimmering dorsal stripe along spine
                    if wp_norm.abs() < 0.30 && u > -0.25 && u < 0.55 {
                        rgb = pal.spot_a;
                    } else if wp_norm.abs() > 0.72 && u > -0.30 && u < 0.45 {
                        rgb = pal.spot_b;
                    }
                } else if species == FishSpecies::Eel {
                    // Cross-bands & glowing aqua dorsal ribbon along serpentine back
                    let band = (u * 7.5 + hash_u32(pattern_seed) * 4.0).sin() > 0.45;
                    if wp_norm.abs() < 0.28 {
                        rgb = pal.spot_a;
                    } else if band {
                        rgb = pal.spot_b;
                    }
                } else if species == FishSpecies::Loach {
                    // Subtle mottled stone-camouflage saddles along back
                    if ((u * 9.0 + hash_u32(pattern_seed) * 6.0).sin() > 0.22) && wp_norm.abs() < 0.70
                    {
                        rgb = pal.spot_a;
                    }
                } else if species == FishSpecies::Tadpole {
                    // Soft sunlit head highlight
                    if wp_norm.abs() < 0.38 && u > 0.32 {
                        rgb = pal.body_hi;
                    }
                } else {
                    let mark = sample_koi_marking(u, wp_norm, pattern_seed, pal.has_spot_b);
                    if mark == 1 {
                        rgb = if sun_dot < -0.32 {
                            scale_rgb(pal.spot_a, 0.84)
                        } else {
                            pal.spot_a
                        };
                    } else if mark == 2 {
                        rgb = pal.spot_b;
                    }
                    // Subtle sunlit dorsal fin ridge down the spine
                    if u > -0.30 && u < 0.28 && wp.abs() < 0.48 {
                        rgb = blend_rgb(rgb, [255.0, 252.0, 240.0], 0.30);
                    }
                }

                // Tiny crisp sunlit surface glint right along the shallow crest
                if show_glint && u > 0.10 && u < 0.46 && wp.abs() < 0.55 && sun_dot > -0.10 {
                    rgb = blend_rgb(rgb, [255.0, 255.0, 248.0], 0.55);
                }

                set_px(rgba, cx + dx, cy + dy, finish(rgb, alpha_body));
                continue;
            }

            // 3. Delicate water-harmonized contour outline (enhances readability over bright shoals)
            if !is_minnow && u > body_u_min && wp.abs() <= body_w + 0.85 {
                set_px(rgba, cx + dx, cy + dy, finish(pal.outline, alpha_outline));
            }
        }
    }
}

// ============================================================================
// HEADLESS POND FISH TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::water::{SIM_HEIGHT, SIM_WIDTH};

    fn test_water() -> WaterSim {
        WaterSim::new(
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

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
    fn koi_stay_spread_across_pond_territories() {
        let mut sim = test_water();
        // Pick a deterministic seed that includes multiple ShallowKoi so we test territory spread.
        let mut school = (1u64..64)
            .map(|s| FishSchool::spawn_with_seed(&sim, Handle::default(), s))
            .find(|sc| {
                sc.fish
                    .iter()
                    .filter(|f| f.species == FishSpecies::ShallowKoi)
                    .count()
                    >= 2
            })
            .expect("expected at least one seed with >=2 shallow koi in Cenote");

        for _ in 0..480 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::ZERO, false, &[]);
        }

        let koi: Vec<Vec2> = school
            .fish
            .iter()
            .filter(|f| f.species == FishSpecies::ShallowKoi)
            .map(|f| f.pos)
            .collect();
        let min_x = koi.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let max_x = koi.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        let min_y = koi.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let max_y = koi.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        let span = ((max_x - min_x).powi(2) + (max_y - min_y).powi(2)).sqrt();

        assert!(
            span > 45.0,
            "expected shallow koi to stay spread across distinct coves (span={span:.1}, x={min_x:.1}..{max_x:.1}, y={min_y:.1}..{max_y:.1})"
        );
    }

    #[test]
    fn fish_flees_wading_player() {
        let mut sim = test_water();
        let mut rng = 42u64;
        let boid = FishBoid::new(
            Vec2::new(210.0, 150.0),
            Vec2::new(-14.0, 0.0),
            Vec2::new(210.0, 150.0),
            FishSpecies::ShallowKoi,
            0,
            0.0,
            5.0,
            0.0,
            Vec2::NEG_X,
            0.0,
            10.0,
            0.4,
            1234,
            &mut rng,
        );
        let mut school = FishSchool {
            scene_revision: sim.scene_revision,
            scene_kind: sim.scene_kind,
            fish: vec![boid],
            elapsed: 0.0,
            rng_state: 7,
            image_handle: Handle::default(),
            prev_player_pos: Vec2::new(192.0, 150.0),
            player_still_time: 0.0,
            lily_spots: Vec::new(),
        };

        for _ in 0..12 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::new(192.0, 150.0), true, &[]);
        }
        let f = &school.fish[0];
        assert!(
            f.vel.x > 0.0,
            "expected koi to reverse away from wading player (vel={:?})",
            f.vel
        );
        assert!(f.panic_timer > 0.0, "expected koi to enter panic flee state");
        assert_eq!(f.state, FishState::Flee);
    }

    #[test]
    fn minnow_school_triggers_staggered_alarm_cascade() {
        let mut sim = test_water();
        let mut rng = 99u64;
        let lead = FishBoid::new(
            Vec2::new(260.0, 140.0),
            Vec2::new(18.0, 0.0),
            Vec2::new(260.0, 140.0),
            FishSpecies::Minnow,
            0,
            0.0,
            4.0,
            0.0,
            Vec2::X,
            0.0,
            6.5,
            0.2,
            11,
            &mut rng,
        );
        let mate = FishBoid::new(
            Vec2::new(286.0, 140.0),
            Vec2::new(18.0, 0.0),
            Vec2::new(260.0, 140.0),
            FishSpecies::Minnow,
            1,
            1.0,
            4.0,
            0.0,
            Vec2::X,
            0.0,
            6.5,
            0.2,
            22,
            &mut rng,
        );
        let mut school = FishSchool {
            scene_revision: sim.scene_revision,
            scene_kind: sim.scene_kind,
            fish: vec![lead, mate],
            elapsed: 0.0,
            rng_state: 13,
            image_handle: Handle::default(),
            prev_player_pos: Vec2::ZERO,
            player_still_time: 0.0,
            lily_spots: Vec::new(),
        };

        // Splash startles ONLY the lead minnow (radius 18px does not reach mate 26px away)
        school.step_boids(
            1.0 / 60.0,
            &mut sim,
            Vec2::ZERO,
            false,
            &[(255.0, 140.0, 18.0)],
        );
        assert!(school.fish[0].panic_timer > 0.0, "lead should panic immediately");
        assert!(
            school.fish[1].alarm_delay > 0.0,
            "neighbor minnow should receive staggered alarm delay"
        );

        // Advance past alarm delay — neighbor catches the startle wave!
        for _ in 0..20 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::ZERO, false, &[]);
        }
        assert!(
            school.fish[1].panic_timer > 0.0,
            "neighbor minnow should cascade into flee after alarm delay"
        );
    }

    #[test]
    fn bold_koi_becomes_curious_near_still_player() {
        let mut sim = test_water();
        let mut rng = 77u64;
        let koi = FishBoid::new(
            Vec2::new(260.0, 150.0),
            Vec2::new(-10.0, 0.0),
            Vec2::new(260.0, 150.0),
            FishSpecies::ShallowKoi,
            0,
            0.0,
            6.0,
            0.0,
            Vec2::NEG_X,
            0.0,
            11.0,
            0.9,
            55,
            &mut rng,
        );
        let mut school = FishSchool {
            scene_revision: sim.scene_revision,
            scene_kind: sim.scene_kind,
            fish: vec![koi],
            elapsed: 0.0,
            rng_state: 77,
            image_handle: Handle::default(),
            prev_player_pos: Vec2::new(198.0, 150.0),
            player_still_time: 1.8,
            lily_spots: Vec::new(),
        };

        school.step_boids(1.0 / 60.0, &mut sim, Vec2::new(198.0, 150.0), true, &[]);
        assert_eq!(school.fish[0].state, FishState::Curious);
        assert_eq!(school.fish[0].panic_timer, 0.0);
    }

    #[test]
    fn swim_phase_advances_continuously_without_backwards_jumps() {
        let mut sim = test_water();
        let mut school = FishSchool::spawn_default(&sim, Handle::default());
        let mut prev_phases: Vec<f32> = school.fish.iter().map(|f| f.swim_phase).collect();

        for _ in 0..90 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::ZERO, false, &[]);
            for (i, f) in school.fish.iter().enumerate() {
                let d = (f.swim_phase - prev_phases[i]).rem_euclid(TAU * 64.0);
                assert!(
                    d > 0.01 && d < 1.2,
                    "fish {i} swim_phase jumped unexpectedly by {d:.3}"
                );
                prev_phases[i] = f.swim_phase;
            }
        }
    }

    #[test]
    fn renderer_occludes_fish_pixels_under_lily_pads_and_draws_rich_koi() {
        let sim = test_water();
        let school = FishSchool::spawn_default(&sim, Handle::default());
        let mut buf = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        render_fish_into_buffer(&mut buf, &school, &sim);

        let mut opaque_px = 0usize;
        for y in 0..VIEW_HEIGHT {
            for x in 0..VIEW_WIDTH {
                let idx = sim.vidx(x, y);
                let a = buf[idx * 4 + 3];
                if a > 0 {
                    opaque_px += 1;
                    assert!(
                        !sim.view_solid[idx],
                        "fish rendered on solid pixel ({x}, {y})"
                    );
                    assert_ne!(
                        sim.view_kinds[idx],
                        TileKind::LilyPad,
                        "fish rendered ON TOP of lily pad ({x}, {y})"
                    );
                }
            }
        }
        assert!(
            opaque_px > 120,
            "expected crisp rendered fish pixels in Cenote, got {opaque_px}"
        );
    }

    #[test]
    fn fish_stay_inside_water_bounds() {
        let mut sim = test_water();
        let mut school = FishSchool::spawn_default(&sim, Handle::default());

        for _ in 0..420 {
            school.step_boids(1.0 / 60.0, &mut sim, Vec2::new(132.0, 158.0), true, &[]);
        }

        for (i, f) in school.fish.iter().enumerate() {
            let ix = f.pos.x.round() as i32;
            let iy = f.pos.y.round() as i32;
            assert!(
                sim.in_view_bounds(ix, iy),
                "fish {i} left canvas at ({ix}, {iy})"
            );
            let idx = sim.vidx(ix as usize, iy as usize);
            assert!(
                !sim.view_solid[idx],
                "fish {i} beached on solid tile at ({ix}, {iy})"
            );
        }
    }

    #[test]
    fn river_spawns_no_fish() {
        let sim = test_scene(WaterSceneKind::River);
        let school = FishSchool::spawn_default(&sim, Handle::default());
        assert!(school.fish.is_empty(), "expected no fish in River scene");
        assert_eq!(school.scene_revision, sim.scene_revision);
    }

    #[test]
    fn beach_spawns_no_fish() {
        let sim = test_scene(WaterSceneKind::Beach);
        let school = FishSchool::spawn_default(&sim, Handle::default());
        assert!(school.fish.is_empty(), "expected no fish in Beach scene");
        assert_eq!(school.scene_revision, sim.scene_revision);
    }

    #[test]
    fn swamp_spawns_bog_fish_in_open_water() {
        let sim = test_scene(WaterSceneKind::Swamp);
        let hab = measure_water_habitat(&sim);
        let (max_fish, max_sp) = fish_capacity_for_area(hab.open_water_px);
        let school = FishSchool::spawn_default(&sim, Handle::default());
        assert!(
            !school.fish.is_empty() && school.fish.len() <= max_fish,
            "expected sparse swamp fish count in 1..={max_fish}, got {}",
            school.fish.len()
        );
        assert_eq!(school.scene_revision, sim.scene_revision);
        for (i, f) in school.fish.iter().enumerate() {
            let ix = f.pos.x.round() as i32;
            let iy = f.pos.y.round() as i32;
            assert!(
                sim.in_view_bounds(ix, iy) && !sim.view_solid[sim.vidx(ix as usize, iy as usize)],
                "swamp fish {i} spawned on solid tile at ({ix}, {iy})"
            );
            assert!(
                !matches!(f.species, FishSpecies::ShallowKoi | FishSpecies::Fantail),
                "ornamental {:?} should not spawn in Swamp",
                f.species
            );
        }
        let swamp_species: std::collections::HashSet<_> = school
            .fish
            .iter()
            .map(|f| std::mem::discriminant(&f.species))
            .collect();
        assert!(
            swamp_species.len() <= max_sp,
            "expected subset <= {max_sp} species in Swamp, got {}",
            swamp_species.len()
        );
        // Verify swamp bog koi use olive/muted hues rather than bright cenote blue
        let bog_pal = fish_palette(FishSpecies::DeepKoi, 0, WaterSceneKind::Swamp);
        assert!(
            bog_pal.body_mid[1] > bog_pal.body_mid[2],
            "expected olive-green swamp carp hue, got {:?}",
            bog_pal.body_mid
        );
    }

    #[test]
    fn procedural_fish_scales_for_small_bodies_and_varies_subsets() {
        assert_eq!(fish_capacity_for_area(500), (0, 0));
        assert!(fish_capacity_for_area(1_800).0 <= 2);
        assert!(fish_capacity_for_area(5_000).0 <= 5);
        assert!(fish_capacity_for_area(14_000).0 <= 11);

        for kind in [WaterSceneKind::Cenote, WaterSceneKind::Pond] {
            let sim = test_scene(kind);
            let hab = measure_water_habitat(&sim);
            let (max_fish, max_sp) = fish_capacity_for_area(hab.open_water_px);
            let mut distinct_sets = std::collections::HashSet::new();
            for seed in 1u64..=20 {
                let sc = FishSchool::spawn_with_seed(&sim, Handle::default(), seed);
                assert!(
                    sc.fish.len() <= max_fish,
                    "{kind:?} seed {seed}: {} fish exceeded cap {max_fish}",
                    sc.fish.len()
                );
                let mut sp_mask = 0u8;
                for f in &sc.fish {
                    sp_mask |= 1u8 << (f.species as u8);
                }
                let sp_count = sp_mask.count_ones() as usize;
                assert!(
                    sp_count <= max_sp && sp_count < 7,
                    "{kind:?} seed {seed}: expected subset (<= {max_sp} and < 7), got {sp_count}"
                );
                distinct_sets.insert(sp_mask);
            }
            assert!(
                distinct_sets.len() >= 4,
                "{kind:?}: expected procedural species variety across seeds, got {} unique subsets",
                distinct_sets.len()
            );
        }
    }

    #[test]
    fn turn_curvature_bends_into_turn_and_koi_have_rich_tones() {
        // Positive turn_rate (turning toward +right): nose & tail shift +right, midbody bows -right
        let nose = spine_offset(1.0, 12.0, 0.0, 0.0, 3.0);
        let mid = spine_offset(0.0, 12.0, 0.0, 0.0, 3.0);
        let tail = spine_offset(-1.0, 12.0, 0.0, 0.0, 3.0);
        assert!(nose > 0.0, "nose should curve into right turn, got {nose}");
        assert!(tail > 0.0, "tail should trail inside right turn, got {tail}");
        assert!(mid < 0.0, "midbody should bow outward, got {mid}");

        // Render one Kohaku koi straight and ensure it has shaded multi-tone pixel richness
        let sim = test_water();
        let mut buf = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        let pal = fish_palette(FishSpecies::ShallowKoi, 0, WaterSceneKind::Cenote);
        let mut distinct = std::collections::HashSet::new();
        let set_px = |b: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
            if x >= 0 && y >= 0 && (x as usize) < VIEW_WIDTH && (y as usize) < VIEW_HEIGHT {
                let off = (y as usize * VIEW_WIDTH + x as usize) * 4;
                b[off..off + 4].copy_from_slice(&c);
            }
        };
        draw_articulated_fish(
            &mut buf,
            240,
            135,
            Vec2::X,
            11.5,
            FishSpecies::ShallowKoi,
            0.4,
            0.14,
            0.0,
            0.65,
            12345,
            pal,
            [60.0, 194.0, 200.0],
            0.12,
            1.0,
            true,
            &set_px,
        );
        for px in buf.chunks_exact(4) {
            if px[3] > 0 {
                distinct.insert([px[0], px[1], px[2]]);
            }
        }
        assert!(
            distinct.len() >= 6,
            "expected multi-tone shaded koi (>=6 colors), got {}",
            distinct.len()
        );
        // Pond and Cenote draw from a procedural subset of the 7 species rather than all at once.
        let pond = test_scene(WaterSceneKind::Pond);
        let pond_hab = measure_water_habitat(&pond);
        let (pond_max, _) = fish_capacity_for_area(pond_hab.open_water_px);
        let pond_school = FishSchool::spawn_default(&pond, Handle::default());
        assert!(pond_school.fish.len() <= pond_max);
        let cenote_hab = measure_water_habitat(&sim);
        let (cenote_max, _) = fish_capacity_for_area(cenote_hab.open_water_px);
        let cenote_school = FishSchool::spawn_default(&sim, Handle::default());
        assert!(cenote_school.fish.len() <= cenote_max);
    }
}
