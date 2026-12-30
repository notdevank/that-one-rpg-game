//! Static pixel-art preview sheets for the World Build pack explorer (Body_A, 20×32).
//!
//! No window, no GUI: reads the deterministic assembled art from
//! `pixel_water_sim::player_art` and writes nearest-neighbour PNG contact sheets under
//! `target/terrain_previews/`.
//!
//! ```text
//! cargo run --release --bin player_sheet
//! cargo run --release --bin player_sheet -- --out-dir target/terrain_previews
//! ```

use pixel_water_sim::player_art::{self, Dir8, PLAYER_H, PLAYER_W, PlayerAnim, clip_names, shadow_frame};
use pixel_water_sim::terrain::art::SpriteImage;
use std::fs;
use std::path::PathBuf;

const CELL_GREEN: [u8; 4] = [86, 128, 88, 255];
const SAND: [u8; 4] = [196, 164, 108, 255];
const SNOW: [u8; 4] = [206, 224, 234, 255];
const DARK: [u8; 4] = [34, 38, 44, 255];
const PANEL: [u8; 4] = [24, 28, 30, 255];
const INK: [u8; 4] = [236, 240, 224, 255];
const MUTED: [u8; 4] = [140, 160, 140, 255];

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: [u8; 4]) -> Self {
        Self {
            w,
            h,
            px: vec![bg; w * h],
        }
    }

    fn blend(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || c[3] == 0 {
            return;
        }
        let i = y as usize * self.w + x as usize;
        let d = self.px[i];
        if c[3] == 255 || d[3] == 0 {
            self.px[i] = c;
            return;
        }
        let sa = c[3] as u32;
        let da = d[3] as u32;
        let oa = sa + (da * (255 - sa) + 127) / 255;
        let mix = |s: u8, t: u8| -> u8 {
            let num = s as u32 * sa * 255 + t as u32 * da * (255 - sa);
            ((num + (oa * 255) / 2) / (oa * 255).max(1)).min(255) as u8
        };
        self.px[i] = [mix(c[0], d[0]), mix(c[1], d[1]), mix(c[2], d[2]), oa as u8];
    }

    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: [u8; 4]) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                self.px[yy * self.w + xx] = c;
            }
        }
    }

    fn save(&self, path: &PathBuf) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(self.w * self.h * 4);
        for p in &self.px {
            bytes.extend_from_slice(p);
        }
        let img = image::RgbaImage::from_raw(self.w as u32, self.h as u32, bytes)
            .ok_or_else(|| "image buffer mismatch".to_string())?;
        img.save(path).map_err(|e| format!("save {}: {e}", path.display()))
    }
}

// ============================================================================
// Tiny 3×5 font for labels (preview-only)
// ============================================================================

fn glyph(ch: char) -> Option<[&'static str; 5]> {
    Some(match ch.to_ascii_uppercase() {
        'A' => ["010", "101", "111", "101", "101"],
        'B' => ["110", "101", "110", "101", "110"],
        'C' => ["011", "100", "100", "100", "011"],
        'D' => ["110", "101", "101", "101", "110"],
        'E' => ["111", "100", "110", "100", "111"],
        'F' => ["111", "100", "110", "100", "100"],
        'G' => ["011", "100", "101", "101", "011"],
        'H' => ["101", "101", "111", "101", "101"],
        'I' => ["111", "010", "010", "010", "111"],
        'J' => ["001", "001", "001", "101", "010"],
        'K' => ["101", "101", "110", "101", "101"],
        'L' => ["100", "100", "100", "100", "111"],
        'M' => ["101", "111", "111", "101", "101"],
        'N' => ["101", "111", "111", "111", "101"],
        'O' => ["010", "101", "101", "101", "010"],
        'P' => ["110", "101", "110", "100", "100"],
        'Q' => ["010", "101", "101", "111", "011"],
        'R' => ["110", "101", "110", "101", "101"],
        'S' => ["011", "100", "010", "001", "110"],
        'T' => ["111", "010", "010", "010", "010"],
        'U' => ["101", "101", "101", "101", "111"],
        'V' => ["101", "101", "101", "101", "010"],
        'W' => ["101", "101", "111", "111", "101"],
        'X' => ["101", "101", "010", "101", "101"],
        'Y' => ["101", "101", "010", "010", "010"],
        'Z' => ["111", "001", "010", "100", "111"],
        '0' => ["111", "101", "101", "101", "111"],
        '1' => ["010", "110", "010", "010", "111"],
        '2' => ["110", "001", "010", "100", "111"],
        '3' => ["110", "001", "010", "001", "110"],
        '4' => ["101", "101", "111", "001", "001"],
        '5' => ["111", "100", "110", "001", "110"],
        '6' => ["011", "100", "111", "101", "111"],
        '7' => ["111", "001", "010", "010", "010"],
        '8' => ["111", "101", "111", "101", "111"],
        '9' => ["111", "101", "111", "001", "110"],
        ':' => ["000", "010", "000", "010", "000"],
        '-' => ["000", "000", "111", "000", "000"],
        ' ' => ["000", "000", "000", "000", "000"],
        '_' => ["000", "000", "000", "000", "111"],
        _ => return None,
    })
}

