//! Loader and lookup helpers over the embedded R1 rock / boulder atlas.
//!
//! All 266 original project-owned sprites -- 225 biome rocks across 9 biomes, 23 Coastal
//! shore rocks, and 18 Special ore / crystal / landmark formations -- are embedded at
//! compile time via [`crate::terrain::rock_data::ROCK_ATLAS_PNG`], so there is zero
//! runtime disk I/O.  Lookup functions return a freshly cropped [`SpriteImage`] whose
//! `base_offset_y` is the number of contact-shadow rows below the base line.
//!
//! Two art families live side by side:
//! * **faceted crags** (the original 216 IDs): hard low-poly planar faces, and
//! * **smooth / eroded boulders** (R1.2, 50 IDs with `_smooth`, `_eroded`, `_tideworn`
//!   or `_whaleback` suffixes): rounded water-worn rocks with banded cel shading.
//!
//! Standard `PropKind::Rock` scatter calls [`rock_sprite_for`], which first consults the
//! imported Klyssilla / curated Yavuz overrides (`crate::terrain::rock_import::scatter_override`)
//! and then walks the 20-slot [`ROCK_SCATTER_SLOTS`] R3 mix: pebbles, small rocks, boulders and outcrops dominate,
//! with the old round smooth/eroded family replaced (its slots are imported, and any remaining
//! smooth hit falls back to the faceted R3 sprite of the same class),
//! natural spires and giant formations appear occasionally, and the class pools mix
//! both families (the boulder slots include the smooth and eroded boulders).  Use
//! [`smooth_rock_sprite_for`] when a spot specifically wants a soft rounded rock.
//! Specific landmarks, Coastal shore rocks, ores, crystals, and exact size classes are
//! exposed through [`rock_by_biome_and_class`], [`rock_by_id`], [`coastal_rock_sprite`]
//! and [`special_rock_sprite`].

use std::sync::OnceLock;

use crate::terrain::art::SpriteImage;
use crate::terrain::rock_data::{RockMeta, ROCK_ATLAS_PNG, ROCK_ENTRIES};

struct Atlas {
    w: u32,
    #[allow(dead_code)]
    h: u32,
    rgba: Vec<u8>,
}

fn atlas() -> &'static Atlas {
    static ATLAS: OnceLock<Atlas> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let img = image::load_from_memory_with_format(ROCK_ATLAS_PNG, image::ImageFormat::Png)
            .expect("embedded R1 rock atlas PNG must decode")
            .to_rgba8();
        let (w, h) = img.dimensions();
        Atlas {
            w,
            h,
            rgba: img.into_raw(),
        }
    })
}

fn crop(meta: &RockMeta) -> SpriteImage {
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
    SpriteImage {
        width: meta.w,
        height: meta.h,
        pixels,
        base_offset_y: meta.base_offset_y,
    }
}

/// A type that can name one of the nine climate biomes.
///
/// Implemented for both `terrain_engine::Biome` (classic terrain) and
/// `terrain_smooth::Biome` (smooth heightfield showcase), so the atlas works with
/// whichever biome type the caller already has in hand.
pub trait RockBiome {
    fn rock_biome_key(self) -> &'static str;
}

impl RockBiome for terrain_engine::Biome {
    fn rock_biome_key(self) -> &'static str {
        match self {
            terrain_engine::Biome::EmeraldMeadow => "EmeraldMeadow",
            terrain_engine::Biome::AutumnWoodland => "AutumnWoodland",
            terrain_engine::Biome::BorealTaiga => "BorealTaiga",
            terrain_engine::Biome::SnowyAlpine => "SnowyAlpine",
            terrain_engine::Biome::GloamfenMarsh => "GloamfenMarsh",
            terrain_engine::Biome::SunlitSavanna => "SunlitSavanna",
            terrain_engine::Biome::SunbakedDesert => "SunbakedDesert",
            terrain_engine::Biome::Rainforest => "Rainforest",
            terrain_engine::Biome::HighlandRock => "HighlandRock",
        }
    }
}

