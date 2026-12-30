//! Open-world campfires: deterministic placement, layered flame animation, rising embers
//! and warm firelight.
//!
//! **What the player sees.** Every dry, gently sloping spot of the endless world has a
//! chance to host a campfire, streamed deterministically from world cells around the
//! camera (plus one starter hearth near the seed's spawn). Each fire is a stacked set of
//! pixel-crisp sprites from Pixel Crawler's bonfire sheets: animated coal bed, two
//! out-of-phase side licks, a main flame, a low-alpha smoke wisp, and (for the big fires)
//! embers that drift up and away on the live weather wind. When the night tint darkens the
//! world, a duplicate flame layer above the tint keeps the fire itself vivid while the
//! additive atmosphere pass adds a warm, Bayer-dithered ground pool and a tiny HDR core
//! that blooms on the HDR camera. Nearby props receive a warm point-light bounce, and the
//! whole stack dims when rain or snow is falling.
//!
//! **Architecture.** Pure placement math (`fire_site_in_cell`, `ember_pose`,
//! `fire_flicker`) lives beside the Bevy adapter so it can be unit-tested without a
//! renderer; the art itself is in [`super::fire_art`]. The runtime adapter is one system
//! in `SmoothSet::Sync` (so lighting resources are ready before `shader_fx`'s
//! `sync_atmosphere_fx` / `sync_prop_shaders` run after the set). It pools 8 fire roots ×
//! 5 layers + 3 night overlays + 6 embers each, so streaming never spawns or despawns
//! entities during play.

use std::collections::HashMap;

use bevy::asset::{AssetApp, RenderAssetUsages};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::window::PrimaryWindow;

use terrain_smooth::{
    Biome, MAX_Z, PropKind, Sample, SmoothTerrain, TILE_PX, biome_weights_coupled, hash3,
    height_of, is_water, slope_mag_of,
};

use super::fire_art::{
    CELL_W, EMBER_GOLD, EMBER_HOT, FLAME_RAMP, FireBaseKind, FireLayerRole, FireSheet, SHEET_W,
    frame_index, layer_plan, sheet_pixels,
};
use super::runtime::{CameraRig, SORT_Z_PER_PX, SPRITE_Z_BASE, SmoothSet, SmoothWorld};
use super::shader_fx::view_metrics;
use super::weather::WeatherSystem;
use crate::sky_pass::SkyState;

/// World-space placement cell (px). With [`FIRE_CHANCE`] and terrain filtering this yields
/// roughly 1–2 visible fires in a 480×270 view at default zoom.
pub const FIRE_CELL_PX: f32 = 288.0;
/// Chance that a placement cell even tries to place a fire (before terrain filtering).
pub const FIRE_CHANCE: f32 = 0.55;
/// Pooled campfire sites (the most that can be active at once). Sized for the widest zoom
/// (0.5× shows 960×540 world px → ≤ ~14 cells try, ≤ ~14 regular fires + the starter).
pub const FIRE_MAX_SITES: usize = 24;
/// Ember sprites cycled per active campfire.
pub const FIRE_EMBERS_PER_FIRE: usize = 6;
/// Ember layers sit above the night tint and precipitation, below the weather flash.
const FIRE_EMBER_Z: f32 = 5.24;
/// Duplicate flame layers sit above night tint + weather flash, below the atmosphere passes.
const FIRE_NIGHT_OVERLAY_Z: f32 = 5.4;
/// Cells loaded around the visible rectangle before a site's projected position is checked.
pub const FIRE_MARGIN_PX: f32 = 64.0;
/// Screen-space pads (px) beyond the visible rect kept alive for fire lighting: the
/// additive pool reaches 44 px and prop bounce reaches 92 px, so a fire whose base is still
/// just off-screen must remain collected / lit.
pub const FIRE_LIGHT_PAD_X: f32 = 92.0;
pub const FIRE_LIGHT_PAD_Y: f32 = 96.0;

const FIRE_CELL_SALT: i32 = 0x4649_5245;
const FIRE_STYLE_SALT: i32 = 0x4653_5459;
const FIRE_EMBER_SALT: i32 = 0x454d_4245;
const STARTER_STYLE_SALT: i32 = 0x5354_4152;

// ============================================================================
// Pure placement / timing / ember core
// ============================================================================

/// One deterministic campfire site on the heightfield.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireSite {
    /// World placement cell (or a sentinel for the starter hearth).
    pub cell: (i32, i32),
    pub x: f32,
    pub wy: f32,
    /// Ground height in px.
    pub z: f32,
    /// Projected screen base row (`wy − z`).
    pub screen_y: f32,
    /// Implied view depth (`wy + z`) for y-sorting against props / the explorer.
    pub sort_depth: f32,
    pub base: FireBaseKind,
    pub large: bool,
    /// 0..1 animation / flicker phase seed.
    pub seed: f32,
    /// Stable per-site hash (also seeds ember lanes).
    pub hash: u64,
}

impl FireSite {
    /// Height above the ground of the firelight centre / ember start band.
    #[inline]
    pub fn flame_center_up(&self) -> f32 {
        if self.large {
            17.0
        } else if self.base == FireBaseKind::EmberPile {
            8.0
        } else {
            12.0
        }
    }
}

#[inline]
fn roll16(h: u64, shift: u32) -> f32 {
    (((h >> shift) & 0xFFFF) as f32) * (1.0 / 65_536.0)
}

/// Validate a campfire footprint: dry inland ground, gentle slope and a stable 21×21 px
/// base pad (no cliff lip or bank under the sprite).
fn valid_fire_ground(terrain: &SmoothTerrain, x: f32, wy: f32) -> Option<(Sample, f32)> {
    let s = terrain.sample_at(x, wy);
    if is_water(Biome::EmeraldMeadow, &s) || s.coast > -0.085 || s.river < 1.28 {
        return None;
    }
    if slope_mag_of(&s) > 1.15 {
        return None;
    }
    let z = height_of(&s);
    for (dx, dy) in [(-10.0, 0.0), (10.0, 0.0), (0.0, -10.0), (0.0, 10.0)] {
        if (terrain.height_at(x + dx, wy + dy) - z).abs() > 5.0 {
            return None;
        }
    }
    Some((s, z))
}

