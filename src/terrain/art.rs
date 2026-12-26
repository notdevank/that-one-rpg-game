//! Procedurally painted pixel sprites for terrain props and the explorer player.
//!
//! Pure `std` RGBA painting (no Bevy types) so the static preview tool and the Bevy
//! adapter share exactly the same art. Nothing is loaded from disk: every sprite is a
//! handful of rectangles, blobs and pixel stamps with a 1 px dark outline and a small
//! translucent ground shadow.
//!
//! Sprite placement convention: [`SpriteImage::base_offset_y`] is the number of sprite
//! rows that lie *below* the prop's base line (the ground shadow). The Bevy adapter
//! converts it to a custom [`Anchor`] so the drawn base sits on `PropSpawn::y_px`.
//! The preview tool places sprites with the same convention.

use terrain_engine::{BiomeDef, PropKind, PropPalette, Rgb};

pub type Rgba = [u8; 4];

/// A finished sprite: RGBA rows, top-left origin, fully transparent background.
#[derive(Clone, Debug)]
pub struct SpriteImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Rows of shadow that hang below the base line.
    pub base_offset_y: u32,
}

impl SpriteImage {
    /// Bevy anchor y (normalized from centre) that puts the base line on the transform.
    pub fn anchor_y(&self) -> f32 {
        -0.5 + self.base_offset_y as f32 / self.height as f32
    }
}

/// Explorer facing, also used as the sprite-set index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Facing {
    Down,
    Up,
    Left,
    Right,
}

impl Facing {
    pub const ALL: [Facing; 4] = [Facing::Down, Facing::Up, Facing::Left, Facing::Right];

    pub const fn index(self) -> usize {
        match self {
            Facing::Down => 0,
            Facing::Up => 1,
            Facing::Left => 2,
            Facing::Right => 3,
        }
    }
}

pub fn lighten(c: Rgb, t: f32) -> Rgb {
    [
        (c[0] as f32 + (255.0 - c[0] as f32) * t) as u8,
        (c[1] as f32 + (255.0 - c[1] as f32) * t) as u8,
        (c[2] as f32 + (255.0 - c[2] as f32) * t) as u8,
    ]
}

pub fn darken(c: Rgb, t: f32) -> Rgb {
    [
        (c[0] as f32 * (1.0 - t)) as u8,
        (c[1] as f32 * (1.0 - t)) as u8,
        (c[2] as f32 * (1.0 - t)) as u8,
    ]
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        (a[0] as f32 * (1.0 - t) + b[0] as f32 * t) as u8,
        (a[1] as f32 * (1.0 - t) + b[1] as f32 * t) as u8,
        (a[2] as f32 * (1.0 - t) + b[2] as f32 * t) as u8,
    ]
}

#[inline]
fn hash01(seed: u64, x: i32, y: i32) -> f32 {
    terrain_engine::hash::hash01(seed, x, y)
}

#[inline]
fn hash_u64(seed: u64, x: i32, y: i32, z: i32) -> u64 {
    terrain_engine::hash::hash3(seed, x, y, z)
}

// ============================================================================
// Canvas
// ============================================================================

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<Rgba>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self {
            w: w as i32,
            h: h as i32,
            px: vec![[0, 0, 0, 0]; (w * h) as usize],
        }
    }

    #[inline]
    fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = [c[0], c[1], c[2], 255];
        }
    }

    #[inline]
    fn set_a(&mut self, x: i32, y: i32, c: Rgba) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    #[inline]
    fn opaque(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h && self.px[(y * self.w + x) as usize][3] > 0
    }

    #[inline]
    fn get(&self, x: i32, y: i32) -> Rgba {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize]
        } else {
            [0, 0, 0, 0]
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// 1 px Bresenham line.
    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut x = x0;
        let mut y = y0;
        loop {
            self.set(x, y, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    fn mirror_x(&mut self) {
        for y in 0..self.h {
            for x in 0..self.w / 2 {
                let a = (y * self.w + x) as usize;
                let b = (y * self.w + (self.w - 1 - x)) as usize;
                self.px.swap(a, b);
            }
        }
    }

    /// Add a 1 px outline around every opaque pixel cluster (4-neighbourhood).
    fn outline(&mut self, col: Rgb) {
        let mut marks: Vec<(i32, i32)> = Vec::new();
        for y in 0..self.h {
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
            self.set(x, y, col);
        }
    }

    /// Translucent contact shadow ellipse under a prop (only transparent pixels).
    fn ground_shadow(&mut self, cx: i32, cy: i32, rx: i32, ry: i32) {
        for y in (cy - ry)..=(cy + ry) {
            for x in (cx - rx)..=(cx + rx) {
                if x < 0 || y < 0 || x >= self.w || y >= self.h {
                    continue;
                }
                let dx = (x - cx) as f32 / (rx as f32 + 0.4);
                let dy = (y - cy) as f32 / (ry as f32 + 0.4);
                let d = dx * dx + dy * dy;
                if d <= 1.0 && self.px[(y * self.w + x) as usize][3] == 0 {
                    let a = if d < 0.5 {
                        104
                    } else if d < 0.82 {
                        78
                    } else {
                        46
                    };
                    self.px[(y * self.w + x) as usize] = [12, 18, 28, a];
                }
            }
        }
    }

    fn finish(self, base_offset_y: u32) -> SpriteImage {
        let mut pixels = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            pixels.extend_from_slice(p);
        }
        SpriteImage {
            width: self.w as u32,
            height: self.h as u32,
            pixels,
            base_offset_y,
        }
    }
}

/// Lumpy three-tone foliage / rock blob with top-left light. `y_max` clips the bottom so
/// rocks and bushes sit flat on the ground.
#[allow(clippy::too_many_arguments)]
fn blob(
    c: &mut Canvas,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    seed: u64,
    hi: Rgb,
    mid: Rgb,
    shadow: Rgb,
    y_max: i32,
) {
    let x0 = (cx - rx - 2.5).floor() as i32;
    let x1 = (cx + rx + 2.5).ceil() as i32;
    let y0 = (cy - ry - 2.5).floor() as i32;
    let y1 = ((cy + ry + 2.5).ceil() as i32).min(y_max);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            let d = dx * dx + dy * dy;
            // Jagged leaf-like silhouette: per-pixel lumps, slightly chunky in 2×2 blocks.
            let lump = (hash01(seed, x >> 1, y >> 1) - 0.5) * 0.26
                + (hash01(seed ^ 0x55, x, y) - 0.5) * 0.14;
            if d + lump >= 1.0 {
                continue;
            }
            // Chunky 2×2 grain so tones break into pixel clusters, not smooth gradients.
            let grain = (hash01(seed ^ 0x9E37_79B9, x >> 1, (y >> 1) + 17) - 0.5) * 0.28;
            let bias = 0.30 * (dx + dy) + 0.52 * d + grain;
            let col = if bias < 0.07 {
                hi
            } else if bias < 0.60 {
                mid
            } else {
                shadow
            };
            c.set(x, y, col);
        }
    }
}

/// Chunky highlight / shade clusters restricted to already-opaque pixels (keeps them
/// inside a canopy or rock silhouette).
#[allow(clippy::too_many_arguments)]
fn dapple(
    c: &mut Canvas,
    seed: u64,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    count: i32,
    col: Rgb,
    tw: i32,
    th: i32,
) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for i in 0..count {
        let h = hash_u64(seed, i, 11, 7);
        let x = x0 + (h % (x1 - x0) as u64) as i32;
        let y = y0 + ((h >> 16) % (y1 - y0) as u64) as i32;
        for dy in 0..th {
            for dx in 0..tw {
                let px = x + dx;
                let py = y + dy;
                if c.opaque(px, py) {
                    c.set(px, py, col);
                }
            }
        }
    }
}

