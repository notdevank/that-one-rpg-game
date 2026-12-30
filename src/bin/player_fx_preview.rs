//! Static preview renderer for the smooth-terrain player particle FX.
//!
//! Pure `image` crate (no window, no Bevy renderer): builds the real FX atlas and
//! drives the real renderer-independent `PlayerFxSim` at a fixed 1/60 s step, then
//! rasterises snapshots with the same frame/anchor/tint helpers the Bevy adapter
//! uses. The hero, shadow and biome ground tones are the real game art/palettes.
//!
//! ```text
//! cargo run --release --bin player_fx_preview
//! cargo run --release --bin player_fx_preview -- --out-dir target/terrain_previews
//! ```
//!
//! Writes into `--out-dir` (default `target/terrain_previews`):
//! - `player_fx_atlas.png`          all 32 masks at 4× on dark-neutral + green panels, labelled.
//! - `player_fx_themes.png`         one strip per biome: 1× scene on ground, all 32 frames at 4× on
//!                                  the biome's ground, palette chips (dust L/M/D, chips, glints,
//!                                  glow, streak, ring L/D).
//! - `player_fx_burst_strip.png`    frame-by-frame snapshots at 3× (ambient rows at 2×) of walk/run
//!                                  footsteps, takeoff, soft/full/heavy landings (Meadow + Alpine),
//!                                  skid, bump, apex and all nine ambient flavours.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use image::RgbImage;
use pixel_water_sim::smooth_terrain::fx::{
    FxAtlasPreview, FxFrameInfo, FxLayer, FxPalette, FxParticle, FootSide, PlayerFxEvent,
    PlayerFxSim, ambient_flavor, build_atlas_preview, particle_frame_name, particle_rgba,
    particle_top_left, preview_frames, theme_palette,
};
use pixel_water_sim::smooth_terrain::{Facing, player_frame, player_shadow};
use terrain_smooth::{Biome, biome_def};

const BG_DARK: [u8; 3] = [22, 24, 30];
const PANEL_DARK: [u8; 3] = [34, 36, 44];
const PANEL_GREEN: [u8; 3] = [76, 132, 86];
const TEXT: [u8; 3] = [238, 232, 214];
const TEXT_DIM: [u8; 3] = [158, 154, 146];
const TEXT_ACCENT: [u8; 3] = [250, 226, 136];

// ============================================================================
// CANVAS
// ============================================================================

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32, bg: [u8; 3]) -> Self {
        let mut c = Self {
            w: w as i32,
            h: h as i32,
            px: vec![0; (w as usize) * (h as usize) * 3],
        };
        c.fill_rect(0, 0, w as i32, h as i32, bg);
        c
    }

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

    fn blend(&mut self, x: i32, y: i32, src: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || src[3] == 0 {
            return;
        }
        let i = ((y * self.w + x) * 3) as usize;
        let a = src[3] as u32;
        if a == 255 {
            self.px[i] = src[0];
            self.px[i + 1] = src[1];
            self.px[i + 2] = src[2];
        } else {
            for ch in 0..3 {
                let dst = self.px[i + ch] as u32;
                self.px[i + ch] = ((src[ch] as u32 * a + dst * (255 - a) + 127) / 255) as u8;
            }
        }
    }

    /// Nearest-neighbour blit of an RGBA region, optionally mask-tinted and flipped.
    #[allow(clippy::too_many_arguments)]
    fn blit_rgba(
        &mut self,
        data: &[u8],
        data_w: u32,
        region: (u32, u32, u32, u32),
        dst_x: i32,
        dst_y: i32,
        scale: u32,
        tint: Option<[u8; 3]>,
        flip_x: bool,
        flip_y: bool,
    ) {
        let (rx, ry, rw, rh) = region;
        if scale == 0 || rw == 0 || rh == 0 {
            return;
        }
        for sy in 0..rh {
            let src_y = if flip_y { rh - 1 - sy } else { sy };
            for sx in 0..rw {
                let src_x = if flip_x { rw - 1 - sx } else { sx };
                let i = (((ry + src_y) * data_w + rx + src_x) * 4) as usize;
                if i + 4 > data.len() {
                    continue;
                }
                let mut src = [data[i], data[i + 1], data[i + 2], data[i + 3]];
                if src[3] == 0 {
                    continue;
                }
                if let Some(t) = tint {
                    for ch in 0..3 {
                        src[ch] = ((src[ch] as u32 * t[ch] as u32 + 127) / 255) as u8;
                    }
                    src[3] = 255;
                }
                for oy in 0..scale {
                    for ox in 0..scale {
                        let dx = dst_x + (sx * scale + ox) as i32;
                        let dy = dst_y + (sy * scale + oy) as i32;
                        self.blend(dx, dy, src);
                    }
                }
            }
        }
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let img = RgbImage::from_raw(self.w as u32, self.h as u32, self.px.clone())
            .ok_or_else(|| format!("cannot wrap canvas for {}", path.display()))?;
        img.save(path).map_err(|e| format!("save {}: {e}", path.display()))
    }
}

// ============================================================================
// TINY 3x5 LABEL FONT (so previews are self-describing without a font crate)
// ============================================================================