fn draw_text(c: &mut Canvas, x: usize, y: usize, text: &str, scale: usize, col: [u8; 4]) {
    let mut cx = x;
    for ch in text.chars() {
        if let Some(rows) = glyph(ch) {
            for (ry, row) in rows.iter().enumerate() {
                for (rx, bit) in row.chars().enumerate() {
                    if bit == '1' {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let px = cx + rx * scale + dx;
                                let py = y + ry * scale + dy;
                                if px < c.w && py < c.h {
                                    c.px[py * c.w + px] = col;
                                }
                            }
                        }
                    }
                }
            }
        }
        cx += 4 * scale;
    }
}

// ============================================================================
// Shared cell painting
// ============================================================================

const SCALE: usize = 4;
const GAP: usize = 5;
const LABEL_W: usize = 104;
const HEADER_H: usize = 24;
/// 32-px frame + 4 rows so the 18×6 shipped contact shadow (centre 1px below the ground
/// edge) is fully visible under the boots, as in-game.
const CELL_H: usize = PLAYER_H as usize + 4;
const GROUND_ROW: i32 = PLAYER_H as i32;

/// Shadow stage each clip uses in play: grounded clips 18×6, JumpRise 14×5,
/// JumpApex/JumpFall 10×4 (JumpFall frame 1 steps up to 14×5). The swim clips float on
/// the water surface (the water shader draws their reflection), so they have no contact
/// shadow.
fn shadow_level_for(anim: PlayerAnim, frame: usize) -> Option<u8> {
    match anim {
        PlayerAnim::Swim | PlayerAnim::SwimIdle => None,
        PlayerAnim::JumpRise => Some(1),
        PlayerAnim::JumpApex => Some(2),
        PlayerAnim::JumpFall => Some(if frame == 0 { 2 } else { 1 }),
        _ => Some(0),
    }
}

/// Draw a soft-alpha shadow at the runtime's anchored position (centre 1 px below the
/// frame's ground edge), scaled by `s` with its top-left at 1× `(left, top)`.
fn paint_shadow(c: &mut Canvas, x0: usize, y0: usize, s: i32, level: u8) {
    let shadow = shadow_frame(level);
    let left = PLAYER_W as i32 / 2 - shadow.width as i32 / 2;
    let top = GROUND_ROW + 1 - shadow.height as i32 / 2;
    for yy in 0..shadow.height as i32 {
        for xx in 0..shadow.width as i32 {
            let o = ((yy as u32 * shadow.width + xx as u32) * 4) as usize;
            let px = [
                shadow.pixels[o],
                shadow.pixels[o + 1],
                shadow.pixels[o + 2],
                shadow.pixels[o + 3],
            ];
            if px[3] == 0 {
                continue;
            }
            for dy in 0..s {
                for dx in 0..s {
                    c.blend(
                        x0 as i32 + (left + xx) * s + dx,
                        y0 as i32 + (top + yy) * s + dy,
                        px,
                    );
                }
            }
        }
    }
}

/// Paint one 20×(32+4) preview cell at `(x0, y0)` with integer scale: background, the
/// clip's contact-shadow stage, then the full 20×32 frame at the cell top-left (never
/// clipped, no row lost).
fn paint_cell(
    c: &mut Canvas,
    x0: usize,
    y0: usize,
    scale: usize,
    bg: [u8; 4],
    anim: PlayerAnim,
    facing: Dir8,
    frame: usize,
) {
    let cw = PLAYER_W as usize * scale;
    let ch = CELL_H * scale;
    c.rect(x0, y0, cw, ch, bg);
    if frame >= anim.frame_count() {
        return;
    }
    let s = scale as i32;
    if let Some(level) = shadow_level_for(anim, frame) {
        paint_shadow(c, x0, y0, s, level);
    }
    let art = player_art::frame(anim, facing, frame);
    draw_art(c, &art, x0 as i32, y0 as i32, s);
}

