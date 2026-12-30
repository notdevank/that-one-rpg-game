//! Bevy 0.20 showcase adapter for the smooth heightfield terrain (`--bin terrain`).
//!
//! * Streams baked screen-space 256×256 tiles around a pixel-snapped following camera
//!   (1 tile prefetch margin, 2 tile unload hysteresis). Streaming is paced by a small
//!   per-frame time budget (≈ 6 ms, so normally one tile per frame at ~8 ms/bake) to
//!   avoid frame hitches. Seed (`N`) and biome (`B`) switches rebuild the visible tiles
//!   synchronously — a deliberate one-off hitch of roughly 0.15–0.3 s (spawn/sample
//!   search + ~16–20 tile bakes) — and regenerate every texture identically from
//!   `(seed, tx, ty)`. The world is infinite: when streaming reaches a 10,240 px macro
//!   region seam, the neighbour region's hydrology is built on demand (~60–70 ms,
//!   cached up to 16 regions); both sides meet in an identical deep-ocean seam.
//! * Moves the 20×32 8-direction hero (assets/hero) explorer through the continuous
//!   height field with a procedural locomotion layer (`super::locomotion`): smoothed
//!   acceleration/braking, slope-aware speed, Walk/Run gait hysteresis and surface-aware
//!   stride, resolved through [`terrain_smooth::advance_explorer`] (2 px substeps, 9×5
//!   feet box, both axis orders and a ±16°/±32° steering fan around the held input when a
//!   step is clipped, drop landings with an eased fall, momentum-preserving Space hop that
//!   slides along ledges instead of dead-stopping). River current is applied as a separate
//!   traversal phase so it never accumulates in walking velocity.
//! * Animates it with [`PlayerAnimator`]: 8-way facing (4 diagonal pack hybrids), distance-synced 6-frame pack Walk and Run,
//!   split jump phases (takeoff → rise → apex → fall → land), cliff-fall flutter,
//!   turn/skid, braced wall-push, and a breathing idle with blink + glance beats.
//!   The contact shadow steps down through three pre-drawn sizes with height.
//! * Requests pooled, biome-aware pixel particles through [`PlayerFxQueue`]: footsteps
//!   (stronger while sprinting), jump takeoff/apex/landing, cliff-drop impact rings,
//!   skids and wall bumps. Only player-caused bursts spawn — no ambient motes follow
//!   the explorer around.
//! * Projects every sprite onto the ground with `screen_y = world_y − z`: the player,
//!   its contact shadow and the props are y-sorted by screen base row.
//! * Terrain-aware camera follow ([`super::camera`]): tracks the explorer's projected
//!   feet `(x, y − z)` and rendered cliff-fall path with critically damped springs, a
//!   vertical deadband, eased look-ahead, a fall leash, zoom-scaled framing and teleport
//!   reset; whole-pixel snapping happens only for presentation.
//! * Mouse-wheel camera zoom across four pixel-art stops (0.5×, 1×, 1.5×, 2×), smoothly
//!   tweened with whole-pixel snapped follow and middle-click reset; tile streaming
//!   expands with the zoomed-out view. HUD with seed, biome, screen tile, height/tier,
//!   zoom and FPS. `N` cycles the curated seed list, `C` opens a seed prompt for any
//!   unsigned 64-bit seed, `R` jumps to a random world, `B` teleports to the next
//!   biome's terrain-rich sample, `H` toggles HUD.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::{Hdr, RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::sprite_render::SpriteMaterial;
use bevy::window::PrimaryWindow;

use terrain_smooth::{
    Biome, HeightField, Px, PropKind, SEEDS, SmoothTerrain, SplitMix64, TILE_PX,
    advance_explorer,
};

use super::anim::{AnimInput, LandEvent, PlayerAnimator, StepSide};
use super::art::prop_sprite;
use super::camera::FollowState;
use super::fire::{FireSiteCache, prop_cleared_by_fire};
use super::locomotion::{
    LocomotionState, STEER_DIRECT_ACCEPT, steer_candidates, stride_distance,
};
use super::fx::{
    FootSide, PlayerFxEvent, PlayerFxPlugin, PlayerFxQueue, PlayerFxSet,
};
use super::occlusion::{
    PlayerOcclusionMaterial, create_player_occlusion_mats, register_player_occlusion,
    sync_player_occlusion,
};
use super::relief::{ReliefConfig, TerrainRelief, TerrainReliefPlugin};
use super::shader_fx::{
    FrontCrown, PropFxRig, RockShadeInput, TerrainFxConfig, bloom_for_mode, spawn_prop_fx,
};
use super::swim::{self, WaterPosture};
use super::water_world::{
    WaterInteractionQueue, WaterStepEvent, WaterStrokeEvent, water_at,
};
use super::world_life::{LifeKind, LifeLayer, collect_tile_life};
use crate::player_art::{self, Dir8, PLAYER_H, PLAYER_W, PlayerAnim};
use crate::sky_pass::SkyState;
use crate::terrain::rock_atlas::rock_scatter_is_solid;

/// Virtual view size in world pixels (the 480×270 pixel grid).
pub const VIEW_W: u32 = 480;
pub const VIEW_H: u32 = 270;
/// Default integer window scale (2× → 960×540).
pub const WINDOW_SCALE: u32 = 2;
/// Camera vertical extent: 270 world units → 1 world unit = 1 virtual pixel.
pub const VIEW_HEIGHT: f32 = 270.0;
/// Mouse-wheel zoom stops. At the default 960×540 window (2× the 480×270 virtual grid)
/// each stop maps one world pixel to a whole number of screen pixels, keeping pixel art
/// crisp: 0.5× → 1 px, 1× → 2 px (default), 1.5× → 3 px, 2× → 4 px.
pub const ZOOM_LEVELS: [f32; 4] = [0.5, 1.0, 1.5, 2.0];
/// Default camera zoom: the 480×270 virtual view.
pub const ZOOM_DEFAULT: f32 = ZOOM_LEVELS[1];
/// Widest zoom-out: 0.5× shows a 960×540 world region.
pub const ZOOM_MIN: f32 = ZOOM_LEVELS[0];
/// Closest zoom-in: 2× shows a 240×135 world region.
pub const ZOOM_MAX: f32 = ZOOM_LEVELS[3];

/// Explorer movement constants (same feel as the existing water / terrain scenes).
pub const WALK_SPEED: f32 = 68.0;
pub const SPRINT_SPEED: f32 = 104.0;
/// Visual-only hop: v² / 2g = 78² / (2·250) ≈ 12.2 px apex.
pub const JUMP_VEL: f32 = 78.0;
pub const GRAVITY: f32 = 250.0;

/// Prefetch margin beyond the view rect, in px (one tile).
const PREFETCH_MARGIN_PX: f32 = TILE_PX as f32;
/// Tiles are only unloaded once they are this far outside the view (two tiles).
const KEEP_MARGIN_PX: f32 = 2.0 * TILE_PX as f32;
/// Maximum tile bakes per frame while streaming.
const LOADS_PER_FRAME: usize = 2;
/// Streaming time budget per frame (ms): once this much time was spent baking tiles in
/// the current frame, no further tile is started (normally capping streaming at one
/// tile per frame at ~8–12 ms/bake after the 8-tier MAX_Z scan increase).
const STREAM_BUDGET_MS: f32 = 12.0;

/// The cosmetic Space hop is refused when terrain within this radius of the feet differs
/// from the current ground by more than [`HOP_CLIFF_CLEARANCE_PX`] — i.e. next to a cliff
/// face or high wall. Steepest walkable ramps/hills change < 7 px over 9 px, so they never
/// trigger this; tier cliffs (16 px) do. This stops hopping off (or at) high walls.
const HOP_CLIFF_PROBE_PX: f32 = 9.0;
const HOP_CLIFF_CLEARANCE_PX: f32 = 10.0;

/// Base z of the y-sorted sprite band (tiles are drawn at z = 0).
pub(super) const SPRITE_Z_BASE: f32 = 2.5;
/// Player-over-prop tie-break in y-sort z units (0.0005 z = 0.5 px of view depth).
pub(super) const PLAYER_Z_BIAS: f32 = 0.0005;
/// The ground shadow sits this far below the player sprite in z units (0.5 px).
const SHADOW_Z_OFFSET: f32 = 0.0005;
/// Z units per pixel of implied view depth (`world_y + ground_z`).
pub(super) const SORT_Z_PER_PX: f32 = 0.001;

// Pure movement lives in the engine crate; re-export for convenience.
pub use terrain_smooth::{DropStart, MoveOutcome};

// ============================================================================
// Resources
// ============================================================================

/// World generation state. Replaced wholesale when cycling seeds.
#[derive(Resource)]
pub struct SmoothWorld {
    pub terrain: SmoothTerrain,
    pub seed: u64,
    pub seed_index: usize,
    /// Index of the next biome the `B` key teleports to.
    pub next_biome: usize,
}

/// The active seed for this showcase run is the first entry of [`SEEDS`].
pub fn boot_seed() -> (u64, usize) {
    (SEEDS[0], 0)
}

#[derive(Clone, Copy, Debug)]
pub struct FallState {
    pub from: Px,
    pub landing: Px,
    pub t: f32,
    pub duration: f32,
    pub arc_h: f32,
}

/// Explorer state in world coordinates (feet point, world px, y DOWN).
#[derive(Resource)]
pub struct Explorer {
    pub pos: Px,
    pub facing: Dir8,
    pub moving: bool,
    /// Visual-only hop offset above the ground (never affects traversal).
    pub jump_z: f32,
    pub jump_vel: f32,
    pub fall: Option<FallState>,
    /// Clip/frame state machine (idle/walk/run/turn/jump/fall/land + subtle idle beats).
    pub anim: PlayerAnimator,
    /// Procedural ground locomotion: smoothed velocity, slope speed factor and Walk/Run
    /// gait hysteresis ([`super::locomotion`]).
    pub locomotion: LocomotionState,
    /// Normalized water depth under the feet last frame (`0.0` on dry land), from the
    /// same world depth field the water tiles/shaders render.
    pub water_depth: f32,
    /// Posture derived from `water_depth`: Dry / Ankle / Knee / Waist / Swim.
    pub posture: WaterPosture,
    /// Grounded in shallow water (ankle/knee/waist): the depth-scaled wade crop applies.
    pub wading: bool,
    /// Grounded in deep water: floating and swimming (swim clips + swim rules active).
    pub swimming: bool,
}

impl Explorer {
    pub fn new(pos: Px) -> Self {
        Self {
            pos,
            facing: Dir8::Down,
            moving: false,
            jump_z: 0.0,
            jump_vel: 0.0,
            fall: None,
            anim: PlayerAnimator::new(),
            locomotion: LocomotionState::new(),
            water_depth: 0.0,
            posture: WaterPosture::Dry,
            wading: false,
            swimming: false,
        }
    }

    pub fn reset(&mut self, pos: Px) {
        *self = Self::new(pos);
    }

    /// Ground-plane position `(x, y)` and visual lift (px above the ground) for drawing.
    /// The caller projects with `screen_y = y − z(x, y) − lift`.
    pub fn ground_pose(&self) -> (f32, f32, f32) {
        match self.fall {
            Some(f) => {
                let t = (f.t / f.duration.max(0.001)).clamp(0.0, 1.0);
                let e = t * t * (3.0 - 2.0 * t);
                let x = f.from.x + (f.landing.x - f.from.x) * e;
                let y = f.from.y + (f.landing.y - f.from.y) * e;
                let lift = (std::f32::consts::PI * t).sin() * f.arc_h;
                (x, y, lift)
            }
            None => (self.pos.x, self.pos.y, self.jump_z),
        }
    }
}

/// Camera follow + zoom state: terrain-aware follow, the whole-pixel snapped position,
/// and the mouse-wheel zoom target/tweened value (`1.0` = default view, `> 1` closer,
/// `< 1` wider). `focus` is the continuous camera centre in the height-projected
/// screen space (x right, y DOWN), including bias and look-ahead.
#[derive(Resource)]
pub struct CameraRig {
    pub snapped: (f32, f32),
    /// Zoom target written by mouse-wheel input.
    pub zoom: f32,
    /// Exponentially smoothed zoom applied to the camera projection.
    pub smoothed_zoom: f32,
    /// World coverage for the water overlay: follows zoom-out immediately, and only
    /// shrinks after a zoom-in tween fully settles (so water never reallocates per frame).
    pub cover_zoom: f32,
    /// Fractional wheel/trackpad notches accumulated until the next whole stop.
    wheel_accum: f32,
    /// Terrain-aware follow state (pure math in `super::camera`).
    follow: FollowState,
}

impl CameraRig {
    /// Create the rig focused on a projected screen-space target `(x, y − z)` at the
    /// default 1× zoom. The feet rest slightly below centre (`CAMERA_Y_BIAS`).
    pub fn new(screen_target: Vec2) -> Self {
        let follow = FollowState::new(screen_target, 1.0);
        let focus = follow.focus();
        Self {
            snapped: (focus.x.round(), focus.y.round()),
            zoom: ZOOM_DEFAULT,
            smoothed_zoom: ZOOM_DEFAULT,
            cover_zoom: ZOOM_DEFAULT,
            wheel_accum: 0.0,
            follow,
        }
    }

    /// Continuous camera centre in projected screen coords (x right, y DOWN), including
    /// look-ahead. All screen-space consumers (tile streaming, water, relief, clouds)
    /// read either this or the whole-pixel [`Self::snapped`] position.
    pub fn focus(&self) -> Vec2 {
        self.follow.focus()
    }

    /// Jump straight to a projected screen-space target (seed / biome teleport): hard-cut
    /// the follow state so no spring velocity or look-ahead carries across the map.
    pub fn snap_to(&mut self, screen_target: Vec2) {
        self.follow.snap(screen_target, self.zoom_scale());
        let focus = self.follow.focus();
        self.snapped = (focus.x.round(), focus.y.round());
    }

    /// Advance the follow + zoom tween by `dt` seconds toward the explorer's projected
    /// screen-space target `(ground_x, ground_y − ground_z)`. Whole virtual-pixel snapping
    /// happens here, after the continuous focus has moved; smoothing never reads the
    /// snapped position back.
    pub fn step_follow(&mut self, dt: f32, screen_target: Vec2) {
        let dt = dt.clamp(0.0, 0.1);
        // Snappy exponential zoom tween between pixel-art stops; snap the last sub-0.5% so
        // the projection and water coverage settle.
        let zoom_k = 1.0 - (-dt * 14.0).exp();
        self.smoothed_zoom += (self.zoom - self.smoothed_zoom) * zoom_k;
        // Water coverage grows at once for zoom-out, then shrinks only when the tween settles.
        if self.zoom < self.cover_zoom {
            self.cover_zoom = self.zoom;
        }
        if (self.zoom - self.smoothed_zoom).abs() < 0.0005 {
            self.smoothed_zoom = self.zoom;
            self.cover_zoom = self.zoom;
        }
        self.follow.step(dt, screen_target, self.zoom_scale());
        // Whole virtual pixels only: the 480×270 grid must never shimmer on sub-pixels.
        let focus = self.follow.focus();
        self.snapped = (focus.x.round(), focus.y.round());
    }

    /// Framing scale relative to the default zoom (`1/zoom`): bias, deadband, look-ahead
    /// and leash shrink/grow with the visible world rect so they keep the same screen-space
    /// size through zoom tweens.
    fn zoom_scale(&self) -> f32 {
        ZOOM_DEFAULT / self.smoothed_zoom.clamp(ZOOM_MIN, ZOOM_MAX)
    }

    /// Step the zoom target by whole wheel notches (positive = closer, negative = wider),
    /// clamping at the first/last [`ZOOM_LEVELS`] stop. Fractional notches (trackpads)
    /// accumulate until they cross one whole line.
    pub fn zoom_by(&mut self, notches: f32) {
        if !notches.is_finite() {
            return;
        }
        self.wheel_accum += notches;
        let steps = self.wheel_accum.trunc();
        if steps == 0.0 {
            return;
        }
        self.wheel_accum -= steps;
        let current = ZOOM_LEVELS
            .iter()
            .position(|&z| (z - self.zoom).abs() < 0.01)
            .unwrap_or(1);
        let last = ZOOM_LEVELS.len() as i32 - 1;
        let next = (current as i32 + steps as i32).clamp(0, last) as usize;
        self.zoom = ZOOM_LEVELS[next];
        // At a stop limit, drop leftover scroll so reversing direction responds at once.
        if next == current || next == 0 || next == last as usize {
            self.wheel_accum = 0.0;
        }
    }

    /// Return to the default 1× view (middle mouse button).
    pub fn reset_zoom(&mut self) {
        self.zoom = ZOOM_DEFAULT;
        self.wheel_accum = 0.0;
    }

    /// Orthographic projection scale for the smoothed zoom (larger scale = wider view).
    pub fn projection_scale(&self) -> f32 {
        1.0 / self.smoothed_zoom.clamp(ZOOM_MIN, ZOOM_MAX)
    }

    /// Zoom whose world extents cover the overlay: it grows immediately for a zoom-out
    /// and shrinks only once a zoom-in tween settles.
    pub fn coverage_zoom(&self) -> f32 {
        self.cover_zoom.clamp(ZOOM_MIN, ZOOM_MAX)
    }
}

struct LoadedTile {
    entity: Entity,
    texture: Handle<Image>,
    life_textures: Vec<Handle<Image>>,
    /// Solid prop footprints (world ground-plane x/y, radius px) owned by this tile:
    /// tree trunks, cacti and boulder-and-larger rocks. Soft flora, pebbles and small
    /// rocks add none.
    colliders: Vec<SolidCollider>,
}

/// Player feet-box half extents (world px) — the same 9×5 box the terrain walker uses.
const FEET_HALF_X: f32 = 4.5;
const FEET_HALF_Y: f32 = 2.6;

/// One solid ground footprint of a prop sprite in sprite-local pixels. At runtime it sits at
/// `(base_x + dx, base_y + dy)` (world x right, world y DOWN, so `dy < 0` is up-screen);
/// the walker expands it by the explorer's 9×5 feet box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropFootprint {
    pub dx: f32,
    pub dy: f32,
    pub rx: f32,
    pub ry: f32,
}

/// One solid prop footprint on the ground plane (world x right, world y DOWN, half extents
/// `rx`/`ry` px). The ellipse replaces the old single disc so a rock's footprint can be
/// shallow in view depth and so an arch gets one ellipse per leg instead of one disc
/// spanning its walkable opening.
#[derive(Clone, Copy, Debug)]
pub(super) struct SolidCollider {
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
}

/// Rows above a rock's base line scanned for its ground contacts.
const ROCK_FOOT_BAND_ROWS: usize = 8;
/// Ground-footprint depth as a fraction of its half-width (3/4-view foreshortening).
const ROCK_FOOT_DEPTH: f32 = 0.42;
/// Feet narrower than 8 px across stay walk-through.
const ROCK_FOOT_MIN_HALF_WIDTH: f32 = 4.0;

/// Solid ground footprints (sprite-local) of a scatter prop's visible pixels.
///
/// * trees block at the trunk and cacti at the stem (derived from the sprite width, one
///   disc centred on the base point as before);
/// * rocks are measured from the **lowest** opaque band above the base line: every
///   contiguous column run ≥ 8 px is one foot, an ellipse with half-width equal to that
///   run and a shallow depth (`ROCK_FOOT_DEPTH`). An arch therefore gets one ellipse per
///   leg with its walkable opening left free, and no rock leaves an invisible wall in
///   front of its visible base;
/// * bushes, flowers, grass, reeds and glowcaps are soft and never block.
///
/// Callers that know the scatter variant must use [`prop_solid_footprints_for`], which
/// keeps atlas pebble and small-rock classes fully walk-through.
fn prop_solid_footprints(
    kind: PropKind,
    width: f32,
    height: u32,
    base_offset_y: u32,
    pixels: &[u8],
) -> Vec<PropFootprint> {
    match kind {
        PropKind::Oak
        | PropKind::AutumnOak
        | PropKind::Pine
        | PropKind::SnowPine
        | PropKind::Acacia
        | PropKind::JungleTree => disc((width * 0.11).clamp(3.6, 7.5)),
        PropKind::DeadTree => disc((width * 0.12).clamp(3.2, 6.5)),
        PropKind::Cactus => disc((width * 0.26).clamp(3.6, 7.0)),
        PropKind::Rock => rock_footprints(width, height, base_offset_y, pixels),
        _ => Vec::new(),
    }
}

/// Solid footprints for one scatter prop variant. `PropKind::Rock` variants in the
/// atlas `pebble` and `small` classes are pure decoration: they never get a collider,
/// so the explorer walks straight over them. Boulders, outcrops, spires and giants keep
/// the per-foot ellipses measured from their visible base pixels.
fn prop_solid_footprints_for(
    kind: PropKind,
    variant: u8,
    width: f32,
    height: u32,
    base_offset_y: u32,
    pixels: &[u8],
) -> Vec<PropFootprint> {
    if kind == PropKind::Rock && !rock_scatter_is_solid(variant) {
        return Vec::new();
    }
    prop_solid_footprints(kind, width, height, base_offset_y, pixels)
}

fn disc(r: f32) -> Vec<PropFootprint> {
    vec![PropFootprint {
        dx: 0.0,
        dy: 0.0,
        rx: r,
        ry: r,
    }]
}

/// Measured solid-rock footprints from the visible pixel columns of the lowest
/// [`ROCK_FOOT_BAND_ROWS`] rows above the base line. Each contiguous run of opaque columns
/// narrow enough to be a pebble sliver is skipped; every other run becomes one ellipse
/// whose front (south) rim touches the rock's base line.
fn rock_footprints(
    width: f32,
    height: u32,
    base_offset_y: u32,
    pixels: &[u8],
) -> Vec<PropFootprint> {
    let w = width.max(0.0) as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return Vec::new();
    }
    let base_row = h.saturating_sub(1 + base_offset_y as usize);
    let top = (base_row + 1).saturating_sub(ROCK_FOOT_BAND_ROWS);
    let opaque = |x: usize| -> bool {
        (top..=base_row).any(|y| pixels[(y * w + x) * 4 + 3] >= 128)
    };
    let mut out = Vec::new();
    let mut x = 0;
    while x < w {
        if !opaque(x) {
            x += 1;
            continue;
        }
        let start = x;
        while x < w && opaque(x) {
            x += 1;
        }
        let run = (x - start) as f32;
        let rx = run * 0.5;
        if rx < ROCK_FOOT_MIN_HALF_WIDTH {
            continue;
        }
        // 3/4 view: the ground footprint is much shallower than the sprite's visible width.
        let ry = (rx * ROCK_FOOT_DEPTH).clamp(4.0, 16.0);
        out.push(PropFootprint {
            dx: (start as f32 + x as f32) * 0.5 - w as f32 * 0.5,
            // The ellipse centre sits behind (up-screen from) the base line by its own
            // depth, so its front rim lands exactly on the visible stone's base edge.
            dy: -ry,
            rx,
            ry,
        });
    }
    out
}

/// Body alpha cutoff of `sprite_shadow.wesl`; mask pixels at or above it are solid rock.
const ROCK_SHADOW_BODY_ALPHA: f32 = 0.85;
/// Coverage of the soft interior fill written into rock cast masks (`0.5` linear).
const ROCK_SHADOW_FILL_ALPHA: u8 = 128;
/// Fraction of a rock sprite's body height treated as its ground-contact foot band when
/// grounding the cast mask (at least [`ROCK_SHADOW_FOOT_MIN_ROWS`] rows).
const ROCK_SHADOW_FOOT_FRACTION: f32 = 0.16;
const ROCK_SHADOW_FOOT_MIN_ROWS: usize = 8;

/// Cast-shadow source mask for rock art. The visible sprite is untouched.
///
/// * **Solid rock** (`255`) is the sprite's real opaque silhouette above the base line
///   (alpha ≥ the shadow shader's 0.85 body cutoff).
/// * **Soft fill** (`ROCK_SHADOW_FILL_ALPHA`) marks transparent pixels between a row's
///   leftmost and rightmost opaque pixel — an arch's see-through interior, cracks and
///   gaps between stacked stones. `sprite_shadow.wesl` treats these partial values as
///   soft, partial coverage blurred wider than a real contact, so the interior shade reads
///   lighter than the solid legs/lintel while the arch's silhouette stays readable and
///   the shadow never splits into detached blobs with a bright gap.
/// * **Foot grounding**: columns that carry solid rock in the lowest foot band are filled
///   solid down to the base line. A rounded boulder / stone pile has its silhouette's
///   lowest opaque pixel a few rows above the base line near the edges, which used to
///   project the shadow detached from the visible base at sheared morning/sunset angles;
///   grounding the footprint columns keeps the cast shadow attached to the rock. A true
///   opening (arch / split-foot rock) has no solid pixel in the foot band and stays open.
/// * Baked ground-shadow rows below the base line stay empty.
fn rock_cast_shadow_mask(pixels: &[u8], width: u32, height: u32, base_offset_y: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut mask = vec![0u8; w * h * 4];
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return mask;
    }
    let base_row = h.saturating_sub(1 + base_offset_y as usize);
    let mut solid = vec![false; w];
    for y in 0..=base_row {
        let mut first = None;
        let mut last = None;
        for x in 0..w {
            let a = pixels[(y * w + x) * 4 + 3] as f32 / 255.0;
            solid[x] = a >= ROCK_SHADOW_BODY_ALPHA;
            if solid[x] {
                first.get_or_insert(x);
                last = Some(x);
            }
        }
        if let (Some(lo), Some(hi)) = (first, last) {
            for x in lo..=hi {
                let o = (y * w + x) * 4;
                mask[o] = 255;
                mask[o + 1] = 255;
                mask[o + 2] = 255;
                mask[o + 3] = if solid[x] { 255 } else { ROCK_SHADOW_FILL_ALPHA };
            }
        }
    }
    // Ground the silhouette: every foot-band column casts from the base line, closing the
    // gap between a rounded rock bottom and its sheared cast shadow.
    let body_rows = base_row + 1;
    let foot_rows = (((body_rows as f32) * ROCK_SHADOW_FOOT_FRACTION).round() as usize)
        .max(ROCK_SHADOW_FOOT_MIN_ROWS)
        .min(body_rows);
    let foot_top = (base_row + 1).saturating_sub(foot_rows);
    for x in 0..w {
        let lowest = (foot_top..=base_row).rev().find(|&y| {
            pixels[(y * w + x) * 4 + 3] as f32 / 255.0 >= ROCK_SHADOW_BODY_ALPHA
        });
        if let Some(low) = lowest {
            for y in (low + 1)..=base_row {
                let o = (y * w + x) * 4;
                mask[o] = 255;
                mask[o + 1] = 255;
                mask[o + 2] = 255;
                mask[o + 3] = 255;
            }
        }
    }
    mask
}

