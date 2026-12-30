//! Dynamic weather for the smooth-terrain RPG: Bevy adapter, procedural overlay passes,
//! sky/wind coupling and HUD summary.
//!
//! The deterministic simulation lives in [`crate::weather`] (biome-weighted weather cells,
//! semi-Markov persistence, daypart bias, temperature, wetness/snow and lightning). This
//! module turns that state into the live world:
//!
//! * **`WeatherSystem` resource** — one source of truth sampled at the explorer/camera
//!   position, smoothing toward the local target and writing the shared sky/wind fields
//!   (`SkyState::cloud_coverage`, `cloud_wind`, `weather_light`; `TerrainFxConfig::weather_wind`).
//! * **Ground pass** (`weather_ground.wesl`, z 0.08, below water at 0.15 and all sprites) —
//!   halftone wet darkening, puddles with sky glints and ripples, dust film, five-stage snow
//!   cover and world-anchored rain splash ticks.
//! * **Fog pass** (`weather_overlay.wesl` pass 0, z 4.9, below night tint) — Bayer-dithered
//!   world-anchored mist banks in a biome/mood-tinted palette.
//! * **Air pass** (`weather_overlay.wesl` pass 1, z 5.2, above night tint) — three-layer
//!   engraved rain, three-layer swaying snow, dust veil + sand dashes, wind-blown leaves/petals
//!   and the procedural lightning bolt.
//! * **Flash pass** (`weather_flash.wesl`, z 5.3, Multiply) — blue-biased exposure lift that
//!   preserves warm-umber ink; can be disabled with `WeatherConfig::reduce_flashes`.
//! * **Hotkeys** — `X` previews the next weather kind immediately (forced), `Shift+X` returns
//!   to the natural biome-driven weather smoothly.

use std::collections::HashMap;

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    mesh::MeshVertexBufferLayoutRef,
    prelude::*,
    render::render_resource::{
        AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState,
        RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
    sprite_render::{
        AlphaMode2d, Material2d, Material2dKey, Material2dPipeline, Material2dPlugin,
        MeshMaterial2d,
    },
    window::PrimaryWindow,
};
use terrain_smooth::Biome;

use super::runtime::{CameraRig, Explorer, SmoothCamera, SmoothSet, SmoothWorld};
use super::shader_fx::{FxQuadMesh, TerrainFxConfig, view_metrics};
use crate::sky_pass::SkyState;
use crate::weather::{
    Daypart, MAX_STEP_SECS, ResolvedTarget, WEATHER_CELL_PX, WeatherKind, WeatherState,
    classify_params, resolve_forced_target, resolve_natural_target, sample_cell_blend,
};

/// Ground weather pass: above painted terrain (0.0), below water (0.15), shadows and sprites.
pub const WEATHER_GROUND_Z: f32 = 0.08;
/// Fog/mist banks: below the night tint (5.0) so the blue hour and local lights treat it.
pub const WEATHER_FOG_Z: f32 = 4.9;
/// Rain/snow/dust/leaves/bolt: above night tint (5.0), below atmosphere shade/lights (5.5/6.0).
pub const WEATHER_AIR_Z: f32 = 5.2;
/// Multiply lightning exposure lift: above precipitation, below atmosphere passes.
pub const WEATHER_FLASH_Z: f32 = 5.3;

/// Prevailing wind azimuth shared with the foliage/shadow/reflection shaders (`(0.94, 0.34)`
/// in world Y-up). Weather changes the speed, not the direction, so every motion agrees.
pub const PREVAILING_WIND: Vec2 = Vec2::new(0.94, 0.34);

/// Accessibility / comfort switches for weather visuals. Gameplay gating, temperature and
/// HUD labels keep working even when visual effects are reduced.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct WeatherConfig {
    /// Screen flash off, local bolt still visible (photosensitivity-friendly).
    pub reduce_flashes: bool,
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            reduce_flashes: false,
        }
    }
}

/// Live weather state + derived wind/gust/rain-history read by every consumer.
#[derive(Resource)]
pub struct WeatherSystem {
    pub seed: u64,
    /// Smoothed simulation state (params, temperature, wetness, snow, lightning).
    pub state: WeatherState,
    /// Resolved target currently being eased toward (kind + params + temperature).
    pub target: ResolvedTarget,
    pub local_biome: Biome,
    /// `Some(kind)` while the `X` preview override is active.
    pub forced: Option<WeatherKind>,
    /// Whole days elapsed since the seed loaded (incremented on auto-cycle midnight wraps).
    pub day: u32,
    /// Unit prevailing wind (world x east, y south).
    pub wind_dir: Vec2,
    /// Smoothed wind speed in world px/s (`4 + 9 * wind`).
    pub wind_speed: f32,
    /// Current gust envelope 0..~1.2 for precipitation density and slant.
    pub gust: f32,
    /// Shared sky mood factors mirrored from the last update (day, twilight, night).
    pub mood_day: f32,
    pub mood_twilight: f32,
    pub mood_night: f32,
    /// Seconds since the last measurable rain/snow ended (for the frog chorus beat).
    pub rain_ended_ago: f32,
    /// Whether a rain/snow spell was recently active (so `rain_ended_ago` keeps counting).
    pub was_raining: bool,
    /// Weather field epoch currently sampled.
    target_epoch: u64,
    last_forced: Option<WeatherKind>,
    last_tod: f32,
    initialized: bool,
    ever_resolved: bool,
    cell_biomes: HashMap<(i32, i32), Biome>,
}

