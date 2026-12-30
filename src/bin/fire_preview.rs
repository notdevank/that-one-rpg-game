//! Static (no-window) preview renderer for the open-world fire / flame layer.
//!
//! Pure `image` crate: composes the real campfire sprite stacks with
//! `smooth_terrain::fire_art::composite_frame`, drives the real deterministic ember and
//! placement functions (`ember_pose`, `FireSiteCache`), and builds a 480×270 in-world
//! diorama from real baked terrain tiles, props, world life, the explorer and campfires.
//!
//! ```text
//! cargo run --release --bin fire_preview
//! cargo run --release --bin fire_preview -- --seed 7 --out-dir target/fire_previews
//! ```
//!
//! Writes into `--out-dir` (default `target/fire_previews`):
//! - `fire_sheet_day_3x.png` / `fire_sheet_night_3x.png` — all five campfire styles × 8 frames
//!   at 3×, on a calm grass tone (and a night-tinted version with the additive warm pool).
//! - `fire_diorama_day_1x.png` / `_3x.png` and `fire_diorama_night_1x.png` / `_3x.png` —
//!   a real seed-spawn window centred on the nearest campfire, y-sorted with real props,
//!   world life and the explorer, y-sorted against the fire stacks.
//! - `fire_closeup_day_6x.png` / `fire_closeup_night_6x.png` — 100×80 logical crop around
//!   the hero campfire at 6×.
//!
//! This is the project's visual review channel (no GUI playtests — the user gives feedback
//! after playing).

use std::path::{Path, PathBuf};

use bevy::math::Vec2;
use pixel_water_sim::smooth_terrain::art::{Facing, SpriteImage, player_frame, prop_sprite};
use pixel_water_sim::smooth_terrain::fire::{
    FIRE_EMBERS_PER_FIRE, FIRE_MARGIN_PX, FireSite, FireSiteCache, ember_pose, fire_flicker,
    prop_cleared_by_fire,
};
use pixel_water_sim::smooth_terrain::fire_art::{
    FIRE_FPS, FireBaseKind, composite_frame,
};
use pixel_water_sim::smooth_terrain::world_life::{LifeLayer, LifeSprite, collect_tile_life};
use terrain_smooth::{
    Biome, BakedTile, PropKind, PropSpawn, SmoothTerrain, TILE_PX, biome_def, is_water,
};

const VIEW_W: i32 = 480;
const VIEW_H: i32 = 270;
const COMPOSITE_W: i32 = 56;
const COMPOSITE_H: i32 = 52;
const COMPOSITE_GROUND_ROW: i32 = 47;
const TIME: f32 = 0.62;
const WIND: Vec2 = Vec2::new(6.5, 0.0);