/// Draw a full art frame at 1× top-left `(x, y)` scaled by `s`.
fn draw_art(c: &mut Canvas, art: &SpriteImage, x: i32, y: i32, s: i32) {
    for yy in 0..art.height as i32 {
        for xx in 0..art.width as i32 {
            let o = ((yy as u32 * art.width + xx as u32) * 4) as usize;
            if art.pixels[o + 3] == 0 {
                continue;
            }
            let px = [art.pixels[o], art.pixels[o + 1], art.pixels[o + 2], art.pixels[o + 3]];
            for dy in 0..s {
                for dx in 0..s {
                    c.blend(x + xx * s + dx, y + yy * s + dy, px);
                }
            }
        }
    }
}

// ============================================================================
// Sheets
// ============================================================================

fn facing_sheet(facing: Dir8) -> Canvas {
    let cw = PLAYER_W as usize * SCALE;
    let ch = CELL_H * SCALE;
    let clips = clip_names();
    let w = LABEL_W + 6 * (cw + GAP) + GAP;
    let h = HEADER_H + clips.len() * (ch + GAP) + GAP;
    let mut c = Canvas::new(w, h, PANEL);
    let title = format!(
        "WORLD BUILD BODY A 20X32 - {} - 4X",
        facing.name().to_ascii_uppercase()
    );
    draw_text(&mut c, 8, 7, &title, 2, INK);
    for (row, (name, anim)) in clips.iter().enumerate() {
        let y0 = HEADER_H + row * (ch + GAP);
        draw_text(&mut c, 8, y0 + ch / 2 - 12, name, 2, INK);
        let meta = format!("{}F {}", anim.frame_count(), if anim.looping() { "LOOP" } else { "ONCE" });
        draw_text(&mut c, 8, y0 + ch / 2 + 4, &meta, 1, MUTED);
        for f in 0..6 {
            let x0 = LABEL_W + GAP + f * (cw + GAP);
            let bg = if row % 2 == 0 { CELL_GREEN } else { [78, 116, 82, 255] };
            paint_cell(&mut c, x0, y0, SCALE, bg, *anim, facing, f);
            if f < anim.frame_count() {
                draw_text(&mut c, x0 + 4, y0 + 4, &format!("{}", f), 1, INK);
            }
        }
    }
    c
}

fn overview_1x() -> Canvas {
    let clips = clip_names();
    let cw = PLAYER_W as usize;
    let ch = CELL_H;
    let block_w = 6 * (cw + 3) + 4;
    let block_h = clips.len() * (ch + 2) + 22;
    // Four facing blocks per row, two rows: all eight directions in one compact sheet.
    let w = 4 * block_w + 8;
    let h = 2 * block_h + 8;
    let mut c = Canvas::new(w, h, PANEL);
    for (fi, facing) in Dir8::ALL.iter().enumerate() {
        let bx = 4 + (fi % 4) * block_w;
        let y_base = 4 + (fi / 4) * block_h;
        let title = format!("{} 1X", facing.name().to_ascii_uppercase());
        draw_text(&mut c, bx, y_base, &title, 1, INK);
        for (row, (_name, anim)) in clips.iter().enumerate() {
            let y0 = y_base + 14 + row * (ch + 2);
            for f in 0..6 {
                let x0 = bx + 2 + f * (cw + 3);
                let bg = if row % 2 == 0 { CELL_GREEN } else { [78, 116, 82, 255] };
                paint_cell(&mut c, x0, y0, 1, bg, *anim, *facing, f);
            }
        }
    }
    c
}

