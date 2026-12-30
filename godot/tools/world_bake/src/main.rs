//! world_bake — bakes the smooth-terrain world prop manifest + atlas copies for Godot.
//!
//! Enumerates every `(biome, PropKind, variant)` exactly like `PropArt::build` in
//! `src/smooth_terrain/runtime.rs` (loops `Biome::ALL` × `PropKind::ALL` ×
//! `0..variant_count()`), calls the **unmodified** `prop_sprite()` from
//! `src/smooth_terrain/art.rs` (which delegates to `src/terrain/art.rs`), and writes:
//!
//! * `godot/assets/world/manifest.json` — one entry per sprite with its atlas rect,
//!   anchor (`base_offset_y`), collision footprints, rock flags, tree canopy split row,
//!   plus the biome / prop-kind / rock / grass tables and counts.
//! * `godot/assets/world/{flora,grass,rock,imported_rock}_atlas.png` — byte-identical
//!   copies of the source atlases the embedded `include_bytes!` art draws from.
//!
//! The atlas-selection logic below mirrors `flora_sprite_for`, `grass_sprite_for`,
//! `rock_sprite_for` / `scatter_override` (the Bevy functions return cropped pixels, not
//! rects), and every entry is verified pixel-for-pixel against `prop_sprite()`; any
//! mismatch falls back to a pixel-hash search and is reported (none expected).
//!
//! Usage:
//!   world_bake [--out DIR] [--check]
//!     (no args)   bake + write `godot/assets/world/` (default; or --out DIR)
//!     --check     verify existing output matches a fresh bake, write nothing

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use image::ImageFormat;
use sha2::{Digest, Sha256};

use terrain_engine::{Biome as ClassicBiome, PropKind as ClassicPropKind};
use terrain_smooth::{Biome, PropKind};

use world_bake::smooth_terrain::art as smooth_art;
use world_bake::terrain::art::SpriteImage;
use world_bake::terrain::flora_atlas;
use world_bake::terrain::flora_data::{
    FLORA_ATLAS_H, FLORA_ATLAS_PNG, FLORA_ATLAS_W, FLORA_ENTRIES, FloraMeta,
};
use world_bake::terrain::grass_data::{
    GRASS_ATLAS_H, GRASS_ATLAS_PNG, GRASS_ATLAS_W, GRASS_ENTRIES, GRASS_VARIANT_COUNT,
};
use world_bake::terrain::rock_atlas::{self, ROCK_SCATTER_SLOTS, RockBiome};
use world_bake::terrain::rock_data::{
    ROCK_ATLAS_H, ROCK_ATLAS_PNG, ROCK_ATLAS_W, ROCK_ENTRIES, RockMeta,
};
use world_bake::terrain::rock_import_data::{
    IMPORTED_ROCK_ATLAS_H, IMPORTED_ROCK_ATLAS_PNG, IMPORTED_ROCK_ATLAS_W, IMPORTED_ROCK_ENTRIES,
    IMPORTED_SCATTER,
};

const SCHEMA: &str = "pixel_water_sim.world_props/v1";
const GENERATOR: &str = "godot/tools/world_bake (world_bake bin, src/main.rs)";
const SOURCE: &str = "src/smooth_terrain/art.rs::prop_sprite -> src/terrain/art.rs::prop_sprite; \
atlas lookups src/terrain/{flora_atlas,flora_data,grass_atlas,grass_data,rock_atlas,rock_data,rock_import,rock_import_data}.rs \
(included unmodified via #[path] from the Bevy repo)";

// Constants mirrored from `src/smooth_terrain/runtime.rs` (not included: the file is a
// Bevy adapter). Keep in sync with runtime.rs lines ~396-470, 541-660, 911-966.
const ROCK_FOOT_BAND_ROWS: usize = 8;
const ROCK_FOOT_DEPTH: f32 = 0.42;
const ROCK_FOOT_MIN_HALF_WIDTH: f32 = 4.0;
const ROCK_BURY_MAX_FRACTION: f32 = 0.22;
const ROCK_BURY_MAX_ROWS: f32 = 16.0;

// ============================================================================
// Small helpers
// ============================================================================

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let out = h.finalize();
    let mut s = String::with_capacity(64);
    for b in out {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// JSON string literal (escapes quotes, backslashes and control characters).
fn jstr(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// JSON number for a finite f32 (shortest round-trip representation).
fn jnum(v: f32) -> String {
    assert!(v.is_finite(), "non-finite float in manifest");
    format!("{v}")
}

// ============================================================================
// Atlases (copied byte-identical; decoded for verification / pixel comparison)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AtlasId {
    Flora,
    Grass,
    Rock,
    ImportedRock,
}

impl AtlasId {
    fn index(self) -> usize {
        match self {
            AtlasId::Flora => 0,
            AtlasId::Grass => 1,
            AtlasId::Rock => 2,
            AtlasId::ImportedRock => 3,
        }
    }
    fn name(self) -> &'static str {
        match self {
            AtlasId::Flora => "flora",
            AtlasId::Grass => "grass",
            AtlasId::Rock => "rock",
            AtlasId::ImportedRock => "imported_rock",
        }
    }
    fn file(self) -> &'static str {
        match self {
            AtlasId::Flora => "flora_atlas.png",
            AtlasId::Grass => "grass_atlas.png",
            AtlasId::Rock => "rock_atlas.png",
            AtlasId::ImportedRock => "imported_rock_atlas.png",
        }
    }
    /// Path of the source atlas relative to the Bevy repo root.
    fn bevy_source(self) -> &'static str {
        match self {
            AtlasId::Flora => "assets/flora/flora_atlas.png",
            AtlasId::Grass => "assets/grass/grass_atlas.png",
            AtlasId::Rock => "assets/rocks/rock_atlas.png",
            AtlasId::ImportedRock => "assets/rocks/imported_atlas.png",
        }
    }
}