/// Small isolated leaf / berry dots inside opaque areas.
fn speckle(c: &mut Canvas, seed: u64, x0: i32, y0: i32, x1: i32, y1: i32, count: i32, col: Rgb) {
    dapple(c, seed, x0, y0, x1, y1, count, col, 1, 1);
}

fn draw_trunk(c: &mut Canvas, x: i32, top: i32, base: i32, w: i32, pal: &PropPalette) {
    for y in top..=base {
        for i in 0..w {
            let mut col = if i == 0 {
                pal.bark_hi
            } else if i >= w - 1 {
                pal.bark_shadow
            } else {
                pal.bark_mid
            };
            let dash = hash01(0xBA2C_0DED, x + i, y / 3);
            if dash < 0.16 && i > 0 && i < w - 1 {
                col = pal.bark_shadow;
            } else if dash > 0.90 && i == 1 {
                col = pal.bark_hi;
            }
            c.set(x + i, y, col);
        }
    }
    // Root flare.
    c.set(x - 1, base, pal.bark_mid);
    c.set(x - 1, base - 1, pal.bark_hi);
    c.set(x + w, base, pal.bark_shadow);
    c.set(x + w, base - 1, pal.bark_shadow);
    c.set(x + 1, base, pal.bark_mid);
}

// ============================================================================
// Trees, bushes, rocks and small plants
// ============================================================================

fn draw_oak(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let tw = if v == 1 { 4 } else { 5 };
    let tx = cx - tw / 2;
    let trunk_top = match v {
        0 => base - 18,
        1 => base - 22,
        _ => base - 16,
    };
    draw_trunk(c, tx, trunk_top, base, tw, pal);
    // Side branches peeking out of the canopy.
    c.set(tx - 1, trunk_top + 3, pal.bark_mid);
    c.set(tx - 2, trunk_top + 2, pal.bark_mid);
    c.set(tx + tw, trunk_top + 4, pal.bark_shadow);
    c.set(tx + tw + 1, trunk_top + 3, pal.bark_shadow);
    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let ty = trunk_top as f32;
    let cf = cx as f32;
    match v {
        0 => {
            blob(c, cf, ty - 4.0, 12.5, 9.5, 0x0A01, lh, lm, ls, base);
            blob(c, cf - 7.0, ty + 1.0, 6.5, 5.5, 0x0A02, lh, lm, ls, base);
            blob(c, cf + 7.0, ty + 1.0, 6.5, 5.5, 0x0A03, lh, lm, ls, base);
            blob(c, cf, ty - 10.0, 7.0, 4.5, 0x0A04, lh, lm, ls, base);
        }
        1 => {
            blob(c, cf, ty - 6.0, 10.0, 10.5, 0x0B01, lh, lm, ls, base);
            blob(c, cf - 5.0, ty - 2.0, 6.0, 5.5, 0x0B02, lh, lm, ls, base);
            blob(c, cf + 5.5, ty - 3.0, 6.0, 5.5, 0x0B03, lh, lm, ls, base);
            blob(c, cf, ty - 14.0, 6.0, 4.5, 0x0B04, lh, lm, ls, base);
        }
        _ => {
            blob(c, cf, ty - 3.0, 14.0, 8.5, 0x0C01, lh, lm, ls, base);
            blob(c, cf - 9.0, ty - 7.0, 6.0, 5.5, 0x0C02, lh, lm, ls, base);
            blob(c, cf + 9.0, ty - 7.5, 6.0, 5.5, 0x0C03, lh, lm, ls, base);
        }
    }
    // Leaf clusters: sunlit clumps on the upper-left, deep pockets bottom-right.
    dapple(
        c,
        0xD0A1 + v as u64,
        cx - 12,
        trunk_top - 20,
        cx + 1,
        trunk_top - 3,
        7,
        lh,
        2,
        2,
    );
    dapple(
        c,
        0xD0A2 + v as u64,
        cx - 1,
        trunk_top - 2,
        cx + 13,
        trunk_top + 6,
        5,
        ls,
        2,
        2,
    );
    speckle(
        c,
        0xD0A3 + v as u64,
        cx - 10,
        trunk_top - 14,
        cx + 8,
        trunk_top + 2,
        5,
        pal.blossom_b,
    );
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, (w / 3).min(13), 1);
}

fn draw_autumn_oak(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let tw = if v == 2 { 5 } else { 4 };
    let tx = cx - tw / 2;
    let trunk_top = match v {
        0 => base - 19,
        1 => base - 23,
        _ => base - 17,
    };
    draw_trunk(c, tx, trunk_top, base, tw, pal);
    // Gnarled bare branches visible between the leaf clusters.
    c.line(tx - 1, trunk_top + 4, tx - 4, trunk_top + 1, pal.bark_mid);
    c.line(tx - 4, trunk_top + 1, tx - 6, trunk_top - 1, pal.bark_mid);
    c.line(
        tx + tw,
        trunk_top + 5,
        tx + tw + 3,
        trunk_top + 2,
        pal.bark_shadow,
    );
    c.line(
        tx + tw + 3,
        trunk_top + 2,
        tx + tw + 5,
        trunk_top + 1,
        pal.bark_shadow,
    );
    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let ty = trunk_top as f32;
    let cf = cx as f32;
    match v {
        0 => {
            blob(c, cf - 6.0, ty - 6.0, 7.5, 6.5, 0x1A01, lh, lm, ls, base);
            blob(c, cf + 6.5, ty - 8.0, 8.0, 7.0, 0x1A02, lh, lm, ls, base);
            blob(c, cf, ty - 15.0, 6.5, 5.0, 0x1A03, lh, lm, ls, base);
            blob(c, cf + 1.0, ty + 1.0, 7.0, 5.0, 0x1A04, lh, lm, ls, base);
        }
        1 => {
            blob(c, cf - 7.0, ty - 9.0, 6.5, 5.5, 0x1B01, lh, lm, ls, base);
            blob(c, cf + 4.0, ty - 12.0, 7.0, 6.5, 0x1B02, lh, lm, ls, base);
            blob(c, cf + 3.0, ty - 3.0, 6.5, 5.0, 0x1B03, lh, lm, ls, base);
            blob(c, cf - 2.0, ty - 18.0, 5.0, 4.0, 0x1B04, lh, lm, ls, base);
        }
        _ => {
            blob(c, cf - 8.0, ty - 5.0, 6.5, 6.5, 0x1C01, lh, lm, ls, base);
            blob(c, cf, ty - 7.0, 8.0, 7.5, 0x1C02, lh, lm, ls, base);
            blob(c, cf + 8.0, ty - 5.5, 6.5, 6.0, 0x1C03, lh, lm, ls, base);
            blob(c, cf + 0.5, ty - 13.5, 6.0, 4.5, 0x1C04, lh, lm, ls, base);
        }
    }
    dapple(
        c,
        0xD1A1 + v as u64,
        cx - 13,
        trunk_top - 22,
        cx + 2,
        trunk_top - 4,
        8,
        lh,
        2,
        2,
    );
    dapple(
        c,
        0xD1A2 + v as u64,
        cx - 3,
        trunk_top - 3,
        cx + 13,
        trunk_top + 4,
        5,
        ls,
        2,
        2,
    );
    speckle(
        c,
        0xD1A3 + v as u64,
        cx - 10,
        trunk_top - 14,
        cx + 10,
        trunk_top + 1,
        5,
        pal.blossom_b,
    );
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, (w / 3).min(14), 1);
}

