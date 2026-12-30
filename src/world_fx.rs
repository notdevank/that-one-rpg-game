//! World-FX shader layer: contact-hardening soft real-time sun/moon shadows, neutral contact AO
//! + form shading, wet & puddle sky reflections, feathered cumulus cloud shadows and neutral
//! horizon haze. A tiny offscreen pass renders a 480x270 heightfield shadow mask (coverage +
//! contact closeness, `world_shadow_mask.wesl`); two blended overlay quads then share one
//! material/shader (selected by `fx_light.w`):
//! - **surface pass** just above the water canvas and BELOW every sprite: neutral contact AO,
//!   wet/puddle sky reflections and neutral form shading + direct sun catch on raised geometry,
//!   so surface effects never paint over the player, fish or particles;
//! - **shadow pass** above every world sprite and below the UI: a single 17-tap contact-hardening
//!   Gaussian composite of the dense, sub-stepped shadow mask, broad feathered cumulus cloud shadows and neutral horizon
//!   haze, so shade legitimately falls across characters and critters with zero banding or
//!   double-darkened overlaps.
//!
//! Shadow/AO/cloud/night overlays darken toward black so they never cast a colour tint over the
//! scene palette; only the wet-surface sky reflections carry sky colour.
//!
//! The overlay is driven by `world_tex` baked by the active scene:
//! `R = height_px`, `G = gloss/wetness`, `B = surface kind`, `A = canopy density`.
//! Land scenes bake these inputs (trees, cliffs, rocks, shore stones and water props); the
//! Ocean shot leaves the height field flat so only cloud shadows/haze apply.
//!
//! `SkyState` holds the shared sun/sky azimuth: rotating it (`[` / `]`) co-rotates the
//! placeholder skybox lookup, the sun direction used for shadows and both the water shader's
//! and this shader's sky reflections, so everything stays physically aligned.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    camera::{RenderTarget, visibility::RenderLayers},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
    sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d},
};

use crate::water::{
    POND_CX, POND_CY, POND_RX, POND_RY, SWAMP_CX, SWAMP_CY, SWAMP_RX, SWAMP_RY, VIEW_HEIGHT,
    VIEW_WIDTH, WaterCanvasSprite, WaterConfig, WaterSceneKind, WaterSim,
};

/// Shared time-of-day / solar-arc / cloud state (owned by `crate::sky_pass`).
pub use crate::sky_pass::SkyState;
use crate::sky_pass::SkyPassCamera;

/// `world_tex` blue channel: open ground / water / anything flat.
pub const WORLD_KIND_GROUND: u8 = 0;
/// `world_tex` blue channel: tree canopy (casts tall soft shadows and gets the sun catch).
pub const WORLD_KIND_CANOPY: u8 = 1;
/// `world_tex` blue channel: boulders, shore stones and stepping stones.
pub const WORLD_KIND_ROCK: u8 = 2;
/// `world_tex` blue channel: floating lily pad (mild wet sheen).
pub const WORLD_KIND_LILY: u8 = 3;
/// `world_tex` blue channel: shallow bank puddle (strong sky mirror).
pub const WORLD_KIND_PUDDLE: u8 = 4;

/// Surface-pass z: above the water canvas (`z = 0`) but below every world sprite (fish canvas
/// starts at `0.5 * scale`, particles at `0.58 * scale`, player at `1.5 * scale`).
pub const WORLD_FX_SURFACE_Z: f32 = 0.05;
/// Shadow-pass z: above every world sprite (particles/player are children of the water canvas
/// and reach at most `~2.13 * 8`), below the UI pass.
pub const WORLD_FX_SHADOW_Z: f32 = 50.0;
/// Dedicated render layer for the offscreen world shadow mask pass (sky uses layers 1–2, the
/// Shader Lab shadow mask uses layer 5).
pub const WORLD_SHADOW_LAYER: usize = 3;