fn pick_fire_base(weights: &[f32; Biome::COUNT], style_roll: f32) -> FireBaseKind {
    let mut w_ring = 0.0f32;
    let mut w_mound = 0.16f32;
    let w_pile = 0.12f32;
    for (i, b) in Biome::ALL.iter().enumerate() {
        let w = weights[i];
        match b {
            Biome::EmeraldMeadow | Biome::AutumnWoodland | Biome::SunlitSavanna => {
                w_ring += w * 0.70;
            }
            Biome::BorealTaiga
            | Biome::SnowyAlpine
            | Biome::HighlandRock
            | Biome::GloamfenMarsh
            | Biome::Rainforest => {
                w_mound += w * 0.55;
            }
            Biome::SunbakedDesert => {
                w_ring += w * 0.20;
                w_mound += w * 0.35;
            }
        }
    }
    let total = (w_ring + w_mound + w_pile).max(0.0001);
    let pick = style_roll.clamp(0.0, 0.9999) * total;
    if pick < w_ring {
        FireBaseKind::StoneRing
    } else if pick < w_ring + w_mound {
        FireBaseKind::RockMound
    } else {
        FireBaseKind::EmberPile
    }
}

fn build_fire_site(
    terrain: &SmoothTerrain,
    cell: (i32, i32),
    x: f32,
    wy: f32,
    style_roll: f32,
    size_roll: f32,
    seed_phase: f32,
    hash: u64,
) -> Option<FireSite> {
    let (s, z) = valid_fire_ground(terrain, x, wy)?;
    let (t, m) = terrain.climate_point(x, wy);
    let weights = biome_weights_coupled(t, m, s.elev, 0.35, s.water_table);
    let base = pick_fire_base(&weights, style_roll);
    let large = base.allows_large() && size_roll < 0.58;
    Some(FireSite {
        cell,
        x,
        wy,
        z,
        screen_y: wy - z,
        sort_depth: wy + z,
        base,
        large,
        seed: seed_phase,
        hash,
    })
}

/// Deterministic campfire placement for one world cell (cell size [`FIRE_CELL_PX`]).
/// Returns `None` for an empty cell or ground that fails the dry / gentle / stable check.
pub fn fire_site_in_cell(terrain: &SmoothTerrain, cx: i32, cy: i32) -> Option<FireSite> {
    let seed = terrain.seed();
    let h = hash3(seed, cx, cy, FIRE_CELL_SALT);
    if roll16(h, 0) >= FIRE_CHANCE {
        return None;
    }
    let margin = 36.0;
    let span = FIRE_CELL_PX - margin * 2.0;
    let x = ((cx as f32) * FIRE_CELL_PX + margin + roll16(h, 16) * span).round();
    let wy = ((cy as f32) * FIRE_CELL_PX + margin + roll16(h, 32) * span).round();
    let hs = hash3(seed, cx, cy, FIRE_STYLE_SALT);
    build_fire_site(
        terrain,
        (cx, cy),
        x,
        wy,
        roll16(hs, 0),
        roll16(hs, 16),
        roll16(hs, 32),
        h ^ hs.rotate_left(17),
    )
}

/// A guaranteed starter hearth on a stable dry ring around the seed's spawn, so every new
/// world opens with a fire in sight. Regular cell fires suppress it when one is already
/// nearby; it is never duplicated.
pub fn starter_fire_site(terrain: &SmoothTerrain) -> Option<FireSite> {
    let spawn = terrain.find_spawn();
    let seed = terrain.seed();
    let mut ring = 0usize;
    for radius in [58.0f32, 82.0, 106.0] {
        for step in 0..10 {
            let angle = (step as f32 / 10.0) * std::f32::consts::TAU + ring as f32 * 0.41;
            let x = (spawn.x + radius * angle.cos()).round();
            let wy = (spawn.y + radius * angle.sin()).round();
            let hs = hash3(seed, x as i32, wy as i32, STARTER_STYLE_SALT);
            let style_roll = roll16(hs, 0);
            if let Some(site) = build_fire_site(
                terrain,
                (i32::MIN, 0),
                x,
                wy,
                style_roll,
                0.0, // starter hearth always takes the large flame when its base allows it
                roll16(hs, 16),
                hs,
            ) {
                return Some(site);
            }
        }
        ring += 1;
    }
    None
}

/// Deterministic cache of per-cell placement results + the seed's starter hearth. Terrain
/// sampling only happens the first time a cell enters view (and once per seed for the
/// starter), never every frame.
#[derive(Resource, Default)]
pub struct FireSiteCache {
    seed: u64,
    initialized: bool,
    hearth: Option<FireSite>,
    cells: HashMap<(i32, i32), Option<FireSite>>,
}

