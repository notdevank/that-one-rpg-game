//! Loader and lookup helpers for the imported rock library.
//!
//! Two external packs are normalised to the project's R3 rock look by
//! `tools/rock_import/build_imported_library.py` with the calm recipe: source stone tones keep
//! their order, are rescaled into the 20th-90th percentile interior luminance band of the
//! biome's own R3 rocks and snapped to the nearest R3 ramp tone (3-5 flat tones that keep the
//! source's form shading — dark front/base faces, lit tops — without hi slabs or black pits),
//! the source's own silhouette rim is recoloured in place to a softened warm-umber outline
//! (single 1 px line, no extra ring), and the R3 three-step contact shadow band (RGB 12,18,28;
//! alpha 122/78/42; 4 rows) is appended (`base_offset_y = 4`). Gem ramps (ice, amethyst) and
//! accent ramps (moss, snow, lava, gold, ore) keep their full mapping.
//!
//! Only medium/large rock sprites are imported. The packs' tiny 5-18 px pebble bits and
//! shore-stone pieces read as flat 2D tiles in our 3/4 top-down world, so **pebble scatter,
//! shore stones and small riffle stones stay the project's own R3 / procedural art**.
//!
//! * **Klyssilla — Rocks (32×32 top-down)** (`https://klyssilla.itch.io/rocks-asset-pack-32x32`):
//!   land scatter pieces (small stone pairs/clusters, big boulder piles) per biome, plus the
//!   water bank (clusters and B-layout ledges; small stones omitted). Personal/commercial use
//!   allowed, modify OK, no resale/redistribution; the raw sheet stays outside the repo.
//! * **Yavuz — Isometric Rock Pack** (`https://arsden.itch.io/isometric-rock-pack-1000-unique-pixel-art-rocks`,
//!   CC0): curated 1:1 boulders, 50 %-smart-downsampled outcrops, giant formations and special
//!   ore/lava/crystal/ruin landmarks.
//!
//! The embedded atlas (`assets/rocks/imported_atlas.png`, 1024×780, 188 sprites) is compiled
//! in via [`crate::terrain::rock_import_data`], so there is zero runtime disk I/O.
//!
//! * [`scatter_override`] — `PropKind::Rock` scatter variant (`0..20`) → imported sprite for
//!   the biome, called from [`crate::terrain::rock_atlas::rock_sprite_for`]. The R3 class and
//!   solidity tables stay authoritative (same size class per variant). Pebble slots (v4, v11,
//!   ...) and the spire slot stay R3.
//! * [`water_rock_sprite`] — scene-keyed in-water clusters/ledges used by
//!   `smooth_terrain::world_life` for medium/large water rocks; small stones fall back to the
//!   procedural `water.rs` composer. The cyan waterline rims of the source pack are stripped;
//!   the existing `submerge_water_rock` pass draws the waterline cut, tinted submerged rows and
//!   the foam collar in the game's own water palette.
//! * [`special_sprite`] / [`coastal_sprite`] — extra special-formations and coastal ledge pools
//!   mixed into [`crate::terrain::rock_atlas::special_rock_sprite`] /
//!   [`crate::terrain::rock_atlas::coastal_rock_sprite`].

use std::sync::OnceLock;

use crate::terrain::art::SpriteImage;
use crate::terrain::rock_import_data::{
    IMPORTED_ROCK_ATLAS_H, IMPORTED_ROCK_ATLAS_PNG, IMPORTED_ROCK_ATLAS_W, IMPORTED_ROCK_ENTRIES,
    IMPORTED_SCATTER, ImportedRockMeta,
};

struct Atlas {
    w: u32,
    rgba: Vec<u8>,
}

fn atlas() -> &'static Atlas {
    static ATLAS: OnceLock<Atlas> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let img = image::load_from_memory_with_format(IMPORTED_ROCK_ATLAS_PNG, image::ImageFormat::Png)
            .expect("embedded imported rock atlas PNG must decode")
            .to_rgba8();
        let (w, h) = img.dimensions();
        debug_assert_eq!((w, h), (IMPORTED_ROCK_ATLAS_W, IMPORTED_ROCK_ATLAS_H));
        Atlas { w, rgba: img.into_raw() }
    })
}