fn draw_pine(c: &mut Canvas, v: u8, pal: &PropPalette, snow: bool) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let trunk_top = base - 9;
    for y in trunk_top..=base {
        c.set(cx - 2, y, pal.bark_mid);
        c.set(cx - 1, y, pal.bark_hi);
        c.set(cx, y, pal.bark_mid);
        c.set(cx + 1, y, pal.bark_shadow);
        c.set(cx + 2, y, pal.bark_shadow);
    }
    c.set(cx - 3, base, pal.bark_mid);
    c.set(cx + 3, base, pal.bark_shadow);

    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let seed = if snow { 0x5A0A } else { 0x51A0 } + v as u64 * 0x101;
    let tiers = 4;
    let top = if v == 1 { 2 } else { 4 };
    let step = if v == 1 { 6 } else { 7 };
    let max_half = if v == 1 { 11.0 } else { 12.5 };
    for i in 0..tiers {
        let t0 = top + i * step;
        let t1 = t0 + 11 + i;
        let hw = 3.6 + (i as f32) * ((max_half - 3.6) / (tiers - 1) as f32);
        for y in t0..=t1 {
            let prog = (y - t0) as f32 / (t1 - t0) as f32;
            let half = 2.0 + prog * hw;
            let jitter = ((hash01(seed ^ (i as u64 * 17), y, 3) - 0.5) * 1.7).round() as i32;
            let half = (half.round() as i32 + jitter).max(1);
            for dx in -half..=half {
                let bias = dx as f32 / half as f32 + 0.22 * (1.0 - prog) - 0.10;
                let grain = (hash01(seed ^ 0x6E11, (cx + dx) >> 1, y >> 1) - 0.5) * 0.22;
                let b = bias + grain;
                let col = if b < -0.28 {
                    lh
                } else if b < 0.30 {
                    lm
                } else {
                    ls
                };
                c.set(cx + dx, y, col);
            }
        }
        // Jagged hanging branch teeth under the tier.
        let half = (2.0 + hw).ceil() as i32;
        for dx in -half..=half {
            if hash01(seed ^ 0x7EE7, i * 31 + dx, t1) < 0.46 {
                let len = 1 + (hash_u64(seed ^ 0x7EE7, i * 31 + dx, t1, 9) % 2) as i32;
                for k in 1..=len {
                    c.set(cx + dx, t1 + k, if k == len { ls } else { lm });
                }
            }
        }
        if snow {
            // Snow cap on this tier: thick highlight at the top, wavy lower edge.
            let snow_hi = pal.blossom_a;
            let snow_mid = lighten(pal.blossom_b, 0.45);
            let snow_sh = pal.blossom_b;
            for dx in -half..=half {
                let x = cx + dx;
                if !c.opaque(x, t0 + 1) {
                    continue;
                }
                let depth = 2 + ((hash01(seed ^ 0x5A0B, x, i) * 3.2) as i32);
                for k in 0..depth {
                    let y = t0 + k;
                    if !c.opaque(x, y) {
                        continue;
                    }
                    let col = if k == 0 {
                        snow_hi
                    } else if k == depth - 1 {
                        snow_sh
                    } else {
                        snow_mid
                    };
                    c.set(x, y, col);
                }
            }
        }
    }
    // A few chunky needle clusters for texture.
    dapple(
        c,
        seed ^ 0xDA91,
        cx - 10,
        top + 2,
        cx + 2,
        base - 12,
        4,
        if snow { pal.leaf_mid } else { lh },
        2,
        1,
    );
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, 9, 1);
}

fn draw_acacia(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let fork_y = base - 15;
    // Slim leaning trunk.
    for y in fork_y..=base {
        let lean = ((fork_y - y) as f32 * 0.12).round() as i32;
        let x = cx + lean - 1;
        c.set(x, y, pal.bark_hi);
        c.set(x + 1, y, pal.bark_mid);
        c.set(x + 2, y, pal.bark_shadow);
    }
    c.set(cx - 2, base, pal.bark_mid);
    c.set(cx + 2, base, pal.bark_shadow);
    // Forked branches spreading wide under the flat canopy.
    let lx = cx - if v == 1 { 6 } else { 9 };
    let rx = cx + if v == 1 { 6 } else { 9 };
    c.line(cx - 1, fork_y, lx + 2, fork_y - 5, pal.bark_mid);
    c.line(cx - 1, fork_y - 1, lx + 3, fork_y - 5, pal.bark_hi);
    c.line(cx, fork_y, rx - 2, fork_y - 6, pal.bark_shadow);
    c.line(cx, fork_y - 1, rx - 3, fork_y - 6, pal.bark_mid);

    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let cy = (fork_y - 11) as f32;
    let cf = cx as f32;
    if v == 1 {
        blob(c, cf, cy - 2.0, 11.5, 4.2, 0xAC01, lh, lm, ls, base);
        blob(c, cf - 5.0, cy - 4.5, 6.5, 3.2, 0xAC02, lh, lm, ls, base);
        blob(c, cf + 5.5, cy - 4.0, 6.5, 3.4, 0xAC03, lh, lm, ls, base);
        blob(c, cf, cy + 1.5, 13.5, 3.0, 0xAC04, lh, lm, ls, base);
    } else {
        blob(c, cf, cy, 15.5, 4.4, 0xAD01, lh, lm, ls, base);
        blob(c, cf - 8.0, cy - 2.0, 8.5, 3.5, 0xAD02, lh, lm, ls, base);
        blob(c, cf + 8.0, cy - 1.6, 8.5, 3.6, 0xAD03, lh, lm, ls, base);
        blob(c, cf, cy + 2.6, 11.0, 2.8, 0xAD04, lh, lm, ls, base);
    }
    dapple(
        c,
        0xDAC1 + v as u64,
        cx - 14,
        (cy - 8.0) as i32,
        cx + 2,
        (cy - 1.0) as i32,
        7,
        lh,
        2,
        1,
    );
    dapple(
        c,
        0xDAC2 + v as u64,
        cx - 4,
        (cy + 1.0) as i32,
        cx + 14,
        (cy + 5.0) as i32,
        5,
        ls,
        2,
        1,
    );
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, 12, 1);
}