impl Default for WeatherSystem {
    fn default() -> Self {
        let env_forced = std::env::var("PROBE_WEATHER")
            .ok()
            .or_else(|| std::env::var("TERRAIN_SHOT_WEATHER").ok())
            .and_then(|s| WeatherKind::from_name(&s));
        Self {
            seed: u64::MAX,
            state: WeatherState::new(0),
            target: resolve_forced_target(WeatherKind::Fair, Biome::EmeraldMeadow, 0.5, 0.5),
            local_biome: Biome::EmeraldMeadow,
            forced: env_forced,
            day: 0,
            wind_dir: PREVAILING_WIND.normalize(),
            wind_speed: 6.5,
            gust: 0.6,
            mood_day: 1.0,
            mood_twilight: 0.0,
            mood_night: 0.0,
            rain_ended_ago: 999.0,
            was_raining: false,
            target_epoch: u64::MAX,
            last_forced: None,
            last_tod: 0.5,
            initialized: false,
            ever_resolved: false,
            cell_biomes: HashMap::new(),
        }
    }
}

impl WeatherSystem {
    /// Unit direction of the prevailing wind.
    #[inline]
    pub fn wind_vec(&self) -> Vec2 {
        self.wind_dir * self.wind_speed
    }

    /// Human label for the *current smoothed* weather (HUD-friendly names), so the label
    /// always agrees with the precip/wind numbers and the visible transition.
    pub fn label(&self) -> &'static str {
        match classify_params(&self.state.params) {
            WeatherKind::Mist => "Mist/Fog",
            WeatherKind::Blizzard => "Snow Squall",
            WeatherKind::Gale => "Windy",
            other => other.name(),
        }
    }

    /// Multiplier applied to the manual foliage wind master (`TerrainFxConfig`).
    #[inline]
    pub fn foliage_wind_multiplier(&self) -> f32 {
        (0.35 + 1.65 * self.state.params.wind.clamp(0.0, 1.0)).clamp(0.0, 2.0)
    }

    /// True while the frog chorus window is active (light rain ended recently, mild air).
    pub fn frog_chorus_active(&self) -> bool {
        !self.was_raining
            && self.rain_ended_ago < 25.0
            && self.state.temperature_c > 10.0
            && self.state.params.precip() < 0.08
    }

    /// Snow actually visible on the ground: the settled snow ledger faded out by warm air
    /// (the same value the ground shader and HUD use, so they never disagree).
    pub fn ground_snow_cover(&self) -> f32 {
        self.state.snow_cover.clamp(0.0, 1.0)
            * ((4.0 - self.state.temperature_c) / 4.0).clamp(0.0, 1.0)
    }

    /// Compact HUD line (weather, temperature, rain/wind, ground state, override marker).
    pub fn hud_text(&self) -> String {
        let p = &self.state.params;
        let forced = if self.forced.is_some() {
            " [forced]"
        } else {
            ""
        };
        format!(
            "Weather: {} {:.0}°C{} · precip {:.2} · wind {:.2} · wet {:.0}% · snow {:.0}% · X cycle weather · Shift+X natural",
            self.label(),
            self.state.temperature_c,
            forced,
            p.precip(),
            p.wind,
            self.state.wetness * 100.0,
            self.ground_snow_cover() * 100.0
        )
    }
}