// ============================================================================
// CANVAS
// ============================================================================

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: i32, h: i32, bg: [u8; 3]) -> Self {
        let mut c = Self {
            w,
            h,
            px: vec![0; (w * h * 3) as usize],
        };
        c.fill_rect(0, 0, w, h, bg);
        c
    }

    #[inline]
    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        for yy in y0..y1 {
            for xx in x0..x1 {
                let i = ((yy * self.w + xx) * 3) as usize;
                self.px[i..i + 3].copy_from_slice(&c);
            }
        }
    }

    #[inline]
    fn blend(&mut self, x: i32, y: i32, src: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || src[3] == 0 {
            return;
        }
        let i = ((y * self.w + x) * 3) as usize;
        let a = src[3] as u32;
        if a == 255 {
            self.px[i..i + 3].copy_from_slice(&src[..3]);
        } else {
            for ch in 0..3 {
                let dst = self.px[i + ch] as u32;
                self.px[i + ch] = ((src[ch] as u32 * a + dst * (255 - a) + 127) / 255) as u8;
            }
        }
    }

    fn get(&self, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * self.w + x) * 3) as usize;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }

    fn blit_opaque(&mut self, src: &[u8], sw: usize, sh: usize, dx: i32, dy: i32) {
        for y in 0..sh {
            let ty = dy + y as i32;
            if ty < 0 || ty >= self.h {
                continue;
            }
            let x0 = dx.max(0) as usize;
            let x1 = (dx + sw as i32).min(self.w).max(0) as usize;
            if x1 <= x0 {
                continue;
            }
            let src_off = (y * sw + x0 - dx as usize) * 4;
            let dst_off = ((ty as usize * self.w as usize) + x0) * 3;
            let n = x1 - x0;
            for i in 0..n {
                let s = src_off + i * 4;
                let d = dst_off + i * 3;
                self.px[d] = src[s];
                self.px[d + 1] = src[s + 1];
                self.px[d + 2] = src[s + 2];
            }
        }
    }

    /// Alpha-overs a 56×52 `composite_frame` result so the ground contact row sits on
    /// `(base_x, base_y)` (the composite's ground row is 47).
    fn draw_fire_composite(&mut self, comp: &[u8], base_x: i32, base_y: i32) {
        let x0 = base_x - COMPOSITE_W / 2;
        let y0 = base_y - COMPOSITE_GROUND_ROW;
        for y in 0..COMPOSITE_H {
            for x in 0..COMPOSITE_W {
                let o = ((y * COMPOSITE_W + x) * 4) as usize;
                let c = [comp[o], comp[o + 1], comp[o + 2], comp[o + 3]];
                if c[3] != 0 {
                    self.blend(x0 + x, y0 + y, c);
                }
            }
        }
    }

    /// Draw an `RGBA` sprite whose bottom row is a baked contact-shadow band (base line
    /// sits `base_offset_y` rows up from the image bottom).
    fn draw_sprite_base(&mut self, art: &SpriteImage, base_x: i32, base_y: i32) {
        let top_x = base_x - art.width as i32 / 2;
        let top_y = base_y - (art.height as i32 - art.base_offset_y as i32);
        for y in 0..art.height as i32 {
            for x in 0..art.width as i32 {
                let o = ((y as u32 * art.width + x as u32) * 4) as usize;
                let c = [art.pixels[o], art.pixels[o + 1], art.pixels[o + 2], art.pixels[o + 3]];
                if c[3] != 0 {
                    self.blend(top_x + x, top_y + y, c);
                }
            }
        }
    }

    fn draw_life(&mut self, l: &LifeSprite, base_x: i32, base_y: i32) {
        let top_x = base_x - l.width as i32 / 2;
        let top_y = base_y - (l.height as i32 - l.base_offset_y as i32);
        for y in 0..l.height as i32 {
            for x in 0..l.width as i32 {
                let o = ((y as u32 * l.width + x as u32) * 4) as usize;
                let c = [l.pixels[o], l.pixels[o + 1], l.pixels[o + 2], l.pixels[o + 3]];
                if c[3] != 0 {
                    self.blend(top_x + x, top_y + y, c);
                }
            }
        }
    }

    fn crop(&self, x0: i32, y0: i32, w: i32, h: i32) -> Canvas {
        let mut out = Canvas::new(w, h, [0, 0, 0]);
        for y in 0..h {
            for x in 0..w {
                let sx = x0 + x;
                let sy = y0 + y;
                if sx >= 0 && sy >= 0 && sx < self.w && sy < self.h {
                    out.fill_rect(x, y, 1, 1, self.get(sx, sy));
                }
            }
        }
        out
    }

    /// Integer nearest-neighbour upscale; RGB output (previews are opaque).
    fn upscaled_rgb(&self, scale: i32) -> image::RgbImage {
        let s = scale.max(1);
        let mut img = image::RgbImage::new((self.w * s) as u32, (self.h * s) as u32);
        for y in 0..self.h * s {
            for x in 0..self.w * s {
                let c = self.get(x / s, y / s);
                img.put_pixel(x as u32, y as u32, image::Rgb(c));
            }
        }
        img
    }

    fn save_scaled(&self, path: &Path, scale: i32) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
        self.upscaled_rgb(scale)
            .save(path)
            .map_err(|e| format!("saving {}: {e}", path.display()))
    }
}

// ============================================================================
// TINY 3×5 LABEL FONT
// ============================================================================

const FONT: &[(char, [&str; 5])] = &[
    (' ', ["...", "...", "...", "...", "..."]),
    ('-', ["...", "...", "###", "...", "..."]),
    ('/', ["..#", "..#", ".#.", "#..", "#.."]),
    ('+', ["...", ".#.", "###", ".#.", "..."]),
    ('.', ["...", "...", "...", "...", ".#."]),
    ('0', ["###", "#.#", "#.#", "#.#", "###"]),
    ('1', [".#.", "##.", ".#.", ".#.", "###"]),
    ('2', ["##.", "..#", ".#.", "#..", "###"]),
    ('3', ["##.", "..#", ".#.", "..#", "##."]),
    ('4', ["#.#", "#.#", "###", "..#", "..#"]),
    ('5', ["###", "#..", "##.", "..#", "##."]),
    ('6', [".##", "#..", "###", "#.#", "###"]),
    ('7', ["###", "..#", ".#.", ".#.", ".#."]),
    ('8', ["###", "#.#", "###", "#.#", "###"]),
    ('9', ["###", "#.#", "###", "..#", "##."]),
    ('A', [".#.", "#.#", "###", "#.#", "#.#"]),
    ('B', ["##.", "#.#", "##.", "#.#", "##."]),
    ('C', [".##", "#..", "#..", "#..", ".##"]),
    ('D', ["##.", "#.#", "#.#", "#.#", "##."]),
    ('E', ["###", "#..", "##.", "#..", "###"]),
    ('F', ["###", "#..", "##.", "#..", "#.."]),
    ('G', [".##", "#..", "#.#", "#.#", ".##"]),
    ('H', ["#.#", "#.#", "###", "#.#", "#.#"]),
    ('I', ["###", ".#.", ".#.", ".#.", "###"]),
    ('J', ["..#", "..#", "..#", "#.#", ".#."]),
    ('K', ["#.#", "#.#", "##.", "#.#", "#.#"]),
    ('L', ["#..", "#..", "#..", "#..", "###"]),
    ('M', ["#.#", "###", "###", "#.#", "#.#"]),
    ('N', ["#.#", "##.", "###", ".##", "#.#"]),
    ('O', [".#.", "#.#", "#.#", "#.#", ".#."]),
    ('P', ["##.", "#.#", "##.", "#..", "#.."]),
    ('Q', [".#.", "#.#", "#.#", "###", ".##"]),
    ('R', ["##.", "#.#", "##.", "#.#", "#.#"]),
    ('S', [".##", "#..", ".#.", "..#", "##."]),
    ('T', ["###", ".#.", ".#.", ".#.", ".#."]),
    ('U', ["#.#", "#.#", "#.#", "#.#", ".#."]),
    ('V', ["#.#", "#.#", "#.#", ".#.", ".#."]),
    ('W', ["#.#", "#.#", "###", "###", "#.#"]),
    ('X', ["#.#", "#.#", ".#.", "#.#", "#.#"]),
    ('Y', ["#.#", "#.#", ".#.", ".#.", ".#."]),
    ('Z', ["###", "..#", ".#.", "#..", "###"]),
];