impl RockBiome for terrain_smooth::Biome {
    fn rock_biome_key(self) -> &'static str {
        match self {
            terrain_smooth::Biome::EmeraldMeadow => "EmeraldMeadow",
            terrain_smooth::Biome::AutumnWoodland => "AutumnWoodland",
            terrain_smooth::Biome::BorealTaiga => "BorealTaiga",
            terrain_smooth::Biome::SnowyAlpine => "SnowyAlpine",
            terrain_smooth::Biome::GloamfenMarsh => "GloamfenMarsh",
            terrain_smooth::Biome::SunlitSavanna => "SunlitSavanna",
            terrain_smooth::Biome::SunbakedDesert => "SunbakedDesert",
            terrain_smooth::Biome::Rainforest => "Rainforest",
            terrain_smooth::Biome::HighlandRock => "HighlandRock",
        }
    }
}

/// All metadata records embedded in the R1 rock atlas, sorted by
/// `(biome, size_class, id)`.
pub fn all_rock_entries() -> &'static [RockMeta] {
    ROCK_ENTRIES
}

/// Look up one exact rock / ore / crystal / landmark sprite by ID
/// (e.g. `"rock_meadow_boulder_split"`, `"ore_gold_outcrop"`, `"crystal_cyan_arcane"`,
/// `"landmark_basalt_columns"`).
pub fn rock_by_id(id: &str) -> Option<SpriteImage> {
    ROCK_ENTRIES.iter().find(|e| e.id == id).map(crop)
}

/// True for the R1.2 smooth / eroded family (rounded water-worn rocks).
fn is_smooth_id(id: &str) -> bool {
    id.contains("_smooth") || id.contains("_eroded") || id.contains("_whaleback") || id.contains("_tideworn")
}

/// Class pool for one biome, ordered **faceted crags first, smooth/eroded entries last**
/// (each group in atlas order).  This keeps the pre-R1.2 faceted indices stable while
/// smooth variants sit at the tail of each class.
fn ordered_class_pool<'a>(biome_key: &str, size_class: &str) -> Vec<&'a RockMeta> {
    let mut pool: Vec<&RockMeta> = ROCK_ENTRIES
        .iter()
        .filter(|e| e.biome == biome_key && e.size_class == size_class)
        .collect();
    // stable sort: faceted (false) before smooth (true)
    pool.sort_by_key(|e| is_smooth_id(e.id));
    pool
}

/// Look up a sprite by raw biome key (`"EmeraldMeadow"`, ..., `"HighlandRock"`,
/// `"Coastal"`, `"Special"`) and size class (`"pebble"`, `"small"`, `"boulder"`,
/// `"outcrop"`, `"spire"`, `"giant"`).
///
/// Pools are ordered faceted crags first, then the smooth / eroded boulders, so the
/// original faceted indices are unchanged.  Variants wrap deterministically around the
/// pool.  Returns `None` when the `(biome, size_class)` pair has no sprites.
pub fn rock_by_biome_key_and_class(biome_key: &str, size_class: &str, variant: u8) -> Option<SpriteImage> {
    let pool = ordered_class_pool(biome_key, size_class);
    if pool.is_empty() {
        return None;
    }
    Some(crop(pool[(variant as usize) % pool.len()]))
}

/// Biome-typed lookup for one size class, e.g.
/// `rock_by_biome_and_class(Biome::SnowyAlpine, "spire", 0)`.
///
/// Size classes: `"pebble"`, `"small"`, `"boulder"`, `"outcrop"`, `"spire"`, `"giant"`.
/// Pools per biome: 5 pebbles (4 faceted + 1 smooth), 5 small (4 + 1), 6 boulders
/// (4 faceted + 2 smooth/eroded), 3 outcrops, 2 spires, 4 giants (3 faceted +
/// 1 whaleback).  Smooth entries are appended after the faceted ones: e.g. pebble 4,
/// small 4, boulder 4 & 5, giant 3.  Coastal pools are 4 / 4 / 6 / 3 / 3 / 3.
pub fn rock_by_biome_and_class<B: RockBiome>(
    biome: B,
    size_class: &str,
    variant: u8,
) -> Option<SpriteImage> {
    rock_by_biome_key_and_class(biome.rock_biome_key(), size_class, variant)
}

