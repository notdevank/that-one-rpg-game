// Dynamic procedural sky + cloud-shadow passes (GPU, offscreen cameras).
//
// Two tiny offscreen 2D cameras render `sky_pass.wesl` into live textures every frame:
//   * SKY pass (equirect 512x256 sRGB): Rayleigh/Mie atmospheric-scattering gradient with
//     Belt-of-Venus twilight, Mie sun corona, cratered moon + aureole, chunky pixel-scale
//     twinkling stars (cores sized so they also read in downsampled water reflections) + faint
//     Milky Way, wispy high cirrus veils and domain-warped cumulus cloud banks lit by the live
//     sun/moon (Henyey-Greenstein forward scattering + silver lining).
//   * CLOUD-SHADOW pass (480x270): projects every ground point along the active light
//     direction (sun by day, moon by night) onto the EXACT SAME cumulus cloud field -> soft
//     feathered real-time cloud shadows locked to the clouds seen in the sky and water.
//
// Water & world materials sample the equirect sky texture through `sky_uv(dir)` and the
// world shadow pass samples the cloud-shadow texture. `SkyState` owns time-of-day, the
// solar arc, cloud coverage and wind, so everything stays consistent.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    camera::{RenderTarget, visibility::RenderLayers},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
    sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d},
};

use crate::water::{VIEW_HEIGHT, VIEW_WIDTH, WaterCanvasSprite, WaterConfig, WaterSim};

/// Sky equirect texture size (2:1 matches the equirect direction mapping).
pub const SKY_TEX_WIDTH: u32 = 512;
pub const SKY_TEX_HEIGHT: u32 = 256;

/// Render layers used to isolate the offscreen passes from the main camera (layer 0).
pub const SKY_PASS_LAYER: usize = 1;
pub const CLOUD_SHADOW_LAYER: usize = 2;

/// `SkyState` — time of day, solar/lunar arc, cloud coverage & wind.
#[derive(Resource, Clone, Debug)]
pub struct SkyState {
    /// 0 = midnight, 0.25 = sunrise, 0.5 = noon, 0.75 = sunset.
    pub time_of_day: f32,
    /// Advance `time_of_day` automatically (toggle with `P`).
    pub auto_cycle: bool,
    /// Real seconds for one full day/night cycle.
    pub day_length_secs: f32,
    /// Time-of-day change per `[` / `]` key tap.
    pub scrub_step: f32,
    /// Fraction of the sky covered by 3D clouds (0..1).
    pub cloud_coverage: f32,
    /// Cloud-layer wind in world units per second (x east, z south).
    pub cloud_wind: Vec2,
    /// Elapsed cloud animation clock (seconds); always advances.
    pub cloud_time: f32,
    /// Weather-driven scale on direct light/shadow strength (1.0 = clear weather; cloud,
    /// precipitation and dust dim it). Written by the smooth-terrain weather system; stays
    /// 1.0 in the fixed water scenes and tests.
    pub weather_light: f32,
}

impl Default for SkyState {
    fn default() -> Self {
        Self {
            time_of_day: 0.5,
            auto_cycle: true,
            day_length_secs: 300.0,
            scrub_step: 0.02,
            cloud_coverage: 0.53,
            cloud_wind: Vec2::new(7.0, 2.5),
            cloud_time: 0.0,
            weather_light: 1.0,
        }
    }
}

impl SkyState {
    pub fn advance(&mut self, dt: f32) {
        self.cloud_time += dt;
        if self.auto_cycle {
            self.time_of_day = (self.time_of_day + dt / self.day_length_secs.max(1.0)).rem_euclid(1.0);
        }
    }

    /// Unit vector toward the sun (+X east/screen-right, +Y up, +Z south/screen-down).
    /// The arc runs east -> high north -> west, so the sun passes through the northern sky
    /// that the 3/4-top-down water reflects.
    pub fn sun_dir(&self) -> Vec3 {
        let phase = (self.time_of_day - 0.25) * std::f32::consts::TAU;
        let u = Vec3::new(0.98, 0.0, -0.20).normalize();
        let v = Vec3::new(0.0, 0.78, -0.56).normalize();
        (u * phase.cos() + v * phase.sin()).normalize()
    }

