//! Real open-world water for the smooth heightfield terrain (`--bin terrain`).
//!
//! Uses the project's **actual water simulation and shader**:
//!
//! * [`WaterSim`] — the 9-point anisotropic damped wave PDE with solid banks, depth-varying
//!   wave speed, river current advection (`flow_x/flow_y/flow_speed`), and foam
//!   generation/decay, stepped at the same fixed 60 Hz × 2 substeps cadence as the fixed
//!   scenes. The player leaves a purely visual movement trail (`WakeTrail` →
//!   `WakeTrailUniforms`) while wading/swimming: tiny world-anchored ordered-dither specks
//!   that fade out. No wake rings, step arcs, PDE furrow or ripple injections, and nothing
//!   at all while standing still.
//! * [`WaterPixelMaterial`] + `water_pixel.wesl` — the real pixel-art water shader (scene mode
//!   `6 = open world`). Every water pixel carries a style (`0 Ocean, 1 Beach, 2 Pond,
//!   3 Cenote, 4 River, 5 Swamp`) that routes it to the **exact original per-scene shader
//!   branch**: each water body keeps its own palette, wave style, caustics, flora, foam,
//!   sky/shore reflections and character ring instead of one generic look. World-anchored
//!   surface patterns (caustics, streaks, wavelets, flora, sparkles) use the `world_origin`
//!   uniform so they stay fixed in the world; reflections remain view-space.
//! * [`water_beds`] — real bed art under every water pixel (`scene_tex`), biome-specific.
//!
//! Per-tile water maps (`solid`, `depth`, `style`, per-style `flow_tex`, `bed art`) are
//! baked once per 256×256 screen tile using the same height-projected column scan as the
//! terrain painter, then composited into the view textures whenever the pixel-snapped camera
//! moves. The view size follows the window aspect and camera zoom so the overlay always
//! covers the whole viewport (the wave grid is world-anchored: it shifts with the camera so
//! ripples stay on the world). Open-ocean ground swells are injected only into ocean/beach cells.

use std::collections::HashMap;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d};
use bevy::window::PrimaryWindow;

use terrain_smooth::{
    Biome, ClimateGrid, MAX_Z, NodeGrid, Sample, SmoothTerrain, TILE_PX, biome_def,
    biome_weights_coupled, hash01, height_of,
};
use water_beds::BedKind;

use crate::sky_pass::SkyState;
use crate::water::{
    BEACH_WET_DRY_SECS, BEACH_WET_MAX_REACH,
    MAX_WADE_DEPTH, SIM_FIXED_HZ, SIM_SUBSTEPS, VIEW_HEIGHT, VIEW_WIDTH, WaterConfig,
    WaterSceneKind, WaterSim, WaterUniforms,
};

use super::runtime::{CameraRig, Explorer, SmoothSet, SmoothWorld, ZOOM_MAX, ZOOM_MIN};

const VW: usize = VIEW_WIDTH;
const VH: usize = VIEW_HEIGHT;
const TILE: usize = TILE_PX as usize;
/// World-water overlay z: above terrain tiles (z = 0.0) and below underwater fauna / floating
/// lilies (0.25 / 0.45), ground props & the explorer (2.5+).
const WATER_Z: f32 = 0.15;
/// Height (px) above which the terrain is assumed land (no water lives above this).
const WATER_MAX_Z: i32 = 20;

/// Fast, dedicated open-world water material (`shaders/world_water.wesl`, ~390 lines).
/// Avoids JIT-compiling the 4,276-line `water_pixel.wesl` fixed-scene megashader at boot.
#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WorldWaterMaterial {
    #[uniform(0)]
    pub uniforms: WaterUniforms,
    /// World-anchored wake trail: fading foam rings / flecks left along the player's path.
    #[uniform(13)]
    pub wake_trail: WakeTrailUniforms,
    /// Weather-driven rain rings on the water surface.
    #[uniform(14)]
    pub weather: WaterWeatherUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub scene_tex: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub meta_tex: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub sim_tex: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    pub flow_tex: Handle<Image>,
    #[texture(9)]
    #[sampler(10)]
    pub sky_tex: Handle<Image>,
    #[texture(11)]
    #[sampler(12)]
    pub cloud_tex: Handle<Image>,
}

impl Material2d for WorldWaterMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/world_water.wesl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Maximum number of world-space wake-trail points uploaded to the water shader.
pub const WAKE_TRAIL_POINTS: usize = 14;
/// World px travelled between two wake-trail points while the explorer moves in water.
const WAKE_TRAIL_SPACING: f32 = 4.0;

/// World-space wake trail uniform sent to `shaders/world_water.wesl` (binding 13).
/// Each point is `(world_screen_x, world_screen_y, age 0..1, strength)`: `strength == 0`
/// marks an empty slot, `age` runs from a freshly dropped point (0) to faded out (1).
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct WakeTrailUniforms {
    /// `Vec4` (not `[f32; 4]`): encase treats `[f32; 4]` as a scalar array with stride 4,
    /// which is invalid in a uniform buffer (arrays must have 16-byte stride in std140).
    pub points: [Vec4; WAKE_TRAIL_POINTS],
}

impl Default for WakeTrailUniforms {
    fn default() -> Self {
        Self {
            points: [Vec4::ZERO; WAKE_TRAIL_POINTS],
        }
    }
}

/// Weather parameters for the open-world water shader (binding 14).
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct WaterWeatherUniforms {
    /// (rain 0..1, snow 0..1, wind_x, wind_y)
    pub params: Vec4,
}

impl Default for WaterWeatherUniforms {
    fn default() -> Self {
        Self {
            params: Vec4::new(0.0, 0.0, 7.0, 2.5),
        }
    }
}

/// One emitted wake-trail point in world screen coordinates (`y` DOWN, height-projected
/// like every other water-space position).
#[derive(Clone, Copy, Debug, PartialEq)]
struct WakePoint {
    x: f32,
    y: f32,
    /// Wake clock (`WaterSim::elapsed`) when the point was dropped.
    born: f32,
    /// Seconds until the point has faded out completely.
    life: f32,
    /// Visual strength 0..1 (wading depth or swimming).
    strength: f32,
}

/// World-anchored movement trail left behind the explorer while moving through water.
///
/// Points are emitted every [`WAKE_TRAIL_SPACING`] world px of path, keep their world
/// position while the player walks on and age out after their per-point lifetime. The
/// water shader draws each point as a tiny fading ordered-dither dab, so the trail stays
/// *behind* the player instead of following them.
#[derive(Clone, Debug, Default)]
struct WakeTrail {
    points: Vec<WakePoint>,
    last_emit: Option<(f32, f32)>,
}

impl WakeTrail {
    fn clear(&mut self) {
        self.points.clear();
        self.last_emit = None;
    }

    /// Advance the trail. `active` is `Some((world_x, world_y, strength, life))` while the
    /// explorer is grounded in water, `None` otherwise (the trail only ages out then).
    fn update(&mut self, active: Option<(f32, f32, f32, f32)>, now: f32) {
        if let Some((x, y, strength, life)) = active {
            let far_enough = match self.last_emit {
                Some((lx, ly)) => {
                    let dx = x - lx;
                    let dy = (y - ly) * 1.55;
                    dx * dx + dy * dy >= WAKE_TRAIL_SPACING * WAKE_TRAIL_SPACING
                }
                None => true,
            };
            if far_enough {
                self.last_emit = Some((x, y));
                self.points.push(WakePoint {
                    x,
                    y,
                    born: now,
                    life: life.max(0.1),
                    strength: strength.clamp(0.05, 1.0),
                });
                let len = self.points.len();
                if len > WAKE_TRAIL_POINTS {
                    self.points.drain(0..len - WAKE_TRAIL_POINTS);
                }
            }
        } else {
            self.last_emit = None;
        }
        self.points.retain(|p| now - p.born < p.life);
    }

    /// Pack the live points (oldest first) into the shader uniform.
    fn uniforms(&self, now: f32) -> WakeTrailUniforms {
        let mut u = WakeTrailUniforms::default();
        for (slot, p) in u.points.iter_mut().zip(self.points.iter()) {
            let age = ((now - p.born) / p.life.max(0.1)).clamp(0.0, 1.0);
            *slot = Vec4::new(p.x, p.y, age, p.strength);
        }
        u
    }
}

/// One wading footfall handed from the runtime (world screen px, `y` DOWN).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterStepEvent {
    /// World screen-space feet position (world x, height-projected ground row).
    pub x: f32,
    pub y: f32,
    /// Normalized ground movement direction `(dx, dy)`.
    pub dir: [f32; 2],
    /// Normalized water depth at the feet (`0..=MAX_WADE_DEPTH`).
    pub depth: f32,
    /// Sprinting wading step (bigger ripple + foam).
    pub run: bool,
    /// 0 = left foot, 1 = right foot (staggered laterally like a real stride).
    pub side: u8,
}

/// One swimming-stroke catch handed from the runtime (world screen px, `y` DOWN).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterStrokeEvent {
    /// World screen-space feet position (world x, height-projected ground row).
    pub x: f32,
    pub y: f32,
    /// Normalized swim direction `(dx, dy)`.
    pub dir: [f32; 2],
    /// 0 = left arm, 1 = right arm.
    pub side: u8,
    /// Fast (Shift) stroke.
    pub sprint: bool,
}

/// Queue of player water interactions for the world water system. The runtime pushes
/// events in `move_explorer`; `update_world_water` drains them after `SmoothSet::Sync`.
#[derive(Resource, Default)]
pub struct WaterInteractionQueue {
    pub steps: Vec<WaterStepEvent>,
    pub strokes: Vec<WaterStrokeEvent>,
}

impl WaterInteractionQueue {
    pub fn push_step(&mut self, ev: WaterStepEvent) {
        if self.steps.len() < 24 {
            self.steps.push(ev);
        }
    }

    pub fn push_stroke(&mut self, ev: WaterStrokeEvent) {
        if self.strokes.len() < 24 {
            self.strokes.push(ev);
        }
    }
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorldWaterSet;

/// Adds the real open-world water simulation + shader overlay to the smooth-terrain app.
pub struct WorldWaterPlugin;

impl Plugin for WorldWaterPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/world_water.wesl");
        if !app.is_plugin_added::<Material2dPlugin<WorldWaterMaterial>>() {
            app.add_plugins(Material2dPlugin::<WorldWaterMaterial>::default());
        }
        app.init_resource::<WaterConfig>()
            .init_resource::<SkyState>()
            .init_resource::<WaterInteractionQueue>()
            .configure_sets(Update, WorldWaterSet.after(SmoothSet::Sync))
            .add_systems(Update, update_world_water.in_set(WorldWaterSet));
    }
}

#[derive(Component)]
struct WorldWaterQuad;

/// Per-tile water metadata (256×256, row-major RGBA):
/// * `meta`: R = solid (255 land, 0 water), G = depth (1..255), B = refl distance (view-fill),
///   A = shadow (0 for now).
/// * `flow`: R,G = flow direction (`0.5 + 0.5 * d`), B = flow speed, A = style code
///   (0 sea, 85 pond/lake, 170 river, 255 swamp).
/// * `scene`: sRGB backdrop — underwater `water_beds` art for water pixels and coarse land
///   palette colours for solid pixels (sampled by the shader's shoreline mirror).
struct TileWater {
    meta: Vec<u8>,
    flow: Vec<u8>,
    scene: Vec<u8>,
}

#[derive(Resource)]
pub(super) struct WorldWater {
    sim: WaterSim,
    cfg: WaterConfig,
    sky: SkyState,
    material: Handle<WorldWaterMaterial>,
    scene_tex: Handle<Image>,
    meta_tex: Handle<Image>,
    sim_tex: Handle<Image>,
    flow_tex: Handle<Image>,
    /// Current water view dimensions in world pixels (1 texel = 1 world unit). It covers
    /// the camera's visible world rect for the window aspect and zoom, so the overlay
    /// always covers the whole viewport, whatever the window shape or zoom level.
    view_w: usize,
    view_h: usize,
    sim_w: usize,
    sim_h: usize,
    view_scene: Vec<u8>,
    view_meta: Vec<u8>,
    view_flow: Vec<u8>,
    /// Per-sim-cell water style (0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp)
    /// so inland bodies damp out waves & foam immediately while Ocean/Beach keep full surf.
    sim_style: Vec<u8>,
    /// Per-sim-cell estuary river-mouth weight (0 inland .. 255 at the mouth), copied
    /// from `view_scene.a` so river-mouth cells keep ocean waves/foam alive.
    sim_estuary: Vec<u8>,
    /// Live beach-sand wetness (view resolution, 0 = dry, 1 = freshly soaked). Packed into
    /// `flow_tex.a` for solid beach pixels so the swash shader keeps sand dark after backwash.
    wetness: Vec<f32>,
    /// Scratch buffer of solid beach-swash pixel indices (`meta.r > 127 && meta.a > 127`),
    /// refilled at the start of every `update_world_wetness` call from the current view
    /// metadata. Wetness only exists on these pixels, so the wetness passes visit the sparse
    /// swash band instead of scanning every view pixel three times.
    swash_pixels: Vec<u32>,
    tiles: HashMap<(i32, i32), TileWater>,
    seed: u64,
    /// Top-left view-screen origin (screen px) of the last composed window.
    origin: (i32, i32),
    /// World sim-cell origin (`origin / 2`).
    gx0: i32,
    gy0: i32,
    step_acc: f32,
    prev_jump: f32,
    prev_fall: bool,
    /// True while the explorer wades in water deep enough to splash on entry (> 0.05).
    prev_in_water: bool,
    /// Seconds until the next wading-entry splash burst is allowed.
    splash_cooldown: f32,
    /// True while the explorer was swimming last frame (push-off splash edge).
    prev_swimming: bool,
    /// Seconds until the next in-place treading ripple while floating still.
    tread_timer: f32,
    /// World-anchored movement trail (tiny fading dither specks left along the path).
    trail: WakeTrail,
    /// True while the PDE field holds any nonzero wave/foam value (or held one last frame).
    /// The packed `sim_tex` is only re-uploaded while this is true, so calm water skips the
    /// per-frame texture upload entirely.
    sim_active: bool,
}

/// World-pixel view size needed to cover the window at `coverage_zoom` (the widest extent of
/// the current and target camera zoom). The orthographic camera is `FixedVertical(270)` with
/// projection scale `1 / zoom`, so the visible height is `270 / zoom` and the visible width
/// is `270 * max(aspect, 1) / zoom`, matching the terrain runtime's `view_half_extents`.
/// Never smaller than the 480×270 design view; both axes round up to even so the sim grid
/// halves cleanly.
fn desired_view_extents(
    window_q: &Query<&Window, With<PrimaryWindow>>,
    coverage_zoom: f32,
) -> (usize, usize) {
    let aspect = window_q
        .single()
        .ok()
        .map(|w| w.width() / w.height().max(1.0))
        .filter(|a| a.is_finite() && *a > 0.2)
        .unwrap_or(VW as f32 / VH as f32);
    let zoom = coverage_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
    let w = ((VIEW_HEIGHT as f32 * aspect.max(1.0) / zoom).ceil() as usize).max(VW);
    let h = ((VIEW_HEIGHT as f32 / zoom).ceil() as usize).max(VH);
    ((w + 1) & !1, (h + 1) & !1)
}

fn default_meta(len: usize) -> Vec<u8> {
    let mut m = vec![0u8; len];
    for px in m.chunks_exact_mut(4) {
        px[0] = 255;
    }
    m
}

fn default_flow(len: usize) -> Vec<u8> {
    let mut f = vec![0u8; len];
    for px in f.chunks_exact_mut(4) {
        px[0] = 128;
        px[1] = 128;
    }
    f
}

