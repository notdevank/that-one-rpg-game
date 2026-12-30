//! Terrain Sky, Day/Night Cycle & Cloud Shadows — the live sky/skybox stack from the
//! Shader Lab / water game, running on the smooth-terrain RPG (`--bin terrain`).
//!
//! * `src/sky_pass.wesl` **mode 0** renders the procedural equirect sky (512×256) every
//!   frame into `sky_tex`: Rayleigh/Mie gradient, sun/moon discs + coronas, stars & Milky
//!   Way, wispy cirrus and domain-warped cumulus banks lit by the live sun/moon.
//! * `sky_pass.wesl` **mode 1** projects the SAME cumulus field along the active light
//!   into a fixed 512×288 `cloud_shadow_tex`, world-anchored via `map_origin` (the camera's
//!   ground position) and sized to the camera's cover view, so drifting cloud shade stays
//!   locked to the clouds in the sky and reflections while the open world scrolls.
//! * `shaders/cloud_shadow.wesl` composites that map once above all world sprites with the
//!   lab/world-shader 13-tap wide low-pass and neutral Multiply darkening; the additive
//!   atmosphere pass also samples it to occlude god rays (`J` cycles Off/Subtle/Soft).
//! * `night_tint.wesl` darkens the world at dusk/night (below the atmosphere shade/additive
//!   passes, like the lab's overlay root above `NightTintCanvas`, so god rays, glow pools
//!   and fireflies stay luminous at night).
//! * Shared [`SkyState`] advances every frame: `P` pauses/resumes the auto cycle, `[`/`]`
//!   scrub time, `\` resets to noon, `T` cycles the lab's mood presets
//!   (Morning/Noon/Sunset/Twilight/Night). Foliage rim light, 2-pass sprite shadows,
//!   atmosphere/glowcaps, cloud shadows, night tint, fireflies and the world water
//!   reflections all follow this one clock (water_world syncs its sky from this resource).
//! * HDR fireflies: deterministic world-anchored pool (hashed cells around the camera),
//!   visible from dusk through deep night, HDR amber/cyan so the HDR camera's bloom halos
//!   them; `O` toggles them.

use bevy::{
    asset::RenderAssetUsages,
    camera::{RenderTarget, visibility::RenderLayers},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    sprite_render::{Material2dPlugin, MeshMaterial2d},
    window::PrimaryWindow,
};

use crate::sky_pass::{
    CLOUD_SHADOW_LAYER, NightTintMaterial, NightTintUniforms, SKY_PASS_LAYER, SKY_TEX_HEIGHT,
    SKY_TEX_WIDTH, SkyPassMaterial, SkyPassUniforms, SkyState, register_embedded_sky_shaders,
};

use super::runtime::{CameraRig, SmoothCamera, SmoothSet};
use super::shader_fx::{
    CloudShadowMaterial, CloudShadowUniforms, FxQuadMesh, TerrainFxConfig, view_metrics,
};
use super::weather::WeatherSystem;
use crate::weather::biome_weather_profile;

/// Cloud-shadow map resolution (uv-space data; world scale comes from `map_params`).
pub const CLOUD_TEX_W: u32 = 512;
pub const CLOUD_TEX_H: u32 = 288;

/// Cloud-shadow overlay sits above every world sprite/particle and the relief shadow pass
/// (4.05), below night tint.
const CLOUD_Z: f32 = 4.3;
/// Night darkness sits below the atmosphere shade (5.5) / additive (6.0) passes.
const NIGHT_Z: f32 = 5.0;
/// HDR fireflies sit above every other world overlay, below the Bevy UI HUD.
const FIREFLY_Z: f32 = 6.5;

const FIREFLY_POOL: usize = 192;
const FIREFLY_CELL: f32 = 56.0;
const FIREFLY_DENSITY: f32 = 0.28;
/// The open-world cloud map maps screen-row world y uncompressed onto the cloud plane
/// (`map_params.z = 1`) so shadows stay world-anchored while the camera scrolls; the fixed
/// lab scenes keep their `perspective_y_scale` (0.64) in `sky_pass.rs`.
const CLOUD_MAP_Y_SCALE: f32 = 1.0;

// ============================================================================
// Mood presets (from the Shader Lab)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MoodPreset {
    Morning,
    Noon,
    Sunset,
    Twilight,
    Night,
}

impl MoodPreset {
    pub fn next(self) -> Self {
        match self {
            MoodPreset::Morning => MoodPreset::Noon,
            MoodPreset::Noon => MoodPreset::Sunset,
            MoodPreset::Sunset => MoodPreset::Twilight,
            MoodPreset::Twilight => MoodPreset::Night,
            MoodPreset::Night => MoodPreset::Morning,
        }
    }