fn draw_text(canvas: &mut Canvas, x: i32, y: i32, text: &str, color: [u8; 3], scale: i32) {
    let mut cx = x;
    for ch in text.to_uppercase().chars() {
        if let Some((_, rows)) = FONT.iter().find(|(c, _)| *c == ch) {
            for (ry, row) in rows.iter().enumerate() {
                for (rx, b) in row.bytes().enumerate() {
                    if b == b'#' {
                        canvas.fill_rect(cx + rx as i32 * scale, y + ry as i32 * scale, scale, scale, color);
                    }
                }
            }
        }
        cx += 4 * scale;
    }
}

// ============================================================================
// COLOR MATH FOR THE NIGHT / LIGHT PREVIEW
// ============================================================================

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn bayer4(x: i32, y: i32) -> f32 {
    const M: [f32; 16] = [
        0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
    ];
    (M[((y & 3) * 4 + (x & 3)) as usize] + 0.5) / 16.0
}

fn quantize_dither(v: f32, bands: f32, x: i32, y: i32) -> f32 {
    let s = v.clamp(0.0, 1.0) * bands;
    let lo = s.floor();
    let f = s - lo;
    ((lo + if bayer4(x, y) < f { 1.0 } else { 0.0 }) / bands).clamp(0.0, 1.0)
}

/// Simulate the game's night-tint overlay (`night_tint.wesl`: alpha 0.72 with deep indigo).
fn apply_night_tint(canvas: &mut Canvas, alpha: f32) {
    let nc = [10.0f32 / 255.0, 16.0 / 255.0, 56.0 / 255.0].map(srgb_to_linear);
    for y in 0..canvas.h {
        for x in 0..canvas.w {
            let c = canvas.get(x, y);
            let lin = c.map(|v| srgb_to_linear(v as f32 / 255.0));
            let out = [
                (lin[0] * (1.0 - alpha) + nc[0] * alpha).clamp(0.0, 4.0),
                (lin[1] * (1.0 - alpha) + nc[1] * alpha).clamp(0.0, 4.0),
                (lin[2] * (1.0 - alpha) + nc[2] * alpha).clamp(0.0, 4.0),
            ];
            canvas.fill_rect(
                x,
                y,
                1,
                1,
                [
                    (linear_to_srgb(out[0]) * 255.0).round() as u8,
                    (linear_to_srgb(out[1]) * 255.0).round() as u8,
                    (linear_to_srgb(out[2]) * 255.0).round() as u8,
                ],
            );
        }
    }
}

/// Additive warm campfire pool + HDR core + soft bloom halo, mirroring the atmosphere
/// pass's quantized 6-band Bayer stipple. `strength` = flicker × weather × time-of-day gain.
fn apply_fire_glow(canvas: &mut Canvas, cx: i32, cy: i32, strength: f32, pool_gain: f32, halo: f32) {
    let warm = [1.00f32, 0.58, 0.22].map(srgb_to_linear);
    let hot = [2.10f32, 1.25, 0.45].map(|v| srgb_to_linear((v / 2.1).clamp(0.0, 1.0)));
    let radius = 44.0f32;
    let x0 = (cx as f32 - radius - 14.0).floor() as i32;
    let x1 = (cx as f32 + radius + 14.0).ceil() as i32;
    let y0 = (cy as f32 - radius - 14.0).floor() as i32;
    let y1 = (cy as f32 + radius + 14.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            if x < 0 || y < 0 || x >= canvas.w || y >= canvas.h {
                continue;
            }
            let dx = x as f32 - cx as f32;
            let dy = y as f32 - cy as f32;
            let d = (dx * dx + dy * dy).sqrt();
            let mut add = [0.0f32; 3];
            if d < radius {
                let fall = (1.0 - d / radius).powf(2.0);
                let q = quantize_dither(fall, 6.0, x, y);
                for ch in 0..3 {
                    add[ch] += warm[ch] * q * 0.14 * strength * pool_gain;
                }
            }
            let core = (1.0 - d / 3.2).clamp(0.0, 1.0);
            if core > 0.0 {
                for ch in 0..3 {
                    add[ch] += hot[ch] * core * core * 0.60 * strength * halo;
                }
            }
            // Soft HDR bloom skirt (the runtime camera's additive bloom).
            if halo > 0.0 {
                let bloom = (-(d / 11.0).powi(2)).exp();
                for ch in 0..3 {
                    add[ch] += warm[ch] * bloom * 0.16 * strength * halo;
                }
            }
            if add.iter().all(|v| *v <= 0.0001) {
                continue;
            }
            let c = canvas.get(x, y);
            let mut out = [0u8; 3];
            for ch in 0..3 {
                let lin = srgb_to_linear(c[ch] as f32 / 255.0) + add[ch];
                out[ch] = (linear_to_srgb(lin) * 255.0).round() as u8;
            }
            canvas.fill_rect(x, y, 1, 1, out);
        }
    }
}