fn draw_jungle_tree(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let tw = 6;
    let tx = cx - tw / 2;
    let trunk_top = base - 30;
    draw_trunk(c, tx, trunk_top, base - 1, tw, pal);
    // Buttress roots.
    for i in 0..3 {
        c.set(tx - 1 - i, base - i, pal.bark_mid);
        c.set(tx - 2 - i, base - i, pal.bark_hi);
        c.set(tx + tw + i, base - i, pal.bark_shadow);
        c.set(tx + tw + 1 + i, base - i, pal.bark_shadow);
    }
    c.rect(tx - 1, base - 1, tw + 2, 1, pal.bark_mid);
    c.set(tx - 1, base - 2, pal.bark_hi);
    // Liana hugging the trunk.
    c.line(tx + 1, trunk_top + 2, tx + 4, trunk_top + 9, pal.leaf_mid);
    c.line(tx + 4, trunk_top + 9, tx + 1, trunk_top + 16, pal.leaf_mid);
    c.set(tx + 4, trunk_top + 9, pal.leaf_hi);

    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let ty = trunk_top as f32;
    let cf = cx as f32;
    match v {
        0 => {
            blob(c, cf, ty - 5.0, 15.5, 9.5, 0x2A01, lh, lm, ls, base);
            blob(c, cf - 10.0, ty + 1.0, 7.0, 6.0, 0x2A02, lh, lm, ls, base);
            blob(c, cf + 10.0, ty + 0.5, 7.0, 6.5, 0x2A03, lh, lm, ls, base);
            blob(c, cf, ty - 12.0, 9.0, 4.5, 0x2A04, lh, lm, ls, base);
        }
        1 => {
            blob(c, cf - 3.0, ty - 7.0, 12.0, 10.0, 0x2B01, lh, lm, ls, base);
            blob(c, cf + 8.0, ty - 2.0, 8.0, 7.0, 0x2B02, lh, lm, ls, base);
            blob(c, cf - 11.0, ty - 1.0, 6.0, 5.5, 0x2B03, lh, lm, ls, base);
            blob(c, cf + 1.0, ty - 15.0, 7.5, 4.0, 0x2B04, lh, lm, ls, base);
        }
        _ => {
            blob(c, cf, ty - 3.0, 14.0, 8.0, 0x2C01, lh, lm, ls, base);
            blob(c, cf - 9.0, ty - 8.0, 7.0, 5.5, 0x2C02, lh, lm, ls, base);
            blob(c, cf + 9.0, ty - 8.5, 6.5, 5.5, 0x2C03, lh, lm, ls, base);
            blob(c, cf, ty - 11.5, 8.0, 4.0, 0x2C04, lh, lm, ls, base);
        }
    }
    dapple(
        c,
        0xD2A1 + v as u64,
        cx - 14,
        trunk_top - 18,
        cx + 3,
        trunk_top - 4,
        8,
        lh,
        2,
        2,
    );
    dapple(
        c,
        0xD2A2 + v as u64,
        cx - 2,
        trunk_top - 2,
        cx + 14,
        trunk_top + 5,
        6,
        ls,
        2,
        2,
    );
    // Hanging vines with little leaves.
    let vines: &[(i32, i32)] = match v {
        0 => &[(-13, 12), (-7, 8), (6, 10), (13, 13)],
        1 => &[(-12, 14), (0, 9), (10, 12)],
        _ => &[(-14, 9), (-5, 13), (5, 8), (14, 11)],
    };
    for &(vx, len) in vines {
        let x = cx + vx;
        for k in 0..len {
            let y = trunk_top + 1 + k;
            let xx = x + ((k / 3) & 1);
            if k % 4 == 3 {
                c.set(xx - 1, y, lh);
                c.set(xx, y, lm);
                c.set(xx + 1, y, ls);
            } else {
                c.set(xx, y, if k % 2 == 0 { lm } else { lh });
            }
        }
    }
    speckle(
        c,
        0xD2A3 + v as u64,
        cx - 12,
        trunk_top - 16,
        cx + 12,
        trunk_top + 2,
        7,
        pal.blossom_a,
    );
    speckle(
        c,
        0xD2A4 + v as u64,
        cx - 8,
        trunk_top - 10,
        cx + 10,
        trunk_top + 2,
        4,
        pal.blossom_b,
    );
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, 13, 1);
}

fn draw_dead_tree(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let m = v & 1;
    // Thick gnarled trunk built from 2–3 px wide segments.
    let (x0, x1, x2, x3) = if m == 0 {
        (cx, cx - 1, cx + 1, cx - 1)
    } else {
        (cx, cx + 1, cx - 1, cx + 2)
    };
    let segs = [(x0, base), (x1, base - 9), (x2, base - 17), (x3, base - 24)];
    for i in 0..segs.len() - 1 {
        let (ax, ay) = segs[i];
        let (bx, by) = segs[i + 1];
        c.line(ax - 1, ay, bx - 1, by, pal.bark_hi);
        c.line(ax, ay, bx, by, pal.bark_mid);
        c.line(ax + 1, ay, bx + 1, by, pal.bark_shadow);
    }
    // Root flare.
    c.line(cx - 3, base, cx - 1, base - 2, pal.bark_mid);
    c.line(cx + 3, base, cx + 1, base - 2, pal.bark_shadow);
    // Bare branches.
    let fork = base - 17;
    let (bl, by) = if m == 0 {
        (cx - 7, base - 26)
    } else {
        (cx - 8, base - 21)
    };
    c.line(x1, fork, bl, by, pal.bark_mid);
    c.line(x1, fork - 1, bl, by - 1, pal.bark_hi);
    c.line(bl, by, bl - 2, by - 5, pal.bark_mid);
    c.line(bl, by, bl + 3, by - 4, pal.bark_shadow);
    let (br, bry) = if m == 0 {
        (cx + 8, base - 28)
    } else {
        (cx + 7, base - 24)
    };
    c.line(x2, base - 20, br, bry, pal.bark_shadow);
    c.line(x2, base - 21, br, bry - 1, pal.bark_mid);
    c.line(br, bry, br + 2, bry - 4, pal.bark_mid);
    c.line(br, bry, br - 3, bry - 3, pal.bark_shadow);
    // A few twigs.
    c.set(bl - 1, by - 3, pal.bark_shadow);
    c.set(br + 1, bry - 2, pal.bark_shadow);
    c.set(x3, base - 27, pal.bark_mid);
    c.set(x3 - 1, base - 29, pal.bark_shadow);
    // Moss / lichen spots.
    speckle(
        c,
        0xDEAD_11 + v as u64,
        cx - 4,
        base - 22,
        cx + 4,
        base - 2,
        3,
        pal.leaf_mid,
    );
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, 8, 1);
}

fn draw_cactus(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let top = base - 18 - (v as i32) * 2;
    // Main column x = cx-3 ..= cx+2 (6 wide), rounded top.
    for y in top..=base {
        let inset = if y == top {
            2
        } else if y == top + 1 {
            1
        } else {
            0
        };
        for i in inset..(6 - inset) {
            let x = cx - 3 + i;
            let col = if i == 0 {
                lh
            } else if i == 1 {
                lh
            } else if i <= 3 {
                lm
            } else {
                ls
            };
            c.set(x, y, col);
        }
    }
    // Ribs (darker vertical lines) and tiny spines on the edges.
    for y in (top + 3)..base {
        c.set(cx, y, if (y & 3) == 0 { ls } else { lm });
        if y % 3 == 0 {
            c.set(cx - 4, y, pal.blossom_b);
            c.set(cx + 3, y + 1, lighten(pal.blossom_b, 0.3));
        }
    }
    // Arms: elbow out then up.
    let arm = |c: &mut Canvas, side: i32, y0: i32, len: i32, up: i32| {
        let x_edge = if side < 0 { cx - 3 } else { cx + 3 };
        for k in 1..=len {
            let x = x_edge + side * k;
            c.set(
                x,
                y0,
                if k == len {
                    if side < 0 { lh } else { ls }
                } else {
                    lm
                },
            );
            c.set(x, y0 + 1, if side < 0 { lm } else { ls });
            if k == len {
                c.set(x, y0 - 1, lm);
            }
        }
        let x = x_edge + side * len;
        for k in 1..=up {
            let y = y0 - k;
            c.set(x, y, if side < 0 { lh } else { ls });
            c.set(x + 1, y, if side < 0 { lm } else { ls });
            c.set(x - 1, y, if side < 0 { lh } else { lm });
        }
        // Rounded arm tip.
        let tip = y0 - up - 1;
        c.set(x, tip, if side < 0 { lh } else { ls });
        c.set(x + 1, tip, lm);
    };
    arm(c, 1, base - 10, 3, 6);
    if v == 1 {
        arm(c, -1, base - 7, 3, 5);
    }
    // Blossom on top.
    let flower = pal.blossom_a;
    c.set(cx - 2, top - 1, flower);
    c.set(cx - 1, top - 1, pal.blossom_b);
    c.set(cx, top - 1, flower);
    c.set(cx - 1, top - 2, flower);
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, 6, 1);
}