    /// Moon sits opposite the sun (full moon at midnight, high in the north).
    pub fn moon_dir(&self) -> Vec3 {
        -self.sun_dir()
    }

    /// Active light direction: the sun while it is above the horizon, otherwise the moon.
    pub fn light_dir(&self) -> Vec3 {
        let s = self.sun_dir();
        if s.y > 0.0 { s } else { -s }
    }

    /// 0..1 daylight amount (smooth twilight ramp around the horizon).
    pub fn day_factor(&self) -> f32 {
        smoothstep_f(-0.06, 0.30, self.sun_dir().y)
    }

    /// 1 at deep night, 0 by day.
    pub fn night_factor(&self) -> f32 {
        1.0 - smoothstep_f(-0.22, 0.02, self.sun_dir().y)
    }

    /// 0..1 golden-hour band (peaks while the sun sits near the horizon).
    pub fn twilight_factor(&self) -> f32 {
        ((1.0 - self.day_factor()) * (1.0 - self.night_factor())).clamp(0.0, 1.0)
    }

    /// Strength of the active light for cloud lighting & ground shadows: sun by day, fainter moon at night.
    pub fn light_strength(&self) -> f32 {
        let s = self.sun_dir();
        let clear = if s.y > 0.0 {
            smoothstep_f(0.0, 0.18, s.y)
        } else {
            0.34 * smoothstep_f(0.0, 0.18, -s.y)
        };
        clear * self.weather_light.clamp(0.0, 1.0)
    }

    /// Disc visibility (fades as the body dips below the horizon).
    pub fn sun_visibility(&self) -> f32 {
        smoothstep_f(-0.02, 0.04, self.sun_dir().y)
    }

    pub fn moon_visibility(&self) -> f32 {
        smoothstep_f(-0.02, 0.04, self.moon_dir().y)
    }

    /// Format time-of-day as `HH:MM` for the HUD.
    pub fn clock_label(&self) -> String {
        let mins = ((self.time_of_day.rem_euclid(1.0) * 1440.0).round() as u32) % 1440;
        format!("{:02}:{:02}", mins / 60, mins % 60)
    }
}

fn smoothstep_f(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Uniforms shared between Rust and `sky_pass.wesl`.
#[derive(ShaderType, Clone, Copy, Debug)]
pub struct SkyPassUniforms {
    /// (cloud_time_secs, mode 0=sky 1=cloud-shadow, target_width, target_height)
    pub time_and_mode: Vec4,
    /// (sun_dir_x, sun_dir_y, sun_dir_z, sun_visibility)
    pub sun_dir: Vec4,
    /// (moon_dir_x, moon_dir_y, moon_dir_z, moon_visibility)
    pub moon_dir: Vec4,
    /// (light_dir_x, light_dir_y, light_dir_z, light_strength)
    pub light_dir: Vec4,
    /// (cloud_coverage, density_scale, wind_x, wind_z)
    pub cloud_params: Vec4,
    /// (day_factor, twilight_factor, night_factor, unused)
    pub mood: Vec4,
    /// (view_width, view_height, perspective_y_scale, unused)
    pub map_params: Vec4,
    /// World-plane origin (x, z) of the cloud-shadow map at `uv = 0.5`. The fixed scenes leave
    /// this at zero; the open-world terrain game passes its camera's ground position so live
    /// cloud shadows stay world-anchored while the camera scrolls.
    pub map_origin: Vec4,
}

impl Default for SkyPassUniforms {
    fn default() -> Self {
        Self {
            time_and_mode: Vec4::new(0.0, 0.0, SKY_TEX_WIDTH as f32, SKY_TEX_HEIGHT as f32),
            sun_dir: Vec4::new(0.0, 1.0, 0.0, 1.0),
            moon_dir: Vec4::new(0.0, -1.0, 0.0, 0.0),
            light_dir: Vec4::new(0.0, 1.0, 0.0, 1.0),
            cloud_params: Vec4::new(0.46, 1.0, 7.0, 2.5),
            mood: Vec4::new(1.0, 0.0, 0.0, 0.0),
            map_params: Vec4::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32, 0.64, 0.0),
            map_origin: Vec4::ZERO,
        }
    }
}