fn crop(meta: &ImportedRockMeta) -> SpriteImage {
    let a = atlas();
    let row_bytes = (meta.w * 4) as usize;
    let src_stride = (a.w * 4) as usize;
    let mut pixels = vec![0u8; (meta.w * meta.h * 4) as usize];
    for row in 0..meta.h {
        let sy = (meta.y + row) as usize;
        let sx = (meta.x * 4) as usize;
        let src_off = sy * src_stride + sx;
        let dst_off = row as usize * row_bytes;
        pixels[dst_off..dst_off + row_bytes].copy_from_slice(&a.rgba[src_off..src_off + row_bytes]);
    }
    SpriteImage { width: meta.w, height: meta.h, pixels, base_offset_y: meta.base_offset_y }
}

/// All imported entries in atlas order.
pub fn all_imported_entries() -> &'static [ImportedRockMeta] {
    IMPORTED_ROCK_ENTRIES
}

/// Look up one imported sprite by ID (e.g. `"imp_emeraldmeadow_pile_main"`).
pub fn imported_rock_by_id(id: &str) -> Option<SpriteImage> {
    IMPORTED_ROCK_ENTRIES.iter().find(|e| e.id == id).map(crop)
}

/// `PropKind::Rock` scatter override for `biome_key` + `variant` (0..20), if one exists.
///
/// Returns `None` when the biome keeps its R3 sprite for that slot. The R3 size-class and
/// solidity tables remain authoritative: every override sits in the same class slot.
pub fn scatter_override(biome_key: &str, variant: u8) -> Option<SpriteImage> {
    let v = variant % 20;
    IMPORTED_SCATTER
        .iter()
        .find(|(b, var, _)| *b == biome_key && *var == v)
        .map(|(_, _, idx)| crop(&IMPORTED_ROCK_ENTRIES[*idx as usize]))
}

fn pool_pick(group: &str, biome: &str, bucket: &str, seed: u64) -> Option<SpriteImage> {
    let pool: Vec<&ImportedRockMeta> = IMPORTED_ROCK_ENTRIES
        .iter()
        .filter(|e| e.group == group && e.biome == biome && e.bucket == bucket)
        .collect();
    if pool.is_empty() {
        None
    } else {
        Some(crop(pool[(seed as usize) % pool.len()]))
    }
}

/// `Ocean` shares the `Beach` coastal rock bank.
fn scene_key(scene: &str) -> &str {
    if scene == "Ocean" { "Beach" } else { scene }
}

/// Imported in-water rock sprite for a water scene (`"Beach"`, `"Ocean"`, `"Pond"`,
/// `"Cenote"`, `"River"`, `"Swamp"`), or `None` to fall back to the procedural composer.
///
/// `width_px` is the procedural size class the caller picked (10..28): small stones
/// (`<= 16`) and riffle/plunge/coast classes return `None` (project art), clusters cover
/// 17..22 and clusters/ledges cover river pools (`> 22`).
pub fn water_rock_sprite(scene: &str, width_px: i32, seed: u64) -> Option<SpriteImage> {
    if width_px <= 16 {
        return None;
    }
    let key = scene_key(scene);
    let buckets: &[&str] = if width_px <= 22 {
        &["water_cluster"]
    } else {
        &["water_big", "water_cluster"]
    };
    buckets.iter().find_map(|b| pool_pick("water", key, b, seed))
}

/// Number of imported `Special` formation sprites.
pub fn special_len() -> usize {
    IMPORTED_ROCK_ENTRIES.iter().filter(|e| e.group == "special").count()
}