struct AtlasData {
    id: AtlasId,
    w: u32,
    h: u32,
    /// The exact embedded PNG bytes (`include_bytes!` of the Bevy source data module).
    png: &'static [u8],
    rgba: Vec<u8>,
}

impl AtlasData {
    fn new(id: AtlasId) -> Self {
        let (png, w, h) = match id {
            AtlasId::Flora => (FLORA_ATLAS_PNG, FLORA_ATLAS_W, FLORA_ATLAS_H),
            AtlasId::Grass => (GRASS_ATLAS_PNG, GRASS_ATLAS_W, GRASS_ATLAS_H),
            AtlasId::Rock => (ROCK_ATLAS_PNG, ROCK_ATLAS_W, ROCK_ATLAS_H),
            AtlasId::ImportedRock => {
                (IMPORTED_ROCK_ATLAS_PNG, IMPORTED_ROCK_ATLAS_W, IMPORTED_ROCK_ATLAS_H)
            }
        };
        let img = image::load_from_memory_with_format(png, ImageFormat::Png)
            .unwrap_or_else(|e| panic!("embedded {} atlas PNG must decode: {e}", id.name()))
            .to_rgba8();
        let (aw, ah) = img.dimensions();
        assert_eq!(
            (aw, ah),
            (w, h),
            "{}: embedded PNG is {}x{}, data module says {}x{}",
            id.name(),
            aw,
            ah,
            w,
            h
        );
        Self {
            id,
            w,
            h,
            png,
            rgba: img.into_raw(),
        }
    }

    /// Copy the rect out of the decoded atlas (row-major RGBA8) — this is exactly the
    /// `crop()` the Bevy atlas loaders perform.
    fn crop(&self, rect: [u32; 4]) -> Vec<u8> {
        let [x, y, w, h] = rect;
        assert!(
            x + w <= self.w && y + h <= self.h,
            "{}: rect {:?} outside {}x{} atlas",
            self.id.name(),
            rect,
            self.w,
            self.h
        );
        let row_bytes = (w * 4) as usize;
        let stride = (self.w * 4) as usize;
        let mut out = Vec::with_capacity(row_bytes * h as usize);
        for row in 0..h {
            let start = ((y + row) as usize) * stride + (x as usize) * 4;
            out.extend_from_slice(&self.rgba[start..start + row_bytes]);
        }
        out
    }
}

/// One resolved atlas source for a prop sprite.
#[derive(Clone, Copy)]
struct Resolved {
    atlas: AtlasId,
    rect: [u32; 4],
    source_id: &'static str,
    base_offset_y: u32,
}

// ============================================================================
// Atlas selection — mirrors the (pixel-returning) Bevy lookups so the rect and
// source id can be recorded. Every result is verified against prop_sprite().
// ============================================================================

/// Mirrors `flora_atlas::flora_sprite_for`.
fn resolve_flora(kind: ClassicPropKind, variant: u8, biome: ClassicBiome) -> Option<Resolved> {
    if kind == ClassicPropKind::Rock {
        return None;
    }
    let bkey = flora_atlas::biome_key(biome);
    let kkey = flora_atlas::prop_kind_key(kind);
    let pick = |mut list: Vec<&'static FloraMeta>| -> Option<Resolved> {
        if list.is_empty() {
            return None;
        }
        if kind == ClassicPropKind::Glowcap {
            // Same stable key sort as the Bevy code: glowcap_* first, then by id.
            list.sort_by_key(|e| (!e.id.starts_with("glowcap_"), e.id));
        }
        let e = list[(variant as usize) % list.len()];
        Some(Resolved {
            atlas: AtlasId::Flora,
            rect: [e.x, e.y, e.w, e.h],
            source_id: e.id,
            base_offset_y: e.base_offset_y,
        })
    };
    let exact: Vec<&'static FloraMeta> = FLORA_ENTRIES
        .iter()
        .filter(|e| e.biome == bkey && e.prop_kind == kkey)
        .collect();
    if let Some(r) = pick(exact) {
        return Some(r);
    }
    let fallback: Vec<&'static FloraMeta> =
        FLORA_ENTRIES.iter().filter(|e| e.prop_kind == kkey).collect();
    pick(fallback)
}

/// Mirrors `grass_atlas::grass_sprite_for` / `grass_sprite_by_key`.
fn resolve_grass(variant: u8, biome: ClassicBiome) -> Option<Resolved> {
    let key = flora_atlas::biome_key(biome);
    let v = variant % GRASS_VARIANT_COUNT;
    GRASS_ENTRIES
        .iter()
        .find(|e| e.biome == key && e.variant == v)
        .map(|e| Resolved {
            atlas: AtlasId::Grass,
            rect: [e.x as u32, e.y as u32, e.w as u32, e.h as u32],
            source_id: e.id,
            base_offset_y: e.base_offset_y as u32,
        })
}

/// Same predicate as the private `rock_atlas::is_smooth_id`.
fn is_smooth_id(id: &str) -> bool {
    id.contains("_smooth") || id.contains("_eroded") || id.contains("_whaleback") || id.contains("_tideworn")
}

/// Same stable order as the private `rock_atlas::ordered_class_pool`: faceted first,
/// smooth/eroded entries at the tail.
fn ordered_class_pool<'a>(biome_key: &str, size_class: &str) -> Vec<&'a RockMeta> {
    let mut pool: Vec<&'a RockMeta> = ROCK_ENTRIES
        .iter()
        .filter(|e| e.biome == biome_key && e.size_class == size_class)
        .collect();
    pool.sort_by_key(|e| is_smooth_id(e.id));
    pool
}

/// Same as the private `rock_atlas::scatter_meta`.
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

fn rock_resolved(atlas: AtlasId, e: &'static RockMeta) -> Resolved {
    Resolved {
        atlas,
        rect: [e.x, e.y, e.w, e.h],
        source_id: e.id,
        base_offset_y: e.base_offset_y,
    }
}

