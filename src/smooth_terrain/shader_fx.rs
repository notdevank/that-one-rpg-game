//! Terrain Shader FX — the WESL effects prototyped in the Shader Lab, now running in the
//! smooth-terrain RPG (`--bin terrain`) on its streaming open world.
//!
//! * [`FoliageMaterial`] + `shaders/foliage_sway.wesl` — anchored wind sway (crisp
//!   pixel-stepped or smooth) on trees, bushes, reeds, grass, flowers and cacti; the
//!   explorer parts nearby foliage; `SkyState` sun/moon 1px rim + cool sky fill;
//!   cyan point-light bounce from nearby glowcaps; HDR bioluminescence on glowcap clusters.
//! * [`SpriteShadowMaterial`] + `shaders/sprite_shadow.wesl` + [`ShadowCompositeMaterial`]
//!   + `shaders/shadow_composite.wesl` — every prop and the animated explorer project
//!   their opaque silhouette (skipping baked ground-shadow rows) along the active `SkyState` light
//!   into one offscreen mask using `BlendOperation::Max`, then a single Multiply pass
//!   composites cast + contact + heightfield cliff shadows in one linear union, quantising
//!   soft masks with a world-anchored 4x4 ordered Bayer halftone (pixel-art stipple penumbrae).
//! * [`AtmosphereShadeMaterial`] / [`AtmosphereAddMaterial`] + `shaders/atmosphere.wesl`
//!   — golden-hour warmth & gentle vignette, diagonal god rays (the terrain game has no
//!   cloud-shadow map yet, so they are not cloud-occluded) and cyan glowcap glow pools.
//!   The shared `SkyState` clock (advanced by `smooth_terrain::sky`) cycles day/night, so
//!   these dusk/night terms run live. The explorer carries no light aura.
//! * HDR `Bloom` + `Tonemapping::KhronosPbrNeutral` on the game camera so glowcaps,
//!   glow cores and water glints bloom softly while painted terrain stays crisp.
//!
//! The decoupled shader files and material types live here so the experimental
//! `shader_lab` binary (`--bin shader_lab`) can keep using the exact same sources.
//!
//! Controls (none collide with the terrain runtime): `Q` sway mode, `E` shadow mode,
//! `G` bloom mode, `L` god rays, `K` glow lights, `U` rim light, `I` grade/vignette,
//! `Y`/`M` wind strength, `,`/`.` shadow softness, `Z` all FX on/off.

use bevy::{
    asset::{AssetApp, AssetPath, RenderAssetUsages, embedded_asset, embedded_path},
    camera::{OrthographicProjection, RenderTarget, ScalingMode, visibility::RenderLayers},
    ecs::system::SystemParam,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::MeshVertexBufferLayoutRef,
    post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter},
    prelude::*,
    render::render_resource::{
        AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, Extent3d,
        RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension,
        TextureFormat,
    },
    shader::ShaderRef,
    sprite_render::{
        AlphaMode2d, Material2d, Material2dKey, Material2dPipeline, Material2dPlugin,
        MeshMaterial2d,
    },
    window::PrimaryWindow,
};
use terrain_smooth::PropKind;

use crate::{
    player_art::{PLAYER_H, PLAYER_W},
    sky_pass::SkyState,
};

use super::runtime::{
    CameraRig, Explorer, PlayerSprite, PropSortY, PropSprite, SmoothCamera, SmoothSet, SmoothWorld,
    VIEW_HEIGHT, VIEW_H, VIEW_W, ZOOM_MAX, ZOOM_MIN,
};

/// Dedicated render layer for the unified shadow mask buffer (`BlendOperation::Max`).
const SHADOW_LAYER: usize = 5;
/// Dedicated render layer for planar flipped sprite reflections (water rocks, shore stones,
/// reeds, boulders, trees, bushes, flowers, glowcaps, explorer) sampled by the water shader.
const REFLECTION_LAYER: usize = 7;
/// Vertical foreshortening applied to mirrored sprite reflections (3/4 top-down look).
const REFL_SCALE_Y: f32 = 0.78;
/// Multiply-blended shadow composite sits above terrain/water/life layers and below every
/// prop, particle and the explorer (which all sort from 2.3 upward).
const SHADOW_COMPOSITE_Z: f32 = 1.0;
/// Atmosphere overlay (shade pass, additive pass at +0.5) sits above the cloud-shadow
/// overlay (4.0) and night tint (5.0), below fireflies (6.5) and the Bevy UI HUD.
const ATMOSPHERE_Z: f32 = 5.5;
/// Initial y-sort z of a freshly spawned prop quad; `sync_visuals` corrects it every frame.
const PROP_Z_INITIAL: f32 = 2.5;

// ============================================================================
// Embedded shaders (moved from `src/shader_lab/` into the game)
// ============================================================================

#[derive(Resource, Default)]
struct EmbeddedShadersRegistered;

/// Registers the four terrain WESL shaders as embedded assets. Called by both the game's
/// [`TerrainShaderPlugin`] and the experimental `shader_lab` plugin so they share one copy.
/// Idempotent: an app that adds both plugins registers the shaders only once.
pub fn register_embedded_shaders(app: &mut App) {
    if app.world().contains_resource::<EmbeddedShadersRegistered>() {
        return;
    }
    embedded_asset!(app, "shaders/foliage_sway.wesl");
    embedded_asset!(app, "shaders/sprite_shadow.wesl");
    embedded_asset!(app, "shaders/sprite_reflection.wesl");
    embedded_asset!(app, "shaders/shadow_composite.wesl");
    embedded_asset!(app, "shaders/atmosphere.wesl");
    embedded_asset!(app, "shaders/cloud_shadow.wesl");
    app.init_resource::<EmbeddedShadersRegistered>();
}

pub fn foliage_shader_path() -> AssetPath<'static> {
    AssetPath::from_path_buf(embedded_path!("shaders/foliage_sway.wesl")).with_source("embedded")
}

pub fn sprite_shadow_shader_path() -> AssetPath<'static> {
    AssetPath::from_path_buf(embedded_path!("shaders/sprite_shadow.wesl")).with_source("embedded")
}

pub fn sprite_reflection_shader_path() -> AssetPath<'static> {
    AssetPath::from_path_buf(embedded_path!("shaders/sprite_reflection.wesl"))
        .with_source("embedded")
}

pub fn shadow_composite_shader_path() -> AssetPath<'static> {
    AssetPath::from_path_buf(embedded_path!("shaders/shadow_composite.wesl"))
        .with_source("embedded")
}

pub fn atmosphere_shader_path() -> AssetPath<'static> {
    AssetPath::from_path_buf(embedded_path!("shaders/atmosphere.wesl")).with_source("embedded")
}

pub fn cloud_shadow_shader_path() -> AssetPath<'static> {
    AssetPath::from_path_buf(embedded_path!("shaders/cloud_shadow.wesl")).with_source("embedded")
}

// ============================================================================
// Materials & WESL uniforms
// ============================================================================

#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct FoliageUniforms {
    pub time_and_wind: Vec4,
    pub sway_params: Vec4,
    pub size_info: Vec4,
    pub player_push: Vec4,
    pub light_dir: Vec4,
    pub fx_flags: Vec4,
    pub tint: Vec4,
    pub point_light: Vec4,
    pub point_color: Vec4,
    /// `(view_origin_x, view_origin_y, view_w, view_h)` of the terrain elevation view used
    /// for the per-pixel terrain occlusion depth test (see [`super::occlusion`]).
    pub occlusion_view: Vec4,
    /// `(base_world_y, depth_bias_px, occluder_enabled, base_ground_z)` for the occlusion test.
    pub occlusion_params: Vec4,
    /// `(layer: 0 normal/back, 1 front crown layer, split_row_px, wave_phase, ground_rows)`
    /// for the two-layer tree crown split (see [`FrontCrown`]).
    pub layer_info: Vec4,
    /// Stone-ramp swatches for baked rock shading (linear RGB, darkest → lightest). The
    /// rock shader selects a swatch index instead of multiplying colours, so shaded rocks
    /// stay inside their authored palette (see `smooth_terrain::rock_shade`).
    pub rock_ramp: [Vec4; 8],
    /// `(ramp_len, 0, 0, 0)`: number of valid stone-ramp swatches; `0` = analytic fallback.
    pub rock_info: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct FoliageMaterial {
    #[uniform(0)]
    pub uniforms: FoliageUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub sprite_tex: Handle<Image>,
    /// View-space terrain elevation map (R = elevation px) used to hide prop pixels that
    /// lie behind nearer terrain (mountains / cliffs).
    #[texture(3)]
    #[sampler(4)]
    pub occlusion_tex: Handle<Image>,
    /// Baked rock-shading data texture (R/G = tangent normal xy, B = ridge/cavity bias,
    /// A = stone tone code); see `smooth_terrain::rock_shade`. Only sampled by rock props.
    #[texture(5)]
    #[sampler(6)]
    pub rock_data_tex: Handle<Image>,
}

impl Material2d for FoliageMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(foliage_shader_path())
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct SpriteShadowUniforms {
    pub shadow_params: Vec4,
    pub light_dir: Vec4,
    pub size_info: Vec4,
    pub anchor_info: Vec4,
    pub sway_info: Vec4,
    pub sway_meta: Vec4,
    pub shadow_color: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct SpriteShadowMaterial {
    #[uniform(0)]
    pub uniforms: SpriteShadowUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub sprite_tex: Handle<Image>,
}

impl SpriteShadowMaterial {
    pub fn default_with_empty() -> Self {
        Self {
            uniforms: SpriteShadowUniforms::default(),
            sprite_tex: Handle::default(),
        }
    }
}

impl Material2d for SpriteShadowMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(sprite_shadow_shader_path())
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
        // Union overlapping shadows cleanly via MAX so tree/bush/player shadows never double-darken!
        if let Some(fragment) = &mut descriptor.fragment {
            for target in fragment.targets.iter_mut().flatten() {
                target.blend = Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Max,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Max,
                    },
                });
            }
        }
        Ok(())
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct SpriteReflectionUniforms {
    /// `(elapsed_secs, wind_strength, sway_amp_px, sway_phase)`
    pub sway_info: Vec4,
    /// `(sway_freq, sway_kind, sway_mode, enabled)`
    pub sway_meta: Vec4,
    /// `(sprite_w_px, sprite_h_px, quad_w_px, base_offset_y_px)`
    pub size_info: Vec4,
    /// `(flip_x, fade_power, emissive_boost, unused)`
    pub refl_params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct SpriteReflectionMaterial {
    #[uniform(0)]
    pub uniforms: SpriteReflectionUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub sprite_tex: Handle<Image>,
}

impl SpriteReflectionMaterial {
    pub fn default_with_empty() -> Self {
        Self {
            uniforms: SpriteReflectionUniforms::default(),
            sprite_tex: Handle::default(),
        }
    }
}

impl Material2d for SpriteReflectionMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(sprite_reflection_shader_path())
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct ShadowCompositeUniforms {
    pub shadow_params: Vec4,
    pub view_info: Vec4,
    pub shadow_tint: Vec4,
    pub relief_rect: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct ShadowCompositeMaterial {
    #[uniform(0)]
    pub uniforms: ShadowCompositeUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub shadow_mask_tex: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub relief_mask_tex: Handle<Image>,
}

impl Material2d for ShadowCompositeMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(shadow_composite_shader_path())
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
        // True Multiply blend: dst_rgb * src_rgb (keeps greens/sand rich and saturated!).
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

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct CloudShadowUniforms {
    /// (cloud_mode 0 off / 1 subtle / 2 soft, strength 0.20/0.34, opacity 1, unused)
    pub params: Vec4,
    /// (cloud-map target_w, target_h, blur radius x in texels, blur radius y in texels)
    pub view_info: Vec4,
}

/// Soft neutral cloud-shadow overlay composited once from the live cloud-shadow map
/// (`sky_pass.wesl` mode 1) above all world sprites (below night tint / atmosphere).
#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct CloudShadowMaterial {
    #[uniform(0)]
    pub uniforms: CloudShadowUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub cloud_shadow_tex: Handle<Image>,
}

impl Material2d for CloudShadowMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(cloud_shadow_shader_path())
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
        // Multiply blend: neutral darkening that keeps the painted palette's hues.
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

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct AtmosphereUniforms {
    pub time_and_screen: Vec4,
    pub light_dir: Vec4,
    pub cloud_params: Vec4,
    pub mood_and_pass: Vec4,
    pub fx_flags: Vec4,
    pub bonfire: Vec4,
    pub lights_a: Vec4,
    pub lights_b: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct AtmosphereShadeMaterial {
    #[uniform(0)]
    pub uniforms: AtmosphereUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub cloud_shadow_tex: Handle<Image>,
}

impl Material2d for AtmosphereShadeMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(atmosphere_shader_path())
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct AtmosphereAddMaterial {
    #[uniform(0)]
    pub uniforms: AtmosphereUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub cloud_shadow_tex: Handle<Image>,
}

impl Material2d for AtmosphereAddMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(atmosphere_shader_path())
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
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent::REPLACE,
                });
            }
        }
        Ok(())
    }
}