fn showcase() -> Canvas {
    let w = 1200usize;
    let h = 1030usize;
    let mut c = Canvas::new(w, h, PANEL);
    draw_text(&mut c, 16, 10, "WORLD BUILD BODY A 20X32 - GAME SCALE READABILITY + SILHOUETTE", 2, INK);

    let bgs: [(&str, [u8; 4]); 4] = [
        ("MEADOW - 1X / 2X / GREYSCALE 2X", [86, 128, 88, 255]),
        ("SAND - 1X / 2X / GREYSCALE 2X", SAND),
        ("SNOW - 1X / 2X / GREYSCALE 2X", SNOW),
        ("DARK - 1X / 2X / GREYSCALE 2X", DARK),
    ];
    let poses_1x: [(PlayerAnim, usize); 10] = [
        (PlayerAnim::Idle, 0),
        (PlayerAnim::IdleLook, 0),
        (PlayerAnim::Walk, 0),
        (PlayerAnim::Walk, 2),
        (PlayerAnim::Walk, 4),
        (PlayerAnim::Run, 0),
        (PlayerAnim::Run, 2),
        (PlayerAnim::JumpApex, 0),
        (PlayerAnim::JumpFall, 0),
        (PlayerAnim::Land, 0),
    ];
    let poses_2x: [(PlayerAnim, usize); 5] = [
        (PlayerAnim::Idle, 0),
        (PlayerAnim::Walk, 2),
        (PlayerAnim::Run, 2),
        (PlayerAnim::JumpApex, 0),
        (PlayerAnim::Land, 0),
    ];
    // Rotate through cardinal + diagonal views across the four biome strips.
    let strip_facings = [Dir8::Down, Dir8::DownRight, Dir8::Left, Dir8::UpRight];
    let mut y = 38usize;
    for (bi, (name, bg)) in bgs.iter().enumerate() {
        let facing = strip_facings[bi];
        draw_text(&mut c, 16, y, name, 1, MUTED);
        let sy = y + 10;
        let strip_h = 72usize;
        c.rect(16, sy, w - 32, strip_h, *bg);
        // 1× poses on the left.
        let mut x = 24usize;
        for (anim, f) in poses_1x {
            let art = player_art::frame(anim, facing, f);
            draw_art(&mut c, &art, x as i32, (sy + strip_h - 36) as i32, 1);
            x += 24;
        }
        // 2× poses in the middle.
        let mut x = 300usize;
        for (anim, f) in poses_2x {
            let art = player_art::frame(anim, facing, f);
            draw_art(&mut c, &art, x as i32, (sy + 4) as i32, 2);
            x += 44;
        }
        // 2× greyscale pair for value-contrast checks.
        for (k, (anim, f)) in [(PlayerAnim::Idle, 0usize), (PlayerAnim::Run, 2)].iter().enumerate() {
            let art = player_art::frame(*anim, facing, *f);
            for yy in 0..PLAYER_H as i32 {
                for xx in 0..PLAYER_W as i32 {
                    let o = ((yy * PLAYER_W as i32 + xx) * 4) as usize;
                    if art.pixels[o + 3] == 0 {
                        continue;
                    }
                    let lum = ((art.pixels[o] as u32 * 299
                        + art.pixels[o + 1] as u32 * 587
                        + art.pixels[o + 2] as u32 * 114)
                        / 1000) as u8;
                    let top_x = 600 + k * 56;
                    let top_y = sy + 4;
                    for dy in 0..2 {
                        for dx in 0..2 {
                            c.blend(
                                (top_x + xx as usize * 2 + dx) as i32,
                                (top_y + yy as usize * 2 + dy) as i32,
                                [lum, lum, lum, 255],
                            );
                        }
                    }
                }
            }
        }
        y += strip_h + 14;
    }

    // 3× swatches: all eight facings in two rows of four, two poses each.
    draw_text(&mut c, 16, y, "3X - ALL EIGHT FACINGS ON BIOME PALETTES", 1, MUTED);
    let sy = y + 10;
    let col_w = (w - 32) / 4;
    let sw_h = 118usize;
    for (fi, facing) in Dir8::ALL.iter().enumerate() {
        let x0 = 16 + (fi % 4) * col_w;
        let y0 = sy + (fi / 4) * (sw_h + 6);
        let bg = bgs[fi % 4].1;
        c.rect(x0, y0, col_w - 4, sw_h, bg);
        draw_text(&mut c, x0 + 6, y0 + 4, &facing.name().to_ascii_uppercase(), 1, INK);
        for (k, (anim, f)) in [
            (PlayerAnim::Idle, 0usize),
            (PlayerAnim::Run, 2),
        ]
        .iter()
        .enumerate()
        {
            let art = player_art::frame(*anim, *facing, *f);
            draw_art(&mut c, &art, (x0 + 8 + k * 68) as i32, (y0 + 14) as i32, 3);
        }
    }
    y = sy + 2 * (sw_h + 6) + 8;

    // Solid-black silhouette test at 2× (three poses per facing, all eight facings).
    draw_text(&mut c, 16, y, "SOLID SILHOUETTE TEST (2X) - ALL EIGHT FACINGS", 1, MUTED);
    let sy = y + 10;
    let sil_h = 72usize;
    c.rect(16, sy, w - 32, sil_h, [214, 206, 190, 255]);
    let mut sx = 24usize;
    for facing in Dir8::ALL {
        for (anim, f) in [
            (PlayerAnim::Idle, 0usize),
            (PlayerAnim::Run, 2),
            (PlayerAnim::JumpApex, 0),
        ] {
            let art = player_art::frame(anim, facing, f);
            for yy in 0..PLAYER_H as i32 {
                for xx in 0..PLAYER_W as i32 {
                    let o = ((yy * PLAYER_W as i32 + xx) * 4 + 3) as usize;
                    if art.pixels[o] == 0 {
                        continue;
                    }
                    for dy in 0..2 {
                        for dx in 0..2 {
                            c.blend(
                                sx as i32 + xx * 2 + dx,
                                sy as i32 + 4 + yy * 2 + dy,
                                [22, 18, 16, 255],
                            );
                        }
                    }
                }
            }
            sx += PLAYER_W as usize * 2 + 2;
        }
        sx += 12;
    }
    y = sy + sil_h + 14;

    // Structural close-up at 8×, including the diagonal hybrids.
    draw_text(&mut c, 16, y, "STRUCTURE CLOSE-UP (8X) - PACK BODY A AND DIAGONALS", 1, MUTED);
    let sy = y + 10;
    let mut x = 16usize;
    let close = [
        (PlayerAnim::Idle, 0usize, Dir8::Down),
        (PlayerAnim::Walk, 2, Dir8::Down),
        (PlayerAnim::Walk, 2, Dir8::Right),
        (PlayerAnim::Walk, 2, Dir8::DownRight),
        (PlayerAnim::Run, 2, Dir8::UpRight),
        (PlayerAnim::Walk, 2, Dir8::DownLeft),
    ];
    for (anim, f, facing) in close {
        let art = player_art::frame(anim, facing, f);
        draw_art(&mut c, &art, x as i32, sy as i32, 8);
        x += PLAYER_W as usize * 8 + 12;
    }
    c
}