const FONT: &[(char, [&str; 5])] = &[
    (' ', ["...", "...", "...", "...", "..."]),
    ('-', ["...", "...", "###", "...", "..."]),
    ('_', ["...", "...", "...", "...", "###"]),
    ('.', ["...", "...", "...", "...", ".#."]),
    (':', ["...", ".#.", "...", ".#.", "..."]),
    ('/', ["..#", "..#", ".#.", "#..", "#.."]),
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
];

fn draw_text(canvas: &mut Canvas, x: i32, y: i32, text: &str, color: [u8; 3], scale: i32) {
    let mut cx = x;
    for ch in text.to_uppercase().chars() {
        if let Some((_, rows)) = FONT.iter().find(|(c, _)| *c == ch) {
            for (ry, row) in rows.iter().enumerate() {
                for (rx, b) in row.bytes().enumerate() {
                    if b == b'#' {
                        canvas.fill_rect(
                            cx + rx as i32 * scale,
                            y + ry as i32 * scale,
                            scale,
                            scale,
                            color,
                        );
                    }
                }
            }
        }
        cx += 4 * scale;
    }
}

// ============================================================================
// ATLAS ACCESS + BIOME GROUND TEXTURES
// ============================================================================

struct Atlas {
    preview: FxAtlasPreview,
    frames: HashMap<&'static str, FxFrameInfo>,
}

impl Atlas {
    fn new() -> Self {
        let preview = build_atlas_preview();
        let frames = preview.frames.iter().map(|f| (f.name, *f)).collect();
        Self { preview, frames }
    }

    fn frame(&self, name: &str) -> FxFrameInfo {
        *self
            .frames
            .get(name)
            .unwrap_or_else(|| panic!("fx atlas has no frame {name}"))
    }

    /// Draws one tinted frame at 1:1 pixels scaled by `scale`.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        canvas: &mut Canvas,
        name: &str,
        dst_x: i32,
        dst_y: i32,
        scale: u32,
        tint: [u8; 3],
        flip_x: bool,
    ) {
        let f = self.frame(name);
        canvas.blit_rgba(
            &self.preview.rgba,
            self.preview.width,
            (f.x as u32, f.y as u32, f.w as u32, f.h as u32),
            dst_x,
            dst_y,
            scale,
            Some(tint),
            flip_x,
            false,
        );
    }

    /// Draws a centred tinted frame (center-anchored sprites, preview helpers).
    #[allow(clippy::too_many_arguments)]
    fn draw_center(
        &self,
        canvas: &mut Canvas,
        name: &str,
        cx: i32,
        cy: i32,
        scale: u32,
        tint: [u8; 3],
        flip_x: bool,
    ) {
        let f = self.frame(name);
        let dst_x = cx - (f.w as i32 * scale as i32) / 2;
        let dst_y = cy - (f.h as i32 * scale as i32) / 2;
        self.draw(canvas, name, dst_x, dst_y, scale, tint, flip_x);
    }
}

fn hash2(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343)
        ^ (y as u32).wrapping_mul(0xD816_3841)
        ^ seed.wrapping_mul(0xCB1A_B31F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h
}

/// Deterministic painterly-ish ground backdrop built from the biome's own
/// `ground[0..4]` tones (6px dabs + 2px detail speckles).
fn ground_texture(theme: Biome, w: u32, h: u32, seed: u32) -> Vec<u8> {
    let g = biome_def(theme).ground;
    let mut out = vec![0u8; (w as usize) * (h as usize) * 3];
    for y in 0..h {
        for x in 0..w {
            let n = (hash2((x / 6) as i32, (y / 6) as i32, seed) & 0xFFFF) as f32 / 65535.0;
            let m = (hash2((x / 2) as i32, (y / 2) as i32, seed ^ 0x51ED) & 0xFFFF) as f32 / 65535.0;
            let mut tone = if n < 0.24 {
                g[0]
            } else if n > 0.74 {
                g[2]
            } else {
                g[1]
            };
            if m > 0.93 {
                tone = g[3];
            } else if m < 0.07 {
                tone = g[0];
            }
            let i = (((y * w + x) * 3)) as usize;
            out[i..i + 3].copy_from_slice(&tone);
        }
    }
    out
}

fn blit_rgb(canvas: &mut Canvas, tex: &[u8], tw: u32, th: u32, dst_x: i32, dst_y: i32, scale: u32) {
    let s = scale as i32;
    for y in 0..th {
        for x in 0..tw {
            let i = ((y * tw + x) * 3) as usize;
            if i + 3 > tex.len() {
                continue;
            }
            let c = [tex[i], tex[i + 1], tex[i + 2]];
            canvas.fill_rect(dst_x + x as i32 * s, dst_y + y as i32 * s, s, s, c);
        }
    }
}

// ============================================================================
// HERO (real game art) AT A FEET POSITION
// ============================================================================

