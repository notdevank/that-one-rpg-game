//! Loader and biome/variant lookup over the embedded G1 grass sprite atlas.
//!
//! All 60 project-owned grass sprites (10 biomes × 6 variants: short, lush, tall, seed,
//! clover, wide) are embedded at compile time via
//! [`crate::terrain::grass_data::GRASS_ATLAS_PNG`], so there is zero runtime disk I/O.
//! Lookup functions return a freshly cropped [`SpriteImage`] whose `base_offset_y` is the
//! number of ground-shadow rows below the base line.

use std::sync::OnceLock;

use terrain_engine::Biome;

use crate::terrain::art::SpriteImage;
use crate::terrain::grass_data::{
    GRASS_ATLAS_PNG, GRASS_ENTRIES, GRASS_VARIANT_COUNT, GrassMeta,
};

struct Atlas {
    w: u32,
    #[allow(dead_code)]
    h: u32,
    rgba: Vec<u8>,
}

fn atlas() -> &'static Atlas {
    static ATLAS: OnceLock<Atlas> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let img = image::load_from_memory_with_format(GRASS_ATLAS_PNG, image::ImageFormat::Png)
            .expect("embedded G1 grass atlas PNG must decode")
            .to_rgba8();
        let (w, h) = img.dimensions();
        Atlas {
            w,
            h,
            rgba: img.into_raw(),
        }
    })
}

fn crop(meta: &GrassMeta) -> SpriteImage {
    let a = atlas();
    let row_bytes = (meta.w as usize) * 4;
    let src_stride = (a.w as usize) * 4;
    let mut pixels = vec![0u8; (meta.w as usize) * (meta.h as usize) * 4];
    for row in 0..meta.h as usize {
        let sy = meta.y as usize + row;
        let sx = meta.x as usize * 4;
        let src_off = sy * src_stride + sx;
        let dst_off = row * row_bytes;
        pixels[dst_off..dst_off + row_bytes].copy_from_slice(&a.rgba[src_off..src_off + row_bytes]);
    }
    SpriteImage {
        width: meta.w as u32,
        height: meta.h as u32,
        pixels,
        base_offset_y: meta.base_offset_y as u32,
    }
}

/// Look up one exact G1 grass sprite by atlas biome key and variant.
///
/// `variant` wraps modulo [`GRASS_VARIANT_COUNT`] (6 variants per biome). Returns `None`
/// for an unknown biome key.
pub fn grass_sprite_by_key(biome_key: &str, variant: u8) -> Option<SpriteImage> {
    let v = variant % GRASS_VARIANT_COUNT;
    GRASS_ENTRIES
        .iter()
        .find(|e| e.biome == biome_key && e.variant == v)
        .map(crop)
}