/// Uniforms shared between Rust and `src/world_shader.wesl`.
#[derive(ShaderType, Clone, Copy, Debug)]
pub struct WorldFxUniforms {
    /// (elapsed, view_width, view_height, perspective_y_scale)
    pub time_and_screen: Vec4,
    /// (sun_dir_x, sun_dir_y, sun_dir_z, day_factor)
    pub sun_dir: Vec4,
    /// (cos_sky_yaw, sin_sky_yaw, active, unused)
    pub sky_rot: Vec4,
    /// (pond_cx, pond_cy, pond_rx, pond_ry)
    pub pond_bounds: Vec4,
    /// (shadow_strength, ao_strength, cloud_shadow_strength, haze_strength)
    pub fx_strength: Vec4,
    /// (wet_reflection_strength, sky_fill_strength, dapple_strength, pass: 0 surface / 1 shadow)
    pub fx_light: Vec4,
}

impl Default for WorldFxUniforms {
    fn default() -> Self {
        Self {
            time_and_screen: Vec4::new(0.0, VIEW_WIDTH as f32, VIEW_HEIGHT as f32, 0.64),
            sun_dir: Vec4::new(0.0, 1.0, 0.0, 0.0),
            sky_rot: Vec4::new(1.0, 0.0, 0.0, 0.0),
            pond_bounds: Vec4::new(POND_CX, POND_CY, POND_RX, POND_RY),
            fx_strength: Vec4::ZERO,
            fx_light: Vec4::ZERO,
        }
    }
}

/// Blended world overlay material (alpha-over world sprites).
#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WorldFxMaterial {
    #[uniform(0)]
    pub uniforms: WorldFxUniforms,
    /// `world_tex`: R=height_px, G=gloss, B=surface kind, A=canopy density.
    #[texture(1)]
    #[sampler(2)]
    pub world_tex: Handle<Image>,
    /// Live equirect sky (sun/moon/stars/3D clouds) rendered by `SkyPassPlugin`.
    #[texture(3)]
    #[sampler(4)]
    pub sky_tex: Handle<Image>,
    /// Live real-time cloud-shadow map (feathered cumulus coverage from `SkyPassPlugin`).
    #[texture(5)]
    #[sampler(6)]
    pub cloud_shadow_tex: Handle<Image>,
    /// Real-time world shadow mask (R = coverage, G = contact closeness).
    #[texture(7)]
    #[sampler(8)]
    pub shadow_mask_tex: Handle<Image>,
}

impl Material2d for WorldFxMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("world_shader.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Uniforms for the offscreen heightfield shadow-mask pass.
#[derive(ShaderType, Clone, Copy, Debug)]
pub struct WorldShadowMaskUniforms {
    /// (elapsed_secs, view_w, view_h, perspective_y_scale)
    pub time_and_screen: Vec4,
    /// (light_x, light_y, light_z, light_strength)
    pub light_dir: Vec4,
    /// (max_height_px, unused, unused, unused)
    pub params: Vec4,
    /// (view_x, view_y, body_height_px, footprint_radius_px) of the explorer's cast shadow.
    pub player_info: Vec4,
}

impl Default for WorldShadowMaskUniforms {
    fn default() -> Self {
        Self {
            time_and_screen: Vec4::new(0.0, VIEW_WIDTH as f32, VIEW_HEIGHT as f32, 0.64),
            light_dir: Vec4::new(0.0, 1.0, 0.0, 1.0),
            params: Vec4::new(24.0, 0.0, 0.0, 0.0),
            player_info: Vec4::ZERO,
        }
    }
}

/// Explorer silhouette fed into the offscreen world shadow mask (`player_info`): view-space
/// ground position, body height in virtual pixels and ground footprint radius. Written by
/// `PlayerPlugin` every frame; `height <= 0` disables the cast shadow (e.g. while swimming).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct PlayerShadowOccluder {
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub radius: f32,
}

/// Offscreen heightfield shadow-mask material (`world_shadow_mask.wesl`).
#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WorldShadowMaskMaterial {
    #[uniform(0)]
    pub uniforms: WorldShadowMaskUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub world_tex: Handle<Image>,
}

impl Material2d for WorldShadowMaskMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("world_shadow_mask.wesl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Opaque
    }
}