/// Draws the soft contact shadow (centred at feet + 1 px down) then the real
/// 20×32 hero frame (bottom-centred on the feet row), both scaled with nearest
/// filtering. `foot_x/foot_y` are canvas pixels for the hero's ground row.
fn draw_hero(canvas: &mut Canvas, foot_x: i32, foot_y: i32, scale: u32) {
    let s = scale as i32;
    let shadow = player_shadow();
    let scx = foot_x;
    let scy = foot_y + s; // shadow centre sits 1 world px below the feet row
    let sx = scx - (shadow.width as i32 * s) / 2;
    let sy = scy - (shadow.height as i32 * s) / 2;
    canvas.blit_rgba(
        &shadow.pixels,
        shadow.width,
        (0, 0, shadow.width, shadow.height),
        sx,
        sy,
        scale,
        None,
        false,
        false,
    );
    let hero = player_frame(Facing::Down, 0);
    let hx = foot_x - (hero.width as i32 * s) / 2;
    let hy = foot_y - hero.height as i32 * s;
    canvas.blit_rgba(
        &hero.pixels,
        hero.width,
        (0, 0, hero.width, hero.height),
        hx,
        hy,
        scale,
        None,
        false,
        false,
    );
}

// ============================================================================
// PREVIEW 1: ATLAS (all masks 4x on dark neutral + green)
// ============================================================================

fn render_atlas(atlas: &Atlas) -> Canvas {
    let frames = preview_frames();
    let scale = 4u32;
    let cols = 8usize;
    let rows = frames.len().div_ceil(cols);
    let cell_w = 112i32;
    let cell_h = 46i32;
    let margin = 16i32;
    let width = margin * 2 + cols as i32 * cell_w;
    let panel_h = 14 + rows as i32 * cell_h + 6;
    let header_h = 30;
    let height = header_h + panel_h * 2 + 12 + 8;

    let mut c = Canvas::new(width as u32, height as u32, BG_DARK);
    draw_text(
        &mut c,
        10,
        8,
        "PLAYER FX ATLAS 4X - 32 FRAMES - GRAY MASKS TINTED AT DRAW TIME - ALPHA 0 OR 255",
        TEXT_ACCENT,
        1,
    );

    for (panel, (bg, title)) in [
        (PANEL_DARK, "DARK NEUTRAL"),
        (PANEL_GREEN, "GREEN GROUND"),
    ]
    .iter()
    .enumerate()
    {
        let py = header_h + panel as i32 * (panel_h + 12);
        c.fill_rect(6, py, width - 12, panel_h, *bg);
        draw_text(&mut c, margin, py + 3, title, TEXT_DIM, 1);
        for (i, name) in frames.iter().enumerate() {
            let col = (i % cols) as i32;
            let row = (i / cols) as i32;
            let cx = margin + col * cell_w;
            let cy = py + 14 + row * cell_h;
            let f = atlas.frame(name);
            let fw = f.w as i32 * scale as i32;
            let fh = f.h as i32 * scale as i32;
            let dst_x = cx + (cell_w - fw) / 2;
            let dst_y = cy + (30 - fh).max(0);
            atlas.draw(&mut c, name, dst_x, dst_y, scale, [255, 255, 255], false);
            draw_text(&mut c, cx + 2, cy + 33, name, TEXT_DIM, 1);
        }
    }
    c
}

// ============================================================================
// PREVIEW 2: BIOME THEME STRIPS
// ============================================================================

fn flavor_name(theme: Biome) -> &'static str {
    use pixel_water_sim::smooth_terrain::fx::AmbientFlavor as F;
    match ambient_flavor(theme) {
        F::Pollen => "POLLEN",
        F::LeafFall => "LEAF FALL",
        F::Mist => "MIST + NEEDLE",
        F::Snow => "SNOW",
        F::MarshFirefly => "FIREFLY + BOG",
        F::Fluff => "FLUFF + STRAW",
        F::SandWisp => "SAND WISP",
        F::RainforestMotes => "FIREFLY + DROPS",
        F::Grit => "GRIT + LICHEN",
    }
}

fn theme_tint(name: &str, pal: &FxPalette) -> [u8; 3] {
    match name {
        "puff_a" | "puff_b" | "puff_c" => pal.dust_light,
        "puff_d" | "puff_e" | "puff_f" => pal.dust_mid,
        "puff_g" | "puff_h" => pal.dust_deep,
        "ring_0" | "ring_1" => pal.ring_light,
        "ring_2" => pal.ring_deep,
        "leaf_a" | "blade_a" | "grit_a" => pal.chip_a,
        "leaf_b" | "grit_b" => pal.chip_b,
        "leaf_c" | "glint_0" | "glint_1" | "glint_2" | "snow_a" | "snow_s" | "drop_a" => pal.glint,
        "fly_a" | "fly_b" | "snow_b" => pal.glow,
        "streak_h3" | "streak_h4" | "streak_h5" | "streak_v3" | "streak_v4" | "streak_v5" => {
            pal.streak
        }
        _ => [255, 255, 255],
    }
}

