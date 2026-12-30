//! Deterministic **pure-environment** world-life layer for the smooth heightfield
//! terrain (NO houses or built structures — environment first):
//!
//! * **Water rocks & shore stones** — imported Klyssilla clusters/ledges normalised to the R3
//!   look (`crate::terrain::rock_import::water_rock_sprite`, scene-keyed, medium/large rocks
//!   only) first, falling back to the procedural [`crate::water::render_water_rock_sprite`];
//!   small riffle stones and all shore stones use the project's own procedural
//!   [`crate::water::render_shore_stone_sprite`] / water composer in rivers, plunge pools, beaches,
//!   and lake rims.
//! * **Procedural water flora** — royal platter lily pads with `PinkLotus` / `CreamLily` /
//!   `GoldenLily` blooms and cattail / blue-flag iris / pickerelweed / arrowhead reed beds
//!   in the exact `src/water.rs` palettes.
//!
//! Live animated water (flowing caustics, scrolling waterfalls, player ripples),
//! swimming fish, and moving critters live in [`super::water_live`].

use terrain_smooth::hash::hash2;
use terrain_smooth::noise::{fbm, smoothstep};
use terrain_smooth::{
    Biome, ClimateGrid, MAX_Z, NodeGrid, Sample, SmoothTerrain, TILE_PX, TrailIndex,
    biome_weights_coupled, height_of, in_transition, is_beach, slope_mag_of, tier_width,
};

use bevy::prelude::*;

use crate::water::{WaterSceneKind, render_shore_stone_sprite, render_water_rock_sprite};

use super::runtime::{
    CameraRig, Explorer, PLAYER_Z_BIAS, PropSortY, PropSprite, SORT_Z_PER_PX, SPRITE_Z_BASE,
    SmoothWorld,
};
use super::water_world::{
    STYLE_BEACH, STYLE_CENOTE, STYLE_OCEAN, STYLE_POND, STYLE_RIVER, STYLE_SWAMP, WaterInfo,
    classify_water,
};

/// Draw order layer relative to terrain tiles and y-sorted props/player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LifeLayer {
    /// Submerged articulated fish & seabed shadows (drawn over the baked water tile,
    /// beneath lily pads, rocks, flora, props and player).
    Underwater = 0,
    /// Floating lotus lilies and platter pads resting on calm water.
    Floating = 1,
    /// Y-sorted grounded items: water rocks, shore stones, reeds, frogs, turtles,
    /// crabs, striders, and authored fantasy objects.
    Ground = 2,
    /// Hovering jewel dragonflies drawn above ground life.
    Air = 3,
}

/// What kind of world-life object a sprite is, for the shader FX pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifeKind {
    /// Water rock / shore stone (rigid, rim light + cast shadow).
    Rock,
    /// Cattail/iris/reed clump (sways with the wind, casts a shadow).
    Reed,
    /// Floating lily pad / lotus bloom.
    Lily,
}

/// One placed sprite emitted by [`collect_tile_life`].
#[derive(Clone, Debug)]
pub struct LifeSprite {
    pub kind: LifeKind,
    /// World X of the sprite's bottom-centre (or centre for submerged/floating/air).
    pub x: i32,
    /// World Y (DOWN) of the sprite's base point on the ground plane (the screen row
    /// `sy` is height-projected and not a world Y).
    pub wy: i32,
    /// Projected screen base Y (`world_y − z(x, y)`).
    pub sy: i32,
    /// Implied view depth of the base point: `world_y + z(x, y)`. Larger = closer to the
    /// camera, so ground-anchored life sorts against the explorer and props by this value
    /// (the projected screen row `sy = y − z` is NOT a valid depth order on slopes).
    pub sort_depth: f32,
    pub layer: LifeLayer,
    pub width: u32,
    pub height: u32,
    /// Rows below the base contact line (mirrors `SpriteImage::base_offset_y`).
    pub base_offset_y: u32,
    /// Straight RGBA8 pixel buffer (`width * height * 4`).
    pub pixels: Vec<u8>,
}

/// Map a smooth-terrain biome onto the closest `WaterSceneKind` rock/fish/critter theme.
#[inline]
fn water_scene_for(biome: Biome, coast: bool) -> WaterSceneKind {
    if coast {
        return match biome {
            Biome::GloamfenMarsh => WaterSceneKind::Swamp,
            _ => WaterSceneKind::Beach,
        };
    }
    match biome {
        Biome::GloamfenMarsh => WaterSceneKind::Swamp,
        Biome::Rainforest => WaterSceneKind::Cenote,
        Biome::EmeraldMeadow | Biome::AutumnWoodland | Biome::SunlitSavanna => WaterSceneKind::Pond,
        Biome::SnowyAlpine | Biome::BorealTaiga | Biome::HighlandRock => WaterSceneKind::River,
        Biome::SunbakedDesert => WaterSceneKind::Cenote,
    }
}

/// Draw a royal lily pad (with optional lotus bloom) in the exact `src/water.rs` palette.
fn render_lotus_lily(
    variant: u8,
    rx: i32,
    ry: i32,
    has_flower: bool,
    seed: u64,
) -> (u32, u32, Vec<u8>) {
    let w = (rx * 2 + 4) as u32;
    let h = (ry * 2 + 6) as u32;
    let mut px = vec![0u8; (w * h * 4) as usize];
    let put = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let o = (y as usize * w as usize + x as usize) * 4;
            buf[o..o + 4].copy_from_slice(&c);
        }
    };
    let cx = w as i32 / 2;
    let cy = h as i32 / 2 + 1;
    let notch_ang = (((seed & 255) as f32) / 255.0 - 0.5) * 2.4;
    let (ca, sa) = (notch_ang.cos(), notch_ang.sin());
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let dx = (x - cx) as f32 / rx as f32;
            let dy = (y - cy) as f32 / ry as f32;
            let d2 = dx * dx + dy * dy;
            if d2 > 1.05 {
                continue;
            }
            // V-notch rotated by seed.
            let nx = dx * ca + dy * sa;
            let ny = -dx * sa + dy * ca;
            if nx > 0.12 && ny.abs() < nx * 0.42 {
                continue;
            }
            let c = if d2 > 0.78 {
                [24, 64, 48, 255]
            } else if dx + dy < -0.55 {
                [156, 218, 112, 255]
            } else if dx + dy < 0.05 {
                [118, 192, 96, 255]
            } else if d2 < 0.52 {
                [58, 138, 76, 255]
            } else {
                [38, 102, 66, 255]
            };
            put(&mut px, x, y, c);
        }
    }
    if has_flower {
        let (hi, mid, shad, core_hi, core_lo) = match variant % 3 {
            0 => (
                [255, 224, 234, 255],
                [246, 166, 192, 255],
                [206, 110, 148, 255],
                [255, 228, 116, 255],
                [226, 166, 62, 255],
            ),
            1 => (
                [255, 252, 240, 255],
                [240, 228, 200, 255],
                [198, 186, 166, 255],
                [254, 218, 96, 255],
                [218, 152, 54, 255],
            ),
            _ => (
                [255, 242, 166, 255],
                [242, 200, 92, 255],
                [192, 140, 56, 255],
                [255, 250, 210, 255],
                [210, 128, 48, 255],
            ),
        };
        let fx = cx - 1;
        let fy = cy - 1;
        for &(ox, oy, c) in &[
            (-2, 0, shad),
            (2, 0, shad),
            (-1, 1, shad),
            (1, 1, shad),
            (0, 1, mid),
            (-1, 0, mid),
            (1, 0, mid),
            (-1, -1, hi),
            (0, -1, hi),
            (1, -1, mid),
            (0, -2, hi),
            (0, 0, core_hi),
            (0, 1, core_lo),
        ] {
            put(&mut px, fx + ox, fy + oy, c);
        }
    }
    (w, h, px)
}

/// Draw a clump of reeds / cattails / blue-flag iris / pickerelweed using the exact
/// `src/water.rs` flora palette.
fn render_reed_clump(style: u8, seed: u64) -> (u32, u32, u32, Vec<u8>) {
    let w = 22u32;
    let h = 24u32;
    let mut px = vec![0u8; (w * h * 4) as usize];
    let put = |buf: &mut [u8], x: i32, y: i32, c: [u8; 4]| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let o = (y as usize * w as usize + x as usize) * 4;
            buf[o..o + 4].copy_from_slice(&c);
        }
    };
    const REED_HI: [u8; 4] = [174, 214, 112, 255];
    const REED_MID: [u8; 4] = [104, 166, 86, 255];
    const REED_SHAD: [u8; 4] = [56, 114, 68, 255];
    const REED_BASE: [u8; 4] = [32, 72, 54, 255];
    const CAT_HI: [u8; 4] = [184, 118, 66, 255];
    const CAT_MID: [u8; 4] = [134, 82, 48, 255];
    const CAT_SHAD: [u8; 4] = [80, 48, 34, 255];
    const IRIS_HI: [u8; 4] = [166, 186, 250, 255];
    const IRIS_MID: [u8; 4] = [96, 120, 224, 255];
    const PICK_HI: [u8; 4] = [212, 168, 246, 255];
    const PICK_MID: [u8; 4] = [148, 102, 206, 255];
    const ARR_HI: [u8; 4] = [252, 252, 242, 255];

    let base_y = 21i32;
    let stalks = 5 + (seed % 3) as i32;
    for i in 0..stalks {
        let hs = hash2(seed ^ 0xBEEF, i, 7);
        let sx = 4 + (i * 14 / stalks.max(1)) + ((hs & 3) as i32 - 1);
        let sh = 10 + ((hs >> 4) % 9) as i32;
        let lean = (((hs >> 8) % 3) as i32) - 1;
        for dy in 0..sh {
            let x = sx + (lean * dy) / sh.max(1);
            let y = base_y - dy;
            let c = if dy <= 2 {
                REED_BASE
            } else if dy <= sh / 3 {
                REED_SHAD
            } else if dy >= sh - 3 {
                REED_HI
            } else {
                REED_MID
            };
            put(&mut px, x, y, c);
        }
        // Signature head on every other stalk.
        if i % 2 == 0 {
            let tx = sx + lean;
            let ty = base_y - sh;
            match style % 4 {
                0 => {
                    // Cattail head
                    for dy in 0..4 {
                        put(&mut px, tx, ty + dy, if dy == 0 { CAT_HI } else { CAT_MID });
                        put(&mut px, tx + 1, ty + dy, CAT_SHAD);
                    }
                    put(&mut px, tx, ty - 1, REED_HI);
                }
                1 => {
                    // Blue-flag iris
                    put(&mut px, tx, ty, IRIS_HI);
                    put(&mut px, tx - 1, ty + 1, IRIS_MID);
                    put(&mut px, tx + 1, ty + 1, IRIS_MID);
                }
                2 => {
                    // Pickerelweed spike
                    put(&mut px, tx, ty - 1, PICK_HI);
                    put(&mut px, tx, ty, PICK_MID);
                    put(&mut px, tx, ty + 1, PICK_MID);
                }
                _ => {
                    // White arrowhead blossom
                    put(&mut px, tx, ty, ARR_HI);
                    put(&mut px, tx - 1, ty, ARR_HI);
                    put(&mut px, tx, ty + 1, REED_HI);
                }
            }
        }
    }
    (w, h, 2, px)
}

/// Water-scene theme for a live-water style code (see `water_world::STYLE_*`), so an
/// in-water boulder is drawn in the palette of the water body that actually renders there.
#[inline]
fn scene_for_style(style: u8) -> WaterSceneKind {
    match style {
        STYLE_POND => WaterSceneKind::Pond,
        STYLE_CENOTE => WaterSceneKind::Cenote,
        STYLE_RIVER => WaterSceneKind::River,
        STYLE_SWAMP => WaterSceneKind::Swamp,
        _ => WaterSceneKind::Beach, // STYLE_OCEAN / STYLE_BEACH share the coast rock set
    }
}