/// Imported `Special` formation sprite (cycles the pool).
pub fn special_sprite(variant: u8) -> Option<SpriteImage> {
    let pool: Vec<&ImportedRockMeta> =
        IMPORTED_ROCK_ENTRIES.iter().filter(|e| e.group == "special").collect();
    if pool.is_empty() {
        None
    } else {
        Some(crop(pool[variant as usize % pool.len()]))
    }
}

/// Number of imported coastal ledge/cluster sprites.
pub fn coastal_len() -> usize {
    IMPORTED_ROCK_ENTRIES.iter().filter(|e| e.group == "coastal").count()
}

/// Imported coastal shore sprite (cycles the pool).
pub fn coastal_sprite(variant: u8) -> Option<SpriteImage> {
    let pool: Vec<&ImportedRockMeta> =
        IMPORTED_ROCK_ENTRIES.iter().filter(|e| e.group == "coastal").collect();
    if pool.is_empty() {
        None
    } else {
        Some(crop(pool[variant as usize % pool.len()]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_well_formed(s: &SpriteImage, what: &str) {
        assert_eq!(s.pixels.len(), (s.width * s.height * 4) as usize, "{what}: pixel buffer");
        assert!(s.width > 0 && s.height > 0, "{what}: empty");
        assert!(s.base_offset_y >= 2 && s.base_offset_y < s.height, "{what}: base offset");
        assert!(
            s.pixels.chunks_exact(4).all(|p| match p[3] {
                0 => p[0] == 0 && p[1] == 0 && p[2] == 0,
                255 => true,
                _ => p[0] == 12 && p[1] == 18 && p[2] == 28,
            }),
            "{what}: alpha/shadow contract"
        );
        // the contact row right above the shadow band holds opaque art
        let row = (s.height - 1 - s.base_offset_y) as usize;
        assert!(
            (0..s.width as usize).any(|x| s.pixels[(row * s.width as usize + x) * 4 + 3] == 255),
            "{what}: contact row must carry opaque art"
        );
    }

    #[test]
    fn imported_entries_all_decode_and_pass_the_alpha_contract() {
        assert_eq!(all_imported_entries().len(), 188);
        for e in all_imported_entries() {
            let s = imported_rock_by_id(e.id).unwrap_or_else(|| panic!("{} must load", e.id));
            assert_eq!((s.width, s.height), (e.w, e.h), "{}", e.id);
            assert_well_formed(&s, e.id);
        }
        assert!(imported_rock_by_id("does_not_exist").is_none());
    }

    #[test]
    fn scatter_overrides_cover_every_biome_and_keep_the_class_sizes() {
        for biome in [
            "EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh",
            "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock",
        ] {
            let mut variants = Vec::new();
            for v in 0..20u8 {
                let slot_class = crate::terrain::rock_atlas::rock_scatter_size_class(v);
                if let Some(s) = scatter_override(biome, v) {
                    let what = format!("{biome} v{v}");
                    assert_well_formed(&s, &what);
                    // imported overrides must stay inside a sane window for their R3 slot class
                    let (wmin, wmax, hmin, hmax) = match slot_class {
                        "pebble" => (18, 32, 14, 24),
                        "small" => (18, 44, 16, 40),
                        "boulder" => (42, 60, 34, 60),
                        "outcrop" => (58, 84, 32, 60),
                        "giant" => (90, 128, 70, 124),
                        _ => (18, 128, 14, 124),
                    };
                    assert!(
                        (wmin..=wmax).contains(&s.width) && (hmin..=hmax).contains(&s.height),
                        "{what}: {}x{} outside expected {slot_class} window",
                        s.width, s.height
                    );
                    variants.push(v);
                }
            }
            assert!(
                variants.len() >= 8,
                "{biome}: expected imported scatter overrides, got {variants:?}"
            );
            // the old R3 round smooth/eroded slots are replaced by imported rocks:
            // v14 small pair, v17 pile, v19 second Yavuz boulder
            for v in [13u8, 14, 17, 19] {
                assert!(variants.contains(&v), "{biome}: v{v} must be an imported override");
            }
            // pebble slots stay project-owned R3 pebbles (the packs' tiny bits read as flat 2D tiles)
            for v in [1u8, 4, 8, 11, 15] {
                assert!(scatter_override(biome, v).is_none(), "{biome} v{v} pebble stays R3");
            }
            // pebbles / small slots stay walk-through; solid slots stay solid
            for v in &variants {
                let class = crate::terrain::rock_atlas::rock_scatter_size_class(*v);
                let solid = crate::terrain::rock_atlas::rock_scatter_is_solid(*v);
                assert_eq!(solid, matches!(class, "boulder" | "outcrop" | "spire" | "giant"));
            }
        }
        assert!(scatter_override("NoSuchBiome", 3).is_none());
        assert!(scatter_override("EmeraldMeadow", 16).is_none(), "spire slot stays R3");
    }

    #[test]
    fn water_banks_have_clusters_for_every_scene_and_keep_small_stones_procedural() {
        for scene in ["Beach", "Ocean", "Pond", "Cenote", "River", "Swamp"] {
            for w in [18, 22, 26] {
                let s = water_rock_sprite(scene, w, 42).expect("water cluster/ledge sprite");
                assert_well_formed(&s, &format!("{scene} water w{w}"));
                assert!(s.width >= 24, "{scene} w{w}: imported water rocks stay medium/large");
            }
            for w in [10, 12, 16] {
                assert!(
                    water_rock_sprite(scene, w, 7).is_none(),
                    "{scene} w{w}: small water stones stay procedural"
                );
            }
        }
        assert!(water_rock_sprite("NoSuchScene", 26, 1).is_none());
    }

    #[test]
    fn scatter_never_shows_the_old_round_smooth_sprites() {
        use crate::terrain::rock_atlas::{rock_by_biome_and_class, rock_sprite_for};
        for biome in [
            terrain_engine::Biome::EmeraldMeadow,
            terrain_engine::Biome::AutumnWoodland,
            terrain_engine::Biome::BorealTaiga,
            terrain_engine::Biome::SnowyAlpine,
            terrain_engine::Biome::GloamfenMarsh,
            terrain_engine::Biome::SunlitSavanna,
            terrain_engine::Biome::SunbakedDesert,
            terrain_engine::Biome::Rainforest,
            terrain_engine::Biome::HighlandRock,
        ] {
            let smooth: Vec<Vec<u8>> = [
                rock_by_biome_and_class(biome, "pebble", 4).expect("smooth pebble"),
                rock_by_biome_and_class(biome, "small", 4).expect("smooth small"),
                rock_by_biome_and_class(biome, "boulder", 4).expect("smooth boulder"),
                rock_by_biome_and_class(biome, "boulder", 5).expect("eroded boulder"),
                rock_by_biome_and_class(biome, "giant", 3).expect("whaleback giant"),
            ]
            .into_iter()
            .map(|s| s.pixels)
            .collect();
            for v in 0..20u8 {
                let s = rock_sprite_for(v, biome);
                assert!(
                    !smooth.iter().any(|p| *p == s.pixels),
                    "{biome:?} v{v} still returns an old round smooth/eroded sprite"
                );
            }
            // wrapped variants (>= 20) must not re-introduce them either
            for v in 20..40u8 {
                let s = rock_sprite_for(v, biome);
                assert!(
                    !smooth.iter().any(|p| *p == s.pixels),
                    "{biome:?} v{v} (wrapped) still returns an old round smooth/eroded sprite"
                );
            }
        }
    }

    #[test]
    fn special_and_coastal_pools_are_populated() {
        assert!(special_len() >= 10);
        assert!(coastal_len() >= 10);
        for v in 0..special_len() as u8 {
            assert_well_formed(&special_sprite(v).unwrap(), "special");
        }
        for v in 0..coastal_len() as u8 {
            assert_well_formed(&coastal_sprite(v).unwrap(), "coastal");
        }
    }
}