/// Marker for the offscreen world shadow-mask camera and quad.
#[derive(Component)]
pub struct WorldShadowMaskQuad;

/// Marker for the world-FX overlay mesh (scaled together with the water canvas).
#[derive(Component)]
pub struct WorldFxCanvas;

/// Which overlay pass a [`WorldFxCanvas`] quad renders: `0` = surface layer (below sprites),
/// `1` = shadow layer (above sprites).
#[derive(Component)]
pub struct WorldFxPass(pub u8);

/// Runtime tuning for `world_shader.wesl`.
#[derive(Resource, Clone, Debug)]
pub struct WorldFxConfig {
    /// Master switch for the world overlay (`F`).
    pub enabled: bool,
    /// Alpha of the direct sun/moon shadow layer (0..1, neutral darkening).
    pub shadow_strength: f32,
    /// Alpha of the soft neutral contact ambient occlusion around raised geometry.
    pub ao_strength: f32,
    /// Peak alpha of the feathered real-time cumulus cloud shadows projected by the live
    /// cloud layer (0 disables them; neutral darkening).
    pub cloud_shadow_strength: f32,
    /// Strength of the neutral horizon haze at the far (top) edge.
    pub haze_strength: f32,
    /// Strength of wet-sand / wet-rock / puddle skybox reflections (the only sky-coloured overlay).
    pub wet_reflection_strength: f32,
    /// Strength of the neutral form shading on elevated slopes turned away from the live light.
    pub sky_fill_strength: f32,
    /// Strength of the direct sun/moon light catch on elevated slopes (also used as the shader's
    /// `fx_light.z` elevated-object light catch term).
    pub dapple_strength: f32,
}

impl Default for WorldFxConfig {
    fn default() -> Self {
        Self {
            // The world-FX overlay runs by default so sun/moon shadows, contact AO, neutral
            // form shading and wet reflections follow the live sky. Press F to toggle it off/on.
            enabled: true,
            shadow_strength: 0.58,
            ao_strength: 0.24,
            cloud_shadow_strength: 0.36,
            haze_strength: 0.35,
            wet_reflection_strength: 0.95,
            sky_fill_strength: 0.60,
            dapple_strength: 0.50,
        }
    }
}

pub struct WorldFxPlugin;

impl Plugin for WorldFxPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "world_shader.wesl");
        embedded_asset!(app, "world_shadow_mask.wesl");

        app.add_plugins((
            Material2dPlugin::<WorldFxMaterial>::default(),
            Material2dPlugin::<WorldShadowMaskMaterial>::default(),
        ))
        .init_resource::<SkyState>()
        .init_resource::<WorldFxConfig>()
        .init_resource::<PlayerShadowOccluder>()
        .add_systems(Update, handle_world_fx_hotkeys)
        // PostUpdate runs after the water plugin's scene hotkeys / texture packing, so a
        // scene switch never leaves the overlay or shadow mask one frame stale.
        .add_systems(
            PostUpdate,
            (spawn_world_fx_overlay, spawn_world_shadow_mask, sync_world_fx_uniforms).chain(),
        );
    }
}

/// Spawns the two full-canvas world-FX overlay quads once the water scene textures exist.
/// The quads copy the water canvas transform's scale so the very first frame is pixel-locked
/// even on HiDPI windows (later resize/scale changes are kept in sync by
/// `water.rs::update_integer_pixel_scale`, whose query includes `WorldFxCanvas`).
fn spawn_world_fx_overlay(
    mut commands: Commands,
    sim: Option<Res<WaterSim>>,
    existing: Query<(), With<WorldFxCanvas>>,
    canvas_q: Query<&Transform, (With<WaterCanvasSprite>, Without<WorldFxCanvas>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WorldFxMaterial>>,
) {
    let Some(sim) = sim else { return };
    if !existing.is_empty() {
        return;
    }
    let Ok(canvas_tf) = canvas_q.single() else { return };
    let mesh = meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32));
    for (pass, z) in [(0u8, WORLD_FX_SURFACE_Z), (1u8, WORLD_FX_SHADOW_Z)] {
        let material = materials.add(WorldFxMaterial {
            uniforms: WorldFxUniforms {
                fx_light: Vec4::new(0.0, 0.0, 0.0, pass as f32),
                ..default()
            },
            world_tex: sim.world_tex.clone(),
            sky_tex: sim.sky_tex.clone(),
            cloud_shadow_tex: sim.cloud_shadow_tex.clone(),
            shadow_mask_tex: sim.world_shadow_mask_tex.clone(),
        });
        commands.spawn((
            WorldFxCanvas,
            WorldFxPass(pass),
            Visibility::Inherited,
            Mesh2d(mesh.clone()),
            MeshMaterial2d(material),
            Transform::from_xyz(0.0, 0.0, z).with_scale(canvas_tf.scale),
        ));
    }
}

