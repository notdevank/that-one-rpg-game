//! World-anchored wildlife for the smooth-terrain world: articulated swimming koi, minnows
//! and bog loaches (via `waterflock::render_fish_sprite`), scuttling beach crabs, croaking
//! frogs, and hovering jewel dragonflies (via `critters::render_critter_sprite`).
//!
//! **Placement is a pure function of `(seed, world cell)`**: a 96 px world grid hosts at
//! most one animal per cell, hashed from the seed, jittered inside the cell and gated on
//! its real habitat (lake/pond/cenote water, lake banks, warm sea-sand beaches, lush land
//! near calm water). Animals never spawn relative to the explorer — the runtime simply
//! materialises the cells around the explorer and despawns far ones, so every visit to an
//! area shows the same animals in the same places. Each animal is leashed to its fixed
//! home anchor instead of drifting across the map.
//!
//! Ground animals (frogs, crabs) are **foot-anchored** (`canvas_h/2 + 2` contact row) and
//! join the explorer's y-sort band (`PropSprite` + `PropSortY(world_y + ground_z)`), so
//! the explorer walks in front of or behind them like every prop. Fish (z 0.30, over the
//! water overlay / below lily pads) and dragonflies (z 2.96, above ground sprites) keep
//! their layered z.
//!
//! The live water itself (real `WaterSim` wave PDE + `water_pixel.wesl` per-scene shaders)
//! lives in [`super::water_world`].

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use terrain_smooth::{Biome, SmoothTerrain};

use super::runtime::{Explorer, PropSortY, PropSprite, SORT_Z_PER_PX, SPRITE_Z_BASE, SmoothWorld};
use super::weather::WeatherSystem;
use crate::critters::{CritterKind, render_critter_sprite};
use crate::sky_pass::SkyState;
use crate::water::WaterSceneKind;
use crate::waterflock::{FishSpecies, render_fish_sprite};

pub struct LiveFaunaPlugin;

impl Plugin for LiveFaunaPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LiveFaunaState>()
            .add_systems(Update, update_live_fauna)
            // Depth-sort every y-sorted ground sprite (props, ground world-life and the
            // foot-anchored fauna above) after the runtime's own visual sync ran.
            .add_systems(
                Update,
                super::world_life::sort_y_band.after(super::runtime::SmoothSet::Sync),
            );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FaunaKind {
    Koi,
    Minnow,
    BogFish,
    Crab,
    Dragonfly,
    Frog,
}

/// World-space fauna placement cell (px). At most one animal per cell.
/// (80 px keeps lake shores, beaches and ponds populated without crowding.)
pub const FAUNA_CELL: i32 = 80;
/// Cells whose home lies within this radius of the explorer are materialised. Larger than
/// the widest zoomed-out view half-extent (480 px) so nothing pops in on screen.
const FAUNA_REACH: f32 = 560.0;
/// Materialised animals farther than this from the explorer are despawned (hysteresis).
const FAUNA_DESPAWN: f32 = 760.0;
/// Max wander distance from the deterministic home anchor (keeps each animal local).
const FAUNA_LEASH: f32 = 28.0;
/// How often the world-cell scan runs (seconds).
const FAUNA_SCAN_INTERVAL: f32 = 0.2;

/// One deterministic animal placement in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FaunaNode {
    kind: FaunaKind,
    x: f32,
    y: f32,
}

struct FaunaActor {
    entity: Entity,
    kind: FaunaKind,
    /// World grid cell that owns this animal (unique identity for streaming).
    cell: (i32, i32),
    /// Fixed world anchor; the animal wanders only within `FAUNA_LEASH` of this point.
    home: Vec2,
    /// Biome at the home anchor, cached at spawn: habitat checks need it every time a
    /// moving animal re-validates its position, and a 28 px leash almost never leaves the
    /// biome. Refreshed only when a habitat check rejects the new position.
    biome: Biome,
    /// Last position where the full habitat check passed. When the animal is still within
    /// `HABITAT_CHECK_STEP` of it the (expensive) terrain evaluation is skipped: a swimmer
    /// moving 0.2 px tapers cannot cross a shoreline in one frame.
    check_x: f32,
    check_y: f32,
    wx: f32,
    wy: f32,
    vx: f32,
    vy: f32,
    phase: f32,
    turn_cd: f32,
    flip_x: bool,
    /// Smoothed weather activity (0 = shelter/hidden, 1 = normal, up to 1.5 after rain).
    activity: f32,
}