fn draw_rock(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let (rh, rm, rs) = (pal.rock_hi, pal.rock_mid, pal.rock_shadow);
    match v {
        0 => {
            blob(
                c,
                11.0,
                base as f32 - 4.5,
                8.0,
                5.2,
                0x3001,
                rh,
                rm,
                rs,
                base,
            );
            dapple(c, 0x3002, cx - 7, base - 9, cx, base - 4, 3, rh, 2, 1);
        }
        1 => {
            blob(
                c,
                8.5,
                base as f32 - 3.8,
                5.5,
                4.2,
                0x3101,
                rh,
                rm,
                rs,
                base,
            );
            blob(
                c,
                16.0,
                base as f32 - 2.6,
                4.0,
                2.9,
                0x3102,
                rh,
                rm,
                rs,
                base,
            );
            speckle(c, 0x3103, cx - 5, base - 7, cx + 3, base - 2, 3, rm);
        }
        _ => {
            blob(
                c,
                11.0,
                base as f32 - 5.0,
                7.0,
                6.0,
                0x3201,
                rh,
                rm,
                rs,
                base,
            );
            dapple(
                c,
                0x3202,
                cx - 6,
                base - 10,
                cx + 2,
                base - 7,
                4,
                pal.leaf_mid,
                2,
                1,
            );
            speckle(
                c,
                0x3203,
                cx - 4,
                base - 5,
                cx + 4,
                base - 1,
                3,
                pal.leaf_hi,
            );
        }
    }
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, 8, 1);
}

fn draw_bush(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let cx = w / 2;
    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    match v {
        0 => {
            blob(
                c,
                8.5,
                base as f32 - 5.0,
                6.0,
                5.0,
                0x4001,
                lh,
                lm,
                ls,
                base,
            );
            blob(
                c,
                15.0,
                base as f32 - 4.5,
                6.0,
                5.3,
                0x4002,
                lh,
                lm,
                ls,
                base,
            );
            blob(
                c,
                11.5,
                base as f32 - 7.5,
                5.0,
                3.8,
                0x4003,
                lh,
                lm,
                ls,
                base,
            );
        }
        1 => {
            blob(
                c,
                8.5,
                base as f32 - 5.0,
                6.0,
                5.0,
                0x4101,
                lh,
                lm,
                ls,
                base,
            );
            blob(
                c,
                15.0,
                base as f32 - 4.5,
                6.0,
                5.3,
                0x4102,
                lh,
                lm,
                ls,
                base,
            );
            blob(
                c,
                11.5,
                base as f32 - 7.5,
                5.0,
                3.8,
                0x4103,
                lh,
                lm,
                ls,
                base,
            );
        }
        _ => {
            blob(
                c,
                7.0,
                base as f32 - 3.6,
                5.5,
                4.0,
                0x4201,
                lh,
                lm,
                ls,
                base,
            );
            blob(
                c,
                13.0,
                base as f32 - 4.0,
                6.5,
                4.5,
                0x4202,
                lh,
                lm,
                ls,
                base,
            );
            blob(
                c,
                18.0,
                base as f32 - 3.2,
                4.5,
                3.4,
                0x4203,
                lh,
                lm,
                ls,
                base,
            );
        }
    }
    dapple(
        c,
        0x4401 + v as u64,
        cx - 9,
        base - 12,
        cx + 1,
        base - 6,
        5,
        lh,
        2,
        1,
    );
    dapple(
        c,
        0x4402 + v as u64,
        cx - 2,
        base - 5,
        cx + 10,
        base - 1,
        4,
        ls,
        2,
        1,
    );
    if v == 1 {
        speckle(
            c,
            0x4403,
            cx - 7,
            base - 10,
            cx + 8,
            base - 3,
            6,
            pal.blossom_b,
        );
        speckle(
            c,
            0x4404,
            cx - 7,
            base - 10,
            cx + 8,
            base - 3,
            3,
            pal.blossom_a,
        );
    }
    c.outline(pal.outline);
    c.ground_shadow(cx, base + 1, 9, 1);
}

fn draw_flower_clump(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let _ = w;
    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let (a, b) = if v % 3 == 0 {
        (pal.blossom_a, pal.blossom_b)
    } else if v % 3 == 1 {
        (pal.blossom_b, pal.blossom_a)
    } else {
        (pal.blossom_a, lighten(pal.blossom_b, 0.2))
    };
    // Base leaves.
    for x in 2..=11 {
        c.set(x, base, if x % 3 == 0 { lh } else { ls });
    }
    c.set(4, base - 1, lm);
    c.set(8, base - 1, lm);
    c.set(10, base - 1, ls);
    // Stems with leaves and flower heads.
    let stems: [(i32, i32, bool); 4] = [(3, 4, true), (6, 6, v != 1), (9, 5, true), (11, 3, false)];
    for (sx, len, bloom) in stems {
        let x = sx;
        for k in 0..len {
            c.set(x, base - 1 - k, if k >= len - 2 { lh } else { lm });
        }
        let ty = base - 1 - len;
        if bloom {
            c.set(x - 1, ty, a);
            c.set(x + 1, ty, a);
            c.set(x, ty - 1, a);
            c.set(x, ty, b);
        } else {
            c.set(x, ty, lh);
        }
        // Small side leaf.
        let ly = base - 2 - (len / 2);
        c.set(x + 1, ly, lh);
        c.set(x + 2, ly - 1, lm);
    }
    c.outline(pal.outline);
    c.ground_shadow(6, base + 1, 5, 1);
}

fn draw_grass_tuft(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let _ = w;
    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    let tips = lighten(pal.leaf_hi, 0.25);
    // Seven blades with different heights and a lean.
    let blades: [(i32, i32, i32); 7] = match v % 3 {
        0 => [
            (1, 3, 0),
            (2, 6, -1),
            (4, 5, 1),
            (6, 8, 0),
            (8, 5, -1),
            (9, 4, 1),
            (10, 3, 0),
        ],
        1 => [
            (1, 5, -1),
            (3, 7, 1),
            (5, 4, 0),
            (6, 8, -1),
            (8, 6, 1),
            (9, 5, 0),
            (10, 4, 1),
        ],
        _ => [
            (2, 4, 1),
            (3, 7, -1),
            (5, 6, 0),
            (7, 4, 1),
            (8, 7, -1),
            (10, 3, 1),
            (9, 2, 0),
        ],
    };
    for (x, len, lean) in blades {
        for k in 0..len {
            let y = base - k;
            let xx = if k >= len - 2 { x + lean } else { x };
            let col = if k == len - 1 {
                tips
            } else if k >= len - 3 {
                lh
            } else if k >= 1 {
                lm
            } else {
                ls
            };
            c.set(xx, y, col);
        }
    }
    c.set(5, base, ls);
    c.set(7, base, ls);
    c.outline(pal.outline);
    c.ground_shadow(6, base + 1, 4, 1);
}