fn nearest_image(w: u32, h: u32, format: TextureFormat, data: Vec<u8>, label: &'static str) -> Image {
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        format,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some(label.into()),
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

impl WorldWater {
    /// Current water overlay view dimensions in world pixels (matches `WorldWaterQuad` scale).
    pub(super) fn view_size(&self) -> (usize, usize) {
        (self.view_w, self.view_h)
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        world: &SmoothWorld,
        rig: &CameraRig,
        images: &mut Assets<Image>,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<WorldWaterMaterial>,
        commands: &mut Commands,
        view_w: usize,
        view_h: usize,
    ) -> Self {
        let sim_w = view_w / 2;
        let sim_h = view_h / 2;
        let scene_tex = images.add(nearest_image(
            view_w as u32,
            view_h as u32,
            TextureFormat::Rgba8UnormSrgb,
            vec![0; view_w * view_h * 4],
            "world_water_scene",
        ));
        let meta_tex = images.add(nearest_image(
            view_w as u32,
            view_h as u32,
            TextureFormat::Rgba8Unorm,
            default_meta(view_w * view_h * 4),
            "world_water_meta",
        ));
        let sim_tex = images.add(nearest_image(
            sim_w as u32,
            sim_h as u32,
            TextureFormat::Rgba8Unorm,
            vec![0; sim_w * sim_h * 4],
            "world_water_sim",
        ));
        let flow_tex = images.add(nearest_image(
            view_w as u32,
            view_h as u32,
            TextureFormat::Rgba8Unorm,
            default_flow(view_w * view_h * 4),
            "world_water_flow",
        ));
        // Placeholders until the terrain sky pass exists: `update_world_water` binds the live
        // equirect `TerrainSky::sky_tex` into the material for water reflections
        // (`water_pixel.wesl::reflected_sky` samples it). The 1x1 cloud atlas stays unused.
        let sky_tex = images.add(nearest_image(
            1,
            1,
            TextureFormat::Rgba8UnormSrgb,
            vec![120, 170, 225, 255],
            "world_water_sky_dummy",
        ));
        let cloud_tex = images.add(nearest_image(
            1,
            1,
            TextureFormat::Rgba8UnormSrgb,
            vec![0, 0, 0, 255],
            "world_water_cloud_dummy",
        ));

        let cfg = WaterConfig::default();
        let sky = SkyState::default();
        let uniform = WaterUniforms {
            time_and_params: Vec4::new(
                0.0,
                cfg.perspective_y_scale,
                cfg.wave_slope_light_strength,
                if cfg.caustics_enabled { cfg.caustics_strength } else { 0.0 },
            ),
            visual_params: Vec4::new(
                cfg.shore_foam_depth,
                cfg.crest_foam_threshold,
                cfg.sparkle_threshold,
                if cfg.bayer_dither_enabled { 1.0 } else { 0.0 },
            ),
            ambient_and_grid: Vec4::new(
                cfg.ambient_swell_amplitude,
                if cfg.ambient_enabled { 1.0 } else { 0.0 },
                view_w as f32,
                view_h as f32,
            ),
            cenote_bounds: Vec4::new(
                view_w as f32 * 0.5,
                view_h as f32 * 0.5,
                view_w as f32 * 0.5,
                view_h as f32 * 0.5,
            ),
            waterfall: Vec4::ZERO,
            char_info: Vec4::ZERO,
            char_anim: Vec4::ZERO,
            sun_info: Vec4::new(0.0, 1.0, 0.0, 1.0),
            flow_params: Vec4::new(6.0, 32.0, 0.85, (world.seed & 0x3FF) as f32),
            sky_params: Vec4::new(1.0, 0.62, 0.55, 1.0),
            sky_rot: Vec4::new(1.0, 0.0, 1.0, 0.0),
            sky_mood: Vec4::new(1.0, 0.0, 0.0, 0.53),
            sky_wind: Vec4::new(7.0, 2.5, 0.0, 0.0),
            world_origin: Vec4::ZERO,
        };
        let material = materials.add(WorldWaterMaterial {
            uniforms: uniform,
            wake_trail: WakeTrailUniforms::default(),
            weather: WaterWeatherUniforms::default(),
            scene_tex: scene_tex.clone(),
            meta_tex: meta_tex.clone(),
            sim_tex: sim_tex.clone(),
            flow_tex: flow_tex.clone(),
            sky_tex: sky_tex.clone(),
            cloud_tex: cloud_tex.clone(),
        });

        // Beach physics gives ocean/beach swells low damping (0.9982), shore rock-slam
        // whitewater, and per-pixel shoreline reflection damping instead of dying out as River.
        let sim = WaterSim::new_blank(
            WaterSceneKind::Beach,
            view_w,
            view_h,
            sim_w,
            sim_h,
            scene_tex.clone(),
            meta_tex.clone(),
            sim_tex.clone(),
            flow_tex.clone(),
            Handle::default(),
        );

        // Unit quad scaled to the view size each frame so the overlay always covers the
        // whole viewport, whatever the window aspect ratio.
        let mesh = meshes.add(Rectangle::new(1.0, 1.0));
        commands.spawn((
            WorldWaterQuad,
            Mesh2d(mesh),
            MeshMaterial2d(material.clone()),
            Transform::from_xyz(rig.snapped.0, -rig.snapped.1, WATER_Z)
                .with_scale(Vec3::new(view_w as f32, view_h as f32, 1.0)),
        ));

        Self {
            sim,
            cfg,
            sky,
            material,
            scene_tex,
            meta_tex,
            sim_tex,
            flow_tex,
            view_w,
            view_h,
            sim_w,
            sim_h,
            view_scene: vec![0; view_w * view_h * 4],
            view_meta: default_meta(view_w * view_h * 4),
            view_flow: default_flow(view_w * view_h * 4),
            sim_style: vec![STYLE_OCEAN; sim_w * sim_h],
            sim_estuary: vec![0; sim_w * sim_h],
            wetness: vec![0.0; view_w * view_h],
            swash_pixels: Vec::new(),
            tiles: HashMap::new(),
            seed: world.seed,
            origin: (i32::MIN, i32::MIN),
            gx0: 0,
            gy0: 0,
            step_acc: 0.0,
            prev_jump: 0.0,
            prev_fall: false,
            prev_in_water: false,
            splash_cooldown: 0.0,
            prev_swimming: false,
            tread_timer: 0.0,
            trail: WakeTrail::default(),
            sim_active: true,
        }
    }

    /// Rebuild the view textures, sim grid and material bindings when the window aspect or
    /// camera zoom changes the required world-pixel view size. Cached world tiles stay valid.
    fn resize(
        &mut self,
        view_w: usize,
        view_h: usize,
        images: &mut Assets<Image>,
        materials: &mut Assets<WorldWaterMaterial>,
    ) {
        if self.view_w == view_w && self.view_h == view_h {
            return;
        }
        let sim_w = view_w / 2;
        let sim_h = view_h / 2;
        let old_scene = std::mem::replace(
            &mut self.scene_tex,
            images.add(nearest_image(
                view_w as u32,
                view_h as u32,
                TextureFormat::Rgba8UnormSrgb,
                vec![0; view_w * view_h * 4],
                "world_water_scene",
            )),
        );
        let old_meta = std::mem::replace(
            &mut self.meta_tex,
            images.add(nearest_image(
                view_w as u32,
                view_h as u32,
                TextureFormat::Rgba8Unorm,
                default_meta(view_w * view_h * 4),
                "world_water_meta",
            )),
        );
        let old_sim = std::mem::replace(
            &mut self.sim_tex,
            images.add(nearest_image(
                sim_w as u32,
                sim_h as u32,
                TextureFormat::Rgba8Unorm,
                vec![0; sim_w * sim_h * 4],
                "world_water_sim",
            )),
        );
        let old_flow = std::mem::replace(
            &mut self.flow_tex,
            images.add(nearest_image(
                view_w as u32,
                view_h as u32,
                TextureFormat::Rgba8Unorm,
                default_flow(view_w * view_h * 4),
                "world_water_flow",
            )),
        );
        images.remove(old_scene.id());
        images.remove(old_meta.id());
        images.remove(old_sim.id());
        images.remove(old_flow.id());

        if let Some(mut mat) = materials.get_mut(&self.material) {
            mat.scene_tex = self.scene_tex.clone();
            mat.meta_tex = self.meta_tex.clone();
            mat.sim_tex = self.sim_tex.clone();
            mat.flow_tex = self.flow_tex.clone();
        }
        self.sim = WaterSim::new_blank(
            WaterSceneKind::Beach,
            view_w,
            view_h,
            sim_w,
            sim_h,
            self.scene_tex.clone(),
            self.meta_tex.clone(),
            self.sim_tex.clone(),
            self.flow_tex.clone(),
            Handle::default(),
        );
        self.view_w = view_w;
        self.view_h = view_h;
        self.sim_w = sim_w;
        self.sim_h = sim_h;
        self.view_scene = vec![0; view_w * view_h * 4];
        self.view_meta = default_meta(view_w * view_h * 4);
        self.view_flow = default_flow(view_w * view_h * 4);
        self.sim_style = vec![STYLE_OCEAN; sim_w * sim_h];
        self.sim_estuary = vec![0; sim_w * sim_h];
        self.wetness = vec![0.0; view_w * view_h];
        self.swash_pixels.clear();
        self.origin = (i32::MIN, i32::MIN);
        self.gx0 = 0;
        self.gy0 = 0;
        self.prev_jump = 0.0;
        self.prev_fall = false;
        self.prev_in_water = false;
        self.splash_cooldown = 0.0;
    }
}

/// Water style codes matching the original per-scene shaders. Encoded in `flow_tex.a` as
/// `style / 5 * 255` so the shader routes every pixel to the exact scene branch:
/// 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp.
pub(crate) const STYLE_OCEAN: u8 = 0;
pub(crate) const STYLE_BEACH: u8 = 1;
pub(crate) const STYLE_POND: u8 = 2;
pub(crate) const STYLE_CENOTE: u8 = 3;
pub(crate) const STYLE_RIVER: u8 = 4;
pub(crate) const STYLE_SWAMP: u8 = 5;
const STYLE_COUNT: f32 = 5.0;

/// One water pixel's classified state (derived from the smooth terrain sample).
#[derive(Clone, Copy)]
pub(crate) struct WaterInfo {
    /// Normalized water depth at this point (`0.0` waterline → `1.0` deepest).
    pub(crate) depth: f32,
    /// 0 Ocean, 1 Beach, 2 Pond, 3 Cenote, 4 River, 5 Swamp.
    pub(crate) style: u8,
    /// Unit-ish flow direction `(fx, fy)` in world axes.
    pub(crate) fx: f32,
    pub(crate) fy: f32,
    /// Normalized flow strength (`0.0..=1.0`).
    pub(crate) speed: f32,
    pub(crate) coast_water: bool,
    /// Shoreline alpha (1 = opaque water over the terrain's static water; 0..1 = the wavy
    /// expanded water edge blending onto sand/bank). Stored in `meta.a` for water pixels.
    pub(crate) fade: f32,
    /// Estuary / river-mouth blend (0 = pure ocean/lake or inland river, 1 = river mouth
    /// incursion). Stored in `scene.a` for world water pixels and read by the shader.
    pub(crate) estuary: f32,
}

/// Dominant biome from the coupled hydrology-aware partition used by `terrain_smooth`'s
/// painter (avoids the legacy synthetic `water_table` proxy in `Biome::from_climate` that
/// mislabelled wet lowland coasts as `GloamfenMarsh`).
#[inline]
fn coupled_biome(t: f32, m: f32, s: &Sample) -> Biome {
    let w = biome_weights_coupled(t, m, s.elev, s.slope_macro, s.water_table);
    let mut best = 0usize;
    for i in 1..Biome::COUNT {
        if w[i] > w[best] {
            best = i;
        }
    }
    Biome::ALL[best]
}

/// Normalized water at a world point `(x, y)` — the exact classifier the water tiles bake
/// with (coast/river field + the same world-anchored shoreline wobble), so gameplay depth
/// and the rendered water bands agree. `None` on dry land.
pub(crate) fn water_at(terrain: &SmoothTerrain, x: f32, y: f32) -> Option<WaterInfo> {
    let s = terrain.sample_at(x, y);
    let (t, m) = terrain.climate_point(x, y);
    let biome = coupled_biome(t, m, &s);
    classify_water(terrain, &s, x, y, biome)
}

pub(crate) fn classify_water(terrain: &SmoothTerrain, s: &Sample, wx: f32, wy: f32, biome: Biome) -> Option<WaterInfo> {
    // The macro coast/river fields are coarse (grid-stepped). Add a small two-octave
    // world-anchored noise wobble (±~4-10 px) to the water edge to hide the static
    // macro-grid staircase while keeping water on the actual sea side (never flooding
    // the beach/land!). Depth follows the terrain painter's formula (s.coast * 4.2) so
    // shallow bands, shoreline foam and breaking waves sit right at the true waterline.
    // The terrain painter draws a static near-white foam collar out to s.coast ≈ 0.0086
    // (depth = s.coast*4.2 < 0.036). Cover exactly that tight rim (+small wavy noise) so
    // the overlay hides the static collar without flooding the beach/land. Depth follows
    // the painter's formula (s.coast*4.2) so shallow bands, shore foam and breaking waves
    // sit right at the true waterline.
    let seed = terrain.seed() ^ 0x5EA1_7E57;
    let n1 = value_noise2(seed, wx * 0.035, wy * 0.035) - 0.5;
    let n2 = value_noise2(seed ^ 0x77, wx * 0.11, wy * 0.11) - 0.5;
    // Ragged estuary-front wobble (world-anchored low-frequency noise): tears the river/ocean
    // plume boundary into an organic front instead of a smooth ellipse (research: "Front Breakup").
    let est_n = value_noise2(seed ^ 0xE57A_1CE5, wx * 0.085, wy * 0.075) - 0.5;
    const STATIC_COLLAR: f32 = 0.0086;
    // Adaptive coast cover: always reach ~1.3 px past the terrain shoreline lip
    // (`flags.lip` row, which sits up to one world-px of coast gradient inland) on steep
    // coasts, while still covering the painter's static 0.0086 foam collar on gentle ones.
    let coast_cover = if s.coast > -0.06 && s.coast < 0.06 {
        let gy = (terrain.coast_signed_at(wx, wy + 1.0)
            - terrain.coast_signed_at(wx, wy - 1.0))
            .abs()
            * 0.5;
        STATIC_COLLAR + gy * 1.35
    } else {
        STATIC_COLLAR
    };
    // Wobble only expands the rim (never uncovers the static collar or shoreline lip).
    let wobble = (n1 * 0.004 + n2 * 0.0015 + 0.00275).max(0.0);
    let coast_n = s.coast + coast_cover + wobble;
    if coast_n > 0.0 {
        // River-mouth estuary/plume: a river reaching the sea carries its water look,
        // current and foam out into the ocean as a fan ~2 river widths long, with a
        // shallow mouth-bar shoal and a ragged foam front where fresh meets salt.
        let sr = s.river + est_n * 0.35;
        let estuary = (1.0 - smoothstep_f(0.90, 1.55, sr)).clamp(0.0, 1.0);
        let base_depth = (s.coast.max(0.0) * 4.2 + 0.012).clamp(0.01, 1.0);
        // Mouth-bar / deltaic shoal: slightly shallower around the mouth so breaking
        // swell churns there and the sandy bed shows through.
        let depth = (base_depth * (1.0 - 0.22 * estuary)).clamp(0.01, 1.0);
        let lake = terrain.is_lake_at(wx, wy);
        // Swamp water belongs only in inland marsh lakes/backwaters and slow marsh rivers —
        // never over open ocean or beach surf.
        let style = if lake {
            match biome {
                Biome::GloamfenMarsh => STYLE_SWAMP,
                Biome::Rainforest => STYLE_CENOTE,
                _ => STYLE_POND,
            }
        } else if depth < 0.30 {
            STYLE_BEACH
        } else {
            STYLE_OCEAN
        };
        // Carry the downstream river flow direction + speed into the sea plume.
        let (est_fx, est_fy, est_speed) = if estuary > 0.02 {
            let len = (s.flow_x * s.flow_x + s.flow_y * s.flow_y).sqrt();
            let (fx, fy) = if len > 0.01 {
                (s.flow_x / len, s.flow_y / len)
            } else {
                (0.0, 1.0)
            };
            let rd = (1.0 - s.river / 0.94).clamp(0.15, 1.0);
            (fx, fy, (0.32 + 0.68 * rd).clamp(0.25, 1.0))
        } else {
            (0.0, 0.0, 0.0)
        };
        // Inside the river channel the sea branch takes over the same continuous river
        // water; never run the shoreline alpha ramp there. coast_n stays under 0.0015 for
        // the first rows past the coast contour, so ramping alpha over river water left a
        // 1-2 px transparent seam straight across the channel (the dark "line" at the mouth).
        let river_edge_sea = 0.98 + (n1 * 0.10 + n2 * 0.03 + 0.065).max(0.0);
        let fade = if s.river < river_edge_sea {
            1.0
        } else {
            (coast_n / 0.0015).clamp(0.0, 1.0)
        };
        return Some(WaterInfo {
            depth,
            style,
            fx: est_fx,
            fy: est_fy,
            speed: est_speed,
            coast_water: true,
            fade,
            estuary,
        });
    }
    // River channel edge: always reach past the terrain river-water edge (s.river < 0.94)
    // plus its 1-2 px foam collar, with an organic wavy bank rim that only expands.
    let river_wobble = (n1 * 0.10 + n2 * 0.03 + 0.065).max(0.0);
    let river_edge = 0.98 + river_wobble;
    if s.river < river_edge {
        let t = ((river_edge - s.river) / (river_edge - 0.94)).clamp(0.0, 1.0);
        let river_depth = ((1.0 - s.river / 0.94).clamp(0.0, 1.0) + t * 0.06).clamp(0.01, 1.0);
        let len = (s.flow_x * s.flow_x + s.flow_y * s.flow_y).sqrt();
        let (fx, fy) = if len > 0.01 {
            (s.flow_x / len, s.flow_y / len)
        } else {
            (1.0, 0.0)
        };
        // River-side estuary fade: over the last ~0.16 coast units the river blends
        // into the sea palette/waves and its depth blends toward the shallow coastal mouth.
        let coast_up = smoothstep_f(-0.16, 0.0, s.coast);
        let sr = s.river + est_n * 0.35;
        let estuary = (coast_up * (1.0 - smoothstep_f(0.90, 1.55, sr)).clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let style = if biome == Biome::GloamfenMarsh && estuary < 0.35 {
            STYLE_SWAMP
        } else {
            STYLE_RIVER
        };
        let sea_depth = ((s.coast.max(0.0) * 4.2 + 0.012) * (1.0 - 0.22 * estuary)).clamp(0.01, 1.0);
        let depth = if estuary > 0.001 {
            (river_depth + (sea_depth.min(0.22) - river_depth) * estuary).clamp(0.01, 1.0)
        } else {
            river_depth
        };
        let speed = (0.30 + 0.70 * river_depth).clamp(0.25, 1.0);
        let fade = ((river_edge - s.river) / 0.02).clamp(0.0, 1.0);
        return Some(WaterInfo {
            depth,
            style,
            fx,
            fy,
            speed,
            coast_water: false,
            fade,
            estuary,
        });
    }
    None
}

fn bed_kind_for(wi: &WaterInfo, biome: Biome) -> BedKind {
    if wi.coast_water {
        return match wi.style {
            STYLE_SWAMP => BedKind::SwampBed,
            STYLE_CENOTE => BedKind::CenoteFloor,
            STYLE_POND => match biome {
                Biome::SnowyAlpine => {
                    if wi.depth < 0.24 {
                        BedKind::TarnBed
                    } else {
                        BedKind::FrozenLakeBed
                    }
                }
                Biome::BorealTaiga => BedKind::TarnBed,
                _ => BedKind::PondFloor,
            },
            STYLE_BEACH => BedKind::BeachShore,
            _ => {
                if wi.depth < 0.28 {
                    BedKind::BeachShore
                } else {
                    BedKind::OceanSeabed
                }
            }
        };
    }
    match biome {
        Biome::Rainforest => BedKind::CenoteFloor,
        Biome::SnowyAlpine | Biome::BorealTaiga => BedKind::TarnBed,
        Biome::GloamfenMarsh => {
            if wi.style == STYLE_SWAMP {
                BedKind::SwampBed
            } else {
                BedKind::Riverbed
            }
        }
        Biome::SunbakedDesert => BedKind::OasisBed,
        _ => {
            if wi.depth < 0.22 {
                BedKind::Creekbed
            } else {
                BedKind::Riverbed
            }
        }
    }
}

/// Smooth 2D value noise in `0..1` (world-anchored procedural helpers).
fn value_noise2(seed: u64, x: f32, y: f32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash01(seed, ix, iy);
    let b = hash01(seed, ix + 1, iy);
    let c = hash01(seed, ix, iy + 1);
    let d = hash01(seed, ix + 1, iy + 1);
    let l1 = a + (b - a) * ux;
    let l2 = c + (d - c) * ux;
    l1 + (l2 - l1) * uy
}

#[inline]
fn smoothstep_f(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Swamp duckweed / algae surface map for one water pixel: `(density, highlight, algae)`.
/// Mirrors the fixed Swamp scene's `view_swamp_veg` bake (ragged mats hugging shallow banks,
/// deep blackwater left clear) using world-anchored value noise.
fn swamp_duckweed(seed: u64, x: f32, y: f32, depth: f32) -> (f32, f32, f32) {
    if depth >= 0.36 {
        return (0.0, 0.0, 0.0);
    }
    let n_big = value_noise2(seed ^ 0x51, x * 0.046 + 3.1, y * 0.070 + 7.4);
    let n_med = value_noise2(seed ^ 0x52, x * 0.115 + 11.7, y * 0.150 + 2.9);
    let n_fine = value_noise2(seed ^ 0x53, x * 0.300 + 1.3, y * 0.360 + 5.2);
    let shallow_bias = (1.0 - depth / 0.36).clamp(0.0, 1.0);
    let v = n_big * 0.52 + n_med * 0.26 + n_fine * 0.12 + shallow_bias * 0.34 - 0.70;
    let dens = if v > 0.0 {
        let d = (v / 0.34).clamp(0.0, 1.0);
        let pit = hash01(seed ^ 0x54, (x as i32) * 5 + 3, (y as i32) * 3 + 7);
        if d < 0.75 && pit < 0.055 { 0.0 } else { d }
    } else {
        0.0
    };
    let g = (0.42 + (n_fine - 0.5) * 0.50).clamp(0.0, 1.0);
    let streak = value_noise2(seed ^ 0x55, x * 0.026 + 5.0, y * 0.130 + 9.0) * 0.58
        + value_noise2(seed ^ 0x56, x * 0.070 + 2.0, y * 0.240 + 4.0) * 0.42;
    let alg = if depth < 0.20 {
        ((streak - 0.56).clamp(0.0, 1.0) / 0.24).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (dens, g, alg)
}

/// Wave exposure for coastal beach water (0 sheltered .. 1 exposed surf): a world-noise
/// mix plus a shallow-water bias, matching the fixed Beach scene's `flow_tex.b` exposure.
fn beach_exposure(seed: u64, x: f32, y: f32, depth: f32) -> f32 {
    let n = value_noise2(seed ^ 0x71, x * 0.018 + 4.3, y * 0.018 + 1.7);
    (0.18 + 0.55 * n + 0.30 * (1.0 - depth)).clamp(0.0, 1.0)
}

/// 16×16 block size for coarse land colours / biomes.
const BLOCK_PX: usize = 16;
const BPS: usize = TILE / BLOCK_PX;

#[inline]
fn tone_of(cluster: f32) -> usize {
    if cluster > 0.18 {
        2
    } else if cluster < -0.38 {
        0
    } else {
        1
    }
}

/// Bake the water metadata of one 256×256 screen tile, reproducing the terrain painter's
/// column projection (`row = round(world_y - z(x, y))`, back-to-front overwrite order).
///
/// Columns are independent, so the scan can be split across a few scoped worker threads and
/// the resulting column slices merged into the tile buffers. When several tiles are missing
/// at once (`build_tiles_parallel`) each tile is baked single-threaded instead, so the work
/// is parallelised across tiles rather than nested inside each tile.
fn build_tile_water(terrain: &SmoothTerrain, tx: i32, ty: i32) -> TileWater {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 6)
        .min(TILE / 32);
    build_tile_water_threads(terrain, tx, ty, threads)
}

fn build_tile_water_threads(
    terrain: &SmoothTerrain,
    tx: i32,
    ty: i32,
    threads: usize,
) -> TileWater {
    let n = TILE * TILE;
    let x0 = tx * TILE_PX;
    let y0 = ty * TILE_PX;
    let bed_seed = terrain.seed() ^ 0xBED5_0001;

    // Default: dry land (solid, neutral flow, coarse land reflection colours).
    let mut meta = vec![0u8; n * 4];
    for px in meta.chunks_exact_mut(4) {
        px[0] = 255;
    }
    let mut flow = vec![0u8; n * 4];
    for px in flow.chunks_exact_mut(4) {
        px[0] = 128;
        px[1] = 128;
    }
    let mut scene = vec![0u8; n * 4];

    let x1 = x0 + TILE_PX;
    let nodes = NodeGrid::new(
        terrain,
        x0 as f32,
        y0 as f32 - 2.0,
        x1 as f32,
        y0 as f32 + TILE_PX as f32 + MAX_Z + 4.0,
    );
    let climate = ClimateGrid::new(
        terrain,
        x0 as f32,
        y0 as f32 - 2.0,
        x1 as f32,
        y0 as f32 + TILE_PX as f32 + MAX_Z + 4.0,
    );

    // Coarse land colours in 16×16 blocks for shoreline reflections only. Water pixels
    // sample continuous per-pixel climate + coupled hydrology below (no 16×16 blocks).
    let mut block_ground = vec![[[0u8; 3]; 3]; BPS * BPS];
    for by in 0..BPS {
        for bx in 0..BPS {
            let sx = x0 + (bx * BLOCK_PX + BLOCK_PX / 2) as i32;
            let sy = y0 + (by * BLOCK_PX + BLOCK_PX / 2) as i32;
            let s = nodes.sample_xy(sx as f32, sy as f32);
            let (t, m) = climate.at(sx as f32, sy as f32);
            let b = coupled_biome(t, m, &s);
            let bi = by * BPS + bx;
            let def = biome_def(b);
            block_ground[bi] = [def.ground[0], def.ground[1], def.ground[2]];
            let c = block_ground[bi][tone_of(s.cluster)];
            for ly in 0..BLOCK_PX {
                let row = by * BLOCK_PX + ly;
                let base = row * TILE + bx * BLOCK_PX;
                for lx in 0..BLOCK_PX {
                    let o = (base + lx) * 4;
                    scene[o] = c[0];
                    scene[o + 1] = c[1];
                    scene[o + 2] = c[2];
                    scene[o + 3] = 255;
                }
            }
        }
    }

    // Coarse water probe: skip the full scan on dry tiles.
    let mut has_water = false;
    'probe: for j in 0..=8 {
        for i in 0..=8 {
            let sx = x0 as f32 + i as f32 * 32.0;
            let sy = y0 as f32 - 8.0 + j as f32 * 35.0;
            if terrain.coast_signed_at(sx, sy) > -0.08
                || terrain.river_at(sx, sy).norm < 1.35
            {
                has_water = true;
                break 'probe;
            }
        }
    }
    if !has_water {
        return TileWater { meta, flow, scene };
    }

    // Column scan identical to the terrain painter: world y projects to screen row
    // `round(y - z(x, y))`; later (southerly) y overwrites earlier rows.
    let y_end = y0 + TILE_PX + WATER_MAX_Z;
    let threads = threads.clamp(1, TILE / 32);
    let chunk = TILE.div_ceil(threads);
    let mut parts: Vec<(usize, usize, Vec<u8>, Vec<u8>, Vec<u8>)> = Vec::new();
    std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        for t in 0..threads {
            let c0 = t * chunk;
            let c1 = (c0 + chunk).min(TILE);
            if c0 >= c1 {
                continue;
            }
            let nodes_ref = &nodes;
            let climate_ref = &climate;
            let ground_ref = &block_ground;
            jobs.push(scope.spawn(move || {
                scan_columns(
                    terrain,
                    nodes_ref,
                    climate_ref,
                    ground_ref,
                    bed_seed,
                    x0,
                    y0,
                    c0,
                    c1,
                    y_end,
                )
            }));
        }
        for j in jobs {
            parts.push(j.join().unwrap());
        }
    });
    for (c0, cols, pm, pf, ps) in parts {
        let len = cols * 4;
        for row in 0..TILE {
            let src = row * cols * 4;
            let dst = (row * TILE + c0) * 4;
            meta[dst..dst + len].copy_from_slice(&pm[src..src + len]);
            flow[dst..dst + len].copy_from_slice(&pf[src..src + len]);
            scene[dst..dst + len].copy_from_slice(&ps[src..src + len]);
        }
    }

    mark_beach_swash(&mut meta, &mut flow);

    TileWater { meta, flow, scene }
}