/// Mirrors `rock_atlas::rock_sprite_for` (imported scatter override → scatter slot →
/// smooth-id replacement → wrapped fallback).
fn resolve_rock(variant: u8, biome: Biome) -> Resolved {
    let bkey = biome.rock_biome_key();
    let v = variant % ROCK_SCATTER_SLOTS.len() as u8;
    if let Some((_, _, idx)) = IMPORTED_SCATTER
        .iter()
        .find(|(b, var, _)| *b == bkey && *var == v)
    {
        let e = &IMPORTED_ROCK_ENTRIES[*idx as usize];
        return Resolved {
            atlas: AtlasId::ImportedRock,
            rect: [e.x, e.y, e.w, e.h],
            source_id: e.id,
            base_offset_y: e.base_offset_y,
        };
    }
    if let Some(meta) = scatter_meta(bkey, variant) {
        if !is_smooth_id(meta.id) {
            return rock_resolved(AtlasId::Rock, meta);
        }
        let class = rock_atlas::rock_scatter_size_class(variant);
        let faceted: Vec<&RockMeta> = ordered_class_pool(bkey, class)
            .into_iter()
            .filter(|e| !is_smooth_id(e.id))
            .collect();
        if !faceted.is_empty() {
            return rock_resolved(
                AtlasId::Rock,
                faceted[variant as usize % faceted.len()],
            );
        }
        return rock_resolved(AtlasId::Rock, meta);
    }
    let inner = (variant as usize / ROCK_SCATTER_SLOTS.len()) as u8;
    for class in ["boulder", "small", "pebble", "outcrop", "spire", "giant"] {
        let pool = ordered_class_pool(bkey, class);
        if !pool.is_empty() {
            return rock_resolved(AtlasId::Rock, pool[(inner as usize) % pool.len()]);
        }
    }
    rock_resolved(AtlasId::Rock, &ROCK_ENTRIES[0])
}

/// Diagnostic fallback: find any atlas entry whose crop is pixel-identical to `art`.
fn find_matching_source(atlases: &[AtlasData; 4], art: &SpriteImage) -> Option<Resolved> {
    let flora = &atlases[AtlasId::Flora.index()];
    for e in FLORA_ENTRIES {
        if e.w == art.width
            && e.h == art.height
            && e.base_offset_y == art.base_offset_y
            && flora.crop([e.x, e.y, e.w, e.h]) == art.pixels
        {
            return Some(Resolved {
                atlas: AtlasId::Flora,
                rect: [e.x, e.y, e.w, e.h],
                source_id: e.id,
                base_offset_y: e.base_offset_y,
            });
        }
    }
    let grass = &atlases[AtlasId::Grass.index()];
    for e in GRASS_ENTRIES {
        let rect = [e.x as u32, e.y as u32, e.w as u32, e.h as u32];
        if rect[2] == art.width
            && rect[3] == art.height
            && e.base_offset_y as u32 == art.base_offset_y
            && grass.crop(rect) == art.pixels
        {
            return Some(Resolved {
                atlas: AtlasId::Grass,
                rect,
                source_id: e.id,
                base_offset_y: e.base_offset_y as u32,
            });
        }
    }
    let rock = &atlases[AtlasId::Rock.index()];
    for e in ROCK_ENTRIES {
        if e.w == art.width
            && e.h == art.height
            && e.base_offset_y == art.base_offset_y
            && rock.crop([e.x, e.y, e.w, e.h]) == art.pixels
        {
            return Some(Resolved {
                atlas: AtlasId::Rock,
                rect: [e.x, e.y, e.w, e.h],
                source_id: e.id,
                base_offset_y: e.base_offset_y,
            });
        }
    }
    let imported = &atlases[AtlasId::ImportedRock.index()];
    for e in IMPORTED_ROCK_ENTRIES {
        if e.w == art.width
            && e.h == art.height
            && e.base_offset_y == art.base_offset_y
            && imported.crop([e.x, e.y, e.w, e.h]) == art.pixels
        {
            return Some(Resolved {
                atlas: AtlasId::ImportedRock,
                rect: [e.x, e.y, e.w, e.h],
                source_id: e.id,
                base_offset_y: e.base_offset_y,
            });
        }
    }
    None
}

// ============================================================================
// Footprints and canopy split — faithful copies of runtime.rs helpers
// ============================================================================

#[derive(Clone, Copy)]
struct Footprint {
    dx: f32,
    dy: f32,
    rx: f32,
    ry: f32,
}

fn disc(r: f32) -> Vec<Footprint> {
    vec![Footprint {
        dx: 0.0,
        dy: 0.0,
        rx: r,
        ry: r,
    }]
}

fn rock_footprints(width: f32, height: u32, base_offset_y: u32, pixels: &[u8]) -> Vec<Footprint> {
    let w = width.max(0.0) as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return Vec::new();
    }
    let base_row = h.saturating_sub(1 + base_offset_y as usize);
    let top = (base_row + 1).saturating_sub(ROCK_FOOT_BAND_ROWS);
    let opaque = |x: usize| -> bool {
        (top..=base_row).any(|y| pixels[(y * w + x) * 4 + 3] >= 128)
    };
    let mut out = Vec::new();
    let mut x = 0;
    while x < w {
        if !opaque(x) {
            x += 1;
            continue;
        }
        let start = x;
        while x < w && opaque(x) {
            x += 1;
        }
        let run = (x - start) as f32;
        let rx = run * 0.5;
        if rx < ROCK_FOOT_MIN_HALF_WIDTH {
            continue;
        }
        // 3/4 view: the ground footprint is much shallower than the sprite's visible width.
        let ry = (rx * ROCK_FOOT_DEPTH).clamp(4.0, 16.0);
        out.push(Footprint {
            dx: (start as f32 + x as f32) * 0.5 - w as f32 * 0.5,
            dy: -ry,
            rx,
            ry,
        });
    }
    out
}

