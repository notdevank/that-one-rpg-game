//! Shader Lab experiment plugin built directly on the game's OWN assets and water pipeline:
//! - Real `WaterPlugin` (`WaterSceneKind::Pond` by default, switchable with `1-6` / `Tab`)
//! - Real `SkyPassPlugin` (equirect sky, sun/moon arc, drifting pixel clouds & cloud reflections)
//! - Real `WorldFxPlugin` (`world_shader.wesl` surface AO, wet/puddle sky reflections & shadows)
//! - Real `PlayerPlugin` (`player_art.rs` explorer with wading, wakes, hops & dynamic shadow)
//! - Real `FishPlugin`, `CrittersPlugin`, `WaterParticlesPlugin`
//! - Real `crate::terrain::art::prop_sprite` trees, bushes, reeds, grass, flowers & `Glowcap`s
//!
//! Layered Shader Lab WESL effects:
//! - `foliage_sway.wesl`: anchored tree/bush/reed/grass sway, player parting, rim light & HDR glow
//! - `sprite_shadow.wesl`: 16-tap IGN-rotated Vogel disk contact-hardening soft shadows (incl. player!)
//! - `atmosphere.wesl`: subtle twilight grade/vignette + cloud-occluded god rays & HDR glow pools
//! - Real Bevy 0.20 HDR `Bloom` + `Tonemapping::KhronosPbrNeutral` + `DebandDither::Enabled`.

pub mod lab_sprites;
pub mod ui;

use bevy::{
    camera::{Hdr, RenderTarget, visibility::RenderLayers},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    diagnostic::FrameTimeDiagnosticsPlugin,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
    render::render_resource::TextureFormat,
    sprite_render::{Material2dPlugin, MeshMaterial2d},
};

// The WESL shaders and their material types now live with the game in
// `crate::smooth_terrain::shader_fx`; the lab binary shares the exact same sources.
use crate::smooth_terrain::shader_fx::{
    AtmosphereAddMaterial, AtmosphereShadeMaterial, AtmosphereUniforms, FoliageMaterial,
    FoliageUniforms, ShadowCompositeMaterial, ShadowCompositeUniforms, SpriteShadowMaterial,
    SpriteShadowUniforms, register_embedded_shaders,
};

/// Dedicated render layer for the unified 480x270 shadow mask buffer (`BlendOperation::Max`).
const LAB_SHADOW_LAYER: usize = 5;

use crate::player::{PlayerSprite, PlayerState};
use crate::sky_pass::{SkyPassCamera, SkyState};
use crate::water::{TileKind, VIEW_HEIGHT, VIEW_WIDTH, WaterCanvasSprite, WaterSceneKind, WaterSim};
use crate::world_fx::WorldFxConfig;

use lab_sprites::{LabSprites, SlicedSprite, load_lab_sprites};
use ui::{spawn_lab_hud, update_lab_hud};

const GLOWCAP_A: Vec2 = Vec2::new(122.0, 148.0);
const GLOWCAP_B: Vec2 = Vec2::new(354.0, 134.0);
const GLOWCAP_C: Vec2 = Vec2::new(316.0, 206.0);
const CAMP_LANTERN_A: Vec2 = Vec2::new(172.0, 224.0);
const CAMP_LANTERN_B: Vec2 = Vec2::new(308.0, 222.0);

// Exact Pond tree anchor positions matching `build_pond_scene` in `src/water.rs`.
const POND_TREE_ANCHORS: [(f32, f32); 10] = [
    (72.0, 64.0),
    (146.0, 34.0),
    (236.0, 20.0),
    (320.0, 30.0),
    (404.0, 62.0),
    (440.0, 136.0),
    (426.0, 212.0),
    (356.0, 244.0),
    (56.0, 150.0),
    (62.0, 232.0),
];

/// Local coordinates inside `WaterCanvasSprite` (480x270 centered, +y up).
#[inline]
fn view_to_local(vx: f32, vy: f32) -> Vec2 {
    Vec2::new(vx - VIEW_WIDTH as f32 * 0.5, VIEW_HEIGHT as f32 * 0.5 - vy)
}

// ============================================================================
// Configuration & Mood Presets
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
}

#[derive(Resource, Clone, Debug)]
pub struct LabConfig {
    /// 0 = off, 1 = crisp pixel sway, 2 = smooth silky sway
    pub sway_mode: u8,
    /// 0 = off, 1 = hard silhouette shadow, 2 = contact-hardening soft PCF
    pub shadow_mode: u8,
    /// 0 = off, 1 = cozy subtle bloom, 2 = lush fantasy bloom
    pub bloom_mode: u8,
    /// 0 = off, 1 = crisp pixel cloud shadows, 2 = soft PCF cloud shadows
    pub cloud_mode: u8,
    pub god_rays: bool,
    pub point_lights: bool,
    pub rim_light: bool,
    pub grade: bool,
    pub fireflies: bool,
    pub all_fx: bool,
    pub show_hud: bool,
    pub wind_strength: f32,
    pub shadow_softness: f32,
    pub mood: MoodPreset,
}

impl Default for LabConfig {
    fn default() -> Self {
        Self {
            sway_mode: 1,
            shadow_mode: 2,
            bloom_mode: 1,
            cloud_mode: 2,
            god_rays: true,
            point_lights: true,
            rim_light: true,
            grade: true,
            fireflies: true,
            all_fx: true,
            show_hud: true,
            wind_strength: 1.0,
            shadow_softness: 1.5,
            mood: MoodPreset::Morning,
        }
    }
}

#[derive(Resource, Default)]
struct LabAttachState {
    attached_canvas: Option<Entity>,
    cleared_revision: Option<u64>,
    elapsed: f32,
    camera_configured: bool,
}

// ============================================================================
// Scene Components
// ============================================================================

