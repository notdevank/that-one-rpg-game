//! Terrain occlusion for the explorer's sprite layers (and the shared depth test).
//!
//! The terrain painter renders a height-projected 3/4 world (`screen_y = world_y − z`)
//! into screen-space tiles. Y-sorted sprites are always drawn above those tiles, so
//! without a depth test the explorer shows through a mountain / cliff that stands
//! between the camera and the far side of the ridge.
//!
//! [`TerrainRelief`] already keeps a view-space (1 texel = 1 world px) elevation map of
//! the frontmost painted terrain surface (`view_tex`, `R` = elevation px). In this
//! orthographic projection the view depth toward the camera of a point is `world_y + z`;
//! at a given screen row a terrain pixel with elevation `h` therefore hides a sprite
//! fragment whose implied elevation `z` satisfies `h > z + bias`:
//!
//! * a vertical billboard anchored at world row `base_world_y` has
//!   `z = base_world_y − screen_y = base_world_y + world_y_up`;
//! * a flat ground decal (the contact shadow) has its fixed ground elevation `z`.
//!
//! Athwart the same screen row, only terrain that is nearer the camera than the sprite
//! fragment can satisfy that inequality — so a player standing in front of a cliff is
//! never clipped while one behind the mountain is pixel-accurately hidden, including
//! partial occlusion at ridges.
//!
//! [`PlayerOcclusionMaterial`] is a Bevy 0.20 `MaterialExtension2d` attached through the
//! `SpriteMaterial` component, so the existing `Sprite`-based animation / rect cropping /
//! tint pipeline keeps working and the fragment shader only discards occluded pixels.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::{Shader, ShaderRef},
    sprite_render::{MaterialExtension2d, SpriteMaterialPlugin, SpriteMeshPlugin},
};

use super::relief::TerrainRelief;
use super::runtime::{Explorer, SmoothWorld};

/// Depth bias (px) so a sprite's own footing (feet / base row) is never eaten by the
/// terrain texel it stands on (the elevation map stores whole-pixel heights).
pub const TERRAIN_OCCLUSION_BIAS_PX: f32 = 1.0;

/// Shader uniforms for one player occlusion material.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerOcclusionUniforms {
    /// `(view_origin_x, view_origin_y, view_width, view_height)` in screen px (y down),
    /// matching the composited terrain relief view texture used for the depth test.
    pub view_rect: Vec4,
    /// `(anchor, depth_bias_px, enabled, decal_mode)`:
    /// billboard → `anchor` = world row (game world y, DOWN) of the sprite's base, and a
    /// fragment's elevation is `anchor + world_y_up`; decal → `anchor` = fixed ground
    /// elevation and the fragment's elevation is constant.
    pub anchor: Vec4,
    /// `(ground_z, 0, 0, 0)`: ground elevation at the explorer's feet. Billboard rows
    /// below the feet (the submerged silhouette / wading legs under the waterline) clamp
    /// to this elevation instead of sinking under the terrain pixel they overlap.
    pub ground: Vec4,
}

/// Sprite material extension that discards fragments hidden behind nearer terrain.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct PlayerOcclusionMaterial {
    #[uniform(20)]
    pub uniforms: PlayerOcclusionUniforms,
    #[texture(21)]
    #[sampler(22)]
    pub occlusion_tex: Handle<Image>,
}

impl MaterialExtension2d for PlayerOcclusionMaterial {
    fn fragment_shader() -> Option<ShaderRef> {
        Some(ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/player_occlusion.wesl"))
                .with_source("embedded"),
        ))
    }
}

/// Shared occlusion materials for the explorer's three sprite layers.
#[derive(Resource)]
pub struct PlayerOcclusionMats {
    /// Body + submerged silhouette (vertical billboard, per-pixel terrain depth test).
    pub body: Handle<PlayerOcclusionMaterial>,
    /// Ground contact shadow (flat decal depth test).
    pub shadow: Handle<PlayerOcclusionMaterial>,
}

#[derive(Resource, Default)]
struct PlayerOcclusionRegistered;

