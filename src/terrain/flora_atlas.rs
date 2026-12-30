//! Loader and biome/PropKind lookup over the V6 hero flora atlas.
//!
//! All 195 sprites (116 unique hero-size trees across 9 biomes + coastal landmass,
//! authored natively at graded sizes from ~72 px saplings to ~204 px giants, plus 79 unique
//! bushes, flowers, grasses, ferns, reeds, mushrooms, glowcaps, and cacti at V5 sizes) are
//! embedded at compile time via [`flora_data::FLORA_ATLAS_PNG`] so there is zero runtime
//! disk I/O.

use std::sync::OnceLock;

use terrain_engine::{Biome, PropKind};

use crate::terrain::art::SpriteImage;
use crate::terrain::flora_data::{FLORA_ATLAS_PNG, FLORA_ENTRIES, FloraMeta};

struct Atlas {
    w: u32,
    #[allow(dead_code)]
    h: u32,
    rgba: Vec<u8>,
}

fn atlas() -> &'static Atlas {
    static ATLAS: OnceLock<Atlas> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let img = image::load_from_memory_with_format(FLORA_ATLAS_PNG, image::ImageFormat::Png)
            .expect("embedded ArtCraft flora atlas PNG must decode")
            .to_rgba8();
        let (w, h) = img.dimensions();
        Atlas {
            w,
            h,
            rgba: img.into_raw(),
        }
    })
}

fn crop(meta: &FloraMeta) -> SpriteImage {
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

pub const fn biome_key(b: Biome) -> &'static str {
    match b {
        Biome::EmeraldMeadow => "EmeraldMeadow",
        Biome::AutumnWoodland => "AutumnWoodland",
        Biome::BorealTaiga => "BorealTaiga",
        Biome::SnowyAlpine => "SnowyAlpine",
        Biome::GloamfenMarsh => "GloamfenMarsh",
        Biome::SunlitSavanna => "SunlitSavanna",
        Biome::SunbakedDesert => "SunbakedDesert",
        Biome::Rainforest => "Rainforest",
        Biome::HighlandRock => "HighlandRock",
    }
}

pub const fn prop_kind_key(k: PropKind) -> &'static str {
    match k {
        PropKind::Oak => "Oak",
        PropKind::AutumnOak => "AutumnOak",
        PropKind::Pine => "Pine",
        PropKind::SnowPine => "SnowPine",
        PropKind::Acacia => "Acacia",
        PropKind::JungleTree => "JungleTree",
        PropKind::DeadTree => "DeadTree",
        PropKind::Cactus => "Cactus",
        PropKind::Rock => "Rock",
        PropKind::Bush => "Bush",
        PropKind::FlowerClump => "FlowerClump",
        PropKind::GrassTuft => "GrassTuft",
        PropKind::Reeds => "Reeds",
        PropKind::Glowcap => "Glowcap",
    }
}

/// All metadata records embedded in the ArtCraft flora atlas.
pub fn all_flora_entries() -> &'static [FloraMeta] {
    FLORA_ENTRIES
}

/// Look up one exact asset by ID.
pub fn flora_by_id(id: &str) -> Option<SpriteImage> {
    FLORA_ENTRIES.iter().find(|e| e.id == id).map(crop)
}

/// Look up a coastal/shoreland tree variant (8 bespoke palms, cypresses, driftwood).
pub fn coastal_tree_sprite(variant: u8) -> SpriteImage {
    let pool: Vec<&FloraMeta> = FLORA_ENTRIES
        .iter()
        .filter(|e| e.category == "trees" && e.biome == "Coastal")
        .collect();
    let pick = pool[(variant as usize) % pool.len()];
    crop(pick)
}

/// Deterministic biome-aware pool lookup for a [`PropKind`].
///
/// Priority:
/// 1. Exact `(biome, prop_kind)` matches (putting `glowcap_*` ahead of `mushroom_*`
///    for `Glowcap` so variant 0..=2 stay bioluminescent for `shader_lab`).
/// 2. Any entry with matching `prop_kind` (cross-biome fallback when e.g. a preview
///    sheet asks for `Oak` inside `SnowyAlpine`).
///
/// Returns `None` for `PropKind::Rock` so rocks route to `crate::terrain::rock_atlas`.
pub fn flora_sprite_for(kind: PropKind, variant: u8, biome: Biome) -> Option<SpriteImage> {
    if kind == PropKind::Rock {
        return None;
    }
    let bkey = biome_key(biome);
    let kkey = prop_kind_key(kind);

    let mut exact: Vec<&FloraMeta> = FLORA_ENTRIES
        .iter()
        .filter(|e| e.biome == bkey && e.prop_kind == kkey)
        .collect();

    // Ensure bioluminescent glowcaps stay at variants 0.. for shader_lab & marsh ambiance.
    if kind == PropKind::Glowcap {
        exact.sort_by_key(|e| (!e.id.starts_with("glowcap_"), e.id));
    }

    if !exact.is_empty() {
        let pick = exact[(variant as usize) % exact.len()];
        return Some(crop(pick));
    }

    let mut fallback: Vec<&FloraMeta> = FLORA_ENTRIES
        .iter()
        .filter(|e| e.prop_kind == kkey)
        .collect();
    if kind == PropKind::Glowcap {
        fallback.sort_by_key(|e| (!e.id.starts_with("glowcap_"), e.id));
    }
    if !fallback.is_empty() {
        let pick = fallback[(variant as usize) % fallback.len()];
        return Some(crop(pick));
    }

    None
}