fn draw_embers(canvas: &mut Canvas, site: &FireSite, w_off: i32, sy_off: i32, t: f32) {
    let base_x = site.x.round() as i32 - w_off;
    let base_y = site.screen_y.round() as i32 - sy_off;
    for lane in 0..FIRE_EMBERS_PER_FIRE {
        if let Some(p) = ember_pose(site, lane, t, WIND) {
            let s = p.size as i32;
            canvas.fill_rect(base_x + p.dx.round() as i32, base_y - p.dy.round() as i32, s, s, p.color);
        }
    }
}

// ============================================================================
// CONTACT SHEETS
// ============================================================================

fn grass_ground_color(biome: Biome, light: bool) -> [u8; 3] {
    let g = biome_def(biome).ground;
    let base = if light { g[2] } else { g[1] };
    [base[0], base[1], base[2]]
}

fn draw_ground_patch(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, biome: Biome, night: bool) {
    let a = grass_ground_color(biome, true);
    let b = grass_ground_color(biome, false);
    for yy in 0..h {
        for xx in 0..w {
            // World-anchored calm 8×8 tone patches, like the ground painter's calm tiles.
            let tile = ((xx + x) / 8 + (yy + y) / 8) & 1;
            let mut c = if tile == 0 { a } else { b };
            // Sparse 1 px grass ticks (never noise soup).
            let hsh = ((xx + x) as u32 * 73856093) ^ ((yy + y) as u32 * 19349663);
            if hsh % 97 == 0 {
                c = [a[0].saturating_add(14), a[1].saturating_add(10), a[2].saturating_add(4)];
            }
            if night {
                c = [c[0] / 4, c[1] / 5 + 2, c[2] / 4 + 8];
            }
            canvas.fill_rect(x + xx, y + yy, 1, 1, c);
        }
    }
}

fn render_sheet(path: &Path, night: bool) -> Result<(), String> {
    let rows: [(FireBaseKind, bool, &str, &str); 5] = [
        (FireBaseKind::StoneRing, true, "STONE RING", "LARGE"),
        (FireBaseKind::RockMound, true, "ROCK MOUND", "LARGE"),
        (FireBaseKind::StoneRing, false, "STONE RING", "SMALL"),
        (FireBaseKind::RockMound, false, "ROCK MOUND", "SMALL"),
        (FireBaseKind::EmberPile, false, "EMBER PILE", "BRUSH FIRE"),
    ];
    let cols = 8i32;
    let label_w = 90;
    let cell_w = COMPOSITE_W;
    let cell_h = COMPOSITE_H;
    let col_gap = 2;
    let row_gap = 6;
    let top = 24;
    let margin = 8;
    let w = margin * 2 + label_w + cols * cell_w + (cols - 1) * col_gap;
    let h = top + rows.len() as i32 * (cell_h + row_gap) + margin;
    let bg = if night { [16, 15, 30] } else { [28, 34, 30] };
    let mut canvas = Canvas::new(w, h, bg);
    let text_main = [238, 232, 214];
    let text_dim = [160, 156, 146];
    let text_hot = [255, 196, 100];
    let title = if night {
        "FIRE / FLAME - NIGHT - 8 FPS - BAYER-DITHERED POOL + BRIGHT OVERLAY"
    } else {
        "FIRE / FLAME - DAY - 8 FPS - 8 FRAME LOOP - 5 CAMPFIRE STYLES"
    };
    draw_text(&mut canvas, margin, 9, title, text_hot, 1);
    for (r, (base, large, l1, l2)) in rows.iter().enumerate() {
        let y = top + r as i32 * (cell_h + row_gap);
        draw_text(&mut canvas, margin, y + 10, l1, text_main, 1);
        draw_text(&mut canvas, margin, y + 18, l2, text_dim, 1);
        draw_text(&mut canvas, margin, y + 30, &format!("{} FRAMES", FIRE_FPS as i32), text_dim, 1);
        for c in 0..cols {
            let x = margin + label_w + c * (cell_w + col_gap);
            draw_ground_patch(&mut canvas, x, y, cell_w, cell_h, Biome::EmeraldMeadow, night);
            let t = (c as f32 + 0.5) * 0.137; // eight distinct frames across the loop
            let t = if c == 0 { 0.0 } else { t };
            let comp = composite_frame(*base, *large, t);
            if night {
                // Warm dither pool first, then the fire stack, then a small HDR core so the
                // sheet reads like the runtime's night overlay + additive light pass.
                let cx = x + cell_w / 2;
                let cy = y + 30;
                let flick = fire_flicker((r as f32 * 0.17 + c as f32 * 0.05) % 1.0, t);
                apply_fire_glow(&mut canvas, cx, cy, flick, 1.0, 0.0);
                canvas.draw_fire_composite(&comp.pixels, cx, y + COMPOSITE_GROUND_ROW);
                apply_fire_glow(&mut canvas, cx, cy, flick, 0.30, 0.55);
                let site_seed = (r as f32 * 0.21 + c as f32 * 0.037) % 1.0;
                let fake = FireSite {
                    cell: (0, 0),
                    x: 0.0,
                    wy: 0.0,
                    z: 0.0,
                    screen_y: 0.0,
                    sort_depth: 0.0,
                    base: *base,
                    large: *large,
                    seed: site_seed,
                    hash: (r as u64 + 1) * 0x9E37_79B9_7F4A_7C15 ^ (c as u64 + 1),
                };
                draw_embers(&mut canvas, &fake, -(x + cell_w / 2), -(y + COMPOSITE_GROUND_ROW), t);
            } else {
                canvas.draw_fire_composite(&comp.pixels, x + cell_w / 2, y + COMPOSITE_GROUND_ROW);
                // Subtle noon pool so the day sheet hints at the warm halo the runtime adds.
                apply_fire_glow(&mut canvas, x + cell_w / 2, y + 30, 3.3, 0.10, 0.0);
            }
            draw_text(&mut canvas, x + 3, y + cell_h - 8, &format!(".{}", c), [210, 204, 190], 1);
        }
    }
    canvas.save_scaled(path, 3)
}