/// Scene key used by the imported water/shore rock banks (`src/terrain/rock_import.rs`).
#[inline]
fn imported_scene_key(scene: WaterSceneKind) -> &'static str {
    match scene {
        WaterSceneKind::Beach | WaterSceneKind::Ocean => "Beach",
        WaterSceneKind::Pond => "Pond",
        WaterSceneKind::Cenote => "Cenote",
        WaterSceneKind::River => "River",
        WaterSceneKind::Swamp => "Swamp",
    }
}

/// In-water rock sprite: imported Klyssilla rocks normalised to the game's look first
/// (small stones for riffles/coast, clusters for still water, clusters/ledges for river
/// pools), falling back to the procedural `water.rs` composer if a bucket is missing.
fn water_rock_source(scene: WaterSceneKind, width_px: i32, seed: u64) -> (u32, u32, u32, Vec<u8>) {
    if let Some(s) = crate::terrain::rock_import::water_rock_sprite(
        imported_scene_key(scene),
        width_px,
        seed,
    ) {
        return (s.width, s.height, s.base_offset_y, s.pixels);
    }
    render_water_rock_sprite(scene, width_px, (seed as i32) & 0xFFFF)
}

/// The painter's golden-sand band: inside the coast beach band AND outside the river-bank
/// corridor the painter draws before sand (river mouths are grass/gravel banks, not sand).
#[inline]
fn on_painted_beach(s: &Sample) -> bool {
    is_beach(s) && s.river >= 1.36 && s.rdist >= 40.0
}

/// Colour the water takes around an in-water rock, per scene.
#[inline]
fn waterline_tint(scene: WaterSceneKind) -> [u8; 3] {
    match scene {
        WaterSceneKind::Beach | WaterSceneKind::Ocean => [58, 146, 190],
        WaterSceneKind::Pond => [92, 164, 152],
        WaterSceneKind::Cenote => [56, 140, 170],
        WaterSceneKind::River => [78, 160, 204],
        WaterSceneKind::Swamp => [58, 84, 64],
    }
}

/// Sink a water rock into the water surface so the water **cuts** it: the rock rows below
/// the waterline are redrawn as a translucent water-tinted silhouette, the old baked
/// ground-shadow band (meaningless on water) is dropped, and a broken foam collar plus —
/// in flowing rivers — a short downstream wake are drawn at the waterline. The sprite's
/// base line moves up to the waterline, so the rock hangs *into* the water instead of
/// floating on top of it. Returns the new `base_offset_y` and pixels.
fn submerge_water_rock(
    scene: WaterSceneKind,
    w: u32,
    h: u32,
    off: u32,
    mut px: Vec<u8>,
    flow: Option<(f32, f32)>,
    seed: u64,
) -> (u32, Vec<u8>) {
    let wi = w as i32;
    let hi = h as i32;
    let c = hi - 1 - off as i32; // old contact row (bottom of the rock art)
    if c < 4 {
        return (off, px);
    }
    // 2..6 rows of the rock sit below the waterline.
    let sub = ((c as f32 * 0.28).round() as i32).clamp(2, 6).min(c - 2);
    let wl = c - sub; // waterline row: rock rows below it are submerged
    let tint = waterline_tint(scene);
    let at = |x: i32, y: i32| -> Option<usize> {
        (x >= 0 && y >= 0 && x < wi && y < hi).then(|| ((y * wi + x) * 4) as usize)
    };
    let mut span: Option<(i32, i32)> = None;
    {
        let (mut lo, mut hi_x) = (i32::MAX, i32::MIN);
        for y in wl..=c {
            for x in 0..wi {
                let o = ((y * wi + x) * 4) as usize;
                if px[o + 3] >= 128 {
                    lo = lo.min(x);
                    hi_x = hi_x.max(x);
                }
            }
        }
        if lo <= hi_x {
            span = Some((lo, hi_x));
        }
    }

    // 1. Submerged rock rows → translucent water-tinted silhouette; old shadow rows dropped.
    for y in (wl + 1)..hi {
        for x in 0..wi {
            let o = ((y * wi + x) * 4) as usize;
            let a = px[o + 3];
            if a == 0 {
                continue;
            }
            if y > c || a < 255 {
                // Old baked ground shadow / soft pixels: there is no ground on water.
                px[o + 3] = 0;
            } else {
                for k in 0..3 {
                    px[o + k] = ((px[o + k] as u16 * 42 + tint[k] as u16 * 58) / 100) as u8;
                }
                px[o + 3] = 112;
            }
        }
    }

    // 2. Broken foam collar where the water surface meets the rock.
    if let Some((lo, hi_x)) = span {
        for y in wl..=(wl + 2).min(hi - 1) {
            let grow = y - wl;
            for x in (lo - 3 - grow * 2)..=(hi_x + 3 + grow * 2) {
                let Some(o) = at(x, y) else { continue };
                let hsh =
                    (x as u32).wrapping_mul(37) ^ (y as u32).wrapping_mul(101) ^ (seed as u32);
                if px[o + 3] != 0 {
                    // Water lapping across the rock face right at the waterline: a broken
                    // pale foam line cutting horizontally through the lowest rock row.
                    if grow == 0 && px[o + 3] == 255 && (hsh % 9) < 4 {
                        px[o..o + 3].copy_from_slice(&[238, 250, 248]);
                        px[o + 3] = 215;
                    }
                    continue;
                }
                let draw = match grow {
                    0 => (hsh % 7) < 5,
                    1 => (hsh % 7) < 4,
                    _ => (hsh % 7) < 2,
                };
                if draw {
                    let alpha: u8 = match grow {
                        0 => 232,
                        1 => 190,
                        _ => 150,
                    };
                    px[o..o + 3].copy_from_slice(&[232, 248, 246]);
                    px[o + 3] = alpha;
                }
            }
        }
        // 3. Flowing water: a short broken wake trailing downstream + an upstream notch.
        if let Some((fx, fy)) = flow {
            let len = (fx * fx + fy * fy).sqrt();
            if len > 0.05 {
                let (ux, uy) = (fx / len, fy / len);
                let sx = if ux >= 0.0 { hi_x + 2 } else { lo - 2 };
                let sy = wl + 1 + (uy.abs() * 2.0).round() as i32;
                for step in 0..6i32 {
                    let t = step as f32 + 1.0;
                    let x = sx + (ux * t * 2.4).round() as i32;
                    let y = sy + (uy * t * 0.9).round() as i32;
                    for dy in 0..2i32 {
                        let Some(o) = at(x, y + dy) else { continue };
                        if px[o + 3] != 0 {
                            continue;
                        }
                        let hsh = (x as u32).wrapping_mul(53)
                            ^ ((y + dy) as u32).wrapping_mul(17)
                            ^ ((seed >> 3) as u32);
                        if (hsh % 5) < 3 {
                            px[o..o + 3].copy_from_slice(&[226, 244, 244]);
                            px[o + 3] = 212u8.saturating_sub(step as u8 * 24 + (dy as u8) * 60);
                        }
                    }
                }
                for k in 0..2i32 {
                    let x = if ux >= 0.0 { lo - 2 - k } else { hi_x + 2 + k };
                    let y = wl + k;
                    if let Some(o) = at(x, y)
                        && px[o + 3] == 0
                    {
                        px[o..o + 3].copy_from_slice(&[236, 250, 248]);
                        px[o + 3] = 200 - (k as u8) * 50;
                    }
                }
            }
        }
    }
    (off + sub as u32, px)
}

// ---------------------------------------------------------------------------
// Beach finds — small hand-pixelled shore objects (scallop, conch, starfish,
// driftwood, sea pebbles, seaweed wrack). 1 px warm-umber outline, flat cel
// planes lit from the top-left, soft contact-shadow rows below the base line.
// ---------------------------------------------------------------------------

/// Tiny RGBA canvas for the beach finds. Art occupies rows `0..art_h`; the contact row is
/// `art_h - 1` and the `shadow_rows` below it are the soft ground shadow (`base_offset_y`).
struct MiniCanvas {
    w: i32,
    art_h: i32,
    h: i32,
    px: Vec<[u8; 4]>,
}

impl MiniCanvas {
    fn new(w: i32, art_h: i32, shadow_rows: i32) -> Self {
        Self {
            w,
            art_h,
            h: art_h + shadow_rows,
            px: vec![[0; 4]; (w * (art_h + shadow_rows)) as usize],
        }
    }

    #[inline]
    fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x >= 0 && y >= 0 && x < self.w && y < self.art_h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    #[inline]
    fn opaque(&self, x: i32, y: i32) -> bool {
        x >= 0
            && y >= 0
            && x < self.w
            && y < self.art_h
            && self.px[(y * self.w + x) as usize][3] > 0
    }

    fn outline(&mut self, col: [u8; 4]) {
        let mut marks = Vec::new();
        for y in 0..self.art_h {
            for x in 0..self.w {
                if self.px[(y * self.w + x) as usize][3] != 0 {
                    continue;
                }
                if self.opaque(x - 1, y)
                    || self.opaque(x + 1, y)
                    || self.opaque(x, y - 1)
                    || self.opaque(x, y + 1)
                {
                    marks.push((x, y));
                }
            }
        }
        for (x, y) in marks {
            self.put(x, y, col);
        }
    }

    fn ground_shadow(&mut self, cx: f32, rx: f32, shadow_rows: i32) {
        for r in 0..shadow_rows {
            let y = self.art_h + r;
            let a = if r == 0 { 88 } else { 48 };
            let half = rx * (1.0 - 0.30 * r as f32 / shadow_rows.max(1) as f32);
            for x in 0..self.w {
                let dx = (x as f32 + 0.5 - cx) / half.max(0.6);
                if dx * dx <= 1.0 {
                    let i = (y * self.w + x) as usize;
                    if self.px[i][3] == 0 {
                        self.px[i] = [20, 24, 34, a];
                    }
                }
            }
        }
    }

    fn finish(self, base_offset_y: u32) -> (u32, u32, u32, Vec<u8>) {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            out.extend_from_slice(p);
        }
        (self.w as u32, self.h as u32, base_offset_y, out)
    }
}