/// Terrain-owned shader handles for the weather passes.
#[derive(Resource, Default)]
struct WeatherVisuals {
    initialized: bool,
    ground_mat: Option<Handle<WeatherGroundMaterial>>,
    fog_mat: Option<Handle<WeatherOverlayMaterial>>,
    air_mat: Option<Handle<WeatherOverlayMaterial>>,
    flash_mat: Option<Handle<WeatherFlashMaterial>>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum WeatherQuad {
    Ground,
    Fog,
    Air,
    Flash,
}

// ============================================================================
// Uniforms & materials
// ============================================================================

#[derive(ShaderType, Clone, Copy, Debug)]
pub struct WeatherOverlayUniforms {
    /// (elapsed_secs, view_w_world_px, view_h_world_px, zoom)
    pub time_view: Vec4,
    /// (rain, snow, storm, fog)
    pub precip: Vec4,
    /// (dust, leaves, wind_x_world_px_s, wind_y_world_px_s)
    pub air: Vec4,
    /// (gust, wetness, snow_cover, lightning_flash)
    pub surface: Vec4,
    /// (bolt_x 0..1, bolt_seed 0..1, bolt 0..1, unused)
    pub lightning: Vec4,
    /// (day_factor, twilight_factor, night_factor, pass_id 0 fog / 1 precipitation)
    pub mood_pass: Vec4,
    /// sRGB 0..255 fog colour + unused
    pub fog_tint: Vec4,
    /// sRGB 0..255 primary leaf/petal colour
    pub leaf_a: Vec4,
    /// sRGB 0..255 secondary leaf/petal colour
    pub leaf_b: Vec4,
}

impl Default for WeatherOverlayUniforms {
    fn default() -> Self {
        Self {
            time_view: Vec4::new(0.0, 480.0, 270.0, 1.0),
            precip: Vec4::ZERO,
            air: Vec4::new(0.0, 0.0, 7.0, 2.5),
            surface: Vec4::ZERO,
            lightning: Vec4::ZERO,
            mood_pass: Vec4::new(1.0, 0.0, 0.0, 1.0),
            fog_tint: Vec4::new(199.0, 213.0, 212.0, 0.0),
            leaf_a: Vec4::new(250.0, 246.0, 232.0, 0.0),
            leaf_b: Vec4::new(244.0, 196.0, 208.0, 0.0),
        }
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WeatherOverlayMaterial {
    #[uniform(0)]
    pub uniforms: WeatherOverlayUniforms,
}

impl Material2d for WeatherOverlayMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/weather_overlay.wesl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }

    fn specialize(
        _pipeline: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Premultiplied alpha: the shader returns (colour * alpha + additive bolt, alpha).
        if let Some(fragment) = &mut descriptor.fragment {
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::OneMinusSrcAlpha,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::OneMinusSrcAlpha,
                        operation: BlendOperation::Add,
                    },
                });
            }
        }
        Ok(())
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct WeatherGroundUniforms {
    /// (elapsed_secs, view_w_world_px, view_h_world_px, zoom)
    pub time_view: Vec4,
    /// (wetness, snow_cover, dust, rain)
    pub weather: Vec4,
    /// (day_factor, twilight_factor, night_factor, unused)
    pub mood: Vec4,
    /// (wind_x, wind_y, storm, unused)
    pub wind: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WeatherGroundMaterial {
    #[uniform(0)]
    pub uniforms: WeatherGroundUniforms,
}

impl Material2d for WeatherGroundMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/weather_ground.wesl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }

    fn specialize(
        _pipeline: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(fragment) = &mut descriptor.fragment {
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::OneMinusSrcAlpha,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::OneMinusSrcAlpha,
                        operation: BlendOperation::Add,
                    },
                });
            }
        }
        Ok(())
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct WeatherFlashUniforms {
    /// (flash envelope 0..LIGHTNING_FLASH_MAX, unused, unused, unused)
    pub flash: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WeatherFlashMaterial {
    #[uniform(0)]
    pub uniforms: WeatherFlashUniforms,
}

impl Material2d for WeatherFlashMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/weather_flash.wesl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }

    fn specialize(
        _pipeline: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Multiply factor above 1 => blue-biased exposure lift. Dark ink scales proportionally.
        if let Some(fragment) = &mut descriptor.fragment {
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::Dst,
                        dst_factor: BlendFactor::Zero,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                });
            }
        }
        Ok(())
    }
}

// ============================================================================
// Plugin
// ============================================================================

/// Adds the dynamic weather simulation adapter and its render passes.
pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/weather_overlay.wesl");
        embedded_asset!(app, "shaders/weather_ground.wesl");
        embedded_asset!(app, "shaders/weather_flash.wesl");
        if !app.is_plugin_added::<Material2dPlugin<WeatherOverlayMaterial>>() {
            app.add_plugins(Material2dPlugin::<WeatherOverlayMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<WeatherGroundMaterial>>() {
            app.add_plugins(Material2dPlugin::<WeatherGroundMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<WeatherFlashMaterial>>() {
            app.add_plugins(Material2dPlugin::<WeatherFlashMaterial>::default());
        }
        app.init_resource::<WeatherSystem>()
            .init_resource::<WeatherConfig>()
            .init_resource::<WeatherVisuals>()
            .add_systems(Update, weather_hotkeys.in_set(SmoothSet::Input))
            .add_systems(
                Update,
                update_weather
                    .after(SmoothSet::Input)
                    .before(SmoothSet::Move),
            )
            .add_systems(
                Update,
                (ensure_weather_scene, sync_weather_fx)
                    .chain()
                    .after(SmoothSet::Sync),
            );
    }
}

// ============================================================================
// Systems
// ============================================================================

fn weather_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut sys: ResMut<WeatherSystem>,
    mut wcfg: ResMut<WeatherConfig>,
    prompt: Option<Res<super::runtime::SeedPrompt>>,
) {
    if prompt.as_deref().is_some_and(|p| p.open) {
        return;
    }
    if keys.just_pressed(KeyCode::KeyX) {
        if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
            sys.forced = None;
        } else {
            let cur = sys.forced.unwrap_or(sys.target.kind);
            sys.forced = Some(cur.next());
        }
    }
    if keys.just_pressed(KeyCode::F2) {
        wcfg.reduce_flashes = !wcfg.reduce_flashes;
    }
}