// ============================================================================
// Configuration
// ============================================================================

/// Live-toggleable terrain shader FX configuration. Modes mirror the lab, but the game
/// defaults follow the research-backed rules: real in-world light and shadows, no global
/// colour grade/vignette or painted light rays laid over the finished art. Anything left
/// off by default can still be switched on with its key for experimentation.
#[derive(Resource, Clone, Debug)]
pub struct TerrainFxConfig {
    /// 0 = off, 1 = crisp pixel sway, 2 = smooth silky sway
    pub sway_mode: u8,
    /// 0 = off, 1 = crisp silhouette shadow, 2 = contact-hardening soft Gaussian blur
    pub shadow_mode: u8,
    /// 0 = off, 1 = cozy subtle bloom, 2 = lush fantasy bloom
    pub bloom_mode: u8,
    /// 0 = off, 1 = subtle cloud shade (0.20), 2 = soft cloud shade (0.34). Real sun occlusion.
    pub cloud_mode: u8,
    /// Painted diagonal light shafts over the whole view (off by default; a screen filter).
    pub god_rays: bool,
    /// Local glow pools around real glowcaps (no player-attached aura).
    pub point_lights: bool,
    /// Sun/moon rim + silhouette-bevel/luminance-emboss form lighting on props.
    pub rim_light: bool,
    /// Global golden-hour tint + framing vignette (off by default; a screen filter).
    pub grade: bool,
    pub fireflies: bool,
    pub all_fx: bool,
    /// Manual foliage-wind master (`Y`/`M`).
    pub wind_strength: f32,
    /// Weather-driven multiplier on the foliage master (calm ~0.6, fair ~0.8, storm ~1.6).
    /// Kept separate from `wind_strength` so the manual `Y`/`M` control still works.
    pub weather_wind: f32,
    pub shadow_softness: f32,
}

impl Default for TerrainFxConfig {
    fn default() -> Self {
        Self {
            sway_mode: 1,
            shadow_mode: 1,
            bloom_mode: 1,
            // Cloud shade is real sun occlusion, not a filter: keep it subtle so the
            // painted palette still reads (see Mytheria's pixel-art lighting notes).
            cloud_mode: 1,
            // No global vignette/tint, no painted light rays over the finished image.
            god_rays: false,
            point_lights: true,
            rim_light: true,
            grade: false,
            fireflies: true,
            all_fx: true,
            wind_strength: 1.0,
            weather_wind: 1.0,
            shadow_softness: 0.75,
        }
    }
}

impl TerrainFxConfig {
    pub fn sway_mode_effective(&self) -> f32 {
        if self.all_fx {
            self.sway_mode as f32
        } else {
            0.0
        }
    }

    pub fn shadow_mode_effective(&self) -> f32 {
        if self.all_fx {
            self.shadow_mode as f32
        } else {
            0.0
        }
    }

    pub fn bloom_boost(&self) -> f32 {
        if self.all_fx {
            match self.bloom_mode {
                0 => 0.0,
                1 => 0.65,
                _ => 1.15,
            }
        } else {
            0.0
        }
    }

    pub fn cloud_mode_effective(&self) -> u8 {
        if self.all_fx {
            self.cloud_mode.min(2)
        } else {
            0
        }
    }

    /// Foliage/shadow/reflection wind actually sent to the shaders: the manual master scaled
    /// by the current weather. Clamped to the 0..3 range the shader art was tuned for.
    pub fn effective_wind_strength(&self) -> f32 {
        (self.wind_strength * self.weather_wind).clamp(0.0, 3.0)
    }

    /// `WorldFxConfig::cloud_shadow_strength` equivalent used by the lab's cloud modes.
    pub fn cloud_strength(&self) -> f32 {
        match self.cloud_mode_effective() {
            0 => 0.0,
            1 => 0.52,
            _ => 0.78,
        }
    }

    /// Compact HUD state/controls summary.
    pub fn hud_summary(&self) -> String {
        let sway = ["Off", "Pixel", "Smooth"][self.sway_mode.min(2) as usize];
        let shadow = ["Off", "Crisp", "Soft"][self.shadow_mode.min(2) as usize];
        let bloom = ["Off", "Cozy", "Lush"][self.bloom_mode.min(2) as usize];
        let cloud = ["Off", "Subtle", "Soft"][self.cloud_mode.min(2) as usize];
        let on = |b: bool| if b { "on" } else { "off" };
        let prefix = if self.all_fx { "" } else { "ALL FX OFF · " };
        format!(
            "{prefix}FX: sway {sway} · shadows {shadow} · clouds {cloud} · bloom {bloom} · rays {} · glows {} · fireflies {} · form {} · grade {} · wind {:.1}\nQ sway · E shadows · J clouds · G bloom · L rays · K glows · O fireflies · U form/rim · I grade · Y/M wind · ,/. softness · Z all FX · [ ] time · \\ noon · P cycle · T mood",
            on(self.god_rays),
            on(self.point_lights),
            on(self.fireflies),
            on(self.rim_light),
            on(self.grade),
            self.wind_strength,
        )
    }
}

/// Bloom parameters per mode (identical to the Shader Lab's `bloom_for_mode`).
pub fn bloom_for_mode(mode: u8) -> Bloom {
    match mode {
        0 => Bloom {
            intensity: 0.0,
            ..Bloom::OLD_SCHOOL
        },
        1 => Bloom {
            intensity: 0.05,
            low_frequency_boost: 0.35,
            low_frequency_boost_curvature: 0.90,
            high_pass_frequency: 0.80,
            prefilter: BloomPrefilter {
                threshold: 1.0,
                threshold_softness: 0.15,
            },
            composite_mode: BloomCompositeMode::Additive,
            max_mip_dimension: 128,
            scale: Vec2::ONE,
        },
        _ => Bloom {
            intensity: 0.08,
            low_frequency_boost: 0.45,
            low_frequency_boost_curvature: 0.90,
            high_pass_frequency: 0.88,
            prefilter: BloomPrefilter {
                threshold: 1.0,
                threshold_softness: 0.20,
            },
            composite_mode: BloomCompositeMode::Additive,
            max_mip_dimension: 128,
            scale: Vec2::ONE,
        },
    }
}

// ============================================================================
// Prop look (kind → sway kind / amplitude / footprint)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropLook {
    /// 0 rigid, 1 tree, 2 bush/grass, 3 emissive glowcap (matches the WESL `kind`).
    pub sway_kind: f32,
    pub sway_amp: f32,
    pub sway_freq: f32,
    pub foot_radius: f32,
    pub emissive: bool,
}

/// Maps a game prop kind + sprite size onto the shader's sway/emissive parameters.
///
/// Tree species get their own stiffness: pines are short, stiff and slow; acacias are light
/// and quick; oaks sit between. `calm` makes big trees sway less than saplings.
pub fn prop_look(kind: PropKind, sprite_w: f32, sprite_h: f32) -> PropLook {
    let calm = (95.0 / sprite_h.max(1.0)).clamp(0.80, 1.12);
    match kind {
        PropKind::Oak | PropKind::AutumnOak => PropLook {
            sway_kind: 1.0,
            sway_amp: (sprite_h * 0.028).clamp(2.2, 3.8) * calm,
            sway_freq: 1.00,
            foot_radius: (sprite_w * 0.20).clamp(6.0, 14.0),
            emissive: false,
        },
        PropKind::Pine | PropKind::SnowPine => PropLook {
            sway_kind: 1.0,
            sway_amp: (sprite_h * 0.016).clamp(1.2, 2.0) * calm,
            sway_freq: 0.78,
            foot_radius: (sprite_w * 0.20).clamp(6.0, 14.0),
            emissive: false,
        },
        PropKind::Acacia => PropLook {
            sway_kind: 1.0,
            sway_amp: (sprite_h * 0.034).clamp(2.6, 4.4) * calm,
            sway_freq: 1.22,
            foot_radius: (sprite_w * 0.20).clamp(6.0, 14.0),
            emissive: false,
        },
        PropKind::JungleTree => PropLook {
            sway_kind: 1.0,
            sway_amp: (sprite_h * 0.026).clamp(2.2, 3.6) * calm,
            sway_freq: 1.05,
            foot_radius: (sprite_w * 0.20).clamp(6.0, 14.0),
            emissive: false,
        },
        PropKind::DeadTree => PropLook {
            sway_kind: 1.0,
            sway_amp: (sprite_h * 0.016).clamp(1.2, 2.2) * calm,
            sway_freq: 0.88,
            foot_radius: (sprite_w * 0.20).clamp(5.0, 12.0),
            emissive: false,
        },
        PropKind::Bush => PropLook {
            sway_kind: 2.0,
            sway_amp: (sprite_w * 0.055).clamp(1.6, 2.4),
            sway_freq: 1.00,
            foot_radius: (sprite_w * 0.22).clamp(4.0, 8.0),
            emissive: false,
        },
        PropKind::FlowerClump => PropLook {
            sway_kind: 2.0,
            sway_amp: 2.0,
            sway_freq: 1.10,
            foot_radius: 6.0,
            emissive: false,
        },
        PropKind::GrassTuft => PropLook {
            sway_kind: 2.0,
            sway_amp: (sprite_w * 0.07).clamp(1.8, 2.6),
            sway_freq: 1.20,
            foot_radius: 6.0,
            emissive: false,
        },
        PropKind::Reeds => PropLook {
            sway_kind: 2.0,
            sway_amp: (sprite_w * 0.07).clamp(2.0, 2.8),
            sway_freq: 0.92,
            foot_radius: 7.0,
            emissive: false,
        },
        PropKind::Cactus => PropLook {
            sway_kind: 2.0,
            sway_amp: 0.9,
            sway_freq: 0.70,
            foot_radius: (sprite_w * 0.22).clamp(4.0, 8.0),
            emissive: false,
        },
        PropKind::Glowcap => PropLook {
            sway_kind: 3.0,
            sway_amp: 0.0,
            sway_freq: 1.0,
            foot_radius: 7.0,
            emissive: true,
        },
        PropKind::Rock => PropLook {
            sway_kind: 0.0,
            sway_amp: 0.0,
            sway_freq: 1.0,
            // Wide, shallow contact pad under the stone's base: covers ~60 % of the sprite
            // width so the sun-facing underside still sits on a soft dithered AO once the
            // baked contact band is gone and the cast shadow swings away.
            foot_radius: (sprite_w * 0.42).clamp(5.0, 26.0),
            emissive: false,
        },
    }
}