/// Spawns the offscreen 480x270 heightfield shadow-mask camera + quad once the water textures
/// exist. It renders before the main camera and feeds `world_shader.wesl`'s soft shadow composite.
fn spawn_world_shadow_mask(
    mut commands: Commands,
    sim: Option<Res<WaterSim>>,
    existing: Query<(), With<WorldShadowMaskQuad>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WorldShadowMaskMaterial>>,
) {
    let Some(sim) = sim else { return };
    if !existing.is_empty() {
        return;
    }
    let mat = materials.add(WorldShadowMaskMaterial {
        uniforms: WorldShadowMaskUniforms::default(),
        world_tex: sim.world_tex.clone(),
    });
    commands.spawn((
        SkyPassCamera,
        Camera2d,
        Camera {
            order: -5,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(sim.world_shadow_mask_tex.clone()),
        RenderLayers::layer(WORLD_SHADOW_LAYER),
        Msaa::Off,
    ));
    commands.spawn((
        WorldShadowMaskQuad,
        Mesh2d(meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32))),
        MeshMaterial2d(mat),
        Transform::default(),
        RenderLayers::layer(WORLD_SHADOW_LAYER),
    ));
}

/// `F` toggles the world overlay; `[` / `]` scrub time of day; `\` resets to noon; `P` pauses
/// or resumes the automatic day/night cycle.
fn handle_world_fx_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut fx: ResMut<WorldFxConfig>,
    mut sky: ResMut<SkyState>,
) {
    if keys.just_pressed(KeyCode::BracketLeft) {
        sky.time_of_day = (sky.time_of_day - sky.scrub_step).rem_euclid(1.0);
    }
    if keys.just_pressed(KeyCode::BracketRight) {
        sky.time_of_day = (sky.time_of_day + sky.scrub_step).rem_euclid(1.0);
    }
    if keys.just_pressed(KeyCode::Backslash) {
        sky.time_of_day = 0.5;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        sky.auto_cycle = !sky.auto_cycle;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        fx.enabled = !fx.enabled;
    }
}