/// Reads the shared world/sky, resolves the local biome weather target, steps the pure
/// simulation and writes the sky/fx wind fields every frame (before movement/streaming/sync).
fn update_weather(
    time: Res<Time>,
    world: Res<SmoothWorld>,
    explorer: Res<Explorer>,
    mut sky: ResMut<SkyState>,
    mut sys: ResMut<WeatherSystem>,
    mut fx_cfg: ResMut<TerrainFxConfig>,
) {
    let dt = time.delta_secs();
    let mut force_snap = false;

    if !sys.initialized || sys.seed != world.seed {
        sys.seed = world.seed;
        sys.cell_biomes.clear();
        sys.state.reset_for_seed(world.seed);
        sys.target_epoch = u64::MAX;
        sys.day = 0;
        sys.was_raining = false;
        sys.rain_ended_ago = 999.0;
        sys.last_tod = sky.time_of_day;
        sys.last_forced = sys.forced;
        sys.initialized = true;
        sys.ever_resolved = false;
        force_snap = true;
        // Dev capture hooks: prefill ground state so a still can show soaked/snowed ground.
        if let Some(v) = env_f32("TERRAIN_SHOT_WETNESS") {
            sys.state.wetness = v.clamp(0.0, 1.0);
        }
        if let Some(v) = env_f32("TERRAIN_SHOT_SNOW") {
            sys.state.snow_cover = v.clamp(0.0, 1.0);
        }
        // Pin the weather clock so separate captures see the same front/epoch.
        if let Some(v) = env_f32("TERRAIN_SHOT_WEATHER_TIME") {
            sys.state.clock = v.max(0.0);
        }
    }

    // Count whole days from auto-cycle midnight wraps (time scrub/pause do not count).
    if sys.ever_resolved
        && sky.auto_cycle
        && sys.last_tod > 0.80
        && sky.time_of_day < 0.20
        && sky.time_of_day < sys.last_tod
    {
        sys.day = sys.day.wrapping_add(1);
    }
    sys.last_tod = sky.time_of_day;

    // Epoch rollover: capture the daypart bias once per weather epoch.
    let epoch = WeatherState::epoch_at(sys.state.clock);
    if epoch != sys.target_epoch {
        sys.target_epoch = epoch;
        sys.state.epoch = epoch;
        sys.state.epoch_daypart = Daypart::from_time_of_day(sky.time_of_day);
    }

    let ex = explorer.pos.x;
    let ey = explorer.pos.y;
    let local_biome = world.terrain.biome_at(ex, ey);
    let temp_field = world.terrain.climate_point(ex, ey).0;
    sys.local_biome = local_biome;

    let target = if let Some(kind) = sys.forced {
        resolve_forced_target(kind, local_biome, temp_field, sky.time_of_day)
    } else {
        let seed = world.seed;
        let target_epoch = sys.target_epoch;
        let daypart = sys.state.epoch_daypart;
        let terrain = &world.terrain;
        let cache = &mut sys.cell_biomes;
        let blend = sample_cell_blend(seed, ex, ey, target_epoch, daypart, |bx, by| {
            let key = (
                (bx / WEATHER_CELL_PX).floor() as i32,
                (by / WEATHER_CELL_PX).floor() as i32,
            );
            *cache.entry(key).or_insert_with(|| terrain.biome_at(bx, by))
        });
        resolve_natural_target(&blend, local_biome, temp_field, sky.time_of_day)
    };
    sys.target = target;

    // Snap at boot/seed change and when an override is entered or switched; returning to
    // natural weather (Shift+X) eases smoothly instead.
    let forced_changed = sys.forced != sys.last_forced;
    if forced_changed {
        sys.last_forced = sys.forced;
        if sys.forced.is_some() {
            force_snap = true;
        }
    }
    if force_snap || !sys.ever_resolved {
        sys.state.snap_to_target(&target);
        sys.ever_resolved = true;
    }

    // Step the weather in <= MAX_STEP_SECS chunks so a long frame does not silently drop
    // weather time relative to the shared day/night clock.
    let daypart_now = Daypart::from_time_of_day(sky.time_of_day);
    let mut remaining = if dt.is_finite() {
        dt.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if remaining <= 0.0 {
        sys.state.step_with_daypart(0.0, &target, daypart_now);
    }
    while remaining > 0.0 {
        let chunk = remaining.min(MAX_STEP_SECS);
        sys.state.step_with_daypart(chunk, &target, daypart_now);
        remaining -= chunk;
    }

    // Track rain/snow spells for the post-rain frog chorus window.
    if sys.state.params.precip() > 0.22 {
        sys.was_raining = true;
        sys.rain_ended_ago = 0.0;
    } else if sys.was_raining {
        sys.rain_ended_ago += dt;
        if sys.rain_ended_ago > 25.0 {
            sys.was_raining = false;
        }
    }

    // Derived wind: one direction and one speed for clouds, fronts, foliage, rain and water.
    let wind = sys.state.params.wind.clamp(0.0, 1.0);
    sys.wind_dir = PREVAILING_WIND.normalize();
    sys.wind_speed = 4.0 + 9.0 * wind;
    let t = time.elapsed_secs();
    let gust_raw = 0.55 + 0.30 * (t * 0.45).sin() + 0.15 * (t * 1.7 + 1.3).sin();
    sys.gust = (gust_raw * (0.55 + 0.70 * sys.state.params.gusts + 0.30 * wind)).clamp(0.0, 1.2);
    sys.mood_day = sky.day_factor();
    sys.mood_twilight = sky.twilight_factor();
    sys.mood_night = sky.night_factor();

    // Write the shared sky/wind/light fields read by the sky pass, shadows, relief,
    // atmosphere, foliage, reflections and water.
    let p = sys.state.params;
    sky.cloud_coverage = (p.cloud * 0.92 + 0.02).clamp(0.05, 0.98);
    sky.cloud_wind = sys.wind_vec();
    sky.weather_light = if fx_cfg.all_fx {
        ((1.0 - 0.48 * p.cloud) * (1.0 - 0.35 * p.precip()) * (1.0 - 0.55 * p.dust))
            .clamp(0.12, 1.0)
    } else {
        1.0
    };
    fx_cfg.weather_wind = sys.foliage_wind_multiplier();
}

fn env_f32(name: &str) -> Option<f32> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

/// Lazily spawns the four camera-sized weather quads once the game camera exists.
#[allow(clippy::too_many_arguments)]
fn ensure_weather_scene(
    mut commands: Commands,
    mut visuals: ResMut<WeatherVisuals>,
    quad: Res<FxQuadMesh>,
    cam_q: Query<(), With<SmoothCamera>>,
    mut overlay_mats: ResMut<Assets<WeatherOverlayMaterial>>,
    mut ground_mats: ResMut<Assets<WeatherGroundMaterial>>,
    mut flash_mats: ResMut<Assets<WeatherFlashMaterial>>,
) {
    if visuals.initialized || cam_q.is_empty() {
        return;
    }
    let ground_mat = ground_mats.add(WeatherGroundMaterial {
        uniforms: WeatherGroundUniforms::default(),
    });
    let mut fog_uniforms = WeatherOverlayUniforms::default();
    fog_uniforms.mood_pass.w = 0.0;
    let fog_mat = overlay_mats.add(WeatherOverlayMaterial {
        uniforms: fog_uniforms,
    });
    let mut air_uniforms = WeatherOverlayUniforms::default();
    air_uniforms.mood_pass.w = 1.0;
    let air_mat = overlay_mats.add(WeatherOverlayMaterial {
        uniforms: air_uniforms,
    });
    let flash_mat = flash_mats.add(WeatherFlashMaterial {
        uniforms: WeatherFlashUniforms::default(),
    });

    let mesh = quad.0.clone();
    commands.spawn((
        WeatherQuad::Ground,
        Mesh2d(mesh.clone()),
        MeshMaterial2d(ground_mat.clone()),
        Transform::from_xyz(0.0, 0.0, WEATHER_GROUND_Z),
        Visibility::Hidden,
    ));
    commands.spawn((
        WeatherQuad::Fog,
        Mesh2d(mesh.clone()),
        MeshMaterial2d(fog_mat.clone()),
        Transform::from_xyz(0.0, 0.0, WEATHER_FOG_Z),
        Visibility::Hidden,
    ));
    commands.spawn((
        WeatherQuad::Air,
        Mesh2d(mesh.clone()),
        MeshMaterial2d(air_mat.clone()),
        Transform::from_xyz(0.0, 0.0, WEATHER_AIR_Z),
        Visibility::Hidden,
    ));
    commands.spawn((
        WeatherQuad::Flash,
        Mesh2d(mesh),
        MeshMaterial2d(flash_mat.clone()),
        Transform::from_xyz(0.0, 0.0, WEATHER_FLASH_Z),
        Visibility::Hidden,
    ));

    visuals.ground_mat = Some(ground_mat);
    visuals.fog_mat = Some(fog_mat);
    visuals.air_mat = Some(air_mat);
    visuals.flash_mat = Some(flash_mat);
    visuals.initialized = true;
}

/// sRGB (0..255) fog colours for the day and dusk sides of each biome, plus the leaf/petal
/// pair and its relative abundance. Colours come from the art-direction research palette
/// (marsh green-grey, alpine cool, desert warm ochre) and the vetted FX biome chips.
fn biome_fog_srgb(biome: Biome) -> ([f32; 3], [f32; 3]) {
    match biome {
        Biome::EmeraldMeadow => ([199.0, 213.0, 212.0], [182.0, 166.0, 190.0]),
        Biome::AutumnWoodland => ([207.0, 200.0, 190.0], [190.0, 168.0, 180.0]),
        Biome::BorealTaiga => ([201.0, 210.0, 210.0], [178.0, 172.0, 196.0]),
        Biome::SnowyAlpine => ([201.0, 216.0, 228.0], [176.0, 178.0, 204.0]),
        Biome::GloamfenMarsh => ([174.0, 196.0, 176.0], [164.0, 166.0, 186.0]),
        Biome::SunlitSavanna => ([217.0, 203.0, 176.0], [198.0, 172.0, 170.0]),
        Biome::SunbakedDesert => ([226.0, 199.0, 160.0], [200.0, 160.0, 142.0]),
        Biome::Rainforest => ([191.0, 211.0, 196.0], [176.0, 170.0, 186.0]),
        Biome::HighlandRock => ([201.0, 204.0, 204.0], [178.0, 170.0, 192.0]),
    }
}

fn biome_leaves_srgb(biome: Biome) -> ([f32; 3], [f32; 3], f32) {
    match biome {
        Biome::EmeraldMeadow => ([250.0, 246.0, 232.0], [244.0, 196.0, 208.0], 0.85),
        Biome::AutumnWoodland => ([244.0, 150.0, 62.0], [214.0, 86.0, 56.0], 1.00),
        Biome::BorealTaiga => ([146.0, 196.0, 132.0], [222.0, 232.0, 214.0], 0.45),
        Biome::SnowyAlpine => ([255.0, 255.0, 255.0], [216.0, 236.0, 252.0], 0.10),
        Biome::GloamfenMarsh => ([206.0, 242.0, 120.0], [150.0, 174.0, 122.0], 0.35),
        Biome::SunlitSavanna => ([255.0, 226.0, 124.0], [190.0, 140.0, 70.0], 0.55),
        Biome::SunbakedDesert => ([250.0, 226.0, 170.0], [217.0, 179.0, 124.0], 0.15),
        Biome::Rainforest => ([170.0, 232.0, 110.0], [104.0, 168.0, 88.0], 0.45),
        Biome::HighlandRock => ([196.0, 202.0, 210.0], [226.0, 224.0, 214.0], 0.20),
    }
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[allow(clippy::too_many_arguments)]
fn sync_weather_fx(
    time: Res<Time>,
    sys: Res<WeatherSystem>,
    fx_cfg: Res<TerrainFxConfig>,
    wcfg: Res<WeatherConfig>,
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    main_cam_q: Query<&Transform, (With<SmoothCamera>, Without<WeatherQuad>)>,
    visuals: Res<WeatherVisuals>,
    mut overlay_mats: ResMut<Assets<WeatherOverlayMaterial>>,
    mut ground_mats: ResMut<Assets<WeatherGroundMaterial>>,
    mut flash_mats: ResMut<Assets<WeatherFlashMaterial>>,
    mut quad_q: Query<(&WeatherQuad, &mut Transform, &mut Visibility)>,
) {
    if !visuals.initialized {
        return;
    }
    let Ok(cam_tf) = main_cam_q.single() else {
        return;
    };
    let m = view_metrics(&window_q, &rig);
    let vis_w = m.vis_w.max(1.0);
    let vis_h = m.vis_h.max(1.0);
    let zoom = rig
        .smoothed_zoom
        .clamp(super::runtime::ZOOM_MIN, super::runtime::ZOOM_MAX);
    let t = time.elapsed_secs();
    let day_f = sys.mood_day;
    let tw_f = sys.mood_twilight;
    let night_f = sys.mood_night;

    let p = &sys.state.params;
    let storm = p.storm.clamp(0.0, 1.0);
    let wind = sys.wind_vec();
    let fx_on = fx_cfg.all_fx;
    // Snow lying on the ground fades out once the local air is warm (it melts in the sim too).
    let snow_visual = sys.ground_snow_cover();

    // Fog colour: biome day/dusk pair mixed by twilight, pushed cool at deep night (the night
    // tint above this pass still applies the final blue hour wash).
    let (fog_day, fog_dusk) = biome_fog_srgb(sys.local_biome);
    let mut fog_rgb = mix3(fog_day, fog_dusk, tw_f);
    fog_rgb = mix3(fog_rgb, [168.0, 182.0, 210.0], night_f * 0.55);

    let (leaf_a, leaf_b, leaf_abundance) = biome_leaves_srgb(sys.local_biome);
    let leaves_vis = (p.leaves * leaf_abundance).clamp(0.0, 1.2);

    let bolt_visible = sys.state.lightning.bolt.clamp(0.0, 1.0);
    let flash_value = if wcfg.reduce_flashes {
        0.0
    } else {
        sys.state.lightning.flash.clamp(0.0, 0.34)
    };
    let bolt_seed_norm = (sys.state.lightning.bolt_seed as f64 / 4_294_967_295.0) as f32;

    let ground_visible =
        fx_on && (sys.state.wetness > 0.01 || snow_visual > 0.01 || p.dust > 0.02 || p.rain > 0.12);
    let fog_visible = fx_on && p.fog > 0.015;
    let air_visible = fx_on
        && (p.rain > 0.015
            || p.snow > 0.015
            || p.dust > 0.015
            || leaves_vis > 0.04
            || bolt_visible > 0.002);
    let show_flash = fx_on && flash_value > 0.002;

    // ---- Shared overlay uniform values ----
    let overlay_uniforms = |pass_id: f32| WeatherOverlayUniforms {
        time_view: Vec4::new(t, vis_w, vis_h, zoom),
        precip: Vec4::new(p.rain, p.snow, storm, p.fog),
        air: Vec4::new(p.dust, leaves_vis, wind.x, wind.y),
        surface: Vec4::new(sys.gust, sys.state.wetness, snow_visual, 0.0),
        lightning: Vec4::new(
            sys.state.lightning.bolt_x,
            bolt_seed_norm,
            bolt_visible,
            0.0,
        ),
        mood_pass: Vec4::new(day_f, tw_f, night_f, pass_id),
        fog_tint: Vec4::new(fog_rgb[0], fog_rgb[1], fog_rgb[2], 0.0),
        leaf_a: Vec4::new(leaf_a[0], leaf_a[1], leaf_a[2], 0.0),
        leaf_b: Vec4::new(leaf_b[0], leaf_b[1], leaf_b[2], 0.0),
    };

    if let Some(mat_h) = &visuals.fog_mat
        && let Some(mut mat) = overlay_mats.get_mut(mat_h)
    {
        mat.uniforms = overlay_uniforms(0.0);
    }
    if let Some(mat_h) = &visuals.air_mat
        && let Some(mut mat) = overlay_mats.get_mut(mat_h)
    {
        mat.uniforms = overlay_uniforms(1.0);
    }
    if let Some(mat_h) = &visuals.ground_mat
        && let Some(mut mat) = ground_mats.get_mut(mat_h)
    {
        mat.uniforms = WeatherGroundUniforms {
            time_view: Vec4::new(t, vis_w, vis_h, zoom),
            weather: Vec4::new(sys.state.wetness, snow_visual, p.dust, p.rain),
            mood: Vec4::new(day_f, tw_f, night_f, 0.0),
            wind: Vec4::new(wind.x, wind.y, storm, 0.0),
        };
    }
    if let Some(mat_h) = &visuals.flash_mat
        && let Some(mut mat) = flash_mats.get_mut(mat_h)
    {
        mat.uniforms = WeatherFlashUniforms {
            flash: Vec4::new(flash_value, 0.0, 0.0, 0.0),
        };
    }
    // ---- Move/scale/hide the four camera-covering quads ----
    for (kind, mut tf, mut vis) in &mut quad_q {
        let (z, show) = match kind {
            WeatherQuad::Ground => (WEATHER_GROUND_Z, ground_visible),
            WeatherQuad::Fog => (WEATHER_FOG_Z, fog_visible),
            WeatherQuad::Air => (WEATHER_AIR_Z, air_visible),
            WeatherQuad::Flash => (WEATHER_FLASH_Z, show_flash),
        };
        tf.translation = Vec3::new(cam_tf.translation.x, cam_tf.translation.y, z);
        tf.scale = Vec3::new(vis_w, vis_h, 1.0);
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::{AssetApp, AssetPlugin};
    use bevy::input::ButtonState;
    use bevy::input::InputPlugin;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn send_key(app: &mut App, code: KeyCode, state: ButtonState) {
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
        send_key(app, code, ButtonState::Pressed);
        send_key(app, code, ButtonState::Released);
        app.update();
    }

    fn boot_headless() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        // 100 ms manual steps let the throttled HUD refresh inside the short boot loop.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(crate::smooth_terrain::runtime::SmoothTerrainPlugin);
        app.update();
        app.update();
        app.update();
        app
    }

    #[test]
    fn weather_scene_and_shared_fields_are_wired_headless() {
        let mut app = boot_headless();
        {
            let world = app.world_mut();
            let count = world.query::<&WeatherQuad>().iter(world).count();
            assert_eq!(count, 4, "ground, fog, air and flash quads should spawn");
            let text = world
                .query::<&Text>()
                .iter(world)
                .any(|t| t.contains("Weather:") && t.contains("X cycle weather"));
            assert!(text, "HUD should show the live weather line and controls");
        }
        {
            let world = app.world();
            let sys = world.resource::<WeatherSystem>();
            let sky = world.resource::<SkyState>();
            let fx = world.resource::<TerrainFxConfig>();
            let expected_cloud = (sys.state.params.cloud * 0.92 + 0.02).clamp(0.05, 0.98);
            assert!((sky.cloud_coverage - expected_cloud).abs() < 1e-3);
            assert!((sky.cloud_wind - sys.wind_vec()).length() < 1e-4);
            assert!(sky.weather_light > 0.1 && sky.weather_light <= 1.0);
            assert!(
                (fx.weather_wind - (0.35 + 1.65 * sys.state.params.wind.clamp(0.0, 1.0))).abs()
                    < 1e-4
            );
            assert!(Biome::ALL.contains(&sys.local_biome), "biome resolved");
        }

        // X previews the next kind immediately and snaps the target.
        let before = app.world().resource::<WeatherSystem>().target.kind;
        tap(&mut app, KeyCode::KeyX);
        let sys = app.world().resource::<WeatherSystem>();
        assert_eq!(sys.forced, Some(before.next()));
        assert_eq!(sys.target.kind, before.next());

        // Forcing a thunderstorm lights up the air/fog/ground passes and, once the storm
        // scheduler strikes, the multiply flash pass.
        {
            let mut sys = app.world_mut().resource_mut::<WeatherSystem>();
            sys.forced = Some(WeatherKind::Thunderstorm);
        }
        app.update();
        assert_eq!(
            app.world().resource::<WeatherSystem>().label(),
            "Thunderstorm",
            "HUD label classifies the current (snapped) params"
        );
        {
            let world = app.world_mut();
            let mut air = Visibility::Hidden;
            let mut fog = Visibility::Hidden;
            let mut ground = Visibility::Hidden;
            let mut q = world.query::<(&WeatherQuad, &Visibility)>();
            for (kind, vis) in q.iter(world) {
                match kind {
                    WeatherQuad::Air => air = *vis,
                    WeatherQuad::Fog => fog = *vis,
                    WeatherQuad::Ground => ground = *vis,
                    WeatherQuad::Flash => {}
                }
            }
            assert_eq!(air, Visibility::Inherited, "rain pass visible");
            assert_eq!(fog, Visibility::Inherited, "fog pass visible");
            assert_eq!(ground, Visibility::Inherited, "splash ground pass visible");
        }
        app.world_mut()
            .resource_mut::<WeatherSystem>()
            .state
            .lightning
            .next_in = 0.0;
        app.update();
        app.update();
        let flash_active = {
            let world = app.world();
            let sys = world.resource::<WeatherSystem>();
            let visuals = world.resource::<WeatherVisuals>();
            let mats = world.resource::<Assets<WeatherFlashMaterial>>();
            sys.state.lightning.flash > 0.002
                && visuals
                    .flash_mat
                    .as_ref()
                    .and_then(|h| mats.get(h))
                    .is_some_and(|m| m.uniforms.flash.x > 0.002)
        };
        assert!(
            flash_active,
            "storm strike should drive the multiply flash uniform"
        );
        // F2 (reduce-flashes) hides the full-screen exposure lift while keeping the bolt.
        tap(&mut app, KeyCode::F2);
        assert!(app.world().resource::<WeatherConfig>().reduce_flashes);
        let flash_zero = {
            let world = app.world();
            let visuals = world.resource::<WeatherVisuals>();
            let mats = world.resource::<Assets<WeatherFlashMaterial>>();
            visuals
                .flash_mat
                .as_ref()
                .and_then(|h| mats.get(h))
                .is_none_or(|m| m.uniforms.flash.x == 0.0)
        };
        assert!(flash_zero, "reduce_flashes should zero the exposure lift");

        // Shift+X releases the override back to natural weather (smoothly, no snap).
        send_key(&mut app, KeyCode::ShiftLeft, ButtonState::Pressed);
        tap(&mut app, KeyCode::KeyX);
        send_key(&mut app, KeyCode::ShiftLeft, ButtonState::Released);
        app.update();
        assert!(app.world().resource::<WeatherSystem>().forced.is_none());
        assert!(
            app.world()
                .resource::<WeatherSystem>()
                .hud_text()
                .contains("Weather:")
        );

        // `Z` (all FX off) hides every weather quad; simulation/HUD keep running.
        app.world_mut().resource_mut::<TerrainFxConfig>().all_fx = false;
        app.update();
        {
            let world = app.world_mut();
            let mut q = world.query::<(&WeatherQuad, &Visibility)>();
            assert!(
                q.iter(world).all(|(_, vis)| *vis == Visibility::Hidden),
                "all_fx off should hide ground/fog/air/flash quads"
            );
        }
        assert!(
            (app.world().resource::<SkyState>().weather_light - 1.0).abs() < 1e-6,
            "all_fx off reverts weather light dimming"
        );
    }

    #[test]
    fn biome_palette_helpers_cover_every_biome() {
        for biome in Biome::ALL {
            let (day, dusk) = biome_fog_srgb(biome);
            assert!(
                day.iter()
                    .chain(dusk.iter())
                    .all(|v| (0.0..=255.0).contains(v))
            );
            let (a, b, abundance) = biome_leaves_srgb(biome);
            assert!(a.iter().chain(b.iter()).all(|v| (0.0..=255.0).contains(v)));
            assert!((0.0..=1.0).contains(&abundance));
        }
        let m = mix3([0.0, 10.0, 20.0], [100.0, 110.0, 120.0], 0.25);
        assert!((m[0] - 25.0).abs() < 1e-5 && (m[1] - 35.0).abs() < 1e-5);
    }
}