fn prop_solid_footprints(
    kind: ClassicPropKind,
    width: f32,
    height: u32,
    base_offset_y: u32,
    pixels: &[u8],
) -> Vec<Footprint> {
    match kind {
        ClassicPropKind::Oak
        | ClassicPropKind::AutumnOak
        | ClassicPropKind::Pine
        | ClassicPropKind::SnowPine
        | ClassicPropKind::Acacia
        | ClassicPropKind::JungleTree => disc((width * 0.11).clamp(3.6, 7.5)),
        ClassicPropKind::DeadTree => disc((width * 0.12).clamp(3.2, 6.5)),
        ClassicPropKind::Cactus => disc((width * 0.26).clamp(3.6, 7.0)),
        ClassicPropKind::Rock => rock_footprints(width, height, base_offset_y, pixels),
        _ => Vec::new(),
    }
}

fn prop_solid_footprints_for(
    kind: ClassicPropKind,
    variant: u8,
    width: f32,
    height: u32,
    base_offset_y: u32,
    pixels: &[u8],
) -> Vec<Footprint> {
    if kind == ClassicPropKind::Rock && !rock_atlas::rock_scatter_is_solid(variant) {
        return Vec::new();
    }
    prop_solid_footprints(kind, width, height, base_offset_y, pixels)
}

/// Mirrors `runtime.rs::tree_canopy_split_y` (row from the sprite top, in px).
fn tree_canopy_split_y(width: u32, height: u32, base_offset_y: u32, pixels: &[u8]) -> Option<f32> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return None;
    }
    let base_off = (base_offset_y as usize).min(h / 3);
    let body_bottom = h.saturating_sub(base_off);
    if body_bottom < 32 {
        return None;
    }
    let y_lo = (((body_bottom as f32) * (1.0 - 0.62)).round() as usize).min(body_bottom - 1);
    let y_hi = (((body_bottom as f32) * (1.0 - 0.40)).round() as usize).min(body_bottom - 1);
    if y_lo >= y_hi {
        return None;
    }
    let mut rows: Vec<(usize, f32, f32)> = Vec::new();
    let mut covs: Vec<f32> = Vec::new();
    for y in y_lo..=y_hi {
        let mut count = 0usize;
        let mut lum = 0.0f32;
        for x in 0..w {
            let off = (y * w + x) * 4;
            if pixels[off + 3] >= 128 {
                lum += 0.299 * pixels[off] as f32
                    + 0.587 * pixels[off + 1] as f32
                    + 0.114 * pixels[off + 2] as f32;
                count += 1;
            }
        }
        if count > 0 {
            rows.push((y, count as f32, lum / count as f32));
            covs.push(count as f32);
        }
    }
    if rows.is_empty() {
        return None;
    }
    covs.sort_by(|a, b| a.total_cmp(b));
    let median = covs[covs.len() / 2];
    let mut best: Option<(f32, usize)> = None;
    for &(y, count, mean) in &rows {
        if count < median * 0.6 {
            continue;
        }
        let frac = 1.0 - (y as f32 / body_bottom as f32);
        let score = mean + (frac - 0.50).abs() * 12.0;
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, y));
        }
    }
    best.map(|(_, y)| y as f32)
}

// ============================================================================
// Entry + counts
// ============================================================================

struct Entry {
    biome: usize,
    biome_key: &'static str,
    kind: usize,
    kind_key: &'static str,
    variant: u8,
    atlas: AtlasId,
    rect: [u32; 4],
    source_id: &'static str,
    width: u32,
    height: u32,
    base_offset_y: u32,
    base_row: i64,
    footprints: Vec<Footprint>,
    is_rock: bool,
    is_tree: bool,
    rock_solid: bool,
    rock_split_feet: bool,
    shadow_mode: u8,
    strip_baked_shadow: bool,
    canopy_split_y: Option<u32>,
    rock_bury_body_rows: i64,
    rock_bury_max_rows: i64,
}

#[derive(Default)]
struct Counts {
    per_biome: Vec<usize>,
    per_kind: Vec<usize>,
    by_atlas: Vec<usize>,
    with_footprints: usize,
    rocks: usize,
    rocks_solid: usize,
    rocks_split_feet: usize,
    trees: usize,
    trees_with_canopy_split: usize,
    verified: usize,
}

fn kind_is_tree(kind: PropKind) -> bool {
    matches!(
        kind,
        PropKind::Oak
            | PropKind::AutumnOak
            | PropKind::Pine
            | PropKind::SnowPine
            | PropKind::Acacia
            | PropKind::JungleTree
            | PropKind::DeadTree
    )
}

fn kind_footprint_class(kind: PropKind) -> &'static str {
    if kind_is_tree(kind) {
        "trunk"
    } else {
        match kind {
            PropKind::Cactus => "stem",
            PropKind::Rock => "rock",
            _ => "none",
        }
    }
}

// ============================================================================
// Bake
// ============================================================================