    pub fn time_of_day(self) -> f32 {
        match self {
            MoodPreset::Morning => 0.34,
            MoodPreset::Noon => 0.50,
            MoodPreset::Sunset => 0.72,
            MoodPreset::Twilight => 0.79,
            MoodPreset::Night => 0.02,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MoodPreset::Morning => "Morning",
            MoodPreset::Noon => "Noon",
            MoodPreset::Sunset => "Sunset",
            MoodPreset::Twilight => "Twilight",
            MoodPreset::Night => "Night",
        }
    }
}

/// Current mood preset selected with `T`.
#[derive(Resource)]
pub struct TerrainMood(pub MoodPreset);

impl Default for TerrainMood {
    fn default() -> Self {
        Self(MoodPreset::Noon)
    }
}

// ============================================================================
// Resources / components
// ============================================================================

#[derive(Component)]
struct TerrainSkyCamera;

#[derive(Component)]
struct TerrainCloudCamera;

#[derive(Component)]
struct CloudShadowQuad;

#[derive(Component)]
struct NightTintQuad;

#[derive(Component)]
struct FireflySprite;

/// Terrain-owned handles for the sky pass, cloud-shadow overlay, night tint and fireflies.
#[derive(Resource)]
pub struct TerrainSky {
    initialized: bool,
    sky_tex: Option<Handle<Image>>,
    cloud_shadow_tex: Option<Handle<Image>>,
    cloud_atlas_tex: Option<Handle<Image>>,
    sky_mat: Option<Handle<SkyPassMaterial>>,
    cloud_mat: Option<Handle<SkyPassMaterial>>,
    cloud_overlay_mat: Option<Handle<CloudShadowMaterial>>,
    night_mat: Option<Handle<NightTintMaterial>>,
    cloud_cover: (f32, f32),
    /// Seconds accumulated since the two offscreen sky cameras (equirect sky + cloud map)
    /// last rendered. Those passes paint soft, slowly drifting fields, so once the sky inputs
    /// are steady they render at `SKY_REDRAW_INTERVAL` instead of every frame.
    sky_since_draw: f32,
    /// Sky inputs at the last rendered pass: `[time_of_day, cloud_time, cloud_coverage,
    /// cloud_wind.x, cloud_wind.y, day, twilight, night]`. A jump larger than normal drift
    /// (time scrub, mood preset, pause) forces an immediate redraw.
    last_sky_draw: Option<[f32; 8]>,
}

impl Default for TerrainSky {
    fn default() -> Self {
        Self {
            initialized: false,
            sky_tex: None,
            cloud_shadow_tex: None,
            cloud_atlas_tex: None,
            sky_mat: None,
            cloud_mat: None,
            cloud_overlay_mat: None,
            night_mat: None,
            cloud_cover: (0.0, 0.0),
            sky_since_draw: 0.0,
            last_sky_draw: None,
        }
    }
}

/// Minimum wall-time between offscreen sky-pass redraws (20 Hz) when nothing jumps.
const SKY_REDRAW_INTERVAL: f32 = 0.05;

impl TerrainSky {
    pub fn is_ready(&self) -> bool {
        self.initialized
    }

    /// Live equirect sky texture (512×256, linear-filtered render target).
    pub fn sky_tex(&self) -> Option<Handle<Image>> {
        self.sky_tex.clone()
    }

    /// Live cloud-shadow map (512×288, linear-filtered render target, R = coverage).
    pub fn cloud_shadow_tex(&self) -> Option<Handle<Image>> {
        self.cloud_shadow_tex.clone()
    }

    /// World-plane size of the current cloud-shadow map (the camera's cover view).
    pub fn cloud_cover(&self) -> (f32, f32) {
        self.cloud_cover
    }
}

// ============================================================================
// Plugin
// ============================================================================

/// Adds the sky pass, shared day/night clock, cloud shadows, night tint & fireflies.
pub struct TerrainSkyPlugin;

impl Plugin for TerrainSkyPlugin {
    fn build(&self, app: &mut App) {
        register_embedded_sky_shaders(app);
        if !app.is_plugin_added::<Material2dPlugin<SkyPassMaterial>>() {
            app.add_plugins(Material2dPlugin::<SkyPassMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<NightTintMaterial>>() {
            app.add_plugins(Material2dPlugin::<NightTintMaterial>::default());
        }
        // `SkyPassPlugin` (the old water game) already advances the shared `SkyState`; only
        // add our own advance system when it is not present, so both plugins can coexist.
        let add_advance = !app.is_plugin_added::<crate::sky_pass::SkyPassPlugin>();
        app.init_resource::<SkyState>()
            .init_resource::<TerrainSky>()
            .init_resource::<TerrainMood>();
        if add_advance {
            app.add_systems(
                Update,
                (advance_sky_state, sky_hotkeys)
                    .chain()
                    .in_set(SmoothSet::Input),
            );
        } else {
            app.add_systems(Update, sky_hotkeys.in_set(SmoothSet::Input));
        }
        app
            .add_systems(
                Update,
                (ensure_sky_scene, sync_sky_pass, sync_fireflies)
                    .chain()
                    .after(SmoothSet::Sync),
            );
    }
}

// ============================================================================
// Helpers
// ============================================================================

fn linear_target_sampler(label: &'static str, repeat_u: bool) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some(label.into()),
        address_mode_u: if repeat_u {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        },
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    })
}