fn key_poses() -> Canvas {
    let mut key = Canvas::new(720, 1220, [24, 28, 30, 255]);
    draw_text(&mut key, 12, 10, "WORLD BUILD BODY A KEY POSES 4X - ALL 8 FACINGS", 2, INK);
    let key_poses: [(PlayerAnim, usize); 8] = [
        (PlayerAnim::Idle, 0),
        (PlayerAnim::IdleLook, 0),
        (PlayerAnim::Walk, 0),
        (PlayerAnim::Walk, 2),
        (PlayerAnim::Run, 2),
        (PlayerAnim::JumpTakeoff, 1),
        (PlayerAnim::JumpApex, 0),
        (PlayerAnim::Land, 0),
    ];
    let cell_w = PLAYER_W as usize * 4;
    let cell_h = PLAYER_H as usize * 4;
    for (fi, facing) in Dir8::ALL.iter().enumerate() {
        let y0 = 34 + fi * (cell_h + 18);
        let bg = if fi % 2 == 0 { [86, 128, 88, 255] } else { [196, 164, 108, 255] };
        key.rect(8, y0, 8 * (cell_w + 6) + 8, cell_h + 12, bg);
        for (ci, (anim, f)) in key_poses.iter().enumerate() {
            let art = player_art::frame(*anim, *facing, *f);
            draw_art(&mut key, &art, (8 + ci * (cell_w + 6) + 3) as i32, (y0 + 6) as i32, 4);
        }
    }
    key
}


// ============================================================================
// Depth-based wading / swimming preview (mirrors sync_visuals + the water shader)
// ============================================================================