/// Removes a rock sprite's baked ground-contact shadow band (every soft/translucent row
/// below the base line). Rocks are grounded by the dynamic sun/moon cast mask + contact
/// ellipse now; the baked band was a static dark bar under the stone that never moved with
/// the light. Only translucent shadow rows below the base line are cleared; opaque art and
/// all body rows stay untouched.
fn strip_rock_baked_shadow_band(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    base_offset_y: u32,
) {
    let w = width as usize;
    let h = height as usize;
    if base_offset_y == 0 || w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return;
    }
    let base_row = h.saturating_sub(1 + base_offset_y as usize);
    for y in (base_row + 1)..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            if pixels[o + 3] < 255 {
                pixels[o..o + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
}

// ============================================================================
// Rock planting (partial burial)
// ============================================================================

/// Share of scatter rocks left fully seated, then lightly and deeply planted.
const ROCK_SEATED_PCT: u64 = 50;
const ROCK_LIGHT_PCT: u64 = 32;
/// Deepest burial as a fraction of the rock's visible body rows, plus an absolute row cap.
const ROCK_BURY_MAX_FRACTION: f32 = 0.22;
const ROCK_BURY_MAX_ROWS: f32 = 16.0;

/// Deterministic planting depth (whole sprite rows buried below the ground line) for one
/// scatter rock at world `(x, y)`. Hashes the rounded world cell + variant, so the same
/// rock always gets the same depth across tiles and rebuilds: ~50 % stay fully seated,
/// ~32 % sink 5–10 % of their body and ~18 % sink 12–20 %. The result is capped at 22 % of
/// the body and 16 rows so every rock keeps a readable silhouette. The buried rows stay
/// in the sprite texture; `foliage_sway.wesl` clips everything below the raised ground
/// line, while the shadow, reflection and occlusion all reuse the same effective base
/// offset, so a buried rock casts from its visible cut edge.
fn rock_bury_rows(x: f32, y: f32, variant: u8, body_rows: f32) -> f32 {
    if body_rows < 6.0 {
        return 0.0;
    }
    let cell_x = x.floor() as i64 as u64;
    let cell_y = y.floor() as i64 as u64;
    let mut h = cell_x
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ cell_y.wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (variant as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    let roll = h % 100;
    let frac = if roll < ROCK_SEATED_PCT {
        0.0
    } else if roll < ROCK_SEATED_PCT + ROCK_LIGHT_PCT {
        0.05 + ((h >> 8) % 6) as f32 * 0.01
    } else {
        0.12 + ((h >> 8) % 9) as f32 * 0.01
    };
    if frac <= 0.0 {
        return 0.0;
    }
    let rows = (body_rows * frac).round().max(1.0);
    rows.min((body_rows * ROCK_BURY_MAX_FRACTION).min(ROCK_BURY_MAX_ROWS).round())
}

/// True when moving from `from` to `to` would enter (or press deeper into) a solid prop
/// footprint. The player's 9×5 feet box is tested as the footprint ellipse expanded by the
/// feet half extents. Moving *away* from a footprint is always allowed, so a spawn or
/// teleport that lands beside/inside a trunk or boulder can never trap the explorer.
fn solid_blocked(cache: &ChunkCache, from: Vec2, to: Vec2) -> bool {
    for tile in cache.loaded.values() {
        for c in &tile.colliders {
            let rx = c.rx + FEET_HALF_X;
            let ry = c.ry + FEET_HALF_Y;
            let nx = (to.x - c.x) / rx;
            let ny = (to.y - c.y) / ry;
            let n2 = nx * nx + ny * ny;
            if n2 >= 1.0 {
                continue;
            }
            let ox = (from.x - c.x) / rx;
            let oy = (from.y - c.y) / ry;
            let o2 = ox * ox + oy * oy;
            if o2 >= 1.0 || n2 < o2 - 1e-6 {
                return true;
            }
        }
    }
    false
}

/// Streamed screen-space tile cache.
#[derive(Resource, Default)]
pub struct ChunkCache {
    loaded: HashMap<(i32, i32), LoadedTile>,
}

impl ChunkCache {
    pub fn len(&self) -> usize {
        self.loaded.len()
    }

    pub fn is_empty(&self) -> bool {
        self.loaded.is_empty()
    }
}

/// HUD visibility flag (`H`).
#[derive(Resource)]
pub struct SmoothHud {
    pub visible: bool,
}

impl Default for SmoothHud {
    fn default() -> Self {
        Self { visible: true }
    }
}

/// In-game seed travel prompt (`C`): type any decimal `u64` seed, Enter loads it.
/// While open, gameplay input (movement, hop, biome teleport, seed cycling) is
/// swallowed so digits never steer the explorer.
#[derive(Resource)]
pub struct SeedPrompt {
    pub open: bool,
    pub input: String,
    pub message: String,
}

impl Default for SeedPrompt {
    fn default() -> Self {
        Self {
            open: false,
            input: String::new(),
            message: String::new(),
        }
    }
}

const SEED_PROMPT_HINT: &str =
    "Type a seed (0 to 18446744073709551615) · Enter travel · Esc cancel";

/// One generated prop art entry: nearest-filtered sprite texture plus the sprite metrics
/// the shader FX need (quad size and the baked ground-shadow rows below the base line).
pub struct PropArtEntry {
    pub handle: Handle<Image>,
    /// Cast-shadow source: the visible sprite, or for rocks an encoded rock cast mask
    /// (opaque shell at 255 + soft partial interior fill at 128).
    pub shadow_handle: Handle<Image>,
    /// Baked rock-shading data (`Rgba8Unorm`): R/G normal xy, B ridge/cavity bias, A stone
    /// tone code (see `smooth_terrain::rock_shade`). Non-rocks bind the shared 1×1 neutral
    /// texture; the shader only samples it for `kind == 0`.
    pub rock_data: Handle<Image>,
    /// Stone-ramp swatches (linear RGB, dark → light) for the baked rock shading path.
    pub rock_ramp: [Vec4; 8],
    /// Number of valid swatches; `0` selects the analytic fallback rock shading.
    pub rock_ramp_len: f32,
    pub width: f32,
    pub height: f32,
    pub base_offset_y: f32,
    /// Two-layer tree crowns: dark canopy tier-groove row (sprite px from the top) where
    /// the lagging front crown layer splits off; `None` for non-trees and tiny sprites.
    pub front_split: Option<f32>,
    /// Solid ground footprints measured from the sprite's visible pixels (empty = walk-through).
    pub footprints: Vec<PropFootprint>,
}

/// Generated prop sprite handles per (biome, kind, variant).
#[derive(Resource)]
pub struct PropArt {
    map: HashMap<(Biome, PropKind, u8), PropArtEntry>,
    /// 1×1 neutral rock-shading data bound by every non-rock prop (never sampled).
    rock_data_dummy: Handle<Image>,
}

impl PropArt {
    fn build(images: &mut Assets<Image>) -> Self {
        let mut map = HashMap::new();
        let dummy = images.add(make_data_image(
            1,
            1,
            &[128, 128, 128, 0],
            "smooth_prop_rock_shade_dummy",
        ));
        for biome in Biome::ALL {
            for kind in PropKind::ALL {
                for v in 0..kind.variant_count() {
                    let art = prop_sprite(kind, v, biome);
                    let footprints = prop_solid_footprints_for(
                        kind,
                        v,
                        art.width as f32,
                        art.height,
                        art.base_offset_y,
                        &art.pixels,
                    );
                    // Rocks: drop the baked contact-shadow band entirely. It read as a thick
                    // static dark bar under every rock that never moved with the sun; the
                    // dynamic cast mask + contact ellipse own all grounding now.
                    let mut visible = art.pixels.clone();
                    if kind == PropKind::Rock {
                        strip_rock_baked_shadow_band(
                            &mut visible,
                            art.width,
                            art.height,
                            art.base_offset_y,
                        );
                    }
                    let handle = images.add(make_image(
                        art.width,
                        art.height,
                        &visible,
                        "smooth_prop_nearest",
                    ));
                    let shadow_handle = if kind == PropKind::Rock {
                        let mask = rock_cast_shadow_mask(
                            &art.pixels,
                            art.width,
                            art.height,
                            art.base_offset_y,
                        );
                        images.add(make_image(
                            art.width,
                            art.height,
                            &mask,
                            "smooth_prop_rock_shadow_mask",
                        ))
                    } else {
                        handle.clone()
                    };
                    // Rocks: bake tangent normals + ridge/cavity + the sprite's own stone
                    // ramp for the palette-locked, light-driven rock shading.
                    let mut rock_data = dummy.clone();
                    let mut rock_ramp = [Vec4::ZERO; 8];
                    let mut rock_ramp_len = 0.0f32;
                    if kind == PropKind::Rock
                        && let Some(bake) = super::rock_shade::bake_rock_shade(
                            art.width,
                            art.height,
                            art.base_offset_y,
                            &art.pixels,
                        )
                    {
                        rock_data = images.add(make_data_image(
                            art.width,
                            art.height,
                            &bake.data,
                            "smooth_prop_rock_shade_data",
                        ));
                        rock_ramp = bake.ramp;
                        rock_ramp_len = bake.ramp_len as f32;
                    }
                    // Dense-crowned trees split into a back layer (full sprite) plus a
                    // lagging front crown layer below a dark tier groove; palms, dead
                    // sprites and other kinds without a canopy band stay single-layer.
                    let front_split = if matches!(
                        kind,
                        PropKind::Oak
                            | PropKind::AutumnOak
                            | PropKind::Pine
                            | PropKind::SnowPine
                            | PropKind::Acacia
                            | PropKind::JungleTree
                            | PropKind::DeadTree
                    ) {
                        tree_canopy_split_y(art.width, art.height, art.base_offset_y, &art.pixels)
                    } else {
                        None
                    };
                    map.insert(
                        (biome, kind, v),
                        PropArtEntry {
                            handle,
                            shadow_handle,
                            rock_data,
                            rock_ramp,
                            rock_ramp_len,
                            width: art.width as f32,
                            height: art.height as f32,
                            base_offset_y: art.base_offset_y as f32,
                            front_split,
                            footprints,
                        },
                    );
                }
            }
        }
        Self {
            map,
            rock_data_dummy: dummy,
        }
    }

    fn get(&self, biome: Biome, kind: PropKind, variant: u8) -> Option<&PropArtEntry> {
        self.map
            .get(&(biome, kind, variant % kind.variant_count().max(1)))
    }
}

/// Picks the dark canopy tier-groove row (sprite px from the top) where a two-layer tree
/// crown splits into a back layer and a lagging front layer. Looks in the canopy band
/// 40–62 % of the body height above the base for the darkest row that still spans most of
/// the canopy, so the cut rides an existing shadow groove instead of slicing across
/// leaves; tiny/columnar sprites (saplings, driftwood, palms without a wide canopy) get
/// `None` and stay single-layer.
fn tree_canopy_split_y(width: u32, height: u32, base_offset_y: u32, pixels: &[u8]) -> Option<f32> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return None;
    }
    let base_off = (base_offset_y as usize).min(h / 3);
    let body_bottom = h.saturating_sub(base_off);
    if body_bottom < 32 {
        return None;
    }
    let y_lo = (((body_bottom as f32) * (1.0 - 0.62)).round() as usize).min(body_bottom - 1);
    let y_hi = (((body_bottom as f32) * (1.0 - 0.40)).round() as usize).min(body_bottom - 1);
    if y_lo >= y_hi {
        return None;
    }
    let mut rows: Vec<(usize, f32, f32)> = Vec::new();
    let mut covs: Vec<f32> = Vec::new();
    for y in y_lo..=y_hi {
        let mut count = 0usize;
        let mut lum = 0.0f32;
        for x in 0..w {
            let off = (y * w + x) * 4;
            if pixels[off + 3] >= 128 {
                lum += 0.299 * pixels[off] as f32
                    + 0.587 * pixels[off + 1] as f32
                    + 0.114 * pixels[off + 2] as f32;
                count += 1;
            }
        }
        if count > 0 {
            rows.push((y, count as f32, lum / count as f32));
            covs.push(count as f32);
        }
    }
    if rows.is_empty() {
        return None;
    }
    covs.sort_by(|a, b| a.total_cmp(b));
    let median = covs[covs.len() / 2];
    let mut best: Option<(f32, usize)> = None;
    for &(y, count, mean) in &rows {
        if count < median * 0.6 {
            continue;
        }
        let frac = 1.0 - (y as f32 / body_bottom as f32);
        let score = mean + (frac - 0.50).abs() * 12.0;
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, y));
        }
    }
    best.map(|(_, y)| y as f32)
}

/// Explorer sprite handles: every animation clip × 8 facings × frames + 3 shadow sizes.
#[derive(Resource)]
pub struct PlayerArt {
    /// `frames[anim.index()][facing.index()][frame]`
    frames: Vec<Vec<Vec<Handle<Image>>>>,
    /// Grounded, mid-air and high-air contact shadows (18×6, 14×5, 10×4).
    shadows: [Handle<Image>; 3],
}

impl PlayerArt {
    fn build(images: &mut Assets<Image>) -> Self {
        let mut frames = Vec::with_capacity(PlayerAnim::ALL.len());
        for anim in PlayerAnim::ALL {
            let mut per_facing = Vec::with_capacity(Dir8::ALL.len());
            for facing in Dir8::ALL {
                let mut per_frame = Vec::with_capacity(anim.frame_count());
                for frame in 0..anim.frame_count() {
                    let art = player_art::frame(anim, facing, frame);
                    per_frame.push(images.add(make_image(
                        art.width,
                        art.height,
                        &art.pixels,
                        "smooth_player_nearest",
                    )));
                }
                per_facing.push(per_frame);
            }
            frames.push(per_facing);
        }
        let shadows = [0u8, 1, 2].map(|level| {
            let art = player_art::shadow_frame(level);
            images.add(make_image(
                art.width,
                art.height,
                &art.pixels,
                "smooth_player_shadow_nearest",
            ))
        });
        Self { frames, shadows }
    }

    pub fn frame(&self, anim: PlayerAnim, facing: Dir8, frame: usize) -> &Handle<Image> {
        let per_frame = &self.frames[anim.index()][facing.index()];
        &per_frame[frame % per_frame.len()]
    }

    pub fn shadow(&self, level: u8) -> &Handle<Image> {
        &self.shadows[(level as usize).min(self.shadows.len() - 1)]
    }
}

// ============================================================================
// Components
// ============================================================================

#[derive(Component)]
struct TileSprite;
#[derive(Component)]
pub(super) struct PropSprite;
/// Implied view depth (`world_y + ground_z`) of a prop/life/ground-fauna base point.
/// This — not the projected screen row — decides y-sort order, because the 3/4
/// projection `screen_y = world_y − z` implies a camera looking north-and-down whose
/// depth axis is `world_y + z`.
#[derive(Component)]
pub(super) struct PropSortY(pub(super) f32);
#[derive(Component)]
pub(super) struct PlayerSprite;
/// Dimmed, water-tinted silhouette of the rows hidden under the waterline while wading.
/// Drawn just below the main sprite (same frame texture, bottom slice of the cell).
#[derive(Component)]
pub(super) struct PlayerSubmergedSprite;
#[derive(Component)]
pub(super) struct PlayerShadowSprite;
#[derive(Component)]
pub(super) struct SmoothCamera;
#[derive(Component)]
struct HudRoot;
#[derive(Component)]
struct HudLabel;
#[derive(Component)]
struct SeedPromptRoot;
#[derive(Component)]
struct SeedPromptLabel;

// ============================================================================
// Plugin
// ============================================================================

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SmoothSet {
    Input,
    Move,
    Camera,
    Stream,
    Sync,
    Hud,
}

/// Adds the smooth-terrain showcase: startup scene, ordered Update systems, HUD.
pub struct SmoothTerrainPlugin;

impl Plugin for SmoothTerrainPlugin {
    fn build(&self, app: &mut App) {
        register_player_occlusion(app);
        if !app.is_plugin_added::<PlayerFxPlugin>() {
            app.add_plugins(PlayerFxPlugin);
        }
        if !app.is_plugin_added::<super::water_live::LiveFaunaPlugin>() {
            app.add_plugins(super::water_live::LiveFaunaPlugin);
        }
        if !app.is_plugin_added::<super::water_world::WorldWaterPlugin>() {
            app.add_plugins(super::water_world::WorldWaterPlugin);
        }
        if !app.is_plugin_added::<super::shader_fx::TerrainShaderPlugin>() {
            app.add_plugins(super::shader_fx::TerrainShaderPlugin);
        }
        if !app.is_plugin_added::<super::sky::TerrainSkyPlugin>() {
            app.add_plugins(super::sky::TerrainSkyPlugin);
        }
        if !app.is_plugin_added::<super::weather::WeatherPlugin>() {
            app.add_plugins(super::weather::WeatherPlugin);
        }
        if !app.is_plugin_added::<super::fire::FirePlugin>() {
            app.add_plugins(super::fire::FirePlugin);
        }
        if !app.is_plugin_added::<TerrainReliefPlugin>() {
            app.add_plugins(TerrainReliefPlugin);
        }
        app.init_resource::<ChunkCache>()
            .init_resource::<SmoothHud>()
            .init_resource::<SeedPrompt>()
            .configure_sets(
                Update,
                (
                    SmoothSet::Input,
                    SmoothSet::Move,
                    SmoothSet::Camera,
                    SmoothSet::Stream,
                    SmoothSet::Sync,
                    SmoothSet::Hud,
                )
                    .chain(),
            )
            // Player FX consume the same frame's animation/footfall events, then the
            // camera/stream/sync/hud stages run.
            .configure_sets(
                Update,
                PlayerFxSet.after(SmoothSet::Move).before(SmoothSet::Camera),
            )
            .add_systems(Startup, setup_smooth)
            .add_systems(Update, smooth_hotkeys.in_set(SmoothSet::Input))
            .add_systems(Update, mouse_zoom.in_set(SmoothSet::Input))
            .add_systems(Update, move_explorer.in_set(SmoothSet::Move))
            .add_systems(Update, follow_camera.in_set(SmoothSet::Camera))
            .add_systems(Update, stream_tiles.in_set(SmoothSet::Stream))
            .add_systems(
                Update,
                (sync_visuals, sync_player_occlusion).in_set(SmoothSet::Sync),
            )
            .add_systems(Update, update_hud.in_set(SmoothSet::Hud))
            .add_systems(Update, update_seed_prompt.in_set(SmoothSet::Hud));
        // Dev-only, env-gated screenshot capture for visual diagnostics (no effect unless
        // `TERRAIN_SHOT` is set).
        if std::env::var_os("TERRAIN_SHOT").is_some() {
            app.add_systems(
                Update,
                dev_screenshot.after(SmoothSet::Hud),
            );
        }
    }
}

// ============================================================================
// Images
// ============================================================================

fn nearest_sampler(label: &'static str) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some(label.into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    })
}

fn make_image(width: u32, height: u32, pixels: &[u8], label: &'static str) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = nearest_sampler(label);
    image
}

/// Linear (non-sRGB) nearest-filtered data texture for baked rock shading (`Rgba8Unorm`;
/// see `smooth_terrain::rock_shade` for the channel layout).
fn make_data_image(width: u32, height: u32, pixels: &[u8], label: &'static str) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.to_vec(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = nearest_sampler(label);
    image
}

// ============================================================================
// Tile streaming helpers
// ============================================================================

/// Inclusive screen-space tile range intersecting the view rect (centre `focus`, screen
/// px, y DOWN) expanded by `margin` px on every side.
fn tile_range(focus: Vec2, half_w: f32, half_h: f32, margin: f32) -> (i32, i32, i32, i32) {
    let size = TILE_PX as f32;
    let min_x = ((focus.x - half_w - margin) / size).floor() as i32;
    let max_x = ((focus.x + half_w + margin) / size).floor() as i32;
    let min_y = ((focus.y - half_h - margin) / size).floor() as i32;
    let max_y = ((focus.y + half_h + margin) / size).floor() as i32;
    (min_x, max_x, min_y, max_y)
}

fn view_half_extents(window_q: &Query<&Window, With<PrimaryWindow>>, zoom: f32) -> (f32, f32) {
    let aspect = window_q
        .single()
        .ok()
        .map(|w| w.width() / w.height().max(1.0))
        .filter(|a| a.is_finite() && *a > 0.2)
        .unwrap_or(VIEW_W as f32 / VIEW_H as f32);
    let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
    (
        (VIEW_HEIGHT * 0.5) * aspect.max(1.0) / zoom,
        (VIEW_HEIGHT * 0.5) / zoom,
    )
}

/// Screen-space tile containing the explorer's projected position.
fn explorer_tile(world: &SmoothWorld, pos: Px) -> (i32, i32) {
    let sy = pos.y - world.terrain.height_at(pos.x, pos.y);
    (
        (pos.x / TILE_PX as f32).floor() as i32,
        (sy / TILE_PX as f32).floor() as i32,
    )
}

