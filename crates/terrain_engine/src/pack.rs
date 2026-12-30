//! Embedded ground textures from the **Pixel Crawler Free Pack** (by Anokolisa) plus the
//! per-biome grading that turns the pack's five floor materials into our nine biomes.
//!
//! Source: `assets/Pixel Crawler - Free Pack/Environment/Tilesets/Floors_Tiles.png`
//! (400×416 RGBA, 16 px tiles). The raw RGBA bytes are embedded as
//! `pack_floors.rgba` so the `terrain_engine` crate stays dependency-free and never
//! reads files at runtime; regenerate the file with any PNG→RGBA decoder (e.g.
//! `python3 -c "from PIL import Image; open('pack_floors.rgba','wb').write(Image.open('Floors_Tiles.png').convert('RGBA').tobytes())"`).
//! The pack's terms allow use and recolouring in projects (no standalone resale).
//!
//! What we take from the sheet:
//! * **Flat fill tiles** (16 px, tiled on the world 16 px cell grid): grass `(1..3,10)`,
//!   dirt `(6..8,10)`, clay `(11..13,10)`, snow `(0..4,22..23)`, sand `(5..9,22..23)`.
//!   Each material has one bright tone; the painter derives mid/deep tone patches with
//!   integer shade factors and keeps each biome's hue identity with an integer grade.
//! * **Blob transition templates** (5×5 tiles each, two variants per material): grass
//!   `(0,0)/(0,5)`, dirt `(5,0)/(5,5)`, clay `(10,0)/(10,5)`, snow `(0,12)/(0,17)`, sand
//!   `(5,12)/(5,17)`. Transparent pixels in a template tile are "where the other
//!   material shows"; the painter maps a 3-bit border mask (E / SE / S differs) to one
//!   of these tiles (see `RING_TILES` / `SOLID_TILES`) and fills transparent pixels
//!   with the neighbouring biome's graded fill.

use crate::hash::hash2;
use crate::noise::perlin2;

pub(crate) type Rgb3 = [u8; 3];

const SHEET_W: i32 = 400;
const SHEET_H: i32 = 416;

/// Floors_Tiles.png decoded to RGBA (400×416). Checked at compile time.
const FLOORS: &[u8; (SHEET_W as usize) * (SHEET_H as usize) * 4] = include_bytes!("pack_floors.rgba");

/// Pack floor materials, in the order of our lookup tables.
pub(crate) const MAT_GRASS: u8 = 0;
pub(crate) const MAT_CLAY: u8 = 2;
pub(crate) const MAT_SNOW: u8 = 3;
pub(crate) const MAT_SAND: u8 = 4;

/// Pixel offset of `(x, y)` inside the 16×16 tile at sheet tile `(col, row)`.
#[inline]
fn tile_off(col: i32, row: i32, x: i32, y: i32) -> usize {
    (((row * 16 + y) * SHEET_W + col * 16 + x) * 4) as usize
}

#[inline]
pub(crate) fn tile_alpha(col: i32, row: i32, x: i32, y: i32) -> u8 {
    FLOORS[tile_off(col, row, x, y) + 3]
}

#[inline]
pub(crate) fn tile_rgb(col: i32, row: i32, x: i32, y: i32) -> Rgb3 {
    let o = tile_off(col, row, x, y);
    [FLOORS[o], FLOORS[o + 1], FLOORS[o + 2]]
}

/// Pack floor material for a biome (biome index order: Meadow, Autumn, Taiga, Snowy,
/// Marsh, Savanna, Desert, Rainforest, Highland).
#[inline]
pub(crate) fn material(biome: u8) -> u8 {
    match biome {
        3 => MAT_SNOW,
        5 => MAT_CLAY,
        6 => MAT_SAND,
        _ => MAT_GRASS,
    }
}

// ----------------------------------------------------------------------------
// Per-biome grading (pack pixels → biome hue) and tone shading
// ----------------------------------------------------------------------------

/// Integer channel scale (×256) and offset applied to pack pixels per biome.
/// `out = clamp(((c * mul + 128) >> 8) + add)`.
/// Meadow and Desert are untinted (exact pack colours); the other biomes blend the
/// shared grass/clay/snow textures toward their own hue while keeping the pack's
/// saturated contrast and chunky texture pattern.
const GRADE_MUL: [[i32; 3]; 9] = [
    [256, 256, 256],  // 0 Emerald Meadow   — pack grass (exact)
    [760, 255, 1380], // 1 Autumn Woodland  — warm amber/orange
    [200, 250, 3072], // 2 Boreal Taiga     — cool blue-green
    [252, 253, 256],  // 3 Snowy Alpine     — pack snow, slightly cool
    [210, 184, 3584], // 4 Gloamfen Marsh   — dark olive/teal
    [300, 360, 256],  // 5 Sunlit Savanna   — pack clay graded golden ochre
    [256, 256, 256],  // 6 Sunbaked Desert  — pack sand (dune-shaded, see `sand_pixel`)
    [166, 289, 2048], // 7 Rainforest       — deep saturated green
    [500, 290, 2300], // 8 Highland Rock    — bright grey-olive
];
const GRADE_ADD: [[i32; 3]; 9] = [
    [0, 0, 0],
    [20, 0, 10],
    [0, 0, 34],
    [0, 0, 2],
    [0, 0, 18],
    [0, 0, 2],
    [0, 0, 0],
    [0, 0, 6],
    [6, 0, 38],
];