/// Water-state preview: shows exactly how the runtime draws the explorer at each water
/// depth. Wading sinks the 20×32 cell by cropping the bottom rows with `Sprite.rect`
/// (`wade_submerge_px(depth)`, anchored at the waterline) and paints the hidden rows as
/// a water-tinted silhouette (alpha 150/255) below the waterline; swimming uses the
/// upright Swim/SwimIdle float clips cropped 11 rows below the waterline with the
/// tinted underwater leg slice and the contact shadow hidden. Background = the water
/// palette band for that depth (`depth_water_tint`).
fn water_sheet() -> Canvas {
    use pixel_water_sim::smooth_terrain::swim::{WaterPosture, depth_water_tint};

    const S: usize = 3;
    const CW: usize = 24; // cell includes 2 px side padding
    const CH: usize = 47; // 2 top pad + 32 sprite + up to 11 submerged rows + 2 bottom pad
    let pw = PLAYER_W as usize;
    let ph = PLAYER_H as usize;
    let si = S as i32;
    const LABEL: usize = 150;
    const GAPC: usize = 5;
    struct State {
        label: &'static str,
        depth: f32,
        anim: PlayerAnim,
        frame: usize,
    }
    let states = [
        State { label: "DRY IDLE", depth: 0.0, anim: PlayerAnim::Idle, frame: 0 },
        State { label: "ANKLE 0.10", depth: 0.10, anim: PlayerAnim::Walk, frame: 2 },
        State { label: "KNEE 0.20", depth: 0.20, anim: PlayerAnim::Walk, frame: 1 },
        State { label: "WAIST 0.34", depth: 0.34, anim: PlayerAnim::Walk, frame: 2 },
        State { label: "SWIM IDLE", depth: 0.45, anim: PlayerAnim::SwimIdle, frame: 0 },
        State { label: "SWIM STROKE", depth: 0.60, anim: PlayerAnim::Swim, frame: 0 },
    ];
    let face_labels = ["DOWN", "DN-L", "LEFT", "UP-L", "UP", "UP-R", "RIGHT", "DN-R"];
    let head_h = 26usize;
    let col_w = CW * S;
    let row_h = CH * S + 8;
    let w = LABEL + Dir8::ALL.len() * (col_w + GAPC) + GAPC;
    let h = head_h + 14 + states.len() * row_h + 8;
    let mut c = Canvas::new(w, h, PANEL);
    draw_text(
        &mut c,
        8,
        7,
        "DEPTH-BASED WADING + SWIMMING - 3X (WADE CROP, TINTED SUBMERGED SLICE, NO SHADOW WHILE SWIMMING)",
        1,
        INK,
    );
    for (i, name) in face_labels.iter().enumerate() {
        draw_text(&mut c, LABEL + i * (col_w + GAPC) + 8, head_h, name, 1, MUTED);
    }

    for (ri, st) in states.iter().enumerate() {
        let y0 = head_h + 14 + ri * row_h;
        draw_text(&mut c, 8, y0 + 10, st.label, 2, INK);
        let posture = WaterPosture::from_depth(st.depth);
        let info = if st.depth > 0.02 { format!("D{depth:.2}", depth = st.depth) } else { "LAND".into() };
        draw_text(&mut c, 8, y0 + 26, &info, 1, MUTED);
        let water_bg = depth_water_tint(st.depth);
        let bg = if st.depth > 0.02 {
            [water_bg[0], water_bg[1], water_bg[2], 255]
        } else {
            CELL_GREEN
        };
        let swimming = posture.is_swimming();
        // Wading crops 1..=10 rows by depth; deep-water floating crops `FLOAT_SUBMERGE_PX`
        // (11) rows and draws the legs underneath in the tinted `PlayerSubmergedSprite`.
        let crop_rows = posture.submerge_px(st.depth) as usize;
        for (fi, facing) in Dir8::ALL.iter().enumerate() {
            let x0 = LABEL + fi * (col_w + GAPC);
            c.rect(x0, y0, col_w, CH * S, bg);
            let art = player_art::frame(st.anim, *facing, st.frame);
            // Contact shadow (centre 1 px below the waterline row) - visible unless swimming.
            if !swimming {
                let sh = shadow_frame(0);
                let sx = (CW as i32 - sh.width as i32) / 2;
                let sy = 34 - sh.height as i32 / 2;
                for yy in 0..sh.height as i32 {
                    for xx in 0..sh.width as i32 {
                        let o = ((yy as u32 * sh.width + xx as u32) * 4) as usize;
                        let a = sh.pixels[o + 3];
                        if a == 0 {
                            continue;
                        }
                        let px = [sh.pixels[o], sh.pixels[o + 1], sh.pixels[o + 2], a];
                        for dy in 0..S {
                            for dx in 0..S {
                                c.blend(
                                    x0 as i32 + (sx + xx) * S as i32 + dx as i32,
                                    y0 as i32 + (sy + yy) * S as i32 + dy as i32,
                                    px,
                                );
                            }
                        }
                    }
                }
            }
            if crop_rows > 0 {
                // Water-tinted submerged slice below the waterline (what sync_visuals shows
                // via PlayerSubmergedSprite with the depth-band tint at alpha 150).
                let tint = depth_water_tint(st.depth);
                for row in (ph - crop_rows)..ph {
                    for xx in 0..pw {
                        let o = (row * pw + xx) * 4;
                        let a = art.pixels[o + 3];
                        if a == 0 {
                            continue;
                        }
                        let r = (art.pixels[o] as u32 * tint[0] as u32 / 255) as u8;
                        let g = (art.pixels[o + 1] as u32 * tint[1] as u32 / 255) as u8;
                        let b = (art.pixels[o + 2] as u32 * tint[2] as u32 / 255) as u8;
                        let px = [r, g, b, 150];
                        let cy = 34 + (row - (ph - crop_rows));
                        for dy in 0..S {
                            for dx in 0..S {
                                c.blend(
                                    x0 as i32 + (2 + xx as i32) * si + dx as i32,
                                    y0 as i32 + cy as i32 * si + dy as i32,
                                    px,
                                );
                            }
                        }
                    }
                }
            }
            // Main sprite: wading cells draw rows 0..(32 - crop) anchored at the waterline
            // (cell row 33), exactly like `Sprite.rect` + Anchor::BOTTOM_CENTER in game.
            let rows = if crop_rows > 0 { ph - crop_rows } else { ph };
            let top = if crop_rows > 0 { 2 + crop_rows } else { 2 };
            for row in 0..rows {
                for xx in 0..pw {
                    let o = (row * pw + xx) * 4;
                    if art.pixels[o + 3] == 0 {
                        continue;
                    }
                    let px = [
                        art.pixels[o],
                        art.pixels[o + 1],
                        art.pixels[o + 2],
                        art.pixels[o + 3],
                    ];
                    for dy in 0..S {
                        for dx in 0..S {
                            c.blend(
                                x0 as i32 + (2 + xx as i32) * si + dx as i32,
                                y0 as i32 + (top + row) as i32 * si + dy as i32,
                                px,
                            );
                        }
                    }
                }
            }
        }
    }
    c
}