// ============================================================================
// IN-WORLD DIORAMA
// ============================================================================

enum Drawable {
    Prop { x: i32, sy: i32, depth: f32, biome: Biome, kind: PropKind, variant: u8 },
    Life(LifeSprite),
    Player { x: i32, sy: i32, depth: f32 },
    Fire(FireSite),
}

struct Window {
    ox: i32,
    oy: i32,
    canvas: Canvas,
    drawables: Vec<Drawable>,
    fires: Vec<FireSite>,
}

fn build_window(terrain: &SmoothTerrain, focus: Vec2, t: f32) -> Window {
    let cx = focus.x.round() as i32;
    let cy = focus.y.round() as i32;
    let ox = cx - VIEW_W / 2;
    let oy = cy - VIEW_H / 2;
    let mut canvas = Canvas::new(VIEW_W, VIEW_H, [20, 24, 34]);
    let tx0 = ox.div_euclid(TILE_PX);
    let tx1 = (ox + VIEW_W - 1).div_euclid(TILE_PX);
    let ty0 = oy.div_euclid(TILE_PX);
    let ty1 = (oy + VIEW_H - 1).div_euclid(TILE_PX);
    let mut drawables: Vec<Drawable> = Vec::new();
    let mut tiles: Vec<BakedTile> = Vec::new();
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let tile: BakedTile = terrain.bake_tile(tx, ty);
            canvas.blit_opaque(&tile.pixels, TILE_PX as usize, TILE_PX as usize, tx * TILE_PX - ox, ty * TILE_PX - oy);
            tiles.push(tile);
        }
    }
    // Campfires visible in (and just around) this window.
    let mut cache = FireSiteCache::default();
    let mut near: Vec<FireSite> = Vec::new();
    cache.collect(
        terrain,
        focus,
        VIEW_W as f32 * 0.5,
        VIEW_H as f32 * 0.5,
        FIRE_MARGIN_PX,
        &mut near,
    );
    let mut fires: Vec<FireSite> = Vec::new();
    for s in &near {
        let sx = s.x - ox as f32;
        let sy = s.screen_y - oy as f32;
        if sx >= -24.0 && sx <= VIEW_W as f32 + 24.0 && sy >= -24.0 && sy <= VIEW_H as f32 + 24.0 {
            fires.push(*s);
            drawables.push(Drawable::Fire(*s));
        }
    }
    // Real props + world life, with the same campfire clearings the runtime applies when
    // loading a tile (props whose base sits in a fire's footprint are not spawned). Use
    // every collected fire (including the light pad outside the drawn window), matching the
    // runtime's per-tile clearing.
    for (i, tile) in tiles.iter().enumerate() {
        let tx = tx0 + (i as i32) % (tx1 - tx0 + 1);
        let ty = ty0 + (i as i32) / (tx1 - tx0 + 1);
        for p in &tile.props {
            let cleared = near
                .iter()
                .any(|f| prop_cleared_by_fire(p.kind, p.x.round(), p.screen_y.round(), f));
            if cleared {
                continue;
            }
            push_prop(&mut drawables, p, ox, oy);
        }
        for l in collect_tile_life(terrain, tx, ty) {
            if l.layer == LifeLayer::Ground
                && near.iter().any(|f| {
                    prop_cleared_by_fire(PropKind::Reeds, l.x as f32, l.sy as f32, f)
                })
            {
                continue;
            }
            drawables.push(Drawable::Life(l));
        }
    }
    // Explorer beside the fire nearest the camera focus (the hero fire of the diorama),
    // on dry gentle ground clear of the ring.
    let hero_fire = fires.iter().min_by(|a, b| {
        let da = (a.x - focus.x).powi(2) + (a.screen_y - focus.y).powi(2);
        let db = (b.x - focus.x).powi(2) + (b.screen_y - focus.y).powi(2);
        da.total_cmp(&db)
    });
    if let Some(f) = hero_fire {
        for (dx, dy) in [(36.0, 6.0), (-38.0, 7.0), (31.0, 18.0), (-34.0, -9.0), (44.0, -4.0)] {
            let px = (f.x + dx).round();
            let py = (f.wy + dy).round();
            let s = terrain.sample_at(px, py);
            if is_water(Biome::EmeraldMeadow, &s) {
                continue;
            }
            let z = terrain.height_at(px, py);
            let wx = px as i32 - ox;
            let wy = (py - z).round() as i32 - oy;
            if wx > 30 && wx < VIEW_W - 30 && wy > 40 && wy < VIEW_H - 20 {
                // Match the runtime: the explorer's y-sort key is its projected screen row
                // (`py − z`), while props / fires use implied depth (`world_y + ground_z`).
                drawables.push(Drawable::Player { x: wx, sy: wy, depth: py - z });
                break;
            }
        }
    }
    let _ = t;
    Window { ox, oy, canvas, drawables, fires }
}