/// xorshift-free deterministic 0..1 phase from the prop's world footprint.
fn prop_phase(base_x: f32, base_screen_y: f32) -> f32 {
    let n = base_x * 12.9898 + base_screen_y * 78.233;
    (n.sin() * 43758.5453).fract().abs()
}

/// World size of a sprite-shadow emitter quad. The shadow can reach `|s_x| <= 1.35` and
/// `|s_y| <= 1.25` body-heights from the foot (see `sprite_shadow.wesl`), the quad must
/// cover the sprite itself above the foot, and the 44 px margin absorbs the explorer's
/// ~12 px jump/fall hover shift of the cast shadow.
pub fn shadow_quad_size(sprite_w: f32, sprite_h: f32) -> (f32, f32) {
    // Covers the full tanh-saturated cast-shadow reach (|v.x| <= 1.25, |v.y| <= 1.05 body
    // heights) on all sides around the foot-centered emitter plus jump hover margin so tall
    // trees never clip at morning/sunset angles.
    (sprite_w + sprite_h * 2.55 + 28.0, sprite_h * 2.15 + 28.0)
}

// ============================================================================
// Components, resources & spawn helper
// ============================================================================

/// Per-prop data the FX systems need to keep the sway and shadow materials in sync.
#[derive(Component)]
pub struct PropFx {
    pub foot_x: f32,
    /// Projected base row in screen px (y down). FX/lighting only — the y-sort key is
    /// `PropSortY`, which carries the implied view depth (`world_y + ground_z`).
    pub foot_screen_y: f32,
    /// World Y (DOWN) of the sprite's base point — the vertical billboard plane used by
    /// the fragment shader's per-pixel terrain occlusion depth test.
    pub base_world_y: f32,
    /// Ground elevation at the base point (`sort_depth − base_world_y`); rows below the
    /// feet (baked ground-shadow rows) clamp to this instead of sinking into the terrain.
    pub base_ground_z: f32,
    pub sway_kind: f32,
    pub sway_amp: f32,
    pub sway_freq: f32,
    pub phase: f32,
    pub sprite_w: f32,
    pub sprite_h: f32,
    pub quad_w: f32,
    pub quad_h: f32,
    pub base_offset_y: f32,
    pub foot_radius: f32,
    pub emissive: bool,
    /// `0` = normal/back layer, `1` = front crown layer of a two-layer tree.
    pub layer: f32,
    /// Front-layer cut row from the sprite top (px, along the canopy tier groove); `0` on
    /// back layers.
    pub split_y: f32,
    /// Wave phase of the front-layer cut edge (deterministic per sprite size).
    pub wave_phase: f32,
    /// Baked ground-shadow rows at the sprite bottom (front layers never draw them).
    pub ground_rows: f32,
    /// Stone-ramp swatches (linear RGB) for the baked rock shading path.
    pub rock_ramp: [Vec4; 8],
    /// Number of valid swatches in `rock_ramp`; `0` selects the analytic fallback shading.
    pub rock_ramp_len: f32,
    pub foliage_mat: Handle<FoliageMaterial>,
    /// `None` on front crown layers: only the back layer owns the shadow/reflection emitters.
    pub shadow_mat: Option<Handle<SpriteShadowMaterial>>,
    pub refl_mat: Option<Handle<SpriteReflectionMaterial>>,
    /// Shadow-emitter entity on the offscreen mask layer (hidden while the prop's base is
    /// hidden behind terrain so a buried prop casts no shadow onto the mountain in front).
    pub shadow_entity: Option<Entity>,
    /// Shadow emission mode handed to `sprite_shadow.wesl` as `anchor_info.w`:
    /// `1` = visible-sprite silhouette (alpha cutoff 0.85) + central contact ellipse,
    /// `2` = rock cast mask (alpha IS coverage: opaque shell + soft partial fill) + contact,
    /// `3` = rock cast mask without the central contact ellipse (split-foot rock, e.g. arch).
    pub shadow_mode: f32,
    /// Planar mirror reflection emitter entity on `REFLECTION_LAYER`.
    pub refl_entity: Option<Entity>,
    /// Last uniforms pushed to the material assets. `sync_prop_shaders` skips
    /// `Assets::get_mut` when the packed uniforms are unchanged, so idle/offscreen props
    /// don't trigger asset-modified events and render-world re-prepares every frame.
    last_foliage: FoliageUniforms,
    last_shadow: SpriteShadowUniforms,
    last_refl: SpriteReflectionUniforms,
}

/// Front crown layer of a two-layer tree: the visible quad of the same sprite that only
/// keeps pixels below a wavy cut row through a dark canopy tier groove, so the upper crown
/// leads and the lower boughs trail behind it (see `foliage_sway.wesl`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrontCrown {
    /// Sprite-space cut row from the sprite top (px).
    pub split_y: f32,
    /// Wave phase so the cut edge ripples organically instead of running dead straight.
    pub wave_phase: f32,
}

impl FrontCrown {
    pub fn new(split_y: f32, sprite_w: f32, sprite_h: f32) -> Self {
        Self {
            split_y,
            wave_phase: (sprite_w * 0.37 + sprite_h * 0.11) % std::f32::consts::TAU,
        }
    }
}

/// Baked rock shading handed to [`spawn_prop_fx`]: the data texture (normal xy, ridge /
/// cavity bias, tone code) and the sprite's authored stone ramp. Non-rocks pass a 1×1
/// neutral texture with `ramp_len == 0`.
#[derive(Clone)]
pub struct RockShadeInput {
    pub data_tex: Handle<Image>,
    pub ramp: [Vec4; 8],
    pub ramp_len: f32,
}

/// Front crown layers sway at 62 % of the back crown's amplitude (the full phase lag lives
/// in `foliage_sway.wesl` so the back layer stays in lockstep with the shadow and reflection).
const FRONT_CROWN_AMP: f32 = 0.62;
/// Front crown sorts a hair above its back layer (same y-sort key + this epsilon).
const FRONT_LAYER_SORT_EPS: f32 = 0.08;

#[derive(Resource)]
pub struct FxQuadMesh(pub Handle<Mesh>);

/// Material asset handles the terrain runtime needs when spawning props.
#[derive(SystemParam)]
pub struct PropFxRig<'w> {
    pub mesh: Res<'w, FxQuadMesh>,
    pub foliage_mats: ResMut<'w, Assets<FoliageMaterial>>,
    pub shadow_mats: ResMut<'w, Assets<SpriteShadowMaterial>>,
    pub refl_mats: ResMut<'w, Assets<SpriteReflectionMaterial>>,
    /// Per-tile relief data cache fed by `load_tile` for the terrain relief overlay.
    pub relief: ResMut<'w, super::relief::TerrainRelief>,
}

/// The sprite image + geometry of one prop, shared by the visible sway quad and its shadow
/// emitter. Spawns both as children of the tile entity.
#[allow(clippy::too_many_arguments)]
pub fn spawn_prop_fx(
    parent: &mut ChildSpawnerCommands,
    rig: &mut PropFxRig,
    texture: Handle<Image>,
    shadow_texture: Handle<Image>,
    shadow_mode: f32,
    kind: PropKind,
    sprite_w: f32,
    sprite_h: f32,
    base_offset_y: f32,
    base_x: f32,
    base_screen_y: f32,
    sort_depth: f32,
    base_world_y: f32,
    tile_cx: f32,
    tile_cy: f32,
    front_crown: Option<FrontCrown>,
    rock_shade: RockShadeInput,
) {
    let look = prop_look(kind, sprite_w, sprite_h);
    let swaying = look.sway_kind > 0.5 && look.sway_kind < 2.5;
    let pad_x = if swaying { 10.0 } else { 2.0 };
    let pad_top = if swaying { 4.0 } else { 2.0 };
    let qw = sprite_w + pad_x * 2.0;
    let qh = sprite_h + pad_top;
    // Baked ground-shadow rows (and, for in-water rocks, the translucent submerged band +
    // foam below the waterline) hang below the sprite's base line; the visible quad includes
    // them, the shadow emitter ignores them (its own contact AO handles grounding). The base
    // line must land exactly on the transform, so allow the full offset (up to 60% of the
    // sprite height) instead of clamping it short and floating the sprite.
    let foot_offset = base_offset_y.min(sprite_h * 0.6);
    let (sqw, sqh) = shadow_quad_size(sprite_w, sprite_h);
    let phase = prop_phase(base_x, base_screen_y);

    let foliage_mat = rig.foliage_mats.add(FoliageMaterial {
        uniforms: FoliageUniforms::default(),
        sprite_tex: texture.clone(),
        occlusion_tex: rig.relief.view_tex().unwrap_or_default(),
        rock_data_tex: rock_shade.data_tex.clone(),
    });
    let shadow_mat = rig.shadow_mats.add(SpriteShadowMaterial {
        uniforms: SpriteShadowUniforms::default(),
        sprite_tex: shadow_texture,
    });
    let refl_mat = rig.refl_mats.add(SpriteReflectionMaterial {
        uniforms: SpriteReflectionUniforms::default(),
        sprite_tex: texture.clone(),
    });

    let dx = base_x - tile_cx;
    // Tile centre in screen rows is `tile_cy`; child Y is world-up (screen rows inverted).
    let visible_dy = tile_cy - base_screen_y + qh * 0.5 - foot_offset;
    let shadow_dy = tile_cy - base_screen_y;
    let body_h = (sprite_h - foot_offset).max(1.0);
    let ref_h = body_h * REFL_SCALE_Y;
    let refl_dy = tile_cy - base_screen_y - ref_h * 0.5;
    let base_ground_z = sort_depth - base_world_y;

    // Shadow emitter on its own render layer (rendered into the offscreen union mask).
    let shadow_entity = parent
        .spawn((
            PropShadowEmitter,
            Mesh2d(rig.mesh.0.clone()),
            MeshMaterial2d(shadow_mat.clone()),
            Transform::from_xyz(dx, shadow_dy, 0.0).with_scale(Vec3::new(sqw, sqh, 1.0)),
            RenderLayers::layer(SHADOW_LAYER),
            Visibility::Visible,
        ))
        .id();

    // Vertically mirrored reflection emitter on `REFLECTION_LAYER` (sampled only by water).
    let refl_entity = parent
        .spawn((
            PropReflectionEmitter,
            Mesh2d(rig.mesh.0.clone()),
            MeshMaterial2d(refl_mat.clone()),
            Transform::from_xyz(dx, refl_dy, ((sort_depth - tile_cy) * 1e-3 + 0.5).clamp(0.0, 0.99))
                .with_scale(Vec3::new(qw, ref_h, 1.0)),
            RenderLayers::layer(REFLECTION_LAYER),
            Visibility::Visible,
        ))
        .id();

    parent.spawn((
        PropSprite,
        PropSortY(sort_depth),
        PropFx {
            foot_x: base_x,
            foot_screen_y: base_screen_y,
            base_world_y,
            base_ground_z,
            sway_kind: look.sway_kind,
            sway_amp: look.sway_amp,
            sway_freq: look.sway_freq,
            phase,
            sprite_w,
            sprite_h,
            quad_w: qw,
            quad_h: qh,
            base_offset_y,
            foot_radius: look.foot_radius,
            emissive: look.emissive,
            layer: 0.0,
            split_y: 0.0,
            wave_phase: 0.0,
            ground_rows: base_offset_y,
            rock_ramp: rock_shade.ramp,
            rock_ramp_len: rock_shade.ramp_len,
            foliage_mat: foliage_mat.clone(),
            shadow_mat: Some(shadow_mat.clone()),
            refl_mat: Some(refl_mat.clone()),
            shadow_entity: Some(shadow_entity),
            shadow_mode,
            refl_entity: Some(refl_entity),
            last_foliage: FoliageUniforms::default(),
            last_shadow: SpriteShadowUniforms::default(),
            last_refl: SpriteReflectionUniforms::default(),
        },
        Mesh2d(rig.mesh.0.clone()),
        MeshMaterial2d(foliage_mat),
        Transform::from_xyz(dx, visible_dy, PROP_Z_INITIAL).with_scale(Vec3::new(qw, qh, 1.0)),
    ));

    // Two-layer tree crown: a front quad on the same texture that only draws the lower
    // boughs below a wavy tier-groove cut row, with a calmer, lagging sway. It has no
    // shadow/reflection emitters of its own (the back layer's full silhouette owns those).
    if let Some(fc) = front_crown {
        let front_mat = rig.foliage_mats.add(FoliageMaterial {
            uniforms: FoliageUniforms::default(),
            sprite_tex: texture,
            occlusion_tex: rig.relief.view_tex().unwrap_or_default(),
            rock_data_tex: rock_shade.data_tex,
        });
        parent.spawn((
            PropSprite,
            PropSortY(sort_depth + FRONT_LAYER_SORT_EPS),
            PropFx {
                foot_x: base_x,
                foot_screen_y: base_screen_y,
                base_world_y,
                base_ground_z,
                sway_kind: look.sway_kind,
                sway_amp: look.sway_amp * FRONT_CROWN_AMP,
                sway_freq: look.sway_freq,
                phase,
                sprite_w,
                sprite_h,
                quad_w: qw,
                quad_h: qh,
                base_offset_y,
                foot_radius: look.foot_radius,
                emissive: false,
                layer: 1.0,
                split_y: fc.split_y,
                wave_phase: fc.wave_phase,
                ground_rows: base_offset_y,
                rock_ramp: [Vec4::ZERO; 8],
                rock_ramp_len: 0.0,
                foliage_mat: front_mat.clone(),
                shadow_mat: None,
                refl_mat: None,
                shadow_entity: None,
                shadow_mode: 0.0,
                refl_entity: None,
                last_foliage: FoliageUniforms::default(),
                last_shadow: SpriteShadowUniforms::default(),
                last_refl: SpriteReflectionUniforms::default(),
            },
            Mesh2d(rig.mesh.0.clone()),
            MeshMaterial2d(front_mat),
            Transform::from_xyz(dx, visible_dy, PROP_Z_INITIAL).with_scale(Vec3::new(qw, qh, 1.0)),
        ));
    }
}