/// Render one deterministic beach find (0 scallop, 1 conch, 2 starfish, 3 driftwood,
/// 4 sea pebbles, 5 seaweed wrack): `(width, height, base_offset_y, rgba)`.
fn render_beach_decor(style: u8, seed: u64) -> (u32, u32, u32, Vec<u8>) {
    const INK: [u8; 4] = [42, 28, 20, 255];
    let flip = (seed & 1) == 0;
    let mut c = match style % 6 {
        0 => {
            // Scallop shell: cream fan with warm pink ribs, hinge at the bottom centre.
            let (hi, mid, rib): ([u8; 4], [u8; 4], [u8; 4]) = (
                [252, 240, 216, 255],
                [228, 204, 168, 255],
                [234, 158, 142, 255],
            );
            let mut c = MiniCanvas::new(11, 6, 1);
            let (cx, cy) = (5.0f32, 5.0f32);
            for y in 0..6 {
                for x in 0..11 {
                    let dx = x as f32 - cx;
                    let dy = cy - y as f32;
                    if dy < -0.5 {
                        continue;
                    }
                    let r = (dx * dx + dy * dy).sqrt();
                    if r > 5.3 || dx.abs() > (dy + 2.4) * 0.95 {
                        continue;
                    }
                    let ang = dx.atan2(dy + 0.6);
                    let rib_i = ((ang * 5.2).floor() as i32).rem_euclid(2);
                    let col = if rib_i == 0 {
                        rib
                    } else if dx + dy < -2.0 {
                        hi
                    } else {
                        mid
                    };
                    c.put(x, y, col);
                }
            }
            c.outline(INK);
            c.ground_shadow(cx + 0.5, 5.4, 1);
            c
        }
        1 => {
            // Conch shell: banded cream spiral with a pink spire and an open aperture.
            let (hi, mid, shade, spire): ([u8; 4], [u8; 4], [u8; 4], [u8; 4]) = (
                [250, 232, 206, 255],
                [222, 186, 146, 255],
                [170, 126, 96, 255],
                [226, 132, 110, 255],
            );
            let mut c = MiniCanvas::new(11, 6, 1);
            for y in 0..6 {
                for x in 0..11 {
                    let dx = (x as f32 - 4.6) / 3.9;
                    let dy = (y as f32 - 3.1) / 2.7;
                    if dx * dx + dy * dy > 1.0 {
                        continue;
                    }
                    let col = if y >= 4 {
                        shade
                    } else if y == 3 || x >= 6 {
                        mid
                    } else if x + y < 4 {
                        hi
                    } else {
                        mid
                    };
                    c.put(x, y, col);
                }
            }
            c.put(8, 2, spire);
            c.put(9, 1, spire);
            c.put(9, 2, mid);
            c.put(3, 4, [120, 74, 58, 255]);
            c.put(4, 4, [120, 74, 58, 255]);
            c.outline(INK);
            c.ground_shadow(5.2, 5.2, 1);
            c
        }
        2 => {
            // Starfish: five chunky arms, coral with a pale centre and sun-side tips.
            let (hi, mid, shade): ([u8; 4], [u8; 4], [u8; 4]) = (
                [255, 190, 132, 255],
                [238, 128, 86, 255],
                [188, 86, 60, 255],
            );
            let mut c = MiniCanvas::new(11, 8, 1);
            let rot = ((seed >> 8) & 7) as f32 * 0.35;
            let (cx, cy) = (5.2f32, 4.0f32);
            for y in 0..8 {
                for x in 0..11 {
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let d = (dx * dx + dy * dy).sqrt();
                    let ang = dy.atan2(dx) - rot;
                    let arm = 1.9 + 2.8 * (2.5 * ang).cos().abs().powf(0.55);
                    if d > arm {
                        continue;
                    }
                    let col = if d < 1.15 {
                        hi
                    } else if dx + dy > 2.4 {
                        shade
                    } else {
                        mid
                    };
                    c.put(x, y, col);
                }
            }
            c.outline(INK);
            c.ground_shadow(cx + 0.3, 5.2, 1);
            c
        }
        3 => {
            // Driftwood: sun-bleached log with a broken branch stub and two knots.
            let (hi, mid, shade, knot): ([u8; 4], [u8; 4], [u8; 4], [u8; 4]) = (
                [204, 184, 152, 255],
                [164, 138, 108, 255],
                [112, 88, 66, 255],
                [78, 58, 44, 255],
            );
            let mut c = MiniCanvas::new(18, 6, 1);
            for y in 0..6 {
                for x in 0..18 {
                    let in_log = (1..=16).contains(&x)
                        && (1..=4).contains(&y)
                        && !((x == 1 || x == 16) && (y == 1 || y == 4));
                    if in_log {
                        let col = if y == 1 {
                            hi
                        } else if y == 4 {
                            shade
                        } else if (x / 3) % 2 == 0 {
                            mid
                        } else {
                            shade
                        };
                        c.put(x, y, col);
                    }
                }
            }
            c.put(11, 0, hi);
            c.put(12, 0, mid);
            c.put(11, 1, mid);
            c.put(6, 2, knot);
            c.put(6, 3, knot);
            c.put(13, 3, knot);
            c.put(14, 2, shade);
            c.outline(INK);
            c.ground_shadow(9.0, 8.2, 1);
            c
        }
        4 => {
            // Sea pebbles: three wave-worn stones, lit top-left, cool slate shadows.
            let (hi, mid, dark): ([u8; 4], [u8; 4], [u8; 4]) = (
                [196, 198, 192, 255],
                [140, 144, 146, 255],
                [86, 94, 104, 255],
            );
            let mut c = MiniCanvas::new(13, 6, 1);
            let pebbles = [
                (4.6f32, 3.2f32, 3.1f32, 2.3f32, 0u8),
                (9.6, 3.9, 2.2, 1.6, 1),
                (1.9, 4.2, 1.6, 1.2, 2),
            ];
            for &(px, py, rx, ry, tone) in &pebbles {
                if tone == 2 && (seed & 2) != 0 {
                    continue;
                }
                for y in 0..6 {
                    for x in 0..13 {
                        let dx = (x as f32 - px) / rx;
                        let dy = (y as f32 - py) / ry;
                        if dx * dx + dy * dy > 1.0 {
                            continue;
                        }
                        let col = if dx + dy < -0.5 {
                            hi
                        } else if dx + dy > 0.45 {
                            dark
                        } else {
                            mid
                        };
                        c.put(x, y, col);
                    }
                }
            }
            c.outline(INK);
            c.ground_shadow(6.4, 6.0, 1);
            c
        }
        _ => {
            // Seaweed wrack: a strand of olive kelp washed up on the sand, gold floats.
            let (hi, mid, dark, float): ([u8; 4], [u8; 4], [u8; 4], [u8; 4]) = (
                [162, 178, 112, 255],
                [112, 138, 86, 255],
                [66, 88, 58, 255],
                [220, 176, 92, 255],
            );
            let mut c = MiniCanvas::new(14, 6, 1);
            for x in 1..13 {
                let ph = (seed & 7) as f32 * 0.35;
                let y = 3.0 + (x as f32 * 0.85 + ph).sin() * 1.15;
                let yi = y.round() as i32;
                c.put(x, yi, hi);
                c.put(x, yi + 1, mid);
                if x % 4 == 1 {
                    c.put(x, yi + 2, dark);
                }
                if x == 4 || x == 10 {
                    c.put(x, yi - 1, float);
                }
            }
            c.outline(INK);
            c.ground_shadow(7.0, 6.2, 1);
            c
        }
    };
    if flip {
        for y in 0..c.art_h {
            for x in 0..c.w / 2 {
                let a = (y * c.w + x) as usize;
                let b = (y * c.w + (c.w - 1 - x)) as usize;
                c.px.swap(a, b);
            }
        }
    }
    c.finish(1)
}

#[inline]
fn is_near_water(biome: Biome, s: &Sample) -> bool {
    s.coast > -0.045
        || s.river < 1.38
        || (biome == Biome::GloamfenMarsh && s.pool > 0.14)
        || (biome == Biome::SunbakedDesert && s.pool > 0.36)
        || (biome == Biome::Rainforest && s.pool > 0.28)
        || (biome == Biome::EmeraldMeadow && s.pool > 0.38)
}

// ---------------------------------------------------------------------------
// Deterministic world-anchored layers
//
// Every layer is a pure function of world position: jittered cells are hashed with
// `hash2`, clusters are seeded by the cell hash, and children use world-anchored child
// hashes. No sequential PRNG, no `HashMap` iteration — sampling a tile twice (or
// sampling the same halo anchor from two neighbouring tiles) yields identical results.
//
// Sprite ownership: a sprite's rounded screen position `(x, sy)` selects exactly one
// 256×256 screen tile. Cluster layers therefore sample anchor cells out to a halo
// around the tile, so children that land in this tile are emitted here even when their
// anchor cell sits in a neighbouring tile, while children belonging to the neighbour
// are emitted there instead — no clipped or duplicated sprites at tile edges.
// ---------------------------------------------------------------------------

/// Sampling halo (px) around one output tile: must cover the widest anchor cell reach
/// plus bend probe (`LILY_HALO` 36 + `LILY_CELL` 64 + `BEND_PROBE` 8 = 108 px).
const LIFE_HALO: i32 = 116;

/// Lateral distance (px) of the river bend probes either side of the flow normal.
const BEND_PROBE: f32 = 8.0;

/// `classify_water` derives river current as `0.30 + 0.70 * depth`, so raw river
/// `speed` never drops below 0.30, while still water (ponds, cenotes, swamp lakes,
/// calm coast) reports exactly 0.0. All flow gates below are in those raw units:
/// 0.45 is the rapid cutoff and 0.14 selects still water only.
const RAPID_SPEED: f32 = 0.45;
const STILL_SPEED: f32 = 0.14;

/// Narrow tier transitions (cliffs) — cliff-foot toes and waterfall signs share this.
const CLIFF_FOOT_WIDTH: f32 = 8.0;

/// Adjacent water deeper than this (or flowing faster than `RAPID_SPEED`) marks a cut
/// bank — shared by the shoreline probe and the emergent-reed suppression.
const CUT_BANK_DEPTH: f32 = 0.32;

// Emergent reeds / cattails in water — CELL = 40.
const REED_CELL: i32 = 40;
const REED_HALO: i32 = 28;
const REED_MIN_DEPTH: f32 = 0.02;
const REED_MAX_DEPTH: f32 = 0.20;
/// Real shallow bank water: around `REED_MAX_DEPTH` the classifier reports raw speed of
/// `0.30 + 0.70 * depth` (≈ 0.40..0.44), so the calm gate is 0.40 — comfortably under
/// the 0.45 rapid cutoff. (A literal 0.30 raw gate would exclude every flowing river
/// cell, because the classifier's river speed floor is 0.30.)
const REED_MAX_SPEED: f32 = 0.40;
const REED_BED_CHANCE: f32 = 0.62;
const REED_BED_MIN: i32 = 2;
const REED_BED_MAX: i32 = 5;
const REED_ANCHOR_TRIES: i32 = 6;
const REED_BED_TRIES: i32 = 7;

// Lily / lotus colonies — CELL = 64. Halo covers `6.0 + 2.2*7 + 1.8*6 + 2.0` ≈ 35 px.
const LILY_CELL: i32 = 64;
const LILY_HALO: i32 = 36;
const LILY_MIN_DEPTH: f32 = 0.10;
const LILY_MAX_DEPTH: f32 = 0.48;
/// Blooms are concentrated in the shallower calm band.
const LILY_BLOOM_MAX_DEPTH: f32 = 0.32;
const LILY_BLOOM_CHANCE: f32 = 0.62;
/// Minimum centre spacing between two pads: `d >= 1.05 * (rx_i + rx_j)`.
const LILY_SPACING: f32 = 1.05;
const LILY_ANCHOR_TRIES: i32 = 4;
const LILY_PAD_TRIES: i32 = 8;
const LILY_COLONY_CHANCE: f32 = 0.55;
const LILY_COLONY_MIN: i32 = 2;
const LILY_COLONY_MAX: i32 = 7;

// In-water, flow-sorted rocks — CELL = 32.
const ROCK_CELL: i32 = 32;
const ROCK_HALO: i32 = 12; // bend-probe offset (8 px) + rounding
const RIFFLE_MIN_SPEED: f32 = 0.35;
const RIFFLE_MAX_DEPTH: f32 = 0.40;
const RIFFLE_CHANCE: f32 = 0.16;
const RIFFLE_MIN_W: i32 = 10;
const RIFFLE_MAX_W: i32 = 18;
/// River `speed <= 0.25` never occurs (classifier floor 0.30), so the pool band is the
/// deeper channel (`depth 0.30..=0.72`, past the riffle break at 0.40).
const POOL_MIN_DEPTH: f32 = 0.30;
const POOL_MAX_DEPTH: f32 = 0.72;
const POOL_CHANCE: f32 = 0.09;
const POOL_MIN_W: i32 = 18;
const POOL_MAX_W: i32 = 28;
const POND_ROCK_CHANCE: f32 = 0.08;
const POND_ROCK_MAX_DEPTH: f32 = 0.58;
const POND_ROCK_MIN_W: i32 = 12;
const POND_ROCK_MAX_W: i32 = 20;
const OCEAN_ROCK_CHANCE: f32 = 0.03;
const OCEAN_ROCK_MAX_DEPTH: f32 = 0.38;
const OCEAN_ROCK_MIN_W: i32 = 10;
const OCEAN_ROCK_MAX_W: i32 = 18;
const BEACH_ROCK_CHANCE: f32 = 0.055;
const BEACH_ROCK_MAX_DEPTH: f32 = 0.38;
const BEACH_ROCK_MIN_W: i32 = 10;
const BEACH_ROCK_MAX_W: i32 = 18;
const PLUNGE_CHANCE: f32 = 0.10;
const PLUNGE_MIN_W: i32 = 10;
const PLUNGE_MAX_W: i32 = 16;