#[derive(Component)]
struct LabPondOnly;

#[derive(Component)]
struct LabShadowCamera;

#[derive(Component)]
struct LabShadowComposite(Handle<ShadowCompositeMaterial>);

#[derive(Resource, Default)]
struct LabShadowState {
    mask_tex: Option<Handle<Image>>,
}

#[derive(Component)]
struct LabProp {
    foot_px: Vec2,
    sway_kind: f32,
    sway_amp: f32,
    sway_freq: f32,
    phase: f32,
    sprite_w: f32,
    sprite_h: f32,
    quad_w: f32,
    quad_h: f32,
    base_offset_y: f32,
    tint: Vec4,
    is_emissive: bool,
    shadow_mat: Option<Handle<SpriteShadowMaterial>>,
    foot_radius: f32,
}

#[derive(Component)]
struct LabPlayerShadow(Handle<SpriteShadowMaterial>);

#[derive(Component)]
struct LabOverlayRoot;

#[derive(Component)]
struct LabAtmosShade(Handle<AtmosphereShadeMaterial>);

#[derive(Component)]
struct LabAtmosAdd(Handle<AtmosphereAddMaterial>);

#[derive(Component)]
struct LabFirefly {
    home_px: Vec2,
    phase: f32,
    speed: f32,
    is_petal: bool,
}

// ============================================================================
// Plugin
// ============================================================================

pub struct ShaderLabPlugin;