#[derive(Component)]
struct ShadowCamera;

#[derive(Component)]
struct ReflectionCamera;

#[derive(Component)]
struct ShadowCompositeQuad;

#[derive(Component)]
pub(super) struct PlayerShadowEmitter;

#[derive(Component)]
pub(super) struct PlayerReflectionEmitter;

/// Shadow emitter of a visible prop / ground-life sprite (toggled off while its base is
/// hidden behind nearer terrain).
#[derive(Component)]
pub struct PropShadowEmitter;

/// Planar reflection emitter of a visible prop / ground-life sprite (rendered on
/// `REFLECTION_LAYER` and sampled by the open-world water shader).
#[derive(Component)]
pub struct PropReflectionEmitter;

#[derive(Component)]
struct AtmosphereShadeQuad;

#[derive(Component)]
struct AtmosphereAddQuad;

#[derive(Resource)]
pub struct TerrainFxState {
    initialized: bool,
    mask_tex: Option<Handle<Image>>,
    mask_dims: (u32, u32),
    refl_tex: Option<Handle<Image>>,
    refl_dims: (u32, u32),
    composite_mat: Option<Handle<ShadowCompositeMaterial>>,
    shade_mat: Option<Handle<AtmosphereShadeMaterial>>,
    add_mat: Option<Handle<AtmosphereAddMaterial>>,
}

impl Default for TerrainFxState {
    fn default() -> Self {
        Self {
            initialized: false,
            mask_tex: None,
            mask_dims: (0, 0),
            refl_tex: None,
            refl_dims: (0, 0),
            composite_mat: None,
            shade_mat: None,
            add_mat: None,
        }
    }
}

impl TerrainFxState {
    pub fn is_ready(&self) -> bool {
        self.initialized
    }

    /// Current offscreen shadow mask dimensions (0×0 before first init / in tests).
    pub fn mask_dims(&self) -> (u32, u32) {
        self.mask_dims
    }

    /// Live offscreen planar sprite-reflection target (`REFLECTION_LAYER`), bound into the
    /// open-world water shader so rocks, trees, reeds and the explorer mirror on water.
    pub fn refl_tex(&self) -> Option<Handle<Image>> {
        self.refl_tex.clone()
    }
}

// ============================================================================
// Plugin
// ============================================================================

/// Adds the terrain shader FX (foliage sway, dynamic sprite shadows, atmosphere, bloom) to
/// the smooth-terrain game.
pub struct TerrainShaderPlugin;

impl Plugin for TerrainShaderPlugin {
    fn build(&self, app: &mut App) {
        // Headless tests only register the assets they need; make sure the FX systems can
        // always create their unit quad / render-target images (never re-init existing ones).
        if !app.world().contains_resource::<Assets<Mesh>>() {
            app.init_asset::<Mesh>();
        }
        if !app.world().contains_resource::<Assets<Image>>() {
            app.init_asset::<Image>();
        }
        let quad = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Rectangle::new(1.0, 1.0));
        app.insert_resource(FxQuadMesh(quad));