fn push_prop(drawables: &mut Vec<Drawable>, p: &PropSpawn, ox: i32, oy: i32) {
    let x = p.x.round() as i32 - ox;
    let sy = p.screen_y.round() as i32 - oy;
    if x >= -120 && x <= VIEW_W + 120 && sy >= -120 && sy <= VIEW_H + 120 {
        drawables.push(Drawable::Prop {
            x,
            sy,
            depth: p.y + (p.y - p.screen_y),
            biome: p.biome,
            kind: p.kind,
            variant: p.variant,
        });
    }
}

fn draw_rank(d: &Drawable) -> (u8, f32, i32, u8) {
    match d {
        Drawable::Life(l) => match l.layer {
            LifeLayer::Underwater => (0, l.sy as f32, l.x, 0),
            LifeLayer::Floating => (1, l.sy as f32, l.x, 0),
            LifeLayer::Ground => (2, l.sort_depth, l.x, 1),
            LifeLayer::Air => (3, l.sy as f32, l.x, 0),
        },
        Drawable::Prop { x, depth, .. } => (2, *depth, *x, 2),
        Drawable::Player { x, depth, .. } => (2, *depth, *x, 0),
        Drawable::Fire(s) => (2, s.sort_depth, s.x.round() as i32, 3),
    }
}