// Dry-bank shoreline stones & reeds — CELL = 32 / 28.
const SHORE_STONE_CELL: i32 = 32;
const SHORE_STONE_HALO: i32 = 22;
const SHORE_STONE_CHANCE: f32 = 0.14;
const SHORE_STONE_CUT_BONUS: f32 = 0.26;
const SHORE_STONE_CLIFF_BONUS: f32 = 0.22;
const SHORE_STONE_MIN: i32 = 2;
const SHORE_STONE_MAX: i32 = 4;
const SHORE_STONE_ANCHOR_TRIES: i32 = 4;
const SHORE_STONE_TRIES: i32 = 6;
const SHORE_STONE_SMALL_W: (i32, i32) = (6, 12);
const SHORE_STONE_COARSE_W: (i32, i32) = (10, 20);
const DRY_REED_CELL: i32 = 28;
const DRY_REED_HALO: i32 = 28;
const DRY_REED_CHANCE: f32 = 0.50;
const DRY_REED_MIN: i32 = 2;
const DRY_REED_MAX: i32 = 5;
const DRY_REED_ANCHOR_TRIES: i32 = 4;
const DRY_REED_TRIES: i32 = 7;
const SHORE_MAX_SLOPE: f32 = 0.65;
const SHORE_TRAIL_CLEARANCE: f32 = 13.0;

// Beach finds — CELL = 28 along the painted beach band.
const BEACH_CELL: i32 = 28;
const BEACH_FIND_MIN_CHANCE: f32 = 0.02;
const BEACH_FIND_MAX_CHANCE: f32 = 0.42;
const WRACK_CENTER_COAST: f32 = -0.040;
const WRACK_HALF_COAST: f32 = 0.030;

/// A world point evaluated through the tile's halo grids: field sample, soft biome
/// weights, the hash-picked soft biome for ecotone themes, and the water classification.
///
/// `classify_water` receives the **dominant** (argmax) biome — the same pick the water
/// tile bake uses — so a life sprite's water style always matches the water actually
/// painted beneath it. The soft hash pick only drives themes/palettes, letting aquatic
/// and shore looks blend across wide biome borders.
#[derive(Clone, Copy)]
struct LifePoint {
    s: Sample,
    weights: [f32; Biome::COUNT],
    soft: Biome,
    water: Option<WaterInfo>,
}

/// Tile-scoped sampler + ownership checker. Grids are built with a halo so every
/// sampled point (including cluster children and bend probes) lies inside them.
struct LifeTile<'a> {
    terrain: &'a SmoothTerrain,
    nodes: NodeGrid,
    climate: ClimateGrid,
    seed: u64,
    base_seed: u64,
    tx: i32,
    ty: i32,
    x0: i32,
    x1: i32,
}

impl LifeTile<'_> {
    /// Full classification at `(wx, wy)`.
    #[inline]
    fn point(&self, wx: f32, wy: f32, soft_u: f32) -> LifePoint {
        let s = self.nodes.sample_xy(wx, wy);
        self.point_from(s, wx, wy, soft_u)
    }

    /// Full classification from an already-sampled field value (lets callers apply a
    /// cheap field prefilter before paying for climate, weights and `classify_water`).
    #[inline]
    fn point_from(&self, s: Sample, wx: f32, wy: f32, soft_u: f32) -> LifePoint {
        let (t, m) = self.climate.at(wx, wy);
        let weights = biome_weights_coupled(t, m, s.elev, 0.35, s.water_table);
        let soft = pick_biome(&weights, soft_u);
        let water = classify_water(self.terrain, &s, wx, wy, dominant_biome(&weights));
        LifePoint {
            s,
            weights,
            soft,
            water,
        }
    }

    /// Single-owner rule: the 256×256 screen tile containing the rounded sprite base
    /// `(x, sy)` owns it. `tx` and `ty` are that tile's indices.
    #[inline]
    fn owns(&self, wx: i32, wy: i32, z: f32) -> bool {
        let syi = (wy as f32 - z).round() as i32;
        wx.div_euclid(TILE_PX) == self.tx && syi.div_euclid(TILE_PX) == self.ty
    }

    /// Inclusive range of world-anchored cells whose children can land in this tile.
    #[inline]
    fn cell_range(&self, cell: i32, halo: i32) -> (i32, i32, i32, i32) {
        let sy0 = self.ty * TILE_PX;
        let sy1 = sy0 + TILE_PX;
        (
            (self.x0 - halo - 1).div_euclid(cell),
            (self.x1 + halo).div_euclid(cell),
            (sy0 - halo - 1).div_euclid(cell),
            (sy1 - 1 + MAX_Z as i32 + halo + 1).div_euclid(cell),
        )
    }
}

#[inline]
fn dominant_biome(weights: &[f32; Biome::COUNT]) -> Biome {
    let mut best = 0usize;
    for i in 1..Biome::COUNT {
        if weights[i] > weights[best] {
            best = i;
        }
    }
    Biome::ALL[best]
}

/// Soft biome pick: walk the cumulative `biome_weights` partition at the position's
/// hash threshold, so ecotone borders interleave biomes organically instead of snapping
/// to the argmax on a single contour.
#[inline]
fn pick_biome(weights: &[f32; Biome::COUNT], u: f32) -> Biome {
    let mut acc = 0.0f32;
    for i in 0..Biome::COUNT {
        acc += weights[i];
        if u < acc {
            return Biome::ALL[i];
        }
    }
    Biome::ALL[Biome::COUNT - 1]
}

/// Blended climate preference for lush emergent growth (0.35..1.25) from the soft
/// weights, so reed/lily density fades across marsh ↔ meadow ↔ forest borders instead
/// of flipping at one contour.
#[inline]
fn lushness(weights: &[f32; Biome::COUNT]) -> f32 {
    let factor = |b: Biome| match b {
        Biome::GloamfenMarsh => 1.25,
        Biome::Rainforest => 1.15,
        Biome::EmeraldMeadow => 1.0,
        Biome::AutumnWoodland => 0.9,
        Biome::BorealTaiga => 0.8,
        Biome::SunlitSavanna => 0.75,
        Biome::SnowyAlpine => 0.5,
        Biome::SunbakedDesert => 0.35,
        Biome::HighlandRock => 0.45,
    };
    let mut v = 0.0f32;
    for i in 0..Biome::COUNT {
        v += weights[i] * factor(Biome::ALL[i]);
    }
    v
}

#[inline]
fn roll(h: u64, shift: u32) -> f32 {
    (((h >> shift) & 0xFFFF) as f32) * (1.0 / 65536.0)
}

/// Cheap field-only necessary condition for a candidate that can be on or beside water:
/// the coast/lake field and river field are the only sources of `classify_water` water
/// (wobble/cover reach is well inside these bounds), so candidates outside are skipped
/// without climate, biome weights or `classify_water` work.
#[inline]
fn near_water_field(s: &Sample) -> bool {
    s.coast > -0.10 || s.river < 1.30
}

/// Cheap field-only necessary condition for a dry-shore candidate: the near-water
/// corridor `is_near_water` uses (`coast > -0.045 || river < 1.38`), with margin.
#[inline]
fn near_shore_field(s: &Sample) -> bool {
    s.coast > -0.10 || s.river < 1.45
}

/// Evaluate a candidate that must be (or beside) water, prefiltered by the field.
#[inline]
fn water_point(t: &LifeTile, x: i32, y: i32, soft_u: f32) -> Option<LifePoint> {
    let s = t.nodes.sample_xy(x as f32, y as f32);
    if !near_water_field(&s) {
        return None;
    }
    let p = t.point_from(s, x as f32, y as f32, soft_u);
    p.water.map(|_| p)
}

/// Evaluate a dry-shore candidate, prefiltered by the near-water corridor field.
#[inline]
fn dry_point(t: &LifeTile, x: i32, y: i32, soft_u: f32) -> Option<LifePoint> {
    let s = t.nodes.sample_xy(x as f32, y as f32);
    if !near_shore_field(&s) {
        return None;
    }
    Some(t.point_from(s, x as f32, y as f32, soft_u))
}

/// Jittered integer world anchor inside cell `(cx, cy)`./// Jittered integer world anchor inside cell `(cx, cy)`.
#[inline]
fn anchor_x(cx: i32, cell: i32, h: u64) -> i32 {
    cx * cell + 4 + ((h >> 8) % (cell as u64 - 8)) as i32
}

#[inline]
fn anchor_y(cy: i32, cell: i32, h: u64) -> i32 {
    cy * cell + 4 + ((h >> 20) % (cell as u64 - 8)) as i32
}

/// Integer point on a ring around `(cx, cy)`.
#[inline]
fn ring_point(cx: i32, cy: i32, angle: f32, radius: f32) -> (i32, i32) {
    (
        cx + (angle.cos() * radius).round() as i32,
        cy + (angle.sin() * radius).round() as i32,
    )
}

/// Steep tier transition narrow enough to be a cliff (`tier_width <= 8` px).
#[inline]
fn cliff_transition(s: &Sample) -> bool {
    in_transition(s, 0.05, 0.95) && tier_width(s) <= CLIFF_FOOT_WIDTH
}

/// Rapids & waterfall cliffs: strong flow (raw speed > 0.45) or a steep cliff
/// transition. Lilies and emergent reeds are strictly suppressed here.
#[inline]
fn turbulent(s: &Sample, wi: &WaterInfo) -> bool {
    wi.speed > RAPID_SPEED || cliff_transition(s)
}

#[allow(clippy::too_many_arguments)]
fn build_sprite(
    kind: LifeKind,
    layer: LifeLayer,
    wx: i32,
    wy: i32,
    z: f32,
    w: u32,
    h: u32,
    base_offset_y: u32,
    pixels: Vec<u8>,
) -> LifeSprite {
    let sy = wy as f32 - z;
    LifeSprite {
        kind,
        x: wx,
        wy,
        sy: sy.round() as i32,
        sort_depth: wy as f32 + z,
        layer,
        width: w,
        height: h,
        base_offset_y,
        pixels,
    }
}

/// Render + emit one in-water rock with the waterline cut, foam collar and flow wake.
/// Water rocks are small stones and never collide; the explorer wades through them.
#[allow(clippy::too_many_arguments)]
fn emit_water_rock(
    t: &LifeTile,
    out: &mut Vec<LifeSprite>,
    wx: i32,
    wy: i32,
    z: f32,
    wi: &WaterInfo,
    s: &Sample,
    width_px: i32,
    seed: u64,
) {
    if !t.owns(wx, wy, z) {
        return;
    }
    let scene = scene_for_style(wi.style);
    let (w, hpx, off, px) = water_rock_source(scene, width_px, seed);
    // River rocks cut the flow; still water only gets the waterline cut + foam collar.
    let flow = (wi.style == STYLE_RIVER).then_some((s.flow_x, s.flow_y));
    let (off, px) = submerge_water_rock(scene, w, hpx, off, px, flow, seed);
    out.push(build_sprite(
        LifeKind::Rock,
        LifeLayer::Ground,
        wx,
        wy,
        z,
        w,
        hpx,
        off,
        px,
    ));
}

/// Water on one river flank (dry probes are strength 0).
#[derive(Clone, Copy)]
struct Flank {
    x: f32,
    y: f32,
    p: LifePoint,
}