fn draw_reeds(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let _ = w;
    let (lh, lm, ls) = (pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow);
    // Base leaves: low arching blades.
    c.line(2, base, 0, base - 3, ls);
    c.line(3, base, 5, base - 5, lm);
    c.line(7, base, 4, base - 6, ls);
    c.line(8, base, 11, base - 5, lm);
    c.line(11, base, 13, base - 4, ls);
    // Tall stems.
    let stems: [(i32, i32, bool); 5] = match v % 2 {
        0 => [
            (2, 13, false),
            (4, 19, true),
            (6, 15, false),
            (9, 20, true),
            (11, 12, false),
        ],
        _ => [
            (2, 17, true),
            (4, 12, false),
            (7, 20, true),
            (9, 16, false),
            (11, 15, true),
        ],
    };
    for (sx, len, head) in stems {
        let top = base - len;
        for k in 0..len {
            let x = sx
                + if k > 4 && (k / 4) % 2 == 0 {
                    0
                } else if k > 4 {
                    0
                } else {
                    0
                };
            c.set(x, base - k, if k > len - 4 { lh } else { lm });
        }
        // Leaning little leaf.
        c.set(sx + 1, base - len / 2, lh);
        c.set(sx + 2, base - len / 2 - 1, lm);
        if head {
            // Cattail head: 2 px wide, 4 px tall.
            for k in 0..4 {
                c.set(sx, top + k, pal.bark_mid);
                c.set(
                    sx + 1,
                    top + k,
                    if k == 0 { pal.bark_hi } else { pal.bark_shadow },
                );
            }
            c.set(sx, top + 4, lm);
        } else {
            c.set(sx, top - 1, lh);
        }
    }
    c.outline(pal.outline);
    c.ground_shadow(7, base + 1, 5, 1);
}

fn draw_glowcap(c: &mut Canvas, v: u8, pal: &PropPalette) {
    let (w, h) = (c.w, c.h);
    let base = h - 3;
    let _ = w;
    let cap_hi = lighten(pal.blossom_a, 0.35);
    let cap = pal.blossom_a;
    let cap_sh = mix(pal.blossom_a, pal.blossom_b, 0.45);
    let stem = pal.bark_hi;
    let stem_sh = pal.bark_mid;
    // Mushroom helper: stem x, base y, stem height, cap half width, glow dots.
    let shroom = |c: &mut Canvas, x: i32, by: i32, height: i32, half: i32| {
        let top = by - height;
        for k in 0..height {
            c.set(x, top + k, stem);
            if height >= 4 {
                c.set(x + 1, top + k, stem_sh);
            }
        }
        // Cap dome.
        c.set(x - half + 1, top, cap_sh);
        for dx in (-half + 1)..=half {
            c.set(x + dx, top, if dx <= 0 { cap } else { cap_sh });
        }
        for dx in -half..=half {
            c.set(
                x + dx + if half > 2 { 0 } else { 0 },
                top - 1,
                if dx <= 0 { cap_hi } else { cap },
            );
        }
        for dx in (-half + 1)..=(half - 1) {
            c.set(x + dx, top - 2, if dx <= 0 { cap_hi } else { cap });
        }
        c.set(x - half, top, cap_sh);
        c.set(x + half, top, cap_sh);
        // Bright spots on the cap.
        c.set(x - half / 2, top - 1, pal.blossom_b);
        c.set(x + half / 2, top - 2, pal.blossom_b);
    };
    if v % 2 == 0 {
        shroom(c, 5, base, 5, 3);
        shroom(c, 11, base, 4, 2);
        shroom(c, 8, base, 3, 2);
    } else {
        shroom(c, 8, base, 6, 3);
        shroom(c, 3, base, 3, 2);
    }
    c.outline(pal.outline);
    // Faint glow pixels around the caps (drawn after the outline).
    let glow_h = hash_u64(0x6100 + v as u64, 1, 2, 3);
    let spots: &[(i32, i32)] = if v % 2 == 0 {
        &[
            (1, base - 7),
            (14, base - 6),
            (9, base - 10),
            (2, base - 4),
            (13, base - 3),
        ]
    } else {
        &[
            (3, base - 9),
            (13, base - 8),
            (7, base - 11),
            (15, base - 5),
            (1, base - 4),
        ]
    };
    for (i, &(x, y)) in spots.iter().enumerate() {
        let _ = glow_h;
        let _ = i;
        if !c.opaque(x, y) {
            c.set_a(x, y, [cap[0], cap[1], cap[2], 110]);
        }
    }
    c.ground_shadow(8, base + 1, 6, 1);
}

/// Paint one prop variant using the biome's prop palette.
pub fn prop_sprite(kind: PropKind, variant: u8, def: &BiomeDef) -> SpriteImage {
    let pal = &def.prop_palette;
    let (w, h) = match kind {
        PropKind::Oak => (34, 42),
        PropKind::AutumnOak => (36, 42),
        PropKind::Pine | PropKind::SnowPine => (28, 48),
        PropKind::Acacia => (42, 40),
        PropKind::JungleTree => (38, 52),
        PropKind::DeadTree => (28, 38),
        PropKind::Cactus => (18, 30),
        PropKind::Rock => (22, 16),
        PropKind::Bush => (24, 16),
        PropKind::FlowerClump => (14, 12),
        PropKind::GrassTuft => (12, 10),
        PropKind::Reeds => (14, 26),
        PropKind::Glowcap => (16, 12),
    };
    let v = variant % kind.variant_count().max(1);
    let mut c = Canvas::new(w, h);
    match kind {
        PropKind::Oak => draw_oak(&mut c, v, pal),
        PropKind::AutumnOak => draw_autumn_oak(&mut c, v, pal),
        PropKind::Pine => draw_pine(&mut c, v, pal, false),
        PropKind::SnowPine => draw_pine(&mut c, v, pal, true),
        PropKind::Acacia => draw_acacia(&mut c, v, pal),
        PropKind::JungleTree => draw_jungle_tree(&mut c, v, pal),
        PropKind::DeadTree => draw_dead_tree(&mut c, v, pal),
        PropKind::Cactus => draw_cactus(&mut c, v, pal),
        PropKind::Rock => draw_rock(&mut c, v, pal),
        PropKind::Bush => draw_bush(&mut c, v, pal),
        PropKind::FlowerClump => draw_flower_clump(&mut c, v, pal),
        PropKind::GrassTuft => draw_grass_tuft(&mut c, v, pal),
        PropKind::Reeds => draw_reeds(&mut c, v, pal),
        PropKind::Glowcap => draw_glowcap(&mut c, v, pal),
    }
    c.finish(2)
}

// ============================================================================
// Explorer player (20×28, same scale and colours as the water-scene explorer)
// ============================================================================

const P_OUTLINE: Rgb = [24, 28, 38];
const P_HOOD_HI: Rgb = [110, 192, 108];
const P_HOOD_MID: Rgb = [66, 140, 86];
const P_HOOD_DARK: Rgb = [38, 92, 62];
const P_HOOD_BACK: Rgb = [52, 116, 78];
const P_SKIN: Rgb = [242, 202, 166];
const P_SKIN_SHAD: Rgb = [202, 156, 124];
const P_HAIR: Rgb = [128, 80, 48];
const P_HAIR_HI: Rgb = [164, 108, 64];
const P_EYE: Rgb = [32, 32, 46];
const P_TUNIC: Rgb = [232, 180, 96];
const P_TUNIC_HI: Rgb = [246, 210, 132];
const P_TUNIC_SHAD: Rgb = [186, 132, 66];
const P_SATCHEL: Rgb = [132, 82, 48];
const P_SATCHEL_HI: Rgb = [170, 112, 64];
const P_TROUSER: Rgb = [84, 86, 108];
const P_TROUSER_HI: Rgb = [112, 116, 140];
const P_TROUSER_SHAD: Rgb = [58, 60, 82];
const P_BOOT_HI: Rgb = [122, 82, 54];
const P_BOOT: Rgb = [84, 54, 36];