/// Tone-patch shade factors: bright (pack bright fills), mid, deep.
pub(crate) const SHADE_K8: [u32; 3] = [256, 234, 216];

/// Dune-tone shade factors for Sunbaked Desert ground (indexed by `dune_tone`).
pub(crate) const DUNE_K8: [u32; 4] = [176, 216, 256, 288];

/// `SunbakedDesert.ground` holds `shade([237, 183, 134], DUNE_K8[tone])` — the pack sand
/// base colour `#edb786` shaded by the four dune-tone factors. Keep `biome.rs` in sync
/// if these change.

#[inline]
pub(crate) fn grade(biome: u8, rgb: Rgb3) -> Rgb3 {
    let b = (biome as usize).min(8);
    let m = &GRADE_MUL[b];
    let a = &GRADE_ADD[b];
    let f = |i: usize| -> u8 {
        (((rgb[i] as i32 * m[i] + 128) >> 8) + a[i]).clamp(0, 255) as u8
    };
    [f(0), f(1), f(2)]
}

#[inline]
pub(crate) fn shade(rgb: Rgb3, k8: u32) -> Rgb3 {
    let f = |i: usize| -> u8 { (((rgb[i] as u32 * k8 + 128) >> 8).min(255)) as u8 };
    [f(0), f(1), f(2)]
}

// ----------------------------------------------------------------------------
// Flat fill tiles
// ----------------------------------------------------------------------------

/// Bright flat fill tiles per material (sheet `(col, row)`). Pack rows 10–11 are the
/// grass/dirt/clay fills, rows 22–23 the snow/sand fills.
const FILL_TILES: [&[(i32, i32)]; 5] = [
    &[(1, 10), (2, 10), (3, 10)],
    &[(6, 10), (7, 10), (8, 10)],
    &[(11, 10), (12, 10), (13, 10)],
    &[
        (0, 22), (1, 22), (2, 22), (3, 22), (4, 22),
        (0, 23), (1, 23), (2, 23), (3, 23), (4, 23),
    ],
    &[
        (5, 22), (6, 22), (7, 22), (8, 22), (9, 22),
        (5, 23), (6, 23), (7, 23), (8, 23), (9, 23),
    ],
];

const SEED_FILL_VARIANT: u64 = 0x4649_4C4C; // "FILL"
const SEED_TONE: u64 = 0x544F_4E45; // "TONE"

/// Deterministic fill-tile variant for the world cell `(cx, cy)` (per material).
#[inline]
pub(crate) fn fill_variant(mat: u8, cx: i32, cy: i32) -> u8 {
    let n = FILL_TILES[mat as usize].len() as u64;
    (hash2(SEED_FILL_VARIANT, cx, cy) % n) as u8
}

/// One ground pixel from a pack flat fill, graded for `biome` and shaded for tone
/// level `tone` (0 bright, 1 mid, 2 deep).
#[inline]
pub(crate) fn fill_pixel(biome: u8, wx: i32, wy: i32, tone: u8, variant: u8) -> Rgb3 {
    let mat = material(biome);
    let list = FILL_TILES[mat as usize];
    let (col, row) = list[(variant as usize) % list.len()];
    let raw = tile_rgb(col, row, wx & 15, wy & 15);
    shade(grade(biome, raw), SHADE_K8[(tone as usize).min(2)])
}

/// Leftover fill-variant index for a neighbour fill (needs only the material).
#[inline]
pub(crate) fn fill_variant_at(mat: u8, cx: i32, cy: i32) -> u8 {
    let n = FILL_TILES[mat as usize].len() as u64;
    (hash2(SEED_FILL_VARIANT, cx, cy) % n) as u8
}

// ----------------------------------------------------------------------------
// Tone patches (16 px cell-aligned, like the pack's own grass variation)
// ----------------------------------------------------------------------------

/// Tone-level cuts on `tone_field` (`t > BRIGHT` → bright; `t > MID` → mid; else deep).
/// Calibrated so a biome chunk is roughly 52 % bright / 32 % mid / 16 % deep.
const TONE_BRIGHT: f32 = -0.04;
const TONE_MID: f32 = -0.26;