/// A Coastal shore-rock sprite (23 bespoke sprites: wave-worn cobbles, barnacled
/// boulders, tidepool hollows, sea ledges, limestone sea stacks, the giant sea arch
/// and the mega sea stack islet, plus 5 smooth tide-worn pebbles / cobbles / boulders /
/// whaleback).
pub fn coastal_rock_sprite(variant: u8) -> SpriteImage {
    let pool: Vec<&RockMeta> = ROCK_ENTRIES.iter().filter(|e| e.biome == "Coastal").collect();
    if pool.is_empty() {
        return crop(&ROCK_ENTRIES[0]);
    }
    let imported = crate::terrain::rock_import::coastal_len();
    let total = pool.len() + imported;
    let v = (variant as usize) % total;
    if v < pool.len() {
        crop(pool[v])
    } else {
        crate::terrain::rock_import::coastal_sprite((v - pool.len()) as u8)
            .unwrap_or_else(|| crop(pool[0]))
    }
}

/// A Special-geology sprite (ore outcrops, crystal clusters, geodes, landmark
/// formations).  For a specific one (e.g. `"crystal_cyan_arcane"`) prefer
/// [`rock_by_id`].
pub fn special_rock_sprite(variant: u8) -> Option<SpriteImage> {
    let pool: Vec<&RockMeta> = ROCK_ENTRIES.iter().filter(|e| e.biome == "Special").collect();
    if pool.is_empty() {
        return None;
    }
    let imported = crate::terrain::rock_import::special_len();
    let total = pool.len() + imported;
    let v = (variant as usize) % total;
    if v < pool.len() {
        Some(crop(pool[v]))
    } else {
        Some(
            crate::terrain::rock_import::special_sprite((v - pool.len()) as u8)
                .unwrap_or_else(|| crop(pool[0])),
        )
    }
}

/// Weighted 20-slot scatter table for `PropKind::Rock` (matches
/// `PropKind::Rock::variant_count() == 20`).  The second value is the index inside the
/// class pool, where faceted crags come first and the smooth / eroded entries sit at
/// the tail (see [`rock_by_biome_key_and_class`]):
/// - 5 pebbles: 4 faceted + 1 smooth pebble pile
/// - 5 small rocks: 4 faceted + 1 smooth cobble
/// - 6 boulders: 4 faceted + 1 smooth boulder + 1 eroded twin boulder
/// - 2 outcrops (third via helper), 1 spire, 1 giant formation
///
/// So ordinary terrain stays grounded in pebbles/small/boulders/outcrops while mixing
/// chunky crag rocks and soft rounded boulders, and players occasionally stumble across
/// natural spires and giant formations (the whaleback giants are class index 3 and the
/// remaining entries are reachable through the typed helpers).
pub const ROCK_SCATTER_SLOTS: [(&str, u8); 20] = [
    ("small", 0),
    ("pebble", 0),
    ("boulder", 0),
    ("small", 1),
    ("pebble", 1),
    ("boulder", 1),
    ("outcrop", 0),
    ("small", 2),
    ("pebble", 2),
    ("boulder", 2),
    ("small", 3),
    ("pebble", 3),
    ("outcrop", 1),
    ("boulder", 3),
    ("small", 4),
    ("pebble", 4),
    ("spire", 0),
    ("boulder", 4),
    ("giant", 0),
    ("boulder", 5),
];

/// Atlas size class (`"pebble"`, `"small"`, `"boulder"`, `"outcrop"`, `"spire"`,
/// `"giant"`) drawn by one `PropKind::Rock` scatter variant.
pub fn rock_scatter_size_class(variant: u8) -> &'static str {
    ROCK_SCATTER_SLOTS[variant as usize % ROCK_SCATTER_SLOTS.len()].0
}