/// Direction index (0..7) for a step `(dx, dy)` from a sand pixel toward the nearest water.
fn dir_index(dx: i32, dy: i32) -> u8 {
    match (dx, dy) {
        (1, 0) => 0,
        (1, 1) => 1,
        (0, 1) => 2,
        (-1, 1) => 3,
        (-1, 0) => 4,
        (-1, -1) => 5,
        (0, -1) => 6,
        (1, -1) => 7,
        _ => 0,
    }
}

/// Resolve beach-band solid pixels into swash sand pixels: a multi-source BFS from the
/// tile's water pixels finds each sand pixel's distance (rows) and direction to the nearest
/// water, and only sand whose nearest water is ocean/beach (styles 0/1) is marked. The
/// shader reads meta.a (flag), meta.b (distance) and meta.g (direction) to run the swash.
fn mark_beach_swash(meta: &mut [u8], flow: &mut [u8]) {
    let n = TILE * TILE;
    // Propagate each pixel's nearest water source `(src_x, src_y)` so distance & direction
    // are Euclidean-smooth (curved shorelines) instead of blocky Chebyshev octagons.
    let mut dist_sq = vec![u32::MAX; n];
    let mut src_pos = vec![(0i16, 0i16); n];
    let mut src_style = vec![0u8; n];
    let mut queue = std::collections::VecDeque::new();
    for i in 0..n {
        if meta[i * 4] <= 127 {
            let x = (i % TILE) as i16;
            let y = (i / TILE) as i16;
            dist_sq[i] = 0;
            src_pos[i] = (x, y);
            src_style[i] = (flow[i * 4 + 3] as f32 / 255.0 * STYLE_COUNT).round() as u8;
            queue.push_back(i);
        }
    }
    const DIRS: [(i32, i32); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    while let Some(i) = queue.pop_front() {
        let x = (i % TILE) as i32;
        let y = (i / TILE) as i32;
        let (sx, sy) = src_pos[i];
        let st = src_style[i];
        for (dx, dy) in DIRS {
            let nx = x + dx;
            let ny = y + dy;
            if nx < 0 || ny < 0 || nx >= TILE as i32 || ny >= TILE as i32 {
                continue;
            }
            let ni = ny as usize * TILE + nx as usize;
            if meta[ni * 4] <= 127 {
                continue;
            }
            let rx = nx - sx as i32;
            let ry = ny - sy as i32;
            let nd2 = (rx * rx + ry * ry) as u32;
            if nd2 >= dist_sq[ni] {
                continue;
            }
            dist_sq[ni] = nd2;
            src_pos[ni] = (sx, sy);
            src_style[ni] = st;
            queue.push_back(ni);
        }
    }
    for i in 0..n {
        let o = i * 4;
        if meta[o] <= 127 || meta[o + 3] != 128 {
            continue;
        }
        let style = src_style[i];
        let d_euclid = (dist_sq[i] as f32).sqrt().round() as u32;
        if dist_sq[i] != u32::MAX && d_euclid <= 255 && (style == STYLE_OCEAN || style == STYLE_BEACH) {
            let x = (i % TILE) as i32;
            let y = (i / TILE) as i32;
            let (sx, sy) = src_pos[i];
            let to_w_x = (sx as i32 - x) as f32;
            let to_w_y = (sy as i32 - y) as f32;
            let inv = 1.0 / (to_w_x * to_w_x + to_w_y * to_w_y).sqrt().max(1.0);
            let ux = to_w_x * inv;
            let uy = to_w_y * inv;
            let d_idx = dir_index(to_w_x.signum() as i32, to_w_y.signum() as i32);
            meta[o + 3] = 255;
            meta[o + 2] = d_euclid as u8;
            meta[o + 1] = (d_idx as f32 / 7.0 * 255.0).round() as u8;
            // Exact unit vector pointing to the nearest water pixel (0.5 + 0.5 * dir),
            // used by both update_world_wetness and the shader's live beach swash run-up.
            flow[o] = ((0.5 + 0.5 * ux) * 255.0).round().clamp(0.0, 255.0) as u8;
            flow[o + 1] = ((0.5 + 0.5 * uy) * 255.0).round().clamp(0.0, 255.0) as u8;
            flow[o + 2] = 0;
        } else {
            meta[o + 3] = 0;
            meta[o + 2] = 0;
            meta[o + 1] = 0;
        }
    }
}

/// Write one water classification into local tile row `local_row` of a column slice.
#[allow(clippy::too_many_arguments)]
fn write_water_cell(
    meta: &mut [u8],
    flow: &mut [u8],
    scene: &mut [u8],
    cols: usize,
    x0: i32,
    y0: i32,
    col: usize,
    lc: usize,
    row: i32,
    wx: f32,
    wi: &WaterInfo,
    biome: Biome,
    bed_seed: u64,
) {
    if row < y0 || row >= y0 + TILE_PX {
        return;
    }
    let lr = (row - y0) as usize;
    let mi = (lr * cols + lc) * 4;
    let depth_b = ((wi.depth * 255.0).round() as u8).max(1);
    meta[mi] = 0;
    meta[mi + 1] = depth_b;
    // Water pixels carry the estuary/river-mouth blend in meta.b (0..230 → 0..0.90, kept
    // below the 0.93..0.97 lily-pad marker band). The world overlay disables the shoreline
    // mirror-distance pass that would otherwise use meta.b.
    meta[mi + 2] = (wi.estuary.clamp(0.0, 1.0) * 230.0).round() as u8;
    meta[mi + 3] = (wi.fade.clamp(0.0, 1.0) * 255.0).round() as u8;
    flow[mi + 3] = (wi.style as f32 / STYLE_COUNT * 255.0).round() as u8;
    match wi.style {
        STYLE_RIVER => {
            flow[mi] = ((0.5 + 0.5 * wi.fx.clamp(-1.0, 1.0)) * 255.0).round() as u8;
            flow[mi + 1] = ((0.5 + 0.5 * wi.fy.clamp(-1.0, 1.0)) * 255.0).round() as u8;
            flow[mi + 2] = (wi.speed.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        STYLE_SWAMP => {
            let (d, g, a) = swamp_duckweed(bed_seed, wx, row as f32, wi.depth);
            flow[mi] = (d * 255.0).round() as u8;
            flow[mi + 1] = (g * 255.0).round() as u8;
            flow[mi + 2] = (a * 255.0).round() as u8;
        }
        STYLE_BEACH => {
            if wi.speed > 0.02 {
                // Estuary sea cell: flow_tex carries the river current direction + speed
                // (world beach shader does not use flow_tex.b as exposure).
                flow[mi] = ((0.5 + 0.5 * wi.fx.clamp(-1.0, 1.0)) * 255.0).round() as u8;
                flow[mi + 1] = ((0.5 + 0.5 * wi.fy.clamp(-1.0, 1.0)) * 255.0).round() as u8;
                flow[mi + 2] = (wi.speed.clamp(0.0, 1.0) * 255.0).round() as u8;
            } else {
                flow[mi] = 128;
                flow[mi + 1] = 128;
                flow[mi + 2] = (beach_exposure(bed_seed, wx, row as f32, wi.depth) * 255.0).round() as u8;
            }
        }
        _ => {
            if wi.speed > 0.02 {
                flow[mi] = ((0.5 + 0.5 * wi.fx.clamp(-1.0, 1.0)) * 255.0).round() as u8;
                flow[mi + 1] = ((0.5 + 0.5 * wi.fy.clamp(-1.0, 1.0)) * 255.0).round() as u8;
                flow[mi + 2] = (wi.speed.clamp(0.0, 1.0) * 255.0).round() as u8;
            } else {
                flow[mi] = 128;
                flow[mi + 1] = 128;
                flow[mi + 2] = 0;
            }
        }
    }
    if wi.depth < 0.56 {
        let kind = bed_kind_for(wi, biome);
        let b = water_beds::pixel(bed_seed, kind, (x0 + col as i32) as f32, row as f32, wi.depth);
        scene[mi..mi + 4].copy_from_slice(&b);
    } else {
        scene[mi] = 24;
        scene[mi + 1] = 40;
        scene[mi + 2] = 52;
        scene[mi + 3] = 255;
    }
}

/// Write one solid-land cell into local tile row `row` of a column slice.
#[allow(clippy::too_many_arguments)]
fn write_solid_cell(
    meta: &mut [u8],
    flow: &mut [u8],
    scene: &mut [u8],
    cols: usize,
    y0: i32,
    lc: usize,
    row: i32,
    s: &Sample,
    ground: [u8; 3],
) {
    if row < y0 || row >= y0 + TILE_PX {
        return;
    }
    let lr = (row - y0) as usize;
    let mi = (lr * cols + lc) * 4;
    meta[mi] = 255;
    meta[mi + 1] = 0;
    meta[mi + 2] = 0;
    // Temporary beach-band flag (128): resolved to a swash sand pixel (255)
    // after the tile's nearest-water distance transform.
    meta[mi + 3] = if s.coast <= 0.0 && s.coast > -0.078 { 128 } else { 0 };
    flow[mi] = 128;
    flow[mi + 1] = 128;
    flow[mi + 2] = 0;
    flow[mi + 3] = 0;
    scene[mi] = ground[0];
    scene[mi + 1] = ground[1];
    scene[mi + 2] = ground[2];
    scene[mi + 3] = 255;
}

/// Write one solid cliff-wall row (solid meta, no swash flag: wall pixels are opaque
/// terrain art and must never receive sand swash).
#[allow(clippy::too_many_arguments)]
fn write_cliff_cell(
    meta: &mut [u8],
    flow: &mut [u8],
    scene: &mut [u8],
    cols: usize,
    y0: i32,
    lc: usize,
    row: i32,
    ground: [u8; 3],
) {
    if row < y0 || row >= y0 + TILE_PX {
        return;
    }
    let lr = (row - y0) as usize;
    let mi = (lr * cols + lc) * 4;
    meta[mi] = 255;
    meta[mi + 1] = 0;
    meta[mi + 2] = 0;
    meta[mi + 3] = 0;
    flow[mi] = 128;
    flow[mi + 1] = 128;
    flow[mi + 2] = 0;
    flow[mi + 3] = 0;
    scene[mi] = ground[0];
    scene[mi + 1] = ground[1];
    scene[mi + 2] = ground[2];
    scene[mi + 3] = 255;
}

/// Scan one column slice `[c0, c1)` of a tile, returning its own buffers laid out as
/// `TILE rows × (c1 - c0) columns`.
///
/// Mirrors `crates/terrain_smooth/src/paint.rs`'s scan exactly:
/// * A steep descent only becomes a cliff wall when `find_wall_runs` would accept it
///   (`base_row >= top_row + 4`). Small steps (like the 1.9 px coastline drop) are NOT
///   cliff walls: `paint.rs` stretches the current (sea) sample's ground across the
///   skipped rows, so we stretch the current sample's water classification there too.
///   (Previously filling every `drop > 1.8` gap as a solid cliff punched transparent
///   seams into the water overlay along every coast — the "crack" artifact.)
/// * Valid cliff-wall runs are filled solid (the terrain cliff art shows through).
#[allow(clippy::too_many_arguments)]
fn scan_columns(
    terrain: &SmoothTerrain,
    nodes: &NodeGrid,
    climate: &ClimateGrid,
    block_ground: &[[[u8; 3]; 3]],
    bed_seed: u64,
    x0: i32,
    y0: i32,
    c0: usize,
    c1: usize,
    y_end: i32,
) -> (usize, usize, Vec<u8>, Vec<u8>, Vec<u8>) {
    let cols = c1 - c0;
    let n = TILE * cols;
    let mut meta = vec![0u8; n * 4];
    for px in meta.chunks_exact_mut(4) {
        px[0] = 255;
    }
    let mut flow = vec![0u8; n * 4];
    for px in flow.chunks_exact_mut(4) {
        px[0] = 128;
        px[1] = 128;
    }
    let mut scene = vec![0u8; n * 4];

    // Default coarse land colours for every row of this column slice.
    for row in 0..TILE {
        let block_row = (row / BLOCK_PX) * BPS;
        for col in c0..c1 {
            let lc = col - c0;
            let bi = block_row + col / BLOCK_PX;
            let o = (row * cols + lc) * 4;
            let c = block_ground[bi][1];
            scene[o] = c[0];
            scene[o + 1] = c[1];
            scene[o + 2] = c[2];
            scene[o + 3] = 255;
        }
    }

    let sample_y0 = y0 - 1;
    let len = (y_end - sample_y0 + 1).max(2) as usize;
    let mut samples = vec![Sample::default(); len];
    let mut zs = vec![0.0f32; len];
    let mut rows = vec![0i32; len];

    for col in c0..c1 {
        let lc = col - c0;
        let wx = (x0 + col as i32) as f32;
        for i in 0..len {
            let wy = (sample_y0 + i as i32) as f32;
            let s = nodes.sample_xy(wx, wy);
            let z = height_of(&s);
            samples[i] = s;
            zs[i] = z;
            rows[i] = (wy - z).round() as i32;
        }

        // Detect cliff wall runs exactly like `find_wall_runs` in `paint.rs`:
        // consecutive steep steps (`drop > 1.8`) grouped into one run, accepted only
        // when the total projected drop spans at least 4 screen rows.
        let mut role = vec![0u8; len];
        let mut k = 1usize;
        while k + 1 < len {
            if zs[k] - zs[k + 1] > 1.8 {
                let i0 = k;
                let mut i1 = k;
                while i1 + 2 < len && zs[i1 + 1] - zs[i1 + 2] > 1.8 {
                    i1 += 1;
                }
                let top_row = rows[i0];
                let base_row = rows[i1 + 1];
                if base_row >= top_row + 4 {
                    for kk in (i0 + 1)..=i1 {
                        role[kk] = 1;
                    }
                    role[i1 + 1] = 2;
                }
                k = i1 + 2;
            } else {
                k += 1;
            }
        }

        let mut prev_row = rows[0];
        for idx in 1..len {
            let row = rows[idx];
            let s = &samples[idx];
            let wy = (sample_y0 + idx as i32) as f32;
            let role_idx = role[idx];

            if role_idx != 0 {
                // Valid cliff-wall run: fill the skipped rows as solid cliff wall
                // (role 1 fills up to and including `row`; role 2 up to `row - 1`,
                // then draws the base row).
                let wall_end = if role_idx == 1 { row } else { row - 1 };
                let r0 = (prev_row + 1).max(y0);
                let r1 = wall_end.min(y0 + TILE_PX - 1);
                if r0 <= r1 {
                    let bi_base = col / BLOCK_PX;
                    for r in r0..=r1 {
                        let lr = (r - y0) as usize;
                        let bi = (lr / BLOCK_PX) * BPS + bi_base;
                        let c = block_ground[bi][tone_of(s.cluster)];
                        write_cliff_cell(&mut meta, &mut flow, &mut scene, cols, y0, lc, r, c);
                    }
                }
                if role_idx == 2 {
                    let _ = wy;
                    let local_row = row.clamp(y0, y0 + TILE_PX - 1);
                    let bi = ((local_row - y0) as usize / BLOCK_PX) * BPS + col / BLOCK_PX;
                    let biome = if s.coast > -0.10 || s.river < 1.35 {
                        let (t, m) = climate.at(wx, wy);
                        coupled_biome(t, m, s)
                    } else {
                        Biome::EmeraldMeadow
                    };
                    let ground = block_ground[bi][tone_of(s.cluster)];
                    if let Some(wi) = classify_water(terrain, s, wx, wy, biome) {
                        write_water_cell(
                            &mut meta, &mut flow, &mut scene, cols, x0, y0, col, lc,
                            row, wx, &wi, biome, bed_seed,
                        );
                    } else {
                        write_solid_cell(&mut meta, &mut flow, &mut scene, cols, y0, lc, row, s, ground);
                    }
                }
                prev_row = row;
                continue;
            }

            // Non-wall sample: mirror `paint.rs`'s stretched ground over skipped rows
            // (row > prev_row + 1) using the CURRENT sample's classification, then
            // write the current row itself.
            let water_here = if s.coast > -0.10 || s.river < 1.35 {
                let (t, m) = climate.at(wx, wy);
                let biome = coupled_biome(t, m, s);
                classify_water(terrain, s, wx, wy, biome).map(|wi| (wi, biome))
            } else {
                None
            };
            if row > prev_row + 1 {
                let r0 = (prev_row + 1).max(y0);
                let r1 = (row - 1).min(y0 + TILE_PX - 1);
                if r0 <= r1 {
                    if let Some((wi, biome)) = water_here {
                        for r in r0..=r1 {
                            write_water_cell(
                                &mut meta, &mut flow, &mut scene, cols, x0, y0, col, lc,
                                r, wx, &wi, biome, bed_seed,
                            );
                        }
                    } else {
                        for r in r0..=r1 {
                            let lr = (r - y0) as usize;
                            let bir = (lr / BLOCK_PX) * BPS + col / BLOCK_PX;
                            let c = block_ground[bir][tone_of(s.cluster)];
                            write_solid_cell(&mut meta, &mut flow, &mut scene, cols, y0, lc, r, s, c);
                        }
                    }
                }
            }
            prev_row = row;

            if row < y0 || row > y0 + TILE_PX - 1 {
                continue;
            }
            let local_row = (row - y0) as usize;
            let bi = (local_row / BLOCK_PX) * BPS + col / BLOCK_PX;
            match water_here {
                Some((wi, biome)) => {
                    write_water_cell(
                        &mut meta, &mut flow, &mut scene, cols, x0, y0, col, lc,
                        row, wx, &wi, biome, bed_seed,
                    );
                }
                None => {
                    let c = block_ground[bi][tone_of(s.cluster)];
                    write_solid_cell(&mut meta, &mut flow, &mut scene, cols, y0, lc, row, s, c);
                }
            }
        }
    }
    (c0, cols, meta, flow, scene)
}

fn shift_sim_waves(sim: &mut WaterSim, dx: i32, dy: i32) {
    let w = sim.width;
    let h = sim.height;
    let mut nc = vec![0.0f32; w * h];
    let mut np = vec![0.0f32; w * h];
    let mut nf = vec![0.0f32; w * h];
    for y in 0..h as i32 {
        let sy = y + dy;
        if sy < 0 || sy >= h as i32 {
            continue;
        }
        for x in 0..w as i32 {
            let sx = x + dx;
            if sx < 0 || sx >= w as i32 {
                continue;
            }
            let dst = y as usize * w + x as usize;
            let src = sy as usize * w + sx as usize;
            if sim.solid[dst] {
                continue;
            }
            nc[dst] = sim.curr[src];
            np[dst] = sim.prev[src];
            nf[dst] = sim.foam[src];
        }
    }
    sim.curr = nc;
    sim.prev = np;
    sim.foam = nf;
}

fn sync_sim_fields(
    sim: &mut WaterSim,
    view_meta: &[u8],
    view_flow: &[u8],
    sim_style: &mut [u8],
    sim_estuary: &mut Vec<u8>,
) {
    let sw = sim.width;
    let sh = sim.height;
    let vw = sim.view_w;
    let vh = sim.view_h;
    if sim_estuary.len() != sw * sh {
        sim_estuary.resize(sw * sh, 0);
    }
    for sy in 0..sh {
        for sx in 0..sw {
            let vx = sx * vw / sw;
            let vy = sy * vh / sh;
            let mi = (vy * vw + vx) * 4;
            let si = sy * sw + sx;
            let solid = view_meta[mi] > 127;
            sim.solid[si] = solid;
            sim.depth[si] = if solid {
                0.0
            } else {
                view_meta[mi + 1] as f32 / 255.0
            };
            let style = (view_flow[mi + 3] as f32 / 255.0 * STYLE_COUNT).round() as u8;
            if si < sim_style.len() {
                sim_style[si] = style;
            }
            if si < sim_estuary.len() {
                sim_estuary[si] = if solid { 0 } else { view_meta[mi + 2] };
            }
            let sp = view_flow[mi + 2] as f32 / 255.0;
            // Only river water has a current field; swamp flow_tex carries duckweed and
            // beach flow_tex carries wave exposure, so neither may drive PDE advection.
            if !solid && style == STYLE_RIVER && sp > 0.02 {
                sim.flow_x[si] = (view_flow[mi] as f32 / 255.0) * 2.0 - 1.0;
                sim.flow_y[si] = (view_flow[mi + 1] as f32 / 255.0) * 2.0 - 1.0;
                sim.flow_speed[si] = sp;
            } else {
                sim.flow_x[si] = 0.0;
                sim.flow_y[si] = 0.0;
                sim.flow_speed[si] = 0.0;
            }
        }
    }
    // Smooth sim.depth (2-pass water-only 3x3 box blur) so injected ocean swells follow
    // organic curved depth contours instead of the coarse 40 px macro hydrology grid.
    let mut tmp = sim.depth.clone();
    for _pass in 0..2 {
        for sy in 0..sh {
            for sx in 0..sw {
                let si = sy * sw + sx;
                if sim.solid[si] {
                    tmp[si] = 0.0;
                    continue;
                }
                let mut sum = sim.depth[si];
                let mut cnt = 1.0f32;
                for oy in -1isize..=1 {
                    for ox in -1isize..=1 {
                        if ox == 0 && oy == 0 {
                            continue;
                        }
                        let nx = sx as isize + ox;
                        let ny = sy as isize + oy;
                        if nx < 0 || ny < 0 || nx >= sw as isize || ny >= sh as isize {
                            continue;
                        }
                        let ni = ny as usize * sw + nx as usize;
                        if !sim.solid[ni] {
                            sum += sim.depth[ni];
                            cnt += 1.0;
                        }
                    }
                }
                tmp[si] = sum / cnt;
            }
        }
        sim.depth.copy_from_slice(&tmp);
    }
}

/// Isolate Ocean/Beach surf physics from inland water bodies on the shared PDE grid:
/// `WaterSim` runs in `Beach` mode so Ocean/Beach get lively rollers and trailing foam,
/// while Rivers, Ponds/Cenotes and Swamps get strong per-cell damping and strict foam
/// clamping so ocean waves never leak into estuaries and inland lakes stay calm.
fn damp_non_sea_cells(sim: &mut WaterSim, sim_style: &[u8], sim_estuary: &[u8]) {
    let n = sim.curr.len().min(sim_style.len());
    for i in 0..n {
        if sim.solid[i] {
            continue;
        }
        match sim_style[i] {
            STYLE_OCEAN | STYLE_BEACH => {}
            STYLE_RIVER => {
                // Rivers flow; only brief local splashes ripple before settling. At an
                // estuary mouth (`estuary` → 1) keep waves/foam lively so ocean swell can
                // churn where the river current meets the sea.
                let e = if i < sim_estuary.len() {
                    sim_estuary[i] as f32 / 255.0
                } else {
                    0.0
                };
                let damp = 0.968 + 0.022 * e;
                sim.curr[i] *= damp;
                sim.prev[i] *= damp;
                sim.foam[i] *= 0.78 + 0.14 * e;
                let foam_floor = 0.14 * (1.0 - e);
                if sim.foam[i] < foam_floor {
                    sim.foam[i] = 0.0;
                }
            }
            STYLE_POND | STYLE_CENOTE => {
                // Lakes / ponds / cenotes stay mirror-calm except for subtle player ripples.
                sim.curr[i] *= 0.945;
                sim.prev[i] *= 0.945;
                sim.foam[i] *= 0.65;
                if sim.foam[i] < 0.22 {
                    sim.foam[i] = 0.0;
                }
            }
            STYLE_SWAMP => {
                // Swamps are thick still blackwater: no wave propagation, no whitewater.
                sim.curr[i] *= 0.90;
                sim.prev[i] *= 0.90;
                sim.foam[i] = 0.0;
            }
            _ => {}
        }
    }
}

impl WorldWater {
    /// Compose the `view_w × view_h` view buffers (terrain + water metadata + bed art) for
    /// the view whose top-left screen corner is `(ox, oy)`.
    fn compose_view(&mut self, _terrain: &SmoothTerrain, ox: i32, oy: i32) {
        let vw = self.view_w;
        let vh = self.view_h;
        let tx0 = ox.div_euclid(TILE_PX);
        let tx1 = (ox + vw as i32 - 1).div_euclid(TILE_PX);
        let ty0 = oy.div_euclid(TILE_PX);
        let ty1 = (oy + vh as i32 - 1).div_euclid(TILE_PX);

        // Keep the view tiles plus a one-tile prefetch ring around them.
        self.tiles.retain(|&(tx, ty), _| {
            tx >= tx0 - 1 && tx <= tx1 + 1 && ty >= ty0 - 1 && ty <= ty1 + 1
        });

        let meta = &mut self.view_meta;
        let flow = &mut self.view_flow;
        let scene = &mut self.view_scene;
        for vy in 0..vh {
            let sy = oy + vy as i32;
            let ty = sy.div_euclid(TILE_PX);
            let ly = sy.rem_euclid(TILE_PX) as usize;
            let mut vx = 0usize;
            let mut sx = ox;
            while vx < vw {
                let tx = sx.div_euclid(TILE_PX);
                let lx = sx.rem_euclid(TILE_PX) as usize;
                let take = (TILE - lx).min(vw - vx);
                if let Some(tile) = self.tiles.get(&(tx, ty)) {
                    let src = (ly * TILE + lx) * 4;
                    let dst = (vy * vw + vx) * 4;
                    let len = take * 4;
                    meta[dst..dst + len].copy_from_slice(&tile.meta[src..src + len]);
                    flow[dst..dst + len].copy_from_slice(&tile.flow[src..src + len]);
                    scene[dst..dst + len].copy_from_slice(&tile.scene[src..src + len]);
                } else {
                    // Not built yet (should be rare: visible tiles are built synchronously):
                    // fall back to dry land so nothing from an older view leaks through.
                    let dst = (vy * vw + vx) * 4;
                    for i in 0..take {
                        let d = dst + i * 4;
                        meta[d] = 255;
                        meta[d + 1] = 0;
                        meta[d + 2] = 0;
                        meta[d + 3] = 0;
                        flow[d] = 128;
                        flow[d + 1] = 128;
                        flow[d + 2] = 0;
                        flow[d + 3] = 0;
                        scene[d] = 48;
                        scene[d + 1] = 72;
                        scene[d + 2] = 48;
                        scene[d + 3] = 255;
                    }
                }
                vx += take;
                sx += take as i32;
            }
        }

        // (meta.b carries the estuary blend for water pixels; the shoreline mirror pass
        // that used to overwrite it is disabled in world mode.)
    }

    /// Build the given missing tiles in parallel (scoped threads, one worker per tile up to
    /// 6) and insert them into the cache. Used for the visible view and the one-tile
    /// prefetch ring so a boundary crossing bakes all newly needed tiles in one frame.
    fn build_tiles_parallel(&mut self, terrain: &SmoothTerrain, coords: &[(i32, i32)]) {
        if coords.is_empty() {
            return;
        }
        if coords.len() == 1 {
            let (tx, ty) = coords[0];
            let tw = build_tile_water(terrain, tx, ty);
            self.tiles.insert((tx, ty), tw);
            return;
        }
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .clamp(1, 6)
            .min(coords.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        let mut built: Vec<(i32, i32, TileWater)> = Vec::with_capacity(coords.len());
        std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for _ in 0..workers {
                let next_ref = &next;
                jobs.push(scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let i = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= coords.len() {
                            break;
                        }
                        let (tx, ty) = coords[i];
                        local.push((tx, ty, build_tile_water_threads(terrain, tx, ty, 1)));
                    }
                    local
                }));
            }
            for j in jobs {
                built.extend(j.join().unwrap());
            }
        });
        for (tx, ty, tw) in built {
            self.tiles.insert((tx, ty), tw);
        }
    }

    /// Build every tile the 480×270 view currently needs. Called whenever the view moves to
    /// a new origin (including teleports and seed changes) so no visible tile is missing.
    fn build_visible_tiles(&mut self, terrain: &SmoothTerrain, ox: i32, oy: i32) {
        let tx0 = ox.div_euclid(TILE_PX);
        let tx1 = (ox + self.view_w as i32 - 1).div_euclid(TILE_PX);
        let ty0 = oy.div_euclid(TILE_PX);
        let ty1 = (oy + self.view_h as i32 - 1).div_euclid(TILE_PX);
        let mut missing = Vec::new();
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                if !self.tiles.contains_key(&(tx, ty)) {
                    missing.push((tx, ty));
                }
            }
        }
        self.build_tiles_parallel(terrain, &missing);
    }

    /// Build any missing tiles from the one-tile prefetch ring around the view so tiles
    /// about to scroll on screen are already baked. No-op once the ring is complete.
    fn prefetch_ring(&mut self, terrain: &SmoothTerrain, ox: i32, oy: i32) {
        let tx0 = ox.div_euclid(TILE_PX) - 1;
        let tx1 = (ox + self.view_w as i32 - 1).div_euclid(TILE_PX) + 1;
        let ty0 = oy.div_euclid(TILE_PX) - 1;
        let ty1 = (oy + self.view_h as i32 - 1).div_euclid(TILE_PX) + 1;
        let mut missing = Vec::new();
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                if !self.tiles.contains_key(&(tx, ty)) {
                    missing.push((tx, ty));
                }
            }
        }
        self.build_tiles_parallel(terrain, &missing);
    }

    /// Upload only the flow texture (used each frame for the live beach wetness alpha).
    fn upload_flow(&self, images: &mut Assets<Image>) {
        if let Some(mut img) = images.get_mut(&self.flow_tex) {
            if let Some(data) = img.data.as_mut() {
                if data.len() == self.view_flow.len() {
                    data.copy_from_slice(&self.view_flow);
                }
            }
        }
    }

    fn upload_view(&self, images: &mut Assets<Image>) {
        if let Some(mut img) = images.get_mut(&self.meta_tex) {
            if let Some(data) = img.data.as_mut() {
                if data.len() == self.view_meta.len() {
                    data.copy_from_slice(&self.view_meta);
                }
            }
        }
        if let Some(mut img) = images.get_mut(&self.flow_tex) {
            if let Some(data) = img.data.as_mut() {
                if data.len() == self.view_flow.len() {
                    data.copy_from_slice(&self.view_flow);
                }
            }
        }
        if let Some(mut img) = images.get_mut(&self.scene_tex) {
            if let Some(data) = img.data.as_mut() {
                if data.len() == self.view_scene.len() {
                    data.copy_from_slice(&self.view_scene);
                }
            }
        }
    }
}