/// All frames of the two swim clips on water, using the exact runtime crop + tinted
/// submerged slice: rows = 8 facings, columns = SwimIdle 0..3 | Swim 0..5.
fn swim_strip() -> Canvas {
    use pixel_water_sim::smooth_terrain::swim::{FLOAT_SUBMERGE_PX, depth_water_tint};

    const S: usize = 3;
    const CW: usize = 22;
    const CH: usize = 47;
    const LABEL: usize = 96;
    const GAPC: usize = 3;
    let cols = 4 + 1 + 6;
    let col_w = CW * S + GAPC;
    let row_h = CH * S + 4;
    let head = 30usize;
    let w = LABEL + cols * col_w + 4;
    let h = head + Dir8::ALL.len() * row_h + 4;
    let mut c = Canvas::new(w, h, PANEL);
    draw_text(&mut c, 6, 6, "FLOAT FRAMES - 3X (IDLE 0-3 / PADDLE 0-5) - 11-ROW WATERLINE CROP + TINTED LEGS", 1, INK);
    let mut col_x = Vec::with_capacity(cols);
    for i in 0..cols {
        col_x.push(LABEL + i * col_w);
    }
    for (fi, facing) in Dir8::ALL.iter().enumerate() {
        let y0 = head + fi * row_h;
        draw_text(&mut c, 4, y0 + CH * S / 2 - 4, &facing.name().to_ascii_uppercase(), 1, MUTED);
        let mut cells: Vec<(PlayerAnim, usize, usize)> = Vec::new();
        for f in 0..PlayerAnim::SwimIdle.frame_count() {
            cells.push((PlayerAnim::SwimIdle, f, 0));
        }
        cells.push((PlayerAnim::Idle, 0, 1)); // gap column: leave blank
        for f in 0..PlayerAnim::Swim.frame_count() {
            cells.push((PlayerAnim::Swim, f, 2));
        }
        for (ci, &(anim, f, kind)) in cells.iter().enumerate() {
            if kind == 1 {
                continue;
            }
            let x0 = col_x[ci];
            let depth = if anim == PlayerAnim::SwimIdle { 0.45 } else { 0.60 };
            let tint = depth_water_tint(depth);
            let bg = [tint[0], tint[1], tint[2], 255];
            c.rect(x0, y0, CW * S, CH * S, bg);
            let art = player_art::frame(anim, *facing, f);
            let pw = PLAYER_W as usize;
            let ph = PLAYER_H as usize;
            let crop_rows = FLOAT_SUBMERGE_PX as usize;
            // Water-tinted submerged leg slice below the waterline (alpha 150).
            for row in (ph - crop_rows)..ph {
                for x in 0..pw {
                    let o = (row * pw + x) * 4;
                    if art.pixels[o + 3] == 0 {
                        continue;
                    }
                    let r = (art.pixels[o] as u32 * tint[0] as u32 / 255) as u8;
                    let g = (art.pixels[o + 1] as u32 * tint[1] as u32 / 255) as u8;
                    let b = (art.pixels[o + 2] as u32 * tint[2] as u32 / 255) as u8;
                    let px = [r, g, b, 150];
                    let cy = 34 + (row - (ph - crop_rows));
                    for dy in 0..S {
                        for dx in 0..S {
                            c.blend(
                                x0 as i32 + (2 + x as i32) * S as i32 + dx as i32,
                                y0 as i32 + cy as i32 * S as i32 + dy as i32,
                                px,
                            );
                        }
                    }
                }
            }
            // Main sprite above the waterline: rows 0..(32 - crop_rows) anchored at row 33.
            let rows = ph - crop_rows;
            let top = 2 + crop_rows;
            for row in 0..rows {
                for x in 0..pw {
                    let o = (row * pw + x) * 4;
                    if art.pixels[o + 3] == 0 {
                        continue;
                    }
                    let px = [
                        art.pixels[o],
                        art.pixels[o + 1],
                        art.pixels[o + 2],
                        art.pixels[o + 3],
                    ];
                    let cy = top + row;
                    for dy in 0..S {
                        for dx in 0..S {
                            c.blend(
                                x0 as i32 + (2 + x as i32) * S as i32 + dx as i32,
                                y0 as i32 + cy as i32 * S as i32 + dy as i32,
                                px,
                            );
                        }
                    }
                }
            }
        }
    }
    c
}