/// True when a `PropKind::Rock` scatter variant is a solid obstacle. Only boulders and
/// larger formations block walking; atlas `pebble` and `small` rocks are decoration and
/// must stay passable (no collider).
pub fn rock_scatter_is_solid(variant: u8) -> bool {
    matches!(
        rock_scatter_size_class(variant),
        "boulder" | "outcrop" | "spire" | "giant"
    )
}

/// Pick the [`RockMeta`] for a scatter variant without copying pixels.
fn scatter_meta<'a>(biome_key: &str, variant: u8) -> Option<&'a RockMeta> {
    let v = variant as usize;
    let (size_class, base_inner) = ROCK_SCATTER_SLOTS[v % ROCK_SCATTER_SLOTS.len()];
    let inner = base_inner.wrapping_add((v / ROCK_SCATTER_SLOTS.len()) as u8);
    let pool = ordered_class_pool(biome_key, size_class);
    if pool.is_empty() {
        return None;
    }
    Some(pool[(inner as usize) % pool.len()])
}

/// A smooth / eroded rock for `biome`: cycles the 5 water-worn entries (smooth
/// pebble pile, smooth cobble, smooth boulder, eroded twin boulder, whaleback dome).
/// Falls back to [`rock_sprite_for`] if a biome had no smooth entries.
pub fn smooth_rock_sprite_for<B: RockBiome + Copy>(variant: u8, biome: B) -> SpriteImage {
    let bkey = biome.rock_biome_key();
    let pool: Vec<&RockMeta> = ROCK_ENTRIES
        .iter()
        .filter(|e| e.biome == bkey && is_smooth_id(e.id))
        .collect();
    if pool.is_empty() {
        return rock_sprite_for(variant, biome);
    }
    crop(pool[(variant as usize) % pool.len()])
}