/// Low-frequency tone blob field at world cell `(cx, cy)`: two perlin octaves plus a
/// per-cell hash jitter so patches are ragged 1–4-cell clusters (pack tile variation),
/// not smooth gradients.
#[inline]
pub(crate) fn tone_field(cx: i32, cy: i32) -> f32 {
    let x = cx as f32;
    let y = cy as f32;
    let p = 0.60 * perlin2(SEED_TONE ^ 0x7055, x / 3.4 + 3.1, y / 3.4 - 1.7)
        + 0.28 * perlin2(SEED_TONE ^ 0x2A9B, x / 1.6 - 2.3, y / 1.6 + 4.4);
    let h = hash2(SEED_TONE ^ 0x1F3D, cx, cy);
    let jit = ((h >> 11) & 0xFFFF) as f32 / 65535.0 - 0.5;
    p + 0.45 * jit
}

/// Tone level (`0` bright, `1` mid, `2` deep) for the world cell `(cx, cy)`.
#[inline]
pub(crate) fn tone_level(cx: i32, cy: i32) -> u8 {
    let t = tone_field(cx, cy);
    if t > TONE_BRIGHT {
        0
    } else if t > TONE_MID {
        1
    } else {
        2
    }
}

// ----------------------------------------------------------------------------
// Blob transition tiles (single-sided, drawn by the north/west cell)
// ----------------------------------------------------------------------------

/// 5×5 template block origins `(col0, row0)` for variants 0/1 of each material.
const TEMPLATE_BLOCKS: [[(i32, i32); 2]; 5] = [
    [(0, 0), (0, 5)],    // grass (ring: material around a hole of neighbour)
    [(5, 0), (5, 5)],    // dirt (ring)
    [(10, 0), (10, 5)],  // clay (ring)
    [(0, 12), (0, 17)],  // snow (solid blob)
    [(5, 12), (5, 17)],  // sand (solid blob)
];

/// Tile index (`row * 5 + col` inside the 5×5 block) per 3-bit border mask:
/// bit 0 = E differs, bit 1 = SE differs, bit 2 = S differs. Picked semantically from
/// the pack templates: E/S edge tiles for straight edges, the inner corner tile for
/// ring-material corners (open right + bottom-right) and the convex corner tile for
/// solid blobs, small SE notch for a diagonal-only neighbour.
const RING_TILES: [i8; 8] = [-1, 10, 1, 10, 2, 6, 2, 6];
const SOLID_TILES: [i8; 8] = [-1, 14, 18, 14, 22, 19, 22, 19];

/// Pack template tile `(col, row)` for `mat` / `variant` and 3-bit border mask, or
/// `None` when the cell should use a plain fill.
#[inline]
pub(crate) fn trans_tile(mat: u8, variant: u8, mask3: u8) -> Option<(i32, i32)> {
    let m = (mask3 & 7) as usize;
    if m == 0 {
        return None;
    }
    let idx = if mat == MAT_SNOW || mat == MAT_SAND {
        SOLID_TILES[m]
    } else {
        RING_TILES[m]
    };
    if idx < 0 {
        return None;
    }
    let idx = idx as i32;
    let (c0, r0) = TEMPLATE_BLOCKS[mat as usize][(variant & 1) as usize];
    Some((c0 + idx % 5, r0 + idx / 5))
}

// ----------------------------------------------------------------------------
// Desert sand (shared by the baked painter and the live sand overlay)
// ----------------------------------------------------------------------------

/// Pack sand pixel shaded by dune tone: the exact same function paints the baked
/// desert chunk and the live `sand::render_sand_overlay`, so they agree at rest.
#[inline]
pub(crate) fn sand_pixel(tone: u8, wx: i32, wy: i32) -> Rgb3 {
    let list = FILL_TILES[MAT_SAND as usize];
    let h = hash2(SEED_FILL_VARIANT ^ 0x5A4E44, wx.div_euclid(16), wy.div_euclid(16));
    let (col, row) = list[(h % list.len() as u64) as usize];
    let raw = tile_rgb(col, row, wx.rem_euclid(16), wy.rem_euclid(16));
    shade(grade(6, raw), DUNE_K8[(tone as usize) & 3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_patches_cover_all_three_levels() {
        let mut counts = [0u32; 3];
        for cy in -128..128 {
            for cx in -128..128 {
                counts[tone_level(cx, cy) as usize] += 1;
            }
        }
        let total = (256.0 * 256.0) as f32;
        println!("tone distribution (bright, mid, deep): {counts:?}");
        for (i, c) in counts.iter().enumerate() {
            let f = *c as f32 / total;
            assert!(f > 0.10 && f < 0.65, "tone {i} share {f:.3}");
        }
    }
}