/// Shift the view-space wetness field with the camera so wet sand stays anchored to the
/// world (new[x, y] = old[x + dx, y + dy]; newly exposed cells start dry).
fn shift_wetness(wet: &mut [f32], vw: usize, vh: usize, dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    let mut out = vec![0.0f32; vw * vh];
    for y in 0..vh as i32 {
        let sy = y + dy;
        if sy < 0 || sy >= vh as i32 {
            continue;
        }
        for x in 0..vw as i32 {
            let sx = x + dx;
            if sx < 0 || sx >= vw as i32 {
                continue;
            }
            out[y as usize * vw + x as usize] = wet[sy as usize * vw + sx as usize];
        }
    }
    wet.copy_from_slice(&out);
}

/// Calm, world-anchored shore-lap rhythm shared bit-for-bit with the shader's
/// `world_shore_lap` (`src/water_pixel.wesl`): returns `(rise, lobe)`.
/// * `rise` — 0..1 smooth lapping pulse (no PDE waves; the ocean is calm).
/// * `lobe` — 0.25..1 low-frequency alongshore variation of the swash reach.
///
/// Uses only plain `sin` of the world screen coordinates, so Rust and WGSL agree
/// exactly and soaked sand always lines up with the visible swash tongue.
fn shore_lap(wx: f32, wy: f32, t: f32) -> (f32, f32) {
    let phase = t * 1.15
        + 1.9 * (wx * 0.028 + wy * 0.021 + 1.7).sin()
        + 0.9 * (wx * 0.061 - wy * 0.037 + 0.4).sin();
    let lap = 0.5 + 0.5 * phase.sin();
    let rise = smoothstep_f(0.30, 0.78, lap);
    let lobe = (0.55
        + 0.28 * (wx * 0.025 + wy * 0.018 + 1.3).sin()
        + 0.17 * (wx * 0.055 - wy * 0.030 - 0.6).sin())
    .clamp(0.25, 1.0);
    (rise, lobe)
}