#[derive(Clone, Copy)]
struct RiverFlanks {
    /// Slower / shallower (or dry) flank: the inner point bar.
    bar: Flank,
    /// Faster / deeper flank: the outer cut bank.
    cut: Flank,
}

#[inline]
fn flank_strength(f: &Flank) -> f32 {
    match f.p.water {
        Some(wi) => 2.0 * wi.speed + wi.depth,
        None => 0.0,
    }
}

/// Bend-side sampler for a river point (`STYLE_RIVER` only): compute the flow normal
/// `n = (fy, -fx)`, probe `classify_water` at `±n * 8` px, and sort the flanks into the
/// slower/shallower **point bar** and the faster/deeper **cut bank**. A dry probe counts
/// as strength 0 and naturally becomes the bar flank; callers fall back to their own
/// point when the flank they need is dry. Returns `None` without flow or off-river.
fn river_flanks(t: &LifeTile, wx: f32, wy: f32, wi: &WaterInfo) -> Option<RiverFlanks> {
    if wi.style != STYLE_RIVER {
        return None;
    }
    let len = (wi.fx * wi.fx + wi.fy * wi.fy).sqrt();
    if len < 1e-4 {
        return None;
    }
    let nx = wi.fy / len;
    let ny = -wi.fx / len;
    let (px, py) = (wx + nx * BEND_PROBE, wy + ny * BEND_PROBE);
    let (mx, my) = (wx - nx * BEND_PROBE, wy - ny * BEND_PROBE);
    let plus = Flank {
        x: px,
        y: py,
        p: t.point(px, py, 0.5),
    };
    let minus = Flank {
        x: mx,
        y: my,
        p: t.point(mx, my, 0.5),
    };
    if flank_strength(&plus) >= flank_strength(&minus) {
        Some(RiverFlanks {
            bar: minus,
            cut: plus,
        })
    } else {
        Some(RiverFlanks {
            bar: plus,
            cut: minus,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BankFlank {
    /// Adjacent water is shallow / calm (inner point-bar edge).
    Bar,
    /// Adjacent water is deep or fast (outer cut-bank toe).
    Cut,
    /// No water inside the bend probe.
    None,
}

/// Shoreline probe across the local flow normal (from `s.flow_x, s.flow_y`), ±8 px: a
/// probe in deep (> 0.32) or fast (> 0.45) water marks the cut-bank toe, shallow water
/// the point bar.
fn shoreline_flank(t: &LifeTile, wx: f32, wy: f32, s: &Sample) -> BankFlank {
    let len = (s.flow_x * s.flow_x + s.flow_y * s.flow_y).sqrt();
    if len < 1e-4 {
        return BankFlank::None;
    }
    let nx = s.flow_y / len;
    let ny = -s.flow_x / len;
    let mut found = BankFlank::None;
    for sign in [1.0f32, -1.0] {
        let p = t.point(
            wx + sign * nx * BEND_PROBE,
            wy + sign * ny * BEND_PROBE,
            0.5,
        );
        if let Some(wi) = p.water {
            if wi.depth > CUT_BANK_DEPTH || wi.speed > RAPID_SPEED {
                return BankFlank::Cut;
            }
            found = BankFlank::Bar;
        }
    }
    found
}

/// Emergent reeds gate: inland calm shallows (never ocean/beach/cenote), not a rapid,
/// not a waterfall cliff.
#[inline]
fn reed_water_ok(s: &Sample, wi: &WaterInfo) -> bool {
    matches!(wi.style, STYLE_RIVER | STYLE_POND | STYLE_SWAMP)
        && (REED_MIN_DEPTH..=REED_MAX_DEPTH).contains(&wi.depth)
        && wi.speed <= REED_MAX_SPEED
        && !turbulent(s, wi)
}

#[inline]
fn reed_point_ok(p: &LifePoint) -> bool {
    match p.water {
        Some(wi) => reed_water_ok(&p.s, &wi),
        None => false,
    }
}

/// Cattail / blue-flag iris / pickerelweed / arrowhead chosen from the soft biome with
/// a hash nudge, so species mix gradually across ecotones.
fn reed_species(soft: Biome, u: f32) -> u8 {
    let base = match soft {
        Biome::GloamfenMarsh | Biome::BorealTaiga => 0.0,
        Biome::EmeraldMeadow => 1.0,
        Biome::Rainforest => 2.0,
        Biome::SunlitSavanna | Biome::AutumnWoodland => 3.0,
        _ => 0.0,
    };
    ((base + u * 1.1) as u8) & 3
}

/// Lily gate: still inland water only (river speed floor 0.30 > STILL_SPEED, so rivers
/// never pass), never ocean/beach surf, never rapids or waterfall cliffs.
#[inline]
fn lily_water_ok(s: &Sample, wi: &WaterInfo) -> bool {
    matches!(
        wi.style,
        STYLE_RIVER | STYLE_POND | STYLE_CENOTE | STYLE_SWAMP
    ) && (LILY_MIN_DEPTH..=LILY_MAX_DEPTH).contains(&wi.depth)
        && wi.speed <= STILL_SPEED
        && !turbulent(s, wi)
}

/// One colony pad before rendering.
#[derive(Clone, Copy)]
struct LilyPad {
    x: i32,
    y: i32,
    rx: i32,
    depth: f32,
    z: f32,
    seed: u64,
}

/// Water gate for the lily anchor search.
#[inline]
fn lily_point_ok(p: &LifePoint) -> bool {
    match p.water {
        Some(wi) => lily_water_ok(&p.s, &wi),
        None => false,
    }
}

/// Try up to `tries` deterministic sub-cell anchor candidates and return the first that
/// passes `gate`. The shallow depth band a bed/colony needs is only a small fraction of
/// a cell, so several candidates per cell keep clusters present instead of relying on one
/// lucky jittered point.
fn find_anchor(
    t: &LifeTile,
    salt: u64,
    cx: i32,
    cy: i32,
    cell: i32,
    tries: i32,
    cheap: impl Fn(&Sample) -> bool,
    gate: impl Fn(&LifePoint) -> bool,
) -> Option<(i32, i32, LifePoint)> {
    for k in 0..tries {
        let hk = hash2(t.base_seed ^ salt, cx * tries + k, cy * tries + k);
        let ax = anchor_x(cx, cell, hk);
        let ay = anchor_y(cy, cell, hk);
        let s = t.nodes.sample_xy(ax as f32, ay as f32);
        if !cheap(&s) {
            continue;
        }
        let p = t.point_from(s, ax as f32, ay as f32, roll(hk, 32));
        if gate(&p) {
            return Some((ax, ay, p));
        }
    }
    None
}

/// Emergent reeds / cattails — beds of 2–5 clumps in shallow, calm bank water. Clump 0
/// sits at the bed anchor; each further clump searches a deterministic spiral of ring
/// offsets (6..~24 px) until it lands in the same shallow band, so a bed hugs the bank
/// instead of scattering into deep water or dry land. Biased onto the river's inner
/// point-bar flank.
fn scatter_emergent_reeds(t: &LifeTile, out: &mut Vec<LifeSprite>) {
    let cell = REED_CELL;
    let (cx0, cx1, cy0, cy1) = t.cell_range(cell, REED_HALO);
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let h = hash2(t.base_seed ^ 0x5245_4D45, cx, cy);
            let Some((ax, ay, ap)) = find_anchor(
                t,
                0x5245_414E,
                cx,
                cy,
                cell,
                REED_ANCHOR_TRIES,
                near_water_field,
                reed_point_ok,
            ) else {
                continue;
            };
            // Low-frequency patch noise: reeds gather in natural beds, not uniform dots.
            let patch = fbm(
                t.seed ^ 0x5245_5041,
                ax as f32 * 0.0075,
                ay as f32 * 0.0075,
                3,
                0.55,
            );
            let bed_w = smoothstep((patch - 0.02) / 0.28);
            let chance = REED_BED_CHANCE * bed_w * lushness(&ap.weights).min(1.15);
            if roll(h, 48) >= chance {
                continue;
            }
            let wi = ap.water.expect("reed anchor gate checked water");
            // Favor the inner / point-bar flank: shallow, slow water behind the bar.
            // If the bar side is already dry the anchor sits at the channel edge; when
            // the channel side is deep/fast water right beside it, that edge is a steep
            // cut bank — suppress emergent reeds there.
            let (mut bx, mut by) = (ax, ay);
            if wi.style == STYLE_RIVER
                && let Some(fl) = river_flanks(t, ax as f32, ay as f32, &wi)
            {
                if reed_point_ok(&fl.bar.p) {
                    bx = fl.bar.x.round() as i32;
                    by = fl.bar.y.round() as i32;
                } else if fl
                    .cut
                    .p
                    .water
                    .is_some_and(|cw| cw.depth > CUT_BANK_DEPTH || cw.speed > RAPID_SPEED)
                {
                    continue;
                }
            }
            let n = REED_BED_MIN + ((h >> 16) % (REED_BED_MAX - REED_BED_MIN + 1) as u64) as i32;
            let a0 = roll(h, 20) * std::f32::consts::TAU;
            let mut bed: Vec<LifeSprite> = Vec::new();
            let mut valid = 0;
            for i in 0..n {
                let ch = hash2(t.base_seed ^ 0x5244_4348, cx * cell + i, cy * cell + i);
                let tries = if i == 0 { 1 } else { REED_BED_TRIES };
                for attempt in 0..tries {
                    let (px, py) = if i == 0 {
                        (bx, by)
                    } else {
                        let ang = a0
                            + i as f32 * 2.399_963
                            + attempt as f32 * 1.7
                            + (roll(ch, 0) - 0.5) * 0.6;
                        let rad =
                            6.0 + 2.2 * attempt as f32 + 1.0 * i.min(3) as f32 + roll(ch, 16) * 2.0;
                        ring_point(bx, by, ang, rad)
                    };
                    let Some(cp) = water_point(t, px, py, roll(ch, 32)) else {
                        continue;
                    };
                    if !reed_point_ok(&cp) {
                        continue;
                    }
                    valid += 1;
                    let z = height_of(&cp.s);
                    if t.owns(px, py, z) {
                        let (w, hpx, off, pixels) =
                            render_reed_clump(reed_species(cp.soft, roll(ch, 48)), ch);
                        bed.push(build_sprite(
                            LifeKind::Reed,
                            LifeLayer::Ground,
                            px,
                            py,
                            z,
                            w,
                            hpx,
                            off,
                            pixels,
                        ));
                    }
                    break;
                }
            }
            // A bed needs at least two clumps — never isolated singletons.
            if valid >= 2 {
                out.extend(bed);
            }
        }
    }
}

/// Lily pads / lotus blooms — non-overlapping colonies of 2–7 pads in still water. Pad 0
/// sits at the colony anchor; each further pad tries a deterministic spiral of ring
/// offsets until it lands in calm water and clears every already-placed pad by
/// `d >= 1.05 * (rx_i + rx_j)`.
fn scatter_lilies(t: &LifeTile, out: &mut Vec<LifeSprite>) {
    let cell = LILY_CELL;
    let (cx0, cx1, cy0, cy1) = t.cell_range(cell, LILY_HALO);
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let h = hash2(t.base_seed ^ 0x4C49_4D45, cx, cy);
            let Some((ax, ay, ap)) = find_anchor(
                t,
                0x4C49_414E,
                cx,
                cy,
                cell,
                LILY_ANCHOR_TRIES,
                near_water_field,
                lily_point_ok,
            ) else {
                continue;
            };
            let chance = LILY_COLONY_CHANCE * lushness(&ap.weights).min(1.1);
            if roll(h, 48) >= chance {
                continue;
            }
            let n = LILY_COLONY_MIN
                + ((h >> 16) % (LILY_COLONY_MAX - LILY_COLONY_MIN + 1) as u64) as i32;
            let a0 = roll(h, 20) * std::f32::consts::TAU;
            let mut pads: Vec<LilyPad> = Vec::new();
            for i in 0..n {
                let ch = hash2(t.base_seed ^ 0x4C49_5258, cx * cell + i, cy * cell + i);
                let rx = 4 + ((ch >> 24) % 3) as i32;
                let tries = if i == 0 { 1 } else { LILY_PAD_TRIES };
                for attempt in 0..tries {
                    let (px, py) = if i == 0 {
                        (ax, ay)
                    } else {
                        let ang = a0
                            + i as f32 * 2.399_963
                            + attempt as f32 * 1.31
                            + (roll(ch, 0) - 0.5) * 0.5;
                        let rad = 6.0 + 2.2 * attempt as f32 + 1.8 * i as f32 + roll(ch, 16) * 2.0;
                        ring_point(ax, ay, ang, rad)
                    };
                    let Some(cp) = water_point(t, px, py, roll(ch, 32)) else {
                        continue;
                    };
                    let Some(cwi) = cp.water else { continue };
                    if !lily_water_ok(&cp.s, &cwi) {
                        continue;
                    }
                    // Non-overlapping spacing: d >= 1.05 * (rx_i + rx_j).
                    let clear = pads.iter().all(|o| {
                        let need = LILY_SPACING * (rx + o.rx) as f32;
                        let (dx, dy) = (px - o.x, py - o.y);
                        (dx * dx + dy * dy) as f32 >= need * need
                    });
                    if !clear {
                        continue;
                    }
                    pads.push(LilyPad {
                        x: px,
                        y: py,
                        rx,
                        depth: cwi.depth,
                        z: height_of(&cp.s),
                        seed: ch,
                    });
                    break;
                }
            }
            if pads.len() < LILY_COLONY_MIN as usize {
                continue;
            }
            for pad in pads {
                if !t.owns(pad.x, pad.y, pad.z) {
                    continue;
                }
                let ry = (pad.rx * 2 / 3).max(3);
                let has_flower =
                    pad.depth <= LILY_BLOOM_MAX_DEPTH && roll(pad.seed, 40) < LILY_BLOOM_CHANCE;
                let variant = ((pad.seed >> 18) & 0xFF) as u8;
                let (w, hpx, pixels) = render_lotus_lily(variant, pad.rx, ry, has_flower, pad.seed);
                out.push(build_sprite(
                    LifeKind::Lily,
                    LifeLayer::Floating,
                    pad.x,
                    pad.y,
                    pad.z,
                    w,
                    hpx,
                    hpx / 2,
                    pixels,
                ));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RockClass {
    /// Shallow brisk river: small rocks, moderate density.
    Riffle,
    /// Deeper river channel: coarse boulders, sparse, at the cut-bank toe.
    Pool,
    /// Ponds / cenotes / swamps: medium stones.
    Still,
    /// Ocean & painted-beach shallows: sparse smooth rocks.
    Coast,
    /// Waterfall cliff foot: only small plunge-pool stones.
    Plunge,
}

/// Flow-sorted in-water rock rule: `(class, chance, min_width, max_width)`.
fn rock_rule(s: &Sample, wi: &WaterInfo) -> Option<(RockClass, f32, i32, i32)> {
    if cliff_transition(s) {
        return Some((RockClass::Plunge, PLUNGE_CHANCE, PLUNGE_MIN_W, PLUNGE_MAX_W));
    }
    match wi.style {
        STYLE_RIVER => {
            if wi.speed > RIFFLE_MIN_SPEED && wi.depth < RIFFLE_MAX_DEPTH {
                Some((RockClass::Riffle, RIFFLE_CHANCE, RIFFLE_MIN_W, RIFFLE_MAX_W))
            } else if (POOL_MIN_DEPTH..=POOL_MAX_DEPTH).contains(&wi.depth) {
                Some((RockClass::Pool, POOL_CHANCE, POOL_MIN_W, POOL_MAX_W))
            } else {
                None
            }
        }
        STYLE_POND | STYLE_CENOTE | STYLE_SWAMP => (wi.depth < POND_ROCK_MAX_DEPTH).then_some((
            RockClass::Still,
            POND_ROCK_CHANCE,
            POND_ROCK_MIN_W,
            POND_ROCK_MAX_W,
        )),
        STYLE_OCEAN => (wi.depth < OCEAN_ROCK_MAX_DEPTH).then_some((
            RockClass::Coast,
            OCEAN_ROCK_CHANCE,
            OCEAN_ROCK_MIN_W,
            OCEAN_ROCK_MAX_W,
        )),
        STYLE_BEACH => (wi.depth < BEACH_ROCK_MAX_DEPTH).then_some((
            RockClass::Coast,
            BEACH_ROCK_CHANCE,
            BEACH_ROCK_MIN_W,
            BEACH_ROCK_MAX_W,
        )),
        _ => None,
    }
}

/// In-water rocks, sorted by flow regime.
fn scatter_water_rocks(t: &LifeTile, out: &mut Vec<LifeSprite>) {
    let cell = ROCK_CELL;
    let (cx0, cx1, cy0, cy1) = t.cell_range(cell, ROCK_HALO);
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let h = hash2(t.base_seed ^ 0x524F_434B, cx, cy);
            let ax = anchor_x(cx, cell, h);
            let ay = anchor_y(cy, cell, h);
            let Some(ap) = water_point(t, ax, ay, roll(h, 32)) else {
                continue;
            };
            let Some(wi) = ap.water else { continue };
            let Some((class, chance, min_w, max_w)) = rock_rule(&ap.s, &wi) else {
                continue;
            };
            if roll(h, 48) >= chance {
                continue;
            }
            let rw = min_w + ((h >> 4) % (max_w - min_w + 1) as u64) as i32;
            // Pool-river boulders sit on the cut-bank toe (the deeper flank), falling
            // back to the anchor when that flank is dry or leaves the pool.
            if class == RockClass::Pool
                && let Some(fl) = river_flanks(t, ax as f32, ay as f32, &wi)
            {
                let (px, py) = (fl.cut.x.round() as i32, fl.cut.y.round() as i32);
                let Some(cp) = water_point(t, px, py, 0.5) else {
                    emit_water_rock(t, out, ax, ay, height_of(&ap.s), &wi, &ap.s, rw, h);
                    continue;
                };
                if let Some(cwi) = cp.water
                    && matches!(rock_rule(&cp.s, &cwi), Some((RockClass::Pool, ..)))
                {
                    emit_water_rock(t, out, px, py, height_of(&cp.s), &cwi, &cp.s, rw, h);
                    continue;
                }
            }
            emit_water_rock(t, out, ax, ay, height_of(&ap.s), &wi, &ap.s, rw, h);
        }
    }
}

/// Dry shoreline eligibility: dry land near water, gentle bank, clear of trails.
#[inline]
fn shore_dry_ok(p: &LifePoint) -> bool {
    p.water.is_none()
        && is_near_water(p.soft, &p.s)
        && slope_mag_of(&p.s) < SHORE_MAX_SLOPE
        && p.s.trail > SHORE_TRAIL_CLEARANCE
}

/// Rock palette for a dry shore stone: beach/swamp palette on the coast, the soft
/// biome's scene palette inland (blends across biome ecotones).
#[inline]
fn shore_scene(soft: Biome, s: &Sample) -> WaterSceneKind {
    water_scene_for(soft, on_painted_beach(s) || s.coast > -0.045)
}

/// Dry-bank shoreline stones — clusters biased toward outer/cut banks (coarser, larger
/// stones) and cliff-foot toes. Children search a ring spiral like the reed beds so the
/// cluster stays on the narrow walkable shore strip.
fn scatter_shore_stones(t: &LifeTile, out: &mut Vec<LifeSprite>) {
    let cell = SHORE_STONE_CELL;
    let (cx0, cx1, cy0, cy1) = t.cell_range(cell, SHORE_STONE_HALO);
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let h = hash2(t.base_seed ^ 0x5354_4D45, cx, cy);
            let Some((ax, ay, ap)) = find_anchor(
                t,
                0x5354_414E,
                cx,
                cy,
                cell,
                SHORE_STONE_ANCHOR_TRIES,
                near_shore_field,
                shore_dry_ok,
            ) else {
                continue;
            };
            let flank = shoreline_flank(t, ax as f32, ay as f32, &ap.s);
            let cliff_foot = tier_width(&ap.s) <= CLIFF_FOOT_WIDTH;
            let mut chance = SHORE_STONE_CHANCE;
            if flank == BankFlank::Cut {
                chance += SHORE_STONE_CUT_BONUS;
            }
            if cliff_foot {
                chance += SHORE_STONE_CLIFF_BONUS;
            }
            if roll(h, 48) >= chance.min(0.9) {
                continue;
            }
            let (min_w, max_w) = if flank == BankFlank::Cut || cliff_foot {
                SHORE_STONE_COARSE_W
            } else {
                SHORE_STONE_SMALL_W
            };
            let n = SHORE_STONE_MIN
                + ((h >> 16) % (SHORE_STONE_MAX - SHORE_STONE_MIN + 1) as u64) as i32;
            let a0 = roll(h, 20) * std::f32::consts::TAU;
            let mut cluster: Vec<LifeSprite> = Vec::new();
            let mut valid = 0;
            for i in 0..n {
                let ch = hash2(t.base_seed ^ 0x5354_4E31, cx * cell + i, cy * cell + i);
                let tries = if i == 0 { 1 } else { SHORE_STONE_TRIES };
                for attempt in 0..tries {
                    let (px, py) = if i == 0 {
                        (ax, ay)
                    } else {
                        let ang = a0
                            + i as f32 * 2.399_963
                            + attempt as f32 * 1.7
                            + (roll(ch, 0) - 0.5) * 0.6;
                        let rad =
                            5.0 + 2.0 * attempt as f32 + 1.0 * i.min(2) as f32 + roll(ch, 16) * 2.0;
                        ring_point(ax, ay, ang, rad)
                    };
                    let Some(cp) = dry_point(t, px, py, roll(ch, 32)) else {
                        continue;
                    };
                    if !shore_dry_ok(&cp) {
                        continue;
                    }
                    valid += 1;
                    let z = height_of(&cp.s);
                    if t.owns(px, py, z) {
                        let sw = min_w + ((ch >> 4) % (max_w - min_w + 1) as u64) as i32;
                        let scene = shore_scene(cp.soft, &cp.s);
                        let (w, hpx, off, pixels) =
                            render_shore_stone_sprite(scene, sw, (ch as i32) & 0xFFFF);
                        cluster.push(build_sprite(
                            LifeKind::Rock,
                            LifeLayer::Ground,
                            px,
                            py,
                            z,
                            w,
                            hpx,
                            off,
                            pixels,
                        ));
                    }
                    break;
                }
            }
            if valid >= 2 {
                out.extend(cluster);
            }
        }
    }
}