impl FireSiteCache {
    fn ensure_seed(&mut self, terrain: &SmoothTerrain) {
        if self.initialized && self.seed == terrain.seed() {
            return;
        }
        self.seed = terrain.seed();
        self.initialized = true;
        self.cells.clear();
        // Resolve the starter hearth once per seed: if a regular cell fire sits within 76 px
        // of it, the regular fire wins and the starter is dropped everywhere (collect and
        // sites_for_tile then agree on which fires exist, independent of view or tile).
        // 76 px < FIRE_CELL_PX, so checking the 3×3 cells around the starter covers every
        // candidate that could suppress it.
        let mut hearth = starter_fire_site(terrain);
        if let Some(h) = hearth {
            let cx = (h.x / FIRE_CELL_PX).floor() as i32;
            let cy = (h.wy / FIRE_CELL_PX).floor() as i32;
            'suppress: for dy in -1..=1 {
                for dx in -1..=1 {
                    let key = (cx + dx, cy + dy);
                    let site = if let Some(cached) = self.cells.get(&key) {
                        *cached
                    } else {
                        let s = fire_site_in_cell(terrain, key.0, key.1);
                        self.cells.insert(key, s);
                        s
                    };
                    if let Some(r) = site
                        && (r.x - h.x).powi(2) + (r.screen_y - h.screen_y).powi(2)
                            < 76.0 * 76.0
                    {
                        hearth = None;
                        break 'suppress;
                    }
                }
            }
        }
        self.hearth = hearth;
    }

    /// Collect visible fire sites around the view rect (`focus` is the pixel-snapped camera
    /// centre in screen space, y down). Output order is deterministic: the starter hearth
    /// first (when visible and not shadowed by a regular fire), then cells row-major.
    pub fn collect(
        &mut self,
        terrain: &SmoothTerrain,
        focus: Vec2,
        half_w: f32,
        half_h: f32,
        margin: f32,
        out: &mut Vec<FireSite>,
    ) {
        self.ensure_seed(terrain);
        out.clear();
        let cell = FIRE_CELL_PX;
        // Keep light-emitting fires alive a little outside the view (pool 44 px, prop bounce
        // 92 px) so a pool / warm bounce never pops at the screen edge.
        let x_pad = FIRE_LIGHT_PAD_X.max(margin);
        let y_pad = FIRE_LIGHT_PAD_Y.max(margin);
        let x_lo = focus.x - half_w - x_pad;
        let x_hi = focus.x + half_w + x_pad;
        let sy_lo = focus.y - half_h - y_pad;
        let sy_hi = focus.y + half_h + y_pad;
        let cx0 = (x_lo / cell).floor() as i32;
        let cx1 = (x_hi / cell).floor() as i32;
        // A site at screen row sy has world y = sy + z (z ≤ MAX_Z).
        let cy0 = (sy_lo / cell).floor() as i32;
        let cy1 = ((sy_hi + MAX_Z as f32) / cell).floor() as i32;
        let in_view = |s: &FireSite| {
            s.x >= x_lo && s.x <= x_hi && s.screen_y >= sy_lo && s.screen_y <= sy_hi
        };
        let mut regular: Vec<FireSite> = Vec::new();
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let site = if let Some(cached) = self.cells.get(&(cx, cy)) {
                    *cached
                } else {
                    let s = fire_site_in_cell(terrain, cx, cy);
                    self.cells.insert((cx, cy), s);
                    s
                };
                if let Some(s) = site
                    && in_view(&s)
                    && !regular.iter().any(|r| r.cell == s.cell)
                {
                    regular.push(s);
                }
            }
        }
        if let Some(h) = self.hearth
            && in_view(&h)
        {
            out.push(h);
        }
        out.extend(regular);
    }

    /// Number of placement cells evaluated for the current seed (tests / diagnostics).
    pub fn cached_cells(&self) -> usize {
        self.cells.len()
    }

    /// Collect every fire whose footprint could touch a scatter prop owned by screen tile
    /// `(tx, ty)` (plus the seed's starter hearth). Used by the tile loader to clear
    /// bushes/rocks/tree trunks out of a campfire clearing so fires never grow inside a
    /// prop; results come from the same per-seed cell cache, so streaming pays for cell
    /// evaluation once and nothing extra per frame.
    pub fn sites_for_tile(
        &mut self,
        terrain: &SmoothTerrain,
        tx: i32,
        ty: i32,
        out: &mut Vec<FireSite>,
    ) {
        self.ensure_seed(terrain);
        out.clear();
        let cell = FIRE_CELL_PX;
        let tile = TILE_PX as f32;
        let x0 = tx as f32 * tile;
        let y0 = ty as f32 * tile;
        // Must cover the widest prop clearance (`prop_cleared_by_fire`: tree trunks 60 px
        // sideways, 16 px deep) so a prop owned by a neighbouring tile sees the same fire.
        let pad_x = 64.0;
        let pad_y = 156.0;
        // Fires are placed in world cells: world y = screen_y + z (0..MAX_Z).
        let cx0 = ((x0 - pad_x) / cell).floor() as i32;
        let cx1 = ((x0 + tile + pad_x) / cell).floor() as i32;
        let cy0 = ((y0 - pad_y) / cell).floor() as i32;
        let cy1 = ((y0 + tile + MAX_Z as f32 + pad_y) / cell).floor() as i32;
        let push = |s: FireSite, out: &mut Vec<FireSite>| {
            if s.x >= x0 - pad_x
                && s.x <= x0 + tile + pad_x
                && s.screen_y >= y0 - pad_y
                && s.screen_y <= y0 + tile + pad_y
                && !out.iter().any(|o| o.cell == s.cell)
            {
                out.push(s);
            }
        };
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let site = if let Some(cached) = self.cells.get(&(cx, cy)) {
                    *cached
                } else {
                    let s = fire_site_in_cell(terrain, cx, cy);
                    self.cells.insert((cx, cy), s);
                    s
                };
                if let Some(s) = site {
                    push(s, out);
                }
            }
        }
        if let Some(h) = self.hearth {
            push(h, out);
        }
    }
}

/// True when a scatter prop at `(x, screen_y)` (its base point) must be cleared for a
/// campfire. Trees keep clear at the trunk: beside the fire (a canopy behind it is welcome
/// scenery) and in a **south / camera-side corridor** so a tall trunk in front never hides
/// the flame. Low bushes, rocks, reeds and glowcaps make room around the ring; flowers and
/// grass tufts stay unless they sit directly under the stones.
pub fn prop_cleared_by_fire(kind: PropKind, x: f32, screen_y: f32, site: &FireSite) -> bool {
    let dx = (x - site.x).abs();
    let dy = (screen_y - site.screen_y).abs();
    let south = screen_y - site.screen_y; // + = in front of the fire (camera side)
    let (hx, hy) = match kind {
        PropKind::Oak
        | PropKind::AutumnOak
        | PropKind::Pine
        | PropKind::SnowPine
        | PropKind::Acacia
        | PropKind::JungleTree
        | PropKind::DeadTree => {
            let side = dx < 60.0 && dy < 16.0;
            let front = dx < 32.0 && south >= -16.0 && south <= 150.0;
            return side || front;
        }
        PropKind::Cactus => (22.0, 12.0),
        PropKind::Rock => (30.0, 12.0),
        PropKind::Bush => (30.0, 11.0),
        PropKind::Reeds => (18.0, 8.0),
        PropKind::Glowcap => (14.0, 8.0),
        PropKind::FlowerClump | PropKind::GrassTuft => (9.0, 6.0),
    };
    dx < hx && dy < hy
}

/// Warm light flicker in `0.76..=1.05`, a deterministic sum of three incommensurate sines.
#[inline]
pub fn fire_flicker(seed: f32, t: f32) -> f32 {
    let p = seed * std::f32::consts::TAU;
    (0.92 + 0.060 * (t * 10.7 + p).sin()
        + 0.045 * (t * 21.3 + p * 2.3).sin()
        + 0.030 * (t * 37.0 + p * 4.1).sin())
    .clamp(0.76, 1.05)
}