fn render_window(window: &Window, night: bool, t: f32) -> Canvas {
    let mut canvas = window.canvas.clone_pixels();
    // Non-ground layers first (fish, lilies) sorted by their own rank.
    let mut items: Vec<&Drawable> = window.drawables.iter().collect();
    items.sort_by(|a, b| {
        let ra = draw_rank(a);
        let rb = draw_rank(b);
        ra.0.cmp(&rb.0)
            .then(ra.1.total_cmp(&rb.1))
            .then(ra.2.cmp(&rb.2))
            .then(ra.3.cmp(&rb.3))
    });
    for d in &items {
        if let Drawable::Life(l) = d {
            if matches!(l.layer, LifeLayer::Underwater | LifeLayer::Floating) {
                canvas.draw_life(l, l.x - window.ox, l.sy - window.oy);
            }
        }
    }
    for d in &items {
        match d {
            Drawable::Life(l) if l.layer == LifeLayer::Ground => {
                canvas.draw_life(l, l.x - window.ox, l.sy - window.oy);
            }
            Drawable::Prop { x, sy, biome, kind, variant, .. } => {
                let art = prop_sprite(*kind, *variant, *biome);
                canvas.draw_sprite_base(&art, *x, *sy);
            }
            Drawable::Player { x, sy, .. } => {
                let art = player_frame(Facing::Down, 0);
                canvas.draw_sprite_base(&art, *x, *sy);
            }
            Drawable::Fire(site) => {
                let comp = composite_frame(site.base, site.large, t + site.seed * 0.5);
                let bx = site.x.round() as i32 - window.ox;
                let by = site.screen_y.round() as i32 - window.oy;
                canvas.draw_fire_composite(&comp.pixels, bx, by);
            }
            _ => {}
        }
    }
    // Air life.
    for d in &items {
        if let Drawable::Life(l) = d {
            if l.layer == LifeLayer::Air {
                canvas.draw_life(l, l.x - window.ox, l.sy - window.oy);
            }
        }
    }

    // Nearest two fires (by screen centre) drive the additive pools, matching
    // `sync_atmosphere_fx`.
    let mut nearest = window.fires.clone();
    nearest.sort_by(|a, b| {
        let da = (a.x - (window.ox as f32 + VIEW_W as f32 * 0.5)).powi(2)
            + (a.screen_y - (window.oy as f32 + VIEW_H as f32 * 0.5)).powi(2);
        let db = (b.x - (window.ox as f32 + VIEW_W as f32 * 0.5)).powi(2)
            + (b.screen_y - (window.oy as f32 + VIEW_H as f32 * 0.5)).powi(2);
        da.total_cmp(&db)
    });
    nearest.truncate(2);

    if night {
        // 1. Night tint over the whole world (flames included), alpha 0.72.
        apply_night_tint(&mut canvas, 0.72);
        // 2. Embers (z 5.24, above tint + precipitation).
        for site in &window.fires {
            draw_embers(&mut canvas, site, window.ox, window.oy, t);
        }
        // 3. Flame layers again above the tint (runtime's FireNightOverlay at z 5.4),
        // alpha-matched to the tint's own 0.72 alpha.
        for site in &window.fires {
            let bx = site.x.round() as i32 - window.ox;
            let by = site.screen_y.round() as i32 - window.oy;
            draw_flame_overlay(&mut canvas, site, bx, by, t + site.seed * 0.5, 0.72);
        }
        // 4. Additive warm ground pools + HDR cores + bloom skirt (nearest two fires).
        for site in &nearest {
            let bx = site.x.round() as i32 - window.ox;
            let by = site.screen_y.round() as i32 - window.oy - site.flame_center_up().round() as i32;
            let flick = fire_flicker(site.seed, t);
            apply_fire_glow(&mut canvas, bx, by, flick * 1.10, 1.0, 1.0);
        }
    } else {
        // Day: embers sit below the additive atmosphere pass.
        for site in &window.fires {
            draw_embers(&mut canvas, site, window.ox, window.oy, t);
        }
        for site in &nearest {
            let bx = site.x.round() as i32 - window.ox;
            let by = site.screen_y.round() as i32 - window.oy - site.flame_center_up().round() as i32;
            let flick = fire_flicker(site.seed, t);
            // Noon: strength = flicker·(1.10 + 2.40·1) = 3.5, pool_gain = 0.08, no HDR core.
            apply_fire_glow(&mut canvas, bx, by, flick * 3.5, 0.08, 0.0);
        }
    }
    canvas
}

/// Re-draw only the flame layers of a campfire above the night tint. Uses the real plan
/// offsets/frames and the real sheet pixels (base + smoke stay under the tint).
fn draw_flame_overlay(canvas: &mut Canvas, site: &FireSite, bx: i32, by: i32, t: f32, alpha: f32) {
    use pixel_water_sim::smooth_terrain::fire_art::{
        CELL_W, SHEET_W, frame_index, layer_plan, sheet_pixels,
    };
    for layer in layer_plan(site.base, site.large) {
        if !layer.role.is_flame() {
            continue;
        }
        let cell_h = layer.sheet.cell_h();
        let frame = frame_index(layer.phase, t);
        let src = sheet_pixels(layer.sheet);
        let center_x = bx + layer.dx;
        let col0 = center_x - (CELL_W as i32) / 2;
        // Match `composite_frame` / the runtime anchor: the composite ground row is `by`,
        // and the layer's cell bottom sits `dy` px above it (screen y down, +1 edge fix).
        let row0 = by + 1 - layer.dy - cell_h as i32;
        for sy in 0..cell_h as i32 {
            for sx in 0..CELL_W as i32 {
                let sxf = if layer.flip_x { CELL_W as i32 - 1 - sx } else { sx } as usize;
                let so = ((sy as usize * SHEET_W as usize) + frame * CELL_W as usize + sxf) * 4;
                let a = src[so + 3];
                if a != 0 {
                    let a = ((a as f32 * alpha).round()) as u8;
                    canvas.blend(col0 + sx, row0 + sy, [src[so], src[so + 1], src[so + 2], a]);
                }
            }
        }
    }
}

impl Canvas {
    fn clone_pixels(&self) -> Canvas {
        Canvas {
            w: self.w,
            h: self.h,
            px: self.px.clone(),
        }
    }
}