/// Procedural sky / cloud-shadow material (no textures — pure procedural shader).
#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct SkyPassMaterial {
    #[uniform(0)]
    pub uniforms: SkyPassUniforms,
    /// Legacy 6-cell pixel-cloud atlas binding (retained for compatibility; the live sky now
    /// renders procedural atmospheric cumulus in `sky_pass.wesl`).
    #[texture(1)]
    #[sampler(2)]
    pub cloud_tex: Handle<Image>,
}

impl Material2d for SkyPassMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("sky_pass.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Opaque
    }
}

/// Marker for the offscreen sky-pass quads (`0` = equirect sky, `1` = cloud-shadow map).
#[derive(Component)]
pub struct SkyPassQuad(pub u8);

/// Overlay that darkens the whole world at night (`SkyState::night_factor` driven), sitting
/// above every world sprite / overlay and below the HUD. Separate from the (off-by-default)
/// world-shader overlay so night darkness works while world shaders stay disabled.
#[derive(ShaderType, Clone, Copy, Debug)]
pub struct NightTintUniforms {
    /// (night_factor, twilight_factor, unused, unused)
    pub mood: Vec4,
}

impl Default for NightTintUniforms {
    fn default() -> Self {
        Self {
            mood: Vec4::new(0.0, 0.0, 0.0, 0.0),
        }
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct NightTintMaterial {
    #[uniform(0)]
    pub uniforms: NightTintUniforms,
}

impl Material2d for NightTintMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("night_tint.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Marker for the full-canvas night darkness overlay quad.
#[derive(Component)]
pub struct NightTintCanvas;

/// Night overlay z: above the world-FX overlay (50) and every sprite, below the HUD UI pass.
pub const NIGHT_TINT_Z: f32 = 60.0;

#[derive(Resource, Default)]
struct SkyEmbeddedRegistered;

/// Registers `sky_pass.wesl` and `night_tint.wesl` as embedded assets. Idempotent so the
/// smooth-terrain game can share the fixed scenes' sky/night materials without duplicating
/// the embedded asset.
pub fn register_embedded_sky_shaders(app: &mut App) {
    if app.world().contains_resource::<SkyEmbeddedRegistered>() {
        return;
    }
    embedded_asset!(app, "sky_pass.wesl");
    embedded_asset!(app, "night_tint.wesl");
    app.init_resource::<SkyEmbeddedRegistered>();
}

pub struct SkyPassPlugin;

impl Plugin for SkyPassPlugin {
    fn build(&self, app: &mut App) {
        register_embedded_sky_shaders(app);

        if !app.is_plugin_added::<Material2dPlugin<SkyPassMaterial>>() {
            app.add_plugins(Material2dPlugin::<SkyPassMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<NightTintMaterial>>() {
            app.add_plugins(Material2dPlugin::<NightTintMaterial>::default());
        }
        app
        .init_resource::<SkyState>()
        .add_systems(Update, advance_sky_state)
        .add_systems(
            PostUpdate,
            (
                spawn_sky_pass,
                spawn_night_tint,
                sync_sky_pass_uniforms,
                sync_night_tint,
            )
                .chain(),
        );
    }
}

fn advance_sky_state(time: Res<Time>, mut sky: ResMut<SkyState>) {
    sky.advance(time.delta_secs());
}

/// Spawns the two offscreen cameras + quads once the water textures exist.
fn spawn_sky_pass(
    mut commands: Commands,
    sim: Option<Res<WaterSim>>,
    existing: Query<(), With<SkyPassQuad>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SkyPassMaterial>>,
) {
    let Some(sim) = sim else { return };
    if !existing.is_empty() {
        return;
    }

    // Sky equirect pass (layer 1, renders before the main camera).
    let sky_mat = materials.add(SkyPassMaterial {
        uniforms: SkyPassUniforms {
            time_and_mode: Vec4::new(0.0, 0.0, SKY_TEX_WIDTH as f32, SKY_TEX_HEIGHT as f32),
            ..default()
        },
        cloud_tex: sim.cloud_tex.clone(),
    });
    let sky_mesh = meshes.add(Rectangle::new(SKY_TEX_WIDTH as f32, SKY_TEX_HEIGHT as f32));
    commands.spawn((
        SkyPassCamera,
        Camera2d,
        Camera {
            order: -20,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(sim.sky_tex.clone()),
        RenderLayers::layer(SKY_PASS_LAYER),
        Msaa::Off,
    ));
    commands.spawn((
        SkyPassQuad(0),
        Mesh2d(sky_mesh),
        MeshMaterial2d(sky_mat),
        Transform::default(),
        RenderLayers::layer(SKY_PASS_LAYER),
    ));

    // Cloud-shadow pass (layer 2, renders before the main camera).
    let shadow_mat = materials.add(SkyPassMaterial {
        uniforms: SkyPassUniforms {
            time_and_mode: Vec4::new(0.0, 1.0, VIEW_WIDTH as f32, VIEW_HEIGHT as f32),
            ..default()
        },
        cloud_tex: sim.cloud_tex.clone(),
    });
    let shadow_mesh = meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32));
    commands.spawn((
        SkyPassCamera,
        Camera2d,
        Camera {
            order: -10,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(sim.cloud_shadow_tex.clone()),
        RenderLayers::layer(CLOUD_SHADOW_LAYER),
        Msaa::Off,
    ));
    commands.spawn((
        SkyPassQuad(1),
        Mesh2d(shadow_mesh),
        MeshMaterial2d(shadow_mat),
        Transform::default(),
        RenderLayers::layer(CLOUD_SHADOW_LAYER),
    ));
}

/// Marker for the two offscreen sky-pass cameras.
#[derive(Component)]
pub struct SkyPassCamera;

fn sync_sky_pass_uniforms(
    cfg: Res<WaterConfig>,
    sky: Res<SkyState>,
    sim: Option<Res<WaterSim>>,
    quad_q: Query<(&MeshMaterial2d<SkyPassMaterial>, &SkyPassQuad)>,
    mut materials: ResMut<Assets<SkyPassMaterial>>,
) {
    // Cloud time comes from the simulation clock so the sky pass, water reflections (which
    // evaluate the same voxel sky per pixel) and cloud shadows stay perfectly in step.
    let cloud_t = sim.as_deref().map(|s| s.elapsed).unwrap_or(sky.cloud_time);
    let sun = sky.sun_dir();
    let moon = sky.moon_dir();
    let light = sky.light_dir();
    let y_scale = cfg.perspective_y_scale.clamp(0.35, 1.0);
    let mood = Vec4::new(
        sky.day_factor(),
        sky.twilight_factor(),
        sky.night_factor(),
        0.0,
    );

    for (mat_q, pass) in &quad_q {
        let Some(mut mat) = materials.get_mut(&mat_q.0) else { continue };
        let (mode, w, h) = if pass.0 == 0 {
            (0.0, SKY_TEX_WIDTH, SKY_TEX_HEIGHT)
        } else {
            (1.0, VIEW_WIDTH as u32, VIEW_HEIGHT as u32)
        };
        mat.uniforms.time_and_mode = Vec4::new(cloud_t, mode, w as f32, h as f32);
        mat.uniforms.sun_dir = Vec4::new(sun.x, sun.y, sun.z, sky.sun_visibility());
        mat.uniforms.moon_dir = Vec4::new(moon.x, moon.y, moon.z, sky.moon_visibility());
        mat.uniforms.light_dir = Vec4::new(light.x, light.y, light.z, sky.light_strength());
        mat.uniforms.cloud_params = Vec4::new(
            sky.cloud_coverage,
            1.0,
            sky.cloud_wind.x,
            sky.cloud_wind.y,
        );
        mat.uniforms.mood = mood;
        mat.uniforms.map_params = Vec4::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32, y_scale, 0.0);
    }
}

/// Spawns the night darkness overlay quad once the water canvas exists.
fn spawn_night_tint(
    mut commands: Commands,
    sim: Option<Res<WaterSim>>,
    existing: Query<(), With<NightTintCanvas>>,
    canvas_q: Query<&Transform, (With<WaterCanvasSprite>, Without<NightTintCanvas>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<NightTintMaterial>>,
) {
    let Some(_sim) = sim else { return };
    if !existing.is_empty() {
        return;
    }
    let Ok(canvas_tf) = canvas_q.single() else { return };
    let material = materials.add(NightTintMaterial {
        uniforms: NightTintUniforms::default(),
    });
    let mesh = meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32));
    commands.spawn((
        NightTintCanvas,
        Visibility::Inherited,
        Mesh2d(mesh),
        MeshMaterial2d(material),
        Transform::from_xyz(0.0, 0.0, NIGHT_TINT_Z).with_scale(canvas_tf.scale),
    ));
}

fn sync_night_tint(
    sky: Res<SkyState>,
    mut quad_q: Query<(&MeshMaterial2d<NightTintMaterial>, &mut Visibility), With<NightTintCanvas>>,
    mut materials: ResMut<Assets<NightTintMaterial>>,
) {
    let night = sky.night_factor();
    let tw = sky.twilight_factor();
    for (mat_q, mut visibility) in &mut quad_q {
        *visibility = if night > 0.01 || tw > 0.05 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(mut mat) = materials.get_mut(&mat_q.0) {
            mat.uniforms.mood = Vec4::new(night, tw, 0.0, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_arc_places_sun_and_moon_in_the_reflected_northern_sky() {
        let noon = SkyState {
            time_of_day: 0.5,
            ..Default::default()
        };
        let sun = noon.sun_dir();
        assert!((sun.length() - 1.0).abs() < 1e-5);
        assert!(sun.y > 0.7, "noon sun should be high, got {sun:?}");
        assert!(sun.z < -0.3, "noon sun should sit in the northern sky, got {sun:?}");
        assert!(noon.day_factor() > 0.99);
        assert!(noon.night_factor() < 0.01);
        assert!(noon.light_strength() > 0.99);
        assert_eq!(noon.light_dir(), sun);
        assert!(noon.moon_dir().y < 0.0, "moon is below the horizon at noon");

        let midnight = SkyState {
            time_of_day: 0.0,
            ..Default::default()
        };
        let moon = midnight.moon_dir();
        assert!(moon.y > 0.7 && moon.z < -0.3, "full moon at midnight should be high north: {moon:?}");
        assert!(midnight.night_factor() > 0.99);
        assert!(midnight.day_factor() < 0.01);
        assert!(midnight.light_strength() > 0.2 && midnight.light_strength() < 0.45);
        assert_eq!(midnight.light_dir(), moon);
        assert!(midnight.moon_visibility() > 0.99);
        assert!(midnight.sun_visibility() < 0.01);
    }

    #[test]
    fn sunrise_and_sunset_are_golden_hour_twilight() {
        for tod in [0.25, 0.75] {
            let sky = SkyState {
                time_of_day: tod,
                ..Default::default()
            };
            let tw = sky.twilight_factor();
            assert!(
                tw > 0.5,
                "expected strong twilight at tod={tod}, got day={} night={} tw={tw}",
                sky.day_factor(),
                sky.night_factor()
            );
            assert!((sky.sun_dir().y).abs() < 0.05, "sun should sit on the horizon at tod={tod}");
        }
    }

    #[test]
    fn advance_wraps_time_of_day_and_freezes_when_paused() {
        let mut sky = SkyState {
            time_of_day: 0.99,
            auto_cycle: true,
            day_length_secs: 100.0,
            cloud_time: 0.0,
            ..Default::default()
        };
        sky.advance(2.0);
        assert!((sky.time_of_day - 0.01).abs() < 1e-4, "expected wrap to 0.01, got {}", sky.time_of_day);
        assert!((sky.cloud_time - 2.0).abs() < 1e-5);

        sky.auto_cycle = false;
        let frozen = sky.time_of_day;
        sky.advance(5.0);
        assert_eq!(sky.time_of_day, frozen);
        assert!((sky.cloud_time - 7.0).abs() < 1e-5);
    }

    #[test]
    fn clock_label_formats_time_of_day() {
        let mut sky = SkyState::default();
        assert_eq!(sky.clock_label(), "12:00");
        sky.time_of_day = 0.0;
        assert_eq!(sky.clock_label(), "00:00");
        sky.time_of_day = 0.75;
        assert_eq!(sky.clock_label(), "18:00");
        sky.time_of_day = 0.25;
        assert_eq!(sky.clock_label(), "06:00");
    }
}