/// Dry-bank reed eligibility: off-beach dry ground near water, gentle, off trails.
#[inline]
fn dry_reed_ok(p: &LifePoint) -> bool {
    p.water.is_none()
        && is_near_water(p.soft, &p.s)
        && !on_painted_beach(&p.s)
        && slope_mag_of(&p.s) < SHORE_MAX_SLOPE
        && p.s.trail > SHORE_TRAIL_CLEARANCE
}

/// Dry-bank reed clumps — cohesive patches (patch noise), never uniform singletons, with
/// each clump searching a ring spiral to stay on the bank.
fn scatter_dry_reeds(t: &LifeTile, out: &mut Vec<LifeSprite>) {
    let cell = DRY_REED_CELL;
    let (cx0, cx1, cy0, cy1) = t.cell_range(cell, DRY_REED_HALO);
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let h = hash2(t.base_seed ^ 0x4452_4D45, cx, cy);
            let Some((ax, ay, ap)) = find_anchor(
                t,
                0x4452_414E,
                cx,
                cy,
                cell,
                DRY_REED_ANCHOR_TRIES,
                near_shore_field,
                dry_reed_ok,
            ) else {
                continue;
            };
            let patch = fbm(
                t.seed ^ 0x4452_5041,
                ax as f32 * 0.0085,
                ay as f32 * 0.0085,
                3,
                0.55,
            );
            let patch_w = smoothstep((patch - 0.02) / 0.28);
            let chance = DRY_REED_CHANCE * patch_w * lushness(&ap.weights).min(1.15);
            if roll(h, 48) >= chance {
                continue;
            }
            let n = DRY_REED_MIN + ((h >> 16) % (DRY_REED_MAX - DRY_REED_MIN + 1) as u64) as i32;
            let a0 = roll(h, 20) * std::f32::consts::TAU;
            let mut cluster: Vec<LifeSprite> = Vec::new();
            let mut valid = 0;
            for i in 0..n {
                let ch = hash2(t.base_seed ^ 0x4452_4331, cx * cell + i, cy * cell + i);
                let tries = if i == 0 { 1 } else { DRY_REED_TRIES };
                for attempt in 0..tries {
                    let (px, py) = if i == 0 {
                        (ax, ay)
                    } else {
                        let ang = a0
                            + i as f32 * 2.399_963
                            + attempt as f32 * 1.7
                            + (roll(ch, 0) - 0.5) * 0.6;
                        let rad =
                            6.0 + 2.2 * attempt as f32 + 1.0 * i.min(3) as f32 + roll(ch, 16) * 2.0;
                        ring_point(ax, ay, ang, rad)
                    };
                    let Some(cp) = dry_point(t, px, py, roll(ch, 32)) else {
                        continue;
                    };
                    if !dry_reed_ok(&cp) {
                        continue;
                    }
                    valid += 1;
                    let z = height_of(&cp.s);
                    if t.owns(px, py, z) {
                        let (w, hpx, off, pixels) =
                            render_reed_clump(reed_species(cp.soft, roll(ch, 48)), ch);
                        cluster.push(build_sprite(
                            LifeKind::Reed,
                            LifeLayer::Ground,
                            px,
                            py,
                            z,
                            w,
                            hpx,
                            off,
                            pixels,
                        ));
                    }
                    break;
                }
            }
            if valid >= 2 {
                out.extend(cluster);
            }
        }
    }
}