fn bake_entries(atlases: &[AtlasData; 4]) -> Result<(Vec<Entry>, Counts, Vec<String>), String> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut counts = Counts {
        per_biome: vec![0; Biome::ALL.len()],
        per_kind: vec![0; PropKind::ALL.len()],
        by_atlas: vec![0; 4],
        ..Default::default()
    };
    let mut warnings: Vec<String> = Vec::new();

    for (bi, &biome) in Biome::ALL.iter().enumerate() {
        for (ki, &kind) in PropKind::ALL.iter().enumerate() {
            for v in 0..kind.variant_count() {
                let art: SpriteImage = smooth_art::prop_sprite(kind, v, biome);
                let classic_kind = smooth_art::art_prop_kind(kind);
                let classic_biome = smooth_art::art_biome(biome);

                // --- structural checks on the sprite itself ---------------------------
                if art.width == 0 || art.height == 0 {
                    return Err(format!(
                        "{:?}/{:?} v{v}: empty sprite {}x{}",
                        biome, kind, art.width, art.height
                    ));
                }
                if art.pixels.len() != (art.width * art.height * 4) as usize {
                    return Err(format!(
                        "{:?}/{:?} v{v}: pixel buffer len {} != {}x{}x4",
                        biome,
                        kind,
                        art.pixels.len(),
                        art.width,
                        art.height
                    ));
                }
                if art.base_offset_y >= art.height {
                    return Err(format!(
                        "{:?}/{:?} v{v}: base_offset_y {} >= height {}",
                        biome, kind, art.base_offset_y, art.height
                    ));
                }
                let opaque = art.pixels.chunks_exact(4).filter(|p| p[3] != 0).count();
                if opaque == 0 {
                    return Err(format!(
                        "{:?}/{:?} v{v}: sprite has no non-zero-alpha pixels",
                        biome, kind
                    ));
                }

                // --- resolve which atlas rect produces exactly these pixels ------------
                let logical: Option<Resolved> = match classic_kind {
                    ClassicPropKind::Rock => Some(resolve_rock(v, biome)),
                    ClassicPropKind::GrassTuft => {
                        resolve_grass(v, classic_biome).or_else(|| resolve_flora(classic_kind, v, classic_biome))
                    }
                    _ => resolve_flora(classic_kind, v, classic_biome),
                };
                let matches = |r: &Resolved| -> bool {
                    let a = &atlases[r.atlas.index()];
                    r.rect[2] == art.width
                        && r.rect[3] == art.height
                        && r.base_offset_y == art.base_offset_y
                        && r.rect[0] + r.rect[2] <= a.w
                        && r.rect[1] + r.rect[3] <= a.h
                        && a.crop(r.rect) == art.pixels
                };
                let resolved = match logical {
                    Some(r) if matches(&r) => r,
                    Some(r) => match find_matching_source(atlases, &art) {
                        Some(found) => {
                            warnings.push(format!(
                                "{:?}/{:?} v{v}: logic chose {} [{}] ({}x{} b{}) which does not match prop_sprite ({}x{} b{}); pixel-hash matched {} [{}]",
                                biome, kind, r.source_id, r.atlas.name(), r.rect[2], r.rect[3], r.base_offset_y,
                                art.width, art.height, art.base_offset_y, found.source_id, found.atlas.name()
                            ));
                            found
                        }
                        None => {
                            return Err(format!(
                                "{:?}/{:?} v{v}: prop_sprite output ({}x{}, base_offset_y {}) not found in any atlas",
                                biome, kind, art.width, art.height, art.base_offset_y
                            ));
                        }
                    },
                    None => match find_matching_source(atlases, &art) {
                        Some(found) => {
                            warnings.push(format!(
                                "{:?}/{:?} v{v}: no logic source; pixel-hash matched {} [{}]",
                                biome, kind, found.source_id, found.atlas.name()
                            ));
                            found
                        }
                        None => {
                            return Err(format!(
                                "{:?}/{:?} v{v}: prop_sprite output ({}x{}, base_offset_y {}) not found in any atlas",
                                biome, kind, art.width, art.height, art.base_offset_y
                            ));
                        }
                    },
                };
                counts.verified += 1;

                // --- runtime metadata (footprints, canopy split, rock flags) ------------
                let footprints = prop_solid_footprints_for(
                    classic_kind,
                    v,
                    art.width as f32,
                    art.height,
                    art.base_offset_y,
                    &art.pixels,
                );
                let is_rock = classic_kind == ClassicPropKind::Rock;
                let is_tree = kind_is_tree(kind);
                let canopy_split_y = if is_tree {
                    tree_canopy_split_y(art.width, art.height, art.base_offset_y, &art.pixels)
                } else {
                    None
                };
                let base_row = art.height as i64 - 1 - art.base_offset_y as i64;
                let body_rows = art.height as i64 - art.base_offset_y as i64;
                let rock_bury_max_rows = if is_rock {
                    ((body_rows as f32 * ROCK_BURY_MAX_FRACTION)
                        .min(ROCK_BURY_MAX_ROWS)
                        .round()) as i64
                } else {
                    0
                };
                let rock_split_feet = is_rock && footprints.len() > 1;
                let shadow_mode: u8 = if is_rock {
                    if footprints.len() > 1 {
                        3
                    } else {
                        2
                    }
                } else {
                    1
                };
                let rock_solid = is_rock && rock_atlas::rock_scatter_is_solid(v);

                // --- accumulate counts ---------------------------------------------------
                counts.per_biome[bi] += 1;
                counts.per_kind[ki] += 1;
                counts.by_atlas[resolved.atlas.index()] += 1;
                if !footprints.is_empty() {
                    counts.with_footprints += 1;
                }
                if is_rock {
                    counts.rocks += 1;
                    if rock_solid {
                        counts.rocks_solid += 1;
                    }
                    if rock_split_feet {
                        counts.rocks_split_feet += 1;
                    }
                }
                if is_tree {
                    counts.trees += 1;
                    if canopy_split_y.is_some() {
                        counts.trees_with_canopy_split += 1;
                    }
                }

                let biome_key = flora_atlas::biome_key(classic_biome);
                let kind_key = flora_atlas::prop_kind_key(classic_kind);
                entries.push(Entry {
                    biome: bi,
                    biome_key,
                    kind: ki,
                    kind_key,
                    variant: v,
                    atlas: resolved.atlas,
                    rect: resolved.rect,
                    source_id: resolved.source_id,
                    width: art.width,
                    height: art.height,
                    base_offset_y: art.base_offset_y,
                    base_row,
                    footprints,
                    is_rock,
                    is_tree,
                    rock_solid,
                    rock_split_feet,
                    shadow_mode,
                    strip_baked_shadow: is_rock,
                    canopy_split_y: canopy_split_y.map(|y| y as u32),
                    rock_bury_body_rows: if is_rock { body_rows } else { 0 },
                    rock_bury_max_rows,
                });
            }
        }
    }

    Ok((entries, counts, warnings))
}