/// Edge-triggered wading splash state machine: returns true on the frame the explorer
/// steps into water deep enough to splash (`deep`), with a short cooldown so shoreline
/// flicker can't machine-gun bursts. Updates the wading state + cooldown in place.
fn take_entry_splash(prev_deep: &mut bool, cooldown: &mut f32, deep: bool, dt: f32) -> bool {
    *cooldown = (*cooldown - dt.max(0.0)).max(0.0);
    let entered = deep && !*prev_deep && *cooldown <= 0.0;
    if entered {
        *cooldown = 0.55;
    }
    *prev_deep = deep;
    entered
}

/// Advances the open-world beach-sand wetness field: every sand pixel's calm swash lap soaks
/// it to freshly wet, while previously soaked sand dries slowly (outer run-up first). The
/// swash reach mirrors the shader's world beach swash (`world_shore_lap`: world-anchored
/// calm lapping, no PDE waves). A wading explorer also leaves a wet halo around their feet
/// (`wade = Some((view_x, view_y, depth))`) so stepping out of shallow water leaves damp
/// footprints/trail that dry with the rest of the field. Wetness is packed into
/// `flow_tex.a` for solid beach pixels so the shader darkens the sand and leaves residue.
fn update_world_wetness(state: &mut WorldWater, dt: f32, wade: Option<(f32, f32, f32)>) -> bool {
    let vw = state.view_w;
    let n = vw * state.view_h;
    if state.wetness.len() != n {
        state.wetness.resize(n, 0.0);
    }
    // Refill the scratch swash list from the current view metadata (one linear scan of the
    // meta bytes). Wetness only lives on solid beach-swash pixels, so everything below
    // visits just that sparse band; an inland view with no swash sand exits right here and
    // skips the three full-view passes entirely.
    {
        let WorldWater {
            view_meta,
            swash_pixels,
            wetness,
            ..
        } = &mut *state;
        swash_pixels.clear();
        // Clean wetness that no longer sits on a solid beach-swash pixel (the view scrolled
        // or the pixel became water): wetness must never linger on water pixels.
        for (i, w) in wetness.iter_mut().enumerate() {
            if *w > 0.0 {
                let o = i * 4;
                if view_meta[o] <= 127 || view_meta[o + 3] <= 127 {
                    *w = 0.0;
                }
            }
        }
        for (i, px) in view_meta.chunks_exact(4).enumerate() {
            if px[0] > 127 && px[3] > 127 {
                swash_pixels.push(i as u32);
            }
        }
        if swash_pixels.is_empty() {
            return false;
        }
    }
    let dt = dt.max(0.0);

    // 1. Dry: per-pixel rate depends on distance up the beach (high-water edge dries first)
    //    with a gentle per-column chop so the retreating wet edge stays ragged.
    for idx in 0..state.swash_pixels.len() {
        let i = state.swash_pixels[idx] as usize;
        let w = state.wetness[i];
        if w <= 0.0 {
            continue;
        }
        let o = i * 4;
        let dist_up = state.view_meta[o + 2] as f32;
        let depth_t = (dist_up / BEACH_WET_MAX_REACH).clamp(0.0, 1.0);
        let vx = (i % vw) as f32;
        let vy = (i / vw) as f32;
        let chop = 0.82 + 0.36 * value_noise2(0x0BEA_C401, vx * 0.045, 7.7 + vy * 0.006);
        let dry_secs = BEACH_WET_DRY_SECS * (0.55 + 0.45 * (1.0 - depth_t)) * chop;
        state.wetness[i] = (w - dt / dry_secs.max(0.2)).max(0.0);
    }

    // 2. Soak: the calm shore lap resets every sand pixel it covers to freshly wet.
    //    `rise`/`lobe`/`reach` match `world_shore_lap` in the shader exactly.
    let elapsed = state.sim.elapsed;
    for idx in 0..state.swash_pixels.len() {
        let i = state.swash_pixels[idx] as usize;
        let o = i * 4;
        let dist_up = state.view_meta[o + 2] as f32;
        if dist_up <= 0.0 || dist_up > BEACH_WET_MAX_REACH {
            continue;
        }
        let vx = (i % vw) as f32;
        let vy = (i / vw) as f32;
        // World screen coords (matches the shader's `wpos` & swash reach formula!).
        let wx_f = (state.origin.0 as f32) + vx + 0.5;
        let wy_f = (state.origin.1 as f32) + vy + 0.5;
        let (rise, lobe) = shore_lap(wx_f, wy_f, elapsed);
        if rise <= 0.28 {
            continue;
        }
        let rm = 2.0 + 8.5 * lobe;
        let reach = 1.0 + (rm - 1.0) * rise;
        if dist_up <= reach {
            state.wetness[i] = 1.0;
        }
    }

    // 2b. Wading wet halo: water running off the explorer wets solid beach sand around
    //     their feet (persistent damp footprints/trail near the shoreline, no wave needed).
    if let Some((sx, sy, depth)) = wade {
        let fresh = (0.92 - 0.20 * depth.clamp(0.0, 0.36)).clamp(0.72, 0.92);
        let cx = sx.round() as i32;
        let cy = sy.round() as i32;
        for dy in -5..=5 {
            let yy = cy + dy;
            if yy < 0 || yy >= state.view_h as i32 {
                continue;
            }
            for dx in -5..=5 {
                let xx = cx + dx;
                if xx < 0 || xx >= vw as i32 {
                    continue;
                }
                let o = (yy as usize * vw + xx as usize) * 4;
                if state.view_meta[o] <= 127 || state.view_meta[o + 3] <= 127 {
                    continue;
                }
                let fx = xx as f32 + 0.5 - sx;
                let fy = (yy as f32 + 0.5 - sy) * 1.55;
                let d = (fx * fx + fy * fy).sqrt();
                if d > 5.0 {
                    continue;
                }
                let fall = 1.0 - (d / 5.0) * 0.35;
                let i = yy as usize * vw + xx as usize;
                state.wetness[i] = state.wetness[i].max(fresh * fall);
            }
        }
    }

    // 3. Pack wetness into flow_tex.a for solid beach pixels only (water pixels keep
    //    their style byte in flow.a untouched!). Returns true only when a packed byte
    //    actually changed, so the caller can skip re-uploading the flow texture on the
    //    frames where the sand is already dry/soaked and nothing moved.
    let mut changed = false;
    for idx in 0..state.swash_pixels.len() {
        let i = state.swash_pixels[idx] as usize;
        let o = i * 4;
        let packed = (state.wetness[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        if state.view_flow[o + 3] != packed {
            state.view_flow[o + 3] = packed;
            changed = true;
        }
    }
    changed
}

#[allow(clippy::too_many_arguments)]
fn update_world_water(
    time: Res<Time>,
    mut commands: Commands,
    world: Option<Res<SmoothWorld>>,
    rig: Option<Res<CameraRig>>,
    explorer: Option<Res<Explorer>>,
    mut interactions: ResMut<WaterInteractionQueue>,
    images: Option<ResMut<Assets<Image>>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<WorldWaterMaterial>>>,
    state: Option<ResMut<WorldWater>>,
    mut quad_q: Query<&mut Transform, With<WorldWaterQuad>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    // Grouped so the system stays within Bevy's function-parameter limit.
    optional: (
        Option<Res<SkyState>>,
        Option<Res<super::sky::TerrainSky>>,
        Option<Res<super::shader_fx::TerrainFxState>>,
        Option<Res<super::weather::WeatherSystem>>,
        Option<Res<super::shader_fx::TerrainFxConfig>>,
    ),
) {
    let (sky_shared, terrain_sky, terrain_fx, weather_shared, fx_cfg) = optional;
    let (Some(world), Some(rig), Some(explorer)) = (world, rig, explorer) else {
        return;
    };
    let (Some(images), Some(meshes), Some(materials)) = (images, meshes, materials) else {
        return;
    };
    let Some(mut state) = state else {
        let mut images = images.into_inner();
        let mut meshes = meshes.into_inner();
        let mut materials = materials.into_inner();
        let (view_w, view_h) = desired_view_extents(&window_q, rig.coverage_zoom());
        let st = WorldWater::new(
            &world,
            &rig,
            &mut images,
            &mut meshes,
            &mut materials,
            &mut commands,
            view_w,
            view_h,
        );
        commands.insert_resource(st);
        return;
    };
    let images = images.into_inner();
    let materials = materials.into_inner();
    let state = &mut *state;

    // Keep the overlay covering the whole viewport: grow/shrink the water view with the
    // window aspect and camera zoom. `coverage_zoom` is the smaller of the tweened and
    // target zoom, so a zoom-out grows immediately while a zoom-in only shrinks once the
    // camera has settled — the overlay never uncovers the view mid-tween.
    let (desired_w, desired_h) = desired_view_extents(&window_q, rig.coverage_zoom());
    if state.view_w != desired_w || state.view_h != desired_h {
        state.resize(desired_w, desired_h, &mut *images, &mut *materials);
    }

    let dt = time.delta_secs().min(0.05);
    let terrain = &world.terrain;

    let cam_x = rig.snapped.0;
    let cam_y = rig.snapped.1;
    let ox = cam_x.round() as i32 - (state.view_w as i32) / 2;
    let oy = cam_y.round() as i32 - (state.view_h as i32) / 2;

    if let Ok(mut tr) = quad_q.single_mut() {
        tr.translation = Vec3::new(cam_x, -cam_y, WATER_Z);
        tr.scale = Vec3::new(state.view_w as f32, state.view_h as f32, 1.0);
    }

    // New seed: drop cached tile maps and waves, force recomposition.
    if state.seed != world.seed {
        state.seed = world.seed;
        state.tiles.clear();
        state.sim.reset_waves();
        state.origin = (i32::MIN, i32::MIN);
        state.prev_jump = 0.0;
        state.prev_fall = false;
        state.prev_in_water = false;
        state.splash_cooldown = 0.0;
        state.prev_swimming = false;
        state.tread_timer = 0.0;
        state.trail.clear();
        state.wetness.fill(0.0);
        state.sim_active = true;
    }

    // Camera moved: shift the world-anchored wave grid + wetness field, recompose view
    // maps, sync sim.
    if state.origin != (ox, oy) {
        let gx0 = ox.div_euclid(2);
        let gy0 = oy.div_euclid(2);
        if state.origin.0 != i32::MIN {
            let dx = gx0 - state.gx0;
            let dy = gy0 - state.gy0;
            if dx != 0 || dy != 0 {
                if dx.abs() < state.sim.width as i32 && dy.abs() < state.sim.height as i32 {
                    shift_sim_waves(&mut state.sim, dx, dy);
                } else {
                    state.sim.reset_waves();
                }
            }
            let vdx = ox - state.origin.0;
            let vdy = oy - state.origin.1;
            if vdx != 0 || vdy != 0 {
                if vdx.abs() < state.view_w as i32 && vdy.abs() < state.view_h as i32 {
                    shift_wetness(&mut state.wetness, state.view_w, state.view_h, vdx, vdy);
                } else {
                    state.wetness.fill(0.0);
                }
            }
        }
        state.gx0 = gx0;
        state.gy0 = gy0;
        state.origin = (ox, oy);
        state.build_visible_tiles(terrain, ox, oy);
        state.compose_view(terrain, ox, oy);
        sync_sim_fields(
            &mut state.sim,
            &state.view_meta,
            &state.view_flow,
            &mut state.sim_style,
            &mut state.sim_estuary,
        );
        state.upload_view(&mut *images);
        // Bake the one-tile prefetch ring in parallel so the next boundary crossing is free.
        state.prefetch_ring(terrain, ox, oy);
    }

    // Step the real water PDE at the fixed 60 Hz × 2-substep cadence.
    let step_dt = 1.0 / (SIM_FIXED_HZ as f32);
    state.step_acc += dt;
    let mut steps = 0;
    while state.step_acc >= step_dt && steps < 4 {
        for _ in 0..SIM_SUBSTEPS {
            state.sim.step_physics_substep(&state.cfg);
            damp_non_sea_cells(&mut state.sim, &state.sim_style, &state.sim_estuary);
        }
        state.sim.elapsed += step_dt;
        state.step_acc -= step_dt;
        steps += 1;
    }
    if steps == 4 && state.step_acc > step_dt {
        state.step_acc = step_dt;
    }
    // Share the terrain game's sky clock: the auto day/night cycle, `[`/`]` time scrub and
    // mood presets drive water reflections, sun/moon light and cloud timing from the same
    // `SkyState` as the sky pass, cloud shadows, foliage lighting and sprite shadows.
    if let Some(shared) = sky_shared.as_deref() {
        state.sky = shared.clone();
    } else {
        state.sky.cloud_time += dt;
    }

    // Character view position for the movement wake and reflection.
    let (px, py, lift) = explorer.ground_pose();
    let pz = terrain.height_at(px, py);
    let ex_vx = px - ox as f32;
    let ex_vy = (py - pz) - oy as f32;
    let wade_depth = {
        let vw = state.view_w;
        let vh = state.view_h;
        let vx = ex_vx.round().clamp(0.0, (vw - 1) as f32) as usize;
        let vy = ex_vy.round().clamp(0.0, (vh - 1) as f32) as usize;
        let o = (vy * vw + vx) * 4;
        if state.view_meta[o] <= 127 {
            state.view_meta[o + 1] as f32 / 255.0
        } else {
            0.0
        }
    };
    let in_water = wade_depth > 0.02;

    // Live beach-sand wetness (swash soak + slow dry + wading wet halo/footprints) packed
    // into flow_tex.a for solid sand.
    let wade_wet = if in_water && wade_depth < 0.36 {
        Some((ex_vx, ex_vy, wade_depth))
    } else {
        None
    };
    let wet_changed = update_world_wetness(state, dt, wade_wet);
    if wet_changed {
        state.upload_flow(&mut *images);
    }

    // Minimal movement trail in water: while the explorer wades or swims and actually
    // moves, drop a world-anchored trail point every ~4 px of travel. The shader draws
    // each point as a tiny ordered-dither speck that fades out — no wake rings, no step
    // arcs, no PDE furrow/ripple injection. Standing still emits nothing; old specks age out.
    state.prev_swimming = explorer.swimming;
    state.prev_jump = explorer.jump_z;
    state.prev_fall = explorer.fall.is_some();
    let grounded_in_water = in_water && (explorer.wading || explorer.swimming);
    let moving_in_water = grounded_in_water && explorer.moving;
    let swim = explorer.swimming;
    let depth_frac = (wade_depth / MAX_WADE_DEPTH).clamp(0.0, 1.0);
    let trail_now = state.sim.elapsed;
    let world_feet = (px, py - pz);
    if moving_in_water {
        let strength = if swim {
            0.72
        } else {
            0.36 + 0.46 * depth_frac
        }
        .clamp(0.05, 1.0);
        let life = if swim {
            1.30
        } else {
            0.85 + 0.30 * depth_frac
        };
        state.trail.update(
            Some((world_feet.0, world_feet.1, strength, life)),
            trail_now,
        );
    } else {
        state.trail.update(None, trail_now);
    }

    // Keep the interaction queue drained; the trail is purely visual, no PDE injections.
    interactions.steps.clear();
    interactions.strokes.clear();

    // Pack live wave heights/gradients/foam into `sim_tex` only while the field is moving
    // (one extra pack after it settles so the shader sees the calm zeros). A calm world view
    // otherwise re-uploaded the whole sim texture every frame for nothing.
    let sim_now_active = state
        .sim
        .curr
        .iter()
        .chain(state.sim.prev.iter())
        .chain(state.sim.foam.iter())
        .any(|&v| v != 0.0);
    let sim_upload = sim_now_active || state.sim_active;
    state.sim_active = sim_now_active;
    if sim_upload {
        if let Some(mut img) = images.get_mut(&state.sim_tex) {
            if let Some(data) = img.data.as_mut() {
                state.sim.pack_sim_rgba(data);
            }
        }
    }

    // Update the water shader uniforms (sky, character, time, world mode).
    let sky = &state.sky;
    let sun_dir = sky.sun_dir();
    let sun_vis = sky.sun_visibility();
    let moon_vis = sky.moon_visibility();
    let day = sky.day_factor();
    let twilight = sky.twilight_factor();
    let night = sky.night_factor();
    let coverage = sky.cloud_coverage;
    let wind = sky.cloud_wind;
    let cfg = &state.cfg;
    let sim_elapsed = state.sim.elapsed;
    let view_w = state.view_w;
    let view_h = state.view_h;
    if let Some(mut mat) = materials.get_mut(&state.material) {
        mat.wake_trail = state.trail.uniforms(sim_elapsed);
        let show_weather_fx = fx_cfg.as_deref().is_none_or(|c| c.all_fx);
        mat.weather.params = match weather_shared.as_deref() {
            Some(w) if show_weather_fx => {
                let wind = w.wind_vec();
                Vec4::new(w.state.params.rain, w.state.params.snow, wind.x, wind.y)
            }
            _ => Vec4::new(
                0.0,
                0.0,
                state.sky.cloud_wind.x,
                state.sky.cloud_wind.y,
            ),
        };
        let u = &mut mat.uniforms;
        u.time_and_params = Vec4::new(
            sim_elapsed,
            cfg.perspective_y_scale,
            cfg.wave_slope_light_strength,
            if cfg.caustics_enabled { cfg.caustics_strength } else { 0.0 },
        );
        u.visual_params = Vec4::new(
            cfg.shore_foam_depth,
            cfg.crest_foam_threshold,
            cfg.sparkle_threshold,
            if cfg.bayer_dither_enabled { 1.0 } else { 0.0 },
        );
        u.ambient_and_grid = Vec4::new(
            cfg.ambient_swell_amplitude,
            if cfg.ambient_enabled { 1.0 } else { 0.0 },
            view_w as f32,
            view_h as f32,
        );
        u.cenote_bounds = Vec4::new(
            view_w as f32 * 0.5,
            view_h as f32 * 0.5,
            view_w as f32 * 0.5,
            view_h as f32 * 0.5,
        );
        u.waterfall = Vec4::ZERO;
        // World char encoding (read only by the unified world branch):
        // char_info.w = Dir8 facing index 0..7, char_anim = (moving, locomotion phase radians,
        // lift, water depth). Drives the moving wake/step ripples + duckweed parting. The
        // depth comes from the explorer's own depth sample so the shader's swim cutoff
        // (`char_depth > 0.36`) switches on exactly the frame the mechanics start swimming;
        // swimming uses the stroke cycle for its phase, wading the walk/run stride.
        let char_depth = if explorer.posture.is_in_water() {
            explorer.water_depth
        } else {
            0.0
        };
        let locomotion_phase = if explorer.swimming {
            explorer.anim.swim_phase()
        } else {
            explorer.anim.stride_phase()
        };
        u.char_info = Vec4::new(
            ex_vx,
            ex_vy,
            if char_depth > 0.02 { 1.0 } else { 0.0 },
            explorer.facing.index() as f32,
        );
        u.char_anim = Vec4::new(
            if explorer.moving { 1.0 } else { 0.0 },
            locomotion_phase,
            lift,
            char_depth,
        );
        u.sun_info = Vec4::new(sun_dir.x, sun_dir.y, sun_dir.z, sun_vis);
        u.flow_params = Vec4::new(6.0, 32.0, 0.85, (world.seed & 0x3FF) as f32);
        u.sky_params = Vec4::new(1.0, 0.62, 0.55, 1.0);
        // z = 1 disables the baked shadow flag so meta.a can carry the shoreline fade.
        u.sky_rot = Vec4::new(1.0, 0.0, 1.0, 0.0);
        u.sky_mood = Vec4::new(day, twilight, night, coverage);
        u.sky_wind = Vec4::new(wind.x, wind.y, sky.cloud_time, moon_vis);
        // View top-left in world screen px: world-anchored surface patterns (caustics,
        // streaks, wavelets, flora, sparkles) add this so they stay fixed in the world.
        u.world_origin = Vec4::new(ox as f32, oy as f32, 0.0, 0.0);
        // Proper skybox in reflections: bind the live equirect sky texture rendered by
        // `smooth_terrain::sky` (the sky pass) instead of the initial 1x1 placeholder.
        if let Some(tex) = terrain_sky.as_deref().and_then(|s| s.sky_tex())
            && mat.sky_tex != tex
        {
            mat.sky_tex = tex;
        }
        // Planar sprite/rock/tree/player reflections (reuses `cloud_tex` binding 11/12,
        // which is unused in the open-world water branch).
        if let Some(tex) = terrain_fx.as_deref().and_then(|f| f.refl_tex())
            && mat.cloud_tex != tex
        {
            mat.cloud_tex = tex;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_water_or_river_tile(terrain: &SmoothTerrain) -> (i32, i32, u8) {
        // Scan a coarse grid for coastal water (style 0/1) and river channel (style 2).
        for radius in 0..=40i32 {
            for d in 0..24 {
                let ang = d as f32 * std::f32::consts::TAU / 24.0;
                let wx = ang.cos() * radius as f32 * 60.0;
                let wy = ang.sin() * radius as f32 * 60.0;
                let coast = terrain.coast_signed_at(wx, wy);
                let rv = terrain.river_at(wx, wy);
                let (tx, ty) = (
                    (wx / TILE_PX as f32).floor() as i32,
                    (wy / TILE_PX as f32).floor() as i32,
                );
                if coast > 0.05 || rv.norm < 0.55 {
                    return (
                        tx,
                        ty,
                        if coast > 0.0 { STYLE_OCEAN } else { STYLE_RIVER },
                    );
                }
            }
        }
        panic!("no water found near origin");
    }

    #[test]
    fn tile_water_bakes_real_water_metadata_and_bed_art() {
        let terrain = SmoothTerrain::new(7);
        let (tx, ty, expect_style) = find_water_or_river_tile(&terrain);
        let t0 = std::time::Instant::now();
        let tw = build_tile_water(&terrain, tx, ty);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!("water tile ({tx},{ty}) baked in {ms:.2} ms");
        assert_eq!(tw.meta.len(), TILE * TILE * 4);
        assert_eq!(tw.flow.len(), TILE * TILE * 4);
        assert_eq!(tw.scene.len(), TILE * TILE * 4);
        let mut water_px = 0usize;
        for i in 0..TILE * TILE {
            let o = i * 4;
            let solid = tw.meta[o] > 127;
            let depth = tw.meta[o + 1];
            if !solid {
                water_px += 1;
                assert!(depth > 0, "water pixel must have positive depth");
                assert_eq!(tw.scene[o + 3], 255, "bed art must be opaque");
                let style_b = tw.flow[o + 3];
                assert!(
                    style_b == 0
                        || style_b == 51
                        || style_b == 102
                        || style_b == 153
                        || style_b == 204
                        || style_b == 255,
                    "unexpected style byte {style_b}"
                );
                let style = (style_b as f32 / 255.0 * STYLE_COUNT).round() as u8;
                match style {
                    STYLE_RIVER => {
                        // River flow_tex: R,G = flow dir, B = flow speed (> 0).
                        assert!(tw.flow[o + 2] > 10, "river pixel must carry flow speed");
                    }
                    STYLE_BEACH => {
                        // Beach flow_tex: B = wave exposure (> 0), R,G neutral.
                        assert!(tw.flow[o + 2] > 0, "beach pixel must carry wave exposure");
                        assert_eq!(tw.flow[o], 128);
                        assert_eq!(tw.flow[o + 1], 128);
                    }
                    STYLE_OCEAN | STYLE_POND | STYLE_CENOTE => {
                        // No flow field: neutral dir, zero speed.
                        assert_eq!(tw.flow[o], 128);
                        assert_eq!(tw.flow[o + 1], 128);
                        assert_eq!(tw.flow[o + 2], 0);
                    }
                    STYLE_SWAMP => {
                        // Swamp flow_tex: duckweed density / highlight / algae. Deep swamp
                        // water (>= 0.36) intentionally leaves the surface clear.
                        let d = tw.meta[o + 1] as f32 / 255.0;
                        if d < 0.36 {
                            assert!(tw.flow[o + 1] > 0, "shallow swamp pixel must carry duckweed highlight");
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
        assert!(water_px > 200, "expected water pixels in tile ({tx},{ty}), got {water_px}");
        // Coastal tiles should contain ocean/beach/pond/cenote/swamp styles; river tiles
        // river/swamp styles.
        let mut style_hist = [0usize; 6];
        for i in 0..TILE * TILE {
            let o = i * 4;
            if tw.meta[o] <= 127 {
                let style = (tw.flow[o + 3] as f32 / 255.0 * STYLE_COUNT).round() as usize;
                style_hist[style.min(5)] += 1;
            }
        }
        if expect_style == STYLE_RIVER {
            assert!(
                style_hist[STYLE_RIVER as usize] + style_hist[STYLE_SWAMP as usize] > 0,
                "expected river/swamp style pixels"
            );
        } else {
            assert!(
                style_hist[STYLE_OCEAN as usize]
                    + style_hist[STYLE_BEACH as usize]
                    + style_hist[STYLE_POND as usize]
                    + style_hist[STYLE_CENOTE as usize]
                    + style_hist[STYLE_SWAMP as usize]
                    > 0,
                "expected coastal/lake style pixels"
            );
        }
    }

    #[test]
    fn water_styles_match_original_scene_habitats() {
        let terrain = SmoothTerrain::new(7);
        // Find a real inland lake position (coast water flagged as lake) by scanning the
        // region lake grids (the world is infinite: the origin region may have no lake on
        // a given seed while its neighbours do), and a non-lake coastal sea position.
        let mut lake_pos = None;
        let mut sea_pos_ok = None;
        'regions: for &(rx, ry) in &[(0i32, 0i32), (1, 0), (0, 1), (1, 1)] {
            let ox = rx as f32 * terrain_smooth::REGION_SPAN - terrain_smooth::WORLD_HALF;
            let oy = ry as f32 * terrain_smooth::REGION_SPAN - terrain_smooth::WORLD_HALF;
            for gy in 0..terrain_smooth::MACRO_N {
                for gx in 0..terrain_smooth::MACRO_N {
                    let wx = ox + (gx as f32 + 0.5) * terrain_smooth::MACRO_CELL;
                    let wy = oy + (gy as f32 + 0.5) * terrain_smooth::MACRO_CELL;
                    if terrain.coast_signed_at(wx, wy) <= 0.05 {
                        continue;
                    }
                    if terrain.is_lake_at(wx, wy) {
                        if lake_pos.is_none() {
                            lake_pos = Some((wx, wy));
                        }
                    } else if sea_pos_ok.is_none() {
                        sea_pos_ok = Some((wx, wy));
                    }
                    if lake_pos.is_some() && sea_pos_ok.is_some() {
                        break 'regions;
                    }
                }
            }
            if lake_pos.is_some() {
                break;
            }
        }
        let lake_pos = lake_pos.expect("expected at least one inland lake in seed 7's first four regions");
        let sea_pos_ok = sea_pos_ok.expect("expected at least one sea position in seed 7");
        let coast_sample = |coast: f32| Sample {
            coast,
            ..Sample::default()
        };
        let river_sample = |river: f32| Sample {
            coast: -0.2, // inland river (not in the coastal beach band)
            river,
            flow_x: 0.6,
            flow_y: 0.8,
            ..Sample::default()
        };
        // Inland lake: rainforest -> Cenote look, other biomes -> Pond look.
        let s = coast_sample(0.12);
        assert_eq!(
            classify_water(&terrain, &s, lake_pos.0, lake_pos.1, Biome::Rainforest)
                .unwrap()
                .style,
            STYLE_CENOTE
        );
        assert_eq!(
            classify_water(&terrain, &s, lake_pos.0, lake_pos.1, Biome::EmeraldMeadow)
                .unwrap()
                .style,
            STYLE_POND
        );
        // Sea: shallow coastal shelf -> Beach surf look, deeper -> Ocean look.
        let shallow = classify_water(
            &terrain,
            &coast_sample(0.02),
            sea_pos_ok.0,
            sea_pos_ok.1,
            Biome::EmeraldMeadow,
        )
        .unwrap();
        assert_eq!(shallow.style, STYLE_BEACH);
        let deep = classify_water(
            &terrain,
            &coast_sample(0.20),
            sea_pos_ok.0,
            sea_pos_ok.1,
            Biome::EmeraldMeadow,
        )
        .unwrap();
        assert_eq!(deep.style, STYLE_OCEAN);
        // Open ocean / beach in a marsh climate must stay ocean/beach (never swamp);
        // inland marsh lakes and slow marsh rivers take the Swamp look.
        assert_eq!(
            classify_water(&terrain, &coast_sample(0.10), sea_pos_ok.0, sea_pos_ok.1, Biome::GloamfenMarsh)
                .unwrap()
                .style,
            STYLE_OCEAN
        );
        assert_eq!(
            classify_water(&terrain, &coast_sample(0.02), sea_pos_ok.0, sea_pos_ok.1, Biome::GloamfenMarsh)
                .unwrap()
                .style,
            STYLE_BEACH
        );
        assert_eq!(
            classify_water(&terrain, &coast_sample(0.10), lake_pos.0, lake_pos.1, Biome::GloamfenMarsh)
                .unwrap()
                .style,
            STYLE_SWAMP
        );
        // Rivers: normal -> River look, marsh -> Swamp look.
        let r = classify_water(&terrain, &river_sample(0.5), 0.0, 0.0, Biome::EmeraldMeadow).unwrap();
        assert_eq!(r.style, STYLE_RIVER);
        assert!(r.speed > 0.25 && (r.fx - 0.6).abs() < 1e-4 && (r.fy - 0.8).abs() < 1e-4);
        assert_eq!(
            classify_water(&terrain, &river_sample(0.5), 0.0, 0.0, Biome::GloamfenMarsh)
                .unwrap()
                .style,
            STYLE_SWAMP
        );
    }

    #[test]
    fn swamp_duckweed_and_beach_exposure_are_bounded() {
        let seed = 7 ^ 0xBED5_0001;
        for i in 0..200 {
            let x = i as f32 * 13.7;
            let y = i as f32 * 7.3;
            let (d, g, a) = swamp_duckweed(seed, x, y, 0.12);
            assert!((0.0..=1.0).contains(&d));
            assert!((0.0..=1.0).contains(&g));
            assert!((0.0..=1.0).contains(&a));
            assert!(g > 0.0, "duckweed highlight must be positive");
            let (d2, _, _) = swamp_duckweed(seed, x, y, 0.5);
            assert_eq!(d2, 0.0, "deep swamp water stays clear of duckweed");
            let e = beach_exposure(seed, x, y, 0.1);
            assert!((0.0..=1.0).contains(&e));
        }
    }

    #[test]
    fn coastal_water_has_no_false_solid_seam_between_water_rows() {
        // Regression: steep coastline drop (1.9 px) used to be filled as a solid cliff
        // despite paint.rs not creating a wall run (row delta 3 < 4), punching a
        // transparent "crack" between the sand and the overlay water. Every solid,
        // non-swash pixel sandwiched between water rows in the same column must be a
        // real cliff wall run from `terrain.tile_wall_runs`.
        let terrain = SmoothTerrain::new(7);
        let (tx, ty, _) = find_water_or_river_tile(&terrain);
        let mut checked_tiles = 0usize;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (txx, tyy) = (tx + dx, ty + dy);
                let tw = build_tile_water(&terrain, txx, tyy);
                let y0 = tyy * TILE_PX;
                let mut wall = vec![false; TILE * TILE];
                for (c, run) in terrain.tile_wall_runs(txx, tyy) {
                    if !(0..TILE as i32).contains(&c) {
                        continue;
                    }
                    let r0 = (run.top_row + 1).max(y0);
                    let r1 = (run.base_row - 1).min(y0 + TILE_PX - 1);
                    for r in r0..=r1 {
                        let lr = (r - y0) as usize;
                        wall[lr * TILE + c as usize] = true;
                    }
                }
                for col in 0..TILE {
                    for row in 1..TILE - 1 {
                        let o = (row * TILE + col) * 4;
                        let is_solid = tw.meta[o] > 127;
                        let is_beach = tw.meta[o + 3] > 127;
                        if is_solid && !is_beach && !wall[row * TILE + col] {
                            let above_water = (1..=3).any(|d| {
                                row >= d && tw.meta[((row - d) * TILE + col) * 4] <= 127
                            });
                            let below_water = (1..=3).any(|d| {
                                row + d < TILE
                                    && tw.meta[((row + d) * TILE + col) * 4] <= 127
                            });
                            assert!(
                                !(above_water && below_water),
                                "solid seam pixel at tile ({txx},{tyy}) col {col} row {row} is not a cliff wall"
                            );
                        }
                    }
                }
                checked_tiles += 1;
            }
        }
        assert!(checked_tiles > 0);
    }

    #[test]
    fn river_ocean_mouth_blends_as_estuary_plume() {
        let terrain = SmoothTerrain::new(7);
        let mut sea_pos = None;
        'outer: for gy in 0..terrain_smooth::MACRO_N {
            for gx in 0..terrain_smooth::MACRO_N {
                let wx = (gx as f32 + 0.5) * terrain_smooth::MACRO_CELL - terrain_smooth::WORLD_HALF;
                let wy = (gy as f32 + 0.5) * terrain_smooth::MACRO_CELL - terrain_smooth::WORLD_HALF;
                if terrain.coast_signed_at(wx, wy) > 0.05 && !terrain.is_lake_at(wx, wy) {
                    sea_pos = Some((wx, wy));
                    break 'outer;
                }
            }
        }
        let (sx, sy) = sea_pos.expect("expected a sea position");

        let inland_river = Sample {
            coast: -0.5,
            river: 0.5,
            flow_x: 0.6,
            flow_y: 0.8,
            ..Sample::default()
        };
        let r_in = classify_water(&terrain, &inland_river, 0.0, 0.0, Biome::EmeraldMeadow).unwrap();
        assert_eq!(r_in.style, STYLE_RIVER);
        assert!(r_in.estuary < 0.01, "inland river must not be estuary, got {}", r_in.estuary);
        assert!(r_in.depth > 0.3, "inland river channel should stay deep");

        let mouth_river = Sample {
            coast: -0.02,
            river: 0.5,
            flow_x: 0.6,
            flow_y: 0.8,
            ..Sample::default()
        };
        let r_mouth = classify_water(&terrain, &mouth_river, 0.0, 0.0, Biome::EmeraldMeadow).unwrap();
        assert_eq!(r_mouth.style, STYLE_RIVER);
        assert!(r_mouth.estuary > 0.5, "coastal river should enter estuary fade, got {}", r_mouth.estuary);
        assert!(r_mouth.depth < 0.15, "coastal river mouth should shallow out, got {}", r_mouth.depth);

        let mouth_sea = Sample {
            coast: 0.02,
            river: 0.4,
            flow_x: 0.6,
            flow_y: 0.8,
            ..Sample::default()
        };
        let s_mouth = classify_water(&terrain, &mouth_sea, sx, sy, Biome::EmeraldMeadow).unwrap();
        assert_eq!(s_mouth.style, STYLE_BEACH);
        assert!(s_mouth.estuary > 0.8, "sea at river mouth should carry strong estuary plume, got {}", s_mouth.estuary);
        assert!(s_mouth.speed > 0.25, "estuary sea must carry river current speed");
        assert!((s_mouth.fx - 0.6).abs() < 1e-4 && (s_mouth.fy - 0.8).abs() < 1e-4, "estuary flow direction");
        let plain_sea = Sample {
            coast: 0.02,
            river: 4.0,
            ..Sample::default()
        };
        let s_plain = classify_water(&terrain, &plain_sea, sx, sy, Biome::EmeraldMeadow).unwrap();
        assert!(s_plain.estuary < 0.01, "open sea far from a river must not be estuary");
        assert_eq!(s_plain.speed, 0.0);
        assert!(
            s_mouth.depth < s_plain.depth,
            "mouth bar shoal must be shallower than plain sea: {} vs {}",
            s_mouth.depth,
            s_plain.depth
        );
    }

    #[test]
    fn write_water_cell_packs_estuary_bytes_and_flow() {
        let cols = 1usize;
        let mut meta = vec![0u8; cols * 4];
        let mut flow = vec![0u8; cols * 4];
        let mut scene = vec![0u8; cols * 4];
        let wi = WaterInfo {
            depth: 0.12,
            style: STYLE_OCEAN,
            fx: 0.6,
            fy: 0.8,
            speed: 0.6,
            coast_water: true,
            fade: 1.0,
            estuary: 0.8,
        };
        write_water_cell(
            &mut meta, &mut flow, &mut scene, cols, 0, 0, 0, 0, 0, 0.0, &wi,
            Biome::EmeraldMeadow, 7,
        );
        assert_eq!(meta[0], 0, "water pixel");
        assert_eq!(meta[2], (0.8f32 * 230.0).round() as u8, "estuary packed in meta.b");
        assert_eq!(scene[3], 255, "bed art stays opaque");
        assert_eq!(flow[3], 0, "ocean style byte");
        assert_eq!(flow[0], ((0.5 + 0.5 * 0.6f32) * 255.0).round() as u8, "flow x dir");
        assert_eq!(flow[1], ((0.5 + 0.5 * 0.8f32) * 255.0).round() as u8, "flow y dir");
        assert_eq!(flow[2], (0.6f32 * 255.0).round() as u8, "flow speed");
    }

    #[test]
    fn beach_swash_marks_sand_pixels_next_to_ocean_water() {
        // Synthetic tile: ocean water on the left half, beach-band sand on the right half.
        let n = TILE * TILE;
        let mut meta = vec![0u8; n * 4];
        let mut flow = vec![0u8; n * 4];
        for y in 0..TILE {
            for x in 0..TILE {
                let o = (y * TILE + x) * 4;
                if x < TILE / 2 {
                    meta[o] = 0; // water
                    meta[o + 1] = 120; // depth
                    flow[o + 3] = 0; // Ocean style
                } else {
                    meta[o] = 255; // solid
                    meta[o + 3] = 128; // beach band flag
                }
            }
        }
        mark_beach_swash(&mut meta, &mut flow);
        let o = (10 * TILE + (TILE / 2 + 3)) * 4;
        assert_eq!(meta[o + 3], 255, "beach sand next to ocean must be marked");
        assert_eq!(meta[o + 2], 4, "distance to the nearest water pixel");
        let dir = (meta[o + 1] as f32 / 255.0 * 7.0).round() as i32;
        assert!((3..=5).contains(&dir), "direction to the nearest water points west-ish, got {dir}");
        let (dx, dy) = match dir {
            3 => (-1, 1),
            4 => (-1, 0),
            _ => (-1, -1),
        };
        let wx = (TILE / 2 + 3) as i32 + dx * 4;
        let wy = 10i32 + dy * 4;
        assert!(
            meta[(wy as usize * TILE + wx as usize) * 4] <= 127,
            "direction must point at a water pixel"
        );
        // A lake/river water source must not mark beach sand.
        let mut meta2 = meta.clone();
        let mut flow2 = flow.clone();
        for y in 0..TILE {
            for x in 0..TILE / 2 {
                let o = (y * TILE + x) * 4;
                meta2[o] = 255;
                meta2[o + 3] = 0;
                flow2[o + 3] = 0;
            }
        }
        for y in 0..TILE {
            for x in TILE / 2..TILE {
                let o = (y * TILE + x) * 4;
                meta2[o + 3] = 128;
            }
        }
        // Put a river water pixel in the middle of the sand: its style is River (4).
        let o = (10 * TILE + (TILE / 2 + 3)) * 4;
        meta2[o] = 0;
        meta2[o + 1] = 120;
        flow2[o + 3] = 204;
        mark_beach_swash(&mut meta2, &mut flow2);
        // The solid sand pixel just east of the river water must not be marked.
        let o2 = (10 * TILE + (TILE / 2 + 4)) * 4;
        assert_eq!(meta2[o2 + 3], 0, "river water must not mark beach swash sand");
    }

    #[test]
    fn world_wetness_soaks_from_swash_and_dries_afterwards() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(crate::smooth_terrain::SmoothTerrainPlugin);
        app.update();
        for _ in 0..2 {
            app.update();
        }
        app.world_mut().resource_scope(|_world, mut state: Mut<WorldWater>| {
            let vw = state.view_w;
            let vh = state.view_h;
            let sw = state.sim.width;
            let sh = state.sim.height;
            state.origin = (0, 0);
            // Pick a solid pixel with a water pixel 6 px to the east (inside the calm
            // lap's max reach of ~8.5 px; the lap only reaches 10+ px on high lobes).
            let vx = 20usize;
            let vy = 20usize;
            let o = (vy * vw + vx) * 4;
            state.view_meta[o] = 255;
            state.view_meta[o + 1] = 0; // dir 0 = east
            state.view_meta[o + 2] = 6; // distance 6 rows
            state.view_meta[o + 3] = 255; // beach sand flag
            let wx = vx + 6;
            let sx = (wx * sw / vw).min(sw - 1);
            let sy = (vy * sh / vh).min(sh - 1);
            let si = sy * sw + sx;
            state.sim.solid[si] = false;
            let idx = vy * vw + vx;
            // Calm lap: step the shared clock until the lapping pulse reaches 6 px up the
            // sand at this world spot (no PDE wave energy needed anymore).
            let mut soaked = false;
            for step in 0..160 {
                state.sim.elapsed = step as f32 * 0.1;
                update_world_wetness(&mut state, 0.016, None);
                if state.wetness[idx] > 0.9 {
                    soaked = true;
                    break;
                }
            }
            assert!(soaked, "calm shore lap should soak the sand");
            assert!(state.view_flow[o + 3] > 200, "wetness must be packed into flow alpha");
            // Backwash: park the clock at a low-rise moment; wetness then dries over time.
            let mut low_t = None;
            for step in 0..160 {
                let t = step as f32 * 0.1;
                let (rise, _) = shore_lap(vx as f32 + 0.5, vy as f32 + 0.5, t);
                if rise < 0.05 {
                    low_t = Some(t);
                    break;
                }
            }
            state.sim.elapsed = low_t.expect("there must be a calm moment in the lap cycle");
            let before = state.wetness[idx];
            for _ in 0..20 {
                update_world_wetness(&mut state, 0.25, None);
            }
            assert!(
                state.wetness[idx] < before,
                "wet sand should dry after the backwash"
            );
            // Wading wet halo: sand near the explorer's feet gets damp even without the
            // shore lap (meta.b=0 disables the lap soak for these pixels).
            state.wetness.fill(0.0);
            state.view_meta[o + 2] = 0;
            let o2 = (vy * vw + (vx + 3)) * 4;
            state.view_meta[o2] = 255;
            state.view_meta[o2 + 1] = 0;
            state.view_meta[o2 + 2] = 0;
            state.view_meta[o2 + 3] = 255;
            update_world_wetness(
                &mut state,
                0.016,
                Some((vx as f32 + 0.5 - 2.0, vy as f32 + 0.5, 0.20)),
            );
            assert!(
                state.wetness[idx] > 0.5,
                "wading should damp beach sand beside the feet"
            );
            let idx2 = vy * vw + (vx + 3);
            assert!(
                state.wetness[idx2] > 0.5,
                "wading wet halo should reach ~3 px from the feet"
            );
            // Dry land with no wade stamp stays dry after the field is cleared.
            state.wetness.fill(0.0);
            update_world_wetness(&mut state, 0.016, None);
            assert!(state.wetness[idx] < 0.01 && state.wetness[idx2] < 0.01);

            // Regression: water pixels carry the overlay fade in meta.a and the water style
            // in flow.a. Wetness must never treat them as sand: at a river mouth the small
            // estuary byte in meta.b was misread as a shore distance and soaked a contour of
            // open water, overwriting flow.a (style) with wetness -> phantom Swamp-style
            // duckweed lining around the river merge.
            let wx_px = vx + 8;
            let ow = (vy * vw + wx_px) * 4;
            let wi = vy * vw + wx_px;
            state.view_meta[ow] = 0; // water
            state.view_meta[ow + 1] = 100; // depth
            state.view_meta[ow + 2] = 5; // small estuary byte (was read as distance px)
            state.view_meta[ow + 3] = 255; // overlay fade (was mistaken for swash flag)
            state.view_flow[ow + 3] = 0; // Ocean style byte
            state.wetness[wi] = 0.75; // stale wetness on a water pixel
            let mut peak_t = state.sim.elapsed;
            for step in 0..160 {
                let t = step as f32 * 0.1;
                let (rise, _) = shore_lap(wx_px as f32 + 0.5, vy as f32 + 0.5, t);
                if rise > 0.9 {
                    peak_t = t;
                    break;
                }
            }
            state.sim.elapsed = peak_t;
            update_world_wetness(
                &mut state,
                0.016,
                Some((wx_px as f32 + 0.5, vy as f32 + 0.5, 0.2)),
            );
            assert_eq!(
                state.view_flow[ow + 3], 0,
                "wetness must never overwrite a water pixel's style byte"
            );
            assert!(
                state.wetness[wi] < 0.01,
                "water pixels must never store sand wetness"
            );
        });
    }

    #[test]
    fn entry_splash_fires_once_per_entry_with_cooldown() {
        let (mut prev, mut cd) = (false, 0.0);
        // Dry land: no splash and the state stays calm.
        assert!(!take_entry_splash(&mut prev, &mut cd, false, 0.016));
        assert!(!prev);
        // Stepping into splash-deep water: one burst, then the cooldown arms.
        assert!(take_entry_splash(&mut prev, &mut cd, true, 0.016));
        assert!(prev);
        // Staying in the water: no repeated bursts (0.2s of the 0.55s cooldown elapses).
        for _ in 0..4 {
            assert!(!take_entry_splash(&mut prev, &mut cd, true, 0.05));
        }
        // Leaving and immediately re-entering inside the cooldown stays silent.
        assert!(!take_entry_splash(&mut prev, &mut cd, false, 0.05));
        assert!(!take_entry_splash(&mut prev, &mut cd, true, 0.05));
        // Stand in the water until the cooldown has fully elapsed.
        for _ in 0..12 {
            assert!(!take_entry_splash(&mut prev, &mut cd, true, 0.05));
        }
        // A fresh entry now splashes again.
        assert!(!take_entry_splash(&mut prev, &mut cd, false, 0.016));
        assert!(take_entry_splash(&mut prev, &mut cd, true, 0.016));
    }

    #[test]
    fn shore_lap_is_bounded_and_laps_gently() {
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        let mut lobes_min = f32::MAX;
        let mut lobes_max = f32::MIN;
        for step in 0..800 {
            let t = step as f32 * 0.05;
            for y in 0..4 {
                for x in 0..4 {
                    let (rise, lobe) = shore_lap(x as f32 * 37.0 + 0.5, y as f32 * 41.0 + 0.5, t);
                    assert!((0.0..=1.0).contains(&rise));
                    assert!((0.24..=1.0).contains(&lobe));
                    lo = lo.min(rise);
                    hi = hi.max(rise);
                    lobes_min = lobes_min.min(lobe);
                    lobes_max = lobes_max.max(lobe);
                }
            }
        }
        assert!(lo < 0.01, "lap must have calm moments (got {lo})");
        assert!(hi > 0.9, "lap must have full pulses (got {hi})");
        assert!(lobes_min >= 0.25 && lobes_max <= 1.0);
    }

    #[test]
    fn shift_wetness_moves_field_with_camera() {
        let mut wet = vec![0.0f32; 16 * 16];
        wet[5 * 16 + 7] = 0.75;
        shift_wetness(&mut wet, 16, 16, 2, 3);
        assert!((wet[2 * 16 + 5] - 0.75).abs() < 1e-6);
        assert_eq!(wet[0], 0.0);
    }

    #[test]
    fn world_water_shift_preserves_wave_fields() {
        let mut sim = WaterSim::new_blank(
            WaterSceneKind::River,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            VIEW_WIDTH / 2,
            VIEW_HEIGHT / 2,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        );
        sim.solid.fill(false);
        sim.curr.fill(0.0);
        sim.prev.fill(0.0);
        sim.foam.fill(0.0);
        let sw = sim.width;
        sim.curr[5 * sw + 7] = 1.5;
        sim.foam[5 * sw + 7] = 0.7;
        shift_sim_waves(&mut sim, 2, 3);
        assert!((sim.curr[2 * sw + 5] - 1.5).abs() < 1e-5);
        assert!((sim.foam[2 * sw + 5] - 0.7).abs() < 1e-5);
        assert_eq!(sim.curr[0], 0.0);
    }

    #[test]
    fn world_water_resize_rebuilds_view_and_sim() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(crate::smooth_terrain::SmoothTerrainPlugin);
        app.update();
        for _ in 0..2 {
            app.update();
        }
        let (material, old_scene) = {
            let state = app.world().resource::<WorldWater>();
            (state.material.clone(), state.scene_tex.clone())
        };
        app.world_mut().resource_scope(|world, mut state: Mut<WorldWater>| {
            world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut materials: Mut<Assets<WorldWaterMaterial>>| {
            let _ = world;
            state.resize(640, 270, &mut images, &mut materials);
            assert_eq!(state.view_w, 640);
            assert_eq!(state.view_h, 270);
            assert_eq!(state.sim_w, 320);
            assert_eq!(state.sim_h, 135);
            assert_eq!(state.view_meta.len(), 640 * 270 * 4);
            assert_eq!(state.sim.width, 320);
            assert_eq!(state.sim.height, 135);
            assert_eq!(state.sim.view_w, 640);
            let mat = materials.get(&material).unwrap();
            assert_eq!(mat.scene_tex, state.scene_tex);
            assert_eq!(mat.meta_tex, state.meta_tex);
            assert_eq!(mat.sim_tex, state.sim_tex);
            assert_eq!(mat.flow_tex, state.flow_tex);
            assert_ne!(state.scene_tex, old_scene, "resize must allocate new textures");
            let img = images.get(&state.scene_tex).unwrap();
            assert_eq!(img.texture_descriptor.size.width, 640);
            assert_eq!(img.texture_descriptor.size.height, 270);
            let sim_img = images.get(&state.sim_tex).unwrap();
            assert_eq!(sim_img.texture_descriptor.size.width, 320);
            assert_eq!(sim_img.texture_descriptor.size.height, 135);
            });
            });
        });
    }

    #[test]
    fn water_view_covers_camera_zoom_and_tweens() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(crate::smooth_terrain::SmoothTerrainPlugin);
        app.update();
        for _ in 0..2 {
            app.update();
        }
        {
            let state = app.world().resource::<WorldWater>();
            assert_eq!((state.view_w, state.view_h), (VW, VH), "default 1× view is 480×270");
        }

        // Wider target while the smoothed zoom is still mid-tween: the overlay must
        // already cover the full zoomed-out target so no water is uncovered.
        {
            let mut rig = app.world_mut().resource_mut::<CameraRig>();
            rig.zoom = ZOOM_MIN;
            rig.smoothed_zoom = 0.75;
        }
        app.update();
        {
            let state = app.world().resource::<WorldWater>();
            assert_eq!(
                (state.view_w, state.view_h),
                (960, 540),
                "0.5× zoom-out must cover 960×540 world pixels at 16:9"
            );
            assert_eq!((state.sim_w, state.sim_h), (480, 270));
        }

        // Fully zoomed in: the overlay shrinks back to the 480×270 design minimum.
        {
            let mut rig = app.world_mut().resource_mut::<CameraRig>();
            rig.zoom = ZOOM_MAX;
            rig.smoothed_zoom = ZOOM_MAX;
        }
        app.update();
        {
            let state = app.world().resource::<WorldWater>();
            assert_eq!((state.view_w, state.view_h), (VW, VH), "2× zoom-in keeps the 480×270 minimum");
        }
    }

    #[test]
    fn world_water_plugin_runs_headless() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(crate::smooth_terrain::SmoothTerrainPlugin);
        app.update();
        for _ in 0..3 {
            app.update();
        }
        let state = app.world().resource::<WorldWater>();
        assert_eq!(state.view_meta.len(), VW * VH * 4);
        // Advance simulation time by stepping frames and confirm the wave PDE advances.
        for _ in 0..8 {
            app.update();
        }
        let state = app.world().resource::<WorldWater>();
        assert!(state.sim.elapsed > 0.05, "water sim did not step: {}", state.sim.elapsed);
    }

    #[test]
    fn gameplay_water_sampler_matches_the_baked_tile_under_it() {
        // The swim mechanics sample `water_at(terrain, x, y)` at the explorer's feet while
        // the tile renderer bakes the same coast/river field into `meta.g`. They must agree
        // or the explorer would swim in water that looks shallow (or wade in water that
        // looks deep). Invert the painter projection `row = wy - z(wx, wy)` for a grid of
        // screen pixels and compare the baked depth byte with `water_at` at that world y.
        let terrain = SmoothTerrain::new(7);
        let (tx, ty, _style) = find_water_or_river_tile(&terrain);
        let tile = build_tile_water(&terrain, tx, ty);
        let x0 = tx * TILE_PX;
        let y0 = ty * TILE_PX;
        let mut checked = 0usize;
        let mut mismatches: Vec<(f32, f32, f32, Option<f32>)> = Vec::new();
        'outer: for ly in (6..TILE_PX - 6).step_by(9) {
            for lx in (6..TILE_PX - 6).step_by(11) {
                let wx = (x0 + lx) as f32;
                let screen_row = (y0 + ly) as f32;
                let mut wy = screen_row + terrain.height_at(wx, screen_row);
                for _ in 0..5 {
                    wy = screen_row + terrain.height_at(wx, wy);
                }
                // Only accept a converged projection (gentle water terrain).
                if (terrain.height_at(wx, wy) - (wy - screen_row)).abs() > 0.51 {
                    continue;
                }
                let Some(wi) = water_at(&terrain, wx, wy) else {
                    continue;
                };
                let sx = (wx.round() as i32) - x0;
                let sy = ((wy - terrain.height_at(wx, wy)).round() as i32) - y0;
                if sx < 0 || sy < 0 || sx >= TILE_PX || sy >= TILE_PX {
                    continue;
                }
                let o = (sy as usize * TILE + sx as usize) * 4;
                if tile.meta[o] > 127 {
                    mismatches.push((wx, wy, wi.depth, None));
                    continue;
                }
                let depth = tile.meta[o + 1] as f32 / 255.0;
                if (depth - wi.depth).abs() > 0.02 {
                    mismatches.push((wx, wy, wi.depth, Some(depth)));
                }
                checked += 1;
                if checked >= 60 {
                    break 'outer;
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "water_at disagrees with the baked water tile: {mismatches:?}"
        );
        assert!(checked >= 20, "only {checked} water samples checked");
    }

    #[test]
    fn wake_trail_emits_ages_caps_and_uploads() {
        let mut trail = WakeTrail::default();
        // Entering water emits at once; standing still does not add points.
        trail.update(Some((100.0, 50.0, 0.4, 1.2)), 0.0);
        assert_eq!(trail.points.len(), 1);
        trail.update(Some((100.0, 50.0, 0.4, 1.2)), 0.1);
        assert_eq!(trail.points.len(), 1, "no new point while standing still");
        assert_eq!((trail.points[0].x, trail.points[0].y), (100.0, 50.0));

        // Walking emits one point per ~WAKE_TRAIL_SPACING world px of path.
        for i in 0..40 {
            let x = 100.0 + i as f32 * 2.0;
            trail.update(Some((x, 50.0, 0.5, 1.2)), 0.1);
        }
        assert!(
            trail.points.len() >= 6 && trail.points.len() <= WAKE_TRAIL_POINTS,
            "unexpected trail length {}",
            trail.points.len()
        );
        let first = trail.points[0];
        let second = trail.points[1];
        assert!(second.x > first.x, "trail follows the path direction");
        // Older points keep their world position while the player moves on.
        assert!(first.x < trail.points[trail.points.len() - 1].x);

        // Uploaded uniform carries age 0..1 and zeroed empty slots.
        let u = trail.uniforms(0.4);
        assert_eq!(u.points.len(), WAKE_TRAIL_POINTS);
        for slot in &u.points[..trail.points.len()] {
            assert!(slot[3] > 0.0 && slot[3] <= 1.0, "slot strength: {slot:?}");
            assert!((0.0..=1.0).contains(&slot[2]), "slot age: {slot:?}");
        }
        for slot in &u.points[trail.points.len()..] {
            assert_eq!(*slot, Vec4::ZERO, "empty slot must be zeroed");
        }

        // All points expire after their lifetime; leaving + re-entering re-emits at once.
        trail.update(None, 100.0);
        assert!(trail.points.is_empty(), "trail must fade out when the player leaves water");
        trail.update(Some((300.0, 80.0, 0.7, 1.6)), 100.5);
        assert_eq!(trail.points.len(), 1, "re-entering water emits at once");
        assert_eq!(trail.points[0].x, 300.0);

        // The trail never exceeds the shader's fixed capacity.
        let mut full = WakeTrail::default();
        for i in 0..80 {
            full.update(Some((i as f32 * 8.0, 0.0, 0.5, 1.5)), i as f32 * 0.01);
        }
        assert_eq!(full.points.len(), WAKE_TRAIL_POINTS);
    }

    #[test]
    fn wake_trail_uniform_is_std140_compatible() {
        // Regression: `[[f32; 4]; 14]` gave encase a 4-byte array stride and panicked at
        // pipeline creation ("array stride must be a multiple of 16").
        WakeTrailUniforms::assert_uniform_compat();
        assert_eq!(std::mem::size_of::<WakeTrailUniforms>(), 14 * 16);
    }

    #[test]
    fn water_interaction_queue_drains_into_the_world_system() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::InputPlugin;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(crate::smooth_terrain::SmoothTerrainPlugin);
        app.update();
        app.update();
        let (wx, wy) = {
            let st = app.world().resource::<WorldWater>();
            (st.origin.0 as f32 + 160.0, st.origin.1 as f32 + 120.0)
        };
        {
            let mut q = app.world_mut().resource_mut::<WaterInteractionQueue>();
            q.push_step(WaterStepEvent {
                x: wx,
                y: wy,
                dir: [1.0, 0.0],
                depth: 0.2,
                run: false,
                side: 0,
            });
            q.push_stroke(WaterStrokeEvent {
                x: wx,
                y: wy,
                dir: [0.0, 1.0],
                side: 1,
                sprint: true,
            });
        }
        app.update();
        {
            let q = app.world().resource::<WaterInteractionQueue>();
            assert!(q.steps.is_empty(), "wading steps must drain into the water system");
            assert!(q.strokes.is_empty(), "swim strokes must drain into the water system");
        }
        // The trail ages/uploads through the same system without panicking.
        app.update();
    }

}
