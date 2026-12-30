//! Terrain Relief & Heightfield Shadows — the 3D relief pass (contact AO, neutral form
//! shading, stepped sun/moon catch, ordered-dithered heightfield shadows) for the
//! smooth-terrain RPG.
//!
//! * Per-tile relief data is baked in the SAME height scan as the painted tile
//!   (`SmoothTerrain::bake_tile_relief`): `R` = absolute surface elevation px (cliff-wall
//!   pixels hold the lip elevation), `G` = gloss, `B` = surface kind (0 ground, 2 rock/cliff),
//!   `A` = elevated/rock flag. Tiles are cached in [`TerrainRelief::tiles`] as they stream in.
//! * `composite_relief_view` composites the visible camera-cover rect into a view-space
//!   `world_tex` every time the camera, zoom or tile set changes (1 texel = 1 world px).
//!   It runs before `SmoothSet::Sync` and always stays current (even while the visual
//!   relief overlay is toggled off), because every occluded sprite fragment — the
//!   explorer's `SpriteMaterial` layers and every y-sorted prop — reads the same elevation
//!   map to depth-test itself against terrain (see [`super::occlusion`]).
//! * An offscreen pass (`terrain_relief_mask.wesl`, render layer 6, order -8) marches the
//!   height field toward the active sun/moon using the smooth-terrain 3/4 projection and writes
//!   smooth 0..1 coverage into a view-sized mask.
//! * Two overlay passes (`terrain_relief.wesl`, `params.y`):
//!   - **surface** (z 0.2, above water & below every sprite): contact AO around cliff/rock
//!     bases + stepped form shading and a warm sun / cool moon catch on rock faces — the 3D
//!     relief read for rocks, cliffs and other raised world geometry (world-anchored 4x4 Bayer
//!     halftone dither on the shading ramps);
//!   - **shadow** (hidden legacy pass; cliff shadows composite once in
//!     `shadow_composite.wesl`'s linear-multiply union, where the heightfield mask is
//!     quantised with a world-anchored 4-level Bayer halftone so cliff/hill shadow edges are
//!     classic pixel-art stipple, sun by day and moon by night).
//!
//! Sprite props (trees, rock sprites, world-life rocks/reeds, the explorer) keep their
//! silhouette 2-pass shadows; this pass adds the terrain/cliff heightfield layer. `F` toggles
//! the relief overlay (default ON).

use std::collections::HashMap;

use bevy::{
    asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path},
    camera::{RenderTarget, visibility::RenderLayers},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
    },
    shader::ShaderRef,
    sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d},
    window::PrimaryWindow,
};
use terrain_smooth::{MAX_Z, TILE_PX};

use super::occlusion::TERRAIN_OCCLUSION_BIAS_PX;
use super::runtime::{CameraRig, SmoothCamera, SmoothSet};
use super::shader_fx::{FxQuadMesh, view_metrics};
use crate::sky_pass::SkyState;

/// Offscreen relief shadow-mask layer (sky 1/2, sprite shadows 5, relief mask 6).
const RELIEF_MASK_LAYER: usize = 6;
/// Ordered stage right after tile streaming and before sprite sync: the elevation view
/// (and its origin rect) is ready for every material synced in `SmoothSet::Sync`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReliefViewSet;
/// Surface relief pass: above water overlay (0.15) and below underwater life (0.25).
pub const RELIEF_SURFACE_Z: f32 = 0.2;
/// Shadow relief pass: above every y-sorted world sprite/particle, below cloud shade (4.3).
pub const RELIEF_SHADOW_Z: f32 = 4.05;
/// Vertical range the shadow mask ray-marches (terrain elevation reaches ~227 px; MAX_Z
/// is the engine's 256 px upper bound and still fits the relief R channel / shadow march).
const MAX_RELIEF_HEIGHT_PX: f32 = MAX_Z;

// ============================================================================
// Config / resources
// ============================================================================

#[derive(Resource, Clone, Debug)]
pub struct ReliefConfig {
    /// Master switch (`F`). Default OFF: the experimental heightfield overlay reads as a
    /// muddy halftone filter over the pixel art, so it ships disabled. The elevation view
    /// keeps updating because it backs the per-pixel sprite occlusion depth test.
    pub enabled: bool,
    /// Alpha of the heightfield shadow layer.
    pub shadow_strength: f32,
    /// Alpha of the contact AO around cliff/rock bases.
    pub ao_strength: f32,
    /// Neutral form shading strength on rock faces turned away from the light.
    pub form_strength: f32,
    /// Warm sun / cool moon catch strength on rock faces toward the light.
    pub sun_catch_strength: f32,
}