/// Bake and insert one tile (texture, sprite, prop children). No-op if already loaded.
#[allow(clippy::too_many_arguments)]
fn load_tile(
    world: &SmoothWorld,
    cache: &mut ChunkCache,
    images: &mut Assets<Image>,
    prop_art: &PropArt,
    commands: &mut Commands,
    tx: i32,
    ty: i32,
    fx_rig: &mut PropFxRig,
    fire_cache: &mut FireSiteCache,
) {
    if cache.loaded.contains_key(&(tx, ty)) {
        return;
    }
    let (baked, relief_data) = world.terrain.bake_tile_relief(tx, ty);
    fx_rig.relief.insert_tile(tx, ty, relief_data);
    let texture = images.add(make_image(
        TILE_PX as u32,
        TILE_PX as u32,
        &baked.pixels,
        "smooth_tile_nearest",
    ));
    let cx_f = tx as f32 * TILE_PX as f32 + 128.0;
    let cy_f = ty as f32 * TILE_PX as f32 + 128.0;
    let mut tile_commands = commands.spawn((
        TileSprite,
        Sprite::from_image(texture.clone()),
        Transform::from_xyz(cx_f, -cy_f, 0.0),
    ));
    let entity = tile_commands.id();
    // Campfires keep a small clearing: scatter props whose base falls inside a fire's
    // footprint are not spawned (nor given colliders) so a fire never grows out of a bush,
    // tree trunk or boulder. Uses the same deterministic per-seed cell cache as the fire
    // renderer, so placement and clearing can never disagree.
    let mut fire_clearings: Vec<super::fire::FireSite> = Vec::new();
    fire_cache.sites_for_tile(&world.terrain, tx, ty, &mut fire_clearings);
    // Ground world-life (dry reeds, shore stones, etc.) occupies the same ground layer as
    // scatter props: clear it around fires with the same rule so reeds never stand inside a
    // campfire ring. Underwater / floating / air life is untouched.
    let life: Vec<_> = collect_tile_life(&world.terrain, tx, ty)
        .into_iter()
        .filter(|l| {
            l.layer != LifeLayer::Ground
                || !fire_clearings.iter().any(|s| {
                    prop_cleared_by_fire(PropKind::Reeds, l.x as f32, l.sy as f32, s)
                })
        })
        .collect();
    let mut colliders: Vec<SolidCollider> = Vec::new();
    let mut life_textures = Vec::with_capacity(life.len());
    let life_handles: Vec<_> = life
        .iter()
        .map(|l| {
            let h = images.add(make_image(
                l.width,
                l.height,
                &l.pixels,
                "smooth_life_nearest",
            ));
            life_textures.push(h.clone());
            h
        })
        .collect();
    tile_commands.with_children(|parent| {
        for p in &baked.props {
            if fire_clearings
                .iter()
                .any(|s| prop_cleared_by_fire(p.kind, p.x.round(), p.screen_y.round(), s))
            {
                continue;
            }
            let Some(entry) = prop_art.get(p.biome, p.kind, p.variant) else {
                continue;
            };
            for f in &entry.footprints {
                colliders.push(SolidCollider {
                    x: p.x + f.dx,
                    y: p.y + f.dy,
                    rx: f.rx,
                    ry: f.ry,
                });
            }
            // Props snap to whole virtual pixels exactly like the preview (and like the
            // player sprite relative to the snapped camera), so nearest-filtered sprites
            // never sit on half pixels or jitter.
            let base_x = p.x.round();
            let base_y = p.screen_y.round();
            // True view depth of the base point: world_y + ground_z, where ground_z is
            // recovered exactly from `screen_y = world_y − z`.
            let sort_depth = p.y + (p.y - p.screen_y);
            // Every prop becomes a shader-driven Mesh2d quad (live wind sway, rim light,
            // glowcap emissive) plus a matching shadow emitter on the offscreen mask layer.
            // Rock masks use the encoded soft-fill scheme (shader modes 2/3); a rock with
            // split feet (arches) drops the central contact ellipse that would land in its
            // opening, since the silhouette's own base rows already give crisp foot contact.
            let shadow_mode = if p.kind == PropKind::Rock {
                if entry.footprints.len() > 1 { 3.0 } else { 2.0 }
            } else {
                1.0
            };
            // Some scatter rocks are planted partway into the ground: bury a deterministic
            // share of their body by raising the ground line (effective base offset). The
            // rock shader clips everything below it; shadow, reflection and occlusion use
            // the same offset, so the visible cut edge casts and reflects correctly.
            let bury = if p.kind == PropKind::Rock {
                rock_bury_rows(p.x, p.y, p.variant, entry.height - entry.base_offset_y)
            } else {
                0.0
            };
            spawn_prop_fx(
                parent,
                fx_rig,
                entry.handle.clone(),
                entry.shadow_handle.clone(),
                shadow_mode,
                p.kind,
                entry.width,
                entry.height,
                entry.base_offset_y + bury,
                base_x,
                base_y,
                sort_depth,
                p.y,
                cx_f,
                cy_f,
                entry
                    .front_split
                    .map(|split_y| FrontCrown::new(split_y, entry.width, entry.height)),
                RockShadeInput {
                    data_tex: entry.rock_data.clone(),
                    ramp: entry.rock_ramp,
                    ramp_len: entry.rock_ramp_len,
                },
            );
        }
        // World-life layer: procedural water rocks, shore stones, cattail/iris/lotus
        // water flora, articulated fish, frogs/turtles/striders/crabs/dragonflies, and
        // authored RPG landmarks (`author.rs`).
        for (l, handle) in life.iter().zip(life_handles.iter()) {
            let base_x = l.x as f32;
            let base_y = l.sy as f32;
            let dx = base_x - cx_f;
            let dy = cy_f - base_y;
            let anchor_y = if l.height > 0 {
                -0.5 + l.base_offset_y as f32 / l.height as f32
            } else {
                -0.5
            };
            match l.layer {
                LifeLayer::Ground => {
                    // Ground world-life (water rocks, shore stones, reed clumps) joins the
                    // shader-driven prop pipeline: sun/moon rim light, silhouette cast +
                    // contact shadow, and wind sway for reed clumps.
                    let kind = match l.kind {
                        LifeKind::Reed => PropKind::Reeds,
                        _ => PropKind::Rock,
                    };
                    spawn_prop_fx(
                        parent,
                        fx_rig,
                        handle.clone(),
                        handle.clone(),
                        1.0,
                        kind,
                        l.width as f32,
                        l.height as f32,
                        l.base_offset_y as f32,
                        base_x,
                        base_y,
                        l.sort_depth,
                        l.wy as f32,
                        cx_f,
                        cy_f,
                        None,
                        RockShadeInput {
                            data_tex: prop_art.rock_data_dummy.clone(),
                            ramp: [Vec4::ZERO; 8],
                            ramp_len: 0.0,
                        },
                    );
                }
                LifeLayer::Underwater => {
                    parent.spawn((
                        Sprite {
                            image: handle.clone(),
                            ..default()
                        },
                        Anchor(Vec2::new(0.0, anchor_y)),
                        Transform::from_xyz(dx, dy, 0.25),
                    ));
                }
                LifeLayer::Floating => {
                    parent.spawn((
                        Sprite {
                            image: handle.clone(),
                            ..default()
                        },
                        Anchor(Vec2::new(0.0, anchor_y)),
                        Transform::from_xyz(dx, dy, 0.45),
                    ));
                }
                LifeLayer::Air => {
                    parent.spawn((
                        Sprite {
                            image: handle.clone(),
                            ..default()
                        },
                        Anchor(Vec2::new(0.0, anchor_y)),
                        Transform::from_xyz(dx, dy, 2.95),
                    ));
                }
            }
        }
    });
    cache.loaded.insert(
        (tx, ty),
        LoadedTile {
            entity,
            texture,
            life_textures,
            colliders,
        },
    );
}

/// Despawn every loaded tile (and its prop children) and free its texture.
fn clear_tiles(
    cache: &mut ChunkCache,
    images: &mut Assets<Image>,
    commands: &mut Commands,
    relief: &mut TerrainRelief,
) {
    relief.clear_tiles();
    for (_, tile) in cache.loaded.drain() {
        commands.entity(tile.entity).despawn();
        images.remove(&tile.texture);
        for h in tile.life_textures {
            images.remove(&h);
        }
    }
}

/// Clear and synchronously load everything in view + prefetch margin (seed/biome jumps).
#[allow(clippy::too_many_arguments)]
fn rebuild_around(
    world: &SmoothWorld,
    cache: &mut ChunkCache,
    images: &mut Assets<Image>,
    prop_art: &PropArt,
    commands: &mut Commands,
    focus: Vec2,
    half_w: f32,
    half_h: f32,
    fx_rig: &mut PropFxRig,
    fire_cache: &mut FireSiteCache,
) {
    clear_tiles(cache, images, commands, &mut fx_rig.relief);
    let (min_x, max_x, min_y, max_y) = tile_range(focus, half_w, half_h, PREFETCH_MARGIN_PX);
    for ty in min_y..=max_y {
        for tx in min_x..=max_x {
            load_tile(world, cache, images, prop_art, commands, tx, ty, fx_rig, fire_cache);
        }
    }
}

// ============================================================================
// Startup
// ============================================================================

fn setup_smooth(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut cache: ResMut<ChunkCache>,
    mut fire_cache: ResMut<FireSiteCache>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    cfg: Res<TerrainFxConfig>,
    mut fx_rig: PropFxRig,
    mut player_occlusion_mats: ResMut<Assets<PlayerOcclusionMaterial>>,
) {
    let (seed, seed_index) = boot_seed();
    let terrain = SmoothTerrain::new(seed);
    let spawn = terrain.find_spawn();
    // Dev-only diagnostic (same gate as `dev_screenshot`): `TERRAIN_SHOT_POS="x,y"` starts
    // the explorer at a world position so a capture can frame a specific prop/landform.
    let spawn = std::env::var("TERRAIN_SHOT_POS")
        .ok()
        .filter(|_| std::env::var_os("TERRAIN_SHOT").is_some())
        .and_then(|v| {
            let (x, y) = v.split_once(',')?;
            Some(Px::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
        })
        .unwrap_or(spawn);
    let world = SmoothWorld {
        terrain,
        seed,
        seed_index,
        next_biome: 0,
    };

    let prop_art = PropArt::build(&mut images);
    let player_art = PlayerArt::build(&mut images);
    let player_occ = create_player_occlusion_mats(&mut player_occlusion_mats);
    // Project the spawn through the heightfield before building any screen-space state:
    // the camera, initial tile ring and everything that mirrors the rig must start on the
    // explorer's *visual* position `(x, y − z)`, not the ground-plane position.
    let spawn_screen = Vec2::new(spawn.x, world.terrain.ground_screen_y(spawn.x, spawn.y));
    let camera_rig = CameraRig::new(spawn_screen);
    // Initial sprite transforms use the same whole-pixel snapping relative to the camera
    // that `sync_visuals` applies every frame, so even a Startup/PostStartup capture sees
    // the explorer on the height-projected feet row instead of the ground-plane row.
    let spawn_sprite_x = camera_rig.snapped.0 + (spawn.x - camera_rig.snapped.0).round();
    let spawn_sprite_y = camera_rig.snapped.1 + (spawn_screen.y - camera_rig.snapped.1).round();

    commands.spawn((
        SmoothCamera,
        Camera2d,
        Msaa::Off,
        Hdr,
        Tonemapping::KhronosPbrNeutral,
        DebandDither::Enabled,
        bloom_for_mode(if cfg.all_fx { cfg.bloom_mode } else { 0 }),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: VIEW_HEIGHT,
            },
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_xyz(camera_rig.snapped.0, -camera_rig.snapped.1, 0.0),
    ));

    commands.spawn((
        PlayerShadowSprite,
        SpriteMaterial(player_occ.shadow.clone()),
        Sprite::from_image(player_art.shadow(0).clone()),
        Transform::from_xyz(
            spawn_sprite_x,
            -spawn_sprite_y - 1.0,
            SPRITE_Z_BASE - SHADOW_Z_OFFSET,
        ),
        Visibility::Hidden,
    ));
    commands.spawn((
        PlayerSubmergedSprite,
        SpriteMaterial(player_occ.body.clone()),
        Sprite {
            image: player_art.frame(PlayerAnim::Idle, Dir8::Down, 0).clone(),
            ..default()
        },
        Anchor::TOP_CENTER,
        Transform::from_xyz(
            spawn_sprite_x,
            -spawn_sprite_y - 1.0,
            SPRITE_Z_BASE + PLAYER_Z_BIAS - 0.0002,
        ),
        Visibility::Hidden,
    ));
    commands.spawn((
        PlayerSprite,
        SpriteMaterial(player_occ.body.clone()),
        Sprite {
            image: player_art.frame(PlayerAnim::Idle, Dir8::Down, 0).clone(),
            ..default()
        },
        Anchor::BOTTOM_CENTER,
        Transform::from_xyz(
            spawn_sprite_x,
            -spawn_sprite_y,
            SPRITE_Z_BASE + PLAYER_Z_BIAS,
        ),
    ));
    commands.insert_resource(player_occ);

    let hud = SmoothHud::default();
    spawn_hud(&mut commands, hud.visible);
    spawn_seed_prompt(&mut commands);

    let explorer = Explorer::new(spawn);
    // Rebuild the tiles around the actual window extents (not a hard-coded 480×270) and
    // the explorer's projected spawn position.
    let (half_w, half_h) = view_half_extents(&window_q, ZOOM_DEFAULT);
    rebuild_around(
        &world,
        &mut cache,
        &mut images,
        &prop_art,
        &mut commands,
        camera_rig.focus(),
        half_w,
        half_h,
        &mut fx_rig,
        &mut fire_cache,
    );

    info!(
        "smooth terrain: seed {} spawn at ({:.0}, {:.0}) screen y {:.0}, biome {}, screen tile ({}, {})",
        seed,
        spawn.x,
        spawn.y,
        spawn.y - world.terrain.height_at(spawn.x, spawn.y),
        world.terrain.biome_at(spawn.x, spawn.y).name(),
        (spawn.x / TILE_PX as f32).floor() as i32,
        ((spawn.y - world.terrain.height_at(spawn.x, spawn.y)) / TILE_PX as f32).floor() as i32
    );

    commands.insert_resource(world);
    commands.insert_resource(explorer);
    commands.insert_resource(camera_rig);
    commands.insert_resource(prop_art);
    commands.insert_resource(player_art);
}

fn spawn_hud(commands: &mut Commands, visible: bool) {
    commands.spawn((
        HudRoot,
        if visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(8),
            bottom: px(8),
            max_width: px(640),
            padding: UiRect::axes(px(9), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(CornerRadius::circular(px(4))),
            ..default()
        },
        BackgroundColor(Color::srgba(0.03, 0.045, 0.06, 0.74)),
        BorderColor::all(Color::srgba(0.74, 0.86, 0.60, 0.38)),
        children![(
            HudLabel,
            Text::new("Smooth terrain..."),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(Color::srgba(0.94, 0.97, 0.90, 0.96)),
        )],
    ));
}

/// Top-centre "go to seed" overlay; hidden until `C` opens it.
fn spawn_seed_prompt(commands: &mut Commands) {
    commands.spawn((
        SeedPromptRoot,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            top: px(18),
            left: px(0),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                max_width: px(600),
                padding: UiRect::axes(px(12), px(7)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(4))),
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.045, 0.06, 0.92)),
            BorderColor::all(Color::srgba(0.90, 0.96, 0.78, 0.55)),
            children![(
                SeedPromptLabel,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::srgba(0.96, 0.98, 0.92, 0.98)),
            )],
        )],
    ));
}

// ============================================================================
// Update systems
// ============================================================================

/// Decimal-digit key mapping for the seed prompt (top row + numpad).
const SEED_DIGIT_KEYS: [(KeyCode, char); 20] = [
    (KeyCode::Digit0, '0'),
    (KeyCode::Digit1, '1'),
    (KeyCode::Digit2, '2'),
    (KeyCode::Digit3, '3'),
    (KeyCode::Digit4, '4'),
    (KeyCode::Digit5, '5'),
    (KeyCode::Digit6, '6'),
    (KeyCode::Digit7, '7'),
    (KeyCode::Digit8, '8'),
    (KeyCode::Digit9, '9'),
    (KeyCode::Numpad0, '0'),
    (KeyCode::Numpad1, '1'),
    (KeyCode::Numpad2, '2'),
    (KeyCode::Numpad3, '3'),
    (KeyCode::Numpad4, '4'),
    (KeyCode::Numpad5, '5'),
    (KeyCode::Numpad6, '6'),
    (KeyCode::Numpad7, '7'),
    (KeyCode::Numpad8, '8'),
    (KeyCode::Numpad9, '9'),
];

/// A fresh random `u64` seed for `R`. Uses wall-clock nanoseconds mixed with the
/// previous seed and a process-local counter, so every press (even two in the same
/// frame) differs and never repeats the world you are already in.
fn random_world_seed(previous: u64) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static PRESS: AtomicU64 = AtomicU64::new(0);
    let press = PRESS.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut rng = SplitMix64::new(
        nanos ^ previous.rotate_left(29) ^ press.wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    loop {
        let seed = rng.next_u64();
        if seed != previous {
            return seed;
        }
    }
}

/// `N` next curated seed, `C` type any seed, `R` random seed, `B` next biome, `H` HUD.
/// While the seed prompt is open it owns the keyboard (digits, Backspace, Enter, Esc).
#[allow(clippy::too_many_arguments)]
fn smooth_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut world: ResMut<SmoothWorld>,
    mut cache: ResMut<ChunkCache>,
    mut explorer: ResMut<Explorer>,
    mut fx: ResMut<PlayerFxQueue>,
    mut rig: ResMut<CameraRig>,
    mut hud: ResMut<SmoothHud>,
    mut images: ResMut<Assets<Image>>,
    prop_art: Res<PropArt>,
    mut commands: Commands,
    mut hud_q: Query<&mut Visibility, With<HudRoot>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut fx_rig: PropFxRig,
    mut fire_cache: ResMut<FireSiteCache>,
    mut prompt: ResMut<SeedPrompt>,
) {
    // `(seed, curated-list index if known)`: loaded together after input handling.
    let mut new_seed: Option<(u64, Option<usize>)> = None;

    if prompt.open {
        if keys.just_pressed(KeyCode::Escape) {
            prompt.open = false;
            return;
        }
        if keys.just_pressed(KeyCode::Backspace) {
            prompt.input.pop();
            prompt.message = SEED_PROMPT_HINT.into();
            return;
        }
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
            match prompt.input.parse::<u64>() {
                Ok(seed) => {
                    prompt.open = false;
                    let curated = SEEDS.iter().position(|&s| s == seed);
                    new_seed = Some((seed, curated));
                }
                Err(_) => {
                    prompt.message = if prompt.input.is_empty() {
                        "Type a seed first · Esc cancels".into()
                    } else {
                        "That number is too large for a 64-bit seed".into()
                    };
                    return;
                }
            }
        } else {
            for (code, digit) in SEED_DIGIT_KEYS {
                if keys.just_pressed(code) {
                    if prompt.input.len() < 20 {
                        prompt.input.push(digit);
                        prompt.message = SEED_PROMPT_HINT.into();
                    } else {
                        prompt.message =
                            "Seeds have at most 20 digits · Enter travels · Esc cancels".into();
                    }
                    return;
                }
            }
            if new_seed.is_none() {
                // Swallow every other key while typing (no N/B/H/R/G side effects).
                return;
            }
        }
    } else {
        if keys.just_pressed(KeyCode::KeyC) {
            prompt.open = true;
            prompt.input.clear();
            prompt.message = SEED_PROMPT_HINT.into();
            return;
        }
        if keys.just_pressed(KeyCode::KeyR) {
            new_seed = Some((random_world_seed(world.seed), None));
        } else if keys.just_pressed(KeyCode::KeyN) {
            let next = (world.seed_index + 1) % SEEDS.len();
            new_seed = Some((SEEDS[next], Some(next)));
        }
        if keys.just_pressed(KeyCode::KeyH) {
            hud.visible = !hud.visible;
            let vis = if hud.visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
            if let Ok(mut v) = hud_q.single_mut() {
                *v = vis;
            }
        }
    }

    let (half_w, half_h) = view_half_extents(&window_q, rig.smoothed_zoom);

    // V: switch the grassy ground between the G1 curated floor and the classic
    // mottled procedural floor. Rebuild the visible tiles so the change is immediate;
    // the default is G1 (terrain_smooth::g1_ground_enabled()).
    if !prompt.open && keys.just_pressed(KeyCode::KeyV) {
        let g1 = terrain_smooth::toggle_g1_ground();
        rebuild_around(
            &world,
            &mut cache,
            &mut images,
            &prop_art,
            &mut commands,
            rig.focus(),
            half_w,
            half_h,
            &mut fx_rig,
            &mut fire_cache,
        );
        info!(
            "smooth terrain: grass ground = {}",
            if g1 { "G1 curated" } else { "classic mottled" }
        );
        return;
    }

    if let Some((seed, curated_index)) = new_seed {
        // Unknown seeds start the curated N cycle at its first entry again.
        world.seed_index = curated_index
            .or_else(|| SEEDS.iter().position(|&s| s == seed))
            .unwrap_or(SEEDS.len() - 1);
        let terrain = SmoothTerrain::new(seed);
        let spawn = terrain.find_spawn();
        world.seed = seed;
        world.terrain = terrain;
        world.next_biome = 0;
        explorer.reset(spawn);
        fx.push(PlayerFxEvent::Clear);
        rig.snap_to(Vec2::new(
            spawn.x,
            world.terrain.ground_screen_y(spawn.x, spawn.y),
        ));
        rebuild_around(
            &world,
            &mut cache,
            &mut images,
            &prop_art,
            &mut commands,
            rig.focus(),
            half_w,
            half_h,
            &mut fx_rig,
            &mut fire_cache,
        );
        info!(
            "smooth terrain: new seed {seed}, spawn ({:.0}, {:.0}) — infinite world",
            spawn.x, spawn.y
        );
        return;
    }

    if !prompt.open && keys.just_pressed(KeyCode::KeyB) {
        let from_tile = explorer_tile(&world, explorer.pos);
        // Try up to all nine biomes so the key always teleports somewhere new.
        for _ in 0..Biome::COUNT {
            let biome = Biome::ALL[world.next_biome % Biome::COUNT];
            world.next_biome = (world.next_biome + 1) % Biome::COUNT;
            // 40k scanned tiles: all nine biomes are found on every explored seed since
            // the 10 km continent world (900 was too low after the hydro/climate rescale).
            if let Some(sample) = world.terrain.find_biome_sample(biome, from_tile, 40_000) {
                explorer.reset(sample.pos);
                fx.push(PlayerFxEvent::Clear);
                rig.snap_to(Vec2::new(
                    sample.pos.x,
                    world.terrain.ground_screen_y(sample.pos.x, sample.pos.y),
                ));
                rebuild_around(
                    &world,
                    &mut cache,
                    &mut images,
                    &prop_art,
                    &mut commands,
                    rig.focus(),
                    half_w,
                    half_h,
                    &mut fx_rig,
                    &mut fire_cache,
                );
                info!(
                    "smooth terrain: teleported to {} at tile ({}, {}) — biome share {:.2}, {} reachable samples, tiers {}, {} ramp samples, {} cliff lips, {} tiles scanned",
                    biome.name(),
                    sample.tile_x,
                    sample.tile_y,
                    sample.biome_share,
                    sample.reachable,
                    sample.tier_mask.count_ones(),
                    sample.ramp_samples,
                    sample.cliff_lips,
                    sample.tiles_scanned
                );
                return;
            }
        }
        info!("smooth terrain: no biome sample found within the tile budget");
    }
}

/// Mouse-wheel zoom (`wheel up` closer, `wheel down` wider) and middle-click reset.
fn mouse_zoom(
    mut wheel: MessageReader<MouseWheel>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut rig: ResMut<CameraRig>,
) {
    let mut notches = 0.0;
    for ev in wheel.read() {
        notches += match ev.unit {
            MouseScrollUnit::Line => ev.y,
            MouseScrollUnit::Pixel => ev.y / 60.0,
        };
    }
    if notches != 0.0 {
        rig.zoom_by(notches);
    }
    if buttons.just_pressed(MouseButton::Middle) {
        rig.reset_zoom();
    }
}

/// True when any terrain sample within [`HOP_CLIFF_PROBE_PX`] of `pos` differs from the
/// current ground height by more than [`HOP_CLIFF_CLEARANCE_PX`] (steep cliff face or high
/// wall, below or above). Walkable ramps/hills stay well under the clearance.
fn high_wall_or_cliff_nearby<H: HeightField + ?Sized>(field: &H, pos: Px) -> bool {
    let z0 = field.height_at(pos.x, pos.y);
    for i in 0..8 {
        let ang = i as f32 * std::f32::consts::TAU / 8.0;
        let (dx, dy) = (ang.cos(), ang.sin());
        for r in [HOP_CLIFF_PROBE_PX * 0.55, HOP_CLIFF_PROBE_PX] {
            let q = Px::new(pos.x + dx * r, pos.y + dy * r);
            if (field.height_at(q.x, q.y) - z0).abs() > HOP_CLIFF_CLEARANCE_PX {
                return true;
            }
        }
    }
    false
}

/// Begin a scripted cliff fall from the drop start to its engine-resolved landing, and
/// clear every residual traversal state (hop, velocity, slope factor, Run gait).
fn enter_fall(explorer: &mut Explorer, terrain: &SmoothTerrain, drop: DropStart) {
    let drop_px = (terrain.height_at(drop.from.x, drop.from.y)
        - terrain.height_at(drop.landing.x, drop.landing.y))
    .max(0.0);
    let tiers = drop_px / terrain_smooth::TIER_PX;
    let duration = (0.20 + tiers * 0.055).clamp(0.22, 0.52);
    let arc_h = (4.0 + drop_px * 0.14).min(20.0);
    explorer.pos = drop.landing;
    explorer.fall = Some(FallState {
        from: drop.from,
        landing: drop.landing,
        t: 0.0,
        duration,
        arc_h,
    });
    explorer.locomotion.stop();
    explorer.jump_z = 0.0;
    explorer.jump_vel = 0.0;
    explorer.moving = false;
}

/// Consider a non-falling walk outcome for the steering / alternate-axis-order search.
/// Solid props block the feet (moving out of a footprint is allowed); outcomes with a
/// drop are rejected here because only the actual direct x-then-y step may start a fall.
/// Score = progress along `ref_dir` minus the candidate's angle penalty.
fn consider_smooth_walk(
    cache: &ChunkCache,
    from: Px,
    from_v: Vec2,
    outcome: MoveOutcome,
    ref_dir: Vec2,
    len: f32,
    penalty: f32,
    best: &mut Option<(f32, MoveOutcome)>,
) {
    if outcome.drop.is_some() {
        return;
    }
    if solid_blocked(cache, from_v, Vec2::new(outcome.pos.x, outcome.pos.y)) {
        return;
    }
    let moved = Vec2::new(outcome.pos.x - from.x, outcome.pos.y - from.y);
    let score = moved.dot(ref_dir) / len - penalty;
    let replace = match *best {
        None => true,
        Some((best_score, _)) => score > best_score + 1.0e-4,
    };
    if replace {
        *best = Some((score, outcome));
    }
}