fn choose_hero_fire(terrain: &SmoothTerrain) -> FireSite {
    let spawn = terrain.find_spawn();
    let spawn_screen = Vec2::new(spawn.x, terrain.ground_screen_y(spawn.x, spawn.y));
    let mut cache = FireSiteCache::default();
    let mut sites = Vec::new();
    cache.collect(terrain, spawn_screen, 1500.0, 1100.0, 64.0, &mut sites);
    // Pick a large fire in the most open clearing around spawn: count nearby tall props
    // (the runtime clears the footprint, but a fire tucked under three crowns still reads
    // poorly in a hero diorama).
    let mut best: Option<(i32, f32, FireSite)> = None;
    for site in &sites {
        if !site.large {
            continue;
        }
        let sx = site.x;
        let sy = site.screen_y;
        let tx0 = ((sx - 96.0) / TILE_PX as f32).floor() as i32;
        let tx1 = ((sx + 96.0) / TILE_PX as f32).floor() as i32;
        let ty0 = ((sy - 70.0) / TILE_PX as f32).floor() as i32;
        let ty1 = ((sy + 70.0) / TILE_PX as f32).floor() as i32;
        let mut crowd = 0i32;
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                for p in &terrain.bake_tile(tx, ty).props {
                    let dx = (p.x - sx).abs();
                    let dy = (p.screen_y - sy).abs();
                    if dx < 96.0 && dy < 70.0 {
                        crowd += match p.kind {
                            PropKind::Oak
                            | PropKind::AutumnOak
                            | PropKind::Pine
                            | PropKind::SnowPine
                            | PropKind::Acacia
                            | PropKind::JungleTree
                            | PropKind::DeadTree => 4,
                            PropKind::Rock | PropKind::Bush => 2,
                            _ => 0,
                        };
                    }
                }
            }
        }
        // Prefer lush ground over snow / desert for the hero diorama (fire reads warmer on
        // green or autumn ground), then open ground, then closeness to spawn.
        let lush = matches!(
            terrain.biome_at(site.x, site.wy),
            Biome::EmeraldMeadow
                | Biome::AutumnWoodland
                | Biome::SunlitSavanna
                | Biome::GloamfenMarsh
                | Biome::BorealTaiga
        );
        let d = ((site.x - spawn.x).powi(2) + (site.wy - spawn.y).powi(2)).sqrt();
        let key = (crowd + if lush { 0 } else { 30 }, d);
        if best.as_ref().is_none_or(|(c, dist, _)| (key.0, key.1) < (*c, *dist)) {
            best = Some((key.0, key.1, *site));
        }
    }
    best.map(|(_, _, s)| s)
        .or_else(|| sites.first().copied())
        .expect("every curated seed has a campfire near spawn")
}

fn run(seed: u64, out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    render_sheet(&out_dir.join("fire_sheet_day_3x.png"), false)?;
    render_sheet(&out_dir.join("fire_sheet_night_3x.png"), true)?;

    let terrain = SmoothTerrain::new(seed);
    let hero_fire = choose_hero_fire(&terrain);
    let focus = Vec2::new(hero_fire.x, hero_fire.screen_y - 16.0);
    let window = build_window(&terrain, focus, TIME);
    let day = render_window(&window, false, TIME);
    let night = render_window(&window, true, TIME);
    day.save_scaled(&out_dir.join("fire_diorama_day_1x.png"), 1)?;
    day.save_scaled(&out_dir.join("fire_diorama_day_3x.png"), 3)?;
    night.save_scaled(&out_dir.join("fire_diorama_night_1x.png"), 1)?;
    night.save_scaled(&out_dir.join("fire_diorama_night_3x.png"), 3)?;
    // Zoomed crop around the hero fire (100×80 logical → 600×480 at 6×).
    let bx = hero_fire.x.round() as i32 - window.ox;
    let by = hero_fire.screen_y.round() as i32 - window.oy;
    let crop = (bx - 50, by - 62, 100, 80);
    day.crop(crop.0, crop.1, crop.2, crop.3)
        .save_scaled(&out_dir.join("fire_closeup_day_6x.png"), 6)?;
    night
        .crop(crop.0, crop.1, crop.2, crop.3)
        .save_scaled(&out_dir.join("fire_closeup_night_6x.png"), 6)?;

    let fire_count = window.fires.len();
    println!(
        "fire_preview: seed {seed} · hero fire {:.0},{:.0} ({} {}) · {fire_count} visible fires",
        hero_fire.x,
        hero_fire.wy,
        hero_fire.base.label(),
        if hero_fire.large { "large" } else { "small" },
    );
    println!("  wrote {}", out_dir.display());
    Ok(())
}

fn parse_out_dir() -> Result<(u64, PathBuf), String> {
    let mut seed = 7u64;
    let mut out = PathBuf::from("target/fire_previews");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => {
                i += 1;
                seed = args
                    .get(i)
                    .ok_or("missing value for --seed")?
                    .parse()
                    .map_err(|_| "bad --seed".to_string())?;
            }
            "--out-dir" => {
                i += 1;
                out = PathBuf::from(args.get(i).ok_or("missing value for --out-dir")?);
            }
            "-h" | "--help" => {
                println!("usage: fire_preview [--seed <u64>] [--out-dir <dir>]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
        i += 1;
    }
    Ok((seed, out))
}

fn main() {
    let (seed, out_dir) = match parse_out_dir() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("fire_preview: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(seed, &out_dir) {
        eprintln!("fire_preview: {e}");
        std::process::exit(1);
    }
}