// ============================================================================
// Manifest
// ============================================================================

fn entry_json(e: &Entry) -> String {
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"biome\":{},\"biome_name\":{},\"kind\":{},\"kind_name\":{},\"variant\":{},\"sprite\":{},\"atlas\":{},\"rect\":[{},{},{},{}],\"width\":{},\"height\":{},\"base_offset_y\":{},\"base_row\":{},\"source_id\":{},\"footprints\":[",
        e.biome,
        jstr(e.biome_key),
        e.kind,
        jstr(e.kind_key),
        e.variant,
        jstr(e.atlas.file()),
        jstr(e.atlas.name()),
        e.rect[0],
        e.rect[1],
        e.rect[2],
        e.rect[3],
        e.width,
        e.height,
        e.base_offset_y,
        e.base_row,
        jstr(e.source_id),
    );
    for (i, f) in e.footprints.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "[{},{},{},{}]", jnum(f.dx), jnum(f.dy), jnum(f.rx), jnum(f.ry));
    }
    let _ = write!(
        s,
        "],\"is_rock\":{},\"is_tree\":{},\"rock_solid\":{},\"rock_split_feet\":{},\"shadow_mode\":{},\"strip_baked_shadow\":{},\"canopy_split_y\":{},\"rock_bury_body_rows\":{},\"rock_bury_max_rows\":{}}}",
        e.is_rock,
        e.is_tree,
        e.rock_solid,
        e.rock_split_feet,
        e.shadow_mode,
        e.strip_baked_shadow,
        e.canopy_split_y.map(|v| v as i64).unwrap_or(-1),
        e.rock_bury_body_rows,
        e.rock_bury_max_rows,
    );
    s
}