fn sync_world_fx_uniforms(
    cfg: Res<WaterConfig>,
    fx: Res<WorldFxConfig>,
    sky: Res<SkyState>,
    sim: Option<Res<WaterSim>>,
    player_occluder: Option<Res<PlayerShadowOccluder>>,
    mut canvas_q: Query<(
        &MeshMaterial2d<WorldFxMaterial>,
        &WorldFxPass,
        &mut Visibility,
    )>,
    mut materials: ResMut<Assets<WorldFxMaterial>>,
    mask_q: Query<&MeshMaterial2d<WorldShadowMaskMaterial>>,
    mut mask_materials: ResMut<Assets<WorldShadowMaskMaterial>>,
) {
    let Some(sim) = sim else { return };
    // Active light: the sun by day, the moon at night (direction + strength from SkyState).
    let sun = sky.light_dir();
    let day = sky.light_strength();
    // Land scenes bake `world_tex`; Ocean leaves its world field flat (cloud shadows/haze only).
    // The overlay runs wherever FX is enabled.
    let active = fx.enabled;
    let (px, py, ph, pr) = player_occluder
        .as_deref()
        .map(|p| (p.x, p.y, p.height, p.radius))
        .unwrap_or((0.0, 0.0, 0.0, 0.0));
    let fx_bounds = match sim.scene_kind {
        WaterSceneKind::Pond => Vec4::new(POND_CX, POND_CY, POND_RX, POND_RY),
        WaterSceneKind::Swamp => Vec4::new(SWAMP_CX, SWAMP_CY, SWAMP_RX, SWAMP_RY),
        // Original scenes use the full view as the gentle reflection fan.
        _ => Vec4::new(
            VIEW_WIDTH as f32 * 0.5,
            VIEW_HEIGHT as f32 * 0.5,
            VIEW_WIDTH as f32 * 0.5,
            VIEW_HEIGHT as f32 * 0.5,
        ),
    };

    for (mat_q, pass, mut visibility) in &mut canvas_q {
        // Hidden quads cost nothing in scenes where the world shader is not active.
        *visibility = if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        let Some(mut mat) = materials.get_mut(&mat_q.0) else { continue };
        // Re-sync handles in case the simulation textures were replaced.
        mat.world_tex = sim.world_tex.clone();
        mat.sky_tex = sim.sky_tex.clone();
        mat.cloud_shadow_tex = sim.cloud_shadow_tex.clone();
        mat.shadow_mask_tex = sim.world_shadow_mask_tex.clone();
        mat.uniforms.time_and_screen = Vec4::new(
            sim.elapsed,
            VIEW_WIDTH as f32,
            VIEW_HEIGHT as f32,
            cfg.perspective_y_scale,
        );
        mat.uniforms.sun_dir = Vec4::new(sun.x, sun.y, sun.z, day);
        mat.uniforms.sky_rot = Vec4::new(1.0, 0.0, if active { 1.0 } else { 0.0 }, sky.night_factor());
        mat.uniforms.pond_bounds = fx_bounds;
        mat.uniforms.fx_strength = Vec4::new(
            fx.shadow_strength,
            fx.ao_strength,
            fx.cloud_shadow_strength,
            fx.haze_strength,
        );
        mat.uniforms.fx_light = Vec4::new(
            fx.wet_reflection_strength,
            fx.sky_fill_strength,
            fx.dapple_strength,
            pass.0 as f32,
        );
    }

    // Keep the offscreen shadow-mask pass in sync with the live light & world textures.
    for mq in &mask_q {
        if let Some(mut mat) = mask_materials.get_mut(&mq.0) {
            mat.world_tex = sim.world_tex.clone();
            mat.uniforms.time_and_screen = Vec4::new(
                sim.elapsed,
                VIEW_WIDTH as f32,
                VIEW_HEIGHT as f32,
                cfg.perspective_y_scale,
            );
            mat.uniforms.light_dir = Vec4::new(sun.x, sun.y, sun.z, day);
            mat.uniforms.params = Vec4::new(24.0, 0.0, 0.0, 0.0);
            mat.uniforms.player_info = Vec4::new(px, py, ph, pr);
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_follows_sun_by_day_and_moon_by_night() {
        let noon = SkyState {
            time_of_day: 0.5,
            ..Default::default()
        };
        assert_eq!(noon.light_dir(), noon.sun_dir());
        assert!(noon.light_strength() > 0.99);

        let midnight = SkyState {
            time_of_day: 0.0,
            ..Default::default()
        };
        assert_eq!(midnight.light_dir(), midnight.moon_dir());
        assert!(midnight.light_strength() > 0.2 && midnight.light_strength() < 0.5);
        assert!(midnight.light_dir().y > 0.5, "moon is up at night");
    }

    #[test]
    fn default_config_drives_visible_effects() {
        let cfg = WorldFxConfig::default();
        // The real-time world lighting overlay runs by default so shadows/AO follow the sky.
        assert!(cfg.enabled);
        assert!(cfg.shadow_strength > 0.3 && cfg.shadow_strength <= 1.0);
        assert!(cfg.wet_reflection_strength > 0.3);
        assert!(cfg.cloud_shadow_strength > 0.05);
    }
}