/// Look up a G1 grass sprite for a terrain biome (same biome key strings as
/// [`crate::terrain::flora_atlas::biome_key`]). Variants wrap modulo 6.
pub fn grass_sprite_for(variant: u8, biome: Biome) -> Option<SpriteImage> {
    grass_sprite_by_key(crate::terrain::flora_atlas::biome_key(biome), variant)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::grass_data::GRASS_BIOME_KEYS;

    const MANIFEST: &str = include_str!("../../assets/grass/manifest.json");

    /// Read an integer field that follows `"<key>":` inside the manifest slice for one
    /// asset id (the manifest is generated flat per-asset; no JSON dependency in tests).
    fn manifest_int(asset_id: &str, key: &str) -> Option<u32> {
        let start = MANIFEST.find(&format!("\"id\": \"{asset_id}\""))?;
        let tail = &MANIFEST[start..];
        let end = tail.find("\"source\"").unwrap_or(tail.len()).min(900);
        let tail = &tail[..end];
        let kpos = tail.find(&format!("\"{key}\":"))?;
        let after = tail[kpos + key.len() + 3..].trim_start();
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    }

    #[test]
    fn every_biome_and_variant_returns_a_full_sprite() {
        for &key in GRASS_BIOME_KEYS {
            for v in 0..GRASS_VARIANT_COUNT {
                let spr = grass_sprite_by_key(key, v)
                    .unwrap_or_else(|| panic!("missing G1 grass sprite {key} v{v}"));
                assert!(
                    spr.width > 0 && spr.height > 0,
                    "{key} v{v}: empty dims {}x{}",
                    spr.width,
                    spr.height
                );
                assert_eq!(
                    spr.pixels.len(),
                    (spr.width * spr.height * 4) as usize,
                    "{key} v{v}: pixel buffer length"
                );
                let opaque = spr.pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
                assert!(opaque > 0, "{key} v{v}: sprite has no visible pixels");
                assert!(spr.base_offset_y >= 2, "{key} v{v}: no ground shadow rows");
            }
        }
    }

    #[test]
    fn sprite_dims_match_the_manifest() {
        assert_eq!(GRASS_ENTRIES.len(), 60, "expected 60 generated G1 sprites");
        for meta in GRASS_ENTRIES {
            let spr = crop(meta);
            let w = manifest_int(meta.id, "width").unwrap_or_else(|| panic!("{} not in manifest", meta.id));
            let h = manifest_int(meta.id, "height").unwrap_or_else(|| panic!("{} width missing", meta.id));
            let ax = manifest_int(meta.id, "atlas_x").unwrap_or_else(|| panic!("{} atlas_x missing", meta.id));
            let ay = manifest_int(meta.id, "atlas_y").unwrap_or_else(|| panic!("{} atlas_y missing", meta.id));
            let bo = manifest_int(meta.id, "base_offset_y").unwrap_or_else(|| panic!("{} base_offset_y missing", meta.id));
            assert_eq!(spr.width, w, "{} width vs manifest", meta.id);
            assert_eq!(spr.height, h, "{} height vs manifest", meta.id);
            assert_eq!((meta.x as u32, meta.y as u32), (ax, ay), "{} atlas position", meta.id);
            assert_eq!(spr.base_offset_y, bo, "{} base_offset_y", meta.id);
        }
    }

    #[test]
    fn crops_pixels_verbatim_from_the_decoded_atlas() {
        let a = atlas();
        for meta in GRASS_ENTRIES {
            let spr = crop(meta);
            let w = spr.width as usize;
            // Find the first non-transparent sprite pixel and compare it with the atlas.
            let (px, py) = spr
                .pixels
                .chunks_exact(4)
                .enumerate()
                .find_map(|(i, p)| (p[3] > 0).then_some((i % w, i / w)))
                .unwrap_or_else(|| panic!("{} has no opaque pixels", meta.id));
            let sx = meta.x as usize + px;
            let sy = meta.y as usize + py;
            let src = (sy * a.w as usize + sx) * 4;
            let dst = (py * w + px) * 4;
            assert_eq!(
                &spr.pixels[dst..dst + 4],
                &a.rgba[src..src + 4],
                "{} crop pixel ({px},{py}) differs from atlas",
                meta.id
            );
        }
    }

    #[test]
    fn lookups_are_deterministic_and_variants_wrap() {
        for &key in GRASS_BIOME_KEYS {
            let a = grass_sprite_by_key(key, 1).unwrap();
            let b = grass_sprite_by_key(key, 1).unwrap();
            assert_eq!(a.width, b.width);
            assert_eq!(a.pixels, b.pixels, "{key}: lookup is not deterministic");
            let wrapped = grass_sprite_by_key(key, 1 + GRASS_VARIANT_COUNT).unwrap();
            assert_eq!(wrapped.pixels, a.pixels, "{key}: variant must wrap modulo 6");
        }
        assert!(grass_sprite_by_key("NotABiome", 0).is_none());
    }

    #[test]
    fn every_terrain_biome_maps_to_a_sprite() {
        for biome in Biome::ALL {
            for v in 0..GRASS_VARIANT_COUNT {
                let spr = grass_sprite_for(v, biome)
                    .unwrap_or_else(|| panic!("{biome:?} v{v}: no G1 grass sprite"));
                let by_key = grass_sprite_by_key(
                    crate::terrain::flora_atlas::biome_key(biome),
                    v,
                )
                .unwrap();
                assert_eq!(spr.pixels, by_key.pixels, "{biome:?} v{v}: biome lookup mismatch");
            }
        }
    }
}