/// One explorer frame, 20×28, 1 px outline, directional facing, 2-frame walk bob.
pub fn player_frame(facing: Facing, frame: u8) -> SpriteImage {
    let mut c = Canvas::new(20, 28);
    let f = (frame & 1) as i32;
    match facing {
        Facing::Down => draw_player_down(&mut c, f),
        Facing::Up => draw_player_up(&mut c, f),
        Facing::Left => draw_player_left(&mut c, f),
        Facing::Right => {
            draw_player_left(&mut c, f);
            c.mirror_x();
        }
    }
    c.outline(P_OUTLINE);
    c.finish(0)
}

/// Soft contact shadow that stays on the ground while the player hops.
pub fn player_shadow() -> SpriteImage {
    let mut c = Canvas::new(14, 5);
    for y in 0..5 {
        for x in 0..14 {
            let dx = (x as f32 + 0.5 - 7.0) / 6.6;
            let dy = (y as f32 + 0.5 - 2.5) / 2.1;
            let d = dx * dx + dy * dy;
            if d <= 1.0 {
                let a = if d < 0.45 {
                    104
                } else if d < 0.82 {
                    76
                } else {
                    44
                };
                c.set_a(x, y, [12, 18, 28, a]);
            }
        }
    }
    c.finish(0)
}

fn draw_leg(c: &mut Canvas, x: i32, top: i32, bottom: i32) {
    for y in top..=(bottom - 4) {
        c.set(x, y, P_TROUSER_HI);
        c.set(x + 1, y, P_TROUSER);
        c.set(x + 2, y, P_TROUSER_SHAD);
    }
    for y in (bottom - 3)..=bottom {
        c.set(x - 1, y, P_BOOT_HI);
        c.set(x, y, if y < bottom { P_BOOT_HI } else { P_BOOT });
        c.set(x + 1, y, P_BOOT);
        c.set(x + 2, y, P_BOOT);
    }
}

fn draw_torso_front(c: &mut Canvas, dy: i32, strap: bool) {
    let y = |v: i32| v + dy;
    for yy in 11..=18 {
        c.set(6, y(yy), P_TUNIC_HI);
        for x in 7..=11 {
            c.set(x, y(yy), P_TUNIC);
        }
        c.set(12, y(yy), P_TUNIC_SHAD);
        c.set(13, y(yy), P_TUNIC_SHAD);
    }
    // Hem shadow.
    for x in 6..=13 {
        c.set(x, y(18), P_TUNIC_SHAD);
    }
    // Belt.
    for x in 6..=13 {
        c.set(x, y(16), if x == 6 { P_SATCHEL_HI } else { P_SATCHEL });
        c.set(
            x,
            y(17),
            if x == 6 {
                P_SATCHEL
            } else {
                darken(P_SATCHEL, 0.22)
            },
        );
    }
    // Arms: sleeves + hands.
    for yy in 12..=15 {
        c.set(4, y(yy), P_TUNIC_HI);
        c.set(5, y(yy), P_TUNIC);
        c.set(14, y(yy), P_TUNIC_SHAD);
        c.set(15, y(yy), P_TUNIC_SHAD);
    }
    for yy in 16..=17 {
        c.set(4, y(yy), P_SKIN);
        c.set(5, y(yy), P_SKIN_SHAD);
        c.set(14, y(yy), P_SKIN_SHAD);
        c.set(15, y(yy), P_SKIN_SHAD);
    }
    if strap {
        // Diagonal satchel strap + pouch on the right hip (front view).
        for i in 0..5i32 {
            let x = 7 + i;
            let yy = 11 + i;
            c.set(x, y(yy), P_SATCHEL_HI);
            if yy + 1 <= 18 {
                c.set(x, y(yy + 1), P_SATCHEL);
            }
        }
        for yy in 14..=17 {
            for x in 12..=14 {
                c.set(x, y(yy), if yy == 14 { P_SATCHEL_HI } else { P_SATCHEL });
            }
        }
        c.set(13, y(16), P_SATCHEL_HI);
    } else {
        // Back view: mirrored strap + pouch on the left hip.
        for i in 0..5i32 {
            let x = 12 - i;
            let yy = 11 + i;
            c.set(x, y(yy), P_SATCHEL_HI);
            if yy + 1 <= 18 {
                c.set(x, y(yy + 1), P_SATCHEL);
            }
        }
        for yy in 14..=17 {
            for x in 5..=7 {
                c.set(x, y(yy), if yy == 14 { P_SATCHEL_HI } else { P_SATCHEL });
            }
        }
        c.set(6, y(16), P_SATCHEL_HI);
    }
}

fn draw_torso_side(c: &mut Canvas, dy: i32, frame: i32) {
    let y = |v: i32| v + dy;
    for yy in 11..=18 {
        c.set(6, y(yy), P_TUNIC_HI);
        c.set(7, y(yy), P_TUNIC_HI);
        for x in 8..=10 {
            c.set(x, y(yy), P_TUNIC);
        }
        for x in 11..=13 {
            c.set(x, y(yy), P_TUNIC_SHAD);
        }
    }
    for x in 6..=13 {
        c.set(x, y(18), P_TUNIC_SHAD);
    }
    // Belt.
    for x in 6..=13 {
        c.set(x, y(16), if x <= 8 { P_SATCHEL_HI } else { P_SATCHEL });
        c.set(
            x,
            y(17),
            if x <= 8 {
                P_SATCHEL
            } else {
                darken(P_SATCHEL, 0.22)
            },
        );
    }
    // Back arm.
    for yy in 12..=15 {
        c.set(14, y(yy), P_TUNIC_SHAD);
        c.set(15, y(yy), P_TUNIC_SHAD);
    }
    for yy in 16..=17 {
        c.set(14, y(yy), P_SKIN_SHAD);
        c.set(15, y(yy), P_SKIN_SHAD);
    }
    // Satchel pouch at the back hip.
    for yy in 13..=15 {
        for x in 13..=15 {
            c.set(x, y(yy), if yy == 13 { P_SATCHEL_HI } else { P_SATCHEL });
        }
    }
    // Front arm swings forward/back with the stride.
    if frame == 0 {
        for yy in 12..=16 {
            c.set(8, y(yy), P_TUNIC_HI);
            c.set(9, y(yy), P_TUNIC);
        }
        c.set(8, y(17), P_SKIN);
        c.set(9, y(17), P_SKIN_SHAD);
    } else {
        for yy in 11..=15 {
            c.set(6, y(yy), P_TUNIC_HI);
            c.set(7, y(yy), P_TUNIC);
        }
        c.set(6, y(16), P_SKIN);
        c.set(7, y(16), P_SKIN_SHAD);
    }
}