/// Beach finds — shells, conchs, starfish, driftwood, sea pebbles and seaweed wrack,
/// gathered along the wrack tide line (painted-beach band + coast ribbon × low-frequency
/// along-shore fBm) instead of uniform confetti.
fn scatter_beach_finds(t: &LifeTile, out: &mut Vec<LifeSprite>) {
    let cell = BEACH_CELL;
    let (cx0, cx1, cy0, cy1) = t.cell_range(cell, 0);
    for cy in cy0..=cy1 {
        for cx in cx0..=cx1 {
            let h = hash2(t.base_seed ^ 0x4245_4143, cx, cy);
            let ax = anchor_x(cx, cell, h);
            let ay = anchor_y(cy, cell, h);
            let s0 = t.nodes.sample_xy(ax as f32, ay as f32);
            // Painted-beach band is dry coast in (-0.078, 0]; skip everything else before
            // paying for climate / water classification.
            if s0.coast <= -0.10 || s0.coast > 0.0 || s0.river < 1.30 {
                continue;
            }
            let ap = t.point_from(s0, ax as f32, ay as f32, roll(h, 32));
            if ap.water.is_some() || !on_painted_beach(&ap.s) || ap.s.coast <= -0.055 {
                continue;
            }
            // Tide-line ribbon just above the waterline, broken into organic wrack
            // piles by low-frequency along-shore noise.
            let ribbon = (1.0 - ((ap.s.coast - WRACK_CENTER_COAST) / WRACK_HALF_COAST).abs())
                .clamp(0.0, 1.0);
            let along = fbm(
                t.seed ^ 0x5752_4143,
                ax as f32 * 0.0042,
                ay as f32 * 0.0042,
                3,
                0.55,
            );
            let pile = smoothstep((along + 0.05) / 0.30);
            let wrack = ribbon * (0.30 + 0.70 * pile);
            let chance =
                BEACH_FIND_MIN_CHANCE + (BEACH_FIND_MAX_CHANCE - BEACH_FIND_MIN_CHANCE) * wrack;
            if roll(h, 48) >= chance {
                continue;
            }
            let z = height_of(&ap.s);
            if !t.owns(ax, ay, z) {
                continue;
            }
            let style = ((h >> 16) % 6) as u8;
            let (w, hpx, off, pixels) = render_beach_decor(style, h);
            out.push(build_sprite(
                LifeKind::Rock,
                LifeLayer::Ground,
                ax,
                ay,
                z,
                w,
                hpx,
                off,
                pixels,
            ));
        }
    }
}

/// Collect all deterministic world-life sprites whose rounded screen position
/// `(x, sy)` falls inside screen-space tile `(tx, ty)`.
pub fn collect_tile_life(terrain: &SmoothTerrain, tx: i32, ty: i32) -> Vec<LifeSprite> {
    let x0 = tx * TILE_PX;
    let x1 = x0 + TILE_PX;
    let y0 = ty * TILE_PX;
    let y1 = y0 + TILE_PX + MAX_Z as i32;

    // Halo grids: world-aligned lattices, so a halo point evaluates the same field as it
    // would in its own tile (children whose anchors sit across the seam agree).
    let gx0 = (x0 - LIFE_HALO) as f32;
    let gy0 = (y0 - LIFE_HALO) as f32;
    let gx1 = (x1 + LIFE_HALO) as f32;
    let gy1 = (y1 + LIFE_HALO) as f32;
    let trails = TrailIndex::build(terrain, gx0, gy0, gx1, gy1);
    let nodes = NodeGrid::new_with_trails(terrain, gx0, gy0, gx1, gy1, &trails);
    let climate = ClimateGrid::new(terrain, gx0, gy0, gx1, gy1);

    let seed = terrain.height_at(0.5, 0.5).to_bits() as u64 ^ 0x5EED_11FE;
    let base_seed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let tile = LifeTile {
        terrain,
        nodes,
        climate,
        seed,
        base_seed,
        tx,
        ty,
        x0,
        x1,
    };

    let mut out = Vec::new();
    scatter_emergent_reeds(&tile, &mut out);
    scatter_lilies(&tile, &mut out);
    scatter_water_rocks(&tile, &mut out);
    scatter_shore_stones(&tile, &mut out);
    scatter_dry_reeds(&tile, &mut out);
    scatter_beach_finds(&tile, &mut out);

    out.sort_by_key(|l| (l.layer, l.sy, l.x));
    out
}