/// 1× biome scene: real hero + a representative set of particles at actual size.
fn render_theme_scene(
    canvas: &mut Canvas,
    atlas: &Atlas,
    sx: i32,
    sy: i32,
    sw: u32,
    sh: u32,
    theme: Biome,
) {
    let pal = theme_palette(theme);
    let tex = ground_texture(theme, sw, sh, 0x7E11 ^ (theme as u32).wrapping_mul(97));
    blit_rgb(canvas, &tex, sw, sh, sx, sy, 1);
    let cx = sx + (sw / 2) as i32;
    let foot_y = sy + sh as i32 - 20;

    // Ground ring under the feet (young stage, 1px lacy ellipse).
    let ring = atlas.frame("ring_1");
    atlas.draw(
        canvas,
        "ring_1",
        cx - (ring.w / 2) as i32,
        foot_y - (ring.h / 2) as i32,
        1,
        pal.ring_light,
        false,
    );

    // Dust puffs behind the hero (grow then erode, light -> deep).
    for (name, tint, dx, dy, flip) in [
        ("puff_c", pal.dust_light, -22, 0, false),
        ("puff_d", pal.dust_mid, 18, 2, true),
        ("puff_e", pal.dust_mid, -32, 3, false),
        ("puff_g", pal.dust_deep, 28, 0, true),
        ("puff_h", pal.dust_deep, -12, 5, false),
    ] {
        let f = atlas.frame(name);
        atlas.draw(
            canvas,
            name,
            cx + dx - (f.w / 2) as i32,
            foot_y + dy - f.h as i32,
            1,
            tint,
            flip,
        );
    }

    // Hero (shadow + 20×32 art) on the feet row.
    draw_hero(canvas, cx, foot_y, 1);

    // Front chips + glints at real 1× size.
    let chip = match ambient_flavor(theme) {
        pixel_water_sim::smooth_terrain::fx::AmbientFlavor::LeafFall
        | pixel_water_sim::smooth_terrain::fx::AmbientFlavor::RainforestMotes => "leaf_a",
        pixel_water_sim::smooth_terrain::fx::AmbientFlavor::SandWisp
        | pixel_water_sim::smooth_terrain::fx::AmbientFlavor::Grit
        | pixel_water_sim::smooth_terrain::fx::AmbientFlavor::Snow => "grit_a",
        _ => "blade_a",
    };
    let cf = atlas.frame(chip);
    atlas.draw(
        canvas,
        chip,
        cx + 12 - (cf.w / 2) as i32,
        foot_y + 8 - (cf.h / 2) as i32,
        1,
        pal.chip_a,
        false,
    );
    atlas.draw(
        canvas,
        "grit_b",
        cx - 16,
        foot_y + 3,
        1,
        pal.chip_b,
        false,
    );
    atlas.draw_center(canvas, "glint_2", cx - 10, foot_y - 34, 1, pal.glint, false);
    atlas.draw_center(canvas, "glint_1", cx + 16, foot_y - 26, 1, pal.glint, true);

    // Ambient motif for this biome, at 1×.
    use pixel_water_sim::smooth_terrain::fx::AmbientFlavor as F;
    match ambient_flavor(theme) {
        F::Pollen => {
            atlas.draw_center(canvas, "glint_1", cx + 34, foot_y - 38, 1, pal.glint, false);
            atlas.draw_center(canvas, "glint_0", cx - 34, foot_y - 20, 1, pal.glint, false);
        }
        F::LeafFall => {
            atlas.draw_center(canvas, "leaf_a", cx + 34, foot_y - 30, 1, pal.chip_a, false);
            atlas.draw_center(canvas, "leaf_b", cx - 32, foot_y - 18, 1, pal.chip_b, true);
        }
        F::Mist => {
            atlas.draw_center(canvas, "puff_b", cx - 34, foot_y - 34, 1, pal.dust_light, false);
            let f = atlas.frame("blade_a");
            atlas.draw(
                canvas,
                "blade_a",
                cx + 30 - (f.w / 2) as i32,
                foot_y - 24,
                1,
                pal.chip_a,
                true,
            );
        }
        F::Snow => {
            atlas.draw_center(canvas, "snow_a", cx + 30, foot_y - 34, 1, pal.glint, false);
            atlas.draw_center(canvas, "snow_b", cx - 30, foot_y - 24, 1, pal.glow, false);
        }
        F::MarshFirefly => {
            atlas.draw_center(canvas, "fly_a", cx + 33, foot_y - 30, 1, pal.glow, false);
            atlas.draw_center(canvas, "grit_b", cx - 30, foot_y - 16, 1, pal.glint, false);
        }
        F::Fluff => {
            atlas.draw_center(canvas, "glint_2", cx + 32, foot_y - 36, 1, pal.glint, false);
            let f = atlas.frame("blade_a");
            atlas.draw(
                canvas,
                "blade_a",
                cx - 32 - (f.w / 2) as i32,
                foot_y - 18 - f.h as i32,
                1,
                pal.chip_a,
                false,
            );
        }
        F::SandWisp => {
            atlas.draw_center(canvas, "streak_h4", cx + 24, foot_y - 8, 1, pal.streak, false);
            atlas.draw_center(canvas, "streak_h3", cx - 30, foot_y - 16, 1, pal.streak, true);
            atlas.draw_center(canvas, "grit_b", cx + 34, foot_y - 22, 1, pal.chip_a, false);
        }
        F::RainforestMotes => {
            atlas.draw_center(canvas, "fly_a", cx + 32, foot_y - 32, 1, pal.glow, false);
            atlas.draw_center(canvas, "drop_a", cx - 28, foot_y - 36, 1, pal.glint, false);
        }
        F::Grit => {
            atlas.draw_center(canvas, "grit_b", cx + 30, foot_y - 24, 1, pal.chip_a, false);
            atlas.draw_center(canvas, "glint_1", cx - 30, foot_y - 34, 1, pal.glint, false);
        }
    }
}

