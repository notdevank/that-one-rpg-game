//! Thin Bevy image adapter over the game's own authored prop sprites (`crate::terrain::art`).
//! Reuses `prop_sprite` and `biome_def` directly — zero external asset slicing here.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use terrain_engine::{Biome, PropKind, biome_def};

use crate::terrain::art::{SpriteImage, prop_sprite};

#[derive(Clone)]
pub struct SlicedSprite {
    pub handle: Handle<Image>,
    pub width: f32,
    pub height: f32,
    pub shadow_rows: f32,
}

#[derive(Resource)]
pub struct LabSprites {
    pub oak_0: SlicedSprite,
    pub oak_1: SlicedSprite,
    pub autumn_oak_0: SlicedSprite,
    pub autumn_oak_1: SlicedSprite,
    pub pine_0: SlicedSprite,
    pub pine_1: SlicedSprite,
    pub bush_0: SlicedSprite,
    pub bush_1: SlicedSprite,
    pub flower_0: SlicedSprite,
    pub flower_1: SlicedSprite,
    pub grass_0: SlicedSprite,
    pub grass_1: SlicedSprite,
    pub reeds_0: SlicedSprite,
    pub reeds_1: SlicedSprite,
    pub glowcap_0: SlicedSprite,
    pub glowcap_1: SlicedSprite,
}

fn sprite_to_image(spr: SpriteImage, label: &str, images: &mut Assets<Image>) -> SlicedSprite {
    let mut img = Image::new(
        Extent3d {
            width: spr.width,
            height: spr.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        spr.pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some(label.to_string().into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    SlicedSprite {
        handle: images.add(img),
        width: spr.width as f32,
        height: spr.height as f32,
        shadow_rows: spr.base_offset_y as f32,
    }
}

fn load_prop(
    kind: PropKind,
    variant: u8,
    biome: Biome,
    label: &str,
    images: &mut Assets<Image>,
) -> SlicedSprite {
    let def = biome_def(biome);
    sprite_to_image(prop_sprite(kind, variant, &def), label, images)
}

pub fn load_lab_sprites(images: &mut Assets<Image>) -> LabSprites {
    let meadow = Biome::EmeraldMeadow;
    let autumn = Biome::AutumnWoodland;
    let taiga = Biome::BorealTaiga;

    LabSprites {
        oak_0: load_prop(PropKind::Oak, 0, meadow, "lab_oak_0", images),
        oak_1: load_prop(PropKind::Oak, 1, meadow, "lab_oak_1", images),
        autumn_oak_0: load_prop(PropKind::AutumnOak, 0, autumn, "lab_autumn_oak_0", images),
        autumn_oak_1: load_prop(PropKind::AutumnOak, 1, autumn, "lab_autumn_oak_1", images),
        pine_0: load_prop(PropKind::Pine, 0, taiga, "lab_pine_0", images),
        pine_1: load_prop(PropKind::Pine, 1, taiga, "lab_pine_1", images),
        bush_0: load_prop(PropKind::Bush, 0, meadow, "lab_bush_0", images),
        bush_1: load_prop(PropKind::Bush, 1, meadow, "lab_bush_1", images),
        flower_0: load_prop(PropKind::FlowerClump, 0, meadow, "lab_flower_0", images),
        flower_1: load_prop(PropKind::FlowerClump, 1, meadow, "lab_flower_1", images),
        grass_0: load_prop(PropKind::GrassTuft, 0, meadow, "lab_grass_0", images),
        grass_1: load_prop(PropKind::GrassTuft, 1, meadow, "lab_grass_1", images),
        reeds_0: load_prop(PropKind::Reeds, 0, meadow, "lab_reeds_0", images),
        reeds_1: load_prop(PropKind::Reeds, 1, meadow, "lab_reeds_1", images),
        glowcap_0: load_prop(PropKind::Glowcap, 0, meadow, "lab_glowcap_0", images),
        glowcap_1: load_prop(PropKind::Glowcap, 1, meadow, "lab_glowcap_1", images),
    }
}