impl Plugin for ShaderLabPlugin {
    fn build(&self, app: &mut App) {
        register_embedded_shaders(app);

        app.add_plugins(FrameTimeDiagnosticsPlugin::default());
        // The terrain game registers the same five material plugins from the shared
        // `smooth_terrain::shader_fx` module; guard against duplicate plugin insertion.
        if !app.is_plugin_added::<Material2dPlugin<FoliageMaterial>>() {
            app.add_plugins(Material2dPlugin::<FoliageMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<SpriteShadowMaterial>>() {
            app.add_plugins(Material2dPlugin::<SpriteShadowMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<ShadowCompositeMaterial>>() {
            app.add_plugins(Material2dPlugin::<ShadowCompositeMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<AtmosphereShadeMaterial>>() {
            app.add_plugins(Material2dPlugin::<AtmosphereShadeMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<AtmosphereAddMaterial>>() {
            app.add_plugins(Material2dPlugin::<AtmosphereAddMaterial>::default());
        }

        app.init_resource::<LabConfig>()
        .init_resource::<LabAttachState>()
        .init_resource::<LabShadowState>()
        .add_systems(Startup, (init_lab_defaults, spawn_lab_hud))
        .add_systems(
            Update,
            (
                configure_main_camera_hdr_bloom,
                attach_lab_layers_to_canvas,
                clear_static_pond_trees,
                handle_lab_hotkeys,
                animate_fireflies,
                sync_overlay_scale,
                sync_all_shaders,
                sync_shadow_composite,
                sync_camera_bloom,
                update_lab_hud,
            )
                .chain(),
        );
    }
}

fn init_lab_defaults(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut sky: ResMut<SkyState>,
    mut fx: ResMut<WorldFxConfig>,
    cfg: Res<LabConfig>,
) {
    sky.time_of_day = cfg.mood.time_of_day();
    sky.auto_cycle = false;
    sky.cloud_coverage = 0.56;
    // Turn ON the game's native WorldFx surface/wet/puddle/AO shader inside the lab!
    fx.enabled = true;
    commands.insert_resource(load_lab_sprites(&mut images));
}

fn bloom_for_mode(mode: u8) -> Bloom {
    match mode {
        0 => Bloom {
            intensity: 0.0,
            ..Bloom::OLD_SCHOOL
        },
        1 => Bloom {
            // Cozy pixel-art bloom: threshold > 1.0 guarantees normal grass, water, sky &
            // sprites never trigger bloom; ONLY true HDR emitters get clean jewel-like halos.
            intensity: 0.045,
            low_frequency_boost: 0.24,
            low_frequency_boost_curvature: 0.55,
            high_pass_frequency: 0.90,
            prefilter: BloomPrefilter {
                threshold: 1.08,
                threshold_softness: 0.20,
            },
            composite_mode: BloomCompositeMode::Additive,
            max_mip_dimension: 512,
            scale: Vec2::ONE,
        },
        _ => Bloom {
            // Lush fantasy bloom: slightly wider soft halos around glowing caps/fireflies/sun
            // glints while keeping base pixel art crisp and fog-free.
            intensity: 0.085,
            low_frequency_boost: 0.36,
            low_frequency_boost_curvature: 0.65,
            high_pass_frequency: 1.0,
            prefilter: BloomPrefilter {
                threshold: 1.02,
                threshold_softness: 0.26,
            },
            composite_mode: BloomCompositeMode::Additive,
            max_mip_dimension: 512,
            scale: Vec2::ONE,
        },
    }
}

/// Adds HDR + Bloom + KhronosPbrNeutral tonemapping + DebandDither onto WaterPlugin's main
/// Camera2d (never offscreen SkyPass cameras). KhronosPbrNeutral keeps pixel-art palette hues
/// accurate below 0.8 while rolling off HDR emissives smoothly to luminous white — and ships
/// built into Bevy 0.20 without requiring `tonemapping_luts`.
fn configure_main_camera_hdr_bloom(
    mut commands: Commands,
    cfg: Res<LabConfig>,
    mut state: ResMut<LabAttachState>,
    cam_q: Query<Entity, (With<Camera2d>, Without<SkyPassCamera>, Without<LabShadowCamera>)>,
) {
    if state.camera_configured {
        return;
    }
    let Ok(cam_entity) = cam_q.single() else {
        return;
    };
    commands.entity(cam_entity).insert((
        Hdr,
        Tonemapping::KhronosPbrNeutral,
        DebandDither::Enabled,
        bloom_for_mode(cfg.bloom_mode),
    ));
    state.camera_configured = true;
}

/// Replaces baked `TileKind::Tree` blobs in `WaterSim`'s Pond `scene_tex` and `world_tex`
/// with the Pond's own natural grass color so the swaying `terrain::art` tree sprites stand
/// cleanly with ZERO static canopy ghosts underneath. Leaves water, sand, rocks, stones,
/// puddles, lily pads, fish, and all other scenes 100% untouched.
fn clear_static_pond_trees(
    mut sim: Option<ResMut<WaterSim>>,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<LabAttachState>,
) {
    let Some(sim) = sim.as_deref_mut() else {
        return;
    };
    if sim.scene_kind != WaterSceneKind::Pond {
        return;
    }
    if state.cleared_revision == Some(sim.scene_revision) {
        return;
    }
    state.cleared_revision = Some(sim.scene_revision);

    // Sample the Pond's own grass tones (base / light / dark) directly from `terrain_rgba`.
    let mut grass_samples: Vec<[u8; 4]> = Vec::new();
    for (i, &k) in sim.view_kinds.iter().enumerate() {
        if k == TileKind::Grass {
            grass_samples.push(sim.terrain_rgba[i]);
        }
    }
    if grass_samples.is_empty() {
        return;
    }
    // Sort by luminance to derive crisp 3-tone meadow colors matching the active Pond bake.
    grass_samples.sort_by_key(|c| (c[0] as u32) * 3 + (c[1] as u32) * 6 + (c[2] as u32));
    let n = grass_samples.len();
    let g_dark = grass_samples[n / 5];
    let g_mid = grass_samples[n / 2];
    let g_hi = grass_samples[(n * 4) / 5];

    let vw = sim.view_w;
    let vh = sim.view_h;
    for y in 0..vh {
        for x in 0..vw {
            let idx = y * vw + x;
            if sim.view_kinds[idx] == TileKind::Tree {
                let h = ((x / 4) * 374761393usize ^ (y / 4) * 668265263usize) & 7;
                sim.terrain_rgba[idx] = match h {
                    0 | 1 => g_dark,
                    6 | 7 => g_hi,
                    _ => g_mid,
                };
                // Clear tree height & canopy flag from `world_rgba` so static shadows don't double up.
                sim.world_rgba[idx] = [0, 0, 0, 0];
            }
        }
    }

    if let Some(mut img) = images.get_mut(&sim.scene_tex)
        && let Some(data) = img.data.as_mut()
    {
        for (i, rgba) in sim.terrain_rgba.iter().enumerate() {
            data[i * 4..i * 4 + 4].copy_from_slice(rgba);
        }
    }
    if let Some(mut img) = images.get_mut(&sim.world_tex)
        && let Some(data) = img.data.as_mut()
    {
        for (i, rgba) in sim.world_rgba.iter().enumerate() {
            data[i * 4..i * 4 + 4].copy_from_slice(rgba);
        }
    }
}

fn make_shadow_mask_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8Unorm, None);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("lab_shadow_mask_linear".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[allow(clippy::too_many_arguments)]
fn spawn_child_prop(
    parent: &mut ChildSpawnerCommands,
    emitters: &mut Vec<(Handle<SpriteShadowMaterial>, Vec2, f32, f32)>,
    meshes: &mut Assets<Mesh>,
    foliage_mats: &mut Assets<FoliageMaterial>,
    shadow_mats: &mut Assets<SpriteShadowMaterial>,
    sprite: &SlicedSprite,
    foot_px: Vec2,
    sway_kind: f32,
    sway_amp: f32,
    sway_freq: f32,
    phase: f32,
    tint: Vec4,
    is_emissive: bool,
    foot_radius: f32,
) {
    let pad_x = if sway_kind > 0.5 && sway_kind < 2.5 {
        10.0
    } else {
        2.0
    };
    let pad_top = if sway_kind > 0.5 && sway_kind < 2.5 {
        4.0
    } else {
        2.0
    };
    let qw = sprite.width + pad_x * 2.0;
    let qh = sprite.height + pad_top;
    // Offset vertically so the sprite's true ground foot (ignoring its baked shadow rows) lands on `foot_px`.
    let foot_offset_y = -sprite.shadow_rows.min(sprite.height * 0.25);

    let mat = foliage_mats.add(FoliageMaterial {
        uniforms: FoliageUniforms::default(),
        sprite_tex: sprite.handle.clone(),
        occlusion_tex: Handle::default(),
        rock_data_tex: Handle::default(),
    });
    let sm = shadow_mats.add(SpriteShadowMaterial {
        uniforms: SpriteShadowUniforms::default(),
        sprite_tex: sprite.handle.clone(),
    });

    let sqw = sprite.width + sprite.height * 2.1 + 24.0;
    let sqh = sprite.height * 1.9 + 24.0;
    let local_foot = view_to_local(foot_px.x, foot_px.y);

    // Queue shadow emitter to spawn on the dedicated 480x270 mask camera (`LAB_SHADOW_LAYER`).
    emitters.push((sm.clone(), local_foot, sqw, sqh));

    // Y-sort cleanly around `PlayerSprite` (`z = 1.5`, span `1.40..2.10`).
    let z = 1.36 + (foot_px.y / VIEW_HEIGHT as f32) * 0.72;
    parent.spawn((
        LabPondOnly,
        LabProp {
            foot_px,
            sway_kind,
            sway_amp,
            sway_freq,
            phase,
            sprite_w: sprite.width,
            sprite_h: sprite.height,
            quad_w: qw,
            quad_h: qh,
            base_offset_y: sprite.shadow_rows,
            tint,
            is_emissive,
            shadow_mat: Some(sm),
            foot_radius,
        },
        Mesh2d(meshes.add(Rectangle::new(qw, qh))),
        MeshMaterial2d(mat),
        Transform::from_xyz(local_foot.x, local_foot.y + qh * 0.5 + foot_offset_y, z),
    ));
}

#[allow(clippy::too_many_arguments)]
fn attach_lab_layers_to_canvas(
    mut commands: Commands,
    canvas_q: Query<(Entity, &Transform), With<WaterCanvasSprite>>,
    sim: Option<Res<WaterSim>>,
    sprites: Option<Res<LabSprites>>,
    mut state: ResMut<LabAttachState>,
    mut shadow_state: ResMut<LabShadowState>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut foliage_mats: ResMut<Assets<FoliageMaterial>>,
    mut shadow_mats: ResMut<Assets<SpriteShadowMaterial>>,
    mut comp_mats: ResMut<Assets<ShadowCompositeMaterial>>,
    mut shade_mats: ResMut<Assets<AtmosphereShadeMaterial>>,
    mut add_mats: ResMut<Assets<AtmosphereAddMaterial>>,
) {
    let (Some(sim), Some(sprites)) = (sim.as_deref(), sprites.as_deref()) else {
        return;
    };
    let Ok((canvas_entity, canvas_tf)) = canvas_q.single() else {
        return;
    };
    if state.attached_canvas == Some(canvas_entity) {
        return;
    }
    state.attached_canvas = Some(canvas_entity);

    let cloud_shadow_tex = sim.cloud_shadow_tex.clone();
    let shadow_mask_tex = images.add(make_shadow_mask_image(VIEW_WIDTH as u32, VIEW_HEIGHT as u32));
    shadow_state.mask_tex = Some(shadow_mask_tex.clone());

    let one = Vec4::ONE;
    let glow_tint = Vec4::new(0.85, 1.15, 1.30, 1.0);
    let mut emitters: Vec<(Handle<SpriteShadowMaterial>, Vec2, f32, f32)> = Vec::new();

    // 1. Offscreen 480x270 unified shadow mask camera (renders before main camera, no HDR/Bloom).
    commands.spawn((
        LabShadowCamera,
        Camera2d,
        Camera {
            order: -5,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(shadow_mask_tex.clone()),
        RenderLayers::layer(LAB_SHADOW_LAYER),
        Msaa::Off,
    ));

    // 2. Live Wayfarer player shadow emitter on `LAB_SHADOW_LAYER`.
    let p_sm = shadow_mats.add(SpriteShadowMaterial::default_with_empty());
    commands.spawn((
        LabPlayerShadow(p_sm.clone()),
        Mesh2d(meshes.add(Rectangle::new(96.0, 104.0))),
        MeshMaterial2d(p_sm),
        Transform::from_xyz(0.0, 0.0, 0.0),
        RenderLayers::layer(LAB_SHADOW_LAYER),
    ));

    commands.entity(canvas_entity).with_children(|parent| {
        // 3. Single-pass Multiply composite of the unified shadow mask (`z = 1.32`, below sprites).
        let comp_mat = comp_mats.add(ShadowCompositeMaterial {
            uniforms: ShadowCompositeUniforms::default(),
            shadow_mask_tex: shadow_mask_tex.clone(),
            relief_mask_tex: shadow_mask_tex.clone(),
        });
        parent.spawn((
            LabShadowComposite(comp_mat.clone()),
            Mesh2d(meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32))),
            MeshMaterial2d(comp_mat),
            Transform::from_xyz(0.0, 0.0, 1.32),
        ));

        // 4. Game's own `terrain::art` trees at the exact Pond clearing anchors (with sway + shadow!)
        let tree_specs: &[(&SlicedSprite, (f32, f32), f32, f32, f32, f32)] = &[
            (&sprites.oak_0, POND_TREE_ANCHORS[0], 3.8, 1.45, 0.2, 13.0),
            (&sprites.autumn_oak_0, POND_TREE_ANCHORS[1], 3.6, 1.55, 0.9, 12.0),
            (&sprites.pine_0, POND_TREE_ANCHORS[2], 3.4, 0.80, 1.7, 11.0),
            (&sprites.oak_1, POND_TREE_ANCHORS[3], 3.8, 1.00, 2.3, 13.0),
            (&sprites.pine_1, POND_TREE_ANCHORS[4], 3.5, 0.80, 3.0, 11.0),
            (&sprites.autumn_oak_1, POND_TREE_ANCHORS[5], 3.7, 1.00, 3.7, 12.0),
            (&sprites.oak_0, POND_TREE_ANCHORS[6], 3.6, 1.00, 4.4, 13.0),
            (&sprites.pine_0, POND_TREE_ANCHORS[7], 3.3, 0.80, 5.1, 11.0),
            (&sprites.pine_1, POND_TREE_ANCHORS[8], 3.6, 0.80, 5.6, 11.0),
            (&sprites.autumn_oak_0, POND_TREE_ANCHORS[9], 3.8, 1.00, 0.6, 12.0),
        ];
        for &(spr, (tx, ty), amp, freq, ph, fr) in tree_specs {
            spawn_child_prop(
                parent,
                &mut emitters,
                &mut meshes,
                &mut foliage_mats,
                &mut shadow_mats,
                spr,
                Vec2::new(tx, ty + 18.0),
                1.0,
                amp,
                freq,
                ph,
                one,
                false,
                fr,
            );
        }

        // 5. Game's own bushes, reeds, flowers & grass tufts around the Pond banks (wind + player parting!)
        let foliage_specs: &[(&SlicedSprite, Vec2, f32, f32)] = &[
            (&sprites.bush_0, Vec2::new(112.0, 112.0), 2.1, 0.4),
            (&sprites.bush_1, Vec2::new(368.0, 108.0), 2.1, 1.5),
            (&sprites.bush_0, Vec2::new(104.0, 224.0), 2.0, 2.7),
            (&sprites.bush_1, Vec2::new(374.0, 218.0), 2.0, 3.9),
            (&sprites.reeds_0, Vec2::new(138.0, 152.0), 2.6, 0.8),
            (&sprites.reeds_1, Vec2::new(146.0, 162.0), 2.8, 1.4),
            (&sprites.reeds_0, Vec2::new(340.0, 146.0), 2.6, 2.2),
            (&sprites.reeds_1, Vec2::new(348.0, 156.0), 2.8, 3.1),
            (&sprites.reeds_0, Vec2::new(190.0, 204.0), 2.4, 4.0),
            (&sprites.reeds_1, Vec2::new(294.0, 202.0), 2.4, 4.7),
            (&sprites.flower_0, Vec2::new(178.0, 88.0), 2.0, 0.3),
            (&sprites.flower_1, Vec2::new(292.0, 88.0), 2.0, 1.9),
            (&sprites.flower_0, Vec2::new(198.0, 236.0), 2.0, 3.2),
            (&sprites.flower_1, Vec2::new(284.0, 234.0), 2.0, 4.5),
            (&sprites.grass_0, Vec2::new(164.0, 104.0), 2.5, 0.7),
            (&sprites.grass_1, Vec2::new(222.0, 94.0), 2.5, 1.3),
            (&sprites.grass_0, Vec2::new(266.0, 96.0), 2.5, 2.1),
            (&sprites.grass_1, Vec2::new(314.0, 114.0), 2.5, 2.9),
            (&sprites.grass_0, Vec2::new(174.0, 240.0), 2.4, 3.6),
            (&sprites.grass_1, Vec2::new(310.0, 242.0), 2.4, 4.8),
        ];
        for &(spr, pos, amp, ph) in foliage_specs {
            spawn_child_prop(
                parent,
                &mut emitters,
                &mut meshes,
                &mut foliage_mats,
                &mut shadow_mats,
                spr,
                pos,
                2.0,
                amp,
                1.0,
                ph,
                one,
                false,
                6.0,
            );
        }

        // 6. Game's own glowing `Glowcap` mushroom clusters (HDR bioluminescence -> real Bloom!)
        for (spr, pos, ph) in [
            (&sprites.glowcap_0, GLOWCAP_A, 0.5),
            (&sprites.glowcap_1, GLOWCAP_B, 1.9),
            (&sprites.glowcap_0, GLOWCAP_C, 3.3),
        ] {
            spawn_child_prop(
                parent,
                &mut emitters,
                &mut meshes,
                &mut foliage_mats,
                &mut shadow_mats,
                spr,
                pos,
                3.0,
                0.0,
                1.0,
                ph,
                glow_tint,
                true,
                7.0,
            );
        }
    });

    // Spawn all Pond prop shadow emitters onto `LAB_SHADOW_LAYER`.
    for (sm, local_foot, sqw, sqh) in emitters {
        commands.spawn((
            LabPondOnly,
            Mesh2d(meshes.add(Rectangle::new(sqw, sqh))),
            MeshMaterial2d(sm),
            Transform::from_xyz(local_foot.x, local_foot.y, 0.0),
            RenderLayers::layer(LAB_SHADOW_LAYER),
        ));
    }

    // Root overlay container ABOVE `NightTintCanvas` (z = 60.0), matching `WaterCanvasSprite`'s
    // integer pixel scale so god rays, Glowcap HDR glow pools, and fireflies
    // stay vibrant at night and bloom cleanly instead of getting crushed under night darkness!
    let overlay_scale = canvas_tf.scale;
    commands
        .spawn((
            LabOverlayRoot,
            Transform::from_xyz(0.0, 0.0, 61.0).with_scale(overlay_scale),
            Visibility::Inherited,
        ))
        .with_children(|parent| {
            // Subtle twilight grade & soft clearing vignette (below additive lights).
            let shade_mat = shade_mats.add(AtmosphereShadeMaterial {
                uniforms: AtmosphereUniforms::default(),
                cloud_shadow_tex: cloud_shadow_tex.clone(),
            });
            parent.spawn((
                LabAtmosShade(shade_mat.clone()),
                Mesh2d(meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32))),
                MeshMaterial2d(shade_mat),
                Transform::from_xyz(0.0, 0.0, 0.0),
            ));

            // Additive HDR light pass (cloud-occluded god rays, Glowcap/lantern glows).
            let add_mat = add_mats.add(AtmosphereAddMaterial {
                uniforms: AtmosphereUniforms::default(),
                cloud_shadow_tex,
            });
            parent.spawn((
                LabAtmosAdd(add_mat.clone()),
                Mesh2d(meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32))),
                MeshMaterial2d(add_mat),
                Transform::from_xyz(0.0, 0.0, 0.5),
            ));

            // Floating HDR fireflies & drifting autumn leaves.
            for i in 0..22 {
                let fi = i as f32;
                let is_petal = i >= 14;
                let home_px = Vec2::new(
                    64.0 + ((fi * 73.1) % 352.0),
                    56.0 + ((fi * 47.7) % 168.0),
                );
                let local = view_to_local(home_px.x, home_px.y);
                let col = if is_petal {
                    Color::srgb(0.95, 0.72, 0.34)
                } else if i % 3 == 0 {
                    Color::linear_rgb(0.65, 3.0, 3.6)
                } else {
                    Color::linear_rgb(3.6, 2.75, 0.72)
                };
                parent.spawn((
                    LabFirefly {
                        home_px,
                        phase: fi * 1.9,
                        speed: 0.6 + (fi * 0.37) % 0.9,
                        is_petal,
                    },
                    Sprite {
                        color: col,
                        custom_size: Some(if is_petal {
                            Vec2::new(2.0, 1.0)
                        } else {
                            Vec2::splat(2.0)
                        }),
                        ..default()
                    },
                    Transform::from_xyz(local.x, local.y, 1.0),
                ));
            }
        });
}

// ============================================================================
// Runtime Systems
// ============================================================================

fn handle_lab_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut cfg: ResMut<LabConfig>,
    mut sky: ResMut<SkyState>,
) {
    if keys.just_pressed(KeyCode::KeyQ) {
        cfg.sway_mode = (cfg.sway_mode + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyE) {
        cfg.shadow_mode = (cfg.shadow_mode + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyG) {
        cfg.bloom_mode = (cfg.bloom_mode + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyJ) {
        cfg.cloud_mode = (cfg.cloud_mode + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyL) {
        cfg.god_rays = !cfg.god_rays;
    }
    if keys.just_pressed(KeyCode::KeyK) {
        cfg.point_lights = !cfg.point_lights;
    }
    if keys.just_pressed(KeyCode::KeyU) {
        cfg.rim_light = !cfg.rim_light;
    }
    if keys.just_pressed(KeyCode::KeyI) {
        cfg.grade = !cfg.grade;
    }
    if keys.just_pressed(KeyCode::KeyO) {
        cfg.fireflies = !cfg.fireflies;
    }
    if keys.just_pressed(KeyCode::KeyN) {
        cfg.mood = cfg.mood.next();
        sky.time_of_day = cfg.mood.time_of_day();
    }
    if keys.just_pressed(KeyCode::KeyY) {
        cfg.wind_strength = (cfg.wind_strength - 0.2).max(0.0);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        cfg.wind_strength = (cfg.wind_strength + 0.2).min(3.0);
    }
    if keys.just_pressed(KeyCode::Comma) {
        cfg.shadow_softness = (cfg.shadow_softness - 0.3).max(0.3);
    }
    if keys.just_pressed(KeyCode::Period) {
        cfg.shadow_softness = (cfg.shadow_softness + 0.3).min(4.5);
    }
    if keys.just_pressed(KeyCode::KeyZ) {
        cfg.all_fx = !cfg.all_fx;
    }
    if keys.just_pressed(KeyCode::KeyH) {
        cfg.show_hud = !cfg.show_hud;
    }
}

fn animate_fireflies(
    time: Res<Time>,
    cfg: Res<LabConfig>,
    mut state: ResMut<LabAttachState>,
    mut fly_q: Query<(&LabFirefly, &mut Transform, &mut Visibility, &mut Sprite)>,
) {
    let dt = time.delta_secs();
    state.elapsed += dt;
    let t = state.elapsed;
    let show = cfg.all_fx && cfg.fireflies;

    for (fly, mut tf, mut vis, mut spr) in &mut fly_q {
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if !show {
            continue;
        }
        if fly.is_petal {
            let dx = ((t * 14.0 * cfg.wind_strength.max(0.35) + fly.phase * 18.0) % 460.0) + 10.0;
            let dy = ((fly.home_px.y + t * 9.0 + (t * 2.1 + fly.phase).sin() * 6.0) % 240.0) + 15.0;
            let lp = view_to_local(dx, dy);
            tf.translation.x = lp.x;
            tf.translation.y = lp.y;
        } else {
            let ox = (t * fly.speed + fly.phase).sin() * 14.0;
            let oy = (t * fly.speed * 1.4 + fly.phase * 1.7).cos() * 9.0;
            let lp = view_to_local(fly.home_px.x + ox, fly.home_px.y + oy);
            tf.translation.x = lp.x;
            tf.translation.y = lp.y;
            let pulse = 0.55 + 0.45 * (t * 3.4 + fly.phase * 3.0).sin();
            spr.color = if fly.phase as i32 % 3 == 0 {
                Color::linear_rgb(0.55 * pulse, 2.85 * pulse, 3.65 * pulse)
            } else {
                Color::linear_rgb(3.65 * pulse, 2.75 * pulse, 0.65 * pulse)
            };
        }
    }
}

fn sync_camera_bloom(
    cfg: Res<LabConfig>,
    mut cam_q: Query<&mut Bloom, (With<Camera2d>, Without<SkyPassCamera>, Without<LabShadowCamera>)>,
) {
    if !cfg.is_changed() {
        return;
    }
    let mode = if cfg.all_fx { cfg.bloom_mode } else { 0 };
    for mut bloom in &mut cam_q {
        *bloom = bloom_for_mode(mode);
    }
}

/// Keeps the above-NightTint overlay container pixel-locked to `WaterCanvasSprite`'s scale.
fn sync_overlay_scale(
    canvas_tf_q: Query<&Transform, (With<WaterCanvasSprite>, Without<LabOverlayRoot>)>,
    mut overlay_root_q: Query<&mut Transform, With<LabOverlayRoot>>,
) {
    let Ok(canvas_tf) = canvas_tf_q.single() else {
        return;
    };
    for mut otf in &mut overlay_root_q {
        otf.scale = canvas_tf.scale;
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_all_shaders(
    cfg: Res<LabConfig>,
    sky: Res<SkyState>,
    mut fx: ResMut<WorldFxConfig>,
    state: Res<LabAttachState>,
    sim: Option<Res<WaterSim>>,
    player: Option<Res<PlayerState>>,
    player_spr_q: Query<&Sprite, With<PlayerSprite>>,
    mut pond_only_q: Query<&mut Visibility, With<LabPondOnly>>,
    prop_q: Query<(&LabProp, &MeshMaterial2d<FoliageMaterial>)>,
    mut p_shadow_q: Query<(&LabPlayerShadow, &mut Transform)>,
    shade_q: Query<&LabAtmosShade>,
    add_q: Query<&LabAtmosAdd>,
    mut foliage_mats: ResMut<Assets<FoliageMaterial>>,
    mut shadow_mats: ResMut<Assets<SpriteShadowMaterial>>,
    mut shade_mats: ResMut<Assets<AtmosphereShadeMaterial>>,
    mut add_mats: ResMut<Assets<AtmosphereAddMaterial>>,
) {

    let is_pond = sim
        .as_deref()
        .map(|s| s.scene_kind == WaterSceneKind::Pond)
        .unwrap_or(false);
    // Only show Pond-bank trees/bushes/glowcaps when Pond is the active water scene.
    for mut vis in &mut pond_only_q {
        *vis = if is_pond {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    let t = sim.as_deref().map(|s| s.elapsed).unwrap_or(state.elapsed);
    let active = cfg.all_fx;
    let sway_mode = if active { cfg.sway_mode as f32 } else { 0.0 };
    let shadow_mode = if active { cfg.shadow_mode as f32 } else { 0.0 };
    let cloud_mode = if active { cfg.cloud_mode as f32 } else { 0.0 };

    // Single authoritative cloud-shadow layer: drive native `WorldFxConfig::cloud_shadow_strength`
    // directly from `LabConfig::cloud_mode` so cloud shadows never double-stack!
    fx.cloud_shadow_strength = if active {
        match cfg.cloud_mode {
            0 => 0.0,
            1 => 0.20,
            _ => 0.34,
        }
    } else {
        0.0
    };

    let bloom_boost = if active {
        match cfg.bloom_mode {
            0 => 0.0,
            1 => 0.65,
            _ => 1.15,
        }
    } else {
        0.0
    };
    let rim_on = if active && cfg.rim_light { 1.0 } else { 0.0 };
    let point_on = if active && cfg.point_lights && is_pond { 1.0 } else { 0.0 };
    let god_rays_on = if active && cfg.god_rays { 1.0 } else { 0.0 };
    let grade_on = if active && cfg.grade { 1.0 } else { 0.0 };

    let light = sky.light_dir();
    let lstr = sky.light_strength();
    let day = sky.day_factor();
    let tw = sky.twilight_factor();
    let night = sky.night_factor();
    let wind_gust = 0.65 + 0.35 * (t * 0.45).sin();
    let pulse = 0.86 + 0.14 * (t * 2.8).sin();

    // Mood-tinted cool shadow color (rich slate-blue day, mauve-indigo dusk, midnight night).
    let sh_col = Vec3::new(0.07, 0.11, 0.22) * day
        + Vec3::new(0.14, 0.08, 0.18) * tw
        + Vec3::new(0.03, 0.05, 0.14) * night;

    let (player_px, player_z) = player
        .as_deref()
        .map(|p| (p.pos, p.jump_z))
        .unwrap_or((Vec2::new(240.0, 236.0), 0.0));

    // Update Pond bank props + their synced shadows
    for (prop, mat_h) in &prop_q {
        let mut p_dx = 0.0;
        let mut p_dy = 0.0;
        let mut p_rad = 0.0;
        let mut p_int = 0.0;
        let mut p_col = Vec3::ZERO;
        if point_on > 0.5 {
            let nearest = [GLOWCAP_A, GLOWCAP_B, GLOWCAP_C]
                .into_iter()
                .min_by(|a, b| {
                    a.distance(prop.foot_px)
                        .total_cmp(&b.distance(prop.foot_px))
                })
                .unwrap_or(GLOWCAP_A);
            if nearest.distance(prop.foot_px) < 92.0 {
                p_dx = nearest.x - prop.foot_px.x;
                p_dy = prop.foot_px.y - nearest.y;
                p_rad = 88.0;
                p_int = (0.38 + 0.44 * night) * pulse;
                p_col = Vec3::new(0.28, 0.86, 1.0);
            }
        }

        if let Some(mut m) = foliage_mats.get_mut(&mat_h.0) {
            m.uniforms = FoliageUniforms {
                time_and_wind: Vec4::new(t, cfg.wind_strength, wind_gust, sway_mode),
                sway_params: Vec4::new(prop.sway_amp, prop.sway_freq, prop.phase, prop.sway_kind),
                size_info: Vec4::new(prop.sprite_w, prop.sprite_h, prop.quad_w, prop.quad_h),
                player_push: Vec4::new(
                    player_px.x - prop.foot_px.x,
                    prop.foot_px.y - player_px.y,
                    22.0,
                    6.5,
                ),
                light_dir: Vec4::new(light.x, light.y, light.z, lstr),
                fx_flags: Vec4::new(
                    rim_on,
                    if prop.is_emissive { bloom_boost } else { 0.0 },
                    night,
                    0.0,
                ),
                tint: prop.tint,
                point_light: Vec4::new(p_dx, p_dy, p_rad, p_int),
                point_color: Vec4::new(p_col.x, p_col.y, p_col.z, 0.0),
                occlusion_view: Vec4::ZERO,
                occlusion_params: Vec4::ZERO,
                layer_info: Vec4::ZERO,
                rock_ramp: [Vec4::ZERO; 8],
                rock_info: Vec4::ZERO,
            };
        }

        if let Some(sm_h) = &prop.shadow_mat
            && let Some(mut sm) = shadow_mats.get_mut(sm_h)
        {
            let sqw = prop.sprite_w + prop.sprite_h * 2.1 + 24.0;
            let sqh = prop.sprite_h * 1.9 + 24.0;
            sm.uniforms = SpriteShadowUniforms {
                shadow_params: Vec4::new(
                    if is_pond { shadow_mode } else { 0.0 },
                    cfg.shadow_softness,
                    0.40 + 0.10 * day,
                    0.64,
                ),
                light_dir: Vec4::new(light.x, light.y, light.z, lstr),
                size_info: Vec4::new(prop.sprite_w, prop.sprite_h, sqw, sqh),
                anchor_info: Vec4::new(prop.base_offset_y, 0.0, 1.0, 1.0),
                sway_info: Vec4::new(t, cfg.wind_strength, prop.sway_amp, prop.phase),
                sway_meta: Vec4::new(prop.sway_freq, prop.sway_kind, 0.85, sway_mode),
                shadow_color: Vec4::new(sh_col.x, sh_col.y, sh_col.z, prop.foot_radius),
            };
        }
    }

    // Update live projected shadow emitter for the game's REAL `PlayerSprite`!
    if let Ok((ps, mut ptf)) = p_shadow_q.single_mut() {
        let lp = view_to_local(player_px.x, player_px.y);
        ptf.translation.x = lp.x;
        ptf.translation.y = lp.y;
        ptf.translation.z = 0.0;
        if let Some(mut sm) = shadow_mats.get_mut(&ps.0) {
            if let Ok(spr) = player_spr_q.single() {
                sm.sprite_tex = spr.image.clone();
            }
            let flip = if player_spr_q.single().map(|s| s.flip_x).unwrap_or(false) {
                -1.0
            } else {
                1.0
            };
            sm.uniforms = SpriteShadowUniforms {
                shadow_params: Vec4::new(
                    shadow_mode,
                    cfg.shadow_softness,
                    0.44 + 0.10 * day,
                    0.64,
                ),
                light_dir: Vec4::new(light.x, light.y, light.z, lstr),
                size_info: Vec4::new(20.0, 28.0, 96.0, 104.0),
                anchor_info: Vec4::new(0.0, player_z, flip, 1.0),
                sway_info: Vec4::ZERO,
                sway_meta: Vec4::new(0.0, 0.0, 0.85, 0.0),
                shadow_color: Vec4::new(sh_col.x, sh_col.y, sh_col.z, 7.0),
            };
        }
    }

    // Update Atmosphere Shade & Additive Light Passes (aligned to SkyState wind & clouds!)
    let wind_vec = sky.cloud_wind;
    let base_atmos = AtmosphereUniforms {
        // Cloud map covers the same 480x270 view as the overlay: vis/cover ratios are 1.0.
        time_and_screen: Vec4::new(t, VIEW_WIDTH as f32, VIEW_HEIGHT as f32, 1.0),
        light_dir: Vec4::new(light.x, light.y, light.z, lstr),
        cloud_params: Vec4::new(wind_vec.x, wind_vec.y, sky.cloud_coverage, cloud_mode),
        mood_and_pass: Vec4::new(day, tw, night, 0.0),
        fx_flags: Vec4::new(god_rays_on, point_on, grade_on, 1.0),
        bonfire: Vec4::new(CAMP_LANTERN_A.x, CAMP_LANTERN_A.y, pulse, bloom_boost),
        lights_a: Vec4::new(GLOWCAP_A.x, GLOWCAP_A.y - 6.0, GLOWCAP_B.x, GLOWCAP_B.y - 6.0),
        lights_b: Vec4::new(CAMP_LANTERN_B.x, CAMP_LANTERN_B.y, 0.0, 0.0),
    };
    for sq in &shade_q {
        if let Some(mut m) = shade_mats.get_mut(&sq.0) {
            if let Some(s) = sim.as_deref() {
                m.cloud_shadow_tex = s.cloud_shadow_tex.clone();
            }
            m.uniforms = base_atmos;
        }
    }
    for aq in &add_q {
        if let Some(mut m) = add_mats.get_mut(&aq.0) {
            if let Some(s) = sim.as_deref() {
                m.cloud_shadow_tex = s.cloud_shadow_tex.clone();
            }
            m.uniforms = AtmosphereUniforms {
                mood_and_pass: Vec4::new(day, tw, night, 1.0),
                ..base_atmos
            };
        }
    }
}

/// Syncs the single-pass Multiply shadow composite quad with mood-tinted linear shadow color.
fn sync_shadow_composite(
    cfg: Res<LabConfig>,
    sky: Res<SkyState>,
    shadow_state: Res<LabShadowState>,
    comp_q: Query<&LabShadowComposite>,
    mut comp_mats: ResMut<Assets<ShadowCompositeMaterial>>,
) {
    let active = cfg.all_fx;
    let shadow_mode = if active { cfg.shadow_mode as f32 } else { 0.0 };
    let day = sky.day_factor();
    let tw = sky.twilight_factor();
    let night = sky.night_factor();
    let lstr = sky.light_strength();

    // Rich linear Multiply tints: sunlit emerald grass deepens into lush cool teal instead of grey!
    let tint = Vec3::new(0.46, 0.54, 0.78) * day
        + Vec3::new(0.56, 0.44, 0.68) * tw
        + Vec3::new(0.64, 0.70, 0.86) * night;
    let opacity = (0.72 + 0.16 * day) * (1.0 - 0.35 * night);

    for cq in &comp_q {
        if let Some(mut m) = comp_mats.get_mut(&cq.0) {
            if let Some(tex) = &shadow_state.mask_tex {
                m.shadow_mask_tex = tex.clone();
            }
            m.uniforms = ShadowCompositeUniforms {
                shadow_params: Vec4::new(shadow_mode, cfg.shadow_softness, opacity, 0.0),
                view_info: Vec4::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32, lstr, 0.0),
                shadow_tint: Vec4::new(tint.x, tint.y, tint.z, 1.0),
                relief_rect: Vec4::ZERO,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_to_local_centers_canvas() {
        let c = view_to_local(VIEW_WIDTH as f32 * 0.5, VIEW_HEIGHT as f32 * 0.5);
        assert!(c.length() < 0.001);
    }

    #[test]
    fn mood_preset_cycles_all_five() {
        let mut m = MoodPreset::Morning;
        for _ in 0..5 {
            m = m.next();
        }
        assert_eq!(m, MoodPreset::Morning);
    }
}