fn render_themes(atlas: &Atlas) -> Canvas {
    let frames = preview_frames();
    let strip_scale = 4u32;
    let gap = 6i32;
    let pad = 6i32;
    let strip_w: i32 = pad * 2
        + frames
            .iter()
            .map(|name| atlas.frame(name).w as i32 * strip_scale as i32 + gap)
            .sum::<i32>()
        - gap;
    let strip_h = 6 * strip_scale as i32 + pad * 2;
    let left_x = 10i32;
    let scene_w = 208u32;
    let scene_h = 100u32;
    let strip_x = left_x + scene_w as i32 + 14;
    let width = strip_x + strip_w + 12;
    let header_h = 30i32;
    let row_h = 138i32;
    let height = header_h + row_h * Biome::ALL.len() as i32 + 10;

    let mut c = Canvas::new(width as u32, height as u32, BG_DARK);
    draw_text(
        &mut c,
        10,
        8,
        "PLAYER FX BIOME THEMES - LEFT: 1X SCENE ON GROUND - RIGHT: ALL FRAMES 4X ON GROUND + PALETTE CHIPS",
        TEXT_ACCENT,
        1,
    );
    draw_text(
        &mut c,
        10,
        18,
        "CHIP ORDER: DUST LIGHT / MID / DEEP, CHIP A, CHIP B, GLINT, GLOW, STREAK, RING LIGHT, RING DEEP",
        TEXT_DIM,
        1,
    );

    for (row, theme) in Biome::ALL.iter().enumerate() {
        let y = header_h + row as i32 * row_h;
        let pal = theme_palette(*theme);
        let title = format!(
            "{} - {}",
            biome_def(*theme).name.to_uppercase(),
            flavor_name(*theme)
        );
        draw_text(&mut c, left_x, y + 1, &title, TEXT, 1);

        // 1x scene on the biome's own ground.
        let scene_y = y + 12;
        render_theme_scene(&mut c, atlas, left_x, scene_y, scene_w, scene_h, *theme);

        // 4x strip on the biome's own ground.
        let sy = scene_y;
        let tex = ground_texture(
            *theme,
            ((strip_w + 3) / 4) as u32,
            ((strip_h + 3) / 4) as u32,
            0xA11CE ^ (row as u32).wrapping_mul(7919),
        );
        blit_rgb(
            &mut c,
            &tex,
            ((strip_w + 3) / 4) as u32,
            ((strip_h + 3) / 4) as u32,
            strip_x,
            sy,
            4,
        );
        let mut cursor = strip_x + pad;
        for name in &frames {
            let f = atlas.frame(name);
            let fw = f.w as i32 * strip_scale as i32;
            let fh = f.h as i32 * strip_scale as i32;
            let dst_y = sy + strip_h - pad - fh;
            let tint = theme_tint(name, &pal);
            atlas.draw(&mut c, name, cursor, dst_y, strip_scale, tint, false);
            cursor += fw + gap;
        }

        // Palette chips (order documented in the header).
        let chips: [[u8; 3]; 10] = [
            pal.dust_light,
            pal.dust_mid,
            pal.dust_deep,
            pal.chip_a,
            pal.chip_b,
            pal.glint,
            pal.glow,
            pal.streak,
            pal.ring_light,
            pal.ring_deep,
        ];
        let chip_y = sy + strip_h + 6;
        for (i, chip) in chips.iter().enumerate() {
            let cx = strip_x + i as i32 * 20;
            c.fill_rect(cx - 1, chip_y - 1, 16, 16, [12, 12, 16]);
            c.fill_rect(cx, chip_y, 14, 14, *chip);
        }
        // A 1x dust cloud on the strip too, so the real particle size reads next to the 4x.
        let cx0 = strip_x + 180;
        let by = chip_y + 1;
        for (name, tint, dx) in [
            ("puff_c", pal.dust_light, 0),
            ("puff_e", pal.dust_mid, 10),
            ("puff_g", pal.dust_deep, 22),
        ] {
            let f = atlas.frame(name);
            atlas.draw(&mut c, name, cx0 + dx - (f.w / 2) as i32, by + 12 - f.h as i32, 1, tint, false);
        }
    }
    c
}