fn main() -> Result<(), String> {
    let mut out_dir = PathBuf::from("target/terrain_previews");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-dir" => {
                i += 1;
                out_dir = PathBuf::from(args.get(i).ok_or("missing --out-dir value")?);
            }
            "-h" | "--help" => {
                println!("usage: player_sheet [--out-dir <dir>]");
                return Ok(());
            }
            other => return Err(format!("unknown argument {other}")),
        }
        i += 1;
    }
    fs::create_dir_all(&out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    for facing in Dir8::ALL {
        let sheet = facing_sheet(facing);
        let name = format!("player_anim_{}.png", facing.name());
        let path = out_dir.join(name);
        sheet.save(&path)?;
        println!("wrote {} ({}x{})", path.display(), sheet.w, sheet.h);
    }
    let overview = overview_1x();
    let path = out_dir.join("player_animation_sheet_1x.png");
    overview.save(&path)?;
    println!("wrote {} ({}x{})", path.display(), overview.w, overview.h);

    let show = showcase();
    let path = out_dir.join("player_showcase.png");
    show.save(&path)?;
    println!("wrote {} ({}x{})", path.display(), show.w, show.h);

    let key = key_poses();
    let path = out_dir.join("player_key_poses.png");
    key.save(&path)?;
    println!("wrote {} ({}x{})", path.display(), key.w, key.h);

    let water = water_sheet();
    let path = out_dir.join("player_water_sheet.png");
    water.save(&path)?;
    println!("wrote {} ({}x{})", path.display(), water.w, water.h);

    let strip = swim_strip();
    let path = out_dir.join("player_swim_strip.png");
    strip.save(&path)?;
    println!("wrote {} ({}x{})", path.display(), strip.w, strip.h);
    Ok(())
}