/// One ember's pose relative to the campfire's ground point (x → right, y → up), at time
/// `t`. Lanes run on independent periods and emit deterministically per-cycle; `None`
/// means the lane is resting (or dying) between sparks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmberPose {
    pub dx: f32,
    pub dy: f32,
    /// 1×1 or 2×2 pixel spark.
    pub size: f32,
    pub color: [u8; 3],
}

/// Pure deterministic ember for `(site, lane, t)`.
pub fn ember_pose(site: &FireSite, lane: usize, t: f32, wind: Vec2) -> Option<EmberPose> {
    let h0 = hash3(site.hash, lane as i32, 0, FIRE_EMBER_SALT);
    let period = 1.35 + 0.55 * roll16(h0, 0);
    let phase = roll16(h0, 16);
    let cyc = t / period + phase;
    let cycle = cyc.floor() as i32;
    let local = cyc - cycle as f32; // 0..1
    let active = 0.78;
    if local >= active {
        return None;
    }
    let u = local / active; // normalized spark lifetime 0..1
    let h = hash3(
        site.hash ^ (lane as u64).wrapping_mul(0x9E37_79B9),
        cycle,
        lane as i32,
        FIRE_EMBER_SALT,
    );
    let r1 = roll16(h, 0);
    let r2 = roll16(h, 16);
    let r3 = roll16(h, 32);
    let r4 = roll16(h, 48);
    let width = if site.large { 7.0 } else { 4.0 };
    let start_dx = (r1 - 0.5) * width;
    let start_up = (site.flame_center_up() - 3.0).max(2.0) + r2 * 5.0;
    let rise = 15.0 + 15.0 * r3;
    let ease = 1.0 - (1.0 - u) * (1.0 - u);
    let sway = (u * 3.4 + r4 * std::f32::consts::TAU).sin() * (0.5 + r2 * 1.1) * u;
    let drift = (r3 - 0.5) * 4.0 * u + wind.x * 0.42 * u;
    let dx = start_dx + sway + drift;
    let dy = start_up + rise * ease;
    let (size, color) = if u < 0.12 {
        (2.0, EMBER_HOT)
    } else if u < 0.36 {
        (2.0, EMBER_GOLD)
    } else if u < 0.60 {
        (1.0, EMBER_GOLD)
    } else if u < 0.78 {
        (1.0, FLAME_RAMP[6])
    } else if u < 0.94 {
        (1.0, FLAME_RAMP[5])
    } else {
        return None;
    };
    Some(EmberPose {
        dx,
        dy,
        size,
        color,
    })
}

// ============================================================================
// Runtime resources & components
// ============================================================================

/// One visible campfire's light (world-anchored; consumers project into view space).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FireLightSample {
    pub world_x: f32,
    pub base_screen_y: f32,
    /// Height of the firelight centre in projected screen rows (base − flame centre).
    pub flame_screen_y: f32,
    pub base_world_y: f32,
    pub base_ground_z: f32,
    /// Flicker × weather damp (≈0.7..1.05); time-of-day gain is applied by the atmosphere pass.
    pub strength: f32,
    pub seed: f32,
}

/// All active campfires' lights for the current frame (read by `shader_fx` after
/// `SmoothSet::Sync`). `samples[..count]` are valid.
#[derive(Resource, Clone, Debug, Default)]
pub struct FireLights {
    pub samples: [FireLightSample; FIRE_MAX_SITES],
    pub count: usize,
}

#[derive(Resource)]
pub struct FireArt {
    sheet_tex: [Handle<Image>; 6],
}

impl FireArt {
    #[inline]
    fn handle(&self, sheet: FireSheet) -> &Handle<Image> {
        &self.sheet_tex[sheet.index()]
    }
}

#[derive(Resource, Default)]
struct FirePoolState {
    seed: u64,
    initialized: bool,
    slots: [Option<FireSite>; FIRE_MAX_SITES],
}

#[derive(Component)]
struct FireSlotRoot {
    slot: usize,
}

#[derive(Component)]
struct FireLayer {
    slot: usize,
    role: FireLayerRole,
}

#[derive(Component)]
struct FireNightOverlay {
    slot: usize,
    role: FireLayerRole,
}

#[derive(Component)]
struct FireEmber {
    slot: usize,
    lane: usize,
}

// ============================================================================
// Plugin
// ============================================================================

/// Adds the open-world campfire / flame layer. `SmoothTerrainPlugin` registers this
/// automatically; the headless runtime tests exercise it without a renderer.
pub struct FirePlugin;

impl Plugin for FirePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<Assets<Image>>() {
            app.init_asset::<Image>();
        }
        app.init_resource::<FireSiteCache>()
            .init_resource::<FirePoolState>()
            .init_resource::<FireLights>()
            .add_systems(Startup, setup_fire)
            .add_systems(Update, update_fire.in_set(SmoothSet::Sync));
    }
}

fn nearest_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("fire_sheet_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    })
}

fn fire_image(width: u32, height: u32, pixels: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = nearest_sampler();
    image
}