// ============================================================================
// PREVIEW 3: BURST STRIP (simulated snapshots)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn draw_particle(
    canvas: &mut Canvas,
    atlas: &Atlas,
    p: &FxParticle,
    cell_x: i32,
    cell_y: i32,
    crop_left: i32,
    crop_top: i32,
    scale: u32,
) {
    let f = atlas.frame(particle_frame_name(p));
    let (tlx, tly) = particle_top_left(p, f.w, f.h);
    let wx = tlx.round() as i32;
    let wy = tly.round() as i32;
    let dst_x = cell_x + (wx - crop_left) * scale as i32;
    let dst_y = cell_y + (wy - crop_top) * scale as i32;
    let rgba = particle_rgba(p);
    canvas.blit_rgba(
        &atlas.preview.rgba,
        atlas.preview.width,
        (f.x as u32, f.y as u32, f.w as u32, f.h as u32),
        dst_x,
        dst_y,
        scale,
        Some([rgba[0], rgba[1], rgba[2]]),
        p.flip_x,
        p.flip_y,
    );
}

fn layer_rank(layer: FxLayer) -> u8 {
    match layer {
        FxLayer::Ground => 0,
        FxLayer::Back => 1,
        FxLayer::Front => 2,
    }
}

/// One snapshot cell: ground crop around the hero's feet (world (0,0)), layers
/// composited in the same order the Bevy z bands produce:
/// Ground -> Back -> shadow -> hero -> Front.
#[allow(clippy::too_many_arguments)]
fn draw_cell(
    canvas: &mut Canvas,
    atlas: &Atlas,
    ground_tex: &[u8],
    cell_x: i32,
    cell_y: i32,
    cw: u32,
    ch: u32,
    scale: u32,
    particles: &[FxParticle],
) {
    blit_rgb(canvas, ground_tex, cw, ch, cell_x, cell_y, scale);
    let foot_x = (cw / 2) as i32;
    let foot_y = (ch * 2 / 3) as i32;
    let crop_left = -foot_x;
    let crop_top = -foot_y;

    let mut order: Vec<&FxParticle> = particles.iter().collect();
    order.sort_by(|a, b| {
        layer_rank(a.layer)
            .cmp(&layer_rank(b.layer))
            .then(a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
    });
    for p in &order {
        if p.layer != FxLayer::Front {
            draw_particle(canvas, atlas, p, cell_x, cell_y, crop_left, crop_top, scale);
        }
    }
    draw_hero(
        canvas,
        cell_x + foot_x * scale as i32,
        cell_y + foot_y * scale as i32,
        scale,
    );
    for p in &order {
        if p.layer == FxLayer::Front {
            draw_particle(canvas, atlas, p, cell_x, cell_y, crop_left, crop_top, scale);
        }
    }
    // Thin dark frame so cells read as snapshots.
    let w = cw as i32 * scale as i32;
    let h = ch as i32 * scale as i32;
    canvas.fill_rect(cell_x, cell_y - 1, w, 1, [10, 10, 14]);
    canvas.fill_rect(cell_x, cell_y + h, w, 1, [10, 10, 14]);
    canvas.fill_rect(cell_x - 1, cell_y, 1, h, [10, 10, 14]);
    canvas.fill_rect(cell_x + w, cell_y, 1, h, [10, 10, 14]);
}

/// Runs a deterministic sim from `events` and draws snapshots at `shots`.
/// Returns the y coordinate just below this row (title + cells + labels + gap).
#[allow(clippy::too_many_arguments)]
fn render_row(
    canvas: &mut Canvas,
    atlas: &Atlas,
    x0: i32,
    y0: i32,
    title: &str,
    theme: Biome,
    events: &[(f32, PlayerFxEvent)],
    shots: &[f32],
    cw: u32,
    ch: u32,
    scale: u32,
    seed: u64,
) -> i32 {
    draw_text(canvas, x0, y0, title, TEXT, 1);
    let cells_y = y0 + 12;
    let cell_px_w = cw as i32 * scale as i32;
    let cell_px_h = ch as i32 * scale as i32;
    let ground_tex = ground_texture(
        theme,
        cw,
        ch,
        seed as u32 ^ (theme as u32).wrapping_mul(0x9E37),
    );

    let dt = 1.0 / 60.0;
    let max_shot = shots.iter().cloned().fold(0.0f32, f32::max);
    let steps = (max_shot / dt).ceil() as usize + 2;
    let mut sim = PlayerFxSim::new(seed);
    let mut ev_i = 0usize;
    let mut shot_i = 0usize;
    let mut t = 0.0f32;
    for _ in 0..steps {
        t += dt;
        while ev_i < events.len() && events[ev_i].0 <= 1e-6 + t {
            sim.handle(events[ev_i].1);
            ev_i += 1;
        }
        sim.step(dt);
        while shot_i < shots.len() && shots[shot_i] <= t + 1e-4 {
            let cell_x = x0 + shot_i as i32 * cell_px_w;
            draw_cell(
                canvas,
                atlas,
                &ground_tex,
                cell_x,
                cells_y,
                cw,
                ch,
                scale,
                sim.particles(),
            );
            draw_text(
                canvas,
                cell_x + 2,
                cells_y + cell_px_h + 3,
                &format!("T {:.2}S  N {}", shots[shot_i], sim.len()),
                TEXT_DIM,
                1,
            );
            shot_i += 1;
        }
    }
    cells_y + cell_px_h + 14 + 8
}

fn ambient_events(theme: Biome, end: f32) -> Vec<(f32, PlayerFxEvent)> {
    let mut events = Vec::new();
    let mut t = 0.0f32;
    while t <= end + 1e-6 {
        events.push((
            t,
            PlayerFxEvent::Ambient {
                x: 0.0,
                y: -4.0,
                theme,
            },
        ));
        t += 0.36;
    }
    events
}

fn render_bursts(atlas: &Atlas) -> Canvas {
    let scale = 3u32;
    let cw = 96u32;
    let ch = 64u32;
    let cell_px_w = cw * scale + 10;
    let cells = 5usize;
    let width = 14 + cells * cell_px_w as usize + 10;
    // Estimate the height generously, then crop is not needed: compute rows first.
    let amb_scale = 2u32;
    let amb_cell_w = cw * amb_scale + 10;
    let amb_cells = 3usize;

    // Row plans: (title, theme, events, shots, cw, ch, scale, seed)
    struct Row {
        title: String,
        theme: Biome,
        events: Vec<(f32, PlayerFxEvent)>,
        shots: Vec<f32>,
        scale: u32,
    }
    let t = |title: &str| title.to_string();
    let mut rows: Vec<Row> = Vec::new();
    let foot = |theme: Biome, run: bool, side: FootSide| {
        vec![(
            0.0,
            PlayerFxEvent::Footstep {
                x: 0.0,
                y: 0.0,
                dir: [1.0, 0.0],
                theme,
                run,
                side,
            },
        )]
    };
    rows.push(Row {
        title: t("FOOTSTEP WALK - EMERALD MEADOW"),
        theme: Biome::EmeraldMeadow,
        events: foot(Biome::EmeraldMeadow, false, FootSide::Left),
        shots: vec![0.05, 0.12, 0.2, 0.3, 0.42],
        scale,
    });
    rows.push(Row {
        title: t("FOOTSTEP RUN - EMERALD MEADOW"),
        theme: Biome::EmeraldMeadow,
        events: foot(Biome::EmeraldMeadow, true, FootSide::Right),
        shots: vec![0.05, 0.12, 0.2, 0.3, 0.42],
        scale,
    });
    rows.push(Row {
        title: t("FOOTSTEP RUN - AUTUMN WOODLAND"),
        theme: Biome::AutumnWoodland,
        events: foot(Biome::AutumnWoodland, true, FootSide::Left),
        shots: vec![0.05, 0.12, 0.2, 0.3, 0.42],
        scale,
    });
    rows.push(Row {
        title: t("TAKEOFF - SUNLIT SAVANNA"),
        theme: Biome::SunlitSavanna,
        events: vec![(
            0.0,
            PlayerFxEvent::Takeoff {
                x: 0.0,
                y: 0.0,
                dir: [1.0, 0.0],
                theme: Biome::SunlitSavanna,
            },
        )],
        shots: vec![0.05, 0.12, 0.22, 0.34, 0.46],
        scale,
    });
    for (label, impact, heavy) in [
        ("LAND SOFT 0.25 - EMERALD MEADOW", 0.25, false),
        ("LAND FULL 0.50 - EMERALD MEADOW", 0.5, false),
        ("LAND HEAVY 0.90 - EMERALD MEADOW", 0.9, true),
    ] {
        rows.push(Row {
            title: t(label),
            theme: Biome::EmeraldMeadow,
            events: vec![(
                0.0,
                PlayerFxEvent::Land {
                    x: 0.0,
                    y: 0.0,
                    theme: Biome::EmeraldMeadow,
                    impact,
                    heavy,
                },
            )],
            shots: vec![0.05, 0.11, 0.2, 0.32, 0.48],
            scale,
        });
    }
    rows.push(Row {
        title: t("LAND HEAVY 0.90 - SNOWY ALPINE"),
        theme: Biome::SnowyAlpine,
        events: vec![(
            0.0,
            PlayerFxEvent::Land {
                x: 0.0,
                y: 0.0,
                theme: Biome::SnowyAlpine,
                impact: 0.9,
                heavy: true,
            },
        )],
        shots: vec![0.05, 0.11, 0.2, 0.32, 0.48],
        scale,
    });
    rows.push(Row {
        title: t("LAND HEAVY 0.90 - RAINFOREST"),
        theme: Biome::Rainforest,
        events: vec![(
            0.0,
            PlayerFxEvent::Land {
                x: 0.0,
                y: 0.0,
                theme: Biome::Rainforest,
                impact: 0.9,
                heavy: true,
            },
        )],
        shots: vec![0.05, 0.11, 0.2, 0.32, 0.48],
        scale,
    });
    rows.push(Row {
        title: t("SKID - SUNBAKED DESERT"),
        theme: Biome::SunbakedDesert,
        events: vec![(
            0.0,
            PlayerFxEvent::Skid {
                x: 0.0,
                y: 0.0,
                dir: [1.0, 0.0],
                theme: Biome::SunbakedDesert,
            },
        )],
        shots: vec![0.05, 0.12, 0.2, 0.3, 0.4],
        scale,
    });
    rows.push(Row {
        title: t("BUMP - GLOAMFEN MARSH"),
        theme: Biome::GloamfenMarsh,
        events: vec![(
            0.0,
            PlayerFxEvent::Bump {
                x: 0.0,
                y: 0.0,
                dir: [1.0, 0.0],
                theme: Biome::GloamfenMarsh,
            },
        )],
        shots: vec![0.05, 0.12, 0.2, 0.28, 0.38],
        scale,
    });
    rows.push(Row {
        title: t("APEX - RAINFOREST"),
        theme: Biome::Rainforest,
        events: vec![(
            0.0,
            PlayerFxEvent::Apex {
                x: 0.0,
                y: -12.0,
                theme: Biome::Rainforest,
            },
        )],
        shots: vec![0.05, 0.12, 0.2, 0.3, 0.42],
        scale,
    });

    // Compute the exact canvas height from the plan.
    let row_h = |s: u32| 12 + ch as i32 * s as i32 + 14 + 8;
    let header_h = 54i32;
    let amb_title_h = 22i32;
    let gameplay_h: i32 = rows.iter().map(|r| row_h(r.scale)).sum();
    let ambient_h: i32 = Biome::ALL.len() as i32 * row_h(amb_scale);
    let height = header_h + gameplay_h + amb_title_h + ambient_h + 6;
    let _ = (amb_cell_w, amb_cells, cell_px_w, width);

    let mut c = Canvas::new(width as u32, height as u32, BG_DARK);
    draw_text(
        &mut c,
        10,
        8,
        "PLAYER FX BURST STRIP - REAL SIM SNAPSHOTS AT 60HZ - 3X CELLS (AMBIENT 2X) - MODERN HERO + SHADOW ART FOR SCALE",
        TEXT_ACCENT,
        1,
    );
    draw_text(
        &mut c,
        10,
        18,
        "CAMERA CROPS 96X64 WORLD PX AROUND THE FEET - ORDER: GROUND RING -> BACK DUST -> SHADOW -> HERO -> FRONT DUST/CHIPS/GLINTS",
        TEXT_DIM,
        1,
    );
    draw_text(
        &mut c,
        10,
        28,
        "EACH ROW: EARNED EVENT AT T=0 THEN FIXED 1/60S STEPS; CELLS ARE SHOT TIMES + LIVE PARTICLE COUNT",
        TEXT_DIM,
        1,
    );

    let mut y = 44i32;
    for (i, row) in rows.iter().enumerate() {
        y = render_row(
            &mut c,
            atlas,
            10,
            y,
            &row.title,
            row.theme,
            &row.events,
            &row.shots,
            cw,
            ch,
            row.scale,
            0x5EED_0000 + i as u64 * 7919,
        );
    }

    y += 6;
    draw_text(
        &mut c,
        10,
        y,
        "AMBIENT SEQUENCES - ONE AMBIENT EVENT EVERY 0.36S (AS THE RUNTIME CALLS IT) - 2X CELLS",
        TEXT_ACCENT,
        1,
    );
    y += 16;
    for (i, theme) in Biome::ALL.iter().enumerate() {
        let title = format!(
            "AMBIENT - {} - {}",
            biome_def(*theme).name.to_uppercase(),
            flavor_name(*theme)
        );
        let events = ambient_events(*theme, 2.8);
        y = render_row(
            &mut c,
            atlas,
            10,
            y,
            &title,
            *theme,
            &events,
            &[0.6, 1.6, 2.8],
            cw,
            ch,
            amb_scale,
            0xA3B1_0000 + i as u64 * 3571,
        );
    }
    c
}

// ============================================================================
// MAIN
// ============================================================================

fn parse_args() -> Result<PathBuf, String> {
    let mut out_dir = PathBuf::from("target/terrain_previews");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-dir" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| "missing value for --out-dir".to_string())?;
                out_dir = PathBuf::from(v);
            }
            "-h" | "--help" => {
                println!("usage: player_fx_preview [--out-dir <dir>]");
                println!("writes player_fx_atlas.png, player_fx_themes.png and player_fx_burst_strip.png (default target/terrain_previews)");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }
    Ok(out_dir)
}

fn main() {
    let out_dir = match parse_args() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("player_fx_preview: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = fs::create_dir_all(&out_dir) {
        eprintln!("player_fx_preview: cannot create {}: {e}", out_dir.display());
        std::process::exit(1);
    }

    let atlas = Atlas::new();
    println!(
        "fx atlas: {}x{} px, {} frames, {} anim seqs",
        atlas.preview.width,
        atlas.preview.height,
        atlas.preview.frames.len(),
        pixel_water_sim::smooth_terrain::fx::FxAnim::ALL.len()
    );

    let outputs: [(&str, Canvas); 3] = [
        ("player_fx_atlas.png", render_atlas(&atlas)),
        ("player_fx_themes.png", render_themes(&atlas)),
        ("player_fx_burst_strip.png", render_bursts(&atlas)),
    ];
    for (name, canvas) in &outputs {
        let path = out_dir.join(name);
        match canvas.save(&path) {
            Ok(()) => println!(
                "wrote {} ({}x{})",
                path.display(),
                canvas.w,
                canvas.h
            ),
            Err(e) => {
                eprintln!("player_fx_preview: {e}");
                std::process::exit(1);
            }
        }
    }
}