impl Default for ReliefConfig {
    fn default() -> Self {
        Self {
            // Enabled cleanly: cliff shadows feed into the single linear-multiply shadow
            // union (no Bayer halftone dither), and surface AO/form touches cliff bases only.
            enabled: true,
            shadow_strength: 0.56,
            ao_strength: 0.38,
            form_strength: 0.45,
            sun_catch_strength: 0.38,
        }
    }
}

/// Per-tile relief data cache + GPU state for the world relief overlay.
#[derive(Resource)]
pub struct TerrainRelief {
    /// Screen-space tile `(tx, ty)` → `TILE_PX * TILE_PX * 4` relief RGBA bytes.
    pub tiles: HashMap<(i32, i32), Vec<u8>>,
    revision: u64,
    initialized: bool,
    view_tex: Option<Handle<Image>>,
    mask_tex: Option<Handle<Image>>,
    view_dims: (u32, u32),
    /// Screen-space origin (px, y down) of the composited elevation view.
    view_origin: (i32, i32),
    /// Set when the view was recomposited / resized since the last `sync_relief`.
    view_recomposited: bool,
    surface_mat: Option<Handle<ReliefMaterial>>,
    shadow_mat: Option<Handle<ReliefMaterial>>,
    mask_mat: Option<Handle<ReliefMaskMaterial>>,
    buffer: Vec<u8>,
    last_composed: Option<(i32, i32, u32, u32, u64)>,
    /// Frame parity throttle for the offscreen shadow-mask pass (~30 Hz updates; the
    /// heightfield shadows only change as the sun/moon moves or tiles/camera change).
    mask_tick: u32,
}

impl Default for TerrainRelief {
    fn default() -> Self {
        Self {
            tiles: HashMap::new(),
            revision: 0,
            initialized: false,
            view_tex: None,
            mask_tex: None,
            view_dims: (0, 0),
            view_origin: (0, 0),
            view_recomposited: false,
            surface_mat: None,
            shadow_mat: None,
            mask_mat: None,
            buffer: Vec::new(),
            last_composed: None,
            mask_tick: 0,
        }
    }
}