        register_embedded_shaders(app);
        // The lab plugin registers the same five material plugins; guard so an app adding
        // both plugins doesn't panic on duplicate plugin insertion.
        if !app.is_plugin_added::<Material2dPlugin<FoliageMaterial>>() {
            app.add_plugins(Material2dPlugin::<FoliageMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<SpriteShadowMaterial>>() {
            app.add_plugins(Material2dPlugin::<SpriteShadowMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<SpriteReflectionMaterial>>() {
            app.add_plugins(Material2dPlugin::<SpriteReflectionMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<ShadowCompositeMaterial>>() {
            app.add_plugins(Material2dPlugin::<ShadowCompositeMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<CloudShadowMaterial>>() {
            app.add_plugins(Material2dPlugin::<CloudShadowMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<AtmosphereShadeMaterial>>() {
            app.add_plugins(Material2dPlugin::<AtmosphereShadeMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<AtmosphereAddMaterial>>() {
            app.add_plugins(Material2dPlugin::<AtmosphereAddMaterial>::default());
        }
        app.init_resource::<TerrainFxConfig>()
        .init_resource::<TerrainFxState>()
        .init_resource::<SkyState>()
        .add_systems(Update, fx_hotkeys.in_set(SmoothSet::Input))
        .add_systems(
            Update,
            (
                ensure_fx_scene,
                sync_prop_shaders,
                sync_reflection_emitters,
                sync_shadow_view,
                sync_reflection_view,
                sync_atmosphere_fx,
                sync_camera_bloom,
            )
                .chain()
                .after(SmoothSet::Sync),
        );
    }
}

// ============================================================================
// View metrics & images
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub(super) struct ViewMetrics {
    /// Visible world size at the current smoothed zoom (world px).
    pub(super) vis_w: f32,
    pub(super) vis_h: f32,
    /// Coverage world size at `cover_zoom` (grows immediately on zoom-out, shrinks after
    /// a zoom-in settles, matching the water overlay).
    pub(super) cover_w: f32,
    pub(super) cover_h: f32,
}

pub(super) fn view_metrics(
    window_q: &Query<&Window, With<PrimaryWindow>>,
    rig: &CameraRig,
) -> ViewMetrics {
    let aspect = window_q
        .single()
        .ok()
        .map(|w| w.width() / w.height().max(1.0))
        .filter(|a| a.is_finite() && *a > 0.2)
        .unwrap_or(VIEW_W as f32 / VIEW_H as f32);
    let zoom = rig.smoothed_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
    let cover = rig.coverage_zoom();
    let vis_h = VIEW_HEIGHT / zoom;
    let vis_w = vis_h * aspect;
    let cover_h = VIEW_HEIGHT / cover;
    // The shadow mask target / composite cover at least a 1:1 aspect (like the water
    // overlay), while the atmosphere overlays use the true viewport even in portrait.
    let cover_w = cover_h * aspect.max(1.0);
    ViewMetrics {
        vis_w,
        vis_h,
        cover_w,
        cover_h,
    }
}

/// Offscreen shadow-mask resolution in pixels (1 texel ≈ 1 world px, capped at 1024).
pub(super) fn shadow_target_dims(cover_w: f32, cover_h: f32) -> (u32, u32) {
    const MAX_SIDE: f32 = 1024.0;
    let mut w = cover_w.ceil().max(16.0);
    let mut h = cover_h.ceil().max(16.0);
    let longest = w.max(h);
    if longest > MAX_SIDE {
        let s = MAX_SIDE / longest;
        w = (w * s).ceil().max(16.0);
        h = (h * s).ceil().max(16.0);
    }
    (w as u32, h as u32)
}

fn make_shadow_mask_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8Unorm, None);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("terrain_shadow_mask_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    image
}

fn make_reflection_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8UnormSrgb, None);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("terrain_reflection_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    image
}

/// 1×1 placeholder for the shader's cloud-shadow binding (the terrain game has no cloud
/// shadow map yet; `cloud_mode` stays 0 so the sample is never used for occlusion).
fn dummy_cloud_image() -> Image {
    Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0, 0, 0, 0],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

// ============================================================================
// Systems
// ============================================================================

fn fx_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut cfg: ResMut<TerrainFxConfig>,
    prompt: Option<Res<super::runtime::SeedPrompt>>,
) {
    // The in-game seed prompt swallows gameplay keys while open.
    if prompt.as_deref().is_some_and(|p| p.open) {
        return;
    }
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
}

/// Lazily spawns the FX scene once the game camera exists: offscreen shadow camera + mask
/// texture, Multiply composite quad, the explorer's shadow emitter and both atmosphere
/// passes.
#[allow(clippy::too_many_arguments)]
fn ensure_fx_scene(
    mut commands: Commands,
    mut state: ResMut<TerrainFxState>,
    rig: Res<CameraRig>,
    quad: Res<FxQuadMesh>,
    cam_q: Query<(&Transform, &Projection), With<SmoothCamera>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut shadow_mats: ResMut<Assets<SpriteShadowMaterial>>,
    mut refl_mats: ResMut<Assets<SpriteReflectionMaterial>>,
    mut comp_mats: ResMut<Assets<ShadowCompositeMaterial>>,
    mut shade_mats: ResMut<Assets<AtmosphereShadeMaterial>>,
    mut add_mats: ResMut<Assets<AtmosphereAddMaterial>>,
    world_water: Option<Res<super::water_world::WorldWater>>,
) {
    if state.initialized {
        return;
    }
    let Ok((cam_tf, cam_proj)) = cam_q.single() else {
        return;
    };
    let m = view_metrics(&window_q, &rig);
    let (tw, th) = shadow_target_dims(m.cover_w, m.cover_h);
    let target_aspect = tw as f32 / th.max(1) as f32;
    let mask = images.add(make_shadow_mask_image(tw, th));
    state.mask_tex = Some(mask.clone());
    state.mask_dims = (tw, th);

    // 1. Offscreen union-mask camera (mirrors the game camera, renders only the shadow layer).
    // Spawned with the camera's current transform/projection so even the very first frame lines up.
    commands.spawn((
        ShadowCamera,
        Camera2d,
        Camera {
            order: -5,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(mask.clone()),
        RenderLayers::layer(SHADOW_LAYER),
        Msaa::Off,
        *cam_tf,
        cam_proj.clone(),
    ));

    // 2. Single-pass Multiply composite, placed above ground/water/life, below props/particles.
    let comp = comp_mats.add(ShadowCompositeMaterial {
        uniforms: ShadowCompositeUniforms::default(),
        shadow_mask_tex: mask.clone(),
        relief_mask_tex: mask.clone(),
    });
    commands.spawn((
        ShadowCompositeQuad,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(comp.clone()),
        Transform::from_xyz(cam_tf.translation.x, cam_tf.translation.y, SHADOW_COMPOSITE_Z)
            .with_scale(Vec3::new(
                (m.vis_h * target_aspect).max(1.0),
                m.vis_h.max(1.0),
                1.0,
            )),
    ));
    state.composite_mat = Some(comp);

    // 3. Live explorer shadow emitter on the shadow layer.
    let player_mat = shadow_mats.add(SpriteShadowMaterial::default_with_empty());
    let sw = PLAYER_W as f32;
    let sh = PLAYER_H as f32;
    let (sqw, sqh) = shadow_quad_size(sw, sh);
    commands.spawn((
        PlayerShadowEmitter,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(player_mat.clone()),
        Transform::from_xyz(cam_tf.translation.x, cam_tf.translation.y, 0.0)
            .with_scale(Vec3::new(sqw, sqh, 1.0)),
        RenderLayers::layer(SHADOW_LAYER),
        Visibility::Visible,
    ));
    // 3b. Offscreen planar reflection camera & target matching `WorldWater`'s exact view rect
    // so `water_pixel.wesl` can sample `refl_tex` directly with `in.uv` (1:1 world-pixel lock).
    let (rw, rh) = world_water
        .as_deref()
        .map(|w| {
            let (vw, vh) = w.view_size();
            (vw as u32, vh as u32)
        })
        .unwrap_or((tw, th));
    let (rw, rh) = (rw.max(16), rh.max(16));
    let refl_img = images.add(make_reflection_image(rw, rh));
    state.refl_tex = Some(refl_img.clone());
    state.refl_dims = (rw, rh);
    commands.spawn((
        ReflectionCamera,
        Camera2d,
        Camera {
            order: -4,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        RenderTarget::from(refl_img),
        RenderLayers::layer(REFLECTION_LAYER),
        Msaa::Off,
        Transform::from_xyz(rig.snapped.0, -rig.snapped.1, 100.0),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: rw as f32,
                height: rh as f32,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));

    // 3c. Live explorer reflection emitter on `REFLECTION_LAYER`.
    let player_refl_mat = refl_mats.add(SpriteReflectionMaterial::default_with_empty());
    let pref_h = sh * REFL_SCALE_Y;
    commands.spawn((
        PlayerReflectionEmitter,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(player_refl_mat),
        Transform::from_xyz(cam_tf.translation.x, cam_tf.translation.y - pref_h * 0.5, 0.99)
            .with_scale(Vec3::new(sw, pref_h, 1.0)),
        RenderLayers::layer(REFLECTION_LAYER),
        Visibility::Visible,
    ));

    // 4. Atmosphere shade + additive HDR light passes above every world sprite (below HUD).
    let cloud = images.add(dummy_cloud_image());
    let shade = shade_mats.add(AtmosphereShadeMaterial {
        uniforms: AtmosphereUniforms::default(),
        cloud_shadow_tex: cloud.clone(),
    });
    let atmos_scale = Vec3::new(m.vis_w.max(1.0), m.vis_h.max(1.0), 1.0);
    commands.spawn((
        AtmosphereShadeQuad,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(shade.clone()),
        Transform::from_xyz(cam_tf.translation.x, cam_tf.translation.y, ATMOSPHERE_Z)
            .with_scale(atmos_scale),
    ));
    state.shade_mat = Some(shade);

    let add = add_mats.add(AtmosphereAddMaterial {
        uniforms: AtmosphereUniforms::default(),
        cloud_shadow_tex: cloud,
    });
    commands.spawn((
        AtmosphereAddQuad,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(add.clone()),
        Transform::from_xyz(
            cam_tf.translation.x,
            cam_tf.translation.y,
            ATMOSPHERE_Z + 0.5,
        )
        .with_scale(atmos_scale),
    ));
    state.add_mat = Some(add);

    state.initialized = true;
}

/// Keeps every on-screen prop's foliage/sway material and its shadow emitter material in
/// sync with time, wind, the explorer's position and the `SkyState` light. Also moves the
/// live player shadow emitter and feeds it the current animation frame.
///
/// Materials are only rewritten when their packed uniforms actually change, so unchanged
/// props don't trigger asset-modified events / render-world re-prepares every frame. Props
/// outside the visible view + one tile margin skip updates until they scroll in, and in
/// Pixel/Off sway modes the shader clock steps at the same 10 Hz the pixel sway uses
/// (Smooth mode keeps a continuous clock).
#[allow(clippy::too_many_arguments)]
fn sync_prop_shaders(
    time: Res<Time>,
    cfg: Res<TerrainFxConfig>,
    sky: Res<SkyState>,
    rig: Res<CameraRig>,
    explorer: Res<Explorer>,
    world: Res<SmoothWorld>,
    relief: Res<super::relief::TerrainRelief>,
    fire_lights: Option<Res<super::fire::FireLights>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut prop_q: Query<&mut PropFx>,
    player_spr_q: Query<&Sprite, With<PlayerSprite>>,
    mut emitter_q: Query<
        (
            &mut Transform,
            &MeshMaterial2d<SpriteShadowMaterial>,
            &mut Visibility,
        ),
        (With<PlayerShadowEmitter>, Without<PropShadowEmitter>),
    >,
    mut shadow_vis_q: Query<
        &mut Visibility,
        (With<PropShadowEmitter>, Without<PlayerShadowEmitter>),
    >,
    mut foliage_mats: ResMut<Assets<FoliageMaterial>>,
    mut shadow_mats: ResMut<Assets<SpriteShadowMaterial>>,
    state: Res<TerrainFxState>,
) {
    if !state.initialized {
        return;
    }
    let active = cfg.all_fx;
    let sway_mode = cfg.sway_mode_effective();
    let shadow_mode = cfg.shadow_mode_effective();
    let bloom_boost = cfg.bloom_boost();
    let rim_on = if active && cfg.rim_light { 1.0 } else { 0.0 };
    let point_on = if active && cfg.point_lights { 1.0 } else { 0.0 };

    // Pixel-stepped clock for Pixel/Off sway modes (matches the WESL's own 10 Hz step);
    // Smooth mode keeps the continuous clock. All FX off freezes the clock entirely.
    let t_raw = time.elapsed_secs();
    let t = if !active {
        0.0
    } else if sway_mode < 1.5 {
        (t_raw * 10.0).floor() / 10.0
    } else {
        t_raw
    };

    let light = sky.light_dir();
    let lstr = sky.light_strength();
    let day = sky.day_factor();
    let tw = sky.twilight_factor();
    let night = sky.night_factor();
    let wind_gust = 0.65 + 0.35 * (t * 0.45).sin();
    let pulse = 0.86 + 0.14 * (t * 2.8).sin();

    // Mood-tinted shadow color (rich slate-blue day, mauve-indigo dusk, midnight night).
    let sh_col = Vec3::new(0.07, 0.11, 0.22) * day
        + Vec3::new(0.14, 0.08, 0.18) * tw
        + Vec3::new(0.03, 0.05, 0.14) * night;

    // Explorer ground position in the same pixel-snapped view coordinates as `sync_visuals`.
    let (gx, gy, lift) = explorer.ground_pose();
    let gz = world.terrain.height_at(gx, gy);
    let ground_screen_y = gy - gz;
    let cam_x = rig.snapped.0;
    let cam_y = rig.snapped.1;
    let px_x = cam_x + (gx - cam_x).round();
    let px_ground_sy = cam_y + (ground_screen_y - cam_y).round();

    // Props outside the visible view + one-tile margin are (pre)fetched but not drawn; leave
    // their materials untouched until they scroll in.
    let m = view_metrics(&window_q, &rig);
    let margin = 256.0_f32;
    let left = cam_x - m.vis_w * 0.5 - margin;
    let right = cam_x + m.vis_w * 0.5 + margin;
    let top = cam_y - m.vis_h * 0.5 - margin;
    let bottom = cam_y + m.vis_h * 0.5 + margin;

    // Local point-light sources for prop bounce: glowcap caps (cool cyan) and campfires
    // (warm orange). Glowcap caps are measured from the image bottom (`base + base_offset_y`)
    // so they match the WESL's image-bottom local coordinates; fire samples carry their
    // projected flame-centre row and the live flicker × weather damp in `strength`.
    #[derive(Clone, Copy)]
    struct PropBounceLight {
        x: f32,
        y: f32,
        warm: bool,
        boost: f32,
    }
    let mut bounce_lights: Vec<PropBounceLight> = Vec::new();
    for prop in prop_q.iter() {
        if prop.emissive {
            bounce_lights.push(PropBounceLight {
                x: prop.foot_x,
                y: prop.foot_screen_y + prop.base_offset_y - prop.sprite_h * 0.55,
                warm: false,
                boost: 1.0,
            });
        }
    }
    if let Some(fire) = fire_lights.as_deref() {
        for sample in fire.samples.iter().take(fire.count.min(fire.samples.len())) {
            if sample.strength > 0.001 {
                bounce_lights.push(PropBounceLight {
                    x: sample.world_x,
                    y: sample.flame_screen_y,
                    warm: true,
                    boost: sample.strength,
                });
            }
        }
    }

    // Terrain occlusion: every prop depth-tests against the same view-space elevation map
    // that hides the explorer behind mountains / cliffs.
    let occlusion_view = relief.view_rect();
    let occluder_enabled = if relief.view_tex().is_some() { 1.0 } else { 0.0 };

    for mut prop in &mut prop_q {
        if prop.foot_x < left
            || prop.foot_x > right
            || prop.foot_screen_y < top
            || prop.foot_screen_y > bottom
        {
            continue;
        }
        let mut p_dx = 0.0;
        let mut p_dy = 0.0;
        let mut p_rad = 0.0;
        let mut p_int = 0.0;
        let mut p_warm = false;
        if point_on > 0.5 && !bounce_lights.is_empty() {
            let nearest = bounce_lights
                .iter()
                .min_by(|a, b| {
                    let da = (a.x - prop.foot_x).powi(2) + (a.y - prop.foot_screen_y).powi(2);
                    let db = (b.x - prop.foot_x).powi(2) + (b.y - prop.foot_screen_y).powi(2);
                    da.total_cmp(&db)
                })
                .copied();
            if let Some(light) = nearest {
                let dx = light.x - prop.foot_x;
                let dy = prop.foot_screen_y - light.y;
                if dx * dx + dy * dy < 92.0 * 92.0 {
                    p_dx = dx;
                    // WESL local y is up from the sprite image's bottom row (base + shadow rows).
                    p_dy = prop.foot_screen_y + prop.base_offset_y - light.y;
                    p_rad = 88.0;
                    p_int = if light.warm {
                        (0.48 + 0.42 * night) * light.boost
                    } else {
                        (0.38 + 0.44 * night) * pulse
                    };
                    p_warm = light.warm;
                }
            }
        }

        // Player parting only applies to bush/grass kinds, only while sway is enabled, and
        // stays zero outside the push radius so uniforms don't change as the explorer walks by.
        let player_push = if sway_mode > 0.5 && prop.sway_kind > 1.5 && prop.sway_kind < 2.5 {
            let dx = px_x - prop.foot_x;
            let dy = prop.foot_screen_y - px_ground_sy;
            if dx * dx + dy * dy < 22.0 * 22.0 {
                Vec4::new(dx, dy, 22.0, 6.5)
            } else {
                Vec4::ZERO
            }
        } else {
            Vec4::ZERO
        };

        let foliage = FoliageUniforms {
            time_and_wind: Vec4::new(t, cfg.effective_wind_strength(), wind_gust, sway_mode),
            sway_params: Vec4::new(prop.sway_amp, prop.sway_freq, prop.phase, prop.sway_kind),
            size_info: Vec4::new(prop.sprite_w, prop.sprite_h, prop.quad_w, prop.quad_h),
            player_push,
            light_dir: Vec4::new(light.x, light.y, light.z, lstr),
            fx_flags: Vec4::new(
                rim_on,
                if prop.emissive { bloom_boost } else { 0.0 },
                night,
                0.0,
            ),
            tint: Vec4::ONE,
            point_light: Vec4::new(p_dx, p_dy, p_rad, p_int),
            point_color: if p_warm {
                Vec4::new(1.00, 0.55, 0.24, 0.0)
            } else {
                Vec4::new(0.28, 0.86, 1.0, 0.0)
            },
            occlusion_view,
            occlusion_params: Vec4::new(
                prop.base_world_y,
                super::occlusion::TERRAIN_OCCLUSION_BIAS_PX,
                occluder_enabled,
                prop.base_ground_z,
            ),
            layer_info: Vec4::new(prop.layer, prop.split_y, prop.wave_phase, prop.ground_rows),
            rock_ramp: prop.rock_ramp,
            rock_info: Vec4::new(prop.rock_ramp_len, 0.0, 0.0, 0.0),
        };
        if prop.last_foliage != foliage {
            if let Some(mut m) = foliage_mats.get_mut(&prop.foliage_mat) {
                m.uniforms = foliage;
            }
            prop.last_foliage = foliage;
        }

        // Front crown layers have no shadow/reflection emitters of their own.
        if let (Some(shadow_mat), Some(shadow_entity)) = (&prop.shadow_mat, prop.shadow_entity) {
            let (sqw, sqh) = shadow_quad_size(prop.sprite_w, prop.sprite_h);
            let shadow = SpriteShadowUniforms {
                shadow_params: Vec4::new(shadow_mode, cfg.shadow_softness, 0.40 + 0.10 * day, 0.64),
                light_dir: Vec4::new(light.x, light.y, light.z, lstr),
                size_info: Vec4::new(prop.sprite_w, prop.sprite_h, sqw, sqh),
                anchor_info: Vec4::new(prop.base_offset_y, 0.0, 1.0, prop.shadow_mode),
                sway_info: Vec4::new(t, cfg.effective_wind_strength(), prop.sway_amp, prop.phase),
                sway_meta: Vec4::new(prop.sway_freq, prop.sway_kind, 0.85, sway_mode),
                shadow_color: Vec4::new(sh_col.x, sh_col.y, sh_col.z, prop.foot_radius),
            };
            if prop.last_shadow != shadow {
                if let Some(mut sm) = shadow_mats.get_mut(shadow_mat) {
                    sm.uniforms = shadow;
                }
                prop.last_shadow = shadow;
            }

            // A prop whose base is hidden behind nearer terrain sits behind the mountain: hide
            // its shadow emitter too, otherwise the offscreen shadow pass would paint its blob
            // over the mountain face in front.
            let prop_occluded = relief.occludes_screen(
                prop.foot_x,
                prop.foot_screen_y,
                prop.base_world_y - prop.foot_screen_y,
            );
            if let Ok(mut vis) = shadow_vis_q.get_mut(shadow_entity) {
                let want = if prop_occluded {
                    Visibility::Hidden
                } else {
                    Visibility::Visible
                };
                if *vis != want {
                    *vis = want;
                }
            }
        }
    }

    // Live projected shadow for the explorer's current frame (hover = jump/fall lift).
    // A grounded swimmer floats on the water: the water shader draws its scanline
    // reflection instead, so the cast-shadow emitter is parked off-screen while
    // swimming and restored on land / while wading.
    if let Ok((mut etf, emat, mut evis)) = emitter_q.single_mut() {
        // Hide the projected shadow emitter while the explorer's feet are behind nearer
        // terrain (the composite draws above every sprite, so its shadow would otherwise
        // land on the mountain that hides the explorer).
        let feet_occluded = relief.occludes_screen(px_x, px_ground_sy, gz);
        let want = if feet_occluded {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        if *evis != want {
            *evis = want;
        }
        etf.translation = if explorer.swimming {
            Vec3::new(px_x + 1.0e6, -px_ground_sy, 0.0)
        } else {
            Vec3::new(px_x, -px_ground_sy, 0.0)
        };
        if let Some(mut sm) = shadow_mats.get_mut(&emat.0) {
            if let Ok(spr) = player_spr_q.single()
                && sm.sprite_tex != spr.image
            {
                sm.sprite_tex = spr.image.clone();
            }
            let sw = PLAYER_W as f32;
            let sh = PLAYER_H as f32;
            let (sqw, sqh) = shadow_quad_size(sw, sh);
            sm.uniforms = SpriteShadowUniforms {
                shadow_params: Vec4::new(shadow_mode, cfg.shadow_softness, 0.44 + 0.10 * day, 0.64),
                light_dir: Vec4::new(light.x, light.y, light.z, lstr),
                size_info: Vec4::new(sw, sh, sqw, sqh),
                anchor_info: Vec4::new(0.0, lift, 1.0, 1.0),
                sway_info: Vec4::ZERO,
                // contact_ao_strength = 0.0 removes the circular contact ellipse under the feet.
                sway_meta: Vec4::new(0.0, 0.0, 0.0, 0.0),
                shadow_color: Vec4::new(sh_col.x, sh_col.y, sh_col.z, 7.0),
            };
        }
    }
}

/// Mirrors the main camera into the offscreen shadow camera, resizes the mask target with
/// zoom/aspect changes and updates the Multiply composite quad + material.
#[allow(clippy::too_many_arguments)]
fn sync_shadow_view(
    cfg: Res<TerrainFxConfig>,
    sky: Res<SkyState>,
    rig: Res<CameraRig>,
    relief: Option<Res<super::relief::TerrainRelief>>,
    relief_cfg: Option<Res<super::relief::ReliefConfig>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    main_cam_q: Query<(&Transform, &Projection), (With<SmoothCamera>, Without<ShadowCamera>)>,
    mut shadow_cam_q: Query<
        (&mut Transform, &mut Projection, &mut RenderTarget),
        With<ShadowCamera>,
    >,
    mut comp_tf_q: Query<
        &mut Transform,
        (
            With<ShadowCompositeQuad>,
            Without<SmoothCamera>,
            Without<ShadowCamera>,
        ),
    >,
    mut comp_mats: ResMut<Assets<ShadowCompositeMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<TerrainFxState>,
) {
    if !state.initialized {
        return;
    }
    let Ok((main_tf, main_proj)) = main_cam_q.single() else {
        return;
    };
    let m = view_metrics(&window_q, &rig);
    let (tw, th) = shadow_target_dims(m.cover_w, m.cover_h);

    if state.mask_dims != (tw, th) {
        let new_mask = images.add(make_shadow_mask_image(tw, th));
        if let Some(old) = state.mask_tex.replace(new_mask.clone()) {
            images.remove(old.id());
        }
        state.mask_dims = (tw, th);
        if let Ok((_, _, mut target)) = shadow_cam_q.single_mut() {
            *target = RenderTarget::from(new_mask.clone());
        }
        if let Some(mat_h) = &state.composite_mat
            && let Some(mut mat) = comp_mats.get_mut(mat_h)
        {
            mat.shadow_mask_tex = new_mask;
        }
    }

    // Same view transform + projection as the game camera (1 mask texel ≈ 1 world px).
    if let Ok((mut stf, mut sproj, _)) = shadow_cam_q.single_mut() {
        *stf = *main_tf;
        *sproj = main_proj.clone();
    }

    // The composite quad covers exactly the shadow camera's view rectangle.
    let target_aspect = tw as f32 / th.max(1) as f32;
    let quad_w = m.vis_h * target_aspect;
    let quad_h = m.vis_h;
    if let Ok(mut tf) = comp_tf_q.single_mut() {
        tf.translation = Vec3::new(main_tf.translation.x, main_tf.translation.y, SHADOW_COMPOSITE_Z);
        tf.scale = Vec3::new(quad_w.max(1.0), quad_h.max(1.0), 1.0);
    }

    let active = cfg.all_fx;
    let mode = cfg.shadow_mode_effective();
    let day = sky.day_factor();
    let tw_f = sky.twilight_factor();
    let night = sky.night_factor();
    let lstr = sky.light_strength();

    // Hue-shifted shadow tint authored in sRGB (keeps warm-umber #281c0d outlines intact
    // instead of turning them cold navy!), interpolated in sRGB, then converted ONCE to linear.
    let srgb_to_lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let w_sum = (day + tw_f + night).max(0.001);
    let k_srgb = (Vec3::new(0.42, 0.50, 0.76) * day
        + Vec3::new(0.40, 0.38, 0.68) * tw_f
        + Vec3::new(0.32, 0.38, 0.62) * night)
        / w_sum;
    let tint = Vec3::new(
        srgb_to_lin(k_srgb.x),
        srgb_to_lin(k_srgb.y),
        srgb_to_lin(k_srgb.z),
    );
    let opacity = ((0.74 * day + 0.62 * tw_f + 0.44 * night) / w_sum).clamp(0.36, 0.78);

    let cliff_enabled = relief_cfg.as_deref().is_some_and(|c| c.enabled)
        && relief.as_deref().is_some_and(|r| r.mask_tex().is_some());
    let relief_rect = relief
        .as_deref()
        .map(|r| {
            let (ox, oy) = r.view_origin();
            let (rw, rh) = r.view_dims();
            Vec4::new(ox as f32, oy as f32, rw as f32, rh as f32)
        })
        .unwrap_or(Vec4::ZERO);
    // Express softness in mask texels so the penumbra stays constant in world pixels.
    let soft_texels = cfg.shadow_softness * (th as f32 / m.vis_h.max(0.001));

    if let Some(mat_h) = &state.composite_mat
        && let Some(mut mat) = comp_mats.get_mut(mat_h)
    {
        if let Some(rmask) = relief.as_deref().and_then(|r| r.mask_tex())
            && mat.relief_mask_tex.id() != rmask.id()
        {
            mat.relief_mask_tex = rmask;
        }
        mat.uniforms = ShadowCompositeUniforms {
            shadow_params: Vec4::new(
                if active { mode } else { 0.0 },
                soft_texels,
                opacity,
                if cliff_enabled { 1.0 } else { 0.0 },
            ),
            view_info: Vec4::new(tw as f32, th as f32, lstr, 0.0),
            shadow_tint: Vec4::new(tint.x, tint.y, tint.z, 1.0),
            relief_rect,
        };
    }
}

/// Syncs every visible prop/world-life reflection emitter and the explorer's live mirrored
/// reflection on `REFLECTION_LAYER` (keeps wind sway in lockstep with `foliage_sway.wesl`).
#[allow(clippy::too_many_arguments)]
fn sync_reflection_emitters(
    time: Res<Time>,
    cfg: Res<TerrainFxConfig>,
    rig: Res<CameraRig>,
    explorer: Res<Explorer>,
    world: Res<SmoothWorld>,
    relief: Res<super::relief::TerrainRelief>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut prop_q: Query<&mut PropFx>,
    player_spr_q: Query<&Sprite, With<PlayerSprite>>,
    mut refl_vis_q: Query<
        &mut Visibility,
        (With<PropReflectionEmitter>, Without<PlayerReflectionEmitter>),
    >,
    mut player_refl_q: Query<
        (
            &mut Transform,
            &MeshMaterial2d<SpriteReflectionMaterial>,
            &mut Visibility,
        ),
        (With<PlayerReflectionEmitter>, Without<PropReflectionEmitter>),
    >,
    mut refl_mats: ResMut<Assets<SpriteReflectionMaterial>>,
    state: Res<TerrainFxState>,
) {
    if !state.initialized {
        return;
    }
    let active = cfg.all_fx;
    let sway_mode = cfg.sway_mode_effective();
    let bloom_boost = cfg.bloom_boost();
    let t_raw = time.elapsed_secs();
    let t = if !active {
        0.0
    } else if sway_mode < 1.5 {
        (t_raw * 10.0).floor() / 10.0
    } else {
        t_raw
    };

    let cam_x = rig.snapped.0;
    let cam_y = rig.snapped.1;
    let m = view_metrics(&window_q, &rig);
    let margin = 256.0_f32;
    let left = cam_x - m.vis_w * 0.5 - margin;
    let right = cam_x + m.vis_w * 0.5 + margin;
    let top = cam_y - m.vis_h * 0.5 - margin;
    let bottom = cam_y + m.vis_h * 0.5 + margin;

    for mut prop in &mut prop_q {
        if prop.foot_x < left
            || prop.foot_x > right
            || prop.foot_screen_y < top
            || prop.foot_screen_y > bottom
        {
            continue;
        }
        // Front crown layers have no reflection emitter (the back layer's full sprite
        // silhouette is the reflection source).
        if let (Some(refl_mat), Some(refl_entity)) = (&prop.refl_mat, prop.refl_entity) {
            let refl = SpriteReflectionUniforms {
                sway_info: Vec4::new(t, cfg.effective_wind_strength(), prop.sway_amp, prop.phase),
                sway_meta: Vec4::new(prop.sway_freq, prop.sway_kind, sway_mode, 1.0),
                size_info: Vec4::new(prop.sprite_w, prop.sprite_h, prop.quad_w, prop.base_offset_y),
                refl_params: Vec4::new(
                    1.0,
                    1.15,
                    if prop.emissive { bloom_boost } else { 0.0 },
                    0.0,
                ),
            };
            if prop.last_refl != refl {
                if let Some(mut rm) = refl_mats.get_mut(refl_mat) {
                    rm.uniforms = refl;
                }
                prop.last_refl = refl;
            }
            let prop_occluded = relief.occludes_screen(
                prop.foot_x,
                prop.foot_screen_y,
                prop.base_world_y - prop.foot_screen_y,
            );
            if let Ok(mut vis) = refl_vis_q.get_mut(refl_entity) {
                let want = if prop_occluded {
                    Visibility::Hidden
                } else {
                    Visibility::Visible
                };
                if *vis != want {
                    *vis = want;
                }
            }
        }
    }

    if let Ok((mut tf, rmat, mut vis)) = player_refl_q.single_mut() {
        let (gx, gy, lift) = explorer.ground_pose();
        let gz = world.terrain.height_at(gx, gy);
        let ground_sy = gy - gz;
        let px_x = cam_x + (gx - cam_x).round();
        let px_sy = cam_y + (ground_sy - cam_y).round();
        let sw = PLAYER_W as f32;
        let sh = PLAYER_H as f32;
        let pref_h = sh * REFL_SCALE_Y;
        let feet_occluded = relief.occludes_screen(px_x, px_sy, gz);
        let want = if feet_occluded {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        if *vis != want {
            *vis = want;
        }
        // Subtle hop separation mirrors airborne jump height below the waterline.
        tf.translation = Vec3::new(px_x, -px_sy - lift * 0.55 - pref_h * 0.5, 0.99);
        tf.scale = Vec3::new(sw, pref_h, 1.0);
        if let Some(mut rm) = refl_mats.get_mut(&rmat.0) {
            let mut flip = 1.0;
            if let Ok(spr) = player_spr_q.single() {
                if rm.sprite_tex != spr.image {
                    rm.sprite_tex = spr.image.clone();
                }
                if spr.flip_x {
                    flip = -1.0;
                }
            }
            rm.uniforms = SpriteReflectionUniforms {
                sway_info: Vec4::ZERO,
                sway_meta: Vec4::new(0.0, 0.0, 0.0, 1.0),
                size_info: Vec4::new(sw, sh, sw, 0.0),
                refl_params: Vec4::new(flip, 1.05, 0.0, 0.0),
            };
        }
    }
}

/// Keeps the offscreen reflection camera locked 1:1 to `WorldWaterQuad`'s exact world rect so
/// `water_pixel.wesl` can sample `refl_tex` directly with `in.uv` with zero drift.
#[allow(clippy::too_many_arguments)]
fn sync_reflection_view(
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    world_water: Option<Res<super::water_world::WorldWater>>,
    mut refl_cam_q: Query<(&mut Transform, &mut Projection, &mut RenderTarget), With<ReflectionCamera>>,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<TerrainFxState>,
) {
    if !state.initialized {
        return;
    }
    let m = view_metrics(&window_q, &rig);
    let (rw, rh) = world_water
        .as_deref()
        .map(|w| {
            let (vw, vh) = w.view_size();
            (vw as u32, vh as u32)
        })
        .unwrap_or_else(|| shadow_target_dims(m.cover_w, m.cover_h));
    let (rw, rh) = (rw.max(16), rh.max(16));

    if state.refl_dims != (rw, rh) {
        let new_img = images.add(make_reflection_image(rw, rh));
        if let Some(old) = state.refl_tex.replace(new_img.clone()) {
            images.remove(old.id());
        }
        state.refl_dims = (rw, rh);
        if let Ok((_, _, mut target)) = refl_cam_q.single_mut() {
            *target = RenderTarget::from(new_img);
        }
    }

    if let Ok((mut tf, mut proj, _)) = refl_cam_q.single_mut() {
        tf.translation = Vec3::new(rig.snapped.0, -rig.snapped.1, 100.0);
        *proj = Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: rw as f32,
                height: rh as f32,
            },
            ..OrthographicProjection::default_2d()
        });
    }
}

/// Keeps the shade + additive atmosphere quads glued to the camera and updates their
/// uniforms from `SkyState` and the nearest visible glowcaps.
#[allow(clippy::too_many_arguments)]
fn sync_atmosphere_fx(
    time: Res<Time>,
    cfg: Res<TerrainFxConfig>,
    sky: Res<SkyState>,
    rig: Res<CameraRig>,
    fire_lights: Option<Res<super::fire::FireLights>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    main_cam_q: Query<&Transform, With<SmoothCamera>>,
    prop_q: Query<&PropFx>,
    mut shade_tf_q: Query<
        &mut Transform,
        (
            With<AtmosphereShadeQuad>,
            Without<AtmosphereAddQuad>,
            Without<SmoothCamera>,
            Without<ShadowCamera>,
        ),
    >,
    mut add_tf_q: Query<
        &mut Transform,
        (
            With<AtmosphereAddQuad>,
            Without<AtmosphereShadeQuad>,
            Without<SmoothCamera>,
            Without<ShadowCamera>,
        ),
    >,
    mut shade_mats: ResMut<Assets<AtmosphereShadeMaterial>>,
    mut add_mats: ResMut<Assets<AtmosphereAddMaterial>>,
    state: Res<TerrainFxState>,
    terrain_sky: Res<super::sky::TerrainSky>,
) {
    if !state.initialized {
        return;
    }
    let Ok(cam_tf) = main_cam_q.single() else {
        return;
    };
    let m = view_metrics(&window_q, &rig);
    let t = time.elapsed_secs();
    let active = cfg.all_fx;
    let bloom_boost = cfg.bloom_boost();
    let god_rays_on = if active && cfg.god_rays { 1.0 } else { 0.0 };
    let point_on = if active && cfg.point_lights { 1.0 } else { 0.0 };
    let grade_on = if active && cfg.grade { 1.0 } else { 0.0 };
    // Live cloud-shadow map from the terrain sky pass occludes the god rays when cloud FX
    // are on (0 = off, 1 = subtle, 2 = soft), matching the lab's `cloud_mode` toggle.
    let cloud_mode = cfg.cloud_mode_effective() as f32;
    let cloud_tex = terrain_sky.cloud_shadow_tex();

    let light = sky.light_dir();
    let lstr = sky.light_strength();
    let day = sky.day_factor();
    let tw = sky.twilight_factor();
    let night = sky.night_factor();
    let pulse = 0.86 + 0.14 * (t * 2.8).sin();

    // View-local px coordinates (origin = top-left of the visible rect, y down).
    let cam_x = cam_tf.translation.x;
    let cam_y = -cam_tf.translation.y;
    let left = cam_x - m.vis_w * 0.5;
    let top = cam_y - m.vis_h * 0.5;

    // Up to two visible glowcaps drive the cyan additive glow pools (nearest to centre first).
    let mut glows: Vec<(Vec2, f32)> = Vec::new();
    for prop in &prop_q {
        if !prop.emissive {
            continue;
        }
        let vx = prop.foot_x - left;
        // Cap position measured from the image bottom (shadow rows hang below the base line).
        let vy = (prop.foot_screen_y + prop.base_offset_y - prop.sprite_h * 0.55) - top;
        if vx >= -24.0 && vx <= m.vis_w + 24.0 && vy >= -24.0 && vy <= m.vis_h + 24.0 {
            let d = (vx - m.vis_w * 0.5).powi(2) + (vy - m.vis_h * 0.5).powi(2);
            glows.push((Vec2::new(vx, vy), d));
        }
    }
    glows.sort_by(|a, b| a.1.total_cmp(&b.1));
    let g0 = glows.first().map(|g| g.0).unwrap_or(Vec2::splat(-9999.0));
    let g1 = glows.get(1).map(|g| g.0).unwrap_or(Vec2::splat(-9999.0));

    // Up to two visible campfires drive the warm additive ground pools + HDR cores
    // (nearest to the view centre first). `fire_gain` lifts the pool in daylight so the fire
    // still throws a readable warm halo at noon, while the night/twilight weights keep it
    // strong once the world darkens. `strength` already carries flicker × weather damp.
    let mut fires: Vec<(Vec2, f32, f32)> = Vec::new();
    if let Some(fl) = fire_lights.as_deref() {
        let fire_gain = 1.10 + 2.40 * day + 0.35 * tw;
        for sample in fl.samples.iter().take(fl.count.min(fl.samples.len())) {
            if sample.strength <= 0.001 {
                continue;
            }
            let vx = sample.world_x - left;
            let vy = sample.flame_screen_y - top;
            // The ground pool reaches 44 px, so keep fires up to 48 px outside the view lit
            // (matching the fire module's collection pads) instead of popping at the edge.
            if vx >= -48.0 && vx <= m.vis_w + 48.0 && vy >= -48.0 && vy <= m.vis_h + 48.0 {
                let d = (vx - m.vis_w * 0.5).powi(2) + (vy - m.vis_h * 0.5).powi(2);
                fires.push((Vec2::new(vx, vy), d, sample.strength * fire_gain));
            }
        }
    }
    fires.sort_by(|a, b| a.1.total_cmp(&b.1));
    let fire_a = fires.first().map(|f| (f.0, f.2));
    let fire_b = fires.get(1).map(|f| (f.0, f.2));

    // The cloud-shadow map covers the camera's cover rect while the atmosphere quads span
    // the visible view: pass the vis/cover ratio so god-ray occlusion samples the same world
    // points even in portrait windows or during a zoom tween.
    let (cover_w, cover_h) = terrain_sky.cloud_cover();
    let cloud_sx = if cover_w > 0.0 { m.vis_w / cover_w } else { 1.0 };
    let cloud_sy = if cover_h > 0.0 { m.vis_h / cover_h } else { 1.0 };

    let base = AtmosphereUniforms {
        time_and_screen: Vec4::new(t, m.vis_w, m.vis_h, cloud_sx),
        light_dir: Vec4::new(light.x, light.y, light.z, lstr),
        cloud_params: Vec4::new(sky.cloud_wind.x, sky.cloud_wind.y, sky.cloud_coverage, cloud_mode),
        mood_and_pass: Vec4::new(day, tw, night, 0.0),
        fx_flags: Vec4::new(god_rays_on, point_on, grade_on, cloud_sy),
        // `bonfire` + `lights_b.xy` carry the two nearest campfires (x, y, strength) in
        // view-local px; with no fire nearby the fixed lights stay parked far off-screen.
        bonfire: match fire_a {
            Some((p, strength)) => Vec4::new(p.x, p.y, strength, bloom_boost),
            None => Vec4::new(-9999.0, -9999.0, pulse, bloom_boost),
        },
        lights_a: Vec4::new(g0.x, g0.y, g1.x, g1.y),
        lights_b: match fire_b {
            Some((p, strength)) => Vec4::new(p.x, p.y, strength, 0.0),
            None => Vec4::new(-9999.0, -9999.0, 0.0, 0.0),
        },
    };

    if let Some(mat_h) = &state.shade_mat
        && let Some(mut mat) = shade_mats.get_mut(mat_h)
    {
        if let Some(ct) = &cloud_tex
            && mat.cloud_shadow_tex != *ct
        {
            mat.cloud_shadow_tex = ct.clone();
        }
        mat.uniforms = base;
    }
    if let Some(mat_h) = &state.add_mat
        && let Some(mut mat) = add_mats.get_mut(mat_h)
    {
        if let Some(ct) = &cloud_tex
            && mat.cloud_shadow_tex != *ct
        {
            mat.cloud_shadow_tex = ct.clone();
        }
        mat.uniforms = AtmosphereUniforms {
            mood_and_pass: Vec4::new(day, tw, night, 1.0),
            ..base
        };
    }

    let scale = Vec3::new(m.vis_w.max(1.0), m.vis_h.max(1.0), 1.0);
    let pos = Vec3::new(cam_tf.translation.x, cam_tf.translation.y, 0.0);
    if let Ok(mut tf) = shade_tf_q.single_mut() {
        tf.translation = Vec3::new(pos.x, pos.y, ATMOSPHERE_Z);
        tf.scale = scale;
    }
    if let Ok(mut tf) = add_tf_q.single_mut() {
        tf.translation = Vec3::new(pos.x, pos.y, ATMOSPHERE_Z + 0.5);
        tf.scale = scale;
    }
}

fn sync_camera_bloom(cfg: Res<TerrainFxConfig>, mut cam_q: Query<&mut Bloom, With<SmoothCamera>>) {
    if !cfg.is_changed() {
        return;
    }
    let mode = if cfg.all_fx { cfg.bloom_mode } else { 0 };
    for mut bloom in &mut cam_q {
        *bloom = bloom_for_mode(mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prop_look_maps_game_kinds_to_lab_sway_kinds() {
        let tree = prop_look(PropKind::Oak, 90.0, 130.0);
        assert_eq!(tree.sway_kind, 1.0);
        assert!(tree.sway_amp > 2.0 && tree.sway_amp <= 3.8);
        assert!(!tree.emissive);

        let bush = prop_look(PropKind::Bush, 40.0, 34.0);
        assert_eq!(bush.sway_kind, 2.0);

        let glow = prop_look(PropKind::Glowcap, 20.0, 22.0);
        assert_eq!(glow.sway_kind, 3.0);
        assert!(glow.emissive);

        let rock = prop_look(PropKind::Rock, 48.0, 40.0);
        assert_eq!(rock.sway_kind, 0.0);
        assert_eq!(rock.sway_amp, 0.0);
        assert!(!rock.emissive);
    }

    #[test]
    fn tree_species_get_their_own_stiffness() {
        let oak = prop_look(PropKind::Oak, 150.0, 180.0);
        let pine = prop_look(PropKind::Pine, 150.0, 180.0);
        let acacia = prop_look(PropKind::Acacia, 150.0, 180.0);
        assert!(pine.sway_amp < oak.sway_amp, "pines are stiffer than oaks");
        assert!(pine.sway_freq < oak.sway_freq, "pines sway slower than oaks");
        assert!(acacia.sway_amp > oak.sway_amp, "acacias are lighter than oaks");
        assert!(acacia.sway_freq > oak.sway_freq, "acacias sway quicker than oaks");
        // Big trees sway less relative to their height than saplings.
        let sapling = prop_look(PropKind::Oak, 60.0, 80.0);
        let giant = prop_look(PropKind::Oak, 180.0, 220.0);
        assert!(giant.sway_amp / 220.0 < sapling.sway_amp / 80.0);
    }

    #[test]
    fn shadow_target_follows_view_and_is_capped() {
        assert_eq!(shadow_target_dims(480.0, 270.0), (480, 270));
        assert_eq!(shadow_target_dims(960.0, 540.0), (960, 540));
        let (w, h) = shadow_target_dims(4000.0, 2250.0);
        assert!(w <= 1024 && h <= 1024);
        assert!(w >= h);
    }

    #[test]
    fn config_defaults_and_summary() {
        let cfg = TerrainFxConfig::default();
        assert!(cfg.all_fx);
        assert_eq!(cfg.sway_mode, 1);
        assert_eq!(cfg.shadow_mode, 1);
        assert_eq!(cfg.bloom_mode, 1);
        assert_eq!(cfg.cloud_mode, 1);
        assert!(cfg.fireflies);
        assert!(!cfg.grade, "no global colour grade/vignette over the art by default");
        assert!(!cfg.god_rays, "no painted light rays over the art by default");
        assert_eq!(cfg.cloud_mode_effective(), 1);
        assert!((cfg.cloud_strength() - 0.52).abs() < 1e-6);
        assert_eq!(cfg.sway_mode_effective(), 1.0);
        let off = TerrainFxConfig {
            all_fx: false,
            ..cfg
        };
        assert_eq!(off.sway_mode_effective(), 0.0);
        assert_eq!(off.bloom_boost(), 0.0);
        assert!(off.hud_summary().contains("ALL FX OFF"));
    }

    #[test]
    fn embedded_shader_paths_point_at_the_moved_wesl_files() {
        for (path, name) in [
            (foliage_shader_path(), "foliage_sway.wesl"),
            (sprite_shadow_shader_path(), "sprite_shadow.wesl"),
            (sprite_reflection_shader_path(), "sprite_reflection.wesl"),
            (shadow_composite_shader_path(), "shadow_composite.wesl"),
            (atmosphere_shader_path(), "atmosphere.wesl"),
            (cloud_shadow_shader_path(), "cloud_shadow.wesl"),
        ] {
            let s = format!("{path}");
            assert!(s.starts_with("embedded://"), "{s}");
            assert!(
                s.ends_with(&format!("smooth_terrain/shaders/{name}")),
                "{s}"
            );
        }
    }

    #[test]
    fn shader_fx_scene_spawns_and_syncs_headless() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::input::ButtonState;
        use bevy::input::InputPlugin;
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), InputPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.init_asset::<Mesh>();
        app.add_plugins(super::super::runtime::SmoothTerrainPlugin);
        app.update(); // Startup: world, shader-driven props, camera
        app.update(); // ensure_fx_scene + first sync
        app.update();

        assert!(app.world().resource::<TerrainFxState>().is_ready());
        let (tw, th) = app.world().resource::<TerrainFxState>().mask_dims();
        assert!(tw >= VIEW_W && th >= VIEW_H, "mask target {tw}x{th}");

        let props: Vec<(
            Handle<FoliageMaterial>,
            Option<Handle<SpriteShadowMaterial>>,
            f32,
            f32,
            f32,
        )> = {
            let world = app.world_mut();
            let mut q = world.query::<&PropFx>();
            q.iter(world)
                .map(|p| {
                    (
                        p.foliage_mat.clone(),
                        p.shadow_mat.clone(),
                        p.foot_x,
                        p.foot_screen_y,
                        p.layer,
                    )
                })
                .collect()
        };
        assert!(!props.is_empty(), "expected shader-driven prop quads");
        // Front crown layers must never own shadow emitters (the back layer owns them).
        for p in app.world_mut().query::<&PropFx>().iter(app.world()) {
            if p.layer > 0.5 {
                assert!(p.shadow_mat.is_none() && p.shadow_entity.is_none());
                assert!(p.refl_mat.is_none() && p.refl_entity.is_none());
            }
        }
        {
            // Props outside the visible view + one-tile margin deliberately skip uniform
            // updates (prefetched tiles), so only assert the on-screen ones are synced.
            let cam = app.world().resource::<CameraRig>().snapped;
            let half_w = VIEW_W as f32 * 0.5;
            let half_h = VIEW_H as f32 * 0.5;
            let mut in_view = 0;
            let mut shadowed = 0;
            let foliage = app.world().resource::<Assets<FoliageMaterial>>();
            let shadows = app.world().resource::<Assets<SpriteShadowMaterial>>();
            for (fm, sm, foot_x, foot_screen_y, _layer) in &props {
                if (*foot_x - cam.0).abs() > half_w || (*foot_screen_y - cam.1).abs() > half_h {
                    continue;
                }
                in_view += 1;
                let fm = foliage.get(fm).expect("foliage material");
                assert_eq!(fm.uniforms.tint, Vec4::ONE);
                if let Some(sm) = sm {
                    let sm = shadows.get(sm).expect("shadow material");
                    // Synced by `sync_prop_shaders`: default shadow mode 1 (crisp), live light.
                    assert_eq!(sm.uniforms.shadow_params.x, 1.0);
                    assert!(sm.uniforms.light_dir.w > 0.0);
                    shadowed += 1;
                }
            }
            assert!(in_view > 0, "expected on-screen props to verify");
            assert!(shadowed > 0, "expected on-screen props with shadow emitters");
        }

        let shadow_cameras = {
            let world = app.world_mut();
            let mut q = world.query_filtered::<Entity, With<ShadowCamera>>();
            q.iter(world).count()
        };
        assert_eq!(shadow_cameras, 1);

        let refl_cameras = {
            let world = app.world_mut();
            let mut q = world.query_filtered::<Entity, With<ReflectionCamera>>();
            q.iter(world).count()
        };
        assert_eq!(refl_cameras, 1);
        assert!(app.world().resource::<TerrainFxState>().refl_tex().is_some());
        let refl_emitters = {
            let world = app.world_mut();
            let mut q = world
                .query_filtered::<&RenderLayers, With<MeshMaterial2d<SpriteReflectionMaterial>>>();
            q.iter(world)
                .filter(|l| **l == RenderLayers::layer(REFLECTION_LAYER))
                .count()
        };
        assert!(
            refl_emitters > 0,
            "reflection emitters must sit on the reflection layer"
        );

        let composite = app
            .world()
            .resource::<TerrainFxState>()
            .composite_mat
            .clone()
            .expect("composite material");
        {
            let comp = app
                .world()
                .resource::<Assets<ShadowCompositeMaterial>>()
                .get(&composite)
                .expect("composite asset");
            assert_eq!(comp.uniforms.shadow_params.x, 1.0);
            assert!(comp.uniforms.view_info.z > 0.0);
        }
        let emitters = {
            let world = app.world_mut();
            let mut q = world
                .query_filtered::<&RenderLayers, With<MeshMaterial2d<SpriteShadowMaterial>>>();
            q.iter(world)
                .filter(|l| **l == RenderLayers::layer(SHADOW_LAYER))
                .count()
        };
        assert!(emitters > 0, "shadow emitters must sit on the shadow layer");

        let bloom = {
            let world = app.world_mut();
            let mut q = world.query_filtered::<&Bloom, With<SmoothCamera>>();
            q.iter(world).next().cloned().expect("camera bloom")
        };
        assert!((bloom.intensity - bloom_for_mode(1).intensity).abs() < 1e-6);

        // Hotkey Q cycles sway mode; Z gates every FX layer off (composite -> mode 0).
        let press = |app: &mut App, code: KeyCode| {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        };
        press(&mut app, KeyCode::KeyQ);
        app.update();
        assert_eq!(app.world().resource::<TerrainFxConfig>().sway_mode, 2);
        press(&mut app, KeyCode::KeyZ);
        app.update();
        assert!(!app.world().resource::<TerrainFxConfig>().all_fx);
        let comp = app
            .world()
            .resource::<Assets<ShadowCompositeMaterial>>()
            .get(&composite)
            .expect("composite asset");
        assert_eq!(comp.uniforms.shadow_params.x, 0.0);
    }
}