fn draw_player_down(c: &mut Canvas, frame: i32) {
    let dy = -frame;
    // Legs first (torso overlaps the hips).
    if frame == 0 {
        draw_leg(c, 7, 19, 26);
        draw_leg(c, 11, 19, 26);
    } else {
        draw_leg(c, 7, 18, 25);
        draw_leg(c, 11, 18, 26);
    }
    draw_torso_front(c, dy, true);
    head_front(c, dy);
}

fn draw_player_up(c: &mut Canvas, frame: i32) {
    let dy = -frame;
    if frame == 0 {
        draw_leg(c, 7, 19, 26);
        draw_leg(c, 11, 19, 26);
    } else {
        draw_leg(c, 11, 18, 25);
        draw_leg(c, 7, 18, 26);
    }
    draw_torso_front(c, dy, false);
    let y = |v: i32| v + dy;
    // Back of the hood.
    c.rect(8, y(2), 4, 1, P_HOOD_HI);
    c.rect(7, y(3), 5, 1, P_HOOD_HI);
    c.set(12, y(3), P_HOOD_MID);
    c.set(6, y(4), P_HOOD_MID);
    c.rect(7, y(4), 4, 1, P_HOOD_HI);
    c.set(11, y(4), P_HOOD_MID);
    c.set(12, y(4), P_HOOD_MID);
    c.set(13, y(4), P_HOOD_DARK);
    for yy in 5..=9 {
        c.set(6, y(yy), P_HOOD_MID);
        c.set(13, y(yy), P_HOOD_DARK);
    }
    // Hood interior: rounded back with a center seam and shaded lower half.
    for yy in 5..=6 {
        for x in 7..=12 {
            let col = if x == 9 || x == 10 {
                P_HOOD_HI
            } else if x <= 8 {
                P_HOOD_MID
            } else {
                P_HOOD_MID
            };
            c.set(x, y(yy), col);
        }
    }
    for yy in 7..=8 {
        for x in 7..=12 {
            c.set(x, y(yy), if x >= 11 { P_HOOD_BACK } else { P_HOOD_MID });
        }
        c.set(9, y(yy), P_HOOD_HI);
    }
    for x in 8..=11 {
        c.set(x, y(9), P_HOOD_DARK);
    }
    c.set(7, y(9), P_HOOD_DARK);
    c.set(12, y(9), P_HOOD_DARK);
    // Collar.
    c.rect(8, y(10), 4, 1, P_HOOD_MID);
    c.set(7, y(10), P_HOOD_DARK);
    c.set(12, y(10), P_HOOD_DARK);
}

fn head_front(c: &mut Canvas, dy: i32) {
    let y = |v: i32| v + dy;
    // Hood shell.
    c.rect(8, y(2), 4, 1, P_HOOD_HI);
    c.rect(7, y(3), 5, 1, P_HOOD_HI);
    c.set(12, y(3), P_HOOD_MID);
    c.set(6, y(4), P_HOOD_MID);
    c.rect(7, y(4), 4, 1, P_HOOD_HI);
    c.set(11, y(4), P_HOOD_MID);
    c.set(12, y(4), P_HOOD_MID);
    c.set(13, y(4), P_HOOD_DARK);
    for yy in 5..=8 {
        c.set(6, y(yy), P_HOOD_MID);
        c.set(13, y(yy), P_HOOD_DARK);
    }
    c.set(6, y(9), P_HOOD_DARK);
    c.set(13, y(9), P_HOOD_DARK);
    // Hair fringe.
    c.rect(7, y(5), 6, 1, P_HAIR);
    c.set(8, y(5), P_HAIR_HI);
    c.set(11, y(5), P_HAIR);
    // Face.
    c.set(7, y(6), P_HAIR);
    c.rect(8, y(6), 4, 1, P_SKIN);
    c.set(12, y(6), P_SKIN_SHAD);
    c.set(7, y(7), P_SKIN_SHAD);
    c.set(8, y(7), P_EYE);
    c.set(9, y(7), P_SKIN);
    c.set(10, y(7), P_SKIN);
    c.set(11, y(7), P_EYE);
    c.set(12, y(7), P_SKIN_SHAD);
    c.set(7, y(8), P_SKIN_SHAD);
    c.rect(8, y(8), 4, 1, P_SKIN);
    c.set(12, y(8), P_SKIN_SHAD);
    // Chin.
    c.set(8, y(9), P_SKIN_SHAD);
    c.set(9, y(9), P_SKIN);
    c.set(10, y(9), P_SKIN);
    c.set(11, y(9), P_SKIN_SHAD);
    // Collar.
    c.rect(8, y(10), 4, 1, P_HOOD_MID);
    c.set(7, y(10), P_HOOD_DARK);
    c.set(12, y(10), P_HOOD_DARK);
}

fn draw_player_left(c: &mut Canvas, frame: i32) {
    let dy = -frame;
    // Back leg first, then the front leg over it.
    if frame == 0 {
        draw_leg(c, 10, 19, 26);
        draw_leg(c, 7, 19, 26);
    } else {
        draw_leg(c, 11, 18, 25);
        draw_leg(c, 6, 18, 26);
    }
    draw_torso_side(c, dy, frame);
    let y = |v: i32| v + dy;
    // Hood shell + back.
    c.rect(8, y(2), 4, 1, P_HOOD_HI);
    c.rect(7, y(3), 5, 1, P_HOOD_HI);
    c.set(12, y(3), P_HOOD_MID);
    c.set(6, y(4), P_HOOD_MID);
    c.rect(7, y(4), 4, 1, P_HOOD_HI);
    c.set(11, y(4), P_HOOD_MID);
    c.set(12, y(4), P_HOOD_MID);
    c.set(13, y(4), P_HOOD_DARK);
    for yy in 5..=9 {
        c.set(12, y(yy), P_HOOD_MID);
        c.set(13, y(yy), P_HOOD_DARK);
    }
    // Hair fringe over the brow.
    c.set(6, y(5), P_HOOD_MID);
    c.rect(7, y(5), 4, 1, P_HAIR);
    c.set(11, y(5), P_HOOD_MID);
    c.set(7, y(5), P_HAIR_HI);
    // Face in profile (facing left).
    c.set(6, y(6), P_SKIN);
    c.set(7, y(6), P_SKIN);
    c.set(8, y(6), P_SKIN_SHAD);
    c.set(9, y(6), P_SKIN_SHAD);
    c.set(10, y(6), P_HOOD_MID);
    c.set(11, y(6), P_HOOD_MID);
    c.set(5, y(7), P_SKIN_SHAD);
    c.set(6, y(7), P_SKIN);
    c.set(7, y(7), P_EYE);
    c.set(8, y(7), P_SKIN);
    c.set(9, y(7), P_SKIN_SHAD);
    c.set(10, y(7), P_HOOD_MID);
    c.set(11, y(7), P_HOOD_MID);
    c.set(6, y(8), P_SKIN);
    c.set(7, y(8), P_SKIN_SHAD);
    c.set(8, y(8), P_SKIN_SHAD);
    c.set(9, y(8), P_HOOD_MID);
    c.set(10, y(8), P_HOOD_MID);
    c.set(11, y(8), P_HOOD_MID);
    c.set(7, y(9), P_SKIN_SHAD);
    c.set(8, y(9), P_SKIN_SHAD);
    c.set(9, y(9), P_HOOD_MID);
    c.set(10, y(9), P_HOOD_MID);
    c.set(11, y(9), P_HOOD_MID);
    // Collar.
    c.rect(8, y(10), 4, 1, P_HOOD_MID);
    c.set(7, y(10), P_HOOD_DARK);
    c.set(12, y(10), P_HOOD_DARK);
}