impl TerrainRelief {
    pub fn insert_tile(&mut self, tx: i32, ty: i32, data: Vec<u8>) {
        // Always bump: replacing an existing key (re-bake) must also refresh the view.
        self.tiles.insert((tx, ty), data);
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn remove_tile(&mut self, tx: i32, ty: i32) {
        if self.tiles.remove(&(tx, ty)).is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn clear_tiles(&mut self) {
        if !self.tiles.is_empty() {
            self.tiles.clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn is_ready(&self) -> bool {
        self.initialized
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// Current view-texture dimensions (1 texel = 1 world px, cover rect).
    pub fn view_dims(&self) -> (u32, u32) {
        self.view_dims
    }

    /// Screen-space origin (px, y down) of the composited elevation view.
    pub fn view_origin(&self) -> (i32, i32) {
        self.view_origin
    }

    /// Offscreen heightfield cliff-shadow mask (`Rgba8Unorm`, R = coverage 0/0.5/1).
    pub fn mask_tex(&self) -> Option<Handle<Image>> {
        self.mask_tex.clone()
    }

    /// `(origin_x, origin_y, width, height)` of the composited elevation view, in
    /// screen px (y down), for the sprite occlusion shaders' `view_rect` uniform.
    pub fn view_rect(&self) -> Vec4 {
        Vec4::new(
            self.view_origin.0 as f32,
            self.view_origin.1 as f32,
            self.view_dims.0 as f32,
            self.view_dims.1 as f32,
        )
    }

    /// Elevation (world z, px) of the frontmost painted terrain surface at a screen pixel
    /// (`x` right, `screen_y` down). Read straight from the streamed tile caches, so it is
    /// always current for CPU-side occlusion decisions (shadow-emitter gating, tests).
    pub fn terrain_z_at_screen_px(&self, screen_x: i32, screen_y: i32) -> Option<f32> {
        let tile = self
            .tiles
            .get(&(screen_x.div_euclid(TILE_PX), screen_y.div_euclid(TILE_PX)))?;
        let lx = screen_x.rem_euclid(TILE_PX) as usize;
        let ly = screen_y.rem_euclid(TILE_PX) as usize;
        tile.get((ly * TILE_PX as usize + lx) * 4)
            .map(|&z| z as f32)
    }

    /// CPU mirror of the occlusion shader: does terrain at screen point `(screen_x,
    /// screen_y)` occlude a point of elevation `z` (world px) there?
    pub fn occludes_screen(&self, screen_x: f32, screen_y: f32, z: f32) -> bool {
        let sx = screen_x.floor() as i32;
        let sy = screen_y.floor() as i32;
        self.terrain_z_at_screen_px(sx, sy)
            .is_some_and(|h| h > z + TERRAIN_OCCLUSION_BIAS_PX)
    }

    /// Live view-space relief texture (`R` height, `B` kind, `A` elevated).
    pub fn view_tex(&self) -> Option<Handle<Image>> {
        self.view_tex.clone()
    }
}

// ============================================================================
// Materials & WESL uniforms
// ============================================================================

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct ReliefUniforms {
    /// (elapsed, view_w, view_h, y_scale = 1.0)
    pub time_and_screen: Vec4,
    /// (light_x, light_y, light_z, light_strength) — sun by day, moon by night
    pub sun_dir: Vec4,
    /// (day_factor, twilight_factor, night_factor, unused)
    pub mood: Vec4,
    /// (shadow_strength, ao_strength, form_strength, sun_catch_strength)
    pub fx_strength: Vec4,
    /// (active 0/1, pass_id 0 surface / 1 shadow, view origin x, view origin y)
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct ReliefMaterial {
    #[uniform(0)]
    pub uniforms: ReliefUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub world_tex: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub shadow_mask_tex: Handle<Image>,
}

impl Material2d for ReliefMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/terrain_relief.wesl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct ReliefMaskUniforms {
    /// (elapsed, view_w, view_h, y_scale = 1.0)
    pub time_and_screen: Vec4,
    /// (light_x, light_y, light_z, light_strength)
    pub light_dir: Vec4,
    /// (max_height_px, unused, unused, unused)
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct ReliefMaskMaterial {
    #[uniform(0)]
    pub uniforms: ReliefMaskUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub world_tex: Handle<Image>,
}

impl Material2d for ReliefMaskMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/terrain_relief_mask.wesl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Opaque
    }
}

#[derive(Component)]
struct ReliefMaskCamera;

#[derive(Component)]
struct ReliefMaskQuad;

#[derive(Component)]
struct ReliefSurfaceQuad;

#[derive(Component)]
struct ReliefShadowQuad;

#[derive(Resource, Default)]
struct ReliefEmbeddedRegistered;

fn register_relief_embedded(app: &mut App) {
    if app.world().contains_resource::<ReliefEmbeddedRegistered>() {
        return;
    }
    embedded_asset!(app, "shaders/terrain_relief.wesl");
    embedded_asset!(app, "shaders/terrain_relief_mask.wesl");
    app.init_resource::<ReliefEmbeddedRegistered>();
}

// ============================================================================
// Plugin
// ============================================================================

/// Adds the terrain relief (3D rock/cliff shading + heightfield cast shadows).
pub struct TerrainReliefPlugin;

impl Plugin for TerrainReliefPlugin {
    fn build(&self, app: &mut App) {
        register_relief_embedded(app);
        if !app.is_plugin_added::<Material2dPlugin<ReliefMaterial>>() {
            app.add_plugins(Material2dPlugin::<ReliefMaterial>::default());
        }
        if !app.is_plugin_added::<Material2dPlugin<ReliefMaskMaterial>>() {
            app.add_plugins(Material2dPlugin::<ReliefMaskMaterial>::default());
        }
        app.init_resource::<TerrainRelief>()
            .init_resource::<ReliefConfig>()
            .add_systems(Update, relief_hotkey.in_set(SmoothSet::Input))
            .configure_sets(
                Update,
                ReliefViewSet
                    .after(SmoothSet::Stream)
                    .before(SmoothSet::Sync),
            )
            .add_systems(
                Update,
                (ensure_relief_scene, composite_relief_view)
                    .chain()
                    .in_set(ReliefViewSet),
            )
            .add_systems(Update, sync_relief.after(SmoothSet::Sync));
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

fn relief_data_image(width: u32, height: u32) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0u8; (width * height * 4) as usize],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = nearest_sampler("terrain_relief_world");
    image
}

fn relief_mask_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8Unorm, None);
    image.sampler = nearest_sampler("terrain_relief_mask");
    image
}

fn relief_view_dims(cover_w: f32, cover_h: f32) -> (u32, u32) {
    (
        cover_w.ceil().clamp(16.0, 2048.0) as u32,
        cover_h.ceil().clamp(16.0, 2048.0) as u32,
    )
}

// ============================================================================
// Systems
// ============================================================================

fn relief_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    mut cfg: ResMut<ReliefConfig>,
    prompt: Option<Res<super::runtime::SeedPrompt>>,
) {
    if prompt.as_deref().is_some_and(|p| p.open) {
        return;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        cfg.enabled = !cfg.enabled;
    }
}

#[allow(clippy::too_many_arguments)]
fn ensure_relief_scene(
    mut commands: Commands,
    quad: Res<FxQuadMesh>,
    cam_q: Query<(), With<SmoothCamera>>,
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut state: ResMut<TerrainRelief>,
    mut images: ResMut<Assets<Image>>,
    mut relief_mats: ResMut<Assets<ReliefMaterial>>,
    mut mask_mats: ResMut<Assets<ReliefMaskMaterial>>,
    mut foliage_mats: ResMut<Assets<super::shader_fx::FoliageMaterial>>,
) {
    if state.initialized || cam_q.is_empty() {
        return;
    }
    let m = view_metrics(&window_q, &rig);
    let (w, h) = relief_view_dims(m.cover_w, m.cover_h);
    let view_tex = images.add(relief_data_image(w, h));
    let mask_tex = images.add(relief_mask_image(w, h));

    let surface_mat = relief_mats.add(ReliefMaterial {
        uniforms: ReliefUniforms::default(),
        world_tex: view_tex.clone(),
        shadow_mask_tex: mask_tex.clone(),
    });
    let shadow_mat = relief_mats.add(ReliefMaterial {
        uniforms: ReliefUniforms::default(),
        world_tex: view_tex.clone(),
        shadow_mask_tex: mask_tex.clone(),
    });
    let mask_mat = mask_mats.add(ReliefMaskMaterial {
        uniforms: ReliefMaskUniforms::default(),
        world_tex: view_tex.clone(),
    });

    // Offscreen heightfield shadow-mask pass (view-sized target, 1:1 world pixels).
    commands.spawn((
        ReliefMaskCamera,
        Camera2d,
        Camera {
            order: -8,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::from(mask_tex.clone()),
        RenderLayers::layer(RELIEF_MASK_LAYER),
        Msaa::Off,
    ));
    commands.spawn((
        ReliefMaskQuad,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(mask_mat.clone()),
        Transform::default().with_scale(Vec3::new(w as f32, h as f32, 1.0)),
        RenderLayers::layer(RELIEF_MASK_LAYER),
    ));

    // Overlay passes on the main camera: surface relief under every sprite, heightfield
    // shadow pass above every world sprite / particle and below the cloud-shade overlay.
    commands.spawn((
        ReliefSurfaceQuad,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(surface_mat.clone()),
        Transform::from_xyz(0.0, 0.0, RELIEF_SURFACE_Z),
    ));
    // Cliff shadows now composite ONCE inside `shadow_composite.wesl`'s 3-way linear Multiply
    // union (zero double-darkening puddles, zero Bayer halftone noise), so keep this legacy
    // overlay quad hidden.
    commands.spawn((
        ReliefShadowQuad,
        Mesh2d(quad.0.clone()),
        MeshMaterial2d(shadow_mat.clone()),
        Transform::from_xyz(0.0, 0.0, RELIEF_SHADOW_Z),
        Visibility::Hidden,
    ));

    state.view_tex = Some(view_tex);
    state.mask_tex = Some(mask_tex);
    state.view_dims = (w, h);
    state.view_origin = (
        (rig.snapped.0 - m.cover_w * 0.5).round() as i32,
        (rig.snapped.1 - m.cover_h * 0.5).round() as i32,
    );
    state.view_recomposited = true;
    state.surface_mat = Some(surface_mat);
    state.shadow_mat = Some(shadow_mat);
    state.mask_mat = Some(mask_mat);
    state.buffer = vec![0u8; (w * h * 4) as usize];
    state.last_composed = None;
    state.initialized = true;
    // Props and ground world-life spawned during startup already carry a foliage material:
    // point every one at the freshly created elevation view for its occlusion test.
    let view_handle = state.view_tex.clone().unwrap();
    for (_, mat) in foliage_mats.iter_mut() {
        if mat.occlusion_tex != view_handle {
            mat.occlusion_tex = view_handle.clone();
        }
    }
}

/// Composites the camera-cover elevation rect into the view texture and keeps the view
/// origin/dims (and every material bound to the view handle) current. Runs before
/// `SmoothSet::Sync` and unconditionally — sprite occlusion must keep working while the
/// visual relief overlay (`F`) is off and must see this frame's view rect when the
/// occluded-sprite materials are written later in the frame.
#[allow(clippy::too_many_arguments)]
fn composite_relief_view(
    rig: Res<CameraRig>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut state: ResMut<TerrainRelief>,
    mut images: ResMut<Assets<Image>>,
    mut relief_mats: ResMut<Assets<ReliefMaterial>>,
    mut mask_mats: ResMut<Assets<ReliefMaskMaterial>>,
    mut foliage_mats: ResMut<Assets<super::shader_fx::FoliageMaterial>>,
    mut mask_cam_q: Query<&mut RenderTarget, With<ReliefMaskCamera>>,
    mut mask_quad_q: Query<
        &mut Transform,
        (
            With<ReliefMaskQuad>,
            Without<SmoothCamera>,
            Without<ReliefSurfaceQuad>,
            Without<ReliefShadowQuad>,
        ),
    >,
) {
    if !state.initialized {
        return;
    }
    let m = view_metrics(&window_q, &rig);
    let (w, h) = relief_view_dims(m.cover_w, m.cover_h);

    // ---- View texture / mask target resize when zoom or window aspect changes ----
    if state.view_dims != (w, h) {
        let new_view = images.add(relief_data_image(w, h));
        let new_mask = images.add(relief_mask_image(w, h));
        let old_view = state.view_tex.replace(new_view.clone());
        let old_mask = state.mask_tex.replace(new_mask.clone());
        for mat_h in [state.surface_mat.as_ref(), state.shadow_mat.as_ref()]
            .into_iter()
            .flatten()
        {
            if let Some(mut mat) = relief_mats.get_mut(mat_h) {
                mat.world_tex = new_view.clone();
                mat.shadow_mask_tex = new_mask.clone();
            }
        }
        if let Some(mat_h) = &state.mask_mat
            && let Some(mut mat) = mask_mats.get_mut(mat_h)
        {
            mat.world_tex = new_view.clone();
        }
        // Every prop / ground-life material samples the same elevation view for its
        // per-pixel terrain occlusion test (rare zoom / aspect resize only).
        for (_, mat) in foliage_mats.iter_mut() {
            if mat.occlusion_tex != new_view {
                mat.occlusion_tex = new_view.clone();
            }
        }
        if let Ok(mut target) = mask_cam_q.single_mut() {
            *target = RenderTarget::from(new_mask.clone());
        }
        if let Ok(mut tf) = mask_quad_q.single_mut() {
            tf.scale = Vec3::new(w as f32, h as f32, 1.0);
        }
        if let Some(old) = old_view {
            images.remove(old.id());
        }
        if let Some(old) = old_mask {
            images.remove(old.id());
        }
        state.view_dims = (w, h);
        state.buffer = vec![0u8; (w * h * 4) as usize];
        state.last_composed = None;
        state.view_recomposited = true;
    }

    // The camera transform in `follow_camera` is always `(snapped.x, −snapped.y)`, so the
    // view rect can be derived from the rig before `SmoothSet::Sync` writes sprite
    // materials for this frame.
    let origin_x = (rig.snapped.0 - m.cover_w * 0.5).round() as i32;
    let origin_y = (rig.snapped.1 - m.cover_h * 0.5).round() as i32;
    state.view_origin = (origin_x, origin_y);
    let key = (origin_x, origin_y, w, h, state.revision);
    if state.last_composed == Some(key) {
        return;
    }
    let (vw, vh) = (w as i32, h as i32);
    // Split borrow: read the tile cache while writing the composite buffer.
    let TerrainRelief { tiles, buffer, .. } = &mut *state;
    buffer.fill(0);
    let tx0 = origin_x.div_euclid(TILE_PX);
    let tx1 = (origin_x + vw - 1).div_euclid(TILE_PX);
    let ty0 = origin_y.div_euclid(TILE_PX);
    let ty1 = (origin_y + vh - 1).div_euclid(TILE_PX);
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let Some(tile) = tiles.get(&(tx, ty)) else {
                continue;
            };
            let tile_x = tx * TILE_PX;
            let tile_y = ty * TILE_PX;
            let x0 = origin_x.max(tile_x);
            let x1 = (origin_x + vw).min(tile_x + TILE_PX);
            let y0 = origin_y.max(tile_y);
            let y1 = (origin_y + vh).min(tile_y + TILE_PX);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let row_bytes = ((x1 - x0) as usize) * 4;
            for wy in y0..y1 {
                let src_col = (x0 - tile_x) as usize;
                let src_row = (wy - tile_y) as usize;
                let src_off = (src_row * TILE_PX as usize + src_col) * 4;
                let dst_off = (((wy - origin_y) as usize) * w as usize
                    + ((x0 - origin_x) as usize))
                    * 4;
                buffer[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&tile[src_off..src_off + row_bytes]);
            }
        }
    }
    if let Some(tex) = &state.view_tex
        && let Some(mut img) = images.get_mut(tex)
        && let Some(data) = img.data.as_mut()
    {
        data.copy_from_slice(&state.buffer);
    }
    state.last_composed = Some(key);
    state.view_recomposited = true;
}

/// Writes the relief overlay uniforms / transforms (surface pass, heightfield shadow pass
/// and the offscreen shadow-mask pass) from the view rect composited earlier this frame.
#[allow(clippy::too_many_arguments)]
fn sync_relief(
    time: Res<Time>,
    cfg: Res<ReliefConfig>,
    sky: Res<SkyState>,
    mut state: ResMut<TerrainRelief>,
    mut relief_mats: ResMut<Assets<ReliefMaterial>>,
    mut mask_mats: ResMut<Assets<ReliefMaskMaterial>>,
    mut mask_cam_q: Query<&mut Camera, With<ReliefMaskCamera>>,
    mut surface_q: Query<
        &mut Transform,
        (
            With<ReliefSurfaceQuad>,
            Without<ReliefShadowQuad>,
            Without<SmoothCamera>,
            Without<ReliefMaskQuad>,
        ),
    >,
    mut shadow_q: Query<
        &mut Transform,
        (
            With<ReliefShadowQuad>,
            Without<ReliefSurfaceQuad>,
            Without<SmoothCamera>,
            Without<ReliefMaskQuad>,
        ),
    >,
) {
    if !state.initialized {
        return;
    }
    let (w, h) = state.view_dims;
    let (origin_x, origin_y) = state.view_origin;
    let refreshed = std::mem::take(&mut state.view_recomposited);

    // ---- Uniforms (shared SkyState clock: sun by day, moon by night) ----
    let light = sky.light_dir();
    let lstr = sky.light_strength();
    let day = sky.day_factor();
    let tw = sky.twilight_factor();
    let night = sky.night_factor();
    let t = time.elapsed_secs();
    let active = if cfg.enabled { 1.0 } else { 0.0 };
    let base = ReliefUniforms {
        time_and_screen: Vec4::new(t, w as f32, h as f32, 1.0),
        sun_dir: Vec4::new(light.x, light.y, light.z, lstr),
        mood: Vec4::new(day, tw, night, 0.0),
        fx_strength: Vec4::new(
            cfg.shadow_strength,
            cfg.ao_strength,
            cfg.form_strength,
            cfg.sun_catch_strength,
        ),
        params: Vec4::new(active, 0.0, origin_x as f32, origin_y as f32),
    };
    if let Some(mat_h) = &state.surface_mat
        && let Some(mut mat) = relief_mats.get_mut(mat_h)
    {
        mat.uniforms = base;
    }
    if let Some(mat_h) = &state.shadow_mat
        && let Some(mut mat) = relief_mats.get_mut(mat_h)
    {
        mat.uniforms = ReliefUniforms {
            params: Vec4::new(active, 1.0, origin_x as f32, origin_y as f32),
            ..base
        };
    }
    if let Some(mat_h) = &state.mask_mat
        && let Some(mut mat) = mask_mats.get_mut(mat_h)
    {
        mat.uniforms = ReliefMaskUniforms {
            time_and_screen: Vec4::new(t, w as f32, h as f32, 1.0),
            light_dir: Vec4::new(light.x, light.y, light.z, lstr),
            params: Vec4::new(MAX_RELIEF_HEIGHT_PX, 0.0, 0.0, 0.0),
        };
    }

    // Offscreen shadow-mask pass: skipped entirely when relief is off, refreshed at ~30 Hz
    // while the sun/moon drifts, and immediately when the view was recomposited/resized, the
    // config changed, or on the first frame. `Camera.is_active = false` leaves the target
    // holding the previous mask (the overlays read it).
    let mask_on = cfg.enabled
        && (refreshed || cfg.is_changed() || state.mask_tick % 2 == 0);
    state.mask_tick = state.mask_tick.wrapping_add(1);
    if let Ok(mut camera) = mask_cam_q.single_mut() {
        camera.is_active = mask_on;
    }

    // ---- Overlay quads span exactly the composited view rect (origin + dims) ----
    let cx = origin_x as f32 + w as f32 * 0.5;
    let cy_screen = origin_y as f32 + h as f32 * 0.5;
    if let Ok(mut tf) = surface_q.single_mut() {
        tf.translation = Vec3::new(cx, -cy_screen, RELIEF_SURFACE_Z);
        tf.scale = Vec3::new(w as f32, h as f32, 1.0);
    }
    if let Ok(mut tf) = shadow_q.single_mut() {
        tf.translation = Vec3::new(cx, -cy_screen, RELIEF_SHADOW_Z);
        tf.scale = Vec3::new(w as f32, h as f32, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relief_view_dims_cover_the_camera_rect() {
        assert_eq!(relief_view_dims(480.0, 270.0), (480, 270));
        assert_eq!(relief_view_dims(960.0, 540.0), (960, 540));
        let (w, h) = relief_view_dims(9000.0, 5000.0);
        assert!(w <= 2048 && h <= 2048);
        assert_eq!(relief_view_dims(1.0, 1.0), (16, 16));
    }

    #[test]
    fn relief_tiles_carry_elevation_and_cliff_kinds() {
        use terrain_smooth::{SmoothTerrain, TILE_PX as TP};
        let terrain = SmoothTerrain::new(7);
        // The spawn area is real land (tile 0,0 can be flat sea-level ocean with zero heights).
        let spawn = terrain.find_spawn();
        let sx = (spawn.x / TP as f32).floor() as i32;
        let sy = ((spawn.y - terrain.height_at(spawn.x, spawn.y)) / TP as f32).floor() as i32;
        let (baked, relief) = terrain.bake_tile_relief(sx, sy);
        assert_eq!(baked.pixels.len(), (TP * TP * 4) as usize);
        assert_eq!(relief.len(), (TP * TP * 4) as usize);
        let mut nonzero_heights = 0;
        for px in relief.chunks_exact(4) {
            // A painted pixel is (height, gloss, kind, elevated). Unpainted pixels stay zero.
            if px[3] > 0 {
                assert_eq!(px[2], 2, "elevated relief pixels must be rock/cliff kind");
            }
            if px[0] > 0 {
                nonzero_heights += 1;
            }
        }
        assert!(
            nonzero_heights > 0,
            "spawn tile ({sx},{sy}) relief must carry terrain heights"
        );

        // Find a tile near spawn that actually has a cliff wall (painted rock rows).
        let mut checked_wall = false;
        'search: for dy in -3..=3 {
            for dx in -3..=3 {
                let (tx, ty) = (sx + dx, sy + dy);
                if terrain.tile_wall_runs(tx, ty).is_empty() {
                    continue;
                }
                let (_, relief) = terrain.bake_tile_relief(tx, ty);
                let wall_px = relief
                    .chunks_exact(4)
                    .filter(|px| px[2] == 2 && px[3] == 1)
                    .count();
                if wall_px > 0 {
                    // Cliff pixels hold the lip elevation (a real terrain height, not zero).
                    assert!(
                        relief
                            .chunks_exact(4)
                            .any(|px| px[2] == 2 && px[3] == 1 && px[0] > 0),
                        "cliff wall pixels should carry non-zero lip elevation"
                    );
                    checked_wall = true;
                    break 'search;
                }
            }
        }
        assert!(checked_wall, "expected at least one cliff tile near spawn");
    }

    #[test]
    fn terrain_relief_scene_spawns_and_toggles_headless() {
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
        app.add_plugins(crate::smooth_terrain::runtime::SmoothTerrainPlugin);
        app.update();
        app.update();
        app.update();

        assert!(app.world().resource::<TerrainRelief>().is_ready());
        assert!(app.world().resource::<TerrainRelief>().tile_count() > 0);
        let (w, h) = app.world().resource::<TerrainRelief>().view_dims();
        assert!(w >= 480 && h >= 270, "relief view {w}x{h}");
        assert!(app.world().resource::<TerrainRelief>().view_tex().is_some());

        // The relief pass actually composited streamed terrain heights into the view texture.
        let view_handle = app.world().resource::<TerrainRelief>().view_tex().unwrap();
        {
            let images = app.world().resource::<Assets<Image>>();
            let img = images.get(&view_handle).expect("relief view image");
            let data = img.data.as_ref().expect("relief view has CPU data");
            assert!(data.chunks_exact(4).any(|px| px[0] > 0), "relief view should carry heights");
        }
        let mask_cameras = {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<ReliefMaskCamera>>()
                .iter(world)
                .count()
        };
        assert_eq!(mask_cameras, 1, "one offscreen relief shadow-mask camera");
        // Default ON: clean no-dither cliff shadows feed into the single linear-multiply
        // shadow union, and subtle surface AO/form touches cliff bases only.
        assert!(app.world().resource::<ReliefConfig>().enabled);
        {
            let state = app.world().resource::<TerrainRelief>();
            let mats = app.world().resource::<Assets<ReliefMaterial>>();
            let surface = mats.get(state.surface_mat.as_ref().unwrap()).unwrap();
            let shadow = mats.get(state.shadow_mat.as_ref().unwrap()).unwrap();
            assert_eq!(surface.uniforms.params.x, 1.0);
            assert_eq!(shadow.uniforms.params.x, 1.0);
        }

        // `F` toggles the relief layer off, and back on.
        let key = |app: &mut App, code: KeyCode, state: ButtonState| {
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        };
        key(&mut app, KeyCode::KeyF, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::KeyF, ButtonState::Released);
        app.update();
        assert!(!app.world().resource::<ReliefConfig>().enabled);
        {
            let state = app.world().resource::<TerrainRelief>();
            let mats = app.world().resource::<Assets<ReliefMaterial>>();
            let surface = mats.get(state.surface_mat.as_ref().unwrap()).unwrap();
            let shadow = mats.get(state.shadow_mat.as_ref().unwrap()).unwrap();
            assert_eq!(surface.uniforms.params.x, 0.0);
            assert_eq!(shadow.uniforms.params.x, 0.0);
        }
        key(&mut app, KeyCode::KeyF, ButtonState::Pressed);
        app.update();
        key(&mut app, KeyCode::KeyF, ButtonState::Released);
        app.update();
        assert!(app.world().resource::<ReliefConfig>().enabled);
        {
            let state = app.world().resource::<TerrainRelief>();
            let mats = app.world().resource::<Assets<ReliefMaterial>>();
            let surface = mats.get(state.surface_mat.as_ref().unwrap()).unwrap();
            let shadow = mats.get(state.shadow_mat.as_ref().unwrap()).unwrap();
            assert_eq!(surface.uniforms.params.x, 1.0);
            assert_eq!(surface.uniforms.params.y, 0.0);
            assert_eq!(shadow.uniforms.params.x, 1.0);
            assert_eq!(shadow.uniforms.params.y, 1.0);
            assert!(surface.uniforms.fx_strength.x > 0.3);
            let mask = app
                .world()
                .resource::<Assets<ReliefMaskMaterial>>()
                .get(state.mask_mat.as_ref().unwrap())
                .unwrap();
            assert!(mask.uniforms.time_and_screen.y >= 480.0);
            assert!(mask.uniforms.light_dir.w > 0.0);
        }
    }

    #[test]
    fn cpu_occlusion_mirrors_the_height_projected_depth_test() {
        let mut state = TerrainRelief::default();
        let mut tile = vec![0u8; (TILE_PX * TILE_PX * 4) as usize];
        // A frontmost terrain surface at 60 px elevation at screen pixel (10, 20).
        let idx = (20 * TILE_PX + 10) as usize * 4;
        tile[idx] = 60;
        state.insert_tile(0, 0, tile);
        assert_eq!(state.terrain_z_at_screen_px(10, 20), Some(60.0));
        assert_eq!(state.terrain_z_at_screen_px(10, 21), Some(0.0));
        assert_eq!(state.terrain_z_at_screen_px(-1, 20), None);

        // Billboard anchored at world row 70: at screen row 20 its implied elevation is
        // 70 − 20 = 50, so the terrain (60) is nearer the camera and hides it.
        assert!(state.occludes_screen(10.0, 20.0, 70.0 - 20.0));
        // Standing on that terrain surface itself (base 80 → z 60): the 1 px bias keeps it
        // visible.
        assert!(!state.occludes_screen(10.0, 20.0, 80.0 - 20.0));
        // A terrain pixel below the sprite's feet with only 0 elevation is never in front.
        assert!(!state.occludes_screen(10.0, 21.0, 70.0 - 21.0));
    }

    #[test]
    fn relief_view_rect_tracks_origin_and_dims() {
        let mut state = TerrainRelief::default();
        state.view_origin = (-10, 20);
        state.view_dims = (480, 270);
        assert_eq!(state.view_origin(), (-10, 20));
        assert_eq!(state.view_rect(), Vec4::new(-10.0, 20.0, 480.0, 270.0));
    }
}