/// Re-derives the y-sort z of every ground-anchored sprite (props, ground world-life and
/// ground fauna) from its **implied view depth** `world_y + ground_z`, relative to the
/// explorer's own depth.
///
/// The 3/4 projection `screen_y = world_y − z` is an orthographic view looking north and
/// down, so its depth axis is `world_y + z` (larger = nearer the camera). Sorting by the
/// projected screen row instead put anything on higher ground in front of everything
/// below it, which made the explorer pass under trees, bushes, reeds and critters that
/// actually stand farther from the camera (and over things in front on descents).
///
/// Runs in the same frame *after* the runtime's `sync_visuals` and overwrites only the z
/// of y-sorted sprites. The explorer keeps the runtime's screen-row band z, so the
/// tie-break is preserved: at equal depth the prop sits `PLAYER_Z_BIAS` behind the player.
pub(super) fn sort_y_band(
    explorer: Res<Explorer>,
    world: Res<SmoothWorld>,
    rig: Res<CameraRig>,
    mut prop_q: Query<(&PropSortY, &mut Transform), With<PropSprite>>,
) {
    let cam_y = rig.snapped.1;
    let (gx, gy, lift) = explorer.ground_pose();
    let gz = world.terrain.height_at(gx, gy);
    let player_depth = gy + gz;
    // Exactly the z `sync_visuals` gives the explorer sprite this frame.
    let sprite_screen_y = gy - gz - lift;
    let sprite_y = cam_y + (sprite_screen_y - cam_y).round();
    let player_z = SPRITE_Z_BASE + PLAYER_Z_BIAS + (sprite_y - cam_y) * SORT_Z_PER_PX;
    for (sort, mut transform) in &mut prop_q {
        transform.translation.z =
            player_z + (sort.0 - player_depth) * SORT_Z_PER_PX - PLAYER_Z_BIAS;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Props that are nearer the camera in implied view depth (`world_y + z`) must sort
    /// in front of farther ones, regardless of their projected screen row.
    #[test]
    fn y_band_sorts_by_view_depth() {
        let terrain = SmoothTerrain::new(7);
        let spawn = terrain.find_spawn();
        let gz = terrain.height_at(spawn.x, spawn.y);
        let player_depth = spawn.y + gz;
        let world = SmoothWorld {
            terrain,
            seed: 7,
            seed_index: 0,
            next_biome: 0,
        };
        let explorer = Explorer::new(spawn);
        let rig = CameraRig::new(Vec2::new(spawn.x, spawn.y - gz));

        let mut app = App::new();
        app.insert_resource(world)
            .insert_resource(explorer)
            .insert_resource(rig);
        let near = app
            .world_mut()
            .spawn((
                PropSprite,
                PropSortY(player_depth + 3.0),
                Transform::default(),
            ))
            .id();
        let tie = app
            .world_mut()
            .spawn((PropSprite, PropSortY(player_depth), Transform::default()))
            .id();
        let far = app
            .world_mut()
            .spawn((
                PropSprite,
                PropSortY(player_depth - 3.0),
                Transform::default(),
            ))
            .id();
        app.world_mut().run_system_once(sort_y_band).unwrap();

        let z_near = app.world().get::<Transform>(near).unwrap().translation.z;
        let z_tie = app.world().get::<Transform>(tie).unwrap().translation.z;
        let z_far = app.world().get::<Transform>(far).unwrap().translation.z;
        assert!(z_near > z_tie, "nearer prop must draw over the tied prop");
        assert!(z_tie > z_far, "tied prop must draw over the farther prop");
        assert!(
            (z_near - z_far - 6.0 * SORT_Z_PER_PX).abs() < 1e-6,
            "z must scale by view-depth difference"
        );
    }

    /// World-water landmarks from the terrain's own hydrology — an inland lake, a river
    /// reach and the open sea — each as the screen tile containing it. Tests scan tiles
    /// around these landmarks so they follow the generated world when it is retuned.
    fn water_landmarks(terrain: &SmoothTerrain) -> [(i32, i32); 3] {
        use terrain_smooth::{MACRO_CELL, MACRO_N, REGION_SPAN, WORLD_HALF};
        let (mut lake, mut river, mut sea) = (None, None, None);
        'regions: for &(rx, ry) in &[(0i32, 0i32), (1, 0), (0, 1), (1, 1)] {
            let ox = rx as f32 * REGION_SPAN - WORLD_HALF;
            let oy = ry as f32 * REGION_SPAN - WORLD_HALF;
            for gy in (0..MACRO_N).step_by(2) {
                for gx in (0..MACRO_N).step_by(2) {
                    let wx = ox + (gx as f32 + 0.5) * MACRO_CELL;
                    let wy = oy + (gy as f32 + 0.5) * MACRO_CELL;
                    let z = terrain.height_at(wx, wy);
                    let tile = (
                        (wx / TILE_PX as f32).floor() as i32,
                        ((wy - z) / TILE_PX as f32).floor() as i32,
                    );
                    let coast = terrain.coast_signed_at(wx, wy);
                    if coast > 0.02 && coast < 0.12 && terrain.is_lake_at(wx, wy) {
                        lake.get_or_insert(tile);
                    } else if coast > 0.10 && !terrain.is_lake_at(wx, wy) {
                        sea.get_or_insert(tile);
                    } else if coast < -0.10 {
                        let r = terrain.river_at(wx, wy);
                        if r.norm < 0.8 && r.half_w > 6.0 {
                            river.get_or_insert(tile);
                        }
                    }
                    if lake.is_some() && river.is_some() && sea.is_some() {
                        break 'regions;
                    }
                }
            }
        }
        [
            lake.unwrap_or((0, 0)),
            river.unwrap_or((0, 0)),
            sea.unwrap_or((0, 0)),
        ]
    }

    /// Collect `(tile, sprites)` around `center` in expanding Chebyshev rings, stopping
    /// once `enough` sprites of `kind` were seen (`usize::MAX` = full square).
    fn collect_around(
        terrain: &SmoothTerrain,
        center: (i32, i32),
        kind: LifeKind,
        enough: usize,
        max_ring: i32,
    ) -> Vec<((i32, i32), Vec<LifeSprite>)> {
        let mut out = Vec::new();
        let mut found = 0usize;
        for ring in 0..=max_ring {
            for ty in (center.1 - ring)..=(center.1 + ring) {
                for tx in (center.0 - ring)..=(center.0 + ring) {
                    if ring > 0 && tx.abs_diff(center.0).max(ty.abs_diff(center.1)) != ring as u32 {
                        continue;
                    }
                    let life = collect_tile_life(terrain, tx, ty);
                    found += life.iter().filter(|l| l.kind == kind).count();
                    out.push(((tx, ty), life));
                    if found >= enough {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// Classify water under a sprite base exactly as the life layer does: soft biome
    /// weights → dominant biome → `classify_water`.
    fn water_under(terrain: &SmoothTerrain, x: i32, wy: i32) -> (Sample, Option<WaterInfo>) {
        let s = terrain.sample_at(x as f32, wy as f32);
        let (t, m) = terrain.climate_point(x as f32, wy as f32);
        let dominant = dominant_biome(&biome_weights_coupled(t, m, s.elev, 0.35, s.water_table));
        let wi = classify_water(terrain, &s, x as f32, wy as f32, dominant);
        (s, wi)
    }

    /// Soft biome selection is a weighted pick over `biome_weights`, not a hard argmax.
    #[test]
    fn soft_biome_pick_walks_the_weight_partition() {
        let mut w = [0.0f32; Biome::COUNT];
        w[Biome::GloamfenMarsh.index()] = 0.5;
        w[Biome::SunbakedDesert.index()] = 0.5;
        assert_eq!(pick_biome(&w, 0.0), Biome::GloamfenMarsh);
        assert_eq!(pick_biome(&w, 0.49), Biome::GloamfenMarsh);
        assert_eq!(pick_biome(&w, 0.50), Biome::SunbakedDesert);
        assert_eq!(pick_biome(&w, 0.999), Biome::SunbakedDesert);
        let l = lushness(&w);
        assert!(
            (l - 0.8).abs() < 1e-6,
            "lushness must blend weights, got {l}"
        );
    }

    /// Two calls to `collect_tile_life` produce identical counts, positions, layers and
    /// pixels — every choice is a positional hash, never a sequential PRNG.
    #[test]
    fn collect_is_deterministic() {
        let terrain = SmoothTerrain::new(7);
        let [lake, river, _] = water_landmarks(&terrain);
        let mut tiles = collect_around(&terrain, lake, LifeKind::Lily, 4, 2);
        tiles.extend(collect_around(&terrain, river, LifeKind::Reed, 3, 2));
        let mut checked = 0usize;
        for ((tx, ty), a) in tiles {
            let b = collect_tile_life(&terrain, tx, ty);
            assert_eq!(a.len(), b.len(), "sprite count differs in tile ({tx},{ty})");
            for (la, lb) in a.iter().zip(b.iter()) {
                assert_eq!(
                    (la.kind, la.x, la.wy, la.sy, la.layer),
                    (lb.kind, lb.x, lb.wy, lb.sy, lb.layer),
                    "sprite identity differs in tile ({tx},{ty})"
                );
                assert_eq!(la.sort_depth.to_bits(), lb.sort_depth.to_bits());
                assert_eq!(
                    (la.width, la.height, la.base_offset_y),
                    (lb.width, lb.height, lb.base_offset_y)
                );
                assert_eq!(la.pixels, lb.pixels, "pixels differ in tile ({tx},{ty})");
            }
            checked += a.len();
        }
        assert!(checked > 0, "sampled tiles should contain world life");
    }

    /// Lilies / lotus pads never spawn in ocean or beach surf, in rapids (speed > 0.45),
    /// on waterfall cliffs, or outside the calm shallow depth band.
    #[test]
    fn lilies_never_spawn_in_ocean_rapids_or_waterfalls() {
        let terrain = SmoothTerrain::new(7);
        let [lake, _, sea] = water_landmarks(&terrain);
        let lakeside = collect_around(&terrain, lake, LifeKind::Lily, 4, 3);
        let seaside = collect_around(&terrain, sea, LifeKind::Lily, usize::MAX, 1);
        let mut lilies = 0usize;
        for (_, life) in lakeside.into_iter().chain(seaside) {
            for l in life.iter().filter(|l| l.kind == LifeKind::Lily) {
                lilies += 1;
                assert_eq!(l.layer, LifeLayer::Floating);
                assert_eq!(l.base_offset_y, l.height / 2);
                let (s, wi) = water_under(&terrain, l.x, l.wy);
                let wi =
                    wi.unwrap_or_else(|| panic!("lily at ({}, {}) is not on water", l.x, l.wy));
                assert!(
                    !matches!(wi.style, STYLE_OCEAN | STYLE_BEACH),
                    "lily in ocean/beach surf at ({}, {}) style {}",
                    l.x,
                    l.wy,
                    wi.style
                );
                assert!(
                    matches!(
                        wi.style,
                        STYLE_RIVER | STYLE_POND | STYLE_CENOTE | STYLE_SWAMP
                    ),
                    "lily in unexpected style {} at ({}, {})",
                    wi.style,
                    l.x,
                    l.wy
                );
                assert!(
                    wi.speed <= STILL_SPEED + 1e-4 && wi.speed <= RAPID_SPEED,
                    "lily in moving/rapid water speed {} at ({}, {})",
                    wi.speed,
                    l.x,
                    l.wy
                );
                assert!(
                    !turbulent(&s, &wi),
                    "lily in a rapid or waterfall cliff at ({}, {})",
                    l.x,
                    l.wy
                );
                assert!(
                    wi.depth >= LILY_MIN_DEPTH - 1e-4 && wi.depth <= LILY_MAX_DEPTH + 1e-4,
                    "lily depth {} outside band at ({}, {})",
                    wi.depth,
                    l.x,
                    l.wy
                );
            }
        }
        assert!(
            lilies >= 4,
            "expected lily colonies in the sampled lakes, found {lilies}"
        );
    }

    /// Emergent reeds stay out of rapids (speed > 0.45), waterfall cliffs, ocean/beach
    /// water, and deep water; dry-bank reeds sit on dry land.
    #[test]
    fn emergent_reeds_stay_out_of_rapids_and_waterfalls() {
        let terrain = SmoothTerrain::new(7);
        let [lake, river, _] = water_landmarks(&terrain);
        let mut tiles = collect_around(&terrain, river, LifeKind::Reed, 12, 3);
        let emergent_seen: usize = tiles
            .iter()
            .flat_map(|(_, l)| l.iter().filter(|s| s.kind == LifeKind::Reed))
            .filter(|l| water_under(&terrain, l.x, l.wy).1.is_some())
            .count();
        if emergent_seen < 2 {
            tiles.extend(collect_around(&terrain, lake, LifeKind::Reed, 12, 3));
        }
        let mut emergent = 0usize;
        let mut bank = 0usize;
        for (_, life) in tiles {
            for l in life.into_iter().filter(|l| l.kind == LifeKind::Reed) {
                assert_eq!(l.layer, LifeLayer::Ground);
                let (s, wi) = water_under(&terrain, l.x, l.wy);
                match wi {
                    Some(wi) => {
                        emergent += 1;
                        assert!(
                            !matches!(wi.style, STYLE_OCEAN | STYLE_BEACH | STYLE_CENOTE),
                            "emergent reed in ocean/beach/cenote at ({}, {}) style {}",
                            l.x,
                            l.wy,
                            wi.style
                        );
                        assert!(
                            wi.speed <= REED_MAX_SPEED + 1e-4,
                            "emergent reed in flowing/rapid water speed {} at ({}, {})",
                            wi.speed,
                            l.x,
                            l.wy
                        );
                        assert!(
                            wi.speed <= RAPID_SPEED,
                            "emergent reed in a rapid at ({}, {})",
                            l.x,
                            l.wy
                        );
                        assert!(
                            !turbulent(&s, &wi),
                            "emergent reed on a rapid / waterfall cliff at ({}, {})",
                            l.x,
                            l.wy
                        );
                        assert!(
                            wi.depth >= REED_MIN_DEPTH - 1e-4 && wi.depth <= REED_MAX_DEPTH + 1e-4,
                            "emergent reed depth {} outside band at ({}, {})",
                            wi.depth,
                            l.x,
                            l.wy
                        );
                    }
                    None => bank += 1,
                }
            }
        }
        assert!(
            emergent >= 2,
            "expected emergent reeds in the sampled shallows, found {emergent}"
        );
        assert!(bank >= 1, "expected dry-bank reed clumps too, found {bank}");
    }

    /// Output is sorted by `(layer, sy, x)` and every sprite is owned by exactly the
    /// tile containing its rounded screen position (sy in ty, x in tx); `sort_depth`
    /// stays `world_y + z`, not the screen row.
    #[test]
    fn sprites_are_sorted_and_owned_by_tile() {
        let terrain = SmoothTerrain::new(7);
        let [lake, river, sea] = water_landmarks(&terrain);
        let mut total = 0usize;
        for center in [lake, river, sea] {
            for ((tx, ty), life) in collect_around(&terrain, center, LifeKind::Rock, usize::MAX, 1)
            {
                total += life.len();
                let mut resorted = life.clone();
                resorted.sort_by_key(|l| (l.layer, l.sy, l.x));
                for (a, b) in life.iter().zip(resorted.iter()) {
                    assert_eq!(
                        (a.kind, a.layer, a.x, a.wy, a.sy),
                        (b.kind, b.layer, b.x, b.wy, b.sy),
                        "tile ({tx},{ty}) is not sorted by (layer, sy, x)"
                    );
                }
                for l in &life {
                    assert_eq!(
                        l.sy.div_euclid(TILE_PX),
                        ty,
                        "sprite sy {} does not belong to tile ty {ty} (tx {tx})",
                        l.sy
                    );
                    assert_eq!(
                        l.x.div_euclid(TILE_PX),
                        tx,
                        "sprite x {} does not belong to tile tx {tx} (ty {ty})",
                        l.x
                    );
                    assert_eq!(
                        l.pixels.len(),
                        (l.width * l.height * 4) as usize,
                        "sprite pixel buffer length mismatch"
                    );
                    let z = terrain.height_at(l.x as f32, l.wy as f32);
                    assert!(
                        (l.sort_depth - (l.wy as f32 + z)).abs() < 2e-3,
                        "sort_depth {} must be world_y + z ({})",
                        l.sort_depth,
                        l.wy as f32 + z
                    );
                    assert!(
                        ((l.wy as f32 - z).round() as i32 - l.sy).abs() <= 1,
                        "sy {} must be the height-projected base row",
                        l.sy
                    );
                }
            }
        }
        assert!(
            total > 20,
            "expected plenty of world life in the sampled tiles, got {total}"
        );
    }
}