/// Deterministic biome-aware scatter lookup for `PropKind::Rock`.
///
/// Maps `variant` through [`ROCK_SCATTER_SLOTS`]: pebbles/small/boulders/outcrops
/// dominate, with rare spires and giants.  The class pools mix chunky faceted crags
/// with the smooth / eroded boulders (see the slot table), so a biome's scatter
/// includes both families.  Falls back to any available biome rock if a class pool
/// were ever missing.
pub fn rock_sprite_for<B: RockBiome>(variant: u8, biome: B) -> SpriteImage {
    let bkey = biome.rock_biome_key();
    if let Some(imported) = crate::terrain::rock_import::scatter_override(bkey, variant) {
        return imported;
    }
    if let Some(meta) = scatter_meta(bkey, variant) {
        if !is_smooth_id(meta.id) {
            return crop(meta);
        }
        // The old round smooth / eroded family is replaced in world scatter: its slots are
        // taken by imported Klyssilla / Yavuz rocks (v14, v17, v19) and this guard keeps any
        // remaining smooth hit (the smooth pebble pile v15, wrapped variants >= 20) on a
        // faceted R3 sprite of the same size class instead of a round one.
        let class = rock_scatter_size_class(variant);
        let faceted: Vec<&RockMeta> = ordered_class_pool(bkey, class)
            .into_iter()
            .filter(|e| !is_smooth_id(e.id))
            .collect();
        if !faceted.is_empty() {
            return crop(faceted[variant as usize % faceted.len()]);
        }
        return crop(meta);
    }
    let v = variant as usize;
    let inner = (v / ROCK_SCATTER_SLOTS.len()) as u8;
    for class in ["boulder", "small", "pebble", "outcrop", "spire", "giant"] {
        if let Some(s) = rock_by_biome_key_and_class(bkey, class, inner) {
            return s;
        }
    }
    ROCK_ENTRIES
        .first()
        .map(crop)
        .expect("R1 rock atlas is never empty")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pebbles_and_small_rocks_are_not_solid() {
        let mut pebbles = 0;
        let mut small = 0;
        let mut solid = 0;
        for v in 0..20u8 {
            let class = rock_scatter_size_class(v);
            match class {
                "pebble" => {
                    pebbles += 1;
                    assert!(!rock_scatter_is_solid(v), "variant {v} pebble must be walk-through");
                }
                "small" => {
                    small += 1;
                    assert!(!rock_scatter_is_solid(v), "variant {v} small rock must be walk-through");
                }
                "boulder" | "outcrop" | "spire" | "giant" => {
                    solid += 1;
                    assert!(rock_scatter_is_solid(v), "variant {v} {class} must stay solid");
                }
                other => panic!("unexpected scatter class {other}"),
            }
        }
        assert_eq!((pebbles, small, solid), (5, 5, 10));
        // Variant cycling mirrors the sprite lookup.
        assert!(!rock_scatter_is_solid(20 + 1));
        assert!(rock_scatter_is_solid(20 + 2));
    }

    #[test]
    fn roster_has_266_unique_assets() {
        let entries = all_rock_entries();
        assert_eq!(entries.len(), 266);
        let mut ids: Vec<&str> = entries.iter().map(|e| e.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 266);
        // the original 216 faceted IDs and the 50 new smooth/eroded IDs all exist
        assert_eq!(entries.iter().filter(|e| is_smooth_id(e.id)).count(), 50);
        assert_eq!(entries.iter().filter(|e| !is_smooth_id(e.id)).count(), 216);
        for id in [
            "rock_meadow_pebble_01",
            "rock_meadow_boulder_split",
            "rock_meadow_giant_tor",
            "rock_desert_strata_arch",
            "rock_desert_hoodoo_tall",
            "rock_desert_mesa_giant",
            "rock_coastal_sea_stack_01",
            "rock_coastal_arch_giant",
            "ore_gold_outcrop",
            "crystal_cyan_arcane",
            "landmark_basalt_columns",
            "rock_meadow_pebble_smooth",
            "rock_meadow_boulder_smooth",
            "rock_meadow_boulder_eroded",
            "rock_meadow_giant_whaleback",
            "rock_coastal_boulder_tideworn",
            "rock_coastal_giant_whaleback",
        ] {
            assert!(all_rock_entries().iter().any(|e| e.id == id), "{id}");
        }
    }

    #[test]
    fn every_biome_has_25_rocks_and_coastal_23_special_18() {
        for biome in [
            "EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh",
            "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock",
        ] {
            assert_eq!(all_rock_entries().iter().filter(|e| e.biome == biome).count(), 25, "{biome}");
            assert_eq!(all_rock_entries().iter().filter(|e| e.biome == biome && is_smooth_id(e.id)).count(), 5,
                       "{biome} smooth entries");
        }
        assert_eq!(all_rock_entries().iter().filter(|e| e.biome == "Coastal").count(), 23);
        assert_eq!(all_rock_entries().iter().filter(|e| e.biome == "Coastal" && is_smooth_id(e.id)).count(), 5);
        assert_eq!(all_rock_entries().iter().filter(|e| e.biome == "Special").count(), 18);
    }

    #[test]
    fn class_pools_put_smooth_entries_after_faceted_and_scatter_mixes_both() {
        for biome in [
            "EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh",
            "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock",
        ] {
            let boulders = ordered_class_pool(biome, "boulder");
            assert_eq!(boulders.len(), 6, "{biome} boulders");
            assert!(!is_smooth_id(boulders[0].id) && !is_smooth_id(boulders[3].id));
            assert!(is_smooth_id(boulders[4].id) && is_smooth_id(boulders[5].id));
            // 25 biome rocks: 20 scatter variants give 20 distinct IDs incl. both families
            let mut ids = std::collections::BTreeSet::new();
            let mut smooth = 0;
            for v in 0..20u8 {
                let meta = scatter_meta(biome, v).expect("scatter meta");
                assert!(ids.insert(meta.id), "duplicate scatter id {} for {biome} v{v}", meta.id);
                if is_smooth_id(meta.id) {
                    smooth += 1;
                }
            }
            assert_eq!(ids.len(), 20, "{biome} scatter coverage");
            assert!(smooth >= 4, "{biome} scatter should include smooth rocks, got {smooth}");
            assert!(smooth < 20, "{biome} scatter should keep faceted crags");
        }
        // Coastal has fewer entries per class, so slots wrap; it must still stay valid
        // and mix both families.
        let coastal_boulders = ordered_class_pool("Coastal", "boulder");
        assert_eq!(coastal_boulders.len(), 6);
        assert!(is_smooth_id(coastal_boulders[4].id) && is_smooth_id(coastal_boulders[5].id));
        let mut coastal_ids = std::collections::BTreeSet::new();
        let mut coastal_smooth = 0;
        for v in 0..20u8 {
            let meta = scatter_meta("Coastal", v).expect("coastal scatter meta");
            coastal_ids.insert(meta.id);
            if is_smooth_id(meta.id) {
                coastal_smooth += 1;
            }
        }
        assert!(coastal_ids.len() >= 18, "Coastal scatter coverage {}", coastal_ids.len());
        assert!(coastal_smooth >= 4 && coastal_smooth < 20);
    }

    #[test]
    fn lookups_return_well_formed_sprites() {
        let entries = all_rock_entries();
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
            for class in ["pebble", "small", "boulder", "outcrop", "spire", "giant"] {
                let s = rock_by_biome_and_class(biome, class, 1).expect("biome/class pool exists");
                assert_eq!(s.pixels.len(), (s.width * s.height * 4) as usize);
                assert!(s.base_offset_y >= 2);
                assert!(s.base_offset_y < s.height);
                // art alpha is strictly 0 or 255; partial alpha only on shadow RGB (12,18,28)
                assert!(s.pixels.chunks_exact(4).all(|p| match p[3] {
                    0 => p[0] == 0 && p[1] == 0 && p[2] == 0,
                    255 => true,
                    _ => p[0] == 12 && p[1] == 18 && p[2] == 28,
                }));
            }
            let s = rock_sprite_for(11, biome);
            assert_eq!(s.pixels.len(), (s.width * s.height * 4) as usize);
        }
        let smooth = rock_sprite_for(3, terrain_smooth::Biome::SnowyAlpine);
        assert!(smooth.height > 8);
        for e in entries {
            let s = rock_by_id(e.id).expect("id lookup");
            assert_eq!((s.width, s.height), (e.w, e.h));
        }
        assert!(special_rock_sprite(0).is_some());
        let c = coastal_rock_sprite(0);
        assert!(c.pixels.len() == (c.width * c.height * 4) as usize);
        for biome in [
            terrain_engine::Biome::EmeraldMeadow,
            terrain_engine::Biome::SnowyAlpine,
            terrain_engine::Biome::SunbakedDesert,
            terrain_engine::Biome::Rainforest,
        ] {
            let sm = smooth_rock_sprite_for(3, biome);
            assert_eq!(sm.pixels.len(), (sm.width * sm.height * 4) as usize);
            assert!(sm.base_offset_y >= 2);
        }
        // R1.2 smooth entries are the tail of each class pool
        let smooth_boulder = rock_by_biome_and_class(terrain_engine::Biome::EmeraldMeadow, "boulder", 4)
            .expect("smooth boulder slot");
        assert!(smooth_boulder.width >= 38);
        assert!(rock_by_biome_and_class(terrain_engine::Biome::EmeraldMeadow, "boulder", 5).is_some());
        assert!(rock_by_biome_and_class(terrain_engine::Biome::EmeraldMeadow, "pebble", 4).is_some());
        assert!(rock_by_biome_and_class(terrain_engine::Biome::EmeraldMeadow, "small", 4).is_some());
        assert!(rock_by_biome_and_class(terrain_engine::Biome::EmeraldMeadow, "giant", 3).is_some());
        assert!(rock_by_id("does_not_exist").is_none());
        assert!(rock_by_biome_key_and_class("Coastal", "pebble", 0).is_some());
        assert!(rock_by_biome_key_and_class("HighlandRock", "nope", 0).is_none());
    }
}