fn setup_fire(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut sheet_tex: [Handle<Image>; 6] = std::array::from_fn(|_| Handle::default());
    for sheet in FireSheet::ALL {
        let img = fire_image(SHEET_W, sheet.cell_h(), sheet_pixels(sheet).to_vec());
        sheet_tex[sheet.index()] = images.add(img);
    }
    let white = images.add(fire_image(4, 4, vec![255u8; 4 * 4 * 4]));
    let art = FireArt { sheet_tex };
    commands.insert_resource(art);

    let roles = [
        FireLayerRole::Base,
        FireLayerRole::Smoke,
        FireLayerRole::SideL,
        FireLayerRole::SideR,
        FireLayerRole::Main,
    ];
    let flame_roles = [FireLayerRole::SideL, FireLayerRole::SideR, FireLayerRole::Main];
    for slot in 0..FIRE_MAX_SITES {
        let root = commands
            .spawn((
                Name::new("Campfire"),
                FireSlotRoot { slot },
                Transform::from_xyz(0.0, 0.0, 0.0),
                Visibility::Hidden,
            ))
            .id();
        commands.entity(root).with_children(|parent| {
            for role in roles {
                parent.spawn((
                    FireLayer { slot, role },
                    Sprite::default(),
                    Anchor::BOTTOM_CENTER,
                    Transform::from_xyz(0.0, 0.0, role.local_z() as f32 * 0.0001),
                    Visibility::Hidden,
                ));
            }
        });
        for role in flame_roles {
            commands.spawn((
                Name::new("CampfireNightGlow"),
                FireNightOverlay { slot, role },
                Sprite::default(),
                Anchor::BOTTOM_CENTER,
                Transform::from_xyz(
                    0.0,
                    0.0,
                    FIRE_NIGHT_OVERLAY_Z + role.local_z() as f32 * 0.0001,
                ),
                Visibility::Hidden,
            ));
        }
        for lane in 0..FIRE_EMBERS_PER_FIRE {
            commands.spawn((
                Name::new("CampfireEmber"),
                FireEmber { slot, lane },
                Sprite {
                    image: white.clone(),
                    color: Color::WHITE,
                    custom_size: Some(Vec2::splat(1.0)),
                    ..default()
                },
                Anchor::CENTER,
                Transform::from_xyz(0.0, 0.0, FIRE_EMBER_Z),
                Visibility::Hidden,
            ));
        }
    }
}