/// One frame of terrain-hugging movement with rough-contour steering.
///
/// 1. The direct momentum step is tried x-then-y first. An unobstructed drop from it is
///    authoritative when `allow_fall` is true (grounded walking off a cliff keeps the
///    exact old fall). With `allow_fall = false` (a Space hop in the air) drops are
///    skipped and the fan searches for a slide along the ledge instead of dead-stopping.
///    A landing spot inside a solid prop is refused (legacy prop guard: walkers never
///    land inside trunks/boulders), so such an edge is treated like a blocked `allow_fall`
///    step and the fan may find a walk instead.
/// 2. If the direct step walked almost the full requested distance, it is returned at
///    once: momentum and clean diagonals stay cheap (one walker call, no fan allocation).
/// 3. Otherwise the alternate y-then-x axis order and the [`steer_candidates`] fan built
///    around `steer_dir` (the player's intended direction when input is held, else the
///    momentum direction) are tried at the same step length. Only non-drop, prop-clear
///    outcomes are scored; the best `progress - angle_penalty` wins, so rough contour
///    edges and solid props are glided around without weakening cliff walls or steering
///    along an old slide direction after the player turns away.
fn advance_explorer_smooth<H: HeightField + ?Sized>(
    terrain: &H,
    cache: &ChunkCache,
    from: Px,
    delta: Vec2,
    steer_dir: Vec2,
    allow_fall: bool,
) -> MoveOutcome {
    let len = delta.length();
    if !len.is_finite() || len <= 1.0e-6 {
        return MoveOutcome {
            pos: from,
            drop: None,
        };
    }
    let from_v = Vec2::new(from.x, from.y);
    let ref_dir = if steer_dir.is_finite() && steer_dir.length_squared() > 1.0e-8 {
        steer_dir.normalize()
    } else {
        delta / len
    };
    let mut best: Option<(f32, MoveOutcome)> = None;

    // 1. Direct momentum step, x-then-y: a clear drop is authoritative.
    let direct = advance_explorer(terrain, from, (delta.x, delta.y));
    if let Some(drop) = direct.drop {
        if allow_fall && !solid_blocked(cache, from_v, Vec2::new(drop.landing.x, drop.landing.y)) {
            return direct;
        }
    } else if !solid_blocked(cache, from_v, Vec2::new(direct.pos.x, direct.pos.y)) {
        let moved = Vec2::new(direct.pos.x - from.x, direct.pos.y - from.y);
        if moved.length() >= len * STEER_DIRECT_ACCEPT {
            return direct;
        }
        let score = moved.dot(ref_dir) / len;
        best = Some((score, direct));
    }

    // 2. Alternate y-then-x order for the actual step: a ridge that blocks the x probe
    // first must not snag a walkable diagonal. Drops from this order are never allowed.
    if delta.x.abs() > 1.0e-6 && delta.y.abs() > 1.0e-6 {
        let first = advance_explorer(terrain, from, (0.0, delta.y));
        if first.drop.is_none() {
            let second = advance_explorer(terrain, first.pos, (delta.x, 0.0));
            consider_smooth_walk(cache, from, from_v, second, ref_dir, len, 0.0, &mut best);
        }
    }

    // 3. Steering fan around the intended direction (or momentum direction if no input)
    // at the same step length. Every candidate is tried in both axis orders; drops are
    // never selected here (only step 1 can start a fall).
    for candidate in steer_candidates(ref_dir * len) {
        if candidate.step.length_squared() <= 1.0e-12 {
            continue;
        }
        let first = advance_explorer(terrain, from, (candidate.step.x, candidate.step.y));
        consider_smooth_walk(
            cache,
            from,
            from_v,
            first,
            ref_dir,
            len,
            candidate.penalty,
            &mut best,
        );
        if candidate.step.x.abs() > 1.0e-6 && candidate.step.y.abs() > 1.0e-6 {
            let y_first = advance_explorer(terrain, from, (0.0, candidate.step.y));
            if y_first.drop.is_none() {
                let second = advance_explorer(terrain, y_first.pos, (candidate.step.x, 0.0));
                consider_smooth_walk(
                    cache,
                    from,
                    from_v,
                    second,
                    ref_dir,
                    len,
                    candidate.penalty,
                    &mut best,
                );
            }
        }
    }

    match best {
        Some((_, outcome)) => outcome,
        None => MoveOutcome {
            pos: from,
            drop: None,
        },
    }
}

fn move_explorer(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    world: Res<SmoothWorld>,
    cache: Res<ChunkCache>,
    mut explorer: ResMut<Explorer>,
    mut fx: ResMut<PlayerFxQueue>,
    mut water_q: ResMut<WaterInteractionQueue>,
    prompt: Res<SeedPrompt>,
) {
    let dt = time.delta_secs().min(0.033);
    if dt <= 0.0 {
        return;
    }

    let mut landed: Option<LandEvent> = None;
    let mut cliff_landed = false;

    // Active cliff fall: no steering until the landing animation completes. The
    // animator still runs every frame so the fall clip flutters and the landing
    // squash starts on the exact touchdown frame.
    if explorer.fall.is_some() {
        explorer.locomotion.stop();
        let finished = {
            let fall = explorer.fall.as_mut().expect("checked is_some");
            fall.t += dt;
            if fall.t >= fall.duration {
                Some((fall.from, fall.landing))
            } else {
                None
            }
        };
        if let Some((from, landing)) = finished {
            let drop_px = (world.terrain.height_at(from.x, from.y)
                - world.terrain.height_at(landing.x, landing.y))
            .max(0.0);
            explorer.pos = landing;
            explorer.fall = None;
            explorer.moving = false;
            let impact = (0.62 + drop_px / 30.0).clamp(0.62, 1.0);
            landed = Some(LandEvent {
                impact,
                heavy: true,
            });
            cliff_landed = true;
        } else {
            explorer.moving = false;
            let input = AnimInput {
                facing: explorer.facing,
                moving: false,
                sprinting: false,
                dir: [0.0, 0.0],
                moved: 0.0,
                intended: 0.0,
                jump_started: false,
                jump_vel: 0.0,
                cliff_falling: true,
                landed: None,
                swimming: false,
            };
            explorer.anim.update(dt, &input);
            return;
        }
    }

    let pos_before = explorer.pos;

    // Water under the feet before this frame's move: the same normalized depth field the
    // world water tiles/shaders render (`water_at`). A Space hop keeps its launch posture
    // and speed until touchdown; grounded movement uses the depth for speed, hop power
    // and current drift.
    let start_water = water_at(&world.terrain, explorer.pos.x, explorer.pos.y);
    let start_depth = start_water.map(|w| w.depth).unwrap_or(0.0);
    let start_posture = WaterPosture::from_depth(start_depth);
    let airborne_at_start = explorer.jump_z > 0.0 || explorer.jump_vel > 0.0 || cliff_landed;
    let grounded_posture = if airborne_at_start {
        WaterPosture::Dry
    } else {
        start_posture
    };
    let grounded_depth = if airborne_at_start { 0.0 } else { start_depth };

    // While the seed overlay is open it owns the keyboard: no steering, hopping or
    // river drift, so typing a seed can never move the explorer.
    let typing = prompt.open;
    let mut dir = Vec2::ZERO;
    let just_pressed_space = !typing && keys.just_pressed(KeyCode::Space);
    let sprint_held =
        !typing && (keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight));
    let mut jump_started = false;

    // On the cliff-touchdown frame the landing squash owns input; otherwise steering
    // is allowed on the ground and in the air during a hop.
    if !cliff_landed && !typing {
        if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
            dir.x -= 1.0;
        }
        if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
            dir.x += 1.0;
        }
        if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
            dir.y -= 1.0;
        }
        if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
            dir.y += 1.0;
        }
    }

    // Manual Space hop: purely visual (≈12 px apex on dry land), allowed on open ground
    // and during the landing recovery (it cancels the remaining squash — snappy input).
    // Depth modifies it: refused when a high wall/cliff face is within probe range, and
    // once the water reaches the waist or deeper (nothing solid to push off from); in
    // ankle/knee water the launch is damped by depth (`swim::hop_velocity`).
    let hop_blocked_by_wall = high_wall_or_cliff_nearby(&world.terrain, explorer.pos);
    if !cliff_landed
        && just_pressed_space
        && explorer.jump_z <= 0.0
        && explorer.jump_vel <= 0.0
        && !hop_blocked_by_wall
        && grounded_posture.can_hop()
    {
        explorer.jump_vel = swim::hop_velocity(JUMP_VEL, grounded_depth);
        jump_started = true;
    }
    if explorer.jump_z > 0.0 || explorer.jump_vel > 0.0 {
        explorer.jump_z += explorer.jump_vel * dt;
        explorer.jump_vel -= GRAVITY * dt;
        if explorer.jump_z <= 0.0 {
            let impact_v = explorer.jump_vel.abs();
            explorer.jump_z = 0.0;
            explorer.jump_vel = 0.0;
            if !jump_started {
                // The FX tiers read a normal full hop (~0.55) as "full" (6-8 puffs, no
                // ring); only the `heavy` flag from a cliff drop earns the ring burst.
                let impact = (0.38 + 0.18 * (impact_v / JUMP_VEL)).clamp(0.38, 0.60);
                landed = Some(LandEvent {
                    impact,
                    heavy: false,
                });
            }
        }
    }

    let dir_n = dir.normalize_or_zero();
    if let Some(facing) = Dir8::from_vec(dir_n.x, dir_n.y) {
        explorer.facing = facing;
    }
    let sprint_intent = sprint_held && dir_n != Vec2::ZERO;
    let grounded = !airborne_at_start;

    // Depth-scaled ground speed: dry 1.0 → ankle 0.86 → knee 0.72 → waist 0.66..0.55 →
    // swim 0.68 (Shift = fast swim). Airborne hops keep full land speed.
    let mut speed = if sprint_intent { SPRINT_SPEED } else { WALK_SPEED };
    if grounded_posture.is_in_water() {
        speed *= grounded_posture.speed_multiplier(grounded_depth);
    }

    // River / estuary current: only while grounded in flowing water. Dry land and still
    // lakes/ponds never drift; swimmers are carried hardest.
    let mut drift = Vec2::ZERO;
    if let Some(w) = start_water
        && !airborne_at_start
        && !typing
    {
        let p = swim::current_push(
            grounded_posture,
            grounded_depth,
            [w.fx, w.fy],
            w.speed,
            dt,
        );
        drift = Vec2::new(p[0], p[1]);
    }

    // While the seed prompt is open, typing owns the keyboard: stop all momentum at once
    // (no walking glide while entering a seed).
    if typing {
        explorer.locomotion.stop();
    }

    let mut intended = 0.0f32;
    let mut moved = 0.0f32;
    let mut ground_delta = Vec2::ZERO;
    if !cliff_landed {
        let z_before = world.terrain.height_at(pos_before.x, pos_before.y);
        // Smoothed input-driven velocity. With no input this brakes residual momentum,
        // so releasing the keys lets the explorer settle instead of stopping mid-stride.
        let gradient = if grounded && dir_n != Vec2::ZERO {
            let (gx, gy) = world.terrain.gradient_at(explorer.pos.x, explorer.pos.y);
            Vec2::new(gx, gy)
        } else {
            Vec2::ZERO
        };
        let walk_step = explorer
            .locomotion
            .integrate(dt, dir_n, speed, gradient, grounded);
        intended = if dir_n != Vec2::ZERO { speed * dt } else { 0.0 };
        let mut started_fall = false;
        // A Space hop must never carry the explorer off a ledge: while jumping, drops are
        // disallowed and the steering fan searches for a slide along the ledge instead.
        // Grounded walking off cliffs (including the landing frame) resolves normally.
        let can_fall = explorer.jump_z <= 0.0 && explorer.jump_vel <= 0.0 && !jump_started;

        // Phase 1: input-driven movement (acceleration, input-centred steering, collision
        // reflection). The smooth walker only returns a drop when `can_fall` is true and
        // the landing spot is free of props.
        if walk_step.length_squared() > 1.0e-12 {
            let outcome = advance_explorer_smooth(
                &world.terrain,
                &cache,
                explorer.pos,
                walk_step,
                dir_n,
                can_fall,
            );
            if let Some(drop) = outcome.drop {
                enter_fall(&mut explorer, &world.terrain, drop);
                jump_started = false;
                // A hop that mathematically landed on this same frame must not leave a
                // stale light-landing event: the cliff flight owns the body until touchdown.
                landed = None;
                started_fall = true;
            } else {
                let walk_actual = Vec2::new(
                    outcome.pos.x - explorer.pos.x,
                    outcome.pos.y - explorer.pos.y,
                );
                explorer.pos = outcome.pos;
                explorer.locomotion.confirm_walk(dt, walk_actual);
            }
        } else {
            explorer.locomotion.confirm_walk(dt, Vec2::ZERO);
        }

        // Phase 2: river current, applied separately so drift never accumulates in the
        // smoothed walking velocity. The current takes its normal path (no auto-steering)
        // and is refused by solid props or an airborne ledge just like before.
        if !started_fall && drift != Vec2::ZERO {
            let outcome = advance_explorer(&world.terrain, explorer.pos, (drift.x, drift.y));
            let dest = match outcome.drop {
                Some(drop) => drop.landing,
                None => outcome.pos,
            };
            let from_v = Vec2::new(explorer.pos.x, explorer.pos.y);
            if !solid_blocked(&cache, from_v, Vec2::new(dest.x, dest.y)) {
                if outcome.drop.is_some() {
                    if can_fall {
                        enter_fall(&mut explorer, &world.terrain, outcome.drop.expect("checked"));
                        jump_started = false;
                        landed = None;
                        started_fall = true;
                    }
                } else {
                    explorer.pos = outcome.pos;
                }
            }
        }

        if !started_fall && explorer.fall.is_none() {
            ground_delta = Vec2::new(
                explorer.pos.x - pos_before.x,
                explorer.pos.y - pos_before.y,
            );
            let z_after = world.terrain.height_at(explorer.pos.x, explorer.pos.y);
            explorer.moving = ground_delta.length() > 0.001;
            // Procedural stride: climbs burn more stride per ground pixel (shorter,
            // quicker steps on steep ramps), descents use a lighter vertical weight.
            moved = stride_distance(ground_delta, z_after - z_before);
        } else {
            explorer.moving = false;
            moved = 0.0;
        }
    } else {
        explorer.moving = false;
    }

    // Water under the NEW position. Reuse the start sample when the explorer did not move.
    let (end_depth, end_posture) = if explorer.pos.x == pos_before.x && explorer.pos.y == pos_before.y {
        (start_depth, start_posture)
    } else {
        let end_depth = water_at(&world.terrain, explorer.pos.x, explorer.pos.y)
            .map(|w| w.depth)
            .unwrap_or(0.0);
        (end_depth, WaterPosture::from_depth(end_depth))
    };
    let cliff_falling = explorer.fall.is_some();
    let airborne = cliff_falling || explorer.jump_z > 0.0 || explorer.jump_vel > 0.0 || jump_started;
    // The swim state only owns the body while grounded in deep water. A hop over deep
    // water keeps the jump clips until touchdown; a cliff drop into water splashes down
    // and swims on the exact landing frame.
    let swimming = end_posture.is_swimming() && !airborne;
    let wading = end_posture.is_wading() && !airborne;
    explorer.water_depth = if end_posture.is_in_water() {
        end_depth
    } else {
        0.0
    };
    explorer.posture = end_posture;
    explorer.swimming = swimming;
    explorer.wading = wading;

    // Landing in deep water goes straight into the swim state: the water splash owns the
    // touchdown, so no dry squash/dust landing plays. Shallow water still gets its Land
    // squash, but only water FX (dry dust events are suppressed below).
    if swimming && landed.is_some() {
        landed = None;
    }

    // Walk ↔ Run follows the actual input-driven speed with hysteresis (not the raw Shift
    // key): sprinting from rest starts in Walk, steep climbs / deep wading drop back to
    // Walk, and releasing Shift eases from Run to Walk as momentum falls.
    let walk_speed = explorer.locomotion.speed();
    let running_gait = explorer.locomotion.update_gait(walk_speed, sprint_intent);

    // FX direction follows the actual displacement when gliding or steering along a
    // contour; skids and bumps keep the intended input direction.
    let move_dir = if ground_delta.length_squared() > 1.0e-8 {
        ground_delta.normalize()
    } else {
        dir_n
    };

    // The landing frame belongs to the squash pose; movement resumes next frame.
    let anim_moving = explorer.moving && landed.is_none() && !cliff_falling;
    let input = AnimInput {
        facing: explorer.facing,
        moving: anim_moving,
        sprinting: running_gait && anim_moving && !swimming,
        dir: [dir_n.x, dir_n.y],
        moved,
        intended,
        jump_started,
        jump_vel: explorer.jump_vel,
        cliff_falling,
        landed,
        swimming,
    };
    let events = explorer.anim.update(dt, &input);

    let gz = world.terrain.height_at(explorer.pos.x, explorer.pos.y);
    let ground_y = explorer.pos.y - gz;
    let theme = world.terrain.biome_at(explorer.pos.x, explorer.pos.y);
    // Any water at the feet (or the posture we just left) replaces dry-land dust FX with
    // the water shader's ring/wake and the PDE splashes from `water_world`.
    let dry_fx = !end_posture.is_in_water() && !start_posture.is_in_water();

    if dry_fx {
        if events.takeoff {
            fx.push(PlayerFxEvent::Takeoff {
                x: explorer.pos.x,
                y: ground_y,
                dir: [move_dir.x, move_dir.y],
                theme,
            });
        }
        if events.apex {
            fx.push(PlayerFxEvent::Apex {
                x: explorer.pos.x,
                y: ground_y - explorer.jump_z,
                theme,
            });
        }
        if events.skid {
            fx.push(PlayerFxEvent::Skid {
                x: explorer.pos.x,
                y: ground_y,
                dir: [dir_n.x, dir_n.y],
                theme,
            });
        }
        if events.bump {
            fx.push(PlayerFxEvent::Bump {
                x: explorer.pos.x,
                y: ground_y,
                dir: [dir_n.x, dir_n.y],
                theme,
            });
        }
        if let Some(step) = events.footstep {
            fx.push(PlayerFxEvent::Footstep {
                x: explorer.pos.x,
                y: ground_y,
                dir: [move_dir.x, move_dir.y],
                theme,
                run: step.run,
                side: match step.side {
                    StepSide::Left => FootSide::Left,
                    StepSide::Right => FootSide::Right,
                },
            });
        }
        if let Some(land) = events.landed {
            fx.push(PlayerFxEvent::Land {
                x: explorer.pos.x,
                y: ground_y,
                theme,
                impact: land.impact,
                heavy: land.heavy,
            });
        }
    } else {
        // In water: wading footsteps seed real PDE ripples (plus pixel splash FX) and each
        // swimming stroke adds a small ripple at the catching hand. The continuous wake
        // furrow + world-space foam trail are driven by `update_world_water`.
        // Splashing in (stepping across the waterline or landing in water) throws one
        // stronger splash burst from the feet.
        let crossed_into_water = !start_posture.is_in_water() && end_posture.is_in_water();
        if crossed_into_water || events.landed.is_some() {
            fx.push(PlayerFxEvent::WaterStep {
                x: explorer.pos.x,
                y: ground_y,
                dir: [move_dir.x, move_dir.y],
                depth: explorer.water_depth,
                run: true,
                side: FootSide::Left,
                theme,
            });
        }
        if let Some(step) = events.footstep {
            let side = match step.side {
                StepSide::Left => 0,
                StepSide::Right => 1,
            };
            water_q.push_step(WaterStepEvent {
                x: explorer.pos.x,
                y: ground_y,
                dir: [move_dir.x, move_dir.y],
                depth: explorer.water_depth,
                run: step.run,
                side,
            });
            fx.push(PlayerFxEvent::WaterStep {
                x: explorer.pos.x,
                y: ground_y,
                dir: [move_dir.x, move_dir.y],
                depth: explorer.water_depth,
                run: step.run,
                side: match step.side {
                    StepSide::Left => FootSide::Left,
                    StepSide::Right => FootSide::Right,
                },
                theme,
            });
        }
        if let Some(stroke_side) = events.swim_stroke {
            let side = match stroke_side {
                StepSide::Left => 0,
                StepSide::Right => 1,
            };
            water_q.push_stroke(WaterStrokeEvent {
                x: explorer.pos.x,
                y: ground_y,
                dir: [move_dir.x, move_dir.y],
                side,
                sprint: sprint_intent,
            });
            fx.push(PlayerFxEvent::WaterStroke {
                x: explorer.pos.x,
                y: ground_y,
                dir: [move_dir.x, move_dir.y],
                side: match stroke_side {
                    StepSide::Left => FootSide::Left,
                    StepSide::Right => FootSide::Right,
                },
                sprint: sprint_intent,
                theme,
            });
        }
    }
}

fn follow_camera(
    time: Res<Time>,
    explorer: Res<Explorer>,
    world: Res<SmoothWorld>,
    mut rig: ResMut<CameraRig>,
    mut cam_q: Query<(&mut Transform, &mut Projection), With<SmoothCamera>>,
) {
    // Follow the *rendered* pose's ground contact: `ground_pose()` interpolates the
    // from → landing path during a cliff-drop animation (while `Explorer.pos` already
    // holds the landing point), and `y − z` applies the 3/4 height projection. Cosmetic
    // lift (Space hop, fall arc) is deliberately ignored so hops never bob the camera and
    // a fall frames the ground path it is about to hit.
    let (gx, gy, _lift) = explorer.ground_pose();
    let gz = world.terrain.height_at(gx, gy);
    let screen_target = Vec2::new(gx, gy - gz);
    rig.step_follow(time.delta_secs().min(0.1), screen_target);
    if let Ok((mut t, mut projection)) = cam_q.single_mut() {
        t.translation.x = rig.snapped.0;
        t.translation.y = -rig.snapped.1;
        if let Projection::Orthographic(ortho) = &mut *projection {
            ortho.scale = rig.projection_scale();
        }
    }
}

fn stream_tiles(
    mut commands: Commands,
    world: Res<SmoothWorld>,
    mut cache: ResMut<ChunkCache>,
    mut images: ResMut<Assets<Image>>,
    prop_art: Res<PropArt>,
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut fx_rig: PropFxRig,
    mut fire_cache: ResMut<FireSiteCache>,
) {
    let (half_w, half_h) = view_half_extents(&window_q, rig.smoothed_zoom);
    let focus = Vec2::new(rig.snapped.0, rig.snapped.1);

    // Hysteresis: keep tiles until they are two tiles outside the view.
    let (keep_min_x, keep_max_x, keep_min_y, keep_max_y) =
        tile_range(focus, half_w, half_h, KEEP_MARGIN_PX);
    let stale: Vec<(i32, i32)> = cache
        .loaded
        .keys()
        .copied()
        .filter(|&(tx, ty)| {
            tx < keep_min_x || tx > keep_max_x || ty < keep_min_y || ty > keep_max_y
        })
        .collect();
    for key in stale {
        if let Some(tile) = cache.loaded.remove(&key) {
            fx_rig.relief.remove_tile(key.0, key.1);
            commands.entity(tile.entity).despawn();
            images.remove(&tile.texture);
            for h in tile.life_textures {
                images.remove(&h);
            }
        }
    }

    // Bake missing tiles in view + one-tile prefetch margin, nearest first.
    let (min_x, max_x, min_y, max_y) = tile_range(focus, half_w, half_h, PREFETCH_MARGIN_PX);
    let mut missing: Vec<(i32, i32, f32)> = Vec::new();
    for ty in min_y..=max_y {
        for tx in min_x..=max_x {
            if !cache.loaded.contains_key(&(tx, ty)) {
                let dx = tx as f32 * TILE_PX as f32 + 128.0 - focus.x;
                let dy = ty as f32 * TILE_PX as f32 + 128.0 - focus.y;
                missing.push((tx, ty, dx * dx + dy * dy));
            }
        }
    }
    missing.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    // Time-budgeted streaming: always allow the first (nearest) missing tile, then keep
    // baking only while the frame's streaming budget has room and the per-frame cap is
    // not reached.
    let budget_start = std::time::Instant::now();
    for (loaded, &(tx, ty, _)) in missing.iter().take(LOADS_PER_FRAME).enumerate() {
        if loaded > 0 && budget_start.elapsed().as_secs_f32() * 1000.0 >= STREAM_BUDGET_MS {
            break;
        }
        load_tile(
            &world,
            &mut cache,
            &mut images,
            &prop_art,
            &mut commands,
            tx,
            ty,
            &mut fx_rig,
            &mut fire_cache,
        );
    }
}

