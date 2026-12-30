//! Art bridge for the smooth-terrain showcase.
//!
//! Reuses the shared pixel sprites in [`crate::terrain::art`] read-only (explorer frames,
//! ground shadow, the 14 prop kinds), mapping the smooth-terrain biome / prop enums onto
//! the classic ones so the explorer and props keep exactly the same look.

use crate::terrain::art as classic;
use terrain_engine::{Biome as ClassicBiome, PropKind as ClassicPropKind, biome_def};
use terrain_smooth::{Biome, PropKind};

pub use crate::terrain::art::{Facing, SpriteImage};

/// Smooth-terrain biome → classic biome (same nine identities, used for prop art).
pub fn art_biome(b: Biome) -> ClassicBiome {
    match b {
        Biome::EmeraldMeadow => ClassicBiome::EmeraldMeadow,
        Biome::AutumnWoodland => ClassicBiome::AutumnWoodland,
        Biome::BorealTaiga => ClassicBiome::BorealTaiga,
        Biome::SnowyAlpine => ClassicBiome::SnowyAlpine,
        Biome::GloamfenMarsh => ClassicBiome::GloamfenMarsh,
        Biome::SunlitSavanna => ClassicBiome::SunlitSavanna,
        Biome::SunbakedDesert => ClassicBiome::SunbakedDesert,
        Biome::Rainforest => ClassicBiome::Rainforest,
        Biome::HighlandRock => ClassicBiome::HighlandRock,
    }
}

/// Smooth-terrain prop kind → classic prop kind (same 14 identities).
pub fn art_prop_kind(k: PropKind) -> ClassicPropKind {
    match k {
        PropKind::Oak => ClassicPropKind::Oak,
        PropKind::AutumnOak => ClassicPropKind::AutumnOak,
        PropKind::Pine => ClassicPropKind::Pine,
        PropKind::SnowPine => ClassicPropKind::SnowPine,
        PropKind::Acacia => ClassicPropKind::Acacia,
        PropKind::JungleTree => ClassicPropKind::JungleTree,
        PropKind::DeadTree => ClassicPropKind::DeadTree,
        PropKind::Cactus => ClassicPropKind::Cactus,
        PropKind::Rock => ClassicPropKind::Rock,
        PropKind::Bush => ClassicPropKind::Bush,
        PropKind::FlowerClump => ClassicPropKind::FlowerClump,
        PropKind::GrassTuft => ClassicPropKind::GrassTuft,
        PropKind::Reeds => ClassicPropKind::Reeds,
        PropKind::Glowcap => ClassicPropKind::Glowcap,
    }
}

/// Prop sprite in the biome's classic prop palette (V6 flora atlas).
///
/// Trees are authored natively at hero size in the V6 flora atlas (graded classes:
/// sapling ≈72 px, small ≈110, medium ≈142, tall ≈172, giant ≈204 px tall), so no
/// runtime upscaling is applied — every pixel is authored pixel art. Bushes, rocks,
/// cacti, reeds, flowers and glowcaps keep their authored V5/V6 sizes.
pub fn prop_sprite(kind: PropKind, variant: u8, biome: Biome) -> SpriteImage {
    let def = biome_def(art_biome(biome));
    classic::prop_sprite(art_prop_kind(kind), variant, def)
}

/// Explorer frame from the World Build pack Body_A 20×32 set (legacy 2-frame wrapper: idle / walk).
pub fn player_frame(facing: Facing, frame: u8) -> SpriteImage {
    crate::player_art::legacy_frame(facing, frame)
}

/// Grounded soft explorer contact shadow (18×6).
pub fn player_shadow() -> SpriteImage {
    crate::player_art::shadow_frame(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_prop_kind_and_biome_maps_to_a_sprite() {
        for b in Biome::ALL {
            for k in PropKind::ALL {
                for v in 0..k.variant_count() {
                    let s = prop_sprite(k, v, b);
                    assert!(s.width > 0 && s.height > 0);
                    assert_eq!(s.pixels.len(), (s.width * s.height * 4) as usize);
                }
            }
        }
    }

    #[test]
    fn player_frames_and_shadow_exist() {
        for f in Facing::ALL {
            for frame in 0..2 {
                let s = player_frame(f, frame);
                assert_eq!((s.width, s.height), (20, 32));
            }
        }
        let sh = player_shadow();
        assert_eq!((sh.width, sh.height), (18, 6));
    }

    #[test]
    fn trees_are_native_hero_sized_without_upscaling() {
        // V6 flora atlas: trees are drawn natively at their hero sizes (graded height
        // classes from ~72 px saplings up to ~214 px giants). The bridge must pass them
        // through untouched instead of rescaling every variant to one tall size.
        let tree_kinds = [
            PropKind::Oak,
            PropKind::AutumnOak,
            PropKind::Pine,
            PropKind::SnowPine,
            PropKind::Acacia,
            PropKind::JungleTree,
            PropKind::DeadTree,
        ];
        for kind in tree_kinds {
            for v in 0..kind.variant_count() {
                for b in Biome::ALL {
                    let s = prop_sprite(kind, v, b);
                    let native = classic::prop_sprite(art_prop_kind(kind), v, biome_def(art_biome(b)));
                    assert_eq!((s.width, s.height), (native.width, native.height), "{kind:?} v{v} in {b:?} was rescaled");
                    assert_eq!(s.pixels, native.pixels, "{kind:?} v{v} in {b:?} pixels changed");
                    assert!(
                        (64..=232).contains(&s.height),
                        "{kind:?} v{v} in {b:?}: height {} outside 64..=232",
                        s.height
                    );
                    assert!(
                        (50..=290).contains(&s.width),
                        "{kind:?} v{v} in {b:?}: width {} outside 50..=290",
                        s.width
                    );
                    assert!(s.base_offset_y >= 3 && s.base_offset_y <= 16);
                }
            }
        }
        // Only trees are big: undergrowth, rocks, cacti and reeds stay small.
        for kind in [
            PropKind::Cactus,
            PropKind::Rock,
            PropKind::Bush,
            PropKind::FlowerClump,
            PropKind::GrassTuft,
            PropKind::Reeds,
            PropKind::Glowcap,
        ] {
            for v in 0..kind.variant_count() {
                for b in Biome::ALL {
                    let s = prop_sprite(kind, v, b);
                    assert!(
                        s.height <= 140,
                        "{kind:?} v{v} in {b:?} should not be tree-sized (height {})",
                        s.height
                    );
                }
            }
        }
    }
}