#[derive(Resource, Default)]
struct LiveFaunaState {
    seed: Option<u64>,
    actors: Vec<FaunaActor>,
    /// Per-cell placement cache for the current seed (`None` = the cell holds no animal).
    /// `fauna_node_at` is a pure function of `(seed, cell, terrain)`, so the 5 Hz reach scan
    /// only has to evaluate each cell once per seed instead of re-running terrain climate /
    /// hydrology queries for every empty cell five times a second.
    nodes: std::collections::HashMap<(i32, i32), Option<FaunaNode>>,
    frames: std::collections::HashMap<u8, Vec<Handle<Image>>>,
    scan_clock: f32,
}

fn nearest_image(w: u32, h: u32, data: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("live_fauna_nearest".into()),
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        ..default()
    });
    img
}

#[inline]
fn hash_u32(x: i32, y: i32, t: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ (t as u32).wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn ensure_fauna_frames(state: &mut LiveFaunaState, images: &mut Assets<Image>) {
    if !state.frames.is_empty() {
        return;
    }
    let build = |images: &mut Assets<Image>,
                 key: u8,
                 vec: Vec<Vec<u8>>,
                 w: u32,
                 h: u32|
     -> (u8, Vec<Handle<Image>>) {
        (
            key,
            vec.into_iter()
                .map(|px| images.add(nearest_image(w, h, px)))
                .collect(),
        )
    };
    let koi: Vec<Vec<u8>> = (0..4)
        .map(|i| {
            render_fish_sprite(
                FishSpecies::ShallowKoi,
                0,
                WaterSceneKind::Pond,
                0.0,
                11.0,
                i as f32 * 1.57,
                0.25,
                28,
                28,
            )
        })
        .collect();
    let minnow: Vec<Vec<u8>> = (0..4)
        .map(|i| {
            render_fish_sprite(
                FishSpecies::Minnow,
                1,
                WaterSceneKind::Cenote,
                0.0,
                8.0,
                i as f32 * 1.57,
                0.22,
                28,
                28,
            )
        })
        .collect();
    let bogfish: Vec<Vec<u8>> = (0..4)
        .map(|i| {
            render_fish_sprite(
                FishSpecies::Loach,
                2,
                WaterSceneKind::Swamp,
                0.0,
                10.0,
                i as f32 * 1.57,
                0.25,
                28,
                28,
            )
        })
        .collect();
    let crab: Vec<Vec<u8>> = (0..2)
        .map(|i| {
            render_critter_sprite(
                CritterKind::Crab,
                0,
                0.0,
                i as f32 * 1.6,
                false,
                CRAB_CANVAS as usize,
                CRAB_CANVAS as usize,
            )
        })
        .collect();
    let dfly: Vec<Vec<u8>> = (0..2)
        .map(|i| {
            render_critter_sprite(
                CritterKind::Dragonfly,
                i as u8,
                0.0,
                i as f32 * 2.0,
                false,
                26,
                26,
            )
        })
        .collect();
    let frog: Vec<Vec<u8>> = (0..2)
        .map(|i| {
            render_critter_sprite(
                CritterKind::Frog,
                0,
                0.0,
                i as f32 * 0.8,
                i == 1,
                FROG_CANVAS as usize,
                FROG_CANVAS as usize,
            )
        })
        .collect();
    for (k, v) in [
        build(images, 0, koi, 28, 28),
        build(images, 1, minnow, 28, 28),
        build(images, 2, crab, CRAB_CANVAS, CRAB_CANVAS),
        build(images, 3, dfly, 26, 26),
        build(images, 4, frog, FROG_CANVAS, FROG_CANVAS),
        build(images, 5, bogfish, 28, 28),
    ] {
        state.frames.insert(k, v);
    }
}

const CRAB_CANVAS: u32 = 24;
const FROG_CANVAS: u32 = 26;

/// Ground-contact row inside a critter canvas (`render_critter_sprite` draws the animal
/// around `canvas_h/2` with its feet + soft shadow at `canvas_h/2 + 2`). The matching
/// Bevy anchor puts that contact line exactly on the world base point.
fn critter_anchor_y(canvas_h: u32) -> f32 {
    let foot_rows = (canvas_h as f32 * 0.5 - 3.0).max(0.0);
    -0.5 + foot_rows / canvas_h as f32
}

fn kind_key(k: FaunaKind) -> u8 {
    match k {
        FaunaKind::Koi => 0,
        FaunaKind::Minnow => 1,
        FaunaKind::Crab => 2,
        FaunaKind::Dragonfly => 3,
        FaunaKind::Frog => 4,
        FaunaKind::BogFish => 5,
    }
}

/// Fish habitat: lakes / ponds / cenotes and swamps only — never the open ocean, coastal
/// surf or flowing rivers (matching the original Pond / Cenote / Swamp fish scenes).
fn is_fish_water(terrain: &SmoothTerrain, biome: Biome, x: f32, y: f32) -> bool {
    let c = terrain.coast_signed_at(x, y);
    let rv = terrain.river_at(x, y);
    let marsh = biome == Biome::GloamfenMarsh;
    if c > 0.02 {
        // Inland lakes / ponds / cenotes (Pond & Cenote looks) and marsh water only —
        // never the open ocean or coastal surf.
        return marsh || terrain.is_lake_at(x, y);
    }
    if rv.norm < 0.85 {
        return marsh;
    }
    false
}

/// True when a land point is close to lake / pond / cenote water or in the marsh (for
/// dragonflies, which hover over land near calm water — never over beaches, ocean or rivers).
fn near_lake_or_marsh(terrain: &SmoothTerrain, biome: Biome, x: f32, y: f32) -> bool {
    if biome == Biome::GloamfenMarsh {
        return true;
    }
    for (ox, oy) in [
        (0.0, 0.0),
        (24.0, 0.0),
        (-24.0, 0.0),
        (0.0, 24.0),
        (0.0, -24.0),
        (18.0, 18.0),
        (-18.0, 18.0),
        (18.0, -18.0),
        (-18.0, -18.0),
    ] {
        let px = x + ox;
        let py = y + oy;
        if terrain.coast_signed_at(px, py) > 0.02 && terrain.is_lake_at(px, py) {
            return true;
        }
    }
    false
}

/// Lake / pond / cenote / swamp bank (for frogs): not ocean or river banks.
fn is_lake_bank(terrain: &SmoothTerrain, biome: Biome, x: f32, y: f32) -> bool {
    let c = terrain.coast_signed_at(x, y);
    let rv = terrain.river_at(x, y);
    let marsh = biome == Biome::GloamfenMarsh;
    // `coast_signed_at`: > 0 water, -0.078..=0 beach band, < -0.078 inland.
    if c <= 0.0 && c > -0.078 {
        return marsh || terrain.is_lake_at(x, y);
    }
    if rv.norm >= 0.82 && rv.norm < 1.35 {
        return marsh;
    }
    false
}

/// Warm sea-sand beach (for crabs): outside the water, inside the beach band, not a lake
/// shore, outside the river-bank corridor the painter draws before sand (river mouths are
/// grass/gravel banks, not sand), and not marsh or glacial alpine climbs.
fn is_crab_beach(terrain: &SmoothTerrain, biome: Biome, x: f32, y: f32) -> bool {
    let s = terrain.sample_at(x, y);
    s.coast <= 0.0
        && s.coast > -0.078
        && s.river >= 1.36
        && s.rdist >= 40.0
        && !terrain.is_lake_at(x, y)
        && !matches!(biome, Biome::GloamfenMarsh | Biome::SnowyAlpine)
}

/// Lush land near calm fresh water (for dragonflies).
fn is_dragonfly_land(terrain: &SmoothTerrain, biome: Biome, x: f32, y: f32) -> bool {
    matches!(
        biome,
        Biome::EmeraldMeadow | Biome::AutumnWoodland | Biome::Rainforest | Biome::GloamfenMarsh
    ) && terrain.coast_signed_at(x, y) <= -0.08
        && terrain.river_at(x, y).norm >= 0.94
        && near_lake_or_marsh(terrain, biome, x, y)
}

/// Is `kind` allowed to live at world `(x, y)` given the (cached) `biome` there?
fn kind_allowed_in(terrain: &SmoothTerrain, biome: Biome, kind: FaunaKind, x: f32, y: f32) -> bool {
    let marsh = biome == Biome::GloamfenMarsh;
    match kind {
        FaunaKind::Koi | FaunaKind::Minnow => {
            biome != Biome::GloamfenMarsh && is_fish_water(terrain, biome, x, y)
        }
        FaunaKind::BogFish => marsh && is_fish_water(terrain, biome, x, y),
        FaunaKind::Crab => is_crab_beach(terrain, biome, x, y),
        FaunaKind::Frog => is_lake_bank(terrain, biome, x, y),
        FaunaKind::Dragonfly => is_dragonfly_land(terrain, biome, x, y),
    }
}

/// Is `kind` allowed to live at world `(x, y)`? Pure habitat test, never player-relative.
#[cfg_attr(not(test), allow(dead_code))]
fn kind_allowed(terrain: &SmoothTerrain, kind: FaunaKind, x: f32, y: f32) -> bool {
    let biome = terrain.biome_at(x, y);
    kind_allowed_in(terrain, biome, kind, x, y)
}

/// Distance an animal may drift from its last validated position before the full habitat
/// test runs again. Small enough that a rejected move can never overshoot a shore visibly.
const HABITAT_CHECK_STEP: f32 = 0.75;
const HABITAT_CHECK_STEP2: f32 = HABITAT_CHECK_STEP * HABITAT_CHECK_STEP;

/// Cheap per-frame habitat gate: passes while the candidate position is within
/// `HABITAT_CHECK_STEP` of the last validated spot, otherwise re-runs the terrain test and
/// remembers the new validated spot. On rejection the cached biome is refreshed once so a
/// wanderer that crossed a biome border is judged against the biome it actually reached.
fn habitat_still_valid(terrain: &SmoothTerrain, a: &mut FaunaActor, nx: f32, ny: f32) -> bool {
    let dx = nx - a.check_x;
    let dy = ny - a.check_y;
    if dx * dx + dy * dy <= HABITAT_CHECK_STEP2 {
        return true;
    }
    if kind_allowed_in(terrain, a.biome, a.kind, nx, ny) {
        a.check_x = nx;
        a.check_y = ny;
        return true;
    }
    // Rejected: maybe the cached biome is stale (crossed a border). Re-check once.
    let biome = terrain.biome_at(nx, ny);
    if biome != a.biome && kind_allowed_in(terrain, biome, a.kind, nx, ny) {
        a.biome = biome;
        a.check_x = nx;
        a.check_y = ny;
        return true;
    }
    false
}

/// Deterministic fauna placement for world grid cell `(cx, cy)`.
///
/// Pure function of `(seed, cx, cy, terrain)` — independent of the explorer and of wall
/// clock time, so an area always hosts the same animals in the same places.
fn fauna_node_at(terrain: &SmoothTerrain, seed: u64, cx: i32, cy: i32) -> Option<FaunaNode> {
    let salt = (seed as u32 as i32) ^ 0x5EED_FA0A;
    let h = hash_u32(cx, cy, salt);
    // Roughly 45% of cells consider hosting one animal; habitat gates thin it further.
    if (h & 0xFF) >= 210 {
        return None;
    }
    let cell = FAUNA_CELL as f32;
    // Jittered anchor 12..84 px inside the 96 px cell.
    let x = cx as f32 * cell + 12.0 + ((h >> 8) & 0x7F) as f32 * (72.0 / 127.0);
    let y = cy as f32 * cell + 12.0 + ((h >> 16) & 0x7F) as f32 * (72.0 / 127.0);
    let biome = terrain.biome_at(x, y);
    let roll = hash_u32(cx + 0x51F1, cy - 0x2C1B, salt ^ 0x1234_5678);
    let pct = roll % 100;

    // Pick the habitat the point actually belongs to; one kind per cell.
    let kind = if is_fish_water(terrain, biome, x, y) {
        if biome == Biome::GloamfenMarsh {
            (pct < 60).then_some(FaunaKind::BogFish)?
        } else {
            (pct < 65).then(|| {
                if (roll >> 8) & 1 == 0 {
                    FaunaKind::Koi
                } else {
                    FaunaKind::Minnow
                }
            })?
        }
    } else if is_lake_bank(terrain, biome, x, y) {
        (pct < 55).then_some(FaunaKind::Frog)?
    } else if is_crab_beach(terrain, biome, x, y) {
        (pct < 65).then_some(FaunaKind::Crab)?
    } else if is_dragonfly_land(terrain, biome, x, y) {
        (pct < 38).then_some(FaunaKind::Dragonfly)?
    } else {
        return None;
    };
    Some(FaunaNode { kind, x, y })
}

/// Weather-driven activity factor for one live-fauna kind (0 = shelter/hidden, 1 = normal,
/// up to 1.5 for the post-rain frog chorus). Homes never change: this only gates movement,
/// animation cadence and visibility, so deterministic ecosystems stay intact.
fn fauna_activity(kind: FaunaKind, weather: &WeatherSystem, day_f: f32, night_f: f32) -> f32 {
    let p = &weather.state.params;
    let wet = p.precip();
    let base = match kind {
        FaunaKind::Koi | FaunaKind::Minnow | FaunaKind::BogFish => {
            // Fish rise to feed in drizzle/rain, go deep and still in downpours/storms.
            let mut a = 1.0;
            if p.rain > 0.08 {
                a += 0.45 * ((p.rain - 0.08) / 0.35).clamp(0.0, 1.0);
            }
            if p.rain > 0.78 || p.storm > 0.55 {
                a = 0.5;
            }
            if p.snow > 0.15 {
                a = a.min(0.55);
            }
            if p.dust > 0.3 {
                a *= 0.75;
            }
            if wet < 0.03 && p.storm < 0.2 {
                a = 1.0;
            }
            a
        }
        FaunaKind::Frog => {
            if weather.frog_chorus_active() {
                1.5
            } else if wet > 0.22 || p.storm > 0.25 {
                0.12
            } else {
                0.85
            }
        }
        FaunaKind::Dragonfly => {
            let daytime = day_f > 0.35 && night_f < 0.5;
            if !daytime
                || wet > 0.06
                || p.wind > 0.45
                || p.dust > 0.20
                || weather.state.temperature_c < 16.0
            {
                0.0
            } else {
                1.2
            }
        }
        FaunaKind::Crab => {
            if wet > 0.22 || p.storm > 0.25 {
                0.12
            } else if weather.state.temperature_c < 8.0 || night_f > 0.5 {
                0.3
            } else {
                1.0
            }
        }
    };
    let time_mod = match kind {
        FaunaKind::Koi | FaunaKind::Minnow | FaunaKind::BogFish => {
            if night_f > 0.5 {
                0.65
            } else if day_f > 0.2 {
                1.05
            } else {
                1.25
            }
        }
        FaunaKind::Frog => {
            if night_f > 0.5 {
                1.25
            } else {
                1.0
            }
        }
        _ => 1.0,
    };
    (base * time_mod).clamp(0.0, 1.5)
}

fn update_live_fauna(
    time: Res<Time>,
    mut commands: Commands,
    world: Res<SmoothWorld>,
    explorer: Res<Explorer>,
    sky: Option<Res<SkyState>>,
    weather: Option<Res<WeatherSystem>>,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<LiveFaunaState>,
    mut q: Query<(&mut Sprite, &mut Transform, &mut Visibility)>,
) {
    ensure_fauna_frames(&mut state, &mut images);

    // Seed change: drop every animal and rescan the deterministic world cells.
    if state.seed != Some(world.seed) {
        for a in state.actors.drain(..) {
            commands.entity(a.entity).despawn();
        }
        state.nodes.clear();
        state.seed = Some(world.seed);
        state.scan_clock = 0.0;
    }

    let dt = time.delta_secs().min(0.05);
    let day_f = sky.as_deref().map(|s| s.day_factor()).unwrap_or(1.0);
    let night_f = sky.as_deref().map(|s| s.night_factor()).unwrap_or(0.0);
    let terrain: &SmoothTerrain = &world.terrain;
    let ex = explorer.pos.x;
    let ey = explorer.pos.y;

    // ------------------------------------------------------------------
    // Stream deterministic fauna cells around the explorer (never around
    // the explorer *visually*: home positions are a pure function of the seed).
    // ------------------------------------------------------------------
    state.scan_clock -= dt;
    if state.scan_clock <= 0.0 {
        state.scan_clock = FAUNA_SCAN_INTERVAL;
        // Despawn animals far from the explorer (hysteresis beyond the spawn reach).
        let despawn_r2 = FAUNA_DESPAWN * FAUNA_DESPAWN;
        let mut kept = Vec::with_capacity(state.actors.len());
        for a in state.actors.drain(..) {
            let dx = a.home.x - ex;
            let dy = a.home.y - ey;
            if dx * dx + dy * dy > despawn_r2 {
                commands.entity(a.entity).despawn();
            } else {
                kept.push(a);
            }
        }
        state.actors = kept;

        let ez = terrain.height_at(ex, ey);
        let player_depth = ey + ez;
        let reach_r2 = FAUNA_REACH * FAUNA_REACH;
        let c0x = ((ex - FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
        let c1x = ((ex + FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
        let c0y = ((ey - FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
        let c1y = ((ey + FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
        for cy in c0y..=c1y {
            for cx in c0x..=c1x {
                if state.actors.iter().any(|a| a.cell == (cx, cy)) {
                    continue;
                }
                let node = match state.nodes.get(&(cx, cy)) {
                    Some(&cached) => cached,
                    None => {
                        let node = fauna_node_at(terrain, world.seed, cx, cy);
                        state.nodes.insert((cx, cy), node);
                        node
                    }
                };
                let Some(node) = node else {
                    continue;
                };
                let dx = node.x - ex;
                let dy = node.y - ey;
                if dx * dx + dy * dy > reach_r2 {
                    continue;
                }
                let Some(frames) = state.frames.get(&kind_key(node.kind)) else {
                    continue;
                };
                let gz = terrain.height_at(node.x, node.y);
                let sx = node.x.round();
                let sy = (node.y - gz).round();
                let entity = match node.kind {
                    // Ground animals: foot-anchored at the world base point and y-sorted
                    // with the explorer/props by implied view depth (`world_y + ground_z`).
                    FaunaKind::Frog | FaunaKind::Crab => {
                        let canvas = if node.kind == FaunaKind::Crab {
                            CRAB_CANVAS
                        } else {
                            FROG_CANVAS
                        };
                        let z = SPRITE_Z_BASE + ((node.y + gz) - player_depth) * SORT_Z_PER_PX;
                        commands
                            .spawn((
                                PropSprite,
                                PropSortY(node.y + gz),
                                Sprite::from_image(frames[0].clone()),
                                Anchor(Vec2::new(0.0, critter_anchor_y(canvas))),
                                Transform::from_xyz(sx, -sy, z),
                                Visibility::Inherited,
                            ))
                            .id()
                    }
                    FaunaKind::Dragonfly => commands
                        .spawn((
                            Sprite::from_image(frames[0].clone()),
                            Transform::from_xyz(sx, -sy, 2.96),
                            Visibility::Inherited,
                        ))
                        .id(),
                    _ => commands
                        .spawn((
                            Sprite::from_image(frames[0].clone()),
                            Transform::from_xyz(sx, -sy, 0.30),
                            Visibility::Inherited,
                        ))
                        .id(),
                };
                let phase = (h_unit(world.seed, cx, cy) * 6.283_185) as f32;
                state.actors.push(FaunaActor {
                    entity,
                    kind: node.kind,
                    cell: (cx, cy),
                    home: Vec2::new(node.x, node.y),
                    biome: terrain.biome_at(node.x, node.y),
                    check_x: node.x,
                    check_y: node.y,
                    wx: node.x,
                    wy: node.y,
                    vx: 0.0,
                    vy: 0.0,
                    phase,
                    turn_cd: 0.2 + (phase * 0.37).fract() * 0.8,
                    flip_x: (hash_u32(cx, cy, 0x33) & 1) == 1,
                    activity: 1.0,
                });
            }
        }
    }

    // ------------------------------------------------------------------
    // Animate + place every materialised animal around its fixed home.
    // ------------------------------------------------------------------
    let LiveFaunaState { actors, frames, .. } = &mut *state;
    for a in actors.iter_mut() {
        let act = match weather.as_deref() {
            Some(w) => {
                let target = fauna_activity(a.kind, w, day_f, night_f);
                a.activity += (target - a.activity) * (1.0 - (-dt / 2.5).exp());
                a.activity
            }
            None => 1.0,
        }
        .clamp(0.0, 1.5);
        let hidden = act < 0.28;
        let move_dt = if hidden { 0.0 } else { dt * (0.3 + 0.7 * act) };
        a.phase += dt
            * (0.35 + 0.65 * act)
            * match a.kind {
                FaunaKind::Dragonfly => 18.0,
                FaunaKind::Koi | FaunaKind::Minnow | FaunaKind::BogFish => 7.0,
                FaunaKind::Crab => 6.0,
                FaunaKind::Frog => 1.8,
            };
        a.turn_cd -= dt;
        let dx_e = a.wx - ex;
        let dy_e = a.wy - ey;
        let dist_e2 = dx_e * dx_e + dy_e * dy_e;
        let off_x = a.wx - a.home.x;
        let off_y = a.wy - a.home.y;
        let off2 = off_x * off_x + off_y * off_y;

        match a.kind {
            FaunaKind::Koi | FaunaKind::Minnow | FaunaKind::BogFish => {
                // Fish circle their fixed home pool; startled fish dart away briefly.
                let max_sp = match a.kind {
                    FaunaKind::Minnow => 24.0,
                    FaunaKind::BogFish => 12.0,
                    _ => 18.0,
                };
                if dist_e2 < 40.0 * 40.0 && dist_e2 > 1.0 {
                    let d = dist_e2.sqrt();
                    a.vx += (dx_e / d) * 70.0 * move_dt;
                    a.vy += (dy_e / d) * 70.0 * move_dt;
                } else if off2 > FAUNA_LEASH * FAUNA_LEASH {
                    // Outside the leash: head straight back to the home anchor.
                    let d = off2.sqrt();
                    a.vx -= (off_x / d) * 60.0 * move_dt;
                    a.vy -= (off_y / d) * 60.0 * move_dt;
                } else if a.turn_cd <= 0.0 {
                    a.turn_cd = 1.0
                        + (hash_u32(a.cell.0, a.cell.1, (a.phase * 3.0) as i32) & 0xFF) as f32
                            * 0.006;
                    let ang = hash_u32(a.cell.0 * 7 + 13, a.cell.1 * 5 + 3, (a.phase * 3.0) as i32)
                        as f32
                        * 0.001;
                    a.vx += ang.cos() * 16.0;
                    a.vy += ang.sin() * 16.0;
                }
                // Damp drift so fish stay slow, calm and local.
                a.vx *= 1.0 - 0.6 * move_dt;
                a.vy *= 1.0 - 0.6 * move_dt;
                let sp = (a.vx * a.vx + a.vy * a.vy).sqrt().max(0.001);
                if sp > max_sp {
                    a.vx = a.vx / sp * max_sp;
                    a.vy = a.vy / sp * max_sp;
                }
                let nx = a.wx + a.vx * move_dt;
                let ny = a.wy + a.vy * move_dt;
                if habitat_still_valid(terrain, a, nx, ny) {
                    a.wx = nx;
                    a.wy = ny;
                } else {
                    // Touched the shore: turn around, stay in the water.
                    a.vx = -a.vx;
                    a.vy = -a.vy;
                    a.turn_cd = 0.35;
                }
                if a.vx.abs() > 0.6 {
                    a.flip_x = a.vx < 0.0;
                }
            }
            FaunaKind::Crab => {
                // Scuttle sideways along the same beach row, tethered to the home anchor.
                if a.turn_cd <= 0.0 || off_x.abs() > FAUNA_LEASH * 0.6 {
                    a.turn_cd = 1.2
                        + (hash_u32(a.cell.0, a.cell.1, (a.phase * 2.0) as i32) & 0xFF) as f32
                            * 0.008;
                    let away = if off_x > 0.0 { -1.0 } else { 1.0 };
                    let dir = if off_x.abs() > FAUNA_LEASH * 0.6 {
                        away
                    } else if (hash_u32(a.cell.0, a.cell.1, (a.phase * 2.0) as i32) & 1) == 0 {
                        1.0
                    } else {
                        -1.0
                    };
                    a.vx = dir * 11.0;
                }
                a.wy = a.home.y;
                let nx =
                    (a.wx + a.vx * move_dt).clamp(a.home.x - FAUNA_LEASH, a.home.x + FAUNA_LEASH);
                if habitat_still_valid(terrain, a, nx, a.home.y) {
                    a.wx = nx;
                } else {
                    a.vx = -a.vx;
                    a.turn_cd = 0.5;
                }
                a.flip_x = a.vx < 0.0;
            }
            FaunaKind::Dragonfly => {
                // Hover in a loose circuit around the home anchor.
                if a.turn_cd <= 0.0 || off2 > FAUNA_LEASH * FAUNA_LEASH {
                    a.turn_cd = 0.7
                        + (hash_u32(a.cell.0, a.cell.1, (a.phase * 2.0) as i32) & 0x7F) as f32
                            * 0.01;
                    let ang = if off2 > FAUNA_LEASH * FAUNA_LEASH {
                        (-off_y).atan2(-off_x)
                    } else {
                        hash_u32(a.cell.0 * 3 + 5, a.cell.1 * 7 + 1, (a.phase * 2.0) as i32) as f32
                            * 0.001
                    };
                    a.vx = ang.cos() * 20.0;
                    a.vy = ang.sin() * 16.0;
                }
                let nx = a.wx + a.vx * move_dt;
                let ny = a.wy + a.vy * move_dt;
                if habitat_still_valid(terrain, a, nx, ny) {
                    a.wx = nx;
                    a.wy = ny;
                } else {
                    a.vx = -a.vx;
                    a.vy = -a.vy;
                    a.turn_cd = 0.4;
                }
                if a.vx.abs() > 0.8 {
                    a.flip_x = a.vx < 0.0;
                }
            }
            FaunaKind::Frog => {
                // Frogs stay seated on their bank perch.
                a.wx = a.home.x;
                a.wy = a.home.y;
            }
        }

        let gz = terrain.height_at(a.wx, a.wy);
        let sy = a.wy - gz;
        if let Ok((mut sp, mut tr, mut vis)) = q.get_mut(a.entity) {
            if let Some(frames) = frames.get(&kind_key(a.kind)) {
                let idx = (a.phase as usize) % frames.len();
                if sp.image != frames[idx] {
                    sp.image = frames[idx].clone();
                }
            }
            sp.flip_x = a.flip_x;
            tr.translation.x = a.wx.round();
            tr.translation.y = -sy.round();
            *vis = if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
}

/// Small deterministic `0..1` hash for spawn phase/timer variety.
#[inline]
fn h_unit(seed: u64, x: i32, y: i32) -> f32 {
    let h = hash_u32(x, y, (seed as u32 as i32) ^ 0x7F4A_7C15);
    (h & 0x00FF_FFFF) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fauna_activity_responds_to_rain_storms_and_daylight() {
        use crate::weather::{WeatherKind, WeatherState, resolve_forced_target};

        let clear = resolve_forced_target(WeatherKind::Clear, Biome::EmeraldMeadow, 0.6, 0.5);
        let rain = resolve_forced_target(WeatherKind::Rain, Biome::EmeraldMeadow, 0.6, 0.5);
        let storm =
            resolve_forced_target(WeatherKind::Thunderstorm, Biome::EmeraldMeadow, 0.6, 0.5);
        let mut w = WeatherSystem::default();
        w.forced = None;
        w.state = WeatherState::new(1);
        w.state.snap_to_target(&clear);
        w.state.temperature_c = 22.0;

        assert!((fauna_activity(FaunaKind::Dragonfly, &w, 1.0, 0.0) - 1.2).abs() < 1e-4);
        assert_eq!(fauna_activity(FaunaKind::Dragonfly, &w, 0.0, 1.0), 0.0);
        let fish_clear = fauna_activity(FaunaKind::Minnow, &w, 1.0, 0.0);

        w.state.snap_to_target(&storm);
        w.state.temperature_c = 22.0;
        assert_eq!(fauna_activity(FaunaKind::Dragonfly, &w, 1.0, 0.0), 0.0);
        assert!(fauna_activity(FaunaKind::Crab, &w, 1.0, 0.0) < 0.28);
        assert!(fauna_activity(FaunaKind::Frog, &w, 1.0, 0.0) < 0.28);
        let fish_storm = fauna_activity(FaunaKind::Minnow, &w, 1.0, 0.0);
        assert!(
            fish_storm > 0.4 && fish_storm < 0.7 && fish_storm < fish_clear,
            "fish should go still in a storm: {fish_clear} -> {fish_storm}"
        );

        w.state.snap_to_target(&rain);
        w.state.temperature_c = 22.0;
        let fish_rain = fauna_activity(FaunaKind::Minnow, &w, 1.0, 0.0);
        assert!(
            fish_rain > 1.1,
            "fish rise to feed in rain, got {fish_rain}"
        );

        // Clear mild air right after rain: frog chorus beat.
        w.state.snap_to_target(&clear);
        w.state.temperature_c = 22.0;
        w.was_raining = false;
        w.rain_ended_ago = 5.0;
        assert!(w.frog_chorus_active());
        assert!(fauna_activity(FaunaKind::Frog, &w, 1.0, 0.0) >= 1.49);
        w.rain_ended_ago = 40.0;
        assert!(!w.frog_chorus_active());
        assert!(fauna_activity(FaunaKind::Frog, &w, 1.0, 0.0) < 1.0);
    }

    #[test]
    fn fauna_nodes_are_deterministic_and_inside_their_cell() {
        let terrain = SmoothTerrain::new(7);
        let mut found = 0usize;
        for cy in -14..=14 {
            for cx in -14..=14 {
                let a = fauna_node_at(&terrain, 7, cx, cy);
                let b = fauna_node_at(&terrain, 7, cx, cy);
                assert_eq!(a, b, "cell ({cx},{cy}) must be deterministic");
                if let Some(n) = a {
                    found += 1;
                    let x0 = cx as f32 * FAUNA_CELL as f32;
                    let y0 = cy as f32 * FAUNA_CELL as f32;
                    assert!(
                        n.x >= x0 + 11.9 && n.x <= x0 + 84.1,
                        "node x {} outside cell ({cx},{cy})",
                        n.x
                    );
                    assert!(
                        n.y >= y0 + 11.9 && n.y <= y0 + 84.1,
                        "node y {} outside cell ({cx},{cy})",
                        n.y
                    );
                    assert!(
                        kind_allowed(&terrain, n.kind, n.x, n.y),
                        "{:?} at ({:.1},{:.1}) is not on its habitat",
                        n.kind,
                        n.x,
                        n.y
                    );
                }
            }
        }
        assert!(
            found > 0,
            "expected at least one world-anchored animal near the world centre"
        );
    }

    #[test]
    fn ground_critters_are_foot_anchored() {
        // Contact row is canvas_h/2 + 2; rows below it (shadow) = canvas_h/2 - 3.
        assert!((critter_anchor_y(26) - (-0.5 + 10.0 / 26.0)).abs() < 1e-6);
        assert!((critter_anchor_y(24) - (-0.5 + 9.0 / 24.0)).abs() < 1e-6);
        // The anchor sits between the centre and the bottom (not centre-anchored).
        for h in [24, 26] {
            let a = critter_anchor_y(h);
            assert!(a > -0.5 && a < 0.0, "canvas {h}: anchor {a}");
        }
    }

    #[test]
    fn every_spawn_has_world_anchored_fauna_nearby() {
        for seed in [7u64, 42] {
            let terrain = SmoothTerrain::new(seed);
            let sp = terrain.find_spawn();
            let c0x = ((sp.x - FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
            let c1x = ((sp.x + FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
            let c0y = ((sp.y - FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
            let c1y = ((sp.y + FAUNA_REACH) / FAUNA_CELL as f32).floor() as i32;
            let mut total = 0usize;
            for cy in c0y..=c1y {
                for cx in c0x..=c1x {
                    if let Some(n) = fauna_node_at(&terrain, seed, cx, cy) {
                        let dx = n.x - sp.x;
                        let dy = n.y - sp.y;
                        if dx * dx + dy * dy <= FAUNA_REACH * FAUNA_REACH {
                            total += 1;
                        }
                    }
                }
            }
            println!("seed {seed}: {total} fauna nodes within {FAUNA_REACH}px of spawn");
            assert!(
                (1..=140).contains(&total),
                "seed {seed}: {total} fauna nodes within {FAUNA_REACH}px of spawn"
            );
        }
    }
}