#[allow(clippy::type_complexity)]
fn sync_visuals(
    explorer: Res<Explorer>,
    world: Res<SmoothWorld>,
    rig: Res<CameraRig>,
    player_art: Res<PlayerArt>,
    mut player_q: Query<
        (&mut Sprite, &mut Transform),
        (
            With<PlayerSprite>,
            Without<PlayerShadowSprite>,
            Without<PlayerSubmergedSprite>,
            Without<PropSprite>,
        ),
    >,
    mut submerged_q: Query<
        (&mut Sprite, &mut Transform, &mut Visibility),
        (
            With<PlayerSubmergedSprite>,
            Without<PlayerSprite>,
            Without<PlayerShadowSprite>,
            Without<PropSprite>,
        ),
    >,
    mut shadow_q: Query<
        (&mut Sprite, &mut Transform, &mut Visibility),
        (
            With<PlayerShadowSprite>,
            Without<PlayerSprite>,
            Without<PlayerSubmergedSprite>,
            Without<PropSprite>,
        ),
    >,
    mut prop_q: Query<
        (&PropSortY, &mut Transform),
        (
            With<PropSprite>,
            Without<PlayerSprite>,
            Without<PlayerShadowSprite>,
            Without<PlayerSubmergedSprite>,
        ),
    >,
) {
    let cam_x = rig.snapped.0;
    let cam_y = rig.snapped.1;
    let (gx, gy, lift) = explorer.ground_pose();
    let gz = world.terrain.height_at(gx, gy);
    // Height projection: the ground point at world (gx, gy) sits at screen row gy − gz.
    let ground_screen_y = gy - gz;
    let sprite_screen_y = ground_screen_y - lift;

    // Snap the sprite to whole virtual pixels relative to the pixel-snapped camera so
    // the 1 px outline never shimmers between pixels.
    let sprite_x = cam_x + (gx - cam_x).round();
    let sprite_y = cam_y + (sprite_screen_y - cam_y).round();
    let shadow_y = cam_y + (ground_screen_y - cam_y).round();

    let (clip, frame) = explorer.anim.current();
    let handle = player_art.frame(clip, explorer.facing, frame);

    // Depth-based water submersion while wading: the lowest `submerge_rows` rows of the
    // grounded 20×32 cell are cropped at the waterline (1..=10 while wading boots → shins →
    // waist), with the sprite's bottom pinned to the water surface row so the upper body and
    // buoyancy bob ride cleanly above it. The hidden rows continue below the surface as a
    // water-tinted silhouette (`PlayerSubmergedSprite`). Airborne hops and cliff drops use
    // the full cell.
    //
    // Deep-water `SwimIdle` / `Swim` use the float sheet, which only carries head+shoulders
    // in rows 0..15 (row 15 is the waterline; rows 16..31 are transparent), so those clips
    // crop to `FLOAT_VISIBLE_ROWS` instead and do not draw a submerged leg silhouette.
    let float_clip = matches!(clip, PlayerAnim::SwimIdle | PlayerAnim::Swim);
    let in_water_crop =
        (explorer.wading || explorer.swimming) && explorer.fall.is_none() && explorer.jump_z <= 0.0;
    let wade_rows = if in_water_crop && !float_clip {
        explorer.posture.submerge_px(explorer.water_depth)
    } else {
        0
    };
    let main_rect = if in_water_crop && float_clip {
        Some(Rect::new(
            0.0,
            0.0,
            PLAYER_W as f32,
            player_art::FLOAT_VISIBLE_ROWS as f32,
        ))
    } else if wade_rows > 0 {
        Some(Rect::new(
            0.0,
            0.0,
            PLAYER_W as f32,
            (PLAYER_H - wade_rows as u32) as f32,
        ))
    } else {
        None
    };

    if let Ok((mut sprite, mut transform)) = player_q.single_mut() {
        if sprite.image != *handle {
            sprite.image = handle.clone();
        }
        if sprite.rect != main_rect {
            sprite.rect = main_rect;
        }
        let z = SPRITE_Z_BASE + PLAYER_Z_BIAS + (sprite_y - cam_y) * SORT_Z_PER_PX;
        transform.translation = Vec3::new(sprite_x, -sprite_y, z);
    }

    // Submerged slice: the hidden bottom rows continue below the waterline, tinted with
    // the water colour of the player's depth band so the legs read through the surface.
    if let Ok((mut sprite, mut transform, mut vis)) = submerged_q.single_mut() {
        if wade_rows > 0 {
            if sprite.image != *handle {
                sprite.image = handle.clone();
            }
            let sub_rect = Some(Rect::new(
                0.0,
                (PLAYER_H - wade_rows as u32) as f32,
                PLAYER_W as f32,
                PLAYER_H as f32,
            ));
            if sprite.rect != sub_rect {
                sprite.rect = sub_rect;
            }
            let tint = swim::depth_water_tint(explorer.water_depth);
            let color = Color::srgba_u8(tint[0], tint[1], tint[2], 150);
            if sprite.color != color {
                sprite.color = color;
            }
            let z = SPRITE_Z_BASE + PLAYER_Z_BIAS - 0.0002 + (sprite_y - cam_y) * SORT_Z_PER_PX;
            transform.translation = Vec3::new(sprite_x, -(sprite_y + 1.0), z);
            if *vis != Visibility::Visible {
                *vis = Visibility::Visible;
            }
        } else if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }

    // The contact shadow stays on the ground and steps down through 3 pre-drawn sizes
    // as the lift grows (hop or cliff-drop arc), selling height without runtime scaling.
    // A grounded swimmer floats on the water surface (the water shader draws the
    // reflection instead), so the ground contact shadow is hidden while swimming.
    let shadow_handle = player_art.shadow(if lift > 7.5 {
        2
    } else if lift > 2.5 {
        1
    } else {
        0
    });
    if let Ok((mut sprite, mut transform, mut vis)) = shadow_q.single_mut() {
        if sprite.image != *shadow_handle {
            sprite.image = shadow_handle.clone();
        }
        let z = SPRITE_Z_BASE - SHADOW_Z_OFFSET + (shadow_y - cam_y) * SORT_Z_PER_PX;
        transform.translation = Vec3::new(sprite_x, -shadow_y - 1.0, z);
        // Circular contact shadow oval is disabled; the directional cast shadow stays in shader_fx.
        let wanted = Visibility::Hidden;
        if *vis != wanted {
            *vis = wanted;
        }
    }
    // Props keep their world-anchored place; only their y-sort z depends on the camera.
    for (sort, mut transform) in &mut prop_q {
        transform.translation.z = SPRITE_Z_BASE + (sort.0 - cam_y) * SORT_Z_PER_PX;
    }
}