/// Registers the embedded occlusion shader and the `SpriteMaterialPlugin` for
/// [`PlayerOcclusionMaterial`]. Idempotent; called from the smooth-terrain plugin.
pub fn register_player_occlusion(app: &mut App) {
    if app.world().contains_resource::<PlayerOcclusionRegistered>() {
        return;
    }
    embedded_asset!(app, "shaders/player_occlusion.wesl");
    // `SpriteMaterial` sprites are rendered by the sprite-mesh pipeline. `DefaultPlugins`
    // already adds it, but headless test apps only add this plugin — make sure the
    // sprite-mesh systems and their texture-atlas asset exist before `SpriteMaterialPlugin`.
    if !app.is_plugin_added::<SpriteMeshPlugin>() {
        if !app.world().contains_resource::<Assets<Shader>>() {
            app.init_asset::<Shader>();
        }
        app.add_plugins(SpriteMeshPlugin);
    }
    if !app.world().contains_resource::<Assets<TextureAtlasLayout>>() {
        app.init_asset::<TextureAtlasLayout>();
    }
    if !app.is_plugin_added::<SpriteMaterialPlugin<PlayerOcclusionMaterial>>() {
        app.add_plugins(SpriteMaterialPlugin::<PlayerOcclusionMaterial>::default());
    }
    app.init_resource::<PlayerOcclusionRegistered>();
}

/// Creates the two shared player occlusion materials (called once at startup; the caller
/// inserts the returned handles as the [`PlayerOcclusionMats`] resource).
pub fn create_player_occlusion_mats(
    materials: &mut Assets<PlayerOcclusionMaterial>,
) -> PlayerOcclusionMats {
    let body = materials.add(PlayerOcclusionMaterial {
        uniforms: PlayerOcclusionUniforms {
            view_rect: Vec4::ZERO,
            anchor: Vec4::new(0.0, TERRAIN_OCCLUSION_BIAS_PX, 0.0, 0.0),
            ground: Vec4::ZERO,
        },
        occlusion_tex: Handle::default(),
    });
    let shadow = materials.add(PlayerOcclusionMaterial {
        uniforms: PlayerOcclusionUniforms {
            view_rect: Vec4::ZERO,
            anchor: Vec4::new(0.0, TERRAIN_OCCLUSION_BIAS_PX, 0.0, 1.0),
            ground: Vec4::ZERO,
        },
        occlusion_tex: Handle::default(),
    });
    PlayerOcclusionMats { body, shadow }
}

/// Keeps the explorer's occlusion materials synced with the live view rect, terrain
/// elevation view texture, feet row / ground elevation and jump/fall pose.
pub(crate) fn sync_player_occlusion(
    explorer: Res<Explorer>,
    world: Res<SmoothWorld>,
    relief: Res<TerrainRelief>,
    mats: Res<PlayerOcclusionMats>,
    mut materials: ResMut<Assets<PlayerOcclusionMaterial>>,
) {
    let (gx, gy, _lift) = explorer.ground_pose();
    let gz = world.terrain.height_at(gx, gy);
    let view = relief.view_rect();
    let view_tex = relief.view_tex();
    let enabled = if relief.is_ready() && view_tex.is_some() {
        1.0
    } else {
        0.0
    };

    let wanted = [
        (
            &mats.body,
            PlayerOcclusionUniforms {
                view_rect: view,
                anchor: Vec4::new(gy, TERRAIN_OCCLUSION_BIAS_PX, enabled, 0.0),
                ground: Vec4::new(gz, 0.0, 0.0, 0.0),
            },
        ),
        (
            &mats.shadow,
            PlayerOcclusionUniforms {
                view_rect: view,
                anchor: Vec4::new(gz, TERRAIN_OCCLUSION_BIAS_PX, enabled, 1.0),
                ground: Vec4::new(gz, 0.0, 0.0, 0.0),
            },
        ),
    ];
    for (handle, uniforms) in wanted {
        let mut changed = false;
        if let Some(mat) = materials.get(handle) {
            changed = mat.uniforms != uniforms;
            if let Some(tex) = &view_tex {
                changed |= mat.occlusion_tex != *tex;
            }
        }
        if changed {
            if let Some(mut mat) = materials.get_mut(handle) {
                mat.uniforms = uniforms;
                if let Some(tex) = &view_tex {
                    mat.occlusion_tex = tex.clone();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occlusion_bias_is_positive_but_small() {
        assert!(TERRAIN_OCCLUSION_BIAS_PX > 0.0 && TERRAIN_OCCLUSION_BIAS_PX <= 2.0);
    }

    #[test]
    fn billboard_and_decal_elevation_formulas() {
        // Screen row 97, billboard feet on world row 120 → elevation 23.
        let screen_y = 97.0_f32;
        let base_world_y = 120.0_f32;
        let z_billboard = base_world_y - screen_y;
        assert_eq!(z_billboard, 23.0);
        // Shader form: base_world_y + world_y_up (Bevy y up = −screen_y).
        assert_eq!(base_world_y + (-screen_y), 23.0);
        // A decal ignores its row and uses the fixed ground elevation.
        let ground_z = 5.0_f32;
        assert!(ground_z <= z_billboard);
    }
}