fn make_linear_target(
    width: u32,
    height: u32,
    format: TextureFormat,
    repeat_u: bool,
    label: &'static str,
) -> Image {
    let mut image = Image::new_target_texture(width, height, format, None);
    image.sampler = linear_target_sampler(label, repeat_u);
    image
}

fn make_flat_image() -> Image {
    Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![255, 255, 255, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// Deterministic 0..1 hash of an integer firefly cell + salt.
fn cell_hash(cx: i32, cy: i32, salt: u32) -> f32 {
    let mut x = (cx as u32)
        .wrapping_mul(0x9E37_79B1)
        ^ (cy as u32).wrapping_mul(0x85EB_CA6B)
        ^ salt.wrapping_mul(0xC2B2_AE35);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

// ============================================================================
// Systems: clock
// ============================================================================

fn advance_sky_state(time: Res<Time>, mut sky: ResMut<SkyState>) {
    sky.advance(time.delta_secs());
}

fn sky_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut sky: ResMut<SkyState>,
    mut mood: ResMut<TerrainMood>,
    prompt: Option<Res<super::runtime::SeedPrompt>>,
) {
    // The in-game seed prompt swallows gameplay keys while open.
    if prompt.as_deref().is_some_and(|p| p.open) {
        return;
    }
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
    if keys.just_pressed(KeyCode::KeyT) {
        mood.0 = mood.0.next();
        sky.time_of_day = mood.0.time_of_day();
    }
}

// ============================================================================
// Systems: sky pass / overlays
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn ensure_sky_scene(
    mut commands: Commands,
    mut state: ResMut<TerrainSky>,
    quad: Res<FxQuadMesh>,
    cam_q: Query<(), With<SmoothCamera>>,
    mut images: ResMut<Assets<Image>>,
    mut sky_mats: ResMut<Assets<SkyPassMaterial>>,
    mut cloud_mats: ResMut<Assets<CloudShadowMaterial>>,
    mut night_mats: ResMut<Assets<NightTintMaterial>>,
) {
    if state.initialized || cam_q.is_empty() {
        return;
    }
    let sky_tex = images.add(make_linear_target(
        SKY_TEX_WIDTH,
        SKY_TEX_HEIGHT,
        TextureFormat::Rgba8UnormSrgb,
        true,
        "terrain_sky_equirect",
    ));
    let mut cloud_shadow_img = make_linear_target(
        CLOUD_TEX_W,
        CLOUD_TEX_H,
        TextureFormat::Rgba8Unorm,
        false,
        "terrain_cloud_shadow_map",
    );
    cloud_shadow_img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("terrain_cloud_shadow_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    let cloud_shadow_tex = images.add(cloud_shadow_img);
    let cloud_atlas = images.add(make_flat_image());

    // 1. Equirect sky pass (512×256 equirect; linear-filtered render target).
    let sky_mat = sky_mats.add(SkyPassMaterial {
        uniforms: SkyPassUniforms {
            time_and_mode: Vec4::new(
                0.0,
                0.0,
                SKY_TEX_WIDTH as f32,
                SKY_TEX_HEIGHT as f32,
            ),
            ..default()
        },
        cloud_tex: cloud_atlas.clone(),
    });
    commands.spawn((
        TerrainSkyCamera,
        Camera2d,
        Camera {
            order: -20,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(sky_tex.clone()),
        RenderLayers::layer(SKY_PASS_LAYER),
        Msaa::Off,
    ));
    commands.spawn((
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(sky_mat.clone()),
        Transform::default().with_scale(Vec3::new(
            SKY_TEX_WIDTH as f32,
            SKY_TEX_HEIGHT as f32,
            1.0,
        )),
        RenderLayers::layer(SKY_PASS_LAYER),
    ));

    // 2. Cloud-shadow projection pass (fixed 512×288 map, world-anchored via `map_origin`).
    let cloud_mat = sky_mats.add(SkyPassMaterial {
        uniforms: SkyPassUniforms {
            time_and_mode: Vec4::new(0.0, 1.0, CLOUD_TEX_W as f32, CLOUD_TEX_H as f32),
            ..default()
        },
        cloud_tex: cloud_atlas.clone(),
    });
    commands.spawn((
        TerrainCloudCamera,
        Camera2d,
        Camera {
            order: -10,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(cloud_shadow_tex.clone()),
        RenderLayers::layer(CLOUD_SHADOW_LAYER),
        Msaa::Off,
    ));
    commands.spawn((
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(cloud_mat.clone()),
        Transform::default().with_scale(Vec3::new(
            CLOUD_TEX_W as f32,
            CLOUD_TEX_H as f32,
            1.0,
        )),
        RenderLayers::layer(CLOUD_SHADOW_LAYER),
    ));

    // 3. Soft neutral cloud-shadow composite above every world sprite.
    let overlay_mat = cloud_mats.add(CloudShadowMaterial {
        uniforms: CloudShadowUniforms::default(),
        cloud_shadow_tex: cloud_shadow_tex.clone(),
    });
    commands.spawn((
        CloudShadowQuad,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(overlay_mat.clone()),
        Transform::from_xyz(0.0, 0.0, CLOUD_Z),
    ));

    // 4. Night darkness overlay (below atmosphere shade/additive passes, above cloud shade).
    let night_mat = night_mats.add(NightTintMaterial {
        uniforms: NightTintUniforms::default(),
    });
    commands.spawn((
        NightTintQuad,
        Visibility::Hidden,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(night_mat.clone()),
        Transform::from_xyz(0.0, 0.0, NIGHT_Z),
    ));

    // 5. Pooled HDR firefly sprites (hidden by day; placed in `sync_fireflies`).
    for _ in 0..FIREFLY_POOL {
        commands.spawn((
            FireflySprite,
            Sprite {
                color: Color::linear_rgb(3.65, 2.75, 0.65),
                custom_size: Some(Vec2::splat(2.0)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, FIREFLY_Z),
            Visibility::Hidden,
        ));
    }

    state.sky_tex = Some(sky_tex);
    state.cloud_shadow_tex = Some(cloud_shadow_tex);
    state.cloud_atlas_tex = Some(cloud_atlas);
    state.sky_mat = Some(sky_mat);
    state.cloud_mat = Some(cloud_mat);
    state.cloud_overlay_mat = Some(overlay_mat);
    state.night_mat = Some(night_mat);
    state.initialized = true;
}

/// Updates the sky/cloud pass uniforms (shared clock + sun/moon/cloud state), the
/// world-anchored cloud-shadow composite, the night tint overlay and its visibility.
#[allow(clippy::too_many_arguments)]
fn sync_sky_pass(
    time: Res<Time>,
    cfg: Res<TerrainFxConfig>,
    sky: Res<SkyState>,
    weather: Option<Res<WeatherSystem>>,
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    main_cam_q: Query<&Transform, With<SmoothCamera>>,
    mut state: ResMut<TerrainSky>,
    mut sky_mats: ResMut<Assets<SkyPassMaterial>>,
    mut cloud_mats: ResMut<Assets<CloudShadowMaterial>>,
    mut night_mats: ResMut<Assets<NightTintMaterial>>,
    mut sky_cam_q: Query<&mut Camera, With<TerrainSkyCamera>>,
    mut cloud_cam_q: Query<&mut Camera, (With<TerrainCloudCamera>, Without<TerrainSkyCamera>)>,
    mut cloud_tf_q: Query<
        &mut Transform,
        (
            With<CloudShadowQuad>,
            Without<SmoothCamera>,
            Without<NightTintQuad>,
        ),
    >,
    mut night_q: Query<
        (&mut Transform, &mut Visibility),
        (
            With<NightTintQuad>,
            Without<SmoothCamera>,
            Without<CloudShadowQuad>,
        ),
    >,
) {
    if !state.initialized {
        return;
    }
    let Ok(cam_tf) = main_cam_q.single() else {
        return;
    };
    let m = view_metrics(&window_q, &rig);
    let cam_x = cam_tf.translation.x;
    let cam_screen_y = -cam_tf.translation.y;

    let sun = sky.sun_dir();
    let moon = sky.moon_dir();
    let light = sky.light_dir();
    // `Z` (all FX off) also turns off weather's visual sky grading/occlusion; cloud cover
    // itself stays driven by the weather simulation (it is a world state, not a filter).
    let weather_p = if cfg.all_fx {
        weather
            .as_deref()
            .map(|w| w.state.params)
            .unwrap_or_default()
    } else {
        crate::weather::WeatherParams::ZERO
    };
    let storm = weather_p.storm.clamp(0.0, 1.0);
    let cloud = sky.cloud_coverage.clamp(0.0, 1.0);
    // Overcast hides the sun/moon discs and starfield; precip dims the moon further.
    let body_occl = 1.0 - 0.85 * cloud;
    let sun_vis = sky.sun_visibility() * body_occl;
    let moon_vis = sky.moon_visibility() * body_occl * (1.0 - 0.70 * weather_p.precip().clamp(0.0, 1.0));
    let mood = Vec4::new(sky.day_factor(), sky.twilight_factor(), sky.night_factor(), storm);
    let cloud_t = sky.cloud_time;

    // Throttle the two offscreen sky passes (equirect sky + cloud-shadow map): they paint
    // soft, slowly drifting fields, so redraw at ~20 Hz, or immediately when an input jumps
    // (time scrub / mood preset / pause / coverage / wind). The cloud-shade overlay and
    // night tint below still follow the camera every frame.
    let cur = [
        sky.time_of_day,
        cloud_t,
        sky.cloud_coverage,
        sky.cloud_wind.x,
        sky.cloud_wind.y,
        sky.day_factor(),
        sky.twilight_factor(),
        sky.night_factor(),
    ];
    let draw_now = match state.last_sky_draw {
        None => true,
        Some(p) => {
            state.sky_since_draw += time.delta_secs();
            state.sky_since_draw >= SKY_REDRAW_INTERVAL
                || (cur[0] - p[0]).abs() > 0.004
                || (cur[1] - p[1]).abs() > 0.25
                || (cur[2] - p[2]).abs() > 0.02
                || (cur[3] - p[3]).abs() > 0.05
                || (cur[4] - p[4]).abs() > 0.05
                || (cur[5] - p[5]).abs() > 0.03
                || (cur[6] - p[6]).abs() > 0.03
                || (cur[7] - p[7]).abs() > 0.03
        }
    };
    if draw_now {
        state.sky_since_draw = 0.0;
        state.last_sky_draw = Some(cur);
    }
    if let Ok(mut cam) = sky_cam_q.single_mut() {
        cam.is_active = draw_now;
    }
    if let Ok(mut cam) = cloud_cam_q.single_mut() {
        cam.is_active = draw_now;
    }
    if draw_now {
        for (mat_h, mode, w, h) in [
            (
                state.sky_mat.as_ref(),
                0.0,
                SKY_TEX_WIDTH as f32,
                SKY_TEX_HEIGHT as f32,
            ),
            (
                state.cloud_mat.as_ref(),
                1.0,
                CLOUD_TEX_W as f32,
                CLOUD_TEX_H as f32,
            ),
        ] {
            if let Some(mat_h) = mat_h
                && let Some(mut mat) = sky_mats.get_mut(mat_h)
            {
                mat.uniforms.time_and_mode = Vec4::new(cloud_t, mode, w, h);
                mat.uniforms.sun_dir = Vec4::new(sun.x, sun.y, sun.z, sun_vis);
                mat.uniforms.moon_dir = Vec4::new(moon.x, moon.y, moon.z, moon_vis);
                mat.uniforms.light_dir =
                    Vec4::new(light.x, light.y, light.z, sky.light_strength());
                mat.uniforms.cloud_params = Vec4::new(
                    sky.cloud_coverage,
                    1.0,
                    sky.cloud_wind.x,
                    sky.cloud_wind.y,
                );
                mat.uniforms.mood = mood;
                mat.uniforms.map_params = Vec4::new(m.cover_w, m.cover_h, CLOUD_MAP_Y_SCALE, 0.0);
                mat.uniforms.map_origin = Vec4::new(cam_x, cam_screen_y, 0.0, 0.0);
            }
        }
    }
    state.cloud_cover = (m.cover_w.max(1.0), m.cover_h.max(1.0));

    // Cloud-shadow composite: spans the cloud map's cover rect (uv maps 1:1 to the map),
    // blur radius ~30 world px converted to cloud-map texels so the penumbra stays constant.
    let cmode = cfg.cloud_mode_effective();
    let strength = cfg.cloud_strength();
    let rx = 30.0 * CLOUD_TEX_W as f32 / m.cover_w.max(1.0);
    let ry = 30.0 * CLOUD_TEX_H as f32 / m.cover_h.max(1.0);
    if let Some(mat_h) = &state.cloud_overlay_mat
        && let Some(mut mat) = cloud_mats.get_mut(mat_h)
    {
        mat.uniforms = CloudShadowUniforms {
            params: Vec4::new(cmode as f32, strength, 1.0, storm),
            view_info: Vec4::new(CLOUD_TEX_W as f32, CLOUD_TEX_H as f32, rx, ry),
        };
    }
    if let Ok(mut tf) = cloud_tf_q.single_mut() {
        tf.translation = Vec3::new(cam_tf.translation.x, cam_tf.translation.y, CLOUD_Z);
        tf.scale = Vec3::new(m.cover_w.max(1.0), m.cover_h.max(1.0), 1.0);
    }

    // Night tint: spans the visible viewport above the cloud shade & below atmosphere passes.
    let night = sky.night_factor();
    let tw = sky.twilight_factor();
    if let Some(mat_h) = &state.night_mat
        && let Some(mut mat) = night_mats.get_mut(mat_h)
    {
        mat.uniforms.mood = Vec4::new(night, tw, 0.0, 0.0);
    }
    if let Ok((mut tf, mut vis)) = night_q.single_mut() {
        tf.translation = Vec3::new(cam_tf.translation.x, cam_tf.translation.y, NIGHT_Z);
        tf.scale = Vec3::new(m.vis_w.max(1.0), m.vis_h.max(1.0), 1.0);
        *vis = if night > 0.01 || tw > 0.05 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

/// Deterministic world-anchored fireflies around the camera: one hashed candidate per
/// 56 px cell (~28% occupancy) drifting on tiny lissajous paths; HDR amber/cyan cores so
/// the HDR camera's bloom gives them soft halos. Visible from dusk through deep night.
/// Weather gates occupancy: biome affinity (marsh/meadow/rainforest best; snow, desert and
/// highland none) times the damp-calm-mild-night factor, so rain/storm/snow hide them and
/// a clear mild night brings them back.
#[derive(Default)]
struct FireflyCellCache {
    seed: u64,
    affinities: std::collections::HashMap<(i32, i32), f32>,
}

#[allow(clippy::too_many_arguments)]
fn sync_fireflies(
    time: Res<Time>,
    cfg: Res<TerrainFxConfig>,
    sky: Res<SkyState>,
    world: Option<Res<super::runtime::SmoothWorld>>,
    weather: Option<Res<WeatherSystem>>,
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    state: Res<TerrainSky>,
    mut cache: Local<FireflyCellCache>,
    mut pool_q: Query<(&mut Transform, &mut Sprite, &mut Visibility), With<FireflySprite>>,
) {
    if !state.initialized {
        return;
    }
    let night = sky.night_factor();
    let tw = sky.twilight_factor();
    let glow = (night + tw * 0.55).clamp(0.0, 1.0);
    let weather_factor = weather
        .as_deref()
        .map(|w| w.state.firefly_factor())
        .unwrap_or(1.0);
    let base_density = FIREFLY_DENSITY * weather_factor;
    let show = cfg.all_fx && cfg.fireflies && glow > 0.08 && base_density > 0.002;

    let mut spots: Vec<(f32, f32, f32, f32)> = Vec::new();
    if show {
        let m = view_metrics(&window_q, &rig);
        let cam_x = rig.snapped.0;
        let cam_y = rig.snapped.1;
        let left = cam_x - m.vis_w * 0.5 - FIREFLY_CELL;
        let right = cam_x + m.vis_w * 0.5 + FIREFLY_CELL;
        let top = cam_y - m.vis_h * 0.5 - FIREFLY_CELL;
        let bottom = cam_y + m.vis_h * 0.5 + FIREFLY_CELL;
        let t = time.elapsed_secs();
        let cx0 = (left / FIREFLY_CELL).floor() as i32;
        let cx1 = (right / FIREFLY_CELL).ceil() as i32;
        let cy0 = (top / FIREFLY_CELL).floor() as i32;
        let cy1 = (bottom / FIREFLY_CELL).ceil() as i32;
        'cells: for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let affinity = match world.as_deref() {
                    Some(w) => {
                        if cache.seed != w.seed {
                            cache.affinities.clear();
                            cache.seed = w.seed;
                        }
                        *cache.affinities.entry((cx, cy)).or_insert_with(|| {
                            let bx = (cx as f32 + 0.5) * FIREFLY_CELL;
                            let by = (cy as f32 + 0.5) * FIREFLY_CELL;
                            biome_weather_profile(w.terrain.biome_at(bx, by))
                                .firefly_affinity
                        })
                    }
                    None => 1.0,
                };
                let density = (base_density * affinity).clamp(0.0, 0.62);
                if density <= 0.0005 || cell_hash(cx, cy, 0) >= density {
                    continue;
                }
                let bx = (cx as f32 + cell_hash(cx, cy, 1)) * FIREFLY_CELL;
                let by = (cy as f32 + cell_hash(cx, cy, 2)) * FIREFLY_CELL;
                let ph = cell_hash(cx, cy, 3) * std::f32::consts::TAU;
                let ox = (t * 0.55 + ph).sin() * 9.0 + (t * 1.2 + ph * 2.1).cos() * 3.0;
                let oy = (t * 0.8 + ph * 1.7).cos() * 6.0 + (t * 1.1 + ph).sin() * 2.0;
                let wx = bx + ox;
                let sy = by + oy;
                if wx < left || wx > right || sy < top || sy > bottom {
                    continue;
                }
                spots.push((wx, sy, ph, cell_hash(cx, cy, 4)));
                if spots.len() >= FIREFLY_POOL {
                    break 'cells;
                }
            }
        }
    }

    let t = time.elapsed_secs();
    for (i, (mut tf, mut spr, mut vis)) in pool_q.iter_mut().enumerate() {
        if !show || i >= spots.len() {
            *vis = Visibility::Hidden;
            continue;
        }
        let (wx, sy, ph, hue) = spots[i];
        tf.translation = Vec3::new(wx, -sy, FIREFLY_Z);
        let pulse = 0.55 + 0.45 * (t * 3.2 + ph * 3.0).sin();
        let inten = (0.35 + 0.65 * glow) * pulse * (0.35 + 0.65 * weather_factor);
        spr.color = if hue < 0.22 {
            Color::linear_rgb(0.55 * inten, 2.85 * inten, 3.65 * inten)
        } else {
            Color::linear_rgb(3.65 * inten, 2.75 * inten, 0.65 * inten)
        };
        *vis = Visibility::Inherited;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mood_presets_cycle_in_lab_order_and_span_the_day() {
        let mut m = MoodPreset::Noon;
        for _ in 0..5 {
            m = m.next();
        }
        assert_eq!(m, MoodPreset::Noon);
        assert!((MoodPreset::Morning.time_of_day() - 0.34).abs() < 1e-6);
        assert!((MoodPreset::Night.time_of_day() - 0.02).abs() < 1e-6);
        let mut labels = std::collections::HashSet::new();
        for m in [
            MoodPreset::Morning,
            MoodPreset::Noon,
            MoodPreset::Sunset,
            MoodPreset::Twilight,
            MoodPreset::Night,
        ] {
            labels.insert(m.label());
        }
        assert_eq!(labels.len(), 5);
    }

    #[test]
    fn firefly_cell_hash_is_deterministic_and_bounded() {
        for (cx, cy) in [(0, 0), (-3, 7), (123, -456), (22, 22)] {
            let h = cell_hash(cx, cy, 0);
            assert!((0.0..=1.0).contains(&h));
            assert_eq!(h, cell_hash(cx, cy, 0));
            assert_ne!(h, cell_hash(cx + 1, cy, 0));
        }
    }

    #[test]
    fn terrain_sky_scene_spawns_and_follows_the_shared_clock_headless() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::InputPlugin;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        fn press(app: &mut App, code: KeyCode) {
            // Press + release so repeated taps of the same key register `just_pressed` again.
            for state in [ButtonState::Pressed, ButtonState::Released] {
                app.world_mut().write_message(KeyboardInput {
                    key_code: code,
                    logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                    state,
                    text: None,
                    repeat: false,
                    window: Entity::PLACEHOLDER,
                });
            }
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(crate::smooth_terrain::runtime::SmoothTerrainPlugin);
        app.update();
        app.update();
        app.update();

        assert!(app.world().resource::<TerrainSky>().is_ready());
        assert!(app.world().resource::<TerrainSky>().sky_tex().is_some());
        assert!(app.world().resource::<TerrainSky>().cloud_shadow_tex().is_some());
        {
            let world = app.world_mut();
            assert_eq!(
                world.query_filtered::<Entity, With<TerrainSkyCamera>>().iter(world).count(),
                1
            );
            assert_eq!(
                world.query_filtered::<Entity, With<TerrainCloudCamera>>().iter(world).count(),
                1
            );
            assert_eq!(
                world.query_filtered::<Entity, With<CloudShadowQuad>>().iter(world).count(),
                1
            );
            assert_eq!(
                world.query_filtered::<Entity, With<NightTintQuad>>().iter(world).count(),
                1
            );
        }

        // Cloud-shadow pass uniforms carry the shared clock + the camera's world anchor.
        {
            let state = app.world().resource::<TerrainSky>();
            let mats = app.world().resource::<Assets<SkyPassMaterial>>();
            let sky_mat = mats.get(state.sky_mat.as_ref().unwrap()).unwrap();
            let cloud_mat = mats.get(state.cloud_mat.as_ref().unwrap()).unwrap();
            assert_eq!(sky_mat.uniforms.time_and_mode.y, 0.0);
            assert_eq!(cloud_mat.uniforms.time_and_mode.y, 1.0);
            let cam = app.world().resource::<CameraRig>().snapped;
            assert!((cloud_mat.uniforms.map_origin.x - cam.0).abs() < 0.01);
            assert!((cloud_mat.uniforms.map_origin.y - cam.1).abs() < 0.01);
            assert_eq!(cloud_mat.uniforms.map_params.z, 1.0, "screen rows map 1:1 to the cloud plane");
            assert!(cloud_mat.uniforms.mood.x > 0.99, "starts at noon daylight");
            let overlay = app
                .world()
                .resource::<Assets<CloudShadowMaterial>>()
                .get(state.cloud_overlay_mat.as_ref().unwrap())
                .unwrap();
            assert_eq!(overlay.uniforms.params.x, 1.0, "subtle cloud shadows default");
            assert!(overlay.uniforms.params.y > 0.15);
        }
        // At noon: night tint and fireflies are hidden.
        {
            let world = app.world_mut();
            let mut q = world.query_filtered::<&Visibility, With<NightTintQuad>>();
            assert_eq!(*q.iter(world).next().unwrap(), Visibility::Hidden);
        }

        // `]` scrubs forward, `P` pauses the cycle, `T` applies the next mood preset.
        press(&mut app, KeyCode::BracketRight);
        app.update();
        let t_after_scrub = app.world().resource::<SkyState>().time_of_day;
        press(&mut app, KeyCode::KeyP);
        app.update();
        assert!(!app.world().resource::<SkyState>().auto_cycle);
        let t_paused = app.world().resource::<SkyState>().time_of_day;
        app.update();
        assert!((app.world().resource::<SkyState>().time_of_day - t_paused).abs() < 1e-6);
        press(&mut app, KeyCode::KeyT);
        app.update();
        assert_eq!(app.world().resource::<TerrainMood>().0, MoodPreset::Sunset);

        // Midnight: night tint becomes visible, the sky mood is night, fireflies turn on.
        // Fireflies are weather-gated now, so park a clear, mild calm night for this sky test.
        {
            let mut sys = app.world_mut().resource_mut::<WeatherSystem>();
            sys.forced = Some(crate::weather::WeatherKind::Clear);
        }
        app.update();
        {
            let mut sys = app.world_mut().resource_mut::<WeatherSystem>();
            sys.state.temperature_c = 18.0;
            sys.state.wetness = 0.6;
        }
        app.update();
        app.world_mut().resource_mut::<SkyState>().time_of_day = 0.0;
        app.update();
        let night = app.world().resource::<SkyState>().night_factor();
        assert!(night > 0.99);
        {
            let state = app.world().resource::<TerrainSky>();
            let night_mat = app
                .world()
                .resource::<Assets<NightTintMaterial>>()
                .get(state.night_mat.as_ref().unwrap())
                .unwrap();
            assert!(night_mat.uniforms.mood.x > 0.99);
            let cloud_mat = app
                .world()
                .resource::<Assets<SkyPassMaterial>>()
                .get(state.cloud_mat.as_ref().unwrap())
                .unwrap();
            assert!(cloud_mat.uniforms.mood.z > 0.99, "night reaches the sky pass");
        }
        {
            let world = app.world_mut();
            let mut q = world.query_filtered::<&Visibility, With<NightTintQuad>>();
            assert_eq!(*q.iter(world).next().unwrap(), Visibility::Inherited);
            let mut q = world.query_filtered::<&Visibility, With<FireflySprite>>();
            let visible = q.iter(world).filter(|v| **v == Visibility::Inherited).count();
            assert!(visible > 0, "HDR fireflies should be visible at midnight");
        }

        // Cloud mode cycles Subtle → Soft → Off with `J` (default is Subtle).
        press(&mut app, KeyCode::KeyJ);
        app.update();
        assert_eq!(app.world().resource::<TerrainFxConfig>().cloud_mode, 2);
        {
            let state = app.world().resource::<TerrainSky>();
            let overlay = app
                .world()
                .resource::<Assets<CloudShadowMaterial>>()
                .get(state.cloud_overlay_mat.as_ref().unwrap())
                .unwrap();
            assert_eq!(overlay.uniforms.params.x, 2.0);
        }
        press(&mut app, KeyCode::KeyJ);
        app.update();
        assert_eq!(app.world().resource::<TerrainFxConfig>().cloud_mode, 0);
        {
            let state = app.world().resource::<TerrainSky>();
            let overlay = app
                .world()
                .resource::<Assets<CloudShadowMaterial>>()
                .get(state.cloud_overlay_mat.as_ref().unwrap())
                .unwrap();
            assert_eq!(overlay.uniforms.params.x, 0.0);
        }

        let _ = t_after_scrub;
    }
}