/// Per-frame fire adapter: assign visible sites to the pool, move / frame every sprite
/// layer, cycle embers, and publish the fire lights read by the shader systems.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_fire(
    time: Res<Time>,
    world: Res<SmoothWorld>,
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    sky: Option<Res<SkyState>>,
    weather: Option<Res<WeatherSystem>>,
    relief: Option<Res<super::relief::TerrainRelief>>,
    art: Option<Res<FireArt>>,
    mut cache: ResMut<FireSiteCache>,
    mut pool: ResMut<FirePoolState>,
    mut lights: ResMut<FireLights>,
    mut root_q: Query<
        (&FireSlotRoot, &mut Transform, &mut Visibility),
        (
            Without<FireLayer>,
            Without<FireNightOverlay>,
            Without<FireEmber>,
        ),
    >,
    mut layer_q: Query<
        (&FireLayer, &mut Sprite, &mut Transform, &mut Visibility),
        (
            Without<FireSlotRoot>,
            Without<FireNightOverlay>,
            Without<FireEmber>,
        ),
    >,
    mut overlay_q: Query<
        (&FireNightOverlay, &mut Sprite, &mut Transform, &mut Visibility),
        (
            Without<FireSlotRoot>,
            Without<FireLayer>,
            Without<FireEmber>,
        ),
    >,
    mut ember_q: Query<
        (&FireEmber, &mut Sprite, &mut Transform, &mut Visibility),
        (
            Without<FireSlotRoot>,
            Without<FireLayer>,
            Without<FireNightOverlay>,
        ),
    >,
) {
    let Some(art) = art.as_deref() else {
        return;
    };
    let t = time.elapsed_secs();
    let seed = world.seed;
    if !pool.initialized || pool.seed != seed {
        pool.seed = seed;
        pool.initialized = true;
        pool.slots = [None; FIRE_MAX_SITES];
    }

    let m = view_metrics(&window_q, &rig);
    let cam_x = rig.snapped.0;
    let cam_y = rig.snapped.1;
    let focus = Vec2::new(cam_x, cam_y);
    let mut sites: Vec<FireSite> = Vec::with_capacity(16);
    cache.collect(
        &world.terrain,
        focus,
        m.vis_w * 0.5,
        m.vis_h * 0.5,
        FIRE_MARGIN_PX,
        &mut sites,
    );
    // Terrain occlusion: a fire whose base sits behind a nearer ridge / cliff must not draw
    // over the mountain face (plain sprites, unlike props, have no per-pixel depth test).
    // The relief view covers the visible rect; fires in the off-screen light pad are kept.
    if let Some(relief) = relief.as_deref() {
        sites.retain(|s| !relief.occludes_screen(s.x, s.screen_y, s.z));
    }

    // Keep already-assigned sites (stable slots + ember phases); fill freed slots with the
    // newly visible sites in deterministic order; drop surplus beyond the pool size.
    for slot in pool.slots.iter_mut() {
        if let Some(site) = slot
            && !sites.iter().any(|s| s.cell == site.cell)
        {
            *slot = None;
        }
    }
    let mut used: Vec<(i32, i32)> = pool.slots.iter().flatten().map(|s| s.cell).collect();
    for site in &sites {
        if used.len() >= FIRE_MAX_SITES {
            break;
        }
        if used.contains(&site.cell) {
            continue;
        }
        if let Some(free) = pool.slots.iter_mut().find(|s| s.is_none()) {
            *free = Some(*site);
            used.push(site.cell);
        }
    }

    // Weather: embers drift with the live wind and rain / snow damps the firelight / sparks.
    let (wind, precip) = match weather.as_deref() {
        Some(w) => (w.wind_vec(), w.state.params.precip().clamp(0.0, 1.0)),
        None => (Vec2::new(6.5, 0.0), 0.0),
    };
    let damp = 1.0 - 0.40 * precip;
    let embers_allowed = precip < 0.50;
    let night_alpha = sky
        .as_deref()
        .map(|s| (s.night_factor() * 0.72 + s.twilight_factor() * 0.14).clamp(0.0, 0.76))
        .unwrap_or(0.0);

    // Publish lights first (atmosphere + prop bounce run after this set).
    let mut samples = [FireLightSample::default(); FIRE_MAX_SITES];
    let mut count = 0usize;
    for site in pool.slots.iter().flatten() {
        let flick = fire_flicker(site.seed, t) * damp;
        samples[count] = FireLightSample {
            world_x: site.x,
            base_screen_y: site.screen_y,
            flame_screen_y: site.screen_y - site.flame_center_up(),
            base_world_y: site.wy,
            base_ground_z: site.z,
            strength: flick,
            seed: site.seed,
        };
        count += 1;
    }
    lights.samples = samples;
    lights.count = count;

    // Snapped, projected positions for every active slot.
    let mut snapped: [Option<Vec2>; FIRE_MAX_SITES] = [None; FIRE_MAX_SITES];
    for (i, site) in pool.slots.iter().enumerate() {
        if let Some(site) = site {
            let px = cam_x + (site.x - cam_x).round();
            let py = cam_y + (site.screen_y - cam_y).round();
            snapped[i] = Some(Vec2::new(px, py));
        }
    }
    let z_for = |site: &FireSite| SPRITE_Z_BASE + (site.sort_depth - cam_y) * SORT_Z_PER_PX;

    for (root, mut tf, mut vis) in &mut root_q {
        let site = pool.slots[root.slot];
        match (site, snapped[root.slot]) {
            (Some(site), Some(p)) => {
                tf.translation = Vec3::new(p.x, -p.y, z_for(&site));
                if *vis != Visibility::Visible {
                    *vis = Visibility::Visible;
                }
            }
            _ => {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }

    for (layer, mut sprite, mut tf, mut vis) in &mut layer_q {
        let site = pool.slots.get(layer.slot).and_then(|s| *s);
        let plan = site.and_then(|s| {
            layer_plan(s.base, s.large)
                .iter()
                .find(|p| p.role == layer.role)
                .copied()
        });
        let Some(plan) = plan else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        let handle = art.handle(plan.sheet);
        if sprite.image != *handle {
            sprite.image = handle.clone();
        }
        if sprite.flip_x != plan.flip_x {
            sprite.flip_x = plan.flip_x;
        }
        let cell_h = plan.sheet.cell_h() as f32;
        // Per-site phase offset desynchronises same-style fires (one loop = 4 frames / 8 fps).
        let anim_t = t + site.map(|s| s.seed * 0.5).unwrap_or(0.0);
        let frame = frame_index(plan.phase, anim_t);
        let x0 = frame as f32 * CELL_W as f32;
        let rect = Rect::new(x0, 0.0, x0 + CELL_W as f32, cell_h);
        if sprite.rect != Some(rect) {
            sprite.rect = Some(rect);
        }
        // Tiny role offsets: enough to stack layers deterministically, far below one pixel of
        // y-sort depth (SORT_Z_PER_PX = 0.001 → 4·0.0001 z = 0.4 px), so the whole campfire
        // stays one y-sorted unit against props and the explorer.
        tf.translation = Vec3::new(plan.dx as f32, plan.dy as f32, plan.role.local_z() as f32 * 0.0001);
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }

    let show_overlay = night_alpha >= 0.02;
    let overlay_color = Color::srgba(1.0, 1.0, 1.0, night_alpha);
    for (ov, mut sprite, mut tf, mut vis) in &mut overlay_q {
        let site = pool.slots.get(ov.slot).and_then(|s| *s);
        let plan = site.and_then(|s| {
            layer_plan(s.base, s.large)
                .iter()
                .find(|p| p.role == ov.role)
                .copied()
        });
        match (show_overlay, site, plan, snapped.get(ov.slot).copied().flatten()) {
            (true, Some(site), Some(plan), Some(p)) => {
                let handle = art.handle(plan.sheet);
                if sprite.image != *handle {
                    sprite.image = handle.clone();
                }
                if sprite.flip_x != plan.flip_x {
                    sprite.flip_x = plan.flip_x;
                }
                let cell_h = plan.sheet.cell_h() as f32;
                let anim_t = t + site.seed * 0.5;
                let frame = frame_index(plan.phase, anim_t);
                let x0 = frame as f32 * CELL_W as f32;
                let rect = Rect::new(x0, 0.0, x0 + CELL_W as f32, cell_h);
                if sprite.rect != Some(rect) {
                    sprite.rect = Some(rect);
                }
                if sprite.color != overlay_color {
                    sprite.color = overlay_color;
                }
                tf.translation = Vec3::new(
                    p.x + plan.dx as f32,
                    -p.y + plan.dy as f32,
                    // Per-role z keeps SideL < SideR < Main above the tint / weather flash,
                    // while staying below the atmosphere shade (5.5) and additive (6.0) passes.
                    FIRE_NIGHT_OVERLAY_Z + plan.role.local_z() as f32 * 0.0001,
                );
                if *vis != Visibility::Visible {
                    *vis = Visibility::Visible;
                }
            }
            _ => {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }

    for (ember, mut sprite, mut tf, mut vis) in &mut ember_q {
        let site = pool.slots.get(ember.slot).and_then(|s| *s);
        let pose = if embers_allowed {
            site.and_then(|s| ember_pose(&s, ember.lane, t, wind))
        } else {
            None
        };
        match (pose, site, snapped.get(ember.slot).copied().flatten()) {
            (Some(pose), Some(_), Some(p)) => {
                tf.translation = Vec3::new(
                    p.x + pose.dx.round(),
                    -p.y + pose.dy.round(),
                    FIRE_EMBER_Z,
                );
                let size = Some(Vec2::splat(pose.size));
                if sprite.custom_size != size {
                    sprite.custom_size = size;
                }
                let color = Color::srgb_u8(pose.color[0], pose.color[1], pose.color[2]);
                if sprite.color != color {
                    sprite.color = color;
                }
                if *vis != Visibility::Visible {
                    *vis = Visibility::Visible;
                }
            }
            _ => {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::runtime::{VIEW_H, VIEW_W};
    use terrain_smooth::SEEDS;

    #[test]
    fn fire_cells_are_deterministic_and_only_sit_on_stable_dry_ground() {
        let mut total_placed = 0usize;
        for seed in SEEDS {
            let terrain = SmoothTerrain::new(seed);
            let mut placed = 0usize;
            for cy in -4..=4 {
                for cx in -4..=4 {
                    let a = fire_site_in_cell(&terrain, cx, cy);
                    let b = fire_site_in_cell(&terrain, cx, cy);
                    assert_eq!(a.map(|s| (s.x, s.wy, s.base, s.large)), b.map(|s| (s.x, s.wy, s.base, s.large)));
                    let Some(site) = a else { continue };
                    placed += 1;
                    assert_eq!(site.cell, (cx, cy));
                    assert!((0.0..=1.0).contains(&site.seed));
                    // Inside its cell with the 36 px jitter margin.
                    let x0 = cx as f32 * FIRE_CELL_PX + 36.0;
                    let y0 = cy as f32 * FIRE_CELL_PX + 36.0;
                    let span = FIRE_CELL_PX - 72.0;
                    assert!(site.x >= x0 && site.x <= x0 + span, "x outside cell");
                    assert!(site.wy >= y0 && site.wy <= y0 + span, "y outside cell");
                    // Dry, off beach/river bank, gentle, stable pad.
                    let s = terrain.sample_at(site.x, site.wy);
                    assert!(!is_water(Biome::EmeraldMeadow, &s));
                    assert!(s.coast < -0.085 && s.river >= 1.28);
                    assert!(slope_mag_of(&s) <= 1.15);
                    for (dx, dy) in [(-10.0, 0.0), (10.0, 0.0), (0.0, -10.0), (0.0, 10.0)] {
                        assert!((terrain.height_at(site.x + dx, site.wy + dy) - site.z).abs() <= 5.0);
                    }
                    assert!((site.screen_y - (site.wy - site.z)).abs() < 1e-4);
                    assert!((site.sort_depth - (site.wy + site.z)).abs() < 1e-4);
                    if site.base == FireBaseKind::EmberPile {
                        assert!(!site.large, "the ember pile never takes the big flame");
                    }
                }
            }
            assert!(placed >= 1, "seed {seed}: no fire cells around origin");
            total_placed += placed;
        }
        assert!(total_placed >= 24, "too few fire cells overall across curated seeds ({total_placed})");
    }

    fn visible_around_spawn(terrain: &SmoothTerrain) -> (Vec<FireSite>, Option<FireSite>, Vec2) {
        let spawn = terrain.find_spawn();
        let focus = Vec2::new(spawn.x, terrain.ground_screen_y(spawn.x, spawn.y));
        let mut cache = FireSiteCache::default();
        let mut out = Vec::new();
        cache.collect(terrain, focus, VIEW_W as f32 * 0.5, VIEW_H as f32 * 0.5, FIRE_MARGIN_PX, &mut out);
        (out, cache.hearth, focus)
    }

    #[test]
    fn every_curated_seed_has_a_starter_hearth_and_a_fire_in_its_first_view() {
        for seed in SEEDS {
            let terrain = SmoothTerrain::new(seed);
            let (sites, hearth, _) = visible_around_spawn(&terrain);
            let raw_starter = starter_fire_site(&terrain).expect("raw starter hearth");
            assert!(!sites.is_empty(), "seed {seed}: no visible campfire at spawn");
            // Either the starter hearth renders, or a regular fire within 76 px replaces it
            // (resolved once per seed, so collection and tile clearing agree).
            let starter_visible = sites.iter().any(|s| s.cell == (i32::MIN, 0));
            let suppressor_visible = sites.iter().any(|s| {
                s.cell != (i32::MIN, 0)
                    && (s.x - raw_starter.x).powi(2) + (s.screen_y - raw_starter.screen_y).powi(2)
                        < 76.0 * 76.0
            });
            assert!(
                starter_visible || suppressor_visible,
                "seed {seed}: starter hearth neither rendered nor replaced by its suppressor"
            );
            assert_eq!(starter_visible, hearth.is_some(), "seed {seed}: resolved hearth disagrees with collect");
            if let Some(h) = hearth {
                assert!(h.large || h.base == FireBaseKind::EmberPile);
            }
            if starter_visible {
                let h = raw_starter;
                for s in &sites {
                    if s.cell == (i32::MIN, 0) {
                        continue;
                    }
                    let d2 = (s.x - h.x).powi(2) + (s.screen_y - h.screen_y).powi(2);
                    assert!(d2 >= 76.0 * 76.0, "seed {seed}: starter overlaps another fire");
                }
            }
        }
    }

    #[test]
    fn site_cache_is_seed_scoped_bounded_and_stable() {
        let terrain = SmoothTerrain::new(SEEDS[0]);
        let spawn = terrain.find_spawn();
        let focus = Vec2::new(spawn.x, terrain.ground_screen_y(spawn.x, spawn.y));
        let mut cache = FireSiteCache::default();
        let mut a = Vec::new();
        cache.collect(&terrain, focus, 240.0, 135.0, FIRE_MARGIN_PX, &mut a);
        let cells_after_first = cache.cached_cells();
        let mut b = Vec::new();
        for _ in 0..5 {
            cache.collect(&terrain, focus, 240.0, 135.0, FIRE_MARGIN_PX, &mut b);
            assert_eq!(a, b, "cached collection must be stable frame to frame");
        }
        assert_eq!(cache.cached_cells(), cells_after_first, "warm cache must not re-evaluate cells");
        assert!(cells_after_first <= 24, "bounded placement cells, got {cells_after_first}");
        // A different seed recomputes from scratch.
        let other = SmoothTerrain::new(SEEDS[1]);
        cache.collect(&other, focus, 240.0, 135.0, FIRE_MARGIN_PX, &mut b);
        assert_eq!(cache.seed, SEEDS[1]);
    }

    #[test]
    fn density_stays_readable_for_every_curated_seed() {
        // A 480×270 view should show at least the starter and not become a bonfire field:
        // cap the regular visible fires (starter excluded) to a readable number.
        for seed in SEEDS {
            let terrain = SmoothTerrain::new(seed);
            let (sites, _, focus) = visible_around_spawn(&terrain);
            let regular = sites
                .iter()
                .filter(|s| {
                    s.cell != (i32::MIN, 0)
                        && (s.x - focus.x).abs() <= VIEW_W as f32 * 0.5
                        && (s.screen_y - focus.y).abs() <= VIEW_H as f32 * 0.5
                })
                .count();
            assert!(
                regular <= 4,
                "seed {seed}: {regular} regular campfires in the first view is too crowded"
            );
        }
    }

    #[test]
    fn embers_are_deterministic_bounded_and_fade_through_the_ramp() {
        let terrain = SmoothTerrain::new(SEEDS[0]);
        let site = starter_fire_site(&terrain).expect("starter hearth");
        let wind = Vec2::new(13.0, 0.0);
        let mut seen_colors = std::collections::HashSet::new();
        let mut seen_sizes = std::collections::HashSet::new();
        let mut active = 0usize;
        let mut hidden = 0usize;
        for step in 0..400 {
            let t = step as f32 * 0.02;
            for lane in 0..FIRE_EMBERS_PER_FIRE {
                let a = ember_pose(&site, lane, t, wind);
                let b = ember_pose(&site, lane, t, wind);
                assert_eq!(a, b, "ember pose must be deterministic");
                match a {
                    Some(p) => {
                        active += 1;
                        assert!(p.size == 1.0 || p.size == 2.0);
                        assert!(p.dy >= 0.0 && p.dy <= 50.0, "ember rose out of the fire: {}", p.dy);
                        assert!(p.dx.abs() <= 14.0, "ember drifted too far: {}", p.dx);
                        seen_colors.insert(p.color);
                        seen_sizes.insert(p.size as i32);
                    }
                    None => hidden += 1,
                }
            }
        }
        assert!(active > 200 && hidden > 200, "embers should pulse on and off ({active} on, {hidden} off)");
        assert!(seen_colors.len() >= 4, "embers should step through several flame colours");
        assert!(seen_sizes.len() == 2, "embers should use 1×1 and 2×2 pixels");
        // Wind pushes embers to leeward on average.
        let (mut sx, mut n) = (0.0f32, 0);
        for step in 0..300 {
            if let Some(p) = ember_pose(&site, 0, step as f32 * 0.03, Vec2::new(12.0, 0.0)) {
                sx += p.dx;
                n += 1;
            }
        }
        assert!(n > 0 && sx / n as f32 > 0.5, "wind should slant embers to the right");
    }

    #[test]
    fn flicker_stays_in_a_warm_bounded_band() {
        for seed in [0.0f32, 0.13, 0.5, 0.87, 0.999] {
            for step in 0..500 {
                let f = fire_flicker(seed, step as f32 * 0.031);
                assert!((0.76..=1.05).contains(&f), "flicker {f} out of band");
            }
        }
        // Different seeds desynchronise immediately.
        let a: Vec<f32> = (0..40).map(|i| fire_flicker(0.1, i as f32 * 0.05)).collect();
        let b: Vec<f32> = (0..40).map(|i| fire_flicker(0.6, i as f32 * 0.05)).collect();
        assert_ne!(a, b);
    }

    #[test]
    fn prop_clearing_covers_fire_footprints_and_keeps_tall_trunks_clear() {
        let terrain = SmoothTerrain::new(SEEDS[0]);
        let site = starter_fire_site(&terrain).expect("starter hearth");
        // Directly on the fire base: every prop kind makes room.
        for kind in PropKind::ALL {
            assert!(
                prop_cleared_by_fire(kind, site.x, site.screen_y, &site),
                "{kind:?} directly on the campfire must be cleared"
            );
        }
        // A tree trunk 80 px to the side is far outside the clearing.
        for kind in [PropKind::Oak, PropKind::Pine, PropKind::Bush, PropKind::Rock] {
            assert!(!prop_cleared_by_fire(kind, site.x + 80.0, site.screen_y, &site));
        }
        // Flowers and grass tufts only yield right under the stones, not at a bush's margin.
        assert!(!prop_cleared_by_fire(PropKind::GrassTuft, site.x + 16.0, site.screen_y, &site));
        assert!(prop_cleared_by_fire(PropKind::Bush, site.x + 16.0, site.screen_y, &site));
        // A tree 24 px north of the fire base stays (its crown can overhang the fire);
        // a bush at the same spot is removed.
        assert!(prop_cleared_by_fire(PropKind::Bush, site.x, site.screen_y - 6.0, &site));
        assert!(prop_cleared_by_fire(PropKind::Oak, site.x, site.screen_y - 6.0, &site));
        assert!(!prop_cleared_by_fire(PropKind::Oak, site.x + 72.0, site.screen_y - 6.0, &site));
        // A tall tree directly in front (camera side) is cleared so it never hides the fire;
        // a tree far behind the camera-side corridor stays.
        assert!(prop_cleared_by_fire(PropKind::DeadTree, site.x + 10.0, site.screen_y + 70.0, &site));
        assert!(prop_cleared_by_fire(PropKind::DeadTree, site.x + 10.0, site.screen_y + 130.0, &site));
        assert!(!prop_cleared_by_fire(PropKind::DeadTree, site.x + 10.0, site.screen_y + 170.0, &site));
        assert!(!prop_cleared_by_fire(PropKind::DeadTree, site.x + 44.0, site.screen_y + 40.0, &site));
    }

    #[test]
    fn tile_clearing_matches_visible_fires_and_resolved_hearth_for_every_tile() {
        // Cover seeds where the starter hearth renders and seeds where a regular fire
        // suppresses it (resolved once per seed in the cache).
        for seed_idx in [0usize, 2, 5] {
            let terrain = SmoothTerrain::new(SEEDS[seed_idx]);
            let mut cache = FireSiteCache::default();
            let spawn = terrain.find_spawn();
            let focus = Vec2::new(spawn.x, terrain.ground_screen_y(spawn.x, spawn.y));
            let mut sites = Vec::new();
            cache.collect(&terrain, focus, 300.0, 190.0, 64.0, &mut sites);
            for site in &sites {
                let base_tx = (site.x / TILE_PX as f32).floor() as i32;
                let base_ty = (site.screen_y / TILE_PX as f32).floor() as i32;
                let mut listed = Vec::new();
                cache.sites_for_tile(&terrain, base_tx, base_ty, &mut listed);
                assert!(
                    listed.iter().any(|s| s.cell == site.cell),
                    "seed {}: fire cell {:?} at ({:.0},{:.0}) missing from its base tile clearing",
                    SEEDS[seed_idx],
                    site.cell,
                    site.x,
                    site.screen_y
                );
                if site.cell == (i32::MIN, 0) {
                    assert!(cache.hearth.is_some());
                }
            }
            // Conversely, a resolved-away starter hearth must not be cleared for anywhere.
            if cache.hearth.is_none() {
                let raw = starter_fire_site(&terrain).expect("raw starter candidate");
                let base_tx = (raw.x / TILE_PX as f32).floor() as i32;
                let base_ty = (raw.screen_y / TILE_PX as f32).floor() as i32;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (0, 0)] {
                    let mut listed = Vec::new();
                    cache.sites_for_tile(&terrain, base_tx + dx, base_ty + dy, &mut listed);
                    assert!(
                        !listed.iter().any(|s| s.cell == (i32::MIN, 0)),
                        "seed {}: suppressed hearth listed for tile clearing",
                        SEEDS[seed_idx]
                    );
                }
            }
        }
    }
}