fn build_manifest(atlases: &[AtlasData; 4], entries: &[Entry], counts: &Counts) -> String {
    let mut s = String::new();
    s.push_str("{\n");
    let _ = writeln!(s, "  \"schema\": {},", jstr(SCHEMA));
    let _ = writeln!(s, "  \"generator\": {},", jstr(GENERATOR));
    let _ = writeln!(s, "  \"source\": {},", jstr(SOURCE));

    s.push_str("  \"anchor\": {\n");
    let _ = writeln!(
        s,
        "    \"base_point\": {},",
        jstr("The prop's world (x, y) is the centre of its base line; the on-screen base point is (round(x), round(y - z)).")
    );
    let _ = writeln!(
        s,
        "    \"sprite_top_left\": {},",
        jstr("[base_x - width / 2, base_y - (height - base_offset_y)]  (base_x, base_y are integers in the runtime)")
    );
    let _ = writeln!(
        s,
        "    \"base_row\": {},",
        jstr("height - 1 - base_offset_y = lowest body row; rows base_row+1 .. height are the base_offset_y baked contact-shadow rows that hang below the base line")
    );
    let _ = writeln!(
        s,
        "    \"canopy_split_y\": {},",
        jstr("sprite-space row from the sprite top (px) where a tree's lagging front crown layer starts; -1 = single layer")
    );
    let _ = writeln!(
        s,
        "    \"rect\": {}",
        jstr("rect is [x, y, w, h] in the atlas PNG named by `sprite` (relative to godot/assets/world/); crops are exact, never trimmed or padded")
    );
    s.push_str("  },\n");

    // Atlases
    s.push_str("  \"atlases\": [\n");
    for (i, a) in atlases.iter().enumerate() {
        let comma = if i + 1 == atlases.len() { "" } else { "," };
        let _ = writeln!(
            s,
            "    {{\"id\": {}, \"sprite\": {}, \"bevy_source\": {}, \"width\": {}, \"height\": {}, \"bytes\": {}, \"sha256\": {}, \"entries\": {}}}{}",
            jstr(a.id.name()),
            jstr(a.id.file()),
            jstr(a.id.bevy_source()),
            a.w,
            a.h,
            a.png.len(),
            jstr(&sha256_hex(a.png)),
            counts.by_atlas[i],
            comma,
        );
    }
    s.push_str("  ],\n");

    // Biomes
    s.push_str("  \"biomes\": [\n");
    for (i, &biome) in Biome::ALL.iter().enumerate() {
        let key = flora_atlas::biome_key(smooth_art::art_biome(biome));
        let comma = if i + 1 == Biome::ALL.len() { "" } else { "," };
        let _ = writeln!(
            s,
            "    {{\"index\": {}, \"name\": {}, \"display_name\": {}}}{}",
            i,
            jstr(key),
            jstr(biome.name()),
            comma,
        );
    }
    s.push_str("  ],\n");

    // Prop kinds
    s.push_str("  \"prop_kinds\": [\n");
    for (i, &kind) in PropKind::ALL.iter().enumerate() {
        let key = flora_atlas::prop_kind_key(smooth_art::art_prop_kind(kind));
        let comma = if i + 1 == PropKind::ALL.len() { "" } else { "," };
        let _ = writeln!(
            s,
            "    {{\"index\": {}, \"name\": {}, \"display_name\": {}, \"variant_count\": {}, \"is_tree\": {}, \"is_rock\": {}, \"footprint\": {}, \"canopy_split\": {}}}{}",
            i,
            jstr(key),
            jstr(kind.name()),
            kind.variant_count(),
            kind_is_tree(kind),
            kind == PropKind::Rock,
            jstr(kind_footprint_class(kind)),
            kind_is_tree(kind),
            comma,
        );
    }
    s.push_str("  ],\n");

    // Grass table
    s.push_str("  \"grass\": {\n");
    let _ = writeln!(s, "    \"atlas\": {},", jstr("grass_atlas.png"));
    let _ = writeln!(s, "    \"variant_count\": {},", GRASS_VARIANT_COUNT);
    let _ = writeln!(
        s,
        "    \"biomes\": [{}],",
        Biome::ALL
            .iter()
            .map(|&b| jstr(flora_atlas::biome_key(smooth_art::art_biome(b))))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        s,
        "    \"note\": {}",
        jstr("GrassTuft is drawn from the G1 grass atlas for every biome (grass_sprite_for(variant % 6, biome)); no GrassTuft entry falls back to the flora atlas or the procedural pack path.")
    );
    s.push_str("  },\n");

    // Rock table
    s.push_str("  \"rock\": {\n");
    let _ = writeln!(
        s,
        "    \"footprint\": {{\"band_rows\": {}, \"foot_depth\": {}, \"min_half_width\": {}, \"note\": {}}},",
        ROCK_FOOT_BAND_ROWS,
        jnum(ROCK_FOOT_DEPTH),
        jnum(ROCK_FOOT_MIN_HALF_WIDTH),
        jstr("ellipse per contiguous opaque column run (>= 8 px) in the lowest 8 rows above the base line; dx/dy are sprite-local offsets from the base point (x centre, y = base row), dy = -ry"),
    );
    let _ = writeln!(
        s,
        "    \"shadow_mode\": {{\"sprite_silhouette\": 1, \"rock_cast_mask\": 2, \"rock_cast_mask_no_contact_ellipse\": 3}},",
    );
    let _ = writeln!(s, "    \"strip_baked_shadow_band\": true,");
    let _ = writeln!(
        s,
        "    \"solid_size_classes\": [\"boulder\", \"outcrop\", \"spire\", \"giant\"],"
    );
    let _ = writeln!(
        s,
        "    \"bury\": {{\"seated_percent\": 50, \"light_percent\": 32, \"light_fraction\": [0.05, 0.10], \"deep_fraction\": [0.12, 0.20], \"max_fraction\": {}, \"max_rows\": {}, \"min_body_rows\": 6.0, \"note\": {}}},",
        jnum(ROCK_BURY_MAX_FRACTION),
        jnum(ROCK_BURY_MAX_ROWS),
        jstr("rock_bury_rows(x, y, variant, body_rows): deterministic SplitMix-style hash of floor(x), floor(y), variant; rows = round(body_rows * frac) capped at round(min(body_rows*0.22, 16)); see godot/docs/research/09b-world-art.md for the exact function")
    );
    let _ = writeln!(
        s,
        "    \"note\": {}",
        jstr("is_rock entries: strip_baked_shadow = true means the runtime clears translucent pixels in rows base_row+1..height of the atlas crop (rock_cast_mask uses the original pixels before stripping); rock_solid = rock_scatter_is_solid(variant); rock_split_feet = footprints.len() > 1; rock_bury_body_rows = height - base_offset_y.")
    );
    s.push_str("  },\n");

    // Counts
    s.push_str("  \"counts\": {\n");
    let _ = writeln!(s, "    \"entries\": {},", entries.len());
    let _ = writeln!(
        s,
        "    \"per_biome\": [{}],",
        counts
            .per_biome
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        s,
        "    \"per_kind\": [{}],",
        PropKind::ALL
            .iter()
            .enumerate()
            .map(|(i, k)| format!(
                "{{\"name\": {}, \"count\": {}}}",
                jstr(flora_atlas::prop_kind_key(smooth_art::art_prop_kind(*k))),
                counts.per_kind[i]
            ))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        s,
        "    \"by_atlas\": [{}],",
        atlases
            .iter()
            .enumerate()
            .map(|(i, a)| format!(
                "{{\"sprite\": {}, \"entries\": {}}}",
                jstr(a.id.file()),
                counts.by_atlas[i]
            ))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(s, "    \"with_footprints\": {},", counts.with_footprints);
    let _ = writeln!(s, "    \"rocks\": {},", counts.rocks);
    let _ = writeln!(s, "    \"rocks_solid\": {},", counts.rocks_solid);
    let _ = writeln!(s, "    \"rocks_split_feet\": {},", counts.rocks_split_feet);
    let _ = writeln!(s, "    \"trees\": {},", counts.trees);
    let _ = writeln!(
        s,
        "    \"trees_with_canopy_split\": {}",
        counts.trees_with_canopy_split
    );
    s.push_str("  },\n");

    // Entries
    s.push_str("  \"entries\": [\n");
    for (i, e) in entries.iter().enumerate() {
        let comma = if i + 1 == entries.len() { "" } else { "," };
        let _ = writeln!(s, "    {}{}", entry_json(e), comma);
    }
    s.push_str("  ]\n");
    s.push_str("}\n");
    s
}

// ============================================================================
// Main
// ============================================================================

fn print_help() {
    println!(
        "world_bake — bake the smooth-terrain world prop manifest + atlas copies\n\n\
         Usage:\n  \
           world_bake [--out DIR] [--check]\n\n\
         Options:\n  \
           --out DIR   output directory (default: <crate>/../../assets/world = godot/assets/world)\n  \
           --check     verify the existing output matches a fresh bake (writes nothing)\n  \
           -h, --help  show this help"
    );
}

fn print_report(
    counts: &Counts,
    atlases: &[AtlasData; 4],
    entries: &[Entry],
    warnings: &[String],
    out_dir: &Path,
) {
    println!("world_bake: {} entries ({} biomes x {} prop kinds, variants 0..variant_count)", entries.len(), Biome::ALL.len(), PropKind::ALL.len());
    println!(
        "  per biome: {}",
        Biome::ALL
            .iter()
            .enumerate()
            .map(|(i, &b)| format!("{}= {}", b.name(), counts.per_biome[i]))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "  per kind: {}",
        PropKind::ALL
            .iter()
            .enumerate()
            .map(|(i, &k)| format!("{}={}", k.name(), counts.per_kind[i]))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "  per atlas: {}",
        atlases
            .iter()
            .enumerate()
            .map(|(i, a)| format!("{}={} ({}x{}, {} bytes, sha256 {})", a.id.file(), counts.by_atlas[i], a.w, a.h, a.png.len(), &sha256_hex(a.png)[..16]))
            .collect::<Vec<_>>()
            .join("; ")
    );
    println!(
        "  footprints: {} entries; rocks: {} (solid {}, split-feet {}); trees: {} (canopy split {})",
        counts.with_footprints,
        counts.rocks,
        counts.rocks_solid,
        counts.rocks_split_feet,
        counts.trees,
        counts.trees_with_canopy_split
    );
    println!(
        "  verification: {}/{} entries resolved to an in-bounds atlas rect whose crop is pixel-identical to prop_sprite() and whose dimensions/base_offset_y match; every sprite has non-zero alpha",
        counts.verified,
        entries.len()
    );
    for w in warnings {
        println!("  WARNING: {w}");
    }
    println!("  output: {}", out_dir.display());
}

fn main() -> ExitCode {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out_arg: Option<PathBuf> = None;
    let mut check = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => {
                let Some(v) = args.next() else {
                    eprintln!("--out needs a directory");
                    return ExitCode::from(2);
                };
                out_arg = Some(PathBuf::from(v));
            }
            "--check" => check = true,
            "--help" | "-h" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_help();
                return ExitCode::from(2);
            }
        }
    }
    let out_dir = out_arg.unwrap_or_else(|| crate_dir.join("../../assets/world"));

    // ===== 1. Atlases from the embedded bytes (same bytes prop_sprite draws from) =====
    let atlases = [
        AtlasData::new(AtlasId::Flora),
        AtlasData::new(AtlasId::Grass),
        AtlasData::new(AtlasId::Rock),
        AtlasData::new(AtlasId::ImportedRock),
    ];

    // The on-disk Bevy assets must still equal the embedded bytes, otherwise the binary
    // is stale and the manifest would describe art the game no longer ships.
    let Some(repo_root) = crate_dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) else {
        eprintln!("FATAL: cannot derive the repo root from {}", crate_dir.display());
        return ExitCode::from(1);
    };
    for a in &atlases {
        let src = repo_root.join(a.id.bevy_source());
        match fs::read(&src) {
            Ok(disk) if disk == a.png => {}
            Ok(_) => {
                eprintln!(
                    "FATAL: on-disk {} differs from the bytes embedded in this binary; rebuild world_bake (cargo build --release --offline)",
                    a.id.bevy_source()
                );
                return ExitCode::from(1);
            }
            Err(e) => {
                eprintln!("FATAL: cannot read {}: {e}", src.display());
                return ExitCode::from(1);
            }
        }
    }

    // ===== 2. Enumerate + verify every sprite =====
    let (entries, counts, warnings) = match bake_entries(&atlases) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("FATAL: {e}");
            return ExitCode::from(1);
        }
    };

    // ===== 3. Manifest =====
    let manifest = build_manifest(&atlases, &entries, &counts);

    // ===== 4. Write or check =====
    if check {
        let mut ok = true;
        for a in &atlases {
            let path = out_dir.join(a.id.file());
            match fs::read(&path) {
                Ok(bytes) if bytes == a.png => println!("OK   {} ({} bytes)", path.display(), bytes.len()),
                Ok(_) => {
                    println!("DIFF {} (atlas bytes differ from the embedded source)", path.display());
                    ok = false;
                }
                Err(e) => {
                    println!("MISS {} ({e})", path.display());
                    ok = false;
                }
            }
        }
        let mpath = out_dir.join("manifest.json");
        match fs::read_to_string(&mpath) {
            Ok(existing) if existing == manifest => {
                println!("OK   {} ({} bytes)", mpath.display(), existing.len());
            }
            Ok(_) => {
                println!("DIFF {} (differs from a fresh bake)", mpath.display());
                ok = false;
            }
            Err(e) => {
                println!("MISS {} ({e})", mpath.display());
                ok = false;
            }
        }
        if ok {
            print_report(&counts, &atlases, &entries, &warnings, &out_dir);
            println!("world_bake --check: UP TO DATE");
            ExitCode::SUCCESS
        } else {
            println!("world_bake --check: STALE — rerun `world_bake` to regenerate");
            ExitCode::FAILURE
        }
    } else {
        if let Err(e) = fs::create_dir_all(&out_dir) {
            eprintln!("FATAL: cannot create {}: {e}", out_dir.display());
            return ExitCode::from(1);
        }
        // Copy the atlases byte-identical (same embedded bytes prop_sprite draws from).
        for a in &atlases {
            let dest = out_dir.join(a.id.file());
            if let Err(e) = fs::write(&dest, a.png) {
                eprintln!("FATAL: cannot write {}: {e}", dest.display());
                return ExitCode::from(1);
            }
            match fs::read(&dest) {
                Ok(back) if back == a.png => {}
                Ok(_) => {
                    eprintln!("FATAL: {} did not round-trip byte-identically", dest.display());
                    return ExitCode::from(1);
                }
                Err(e) => {
                    eprintln!("FATAL: cannot re-read {}: {e}", dest.display());
                    return ExitCode::from(1);
                }
            }
        }
        let mpath = out_dir.join("manifest.json");
        if let Err(e) = fs::write(&mpath, manifest.as_bytes()) {
            eprintln!("FATAL: cannot write {}: {e}", mpath.display());
            return ExitCode::from(1);
        }
        match fs::read_to_string(&mpath) {
            Ok(back) if back == manifest => {}
            Ok(_) => {
                eprintln!("FATAL: {} did not round-trip exactly", mpath.display());
                return ExitCode::from(1);
            }
            Err(e) => {
                eprintln!("FATAL: cannot re-read {}: {e}", mpath.display());
                return ExitCode::from(1);
            }
        }
        println!(
            "world_bake: wrote {} atlases + manifest.json ({} bytes, sha256 {})",
            atlases.len(),
            manifest.len(),
            sha256_hex(manifest.as_bytes())
        );
        print_report(&counts, &atlases, &entries, &warnings, &out_dir);
        ExitCode::SUCCESS
    }
}