/// Show/hide the `C` seed overlay and keep its typed buffer + message in sync.
fn update_seed_prompt(
    prompt: Res<SeedPrompt>,
    mut root_q: Query<&mut Visibility, With<SeedPromptRoot>>,
    mut text_q: Query<&mut Text, With<SeedPromptLabel>>,
) {
    if let Ok(mut vis) = root_q.single_mut() {
        *vis = if prompt.open {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Ok(mut text) = text_q.single_mut() {
        let wanted = if prompt.open {
            format!(
                "GO TO SEED\nSeed: {}\n{}",
                if prompt.input.is_empty() {
                    "_"
                } else {
                    prompt.input.as_str()
                },
                prompt.message
            )
        } else {
            String::new()
        };
        if **text != wanted {
            **text = wanted;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn update_hud(
    time: Res<Time>,
    world: Res<SmoothWorld>,
    explorer: Res<Explorer>,
    hud: Res<SmoothHud>,
    rig: Res<CameraRig>,
    cache: Res<ChunkCache>,
    cfg: Res<TerrainFxConfig>,
    sky: Res<SkyState>,
    weather: Option<Res<super::weather::WeatherSystem>>,
    relief_cfg: Res<ReliefConfig>,
    mut text_q: Query<&mut Text, With<HudLabel>>,
    mut perf: Local<(f32, f32)>,
) {
    if !hud.visible {
        return;
    }
    let dt = time.delta_secs();
    if perf.0 <= 0.0 {
        perf.1 = dt.max(1.0 / 240.0);
    } else {
        perf.1 += (dt - perf.1) * 0.08;
    }
    perf.0 += dt;
    if perf.0 < 0.12 {
        return;
    }
    perf.0 = 0.0;
    let fps = if perf.1 > 0.0 {
        (1.0 / perf.1).round() as i32
    } else {
        0
    };

    let Ok(mut text) = text_q.single_mut() else {
        return;
    };
    let pos = explorer.pos;
    let z = world.terrain.height_at(pos.x, pos.y);
    let tier = terrain_smooth::tier_of_z(z);
    let biome = world.terrain.biome_at(pos.x, pos.y);
    let sy = pos.y - z;
    let tile = (
        (pos.x / TILE_PX as f32).floor() as i32,
        (sy / TILE_PX as f32).floor() as i32,
    );
    let water = if explorer.swimming {
        format!("swimming ({:.2})", explorer.water_depth)
    } else if explorer.wading {
        format!("{} ({:.2})", explorer.posture.name(), explorer.water_depth)
    } else if explorer.posture.is_in_water() {
        format!("{} · airborne", explorer.posture.name())
    } else {
        "dry".to_string()
    };
    let line1 = format!(
        "Seed {}  |  Tile ({}, {})  |  {}  |  z {:.0}px · tier {}  |  Water: {}  |  Zoom {:.1}×  |  {} tiles  |  {} FPS",
        world.seed,
        tile.0,
        tile.1,
        biome.name(),
        z,
        tier,
        water,
        rig.zoom,
        cache.len(),
        fps
    );
    let line2 = "WASD/Arrows move · Shift sprint / fast swim · Space hop (not in waist+ water) · Wheel zoom · MMB reset zoom · N next seed · C type seed · R random world · B next biome · V grass ground · H hide HUD";
    let line3 = format!(
        "Ground {} · Time {} · Cycle {} · [ ] scrub · \\ noon · P pause · T mood · J clouds · O fireflies · F relief {}",
        if terrain_smooth::g1_ground_enabled() { "G1 grass" } else { "Classic" },
        sky.clock_label(),
        if sky.auto_cycle { "ON" } else { "OFF" },
        if relief_cfg.enabled { "ON" } else { "OFF" }
    );
    let line4 = cfg.hud_summary();
    let weather_line = weather.map(|w| w.hud_text()).unwrap_or_default();
    let wanted = format!("{line1}\n{line2}\n{line3}\n{weather_line}\n{line4}");
    if **text != wanted {
        **text = wanted;
    }
}

/// Dev-only screenshot/diagnostic harness (active only when `TERRAIN_SHOT` is set).
/// Env: `TERRAIN_SHOT` output path, `TERRAIN_SHOT_FRAMES` (default 90), `TERRAIN_SHOT_TIME`
/// (fixed time_of_day 0..1; also pins the cloud clock for deterministic captures unless
/// `TERRAIN_SHOT_CLOUDTIME` says otherwise), `TERRAIN_SHOT_BIOME` (press B N times first),
/// `TERRAIN_SHOT_POS` (`"x,y"` world start position for the explorer),
/// `TERRAIN_SHOT_KEY` (comma list of KeyCode names such as `KeyF,KeyE` pressed once before
/// capture), `TERRAIN_SHOT_ALT` (keys pressed after the first capture; a second screenshot
/// is written to `<shot>_alt.<ext>` in the same run so animation/cloud noise cancels out in
/// A/B diffs), `TERRAIN_SHOT_DUMPS` (prefix for offscreen render-target dumps),
/// `TERRAIN_SHOT_FULLSCREEN=0` (keep the windowed size).
fn dev_screenshot(
    mut commands: Commands,
    mut frame: Local<u32>,
    mut done: Local<bool>,
    mut sky: Option<ResMut<SkyState>>,
    mut keys_q: MessageWriter<bevy::input::keyboard::KeyboardInput>,
    mut win_q: Query<&mut Window, With<PrimaryWindow>>,
    targets_q: Query<&RenderTarget>,
) {
    use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
    *frame += 1;
    let f = *frame;
    if f == 1 && std::env::var("TERRAIN_SHOT_FULLSCREEN").as_deref() != Ok("0")
        && let Ok(mut win) = win_q.single_mut()
    {
        // Diagnostic capture in landscape: borderless fullscreen avoids niri's tiling portrait
        // column so screenshots match the user's normal landscape game window.
        win.mode = bevy::window::WindowMode::BorderlessFullscreen(
            bevy::window::MonitorSelection::Current,
        );
    }
    let want: u32 = std::env::var("TERRAIN_SHOT_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(90);
    if f == 1
        && let Ok(t) = std::env::var("TERRAIN_SHOT_TIME")
        && let Ok(t) = t.parse::<f32>()
        && let Some(sky) = sky.as_deref_mut()
    {
        sky.time_of_day = t;
        sky.auto_cycle = false;
    }
    // Diagnostics: pin the cloud clock so separate captures / A/B toggles see identical
    // clouds (otherwise real-time cloud drift dominates image diffs).
    if std::env::var("TERRAIN_SHOT_TIME").is_ok()
        && let Some(sky) = sky.as_deref_mut()
    {
        let ct = std::env::var("TERRAIN_SHOT_CLOUDTIME")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        sky.cloud_time = ct;
    }
    let press = |keys_q: &mut MessageWriter<KeyboardInput>, code: KeyCode| {
        for state in [
            bevy::input::ButtonState::Pressed,
            bevy::input::ButtonState::Released,
        ] {
            keys_q.write(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
    };
    let biome_n: u32 = std::env::var("TERRAIN_SHOT_BIOME")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if biome_n > 0 && f >= 8 && f < 8 + biome_n * 4 && (f - 8) % 4 == 0 {
        press(&mut keys_q, KeyCode::KeyB);
    }
    if f == want.saturating_sub(36)
        && let Ok(list) = std::env::var("TERRAIN_SHOT_KEY")
    {
        for name in list.split(',') {
            let code = match name.trim() {
                "KeyQ" => KeyCode::KeyQ,
                "KeyE" => KeyCode::KeyE,
                "KeyJ" => KeyCode::KeyJ,
                "KeyF" => KeyCode::KeyF,
                "KeyG" => KeyCode::KeyG,
                "KeyL" => KeyCode::KeyL,
                "KeyK" => KeyCode::KeyK,
                "KeyO" => KeyCode::KeyO,
                "KeyU" => KeyCode::KeyU,
                "KeyI" => KeyCode::KeyI,
                "KeyZ" => KeyCode::KeyZ,
                "KeyT" => KeyCode::KeyT,
                _ => continue,
            };
            press(&mut keys_q, code);
        }
    }
    if f == want.saturating_sub(20)
        && let Ok(prefix) = std::env::var("TERRAIN_SHOT_DUMPS")
    {
        for (i, target) in targets_q.iter().enumerate() {
            if let Some(handle) = target.as_image() {
                commands
                    .spawn(bevy::render::view::screenshot::Screenshot::image(
                        handle.clone(),
                    ))
                    .observe(bevy::render::view::screenshot::save_to_disk(format!(
                        "{prefix}_{i}.png"
                    )));
            }
        }
    }
    // Same-run A/B capture: `TERRAIN_SHOT_ALT` holds extra keys (e.g. `KeyE`) pressed after
    // the first capture; the second screenshot goes to `<shot>_alt.<ext>`.
    let alt = std::env::var("TERRAIN_SHOT_ALT").ok().filter(|s| !s.is_empty());
    if f == want {
        if let Ok(path) = std::env::var("TERRAIN_SHOT") {
            commands
                .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                .observe(bevy::render::view::screenshot::save_to_disk(path));
        }
        if alt.is_none() {
            *done = true;
        }
    }
    if let Some(list) = &alt {
        if f == want + 4 {
            for name in list.split(',') {
                let code = match name.trim() {
                    "KeyQ" => KeyCode::KeyQ,
                    "KeyE" => KeyCode::KeyE,
                    "KeyJ" => KeyCode::KeyJ,
                    "KeyF" => KeyCode::KeyF,
                    "KeyG" => KeyCode::KeyG,
                    "KeyL" => KeyCode::KeyL,
                    "KeyK" => KeyCode::KeyK,
                    "KeyO" => KeyCode::KeyO,
                    "KeyU" => KeyCode::KeyU,
                    "KeyI" => KeyCode::KeyI,
                    "KeyZ" => KeyCode::KeyZ,
                    "KeyT" => KeyCode::KeyT,
                    _ => continue,
                };
                press(&mut keys_q, code);
            }
        }
        if f == want + 12
            && let Ok(path) = std::env::var("TERRAIN_SHOT")
        {
            let alt_path = if let Some(stem) = path.strip_suffix(".png") {
                format!("{stem}_alt.png")
            } else {
                format!("{path}_alt")
            };
            commands
                .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                .observe(bevy::render::view::screenshot::save_to_disk(alt_path));
            *done = true;
        }
        if f >= want + 30 {
            std::process::exit(0);
        }
    } else if *done && f >= want + 20 {
        std::process::exit(0);
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use terrain_smooth::{HeightField, StepOutcome, try_step};

    #[test]
    fn runtime_starts_and_streams_tiles_headless() {
        // Builds the real plugin on a headless App (no renderer, no window): startup
        // must place the player, bake the surrounding tiles and survive Update systems.
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::InputPlugin;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn key(app: &mut App, code: KeyCode, state: ButtonState) {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update(); // Startup: world, art, player, HUD, initial tile rebuild
        let tiles_after_start = app.world().resource::<ChunkCache>().len();
        assert!(tiles_after_start >= 8, "expected view + margin tiles at startup, got {tiles_after_start}");
        let prop_res_count = app.world().resource::<PropArt>().map.len();
        assert!(prop_res_count >= 9 * 14, "prop art table too small: {prop_res_count}");
        // Fire layer: the starter hearth (or a regular fire beside it) must be publishing
        // a visible campfire light after the first Update pass.
        app.update();
        let fire_lights = app.world().resource::<super::super::fire::FireLights>();
        assert!(
            fire_lights.count >= 1,
            "expected at least one visible campfire light at spawn, got {}",
            fire_lights.count
        );
        // Two Update passes: streaming, camera follow, visual sync and HUD must not panic.
        app.update();
        let seed0 = app.world().resource::<SmoothWorld>().seed;
        assert_eq!(seed0, SEEDS[0]);

        // Diagonal input chooses the diagonal facing (D + S = DownRight) and returns to
        // the cardinal facing when one key is released; facing persists after release.
        key(&mut app, KeyCode::KeyD, ButtonState::Pressed);
        key(&mut app, KeyCode::KeyS, ButtonState::Pressed);
        app.update();
        assert_eq!(app.world().resource::<Explorer>().facing, Dir8::DownRight);
        key(&mut app, KeyCode::KeyS, ButtonState::Released);
        app.update();
        assert_eq!(app.world().resource::<Explorer>().facing, Dir8::Right);
        key(&mut app, KeyCode::KeyD, ButtonState::Released);
        app.update();
        assert_eq!(app.world().resource::<Explorer>().facing, Dir8::Right);

        // Held movement key: the explorer walks east for a few frames.
        let before = app.world().resource::<Explorer>().pos;
        key(&mut app, KeyCode::KeyD, ButtonState::Pressed);
        for _ in 0..12 {
            app.update();
        }
        key(&mut app, KeyCode::KeyD, ButtonState::Released);
        app.update();
        let after = app.world().resource::<Explorer>().pos;
        assert!(
            after.x > before.x + 4.0,
            "holding D should move the explorer east: {before:?} -> {after:?}"
        );
        // Braking: momentum settles smoothly, then the logical position stays put for
        // the hop check below (a hop never moves the ground position on its own).
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<Explorer>().locomotion.velocity,
            Vec2::ZERO,
            "braking must settle to rest"
        );
        let pos = app.world().resource::<Explorer>().pos;
        let z = app.world().resource::<SmoothWorld>().terrain.height_at(pos.x, pos.y);
        let gsy = app.world().resource::<SmoothWorld>().terrain.ground_screen_y(pos.x, pos.y);
        assert!((gsy - (pos.y - z)).abs() < 1e-4, "ground_screen_y must equal y − z");
        assert!(z >= 0.0 && z <= terrain_smooth::MAX_Z);

        // Space: visual hop only (never changes the logical position).
        key(&mut app, KeyCode::Space, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::Space, ButtonState::Released);
        let ex = app.world().resource::<Explorer>();
        assert!(ex.jump_z > 0.0 || ex.jump_vel > 0.0, "Space should start a visual hop");
        assert_eq!(ex.pos, pos, "hop must not move the logical position");

        // N: cycles to the next deterministic seed and rebuilds the world.
        key(&mut app, KeyCode::KeyN, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::KeyN, ButtonState::Released);
        app.update();
        assert_eq!(app.world().resource::<SmoothWorld>().seed, SEEDS[1]);
        assert!(app.world().resource::<ChunkCache>().len() >= 8, "tiles rebuilt after seed change");

        // Cycle through every seed in the list and wrap around to the first one: the
        // world is rebuilt synchronously each time and the tile cache is fully replaced
        // (bounded, never leaking the previous seed's tiles).
        for step in 2..=SEEDS.len() {
            key(&mut app, KeyCode::KeyN, ButtonState::Pressed);
            app.update();
            key(&mut app, KeyCode::KeyN, ButtonState::Released);
            app.update();
            let expected = SEEDS[step % SEEDS.len()];
            assert_eq!(app.world().resource::<SmoothWorld>().seed, expected);
            let tiles = app.world().resource::<ChunkCache>().len();
            assert!(
                (8..=40).contains(&tiles),
                "tile cache out of bounds after cycling to seed {expected}: {tiles}"
            );
            let ex = app.world().resource::<Explorer>();
            assert!(app.world().resource::<SmoothWorld>().terrain.gentle_ground_at(ex.pos.x, ex.pos.y, 0.5).is_some());
        }
        assert_eq!(app.world().resource::<SmoothWorld>().seed, SEEDS[0], "seed list wraps around");

        // B: teleports to the next biome's terrain-rich sample (never a trap).
        let start = app.world().resource::<Explorer>().pos;
        key(&mut app, KeyCode::KeyB, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::KeyB, ButtonState::Released);
        app.update();
        let ex = app.world().resource::<Explorer>();
        let world = app.world().resource::<SmoothWorld>();
        assert!(ex.fall.is_none());
        assert!(
            world.terrain.gentle_ground_at(ex.pos.x, ex.pos.y, 0.55).is_some(),
            "B teleport landed off gentle ground: {:?}",
            ex.pos
        );
        assert!(
            (ex.pos.x - start.x).abs() + (ex.pos.y - start.y).abs() > 1.0,
            "B should teleport somewhere new"
        );

        // H: toggles HUD visibility flag.
        let vis0 = app.world().resource::<SmoothHud>().visible;
        key(&mut app, KeyCode::KeyH, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::KeyH, ButtonState::Released);
        app.update();
        assert_ne!(app.world().resource::<SmoothHud>().visible, vis0);

        // Tile cache stays bounded.
        let tiles = app.world().resource::<ChunkCache>().len();
        assert!(tiles <= 40, "tile cache grew unexpectedly: {tiles}");
    }

    #[test]
    fn camera_follows_projected_mountain_height_headless() {
        use crate::smooth_terrain::camera::{CAMERA_Y_BIAS, VERTICAL_DEADBAND};
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        app.update();

        // Find the highest point near spawn plus a dry nearby point whose projected screen
        // row differs by more than a deadband, and a dry drop point below the peak. All
        // points stay within 300 px so the 360 px teleport guard is never involved.
        let (peak, peak_z, moved, moved_target, low, low_target, start_target) = {
            let world = app.world().resource::<SmoothWorld>();
            let spawn = world.terrain.find_spawn();
            let mut best = (spawn, world.terrain.height_at(spawn.x, spawn.y));
            for gy in -40..=40 {
                for gx in -40..=40 {
                    let p = Px::new(spawn.x + gx as f32 * 24.0, spawn.y + gy as f32 * 24.0);
                    let z = world.terrain.height_at(p.x, p.y);
                    if z > best.1 {
                        best = (p, z);
                    }
                }
            }
            let (peak, peak_z) = best;
            let project = |p: Px| {
                Vec2::new(p.x, world.terrain.ground_screen_y(p.x, p.y))
            };
            let start_target = project(peak);
            let ring = [
                16.0f32, 24.0, 32.0, 48.0, 64.0, 80.0, 104.0, 128.0, 160.0, 192.0, 224.0,
                256.0, 288.0,
            ];
            let mut moved = None;
            'moved: for &r in &ring {
                for k in 0..16 {
                    let a = k as f32 * std::f32::consts::TAU / 16.0;
                    let p = Px::new(peak.x + a.cos() * r, peak.y + a.sin() * r);
                    let target = project(p);
                    if world.terrain.height_at(p.x, p.y) > 20.0
                        && water_at(&world.terrain, p.x, p.y).is_none()
                        && (target.y - start_target.y).abs() > VERTICAL_DEADBAND * 2.0
                        && (target - start_target).length() < 330.0
                    {
                        moved = Some((p, target));
                        break 'moved;
                    }
                }
            }
            let (moved, moved_target) = moved.expect(
                "seed 7 peak should have a dry point within 300 px whose projected row \
                 differs by more than two deadbands",
            );
            let mut low = None;
            'low: for &r in &ring {
                for k in 0..16 {
                    let a = k as f32 * std::f32::consts::TAU / 16.0;
                    let p = Px::new(peak.x + a.cos() * r, peak.y + a.sin() * r);
                    let target = project(p);
                    let z = world.terrain.height_at(p.x, p.y);
                    if z <= peak_z - 18.0
                        && water_at(&world.terrain, p.x, p.y).is_none()
                        && target.y - start_target.y > 12.0
                        && (target - start_target).length() < 330.0
                    {
                        low = Some((p, target));
                        break 'low;
                    }
                }
            }
            let (low, low_target) = low.expect(
                "seed 7 peak should have a dry drop point within 330 px at least 18 px lower",
            );
            (peak, peak_z, moved, moved_target, low, low_target, start_target)
        };
        assert!(
            peak_z > 70.0,
            "seed 7 should expose a mountain near spawn, found z={peak_z}"
        );

        // Snap to the projected peak: the camera must rest at projected feet minus bias,
        // not at the old ground-plane `(x, y - 8)`.
        app.world_mut().resource_mut::<Explorer>().reset(peak);
        app.world_mut().resource_mut::<CameraRig>().snap_to(start_target);
        for _ in 0..4 {
            app.update();
        }
        {
            let rig = app.world().resource::<CameraRig>();
            let rest = start_target - Vec2::new(0.0, CAMERA_Y_BIAS);
            assert!(
                (rig.focus() - rest).length() < 0.5,
                "snapped camera must rest on the projected peak: focus {:?}, expected {rest:?}",
                rig.focus()
            );
            assert!(
                (rig.focus().y - (peak.y - 8.0)).abs() > 30.0,
                "camera must not follow the old ground-plane target on a mountain"
            );
        }

        // Move to the nearby dry point without snapping the rig. The projected target
        // changed by > 2 deadbands, so both axes must genuinely follow to the new
        // projected feet row (a stale deadband anchor or ground-plane follow would fail
        // the signed bias±deadband check below).
        app.world_mut().resource_mut::<Explorer>().reset(moved);
        for _ in 0..90 {
            app.update();
        }
        let rig = app.world().resource::<CameraRig>();
        let focus = rig.focus();
        assert!(
            (focus.x - moved_target.x).abs() < 0.5,
            "horizontal follow: focus x {}, target x {}",
            focus.x,
            moved_target.x
        );
        let rest_offset = moved_target.y - focus.y;
        assert!(
            rest_offset >= CAMERA_Y_BIAS - VERTICAL_DEADBAND - 1.0
                && rest_offset <= CAMERA_Y_BIAS + VERTICAL_DEADBAND + 1.0,
            "camera must rest in the bias±deadband band around projected feet \
             (target y {}, focus y {}): offset {rest_offset}",
            moved_target.y,
            focus.y
        );
        assert_eq!(
            rig.snapped,
            (focus.x.round(), focus.y.round()),
            "snapped must stay whole-pixel rounding of focus"
        );

        // Engine cliff-drop check: `Explorer.pos` holds the landing point from the first
        // frame of the fall, while the rendered sprite and `ground_pose()` interpolate
        // from → landing. The camera must follow the interpolated pose, not jump to the
        // landing point before the explorer gets there.
        app.world_mut().resource_mut::<Explorer>().reset(peak);
        app.world_mut().resource_mut::<CameraRig>().snap_to(start_target);
        for _ in 0..2 {
            app.update();
        }
        let start_focus = app.world().resource::<CameraRig>().focus();
        {
            let mut ex = app.world_mut().resource_mut::<Explorer>();
            ex.pos = low;
            ex.fall = Some(FallState {
                from: peak,
                landing: low,
                t: 0.0,
                duration: 1.2,
                arc_h: 16.0,
            });
        }
        let drop = low_target.y - start_target.y;
        assert!(drop > 12.0, "fall test needs a real projected drop, got {drop}");
        // Six frames (0.096 s of a 1.2 s fall): the eased from→landing path has barely
        // moved, so the camera must still be at (or very near) the peak. The old
        // `Explorer.pos` target would already have travelled ~40 % of the drop here.
        for _ in 0..6 {
            app.update();
        }
        assert!(
            app.world().resource::<Explorer>().fall.is_some(),
            "fall should still be active after 6 frames"
        );
        let early_focus = app.world().resource::<CameraRig>().focus();
        let early_travel = early_focus.y - start_focus.y;
        assert!(
            early_travel.abs() < drop * 0.30,
            "camera jumped toward the landing point while the explorer was still near the \
             peak: camera moved {early_travel} of {drop} projected px"
        );
        // Let the fall land, then let the follow settle on the landing projected feet.
        let mut frames = 0;
        while app.world().resource::<Explorer>().fall.is_some() && frames < 120 {
            app.update();
            frames += 1;
        }
        assert!(
            app.world().resource::<Explorer>().fall.is_none(),
            "cliff fall should complete within 2 s"
        );
        assert_eq!(app.world().resource::<Explorer>().pos, low, "fall lands at the low point");
        for _ in 0..120 {
            app.update();
        }
        let rig = app.world().resource::<CameraRig>();
        let focus = rig.focus();
        let landed_offset = low_target.y - focus.y;
        assert!(
            (focus.x - low_target.x).abs() < 0.5,
            "landing horizontal follow: focus x {}, target x {}",
            focus.x,
            low_target.x
        );
        assert!(
            landed_offset >= CAMERA_Y_BIAS - VERTICAL_DEADBAND - 1.0
                && landed_offset <= CAMERA_Y_BIAS + VERTICAL_DEADBAND + 1.0,
            "camera must settle on the landing projected feet (target y {}, focus y {}): \
             offset {landed_offset}",
            low_target.y,
            focus.y
        );
        assert_eq!(
            rig.snapped,
            (focus.x.round(), focus.y.round()),
            "snapped must stay whole-pixel rounding of focus"
        );
    }

    #[test]
    fn boot_seed_is_first_of_seed_list() {
        assert_eq!(boot_seed(), (7, 0));
        assert_eq!(SEEDS, [7, 42, 1337, 2025, 31, 9001, 123_456, 5]);
    }

    #[test]
    fn solid_props_block_entry_and_slide_but_never_trap() {
        let mut cache = ChunkCache::default();
        cache.loaded.insert(
            (0, 0),
            LoadedTile {
                entity: Entity::PLACEHOLDER,
                texture: Handle::default(),
                life_textures: Vec::new(),
                colliders: vec![SolidCollider {
                    x: 100.0,
                    y: 100.0,
                    rx: 6.0,
                    ry: 6.0,
                }],
            },
        );
        let open = Vec2::new(70.0, 100.0);
        // Walking into a tree trunk / boulder is blocked.
        assert!(solid_blocked(&cache, open, Vec2::new(94.0, 100.0)));
        // Open ground stays walkable.
        assert!(!solid_blocked(&cache, open, Vec2::new(80.0, 100.0)));
        // Moving out of a footprint (spawn/teleport overlap) is always allowed …
        let inside = Vec2::new(102.0, 100.0);
        assert!(!solid_blocked(&cache, inside, Vec2::new(104.0, 100.0)));
        assert!(!solid_blocked(&cache, Vec2::new(100.0, 100.0), Vec2::new(120.0, 100.0)));
        // … while pressing deeper into it (toward the centre) is blocked.
        assert!(solid_blocked(&cache, inside, Vec2::new(101.5, 100.0)));
        // Sliding tangentially along the rim is allowed.
        let rim_y = 100.0 - (6.0 + FEET_HALF_Y) - 0.1;
        assert!(!solid_blocked(
            &cache,
            Vec2::new(100.0, rim_y),
            Vec2::new(101.5, rim_y)
        ));
        // Trees/cacti are solid by width; rock colliders follow the visible pixels.
        let oak = prop_solid_footprints(PropKind::Oak, 90.0, 120, 4, &[]);
        assert_eq!(oak.len(), 1);
        assert!(oak[0].rx > 3.0 && oak[0].ry > 3.0);
        let pine = prop_solid_footprints(PropKind::Pine, 60.0, 100, 4, &[]);
        assert_eq!(pine.len(), 1);
        assert!(pine[0].rx > 3.0);
        // A 24 px wide boulder whose visible base is 20 px across → one 10 px half-width
        // footprint, shallow in view depth so it never blocks far in front of the stone.
        let (w, h) = (24u32, 14u32);
        let mut rock = vec![0u8; (w * h * 4) as usize];
        for y in 8..13 {
            for x in 2..22 {
                rock[((y * w + x) * 4 + 3) as usize] = 255;
            }
        }
        let feet = prop_solid_footprints(PropKind::Rock, w as f32, h, 1, &rock);
        assert_eq!(feet.len(), 1);
        assert!((feet[0].rx - 10.0).abs() < 0.01, "got {:?}", feet[0]);
        assert!((feet[0].dx).abs() < 0.01);
        assert!((feet[0].ry - (10.0 * ROCK_FOOT_DEPTH)).abs() < 0.01);
        assert!((feet[0].dy + feet[0].ry).abs() < 0.01, "front rim on the base line");
        // A pebble (6 px across) stays walkable.
        let (pw, ph) = (8u32, 5u32);
        let mut pebble = vec![0u8; (pw * ph * 4) as usize];
        for y in 2..4 {
            for x in 1..7 {
                pebble[((y * pw + x) * 4 + 3) as usize] = 255;
            }
        }
        assert!(prop_solid_footprints(PropKind::Rock, pw as f32, ph, 1, &pebble).is_empty());
        assert!(prop_solid_footprints(PropKind::Bush, 40.0, 34, 4, &[]).is_empty());
        assert!(prop_solid_footprints(PropKind::GrassTuft, 30.0, 35, 5, &[]).is_empty());
    }

    #[test]
    fn rock_footprints_measure_each_foot_and_close_shadow_openings() {
        // The meadow giant arch: two legs in the lowest rows with a walkable opening and
        // hanging vines between them (sprite dimensions are owned by the rock art lane).
        let art = prop_sprite(PropKind::Rock, 18, Biome::EmeraldMeadow);
        let feet = prop_solid_footprints_for(
            PropKind::Rock,
            18,
            art.width as f32,
            art.height,
            art.base_offset_y,
            &art.pixels,
        );
        assert_eq!(feet.len(), 2, "an arch has one ground footprint per leg");
        let (left, right) = (feet[0], feet[1]);
        assert!(left.dx < -20.0 && right.dx > 20.0, "one footprint per leg: {left:?} {right:?}");
        assert!(left.rx >= 8.0 && right.rx >= 8.0, "legs are solid: {left:?} {right:?}");
        assert!(
            left.rx + right.rx < 0.8 * art.width as f32,
            "the opening between the legs stays footprint-free: {left:?} {right:?}"
        );
        for f in &feet {
            assert!((f.dy + f.ry).abs() < 0.01, "front rim sits on the base line");
            assert!(f.ry < f.rx, "3/4 footprint depth is shallower than its width");
        }

        // Placed on the ground plane the two legs block separately; the centre opening is
        // open and the huge single disc that used to block it is gone.
        let mut cache = ChunkCache::default();
        let (bx, by) = (100.0, 100.0);
        cache.loaded.insert(
            (0, 0),
            LoadedTile {
                entity: Entity::PLACEHOLDER,
                texture: Handle::default(),
                life_textures: Vec::new(),
                colliders: feet
                    .iter()
                    .map(|f| SolidCollider {
                        x: bx + f.dx,
                        y: by + f.dy,
                        rx: f.rx,
                        ry: f.ry,
                    })
                    .collect(),
            },
        );
        // Walking straight through the arch opening is allowed.
        assert!(!solid_blocked(
            &cache,
            Vec2::new(bx, by - 12.0),
            Vec2::new(bx + 1.5, by - 12.0)
        ));
        // Both legs still block a walk into them.
        let left_leg = Vec2::new(bx + left.dx, by + left.dy);
        let right_leg = Vec2::new(bx + right.dx, by + right.dy);
        assert!(solid_blocked(
            &cache,
            Vec2::new(left_leg.x - 20.0, left_leg.y),
            Vec2::new(left_leg.x - 5.0, left_leg.y)
        ));
        assert!(solid_blocked(
            &cache,
            Vec2::new(right_leg.x + 20.0, right_leg.y),
            Vec2::new(right_leg.x + 5.0, right_leg.y)
        ));
        // … but the ground in front of a leg stays reachable: the old disc reached 57 px
        // past the base line, the new footprint stops at the visible base edge + feet box.
        assert!(!solid_blocked(
            &cache,
            Vec2::new(left_leg.x, by + 20.0),
            Vec2::new(left_leg.x, by + 13.0)
        ));

        // The cast-shadow mask keeps the real opaque shell at full coverage (255) and fills
        // each row's transparent interior span with the soft partial coverage (128) — not
        // 255, so the opening reads as lighter shade instead of a solid slab; the visible
        // sprite pixels are untouched and baked ground-shadow rows below the base line
        // stay empty.
        let w = art.width as usize;
        let h = art.height as usize;
        let base_row = h - 1 - art.base_offset_y as usize;
        let solid = |x: usize, y: usize| {
            art.pixels[(y * w + x) * 4 + 3] as f32 / 255.0 >= ROCK_SHADOW_BODY_ALPHA
        };
        let body_rows = base_row + 1;
        let foot_rows = (((body_rows as f32) * ROCK_SHADOW_FOOT_FRACTION).round() as usize)
            .max(ROCK_SHADOW_FOOT_MIN_ROWS)
            .min(body_rows);
        let foot_top = (base_row + 1).saturating_sub(foot_rows);
        // Find a row whose opaque span contains a transparent interior pixel (the arch
        // opening / a gap between stones) plus the opaque pixel that bounds it. Stay above
        // the grounded foot band so the check sees the pure soft-fill scheme.
        let mut probe = None;
        for y in 0..foot_top {
            let xs: Vec<usize> = (0..w).filter(|&x| solid(x, y)).collect();
            if xs.len() < 2 {
                continue;
            }
            let (lo, hi) = (xs[0], xs[xs.len() - 1]);
            if let Some(gap) = (lo..=hi).find(|&x| !solid(x, y)) {
                probe = Some((y, gap, lo, hi));
                break;
            }
        }
        let (py, gap_x, lo, hi) = probe.expect("the arch sprite has a row with an open interior");
        let mask = rock_cast_shadow_mask(&art.pixels, art.width, art.height, art.base_offset_y);
        assert_eq!(
            mask[(py * w + gap_x) * 4 + 3],
            ROCK_SHADOW_FILL_ALPHA,
            "transparent interior pixel at row {py} gets the soft fill coverage"
        );
        assert_eq!(
            mask[(py * w + lo) * 4 + 3], 255,
            "opaque rock shell on the same row keeps full coverage"
        );
        if lo > 0 {
            assert_eq!(mask[(py * w + lo - 1) * 4 + 3], 0, "outside the span stays empty");
        }
        if hi + 1 < w {
            assert_eq!(mask[(py * w + hi + 1) * 4 + 3], 0, "outside the span stays empty");
        }
        for y in (base_row + 1)..h {
            for x in 0..w {
                assert_eq!(mask[(y * w + x) * 4 + 3], 0, "baked shadow rows stay empty");
            }
        }
        // Foot-band columns are grounded solid down to the base line, so the cast shadow
        // attaches under the rounded bottom instead of leaving a gap at sheared sun angles.
        let grounded = (0..w)
            .filter_map(|x| {
                let low = (foot_top..=base_row).rev().find(|&y| solid(x, y))?;
                (low < base_row).then_some((x, low))
            })
            .next()
            .expect("the arch has rounded foot-band columns above its base line");
        assert_eq!(
            mask[(base_row * w + grounded.0) * 4 + 3], 255,
            "foot-band column {} (lowest solid row {}) is grounded at the base line",
            grounded.0, grounded.1
        );
        // The baked contact band is removed from the visible art for every column; body
        // rows stay untouched.
        assert!(
            ((base_row + 1)..h).any(|y| (0..w).any(|x| art.pixels[(y * w + x) * 4 + 3] > 0)),
            "sprite art carries a baked contact band below the base line"
        );
        let mut visible = art.pixels.clone();
        strip_rock_baked_shadow_band(&mut visible, art.width, art.height, art.base_offset_y);
        for y in (base_row + 1)..h {
            for x in 0..w {
                assert_eq!(
                    visible[(y * w + x) * 4 + 3],
                    0,
                    "baked band row {y} is cleared in column {x}"
                );
            }
        }
        assert_eq!(
            &visible[..(base_row + 1) * w * 4],
            &art.pixels[..(base_row + 1) * w * 4],
            "body rows are untouched"
        );
        // A solid rock's mask keeps its silhouette (opaque body pixels stay opaque).
        let boulder = prop_sprite(PropKind::Rock, 2, Biome::EmeraldMeadow);
        let bm = rock_cast_shadow_mask(
            &boulder.pixels,
            boulder.width,
            boulder.height,
            boulder.base_offset_y,
        );
        let bw = boulder.width as usize;
        let bh = boulder.height as usize;
        let body = bh - 1 - boulder.base_offset_y as usize;
        let mut opaque = 0usize;
        let mut full = 0usize;
        for y in 0..=body {
            for x in 0..bw {
                let o = (y * bw + x) * 4 + 3;
                if boulder.pixels[o] as f32 / 255.0 >= ROCK_SHADOW_BODY_ALPHA {
                    opaque += 1;
                    if bm[o] == 255 {
                        full += 1;
                    }
                }
            }
        }
        assert!(opaque > 0);
        assert_eq!(full, opaque, "every opaque boulder pixel keeps full cast coverage");
        let mut boulder_visible = boulder.pixels.clone();
        strip_rock_baked_shadow_band(
            &mut boulder_visible,
            boulder.width,
            boulder.height,
            boulder.base_offset_y,
        );
        assert_eq!(
            &boulder_visible[..(body + 1) * bw * 4],
            &boulder.pixels[..(body + 1) * bw * 4],
            "body rows are untouched on a single-foot boulder"
        );
        assert!(
            ((body + 1)..bh).all(|y| (0..bw).all(|x| boulder_visible[(y * bw + x) * 4 + 3] == 0)),
            "a single-foot boulder loses its static baked contact band too"
        );
        let b_body_rows = body + 1;
        let b_foot_rows =
            (((b_body_rows as f32) * ROCK_SHADOW_FOOT_FRACTION).round() as usize)
                .max(ROCK_SHADOW_FOOT_MIN_ROWS)
                .min(b_body_rows);
        let b_foot_top = (body + 1).saturating_sub(b_foot_rows);
        let b_grounded = (0..bw)
            .filter_map(|x| {
                let low = (b_foot_top..=body).rev().find(|&y| {
                    boulder.pixels[(y * bw + x) * 4 + 3] as f32 / 255.0
                        >= ROCK_SHADOW_BODY_ALPHA
                })?;
                (low < body).then_some(x)
            })
            .next()
            .expect("the boulder has rounded base columns above its base line");
        assert_eq!(
            bm[(body * bw + b_grounded) * 4 + 3], 255,
            "boulder foot-band columns are grounded at the base line"
        );
    }

    #[test]
    fn rock_burial_is_deterministic_partial_and_capped() {
        let body = 50.0f32;
        let cap = (body * ROCK_BURY_MAX_FRACTION).min(ROCK_BURY_MAX_ROWS);
        let (mut seated, mut buried) = (0usize, 0usize);
        let mut deepest = 0.0f32;
        for ix in 0..64i32 {
            for iy in 0..64i32 {
                for variant in 0..20u8 {
                    let x = ix as f32 * 37.0 + 11.5;
                    let y = iy as f32 * 41.0 - 7.25;
                    let a = rock_bury_rows(x, y, variant, body);
                    assert_eq!(
                        a,
                        rock_bury_rows(x, y, variant, body),
                        "planting depth must be deterministic for ({x}, {y}, v{variant})"
                    );
                    assert!(
                        (0.0..=cap).contains(&a) && a.fract() == 0.0,
                        "bury {a} must be whole rows within 0..={cap}"
                    );
                    if a == 0.0 {
                        seated += 1;
                    } else {
                        buried += 1;
                    }
                    deepest = deepest.max(a);
                }
            }
        }
        assert!(seated > 0 && buried > 0, "a mix of seated and planted rocks");
        assert_eq!(
            seated + buried,
            64 * 64 * 20,
            "every sampled rock gets a tier"
        );
        assert!(
            (5.0..=cap).contains(&deepest),
            "a 50 px body should reach the deep tier (got {deepest}, cap {cap})"
        );

        // Small pebbles bury at most 22 % of their body; slivers never bury.
        let mut pebble_max = 0.0f32;
        for ix in 0..400i32 {
            pebble_max = pebble_max.max(rock_bury_rows(
                ix as f32 * 13.7,
                5.5,
                (ix % 20) as u8,
                14.0,
            ));
        }
        assert!(pebble_max <= 3.0, "14-row pebble bury cap is 3, got {pebble_max}");
        assert!(pebble_max >= 1.0, "some pebbles still plant a row or two");
        assert_eq!(rock_bury_rows(0.0, 0.0, 0, 5.0), 0.0, "slivers stay seated");
    }

    #[test]
    fn pebbles_and_small_rocks_get_no_collider() {
        // Scatter variants 0/3/7/10/14 are atlas `small` rocks and 1/4/8/11/15 are atlas
        // `pebble` clusters. Both classes are decoration only: every biome emits an empty
        // footprint, so the explorer walks over them.
        let pebble_or_small = [1u8, 4, 8, 11, 15, 0, 3, 7, 10, 14];
        for biome in Biome::ALL {
            for v in pebble_or_small {
                let art = prop_sprite(PropKind::Rock, v, biome);
                let feet = prop_solid_footprints_for(
                    PropKind::Rock,
                    v,
                    art.width as f32,
                    art.height,
                    art.base_offset_y,
                    &art.pixels,
                );
                assert!(
                    feet.is_empty(),
                    "{biome:?} pebble/small rock v{v} must stay walk-through, got {feet:?}"
                );
            }
        }
        // The measured pixels are wide enough to produce a footprint: the class gate, not
        // an unusually narrow base, is what keeps them passable.
        let pebble = prop_sprite(PropKind::Rock, 1, Biome::EmeraldMeadow);
        assert!(
            !prop_solid_footprints(
                PropKind::Rock,
                pebble.width as f32,
                pebble.height,
                pebble.base_offset_y,
                &pebble.pixels,
            )
            .is_empty(),
            "pebble art has a measurable base, so the size-class gate is required"
        );
        // Boulders, outcrops, spires and the giant arch remain solid.
        for (biome, v) in [
            (Biome::EmeraldMeadow, 2u8),
            (Biome::EmeraldMeadow, 6),
            (Biome::HighlandRock, 16),
            (Biome::EmeraldMeadow, 18),
        ] {
            let art = prop_sprite(PropKind::Rock, v, biome);
            let feet = prop_solid_footprints_for(
                PropKind::Rock,
                v,
                art.width as f32,
                art.height,
                art.base_offset_y,
                &art.pixels,
            );
            assert!(
                !feet.is_empty(),
                "{biome:?} boulder-and-larger rock v{v} must stay solid"
            );
        }
    }

    #[test]
    fn mouse_wheel_zooms_camera_tiles_and_mmb_resets_headless() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::mouse::MouseButtonInput;
        use bevy::input::touch::TouchPhase;
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn wheel(app: &mut App, y: f32) {
            app.world_mut().write_message(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y,
                window: Entity::PLACEHOLDER,
                phase: TouchPhase::Moved,
            });
        }

        fn reset_click(app: &mut App) {
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Middle,
                state: ButtonState::Pressed,
                window: Entity::PLACEHOLDER,
            });
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        for _ in 0..3 {
            app.update();
        }
        let initial_tiles = app.world().resource::<ChunkCache>().len();

        // Wheel up one line = the next pixel-art stop (1× → 1.5×).
        wheel(&mut app, 1.0);
        app.update();
        let rig = app.world().resource::<CameraRig>();
        assert_eq!(rig.zoom, 1.5, "wheel up target");
        assert!(rig.zoom > rig.smoothed_zoom, "zoom must tween toward the wheel target");

        // Wheel down past the limit clamps at the widest zoom-out stop (0.5×).
        wheel(&mut app, -8.0);
        app.update();
        assert_eq!(app.world().resource::<CameraRig>().zoom, ZOOM_MIN);
        for _ in 0..60 {
            app.update();
        }
        let (settled_zoom, snapped) = {
            let rig = app.world().resource::<CameraRig>();
            (rig.smoothed_zoom, rig.snapped)
        };
        assert!((settled_zoom - ZOOM_MIN).abs() < 1e-4, "zoom settled at {settled_zoom}");
        let mut projection_q = app
            .world_mut()
            .query_filtered::<&Projection, With<SmoothCamera>>();
        {
            let world = app.world();
            let projection = projection_q.single(world).expect("one smooth camera projection");
            let Projection::Orthographic(ortho) = projection else {
                panic!("smooth camera must stay orthographic");
            };
            assert!(
                (ortho.scale - 1.0 / ZOOM_MIN).abs() < 1e-4,
                "projection scale at 0.5× zoom: {}",
                ortho.scale
            );
        }

        // Streaming covers the whole zoomed-out view (fallback 16:9 aspect headless).
        let focus = Vec2::new(snapped.0, snapped.1);
        let zoomed_half_w = VIEW_HEIGHT * 0.5 * (VIEW_W as f32 / VIEW_H as f32) / ZOOM_MIN;
        let zoomed_half_h = VIEW_HEIGHT * 0.5 / ZOOM_MIN;
        let (min_x, max_x, min_y, max_y) = tile_range(focus, zoomed_half_w, zoomed_half_h, 0.0);
        let cache = app.world().resource::<ChunkCache>();
        for ty in min_y..=max_y {
            for tx in min_x..=max_x {
                assert!(
                    cache.loaded.contains_key(&(tx, ty)),
                    "missing tile ({tx}, {ty}) inside the 0.5× zoomed-out view"
                );
            }
        }
        let zoomed_tiles = cache.len();
        assert!(
            zoomed_tiles > initial_tiles,
            "zooming out must stream more tiles: {initial_tiles} -> {zoomed_tiles}"
        );
        assert!(zoomed_tiles <= 80, "tile cache grew unexpectedly while zoomed out: {zoomed_tiles}");

        // Wheel up past the limit clamps at the closest 2× stop, then middle click returns to 1×.
        wheel(&mut app, 20.0);
        app.update();
        assert_eq!(app.world().resource::<CameraRig>().zoom, ZOOM_MAX);
        reset_click(&mut app);
        app.update();
        assert_eq!(app.world().resource::<CameraRig>().zoom, ZOOM_DEFAULT);
        for _ in 0..60 {
            app.update();
        }
        let rig = app.world().resource::<CameraRig>();
        assert!((rig.smoothed_zoom - ZOOM_DEFAULT).abs() < 1e-4);
        {
            let world = app.world();
            let projection = projection_q.single(world).expect("one smooth camera projection");
            let Projection::Orthographic(ortho) = projection else {
                panic!("smooth camera must stay orthographic");
            };
            assert!((ortho.scale - 1.0).abs() < 1e-4, "projection scale after reset: {}", ortho.scale);
        }
    }

    #[test]
    fn explorer_animation_clips_and_fx_run_headless() {
        use crate::smooth_terrain::fx::PlayerFxSprite;
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::InputPlugin;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn key(app: &mut App, code: KeyCode, state: ButtonState) {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }

        fn visible_fx(app: &mut App) -> usize {
            let mut q = app
                .world_mut()
                .query_filtered::<&Visibility, With<PlayerFxSprite>>();
            let world = app.world();
            q.iter(world)
                .filter(|v| matches!(v, Visibility::Visible))
                .count()
        }

        fn shadow_image(app: &mut App) -> Handle<Image> {
            let mut q = app
                .world_mut()
                .query_filtered::<&Sprite, With<PlayerShadowSprite>>();
            let world = app.world();
            q.single(world).expect("one player shadow").image.clone()
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        assert!(app.world().contains_resource::<PlayerFxQueue>());
        assert_eq!(visible_fx(&mut app), 0, "no particles before the first event");

        // Every clip/facing/frame and the three shadow sizes are real image assets.
        {
            let art = app.world().resource::<PlayerArt>();
            let images = app.world().resource::<Assets<Image>>();
            for anim in PlayerAnim::ALL {
                for facing in Dir8::ALL {
                    for f in 0..anim.frame_count() {
                        assert!(
                            images.get(art.frame(anim, facing, f)).is_some(),
                            "missing image for {anim:?} {facing:?} frame {f}"
                        );
                    }
                }
            }
            for level in 0..3u8 {
                assert!(images.get(art.shadow(level)).is_some());
            }
        }

        // Walking shows the Walk clip; holding Shift switches to Run.
        key(&mut app, KeyCode::KeyD, ButtonState::Pressed);
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(app.world().resource::<Explorer>().anim.current().0, PlayerAnim::Walk);
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(app.world().resource::<Explorer>().anim.current().0, PlayerAnim::Run);
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
        key(&mut app, KeyCode::KeyD, ButtonState::Released);
        app.update();
        assert!(
            app.world().resource::<Explorer>().locomotion.speed() > 0.0,
            "releasing the keys must brake smoothly instead of snapping still"
        );
        let mut settled_idle = false;
        for _ in 0..40 {
            app.update();
            if app.world().resource::<Explorer>().anim.current().0 == PlayerAnim::Idle {
                settled_idle = true;
                break;
            }
        }
        assert!(settled_idle, "braking must settle to Idle");
        assert_eq!(app.world().resource::<Explorer>().locomotion.velocity, Vec2::ZERO);
        let grounded_shadow = shadow_image(&mut app);

        // Space: split jump phases, visible takeoff + landing FX, the shadow stepping
        // down to a smaller pre-drawn size at height, and a clean return to Idle.
        key(&mut app, KeyCode::Space, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::Space, ButtonState::Released);
        assert!(
            visible_fx(&mut app) > 0,
            "jump takeoff must push visible player FX on the same frame"
        );
        let mut seen: Vec<PlayerAnim> = vec![app.world().resource::<Explorer>().anim.current().0];
        let mut shadow_changed_at_height = false;
        let mut landing_fx_seen = false;
        for _ in 0..80 {
            app.update();
            let (clip, _) = app.world().resource::<Explorer>().anim.current();
            if seen.last() != Some(&clip) {
                seen.push(clip);
            }
            let jump_z = app.world().resource::<Explorer>().jump_z;
            if jump_z > 7.5 {
                let current = shadow_image(&mut app);
                if current != grounded_shadow {
                    shadow_changed_at_height = true;
                }
            }
            if clip == PlayerAnim::Land && visible_fx(&mut app) > 0 {
                landing_fx_seen = true;
            }
        }
        assert!(seen.contains(&PlayerAnim::JumpTakeoff), "seen: {seen:?}");
        assert!(seen.contains(&PlayerAnim::JumpRise), "seen: {seen:?}");
        assert!(seen.contains(&PlayerAnim::JumpApex), "seen: {seen:?}");
        assert!(seen.contains(&PlayerAnim::JumpFall), "seen: {seen:?}");
        assert!(seen.contains(&PlayerAnim::Land), "seen: {seen:?}");
        assert_eq!(seen.last(), Some(&PlayerAnim::Idle), "seen: {seen:?}");
        assert!(shadow_changed_at_height, "shadow must shrink to a higher-air frame at the hop apex");
        assert!(landing_fx_seen, "landing must have visible FX on the landing frame");
        let ex = app.world().resource::<Explorer>();
        assert!(!ex.anim.is_airborne() && !ex.anim.is_landing());
        assert_eq!(ex.jump_z, 0.0);

        // Standing still spawns no ambient motes around the explorer (nothing trails the
        // player); any landed dust settles to zero and N teleports still clear player FX.
        for _ in 0..24 {
            app.update();
        }
        assert_eq!(
            visible_fx(&mut app),
            0,
            "standing still must not spawn ambient particles around the explorer"
        );
        let seed_before = app.world().resource::<SmoothWorld>().seed;
        key(&mut app, KeyCode::KeyN, ButtonState::Pressed);
        app.update();
        assert_ne!(app.world().resource::<SmoothWorld>().seed, seed_before);
        assert_eq!(visible_fx(&mut app), 0, "seed teleport must clear player FX");
        key(&mut app, KeyCode::KeyN, ButtonState::Released);
        app.update();
        assert_eq!(visible_fx(&mut app), 0, "no stale particle after the teleport frame");
    }

    #[test]
    fn space_hop_is_refused_next_to_high_walls_or_cliff_edges() {
        use terrain_smooth::{CliffField, FlatField, RampField, SideWallField};
        let cliff = CliffField {
            y_cliff: 100.0,
            height: 16.0,
            width: 2.6,
        };
        // On the plateau within probe range of the cliff: no hop.
        assert!(high_wall_or_cliff_nearby(&cliff, Px::new(0.0, 96.0)));
        assert!(high_wall_or_cliff_nearby(&cliff, Px::new(0.0, 91.5)));
        // At the base of the cliff face: still too close to a high wall.
        assert!(high_wall_or_cliff_nearby(&cliff, Px::new(0.0, 105.0)));
        // Well away from the cliff on both sides: hop allowed.
        assert!(!high_wall_or_cliff_nearby(&cliff, Px::new(0.0, 70.0)));
        assert!(!high_wall_or_cliff_nearby(&cliff, Px::new(0.0, 120.0)));

        // A vertical high wall (west-facing rise at x=20).
        let wall = SideWallField {
            x_wall: 20.0,
            height: 16.0,
            width: 2.6,
        };
        assert!(high_wall_or_cliff_nearby(&wall, Px::new(17.0, 40.0)));
        assert!(!high_wall_or_cliff_nearby(&wall, Px::new(5.0, 40.0)));

        // Flat ground, walkable ramps and rolling hills never block the hop.
        let flat = FlatField;
        assert!(!high_wall_or_cliff_nearby(&flat, Px::new(0.0, 0.0)));
        let ramp = RampField {
            slope: 0.65,
            plateau_y: 200.0,
            top: 16.0,
        };
        for y in [170.0f32, 180.0, 186.0, 190.0] {
            assert!(
                !high_wall_or_cliff_nearby(&ramp, Px::new(0.0, y)),
                "ramp at y={y} must not read as a high wall"
            );
        }
        let hills = terrain_smooth::HillField { amp: 4.3, k: 0.07 };
        for x in [0.0f32, 10.0, 25.0, 40.0] {
            assert!(!high_wall_or_cliff_nearby(&hills, Px::new(x, 15.0)));
        }
    }

    #[test]
    fn explorer_walks_and_projects_on_gentle_terrain() {
        // On flat synthetic ground the explorer moves exactly by delta and never drops.
        let flat = terrain_smooth::FlatField;
        let out = advance_explorer(&flat, Px::new(10.0, 10.0), (6.0, 0.0));
        assert!(out.drop.is_none());
        assert!((out.pos.x - 16.0).abs() < 1e-3 && (out.pos.y - 10.0).abs() < 1e-3);
        let out = advance_explorer(&flat, Px::new(10.0, 10.0), (0.0, -4.0));
        assert!(out.drop.is_none());
        assert!((out.pos.y - 6.0).abs() < 1e-3);
    }

    #[test]
    fn smooth_traversal_steers_along_tilted_cliffs_and_props_but_never_off_ledges() {
        // A cliff face angled 60° from the east axis: walking due east runs straight into
        // the steep face, while the steering fan should slide down-right along the contour.
        struct TiltedCliffField;
        impl HeightField for TiltedCliffField {
            fn height_at(&self, x: f32, y: f32) -> f32 {
                let u = (x - 20.0) * 0.5 + y * 0.866_025_4;
                let t = (u / 2.6 + 0.5).clamp(0.0, 1.0);
                16.0 * t * t * (3.0 - 2.0 * t)
            }
        }
        let cliff = TiltedCliffField;
        let cache = ChunkCache::default();
        let start = Px::new(17.0, 0.0);
        let delta = Vec2::new(2.0, 0.0);
        let direct = advance_explorer(&cliff, start, (delta.x, delta.y));
        assert!(
            (direct.pos.x - start.x).abs() < 0.05 && direct.drop.is_none(),
            "the direct east step must be clipped by the tilted face: {direct:?}"
        );
        let smooth =
            advance_explorer_smooth(&cliff, &cache, start, delta, delta.normalize(), true);
        assert!(
            smooth.drop.is_none(),
            "steering around a walkable contour must not drop"
        );
        let moved = Vec2::new(smooth.pos.x - start.x, smooth.pos.y - start.y);
        assert!(
            moved.x > 1.0,
            "steering should keep eastward progress along the angled face: {moved:?}"
        );
        assert!(
            moved.y < -0.5,
            "the fan should deflect along the contour (down-right) instead of stalling: {moved:?}"
        );
        assert!(moved.length() <= delta.length() + 1e-3);
        let max_angle = crate::smooth_terrain::locomotion::STEER_ANGLES
            .iter()
            .fold(0.0f32, |m, &a| m.max(a.abs()));
        let cos = (moved.dot(delta) / (moved.length() * delta.length())).clamp(-1.0, 1.0);
        assert!(
            cos.acos() <= max_angle + 0.02,
            "steered step must stay inside the ±32° fan: {moved:?}"
        );
        assert!(cliff.slope_at(smooth.pos.x, smooth.pos.y) < 0.5);

        // Solid props, realistic per-frame step: a collider at (0,0) just below a diagonal
        // step. The direct diagonal and y-first moves enter the expanded footprint, while
        // the x-only axis fallback stays tangential and clear — the helper must pick it
        // (the same tangent slide the old controller allowed for diagonal input). Colliders
        // are wide, expanded trunks (~4.5×2.5 px feet margin), so head-on steps cannot
        // magically clear them in one frame; steering assists clipped steps, not pathing.
        let mut cache = ChunkCache::default();
        cache.loaded.insert(
            (0, 0),
            LoadedTile {
                entity: Entity::PLACEHOLDER,
                texture: Handle::default(),
                life_textures: Vec::new(),
                colliders: vec![SolidCollider {
                    x: 0.0,
                    y: 0.0,
                    rx: 1.0,
                    ry: 1.0,
                }],
            },
        );
        let from = Px::new(0.0, -3.6);
        let step = Vec2::new(1.2, 1.2);
        let direct = advance_explorer(&terrain_smooth::FlatField, from, (step.x, step.y));
        assert!(
            solid_blocked(
                &cache,
                Vec2::new(from.x, from.y),
                Vec2::new(direct.pos.x, direct.pos.y)
            ),
            "the direct diagonal must enter the expanded prop footprint"
        );
        let out = advance_explorer_smooth(
            &terrain_smooth::FlatField,
            &cache,
            from,
            step,
            step.normalize(),
            true,
        );
        assert!(out.drop.is_none());
        let moved = Vec2::new(out.pos.x - from.x, out.pos.y - from.y);
        assert!(
            moved.x > 1.0 && moved.y.abs() < 0.05,
            "prop tangent slide should take the clear x-only axis: {moved:?}"
        );
        assert!(
            !solid_blocked(
                &cache,
                Vec2::new(from.x, from.y),
                Vec2::new(out.pos.x, out.pos.y)
            ),
            "the tangent destination must be clear of the prop"
        );

        // Drop safety: a direct step off a real cliff still returns the engine's exact
        // landing; auto-steering can never replace or avoid a requested grounded fall.
        let cliff_field = terrain_smooth::CliffField {
            y_cliff: 100.0,
            height: 22.0,
            width: 2.6,
        };
        let edge = Px::new(0.0, 93.5);
        let drop_step = Vec2::new(0.0, 6.0);
        let direct = advance_explorer(&cliff_field, edge, (drop_step.x, drop_step.y));
        let expected = direct.drop.expect("the direct step off the plateau must drop");
        let smooth = advance_explorer_smooth(
            &cliff_field,
            &cache,
            edge,
            drop_step,
            drop_step.normalize(),
            true,
        );
        assert_eq!(
            smooth.drop,
            Some(expected),
            "a direct step off a cliff must keep its exact drop landing"
        );
        // A Space hop (`allow_fall=false`) at the same ledge may not fall: it rejects the
        // drop and slides or stays on the plateau instead of dead-stopping into the cliff.
        let hop = advance_explorer_smooth(
            &cliff_field,
            &cache,
            edge,
            drop_step,
            drop_step.normalize(),
            false,
        );
        assert!(
            hop.drop.is_none(),
            "a hop must never start a cliff drop: {hop:?}"
        );
        assert!(
            cliff_field.height_at(hop.pos.x, hop.pos.y) > 15.0,
            "hop must stay on the plateau edge, landed at {hop:?} z={}",
            cliff_field.height_at(hop.pos.x, hop.pos.y)
        );
    }

    #[test]
    fn procedural_locomotion_accelerates_gaits_and_brakes_smoothly_headless() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::InputPlugin;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn key(app: &mut App, code: KeyCode, state: ButtonState) {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        app.update();

        // Hold D from rest: the first frame eases off the line (no instant 68 px/s step),
        // then velocity builds smoothly toward walk speed without per-frame jumps.
        key(&mut app, KeyCode::KeyD, ButtonState::Pressed);
        app.update();
        let (first_speed, first_x, first_clip) = {
            let ex = app.world().resource::<Explorer>();
            (ex.locomotion.speed(), ex.pos.x, ex.anim.current().0)
        };
        assert!(
            first_speed > 0.0 && first_speed < WALK_SPEED * 0.4,
            "first frame should ease off the line, got {first_speed}px/s"
        );
        assert_eq!(first_clip, PlayerAnim::Walk);
        let mut prev_x = first_x;
        for frame in 0..30 {
            app.update();
            let ex = app.world().resource::<Explorer>();
            let dx = ex.pos.x - prev_x;
            assert!(
                dx <= WALK_SPEED / 60.0 * 1.15 + 0.05,
                "frame {frame} moved discontinuously: {dx}px"
            );
            prev_x = ex.pos.x;
        }
        let (walk_speed, walk_clip, running) = {
            let ex = app.world().resource::<Explorer>();
            (ex.locomotion.speed(), ex.anim.current().0, ex.locomotion.running)
        };
        assert!(
            walk_speed > WALK_SPEED * 0.70 && walk_speed <= WALK_SPEED * 1.13,
            "walk should settle near 68 px/s (gentle slope ±), got {walk_speed}"
        );
        assert_eq!(walk_clip, PlayerAnim::Walk);
        assert!(!running, "walking never enters Run");

        // Release: momentum brakes smoothly instead of snapping to a stop, then settles
        // to zero velocity and Idle within a short time.
        key(&mut app, KeyCode::KeyD, ButtonState::Released);
        app.update();
        let glide_speed = app.world().resource::<Explorer>().locomotion.speed();
        assert!(
            glide_speed > 0.0,
            "releasing the key must brake smoothly, not stop instantly"
        );
        let mut settled = false;
        for _ in 0..40 {
            app.update();
            if app.world().resource::<Explorer>().locomotion.velocity == Vec2::ZERO {
                settled = true;
                break;
            }
        }
        assert!(settled, "braking must settle to rest within 40 frames");
        assert!(
            matches!(
                app.world().resource::<Explorer>().anim.current().0,
                PlayerAnim::Idle | PlayerAnim::IdleBlink | PlayerAnim::IdleLook
            ),
            "settled explorer must return to Idle"
        );

        // Sprint from rest: starts in Walk while speed is low, then eases into Run once
        // actual speed crosses the 86 px/s hysteresis threshold.
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
        key(&mut app, KeyCode::KeyD, ButtonState::Pressed);
        app.update();
        {
            let ex = app.world().resource::<Explorer>();
            assert_eq!(
                ex.anim.current().0,
                PlayerAnim::Walk,
                "a sprint from rest should start in Walk while speed is low"
            );
            assert!(!ex.locomotion.running);
        }
        let mut became_run = false;
        for _ in 0..30 {
            app.update();
            let ex = app.world().resource::<Explorer>();
            if ex.locomotion.running {
                assert_eq!(ex.anim.current().0, PlayerAnim::Run);
                assert!(
                    ex.locomotion.speed() >= crate::smooth_terrain::locomotion::RUN_ENTER_SPEED
                );
                became_run = true;
                break;
            }
        }
        assert!(
            became_run,
            "holding Shift+D should enter Run once speed crosses 86 px/s"
        );
        for _ in 0..12 {
            app.update();
        }
        let sprint_speed = app.world().resource::<Explorer>().locomotion.speed();
        assert!(
            sprint_speed > 86.0 && sprint_speed <= SPRINT_SPEED * 1.13,
            "sprint should approach 104 px/s (gentle slope ±), got {sprint_speed}"
        );
        key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
        key(&mut app, KeyCode::KeyD, ButtonState::Released);
        for _ in 0..60 {
            app.update();
            if app.world().resource::<Explorer>().locomotion.velocity == Vec2::ZERO {
                break;
            }
        }
        let ex = app.world().resource::<Explorer>();
        assert_eq!(ex.locomotion.velocity, Vec2::ZERO, "sprint braking must settle");
        assert!(
            matches!(
                ex.anim.current().0,
                PlayerAnim::Idle | PlayerAnim::IdleBlink | PlayerAnim::IdleLook
            )
        );
    }

    #[test]
    fn explorer_cannot_climb_a_wall_but_slides_diagonally() {
        // A west-facing wall at x = 20 rising 16 px over 2.6 px, plus a south-facing tilt.
        let wall = terrain_smooth::SideWallField {
            x_wall: 20.0,
            height: 16.0,
            width: 2.6,
        };
        // Walk due east into the wall: blocked before the steep face.
        let mut pos = Px::new(10.0, 40.0);
        for _ in 0..60 {
            let out = advance_explorer(&wall, pos, (1.5, 0.0));
            assert!(out.drop.is_none(), "no drop when walking into a wall");
            pos = out.pos;
        }
        assert!(pos.x < 19.5, "must stop before the wall face, got {pos:?}");
        // At the blocked spot, diagonal (east + north) input still slides north.
        let before = pos;
        let out = advance_explorer(&wall, pos, (1.2, -1.2));
        assert!(out.drop.is_none());
        assert!(
            (out.pos.y - before.y) < -0.5,
            "y axis should keep sliding while x is blocked: {before:?} -> {:?}",
            out.pos
        );
        // Moving away from the wall works freely.
        let at = out.pos;
        let out = advance_explorer(&wall, at, (-3.0, 0.0));
        assert!(
            (out.pos.x - (at.x - 3.0)).abs() < 0.75,
            "moved away: {at:?} -> {:?}",
            out.pos
        );
    }

    #[test]
    fn explorer_drops_off_a_cliff_and_can_move_away_afterwards() {
        let cliff = terrain_smooth::CliffField {
            y_cliff: 100.0,
            height: 16.0,
            width: 2.6,
        };
        // Plateau north of the cliff, walk south until the drop fires.
        let mut pos = Px::new(0.0, 92.0);
        let mut landing = None;
        for _ in 0..40 {
            let out = advance_explorer(&cliff, pos, (0.0, 1.2));
            pos = out.pos;
            if let Some(d) = out.drop {
                landing = Some(d);
                break;
            }
        }
        let d = landing.expect("walking off the cliff edge must drop");
        assert!(d.landing.y > 100.5, "lands at the cliff base: {:?}", d.landing);
        assert!(
            cliff.height_at(0.0, d.landing.y) < 1.0,
            "landing is on low ground"
        );
        // The cliff must block walking back north from the landing.
        let mut p2 = d.landing;
        for _ in 0..30 {
            let out = advance_explorer(&cliff, p2, (0.0, -1.2));
            assert!(out.drop.is_none());
            p2 = out.pos;
        }
        assert!(p2.y > 100.4, "cliff blocks climbing back: {p2:?}");
        // Moving away (south) works: no freeze from feet-box corners overlapping the wall.
        let before = d.landing;
        let out = advance_explorer(&cliff, before, (0.0, 4.0));
        assert!(out.drop.is_none());
        assert!(
            out.pos.y - before.y > 3.5,
            "moving away after a drop must work: {before:?} -> {:?}",
            out.pos
        );
    }

    #[test]
    fn try_step_is_substep_agnostic_on_a_cliff() {
        let cliff = terrain_smooth::CliffField {
            y_cliff: 100.0,
            height: 16.0,
            width: 2.6,
        };
        // From the low ground, no step size may climb the cliff.
        for x in [-30.0f32, -7.5, 0.0, 11.0, 40.0] {
            let mut y = 104.0f32;
            // Approach in ever smaller steps from below.
            for step in [1.5f32, 0.6, 0.2, 0.05] {
                let mut p = Px::new(x, y);
                for _ in 0..((300.0 / step) as i32) {
                    let q = Px::new(x, p.y - step);
                    if try_step(&cliff, p, q) == StepOutcome::Blocked {
                        break;
                    }
                    if cliff.height_at(q.x, q.y) > cliff.height_at(p.x, p.y) + 4.0 {
                        panic!("climbed the cliff in {step}px steps at x={x}");
                    }
                    p = q;
                    if p.y < 95.0 {
                        break;
                    }
                }
                assert!(
                    cliff.height_at(p.x, p.y) < 4.0 || p.y > 100.0,
                    "climbed above the cliff base at x={x} step={step}: {p:?} z={}",
                    cliff.height_at(p.x, p.y)
                );
            }
            let _ = &mut y;
        }
        // Sidestepping along the cliff face must not climb it either.
        let p = Px::new(-30.0, 100.0);
        let z0 = cliff.height_at(p.x, p.y);
        let mut cur = p;
        for _ in 0..120 {
            let q = Px::new(cur.x + 0.5, cur.y);
            match try_step(&cliff, cur, q) {
                StepOutcome::Blocked => {}
                StepOutcome::Walk => cur = q,
                StepOutcome::Drop { landing_px } => {
                    // Sliding down is fine; landing must be gentle ground, never higher.
                    assert!(cliff.height_at(landing_px.x, landing_px.y) <= z0 + 0.01);
                    assert!(landing_px.y > 100.0);
                    cur = landing_px;
                }
            }
            assert!(
                cliff.height_at(cur.x, cur.y) <= z0 + 4.0,
                "sidestep climbed the face at {cur:?}"
            );
        }
    }

    #[test]
    fn explorer_wades_and_swims_by_water_depth_headless() {
        use crate::smooth_terrain::swim::{SWIM_SPEED_MULT, WaterPosture};
        use crate::smooth_terrain::water_world::water_at;
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::InputPlugin;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn key(app: &mut App, code: KeyCode, state: ButtonState) {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }

        /// Nearest world point around `center` whose water depth falls in `lo..=hi`.
        fn find_water(
            terrain: &SmoothTerrain,
            center: Px,
            lo: f32,
            hi: f32,
        ) -> Px {
            for r in (0..=2400).step_by(8) {
                let n = ((r / 8).max(16)).min(160) * 4;
                for k in 0..n {
                    let a = k as f32 * std::f32::consts::TAU / n as f32;
                    let x = center.x + a.cos() * r as f32;
                    let y = center.y + a.sin() * r as f32;
                    if let Some(w) = water_at(terrain, x, y)
                        && w.depth >= lo
                        && w.depth <= hi
                    {
                        return Px::new(x, y);
                    }
                }
            }
            panic!("no water with depth in {lo}..={hi} within 2400 px of {center:?}");
        }

        fn teleport(app: &mut App, p: Px) {
            let mut ex = app.world_mut().resource_mut::<Explorer>();
            ex.reset(p);
        }

        fn main_sprite(app: &mut App) -> (Option<Rect>, Option<Color>, Handle<Image>) {
            let mut q = app
                .world_mut()
                .query_filtered::<&Sprite, With<PlayerSprite>>();
            let world = app.world();
            let spr = q.single(world).expect("one player sprite");
            (spr.rect, Some(spr.color), spr.image.clone())
        }

        fn submerged_sprite(app: &mut App) -> (Option<Rect>, bool) {
            let mut q = app
                .world_mut()
                .query_filtered::<(&Sprite, &Visibility), With<PlayerSubmergedSprite>>();
            let world = app.world();
            let (spr, vis) = q.single(world).expect("one submerged silhouette");
            (spr.rect, *vis == Visibility::Visible)
        }

        fn shadow_visible(app: &mut App) -> bool {
            let mut q = app
                .world_mut()
                .query_filtered::<&Visibility, With<PlayerShadowSprite>>();
            let world = app.world();
            *q.single(world).expect("one player shadow") == Visibility::Visible
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(app.world().resource::<Explorer>().posture, WaterPosture::Dry);

        let (spawn, knee_pt, waist_pt, deep_pt) = {
            let world = app.world().resource::<SmoothWorld>();
            let spawn = world.terrain.find_spawn();
            (
                spawn,
                find_water(&world.terrain, spawn, 0.17, 0.24),
                find_water(&world.terrain, spawn, 0.30, 0.35),
                find_water(&world.terrain, spawn, 0.62, 0.95),
            )
        };

        // ---- Knee-deep water: wading. Speed tier, depth crop, silhouette, damped hop.
        teleport(&mut app, knee_pt);
        app.update();
        let knee_depth = {
            let world = app.world().resource::<SmoothWorld>();
            water_at(&world.terrain, knee_pt.x, knee_pt.y)
                .expect("knee point is water")
                .depth
        };
        {
            let ex = app.world().resource::<Explorer>();
            assert_eq!(ex.posture, WaterPosture::Knee, "knee point depth {knee_depth}");
            assert!(ex.wading && !ex.swimming);
            assert!((ex.water_depth - knee_depth).abs() < 1e-5);
        }
        let rows = WaterPosture::Knee.wade_submerge_px(knee_depth);
        assert!(rows >= 5, "knee-deep crop should hide the shins, got {rows} rows");
        let (rect, _, _) = main_sprite(&mut app);
        let rect = rect.expect("wading crops the 20x32 cell");
        assert_eq!((rect.width(), rect.height()), (20.0, 32.0 - rows as f32));
        let (sub_rect, sub_vis) = submerged_sprite(&mut app);
        assert!(sub_vis, "submerged silhouette shows while wading");
        let sub_rect = sub_rect.expect("submerged slice rect");
        assert_eq!((sub_rect.height(), sub_rect.min.y), (rows as f32, 32.0 - rows as f32));
        assert!(!shadow_visible(&mut app), "circular contact shadow stays hidden while wading");
        {
            let ex = app.world().resource::<Explorer>();
            assert!(
                !matches!(ex.anim.current().0, PlayerAnim::Swim | PlayerAnim::SwimIdle),
                "wading must not play swim clips"
            );
        }

        // Knee-deep hop: allowed, but damped (v = 78 × 0.65).
        key(&mut app, KeyCode::Space, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::Space, ButtonState::Released);
        {
            let ex = app.world().resource::<Explorer>();
            assert!(ex.jump_z > 0.0 || ex.jump_vel > 0.0, "knee-deep hop should launch");
            assert!(ex.jump_vel < JUMP_VEL, "hop must be damped by water depth");
        }
        for _ in 0..50 {
            app.update();
        }

        // ---- Waist-deep water: still wading, but Space no longer hops.
        teleport(&mut app, waist_pt);
        app.update();
        {
            let ex = app.world().resource::<Explorer>();
            assert_eq!(ex.posture, WaterPosture::Waist);
            assert!(ex.wading && !ex.swimming);
            assert!(ex.jump_z == 0.0 && ex.jump_vel == 0.0);
        }
        key(&mut app, KeyCode::Space, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::Space, ButtonState::Released);
        {
            let ex = app.world().resource::<Explorer>();
            assert_eq!(ex.jump_z, 0.0, "waist-deep Space must not hop");
            assert_eq!(ex.jump_vel, 0.0);
        }

        // ---- Deep water: grounded swim state, swim clips, shadows hidden, no jump.
        teleport(&mut app, deep_pt);
        app.update();
        {
            let ex = app.world().resource::<Explorer>();
            assert_eq!(ex.posture, WaterPosture::Swim);
            assert!(ex.swimming && !ex.wading);
            assert!(matches!(ex.anim.current().0, PlayerAnim::SwimIdle | PlayerAnim::Swim));
        }
        // Deep water uses the head+shoulders float sheet (rows 0..15): the runtime crops
        // to `FLOAT_VISIBLE_ROWS` so row 15 sits on the water surface, and no submerged
        // leg silhouette is drawn because the float cells keep rows 16..31 transparent.
        let (rect, _, _) = main_sprite(&mut app);
        let rect = rect.expect("floating crops the 20x32 cell to the float area");
        assert_eq!(
            (rect.width(), rect.height()),
            (20.0, player_art::FLOAT_VISIBLE_ROWS as f32)
        );
        assert!(
            !submerged_sprite(&mut app).1,
            "float sheet has no submerged leg silhouette"
        );
        assert!(!shadow_visible(&mut app), "ground contact shadow hides while swimming");

        key(&mut app, KeyCode::Space, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::Space, ButtonState::Released);
        {
            let ex = app.world().resource::<Explorer>();
            assert_eq!(ex.jump_z, 0.0, "swimming Space must not hop");
            assert_eq!(ex.jump_vel, 0.0);
            assert!(matches!(ex.anim.current().0, PlayerAnim::SwimIdle | PlayerAnim::Swim));
        }

        // A hop that lands in deep water goes straight to swimming (no Land squash).
        {
            let mut ex = app.world_mut().resource_mut::<Explorer>();
            ex.jump_z = 4.0;
            ex.jump_vel = -200.0;
        }
        for _ in 0..4 {
            app.update();
        }
        {
            let ex = app.world().resource::<Explorer>();
            assert!(ex.swimming, "deep-water touchdown should swim");
            assert_eq!(ex.jump_z, 0.0);
            assert!(
                matches!(ex.anim.current().0, PlayerAnim::SwimIdle | PlayerAnim::Swim),
                "deep-water touchdown must not play a Land clip, got {:?}",
                ex.anim.current()
            );
        }

        // Swim east for 20 frames: Swim clip, ~68 × 0.68 px/s, still swimming.
        let before = app.world().resource::<Explorer>().pos;
        key(&mut app, KeyCode::KeyD, ButtonState::Pressed);
        let mut saw_swim_clip = false;
        let mut swim_frames = std::collections::BTreeSet::new();
        for _ in 0..20 {
            app.update();
            let ex = app.world().resource::<Explorer>();
            if ex.anim.current().0 == PlayerAnim::Swim {
                saw_swim_clip = true;
                swim_frames.insert(ex.anim.current().1);
            }
        }
        key(&mut app, KeyCode::KeyD, ButtonState::Released);
        app.update();
        for _ in 0..30 {
            app.update();
        }
        {
            let ex = app.world().resource::<Explorer>();
            assert!(saw_swim_clip, "holding a direction while swimming plays the Swim clip");
            assert!(swim_frames.len() >= 2, "Swim animates through several frames: {swim_frames:?}");
            assert!(ex.swimming, "still swimming after moving east 15 px");
            let dist = ((ex.pos.x - before.x).powi(2) + (ex.pos.y - before.y).powi(2)).sqrt();
            let expected = WALK_SPEED * SWIM_SPEED_MULT * 0.016 * 20.0;
            assert!(
                (dist - expected).abs() < expected * 0.35,
                "swim speed: moved {dist:.2}px in 20 frames, expected ~{expected:.2}px"
            );
            assert!(matches!(ex.anim.current().0, PlayerAnim::SwimIdle), "stopping treads water");
        }
        {
            let (rect, _, _) = main_sprite(&mut app);
            let rect = rect.expect("treading keeps the float waterline crop");
            assert_eq!(
                (rect.width(), rect.height()),
                (20.0, player_art::FLOAT_VISIBLE_ROWS as f32)
            );
            assert!(!submerged_sprite(&mut app).1);
            assert!(!shadow_visible(&mut app));
        }

        // ---- Back on dry land: everything restores.
        teleport(&mut app, spawn);
        app.update();
        {
            let ex = app.world().resource::<Explorer>();
            assert_eq!(ex.posture, WaterPosture::Dry);
            assert!(!ex.swimming && !ex.wading);
            assert_eq!(ex.water_depth, 0.0);
            assert!(matches!(ex.anim.current().0, PlayerAnim::Idle | PlayerAnim::IdleBlink | PlayerAnim::IdleLook));
        }
        assert!(main_sprite(&mut app).0.is_none());
        assert!(!submerged_sprite(&mut app).1);
        assert!(!shadow_visible(&mut app), "circular contact shadow stays hidden on dry land");
    }

    #[test]
    fn seed_entry_and_random_worlds_work_headless() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::InputPlugin;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn key(app: &mut App, code: KeyCode, state: ButtonState) {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        fn tap(app: &mut App, code: KeyCode) {
            key(app, code, ButtonState::Pressed);
            app.update();
            key(app, code, ButtonState::Released);
            app.update();
        }
        fn digit_key(c: char) -> KeyCode {
            match c {
                '0' => KeyCode::Digit0,
                '1' => KeyCode::Digit1,
                '2' => KeyCode::Digit2,
                '3' => KeyCode::Digit3,
                '4' => KeyCode::Digit4,
                '5' => KeyCode::Digit5,
                '6' => KeyCode::Digit6,
                '7' => KeyCode::Digit7,
                '8' => KeyCode::Digit8,
                '9' => KeyCode::Digit9,
                _ => unreachable!("not a digit"),
            }
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        app.update();

        assert_eq!(app.world().resource::<SmoothWorld>().seed, SEEDS[0]);

        // G opens the prompt; it owns the keyboard, so D and N neither move nor reseed.
        tap(&mut app, KeyCode::KeyC);
        assert!(app.world().resource::<SeedPrompt>().open);
        let pos = app.world().resource::<Explorer>().pos;
        key(&mut app, KeyCode::KeyD, ButtonState::Pressed);
        app.update();
        tap(&mut app, KeyCode::KeyN);
        key(&mut app, KeyCode::KeyD, ButtonState::Released);
        app.update();
        assert_eq!(
            app.world().resource::<SmoothWorld>().seed,
            SEEDS[0],
            "N must be swallowed while typing a seed"
        );
        assert_eq!(
            app.world().resource::<Explorer>().pos,
            pos,
            "movement keys must not steer while typing a seed"
        );

        // Type 1338, Backspace, 7 → 1337; Enter loads that seed.
        for code in [KeyCode::Digit1, KeyCode::Digit3, KeyCode::Digit3, KeyCode::Digit8] {
            tap(&mut app, code);
        }
        assert_eq!(app.world().resource::<SeedPrompt>().input, "1338");
        tap(&mut app, KeyCode::Backspace);
        assert_eq!(app.world().resource::<SeedPrompt>().input, "133");
        tap(&mut app, KeyCode::Digit7);
        tap(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<SeedPrompt>().open);
        assert_eq!(app.world().resource::<SmoothWorld>().seed, 1337);
        assert_eq!(app.world().resource::<SmoothWorld>().seed_index, 2);
        assert!(app.world().resource::<ChunkCache>().len() >= 8, "tiles rebuilt for typed seed");
        {
            let ex = app.world().resource::<Explorer>();
            assert!(app
                .world()
                .resource::<SmoothWorld>()
                .terrain
                .gentle_ground_at(ex.pos.x, ex.pos.y, 0.5)
                .is_some());
        }

        // The largest u64 seed (20 digits) is a valid world.
        tap(&mut app, KeyCode::KeyC);
        for ch in "18446744073709551615".chars() {
            tap(&mut app, digit_key(ch));
        }
        tap(&mut app, KeyCode::Enter);
        assert!(!app.world().resource::<SeedPrompt>().open);
        assert_eq!(app.world().resource::<SmoothWorld>().seed, u64::MAX);

        // A 20-digit number above u64::MAX is rejected; the prompt stays open.
        tap(&mut app, KeyCode::KeyC);
        for ch in "99999999999999999999".chars() {
            tap(&mut app, digit_key(ch));
        }
        let before = app.world().resource::<SmoothWorld>().seed;
        tap(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SeedPrompt>().open);
        assert_eq!(app.world().resource::<SmoothWorld>().seed, before);
        assert!(app.world().resource::<SeedPrompt>().message.contains("too large"));
        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<SeedPrompt>().open);
        assert_eq!(app.world().resource::<SmoothWorld>().seed, before);

        // Empty Enter is rejected too; Esc still closes.
        tap(&mut app, KeyCode::KeyC);
        tap(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SeedPrompt>().open);
        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().resource::<SeedPrompt>().open);

        // R jumps to a fresh random u64 world (different from the current one).
        let before = app.world().resource::<SmoothWorld>().seed;
        tap(&mut app, KeyCode::KeyR);
        let after = app.world().resource::<SmoothWorld>().seed;
        assert_ne!(after, before, "R must change the world");
        assert!(!app.world().resource::<SeedPrompt>().open);
        assert!(app.world().resource::<ChunkCache>().len() >= 8, "tiles rebuilt for random seed");
    }

    #[test]
    fn streams_tiles_across_a_macro_region_seam_headless() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<SmoothWorld>().terrain.cached_region_count(),
            0,
            "startup only builds the origin region"
        );

        // Stand 30 px west of the origin region's east seam. Tiles streamed around the
        // explorer need hydrology from both regions (the right-hand tiles are in region (1,0)).
        let seam = terrain_smooth::WORLD_HALF;
        let far = Px::new(seam - 30.0, 0.0);
        let far_screen = {
            let world = app.world().resource::<SmoothWorld>();
            Vec2::new(far.x, world.terrain.ground_screen_y(far.x, far.y))
        };
        app.world_mut().resource_mut::<Explorer>().reset(far);
        app.world_mut().resource_mut::<CameraRig>().snap_to(far_screen);
        for _ in 0..30 {
            app.update();
            let tiles = app.world().resource::<ChunkCache>().len();
            if tiles >= 8 && app.world().resource::<SmoothWorld>().terrain.cached_region_count() >= 1 {
                break;
            }
        }

        let world = app.world().resource::<SmoothWorld>();
        assert!(
            world.terrain.cached_region_count() >= 1,
            "streaming across the seam must build the neighbour region on demand"
        );
        assert!(world.terrain.cached_region_count() <= 16, "region cache stays bounded");
        let tiles = app.world().resource::<ChunkCache>().len();
        assert!(
            (8..=40).contains(&tiles),
            "tile cache out of bounds after crossing a seam: {tiles}"
        );
        // The explorer never fell through the seam: it is still on valid ocean floor.
        let ex = app.world().resource::<Explorer>();
        let z = world.terrain.height_at(ex.pos.x, ex.pos.y);
        assert!(z.is_finite() && (0.0..=terrain_smooth::MAX_Z).contains(&z));
        let here = terrain_smooth::region_of(ex.pos.x, ex.pos.y);
        let east = terrain_smooth::region_of(seam + 30.0, 0.0);
        assert_ne!(here, east);
    }

    #[test]
    fn explorer_drifts_with_river_current_but_never_on_dry_land_headless() {
        use crate::smooth_terrain::water_world::water_at;
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn find_current(terrain: &SmoothTerrain, center: Px) -> (Px, [f32; 2], f32, f32) {
            for r in (0..=1800).step_by(16) {
                let n = ((r / 8).max(32)).min(160) * 2;
                for k in 0..n {
                    let a = k as f32 * std::f32::consts::TAU / n as f32;
                    let x = center.x + a.cos() * r as f32;
                    let y = center.y + a.sin() * r as f32;
                    if let Some(w) = water_at(terrain, x, y)
                        && w.speed > 0.35
                        && w.depth > 0.15
                    {
                        return (Px::new(x, y), [w.fx, w.fy], w.speed, w.depth);
                    }
                }
            }
            panic!("no flowing water within 1800 px of {center:?}");
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        app.update();
        for _ in 0..3 {
            app.update();
        }

        // Dry ground: no input for 20 frames never moves the explorer.
        let dry_start = app.world().resource::<Explorer>().pos;
        for _ in 0..20 {
            app.update();
        }
        let dry_pos = app.world().resource::<Explorer>().pos;
        assert!(
            (dry_pos.x - dry_start.x).powi(2) + (dry_pos.y - dry_start.y).powi(2) < 1e-6,
            "dry land must never drift: {dry_start:?} -> {dry_pos:?}"
        );

        // Flowing water: no input still pushes the grounded explorer downstream.
        let (drift_pt, flow, flow_speed, flow_depth) = {
            let world = app.world().resource::<SmoothWorld>();
            find_current(&world.terrain, world.terrain.find_spawn())
        };
        {
            let mut ex = app.world_mut().resource_mut::<Explorer>();
            ex.reset(drift_pt);
        }
        app.update();
        let start = app.world().resource::<Explorer>().pos;
        let posture = app.world().resource::<Explorer>().posture;
        for _ in 0..30 {
            app.update();
        }
        let ex = app.world().resource::<Explorer>();
        let dx = ex.pos.x - start.x;
        let dy = ex.pos.y - start.y;
        let moved = (dx * dx + dy * dy).sqrt();
        let expected = 34.0 * flow_speed * ex.posture.current_factor(flow_depth) * 0.016 * 30.0;
        assert!(
            moved > (expected * 0.35).min(0.8),
            "current should carry the explorer (depth {flow_depth:.2}, speed {flow_speed:.2}, posture {posture:?}, moved {moved:.2}px, expected ~{expected:.2}px)"
        );
        // The terrain mover may deflect the drift around rocks/banks, so only require a
        // clear downstream component (most of the motion follows the flow direction).
        let dot = (dx * flow[0] + dy * flow[1]) / moved.max(1e-5);
        assert!(
            dot > 0.5,
            "drift should follow the flow direction (dot {dot:.2}, flow {flow:?}, moved {dx:.2},{dy:.2})"
        );
        // The drift itself is movement: the explorer animates it (Swim while swimming).
        assert!(ex.moving, "current drift counts as movement for the animator");
    }

    #[test]
    fn player_and_props_depth_test_against_the_terrain_occlusion_view() {
        use crate::smooth_terrain::occlusion::{
            PlayerOcclusionMaterial, PlayerOcclusionMats, TERRAIN_OCCLUSION_BIAS_PX,
        };
        use crate::smooth_terrain::shader_fx::{FoliageMaterial, PlayerShadowEmitter, PropFx};
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::sprite_render::SpriteMaterial;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(SmoothTerrainPlugin);
        for _ in 0..4 {
            app.update();
        }

        // Every explorer sprite layer (body, submerged silhouette, contact shadow) is
        // rendered through the terrain occlusion material extension.
        let sprite_mat_count = {
            let world = app.world_mut();
            world
                .query::<&SpriteMaterial<PlayerOcclusionMaterial>>()
                .iter(world)
                .count()
        };
        assert_eq!(
            sprite_mat_count, 3,
            "body, submerged silhouette and contact shadow must all be depth-tested"
        );

        // The shared player materials track the relief view rect, view texture and pose.
        let (view_rect, view_tex, gy, gz) = {
            let relief = app.world().resource::<TerrainRelief>();
            let ex = app.world().resource::<Explorer>();
            let world = app.world().resource::<SmoothWorld>();
            (
                relief.view_rect(),
                relief.view_tex(),
                ex.pos.y,
                world.terrain.height_at(ex.pos.x, ex.pos.y),
            )
        };
        let view_tex = view_tex.expect("relief elevation view exists");
        {
            let mats_res = app.world().resource::<PlayerOcclusionMats>();
            let assets = app.world().resource::<Assets<PlayerOcclusionMaterial>>();
            let body = assets.get(&mats_res.body).expect("body occlusion material");
            let shadow = assets.get(&mats_res.shadow).expect("shadow occlusion material");
            assert_eq!(body.uniforms.view_rect, view_rect);
            assert_eq!(shadow.uniforms.view_rect, view_rect);
            assert_eq!(
                body.uniforms.anchor,
                Vec4::new(gy, TERRAIN_OCCLUSION_BIAS_PX, 1.0, 0.0),
                "body is a vertical billboard anchored at the explorer's world row"
            );
            assert_eq!(
                body.uniforms.ground,
                Vec4::new(gz, 0.0, 0.0, 0.0),
                "billboard rows below the feet clamp to the ground elevation"
            );
            assert_eq!(
                shadow.uniforms.anchor,
                Vec4::new(gz, TERRAIN_OCCLUSION_BIAS_PX, 1.0, 1.0),
                "contact shadow is a flat decal at the ground elevation"
            );
            assert_eq!(shadow.uniforms.ground.x, gz);
            assert_eq!(body.occlusion_tex, view_tex);
            assert_eq!(shadow.occlusion_tex, view_tex);
        }

        // On-screen prop foliage materials carry the same view rect + their own base row.
        let (origin_x, origin_y, view_w, view_h) = {
            let relief = app.world().resource::<TerrainRelief>();
            let (ox, oy) = relief.view_origin();
            let (w, h) = relief.view_dims();
            (ox as f32, oy as f32, w as f32, h as f32)
        };
        let in_view_prop = {
            let world = app.world_mut();
            let mut q = world.query::<&PropFx>();
            q.iter(world)
                .find(|p| {
                    p.layer < 0.5
                        && p.foot_x >= origin_x
                        && p.foot_x < origin_x + view_w
                        && p.foot_screen_y >= origin_y
                        && p.foot_screen_y < origin_y + view_h
                })
                .map(|p| {
                    (
                        p.foliage_mat.clone(),
                        p.base_world_y,
                        p.foot_x,
                        p.foot_screen_y,
                        p.shadow_entity.expect("back layer shadow emitter"),
                    )
                })
                .expect("an on-screen prop")
        };
        let (prop_mat, prop_base_y, prop_x, prop_screen_y, prop_shadow_entity) = in_view_prop;
        {
            let mats = app.world().resource::<Assets<FoliageMaterial>>();
            let mat = mats.get(&prop_mat).expect("prop foliage material");
            assert_eq!(mat.uniforms.occlusion_view, view_rect);
            assert_eq!(mat.uniforms.occlusion_params.x, prop_base_y);
            assert_eq!(mat.uniforms.occlusion_params.y, TERRAIN_OCCLUSION_BIAS_PX);
            assert_eq!(mat.uniforms.occlusion_params.z, 1.0);
            assert_eq!(mat.occlusion_tex, view_tex);
        }

        // Foot point of the explorer in snapped view coordinates (same rounding as
        // `sync_visuals`).
        let cam = app.world().resource::<CameraRig>().snapped;
        let ex_x = app.world().resource::<Explorer>().pos.x;
        let px_x = cam.0 + (ex_x - cam.0).round();
        let px_ground_sy = cam.1 + ((gy - gz) - cam.1).round();
        let feet_px = (px_x as i32, px_ground_sy as i32);
        assert!(!app.world().resource::<TerrainRelief>().occludes_screen(px_x, px_ground_sy, gz));

        // Paint a tall mountain surface into the relief tile at the explorer's feet (what a
        // closer ridge would have baked there), bump the revision and switch the visual
        // relief overlay off: occlusion must still update and hide the shadow emitter.
        let (tx, ty) = (
            feet_px.0.div_euclid(TILE_PX),
            feet_px.1.div_euclid(TILE_PX),
        );
        let mut tile = {
            let relief = app.world().resource::<TerrainRelief>();
            relief
                .tiles
                .get(&(tx, ty))
                .cloned()
                .expect("explorer's relief tile is loaded")
        };
        for px in tile.chunks_exact_mut(4) {
            px[0] = 255;
        }
        app.world_mut().resource_mut::<TerrainRelief>().insert_tile(tx, ty, tile);
        app.world_mut().resource_mut::<ReliefConfig>().enabled = false;
        for _ in 0..3 {
            app.update();
        }
        assert!(
            app.world().resource::<TerrainRelief>().occludes_screen(px_x, px_ground_sy, gz),
            "fake mountain in front must occlude the explorer's feet row"
        );
        {
            let world = app.world_mut();
            let mut q = world.query_filtered::<&Visibility, With<PlayerShadowEmitter>>();
            let vis = *q.single(world).expect("player shadow emitter");
            assert_eq!(vis, Visibility::Hidden, "shadow emitter hidden behind the ridge");

            let mut vis_q = world.query::<&Visibility>();
            // The chosen prop may sit in a different tile; only assert when its base pixel
            // was covered by the overwritten tile.
            let ptx = (prop_x.floor() as i32).div_euclid(TILE_PX);
            let pty = (prop_screen_y.floor() as i32).div_euclid(TILE_PX);
            if (ptx, pty) == (tx, ty) {
                let vis = *vis_q.get(world, prop_shadow_entity).expect("prop shadow emitter");
                assert_eq!(vis, Visibility::Hidden, "buried prop's shadow emitter hidden");
            }
        }
        // The elevation view texture was recomposited even with the relief overlay off.
        {
            let relief = app.world().resource::<TerrainRelief>();
            let images = app.world().resource::<Assets<Image>>();
            let img = images.get(&view_tex).expect("elevation view image");
            let (ox, oy) = relief.view_origin();
            let (w, h) = relief.view_dims();
            let lx = (feet_px.0 - ox) as usize;
            let ly = (feet_px.1 - oy) as usize;
            assert!(lx < w as usize && ly < h as usize, "feet pixel inside the view rect");
            let off = (ly * w as usize + lx) * 4;
            assert_eq!(
                img.data.as_ref().expect("image data")[off],
                255,
                "occlusion view must stay live while visual relief is toggled off"
            );
        }
    }

    #[test]
    fn tree_canopy_split_rides_the_dark_groove() {
        // Synthetic 40x60 tree: opaque canopy from y=0..50 with a dark groove row at y=24,
        // bright green elsewhere, transparent below the base line; base rows 10 px.
        let (w, h) = (40usize, 60usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..50 {
            for x in 0..w {
                let off = (y * w + x) * 4;
                let dark = y == 24;
                px[off] = if dark { 20 } else { 90 };
                px[off + 1] = if dark { 30 } else { 150 };
                px[off + 2] = if dark { 20 } else { 80 };
                px[off + 3] = 255;
            }
        }
        let split = tree_canopy_split_y(w as u32, h as u32, 10, &px).expect("split row");
        assert_eq!(split as usize, 24, "cut must land on the dark canopy groove");
        // Tiny or fully transparent sprites stay single-layer.
        assert!(tree_canopy_split_y(8, 8, 0, &vec![0u8; 8 * 8 * 4]).is_none());
        assert!(tree_canopy_split_y(w as u32, h as u32, 10, &vec![0u8; w * h * 4]).is_none());
    }
}
