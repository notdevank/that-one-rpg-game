//! Pixel sprites for terrain props and the explorer player.
//!
//! Pure `std` + `image` RGBA composition (no Bevy types) so the static preview tool and
//! the Bevy adapter share exactly the same art. Scatter props are cut from the embedded
//! Pixel Crawler Free Pack sheets (Anokolisa, see `assets/Pixel Crawler - Free Pack/`) at
//! native 1× scale and recomposed per biome; the explorer and the cactus fallback are
//! painted in code in the pack's warm-umber outline / faceted-plane style. Nothing is
//! read from disk at runtime: the pack PNGs are embedded with `include_bytes!`.
//!
//! Sprite placement convention: [`SpriteImage::base_offset_y`] is the number of sprite
//! rows that lie *below* the prop's base line (the ground shadow). The Bevy adapter
//! converts it to a custom [`Anchor`] so the drawn base sits on `PropSpawn::y_px`.
//! The preview tool places sprites with the same convention.

use terrain_engine::{Biome, BiomeDef, PropKind, PropPalette, Rgb};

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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    #[allow(dead_code)]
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

// ============================================================================
// Pixel Crawler Free Pack sprite sources (Anokolisa)
// ============================================================================
//
// Scatter props are cut from the embedded Pixel Crawler Free Pack sheets at
// native 1× scale (no upscaling): trees from `Trees/Model_0x/Size_0x.png`,
// undergrowth / flowers / reeds / mushrooms from `Vegetation.png`, boulders and
// pebbles from `Rocks.png`. Sheets are decoded once with the `image` crate and
// cached. A prop is composed on a small RGBA buffer (pack pixels are copied with
// their authored alpha), optionally trimmed, flipped, snow-dusted or decorated,
// then anchored: the bottom content row is the base line and `base_offset_y`
// soft-shadow rows hang below it.

const PACK_VEG: usize = 0;
const PACK_ROCKS: usize = 1;
const PACK_M01_S04: usize = 2;
const PACK_M01_S05: usize = 3;
const PACK_M02_S05: usize = 5;

struct PackSheet {
    w: i32,
    h: i32,
    px: Vec<Rgba>,
}

impl PackSheet {
    fn decode(bytes: &[u8]) -> PackSheet {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .expect("embedded Pixel Crawler PNG must decode")
            .to_rgba8();
        let (w, h) = (img.width() as i32, img.height() as i32);
        PackSheet {
            w,
            h,
            px: img
                .into_raw()
                .chunks_exact(4)
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect(),
        }
    }

    fn get(&self, x: i32, y: i32) -> Rgba {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            [0, 0, 0, 0]
        } else {
            self.px[(y * self.w + x) as usize]
        }
    }
}

fn sheet_veg() -> &'static PackSheet {
    static S: std::sync::OnceLock<PackSheet> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        PackSheet::decode(include_bytes!(
            "../../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Vegetation.png"
        ))
    })
}

fn sheet_rocks() -> &'static PackSheet {
    static S: std::sync::OnceLock<PackSheet> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        PackSheet::decode(include_bytes!(
            "../../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Rocks.png"
        ))
    })
}

fn sheet_m01_s04() -> &'static PackSheet {
    static S: std::sync::OnceLock<PackSheet> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        PackSheet::decode(include_bytes!(
            "../../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Trees/Model_01/Size_04.png"
        ))
    })
}

fn sheet_m01_s05() -> &'static PackSheet {
    static S: std::sync::OnceLock<PackSheet> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        PackSheet::decode(include_bytes!(
            "../../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Trees/Model_01/Size_05.png"
        ))
    })
}

fn sheet_m02_s04() -> &'static PackSheet {
    static S: std::sync::OnceLock<PackSheet> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        PackSheet::decode(include_bytes!(
            "../../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Trees/Model_02/Size_04.png"
        ))
    })
}

fn sheet_m02_s05() -> &'static PackSheet {
    static S: std::sync::OnceLock<PackSheet> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        PackSheet::decode(include_bytes!(
            "../../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Trees/Model_02/Size_05.png"
        ))
    })
}

fn pack_sheet(id: usize) -> &'static PackSheet {
    match id {
        PACK_VEG => sheet_veg(),
        PACK_ROCKS => sheet_rocks(),
        PACK_M01_S04 => sheet_m01_s04(),
        PACK_M01_S05 => sheet_m01_s05(),
        PACK_M02_S05 => sheet_m02_s05(),
        _ => sheet_m02_s04(),
    }
}

/// One rectangular cut from a pack sheet, optionally mirrored horizontally.
#[derive(Clone, Copy)]
struct Src {
    sheet: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    flip: bool,
}

const fn src(sheet: usize, x: i32, y: i32, w: i32, h: i32) -> Src {
    Src {
        sheet,
        x,
        y,
        w,
        h,
        flip: false,
    }
}

const fn flipped(mut s: Src) -> Src {
    s.flip = true;
    s
}

/// RGBA composition buffer for one pack-derived prop.
struct Comp {
    w: i32,
    h: i32,
    px: Vec<Rgba>,
}

impl Comp {
    fn new(w: i32, h: i32) -> Self {
        Comp {
            w,
            h,
            px: vec![[0, 0, 0, 0]; (w * h) as usize],
        }
    }

    fn from_src(s: Src) -> Self {
        let mut c = Comp::new(s.w, s.h);
        c.piece(s, 0, 0);
        c
    }

    /// Alpha-over one source piece at (dx, dy).
    fn piece(&mut self, s: Src, dx: i32, dy: i32) {
        let sheet = pack_sheet(s.sheet);
        for j in 0..s.h {
            for i in 0..s.w {
                let sx = if s.flip { s.x + s.w - 1 - i } else { s.x + i };
                let p = sheet.get(sx, s.y + j);
                if p[3] != 0 {
                    self.put(dx + i, dy + j, p);
                }
            }
        }
    }

    fn put(&mut self, x: i32, y: i32, p: Rgba) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || p[3] == 0 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        let d = self.px[idx];
        if p[3] == 255 || d[3] == 0 {
            self.px[idx] = p;
            return;
        }
        let sa = p[3] as u32;
        let da = d[3] as u32;
        let oa = sa + (da * (255 - sa) + 127) / 255;
        let mixc = |sc: u8, dc: u8| -> u8 {
            let num = sc as u32 * sa * 255 + dc as u32 * da * (255 - sa);
            ((num + (oa * 255) / 2) / (oa * 255).max(1)).min(255) as u8
        };
        self.px[idx] = [
            mixc(p[0], d[0]),
            mixc(p[1], d[1]),
            mixc(p[2], d[2]),
            oa as u8,
        ];
    }

    /// A translucent glow mote (transparent pixels only).
    fn mote(&mut self, x: i32, y: i32, col: Rgb, alpha: u8) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let idx = (y * self.w + x) as usize;
            if self.px[idx][3] == 0 {
                self.px[idx] = [col[0], col[1], col[2], alpha];
            }
        }
    }

    /// Shrink to the opaque content bounds (alpha > 0).
    fn trim(self) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, -1, -1);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.px[(y * self.w + x) as usize][3] != 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        if x1 < 0 {
            return self;
        }
        let (nw, nh) = (x1 - x0 + 1, y1 - y0 + 1);
        if x0 == 0 && y0 == 0 && nw == self.w && nh == self.h {
            return self;
        }
        let mut px = vec![[0u8; 4]; (nw * nh) as usize];
        for y in 0..nh {
            for x in 0..nw {
                px[(y * nw + x) as usize] = self.px[((y + y0) * self.w + (x + x0)) as usize];
            }
        }
        Comp {
            w: nw,
            h: nh,
            px,
        }
    }

    /// Anchor on the base line: the bottom content row is the base row, `sr` rows of
    /// soft ground shadow hang below it (same convention as the procedural props had).
    fn finish(self, sr: u32) -> SpriteImage {
        // Always trim: pack cuts and compositions must end on their lowest opaque row so
        // the base anchor never lands on a transparent margin.
        let this = self.trim();
        let sri = sr as i32;
        let out_w = this.w + 4;
        let out_h = this.h + sri;
        let mut c = Canvas::new(out_w as u32, out_h as u32);
        for y in 0..this.h {
            for x in 0..this.w {
                let p = this.px[(y * this.w + x) as usize];
                if p[3] != 0 {
                    c.px[((y * out_w) + x + 2) as usize] = p;
                }
            }
        }
        let base = this.h - 1;
        let cx = out_w / 2;
        let rx = (this.w / 2 + 3).min(cx - 1).max(3);
        let ry = (sri - 2).clamp(1, 4);
        c.ground_shadow(cx, base + 1, rx, ry);
        c.finish(sr)
    }
}

/// Snow-dust a conifer: every top-facing edge (opaque pixel with transparent above and
/// opaque below) gets 1–3 px of snow, deeper on the sun-lit left side, with a few gaps.
fn snow_dust(mut comp: Comp, seed: u64) -> Comp {
    const HI: Rgba = [250, 252, 255, 255];
    const MID: Rgba = [214, 232, 248, 255];
    const SH: Rgba = [140, 170, 208, 255];
    let orig = comp.px.clone();
    let (w, h) = (comp.w, comp.h);
    let solid = |x: i32, y: i32| -> bool {
        x >= 0 && y >= 0 && x < w && y < h && orig[(y * w + x) as usize][3] > 40
    };
    for y in 0..h {
        for x in 0..w {
            if !solid(x, y) || solid(x, y - 1) || !solid(x, y + 1) {
                continue;
            }
            let sv = hash01(seed, x >> 1, y >> 1);
            let e = 1.0 - x as f32 / (w - 1).max(1) as f32;
            let mut depth = 1 + (sv * (1.4 + 1.8 * e)) as i32;
            if x as f32 > w as f32 * 0.62 && sv < 0.5 {
                depth = 1;
            }
            for d in 0..depth {
                let yy = y + d;
                if !solid(x, yy) {
                    break;
                }
                comp.px[(yy * w + x) as usize] = if d == 0 {
                    HI
                } else if d == 1 {
                    MID
                } else {
                    SH
                };
            }
        }
    }
    comp
}

const WARM_KHAKI: Rgb = [198, 180, 104];
const WARM_GOLD: Rgb = [244, 226, 138];
const DEEP_TEAL: Rgb = [10, 30, 32];
const MID_TEAL: Rgb = [26, 62, 62];

/// Six-tone painterly ramp, darkest → brightest. The thresholds are shared by every
/// material so the value structure reads the same on leaves, bark and stone.
#[derive(Clone, Copy)]
struct Tone {
    deep: Rgb,
    shade: Rgb,
    mid: Rgb,
    light: Rgb,
    hi: Rgb,
    dapple: Rgb,
}

impl Tone {
    fn pick(&self, v: f32) -> Rgb {
        if v < 0.17 {
            self.deep
        } else if v < 0.35 {
            self.shade
        } else if v < 0.55 {
            self.mid
        } else if v < 0.74 {
            self.light
        } else if v < 0.90 {
            self.hi
        } else {
            self.dapple
        }
    }
}

fn fol_tone_from(hi0: Rgb, mid0: Rgb, sh0: Rgb) -> Tone {
    Tone {
        deep: mix(sh0, DEEP_TEAL, 0.60),
        shade: mix(mix(sh0, mid0, 0.34), MID_TEAL, 0.24),
        mid: mix(mid0, sh0, 0.14),
        light: mix(mid0, hi0, 0.58),
        hi: mix(hi0, WARM_KHAKI, 0.30),
        dapple: lighten(mix(hi0, WARM_GOLD, 0.55), 0.06),
    }
}

fn fol_tone(pal: &PropPalette) -> Tone {
    fol_tone_from(pal.leaf_hi, pal.leaf_mid, pal.leaf_shadow)
}

/// Warm-umber contour shared with the Pixel Crawler pack's environment sprites (the
/// pack's modal outline is [40, 28, 13]; lifted slightly so it still reads on dark ground).
const PACK_OUTLINE: Rgb = [52, 34, 24];

/// One cactus column with crisp vertical facets (lit ridge → deep edge) and 1 px rib
/// grooves instead of soft gradients.
#[allow(clippy::too_many_arguments)]
fn paint_cactus_col(c: &mut Canvas, cx: f32, top: i32, bottom: i32, hw: f32, ft: &Tone, seed: u64, ribs: bool) {
    for y in top..=bottom {
        let cap_t = (y - top) as f32;
        let hw_y = if cap_t < 1.0 {
            hw * 0.45
        } else if cap_t < 2.0 {
            hw * 0.74
        } else if cap_t < 3.0 {
            hw * 0.92
        } else {
            hw
        };
        let x0 = (cx - hw_y).floor() as i32;
        let x1 = (cx + hw_y).ceil() as i32;
        for x in x0..=x1 {
            let u = ((x as f32 + 0.5 - cx) / hw_y).clamp(-1.0, 1.0);
            // Faceted planes: lit ridge, mid-lit, mid, shade, deep edge.
            let mut val = if u < -0.62 {
                0.82
            } else if u < -0.18 {
                0.66
            } else if u < 0.24 {
                0.50
            } else if u < 0.62 {
                0.32
            } else {
                0.12
            };
            if ribs && ((u + 0.22).abs() < 0.09 || (u - 0.30).abs() < 0.08) {
                // 1 px rib grooves: one on the lit flank, one on the shaded flank.
                val -= 0.14;
            }
            c.set(x, y, ft.pick(val));
        }
    }
    if ribs {
        // Sparse areole pairs (tiny spine dots) along the lit rib, never a uniform stipple.
        let mut y = top + 5 + (seed % 3) as i32;
        while y < bottom - 2 {
            let x = (cx - hw * 0.52).round() as i32;
            c.set(x, y, ft.dapple);
            c.set(x + 1, y, ft.hi);
            y += 8;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cactus_arm(c: &mut Canvas, cx: f32, side: i32, elbow_y: i32, up: i32, main_hw: f32, ft: &Tone, seed: u64) {
    let arm_hw = 2.8;
    let arm_cx = cx + side as f32 * (main_hw + 4.2);
    // Horizontal elbow first: four flat rows (lit top → deep underside).
    let (xa, xb) = if side > 0 {
        ((cx + main_hw - 1.5) as i32, arm_cx as i32 + 1)
    } else {
        (arm_cx as i32 - 1, (cx - main_hw + 1.5) as i32)
    };
    let rows = [0.82_f32, 0.62, 0.40, 0.14];
    for x in xa..=xb {
        for j in 0..4 {
            c.set(x, elbow_y - 1 + j, ft.pick(rows[j as usize]));
        }
    }
    // Vertical arm column over the elbow; rounded lit top, deep ledge at the elbow.
    paint_cactus_col(c, arm_cx, elbow_y - up, elbow_y + 2, arm_hw, ft, seed ^ 0x21, false);
    for x in (arm_cx - arm_hw).floor() as i32..=(arm_cx + arm_hw).ceil() as i32 {
        let y = elbow_y + 2;
        if c.opaque(x, y) {
            c.set(x, y, ft.deep);
        }
    }
}

/// Chunky rounded dab (w×h block with shaved corners) used for the procedural cactus crown.
fn stamp_tuft(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, col: Rgb, clip: i32) {
    let w = w.max(1);
    let h = h.max(1);
    for j in 0..h {
        let yy = y + j;
        if yy > clip {
            break;
        }
        for i in 0..w {
            if w >= 3 && h >= 3 && (i == 0 || i == w - 1) && (j == 0 || j == h - 1) {
                continue;
            }
            c.set(x + i, yy, col);
        }
    }
}

fn draw_cactus(c: &mut Canvas, v: u8, pal: &PropPalette, base: i32) {
    let ft = fol_tone(pal);
    let cx = c.w as i32 / 2;
    let seed = 0xCA0C_0000 + v as u64 * 0x31;
    let top = base - if v == 0 { 31 } else { 26 };
    let hw = 4.6;
    if v == 0 {
        paint_cactus_arm(c, cx as f32, 1, base - 12, 10, hw, &ft, seed);
    } else {
        paint_cactus_arm(c, cx as f32, -1, base - 11, 9, hw, &ft, seed);
        paint_cactus_arm(c, cx as f32, 1, base - 13, 7, hw, &ft, seed);
    }
    paint_cactus_col(c, cx as f32, top, base, hw, &ft, seed, true);
    // Flower crown: saturated pack blossom with a lit cap and a warm centre.
    let a = pal.blossom_a;
    let b = pal.blossom_b;
    stamp_tuft(c, cx - 2, top - 3, 5, 2, a, i32::MAX);
    stamp_tuft(c, cx - 1, top - 2, 4, 2, lighten(a, 0.2), i32::MAX);
    c.set(cx, top - 4, lighten(a, 0.45));
    c.set(cx - 2, top - 2, b);
    c.set(cx + 2, top - 2, b);
    c.set(cx + 1, top - 3, a);
    c.set(cx, top - 1, ft.light);
}

// ============================================================================
// Prop sprite assembly
// ============================================================================

/// Seasonal foliage row inside `Vegetation.png`: 0 green, 48 yellow-green, 96 gold.
fn season_offset(def: &BiomeDef) -> i32 {
    match def.biome {
        Biome::AutumnWoodland | Biome::SunbakedDesert => 96,
        Biome::GloamfenMarsh | Biome::SunlitSavanna | Biome::HighlandRock => 48,
        _ => 0,
    }
}

/// Pack bush colour column: 0 green, 1 yellow-green, 2 gold, 3 rust.
fn bush_column(def: &BiomeDef) -> i32 {
    match def.biome {
        Biome::AutumnWoodland => 2,
        Biome::GloamfenMarsh | Biome::SunlitSavanna | Biome::HighlandRock => 1,
        Biome::SunbakedDesert => 3,
        _ => 0,
    }
}

/// Nearest-neighbour upscale of composed art (hard pixels, no smoothing).
/// `finish` still trims to the lowest opaque row and adds the shadow rows, so the
/// base anchor and `base_offset_y` stay correct for the larger sprite.
fn scale_up(c: Comp, num: i32, den: i32) -> Comp {
    if num == den || num <= 0 || den <= 0 {
        return c;
    }
    let nw = (c.w * num + den - 1) / den;
    let nh = (c.h * num + den - 1) / den;
    let mut out = Comp::new(nw, nh);
    for y in 0..nh {
        let sy = (y * den / num).min(c.h - 1);
        for x in 0..nw {
            let sx = (x * den / num).min(c.w - 1);
            out.px[(y * nw + x) as usize] = c.px[(sy * c.w + sx) as usize];
        }
    }
    out
}

/// All tree props come from the big `Size_05` sheets (oaks 106×160, pines 92×157,
/// dead trees 100×158) and are scaled 6/5 (≈1.2×) with nearest-neighbour sampling:
/// oaks/acacias/jungle ≈ 190 px tall, pines ≈ 188 px, dead trees ≈ 190 px, while
/// the shadow rows / base line anchor stays exact.
const TREE_SCALE: (i32, i32) = (6, 5);

fn pack_tree(s: Src) -> SpriteImage {
    let (num, den) = TREE_SCALE;
    scale_up(Comp::from_src(s), num, den).finish(6)
}

fn pack_oak(v: u8) -> SpriteImage {
    pack_tree(match v {
        0 => src(PACK_M01_S05, 1, 0, 106, 160),   // big green oak
        1 => flipped(src(PACK_M01_S05, 1, 0, 106, 160)), // big green oak, mirrored
        _ => src(PACK_M01_S05, 113, 0, 106, 160), // big yellow-green oak
    })
}

fn pack_autumn_oak(v: u8) -> SpriteImage {
    pack_tree(match v {
        0 => src(PACK_M01_S05, 1, 160, 106, 160),   // big red-orange oak
        1 => src(PACK_M01_S05, 113, 160, 106, 160), // big golden oak
        _ => flipped(src(PACK_M01_S05, 1, 160, 106, 160)), // red-orange, mirrored
    })
}

fn pack_pine(v: u8) -> SpriteImage {
    pack_tree(match v {
        0 => src(PACK_M02_S05, 1, 3, 92, 157),    // big dark teal fir
        1 => src(PACK_M02_S05, 97, 3, 92, 157),   // big dark teal fir, second pose
        _ => src(PACK_M02_S05, 1, 163, 92, 157),  // big green fir
    })
}

fn pack_snow_pine(v: u8) -> SpriteImage {
    let (num, den) = TREE_SCALE;
    if v == 0 {
        scale_up(snow_dust(Comp::from_src(src(PACK_M02_S05, 1, 3, 92, 157)), 9), num, den).finish(6)
    } else {
        scale_up(snow_dust(Comp::from_src(src(PACK_M02_S05, 97, 163, 92, 157)), 15), num, den)
            .finish(6)
    }
}

fn pack_acacia(v: u8) -> SpriteImage {
    pack_tree(if v == 0 {
        src(PACK_M01_S05, 113, 0, 106, 160) // big yellow-green savanna tree
    } else {
        flipped(src(PACK_M01_S05, 113, 0, 106, 160))
    })
}

fn pack_jungle_tree(v: u8) -> SpriteImage {
    pack_tree(match v {
        0 => src(PACK_M01_S05, 1, 0, 106, 160),
        1 => src(PACK_M01_S05, 113, 0, 106, 160),
        _ => flipped(src(PACK_M01_S05, 1, 0, 106, 160)),
    })
}

fn pack_dead_tree(v: u8, def: &BiomeDef) -> SpriteImage {
    let (num, den) = TREE_SCALE;
    match v {
        0 => {
            let s = if def.biome == Biome::SnowyAlpine {
                src(PACK_M01_S05, 337, 2, 100, 158) // snow-laden big dead tree
            } else {
                src(PACK_M01_S05, 225, 2, 100, 158) // bare gnarled big dead tree
            };
            scale_up(Comp::from_src(s), num, den).finish(5)
        }
        1 => scale_up(Comp::from_src(src(PACK_M01_S05, 225, 2, 100, 158)), num, den).finish(5),
        _ => scale_up(Comp::from_src(src(PACK_M02_S05, 197, 5, 87, 152)), num, den).finish(5),
    }
}

fn pack_rock(v: u8, def: &BiomeDef) -> SpriteImage {
    let brown = matches!(
        def.biome,
        Biome::AutumnWoodland | Biome::SunlitSavanna | Biome::SunbakedDesert
    );
    let s = match v {
        0 => src(PACK_ROCKS, if brown { 35 } else { 131 }, 19, 26, 27), // boulder
        1 => src(PACK_ROCKS, if brown { 65 } else { 161 }, 17, 31, 14), // pebble pair
        _ => src(PACK_ROCKS, if brown { 2 } else { 98 }, 19, 28, 43),   // stacked boulders
    };
    Comp::from_src(s).finish(4)
}

fn pack_bush(v: u8, def: &BiomeDef) -> SpriteImage {
    let col = bush_column(def);
    let s = match v {
        0 => src(PACK_VEG, 2 + 48 * col, 99, 43, 41),   // full rounded bush
        1 => src(PACK_VEG, 198 + 48 * col, 6, 35, 33),  // small round bush
        _ => src(PACK_VEG, 194 + 48 * col, 86, 39, 33), // bush with visible stems
    };
    Comp::from_src(s).finish(4)
}

// Pack wildflower cuts (rows: orange, white, blue, yellow).
const FL_ORANGE_BIG: Src = src(PACK_VEG, 100, 373, 8, 7);
const FL_ORANGE_MED: Src = src(PACK_VEG, 53, 373, 7, 6);
const FL_WHITE_BIG: Src = src(PACK_VEG, 100, 389, 8, 7);
const FL_WHITE_MED: Src = src(PACK_VEG, 149, 389, 6, 6);
const FL_WHITE_SMALL: Src = src(PACK_VEG, 165, 389, 5, 5);
const FL_BLUE_BIG: Src = src(PACK_VEG, 100, 405, 8, 7);
const FL_BLUE_MED: Src = src(PACK_VEG, 117, 405, 7, 6);
const FL_BLUE_SMALL: Src = src(PACK_VEG, 86, 405, 5, 5);
const FL_YELLOW_MED: Src = src(PACK_VEG, 69, 421, 6, 6);
const FL_YELLOW_SMALL: Src = src(PACK_VEG, 165, 421, 5, 5);

/// Flowering plant: a pack foliage sprig (season-tinted by biome) with pack wildflowers
/// placed on top.
fn pack_flower_clump(v: u8, def: &BiomeDef) -> SpriteImage {
    let so = season_offset(def);
    let mut comp = Comp::new(32, 28);
    match v {
        0 => {
            comp.piece(src(PACK_VEG, 64, 145 + so, 28, 24), 1, 3);
            for (f, x, y) in [
                (FL_ORANGE_BIG, 2, 0),
                (FL_BLUE_MED, 19, 5),
                (FL_YELLOW_MED, 10, 12),
                (FL_WHITE_SMALL, 22, 14),
            ] {
                comp.piece(f, x, y);
            }
        }
        1 => {
            comp.piece(src(PACK_VEG, 88, 147 + so, 23, 26), 1, 1);
            for (f, x, y) in [
                (FL_WHITE_BIG, 2, 1),
                (FL_ORANGE_MED, 14, 7),
                (FL_BLUE_SMALL, 5, 15),
                (FL_YELLOW_SMALL, 17, 16),
            ] {
                comp.piece(f, x, y);
            }
        }
        _ => {
            comp.piece(src(PACK_VEG, 110, 170 + so, 16, 24), 1, 3);
            for (f, x, y) in [
                (FL_BLUE_BIG, 0, 0),
                (FL_YELLOW_MED, 16, 6),
                (FL_ORANGE_MED, 20, 14),
                (FL_WHITE_MED, 7, 9),
            ] {
                comp.piece(f, x, y);
            }
        }
    }
    comp.trim().finish(3)
}

/// Grass / clover tuft: a small cluster of pack sprigs from the biome's season row.
fn pack_grass_tuft(v: u8, def: &BiomeDef) -> SpriteImage {
    let so = season_offset(def);
    let mut comp = Comp::new(32, 24);
    // (sheet x, sheet y in the green row, w, h, dx, dy)
    let parts: &[(i32, i32, i32, i32, i32, i32)] = match v {
        0 => &[
            (21, 164, 7, 10, 11, 3),
            (36, 149, 10, 9, 2, 4),
            (3, 150, 5, 8, 7, 2),
            (3, 178, 11, 13, 1, 8),
            (20, 180, 9, 11, 13, 10),
            (5, 165, 7, 9, 21, 7),
        ],
        1 => &[
            (21, 150, 8, 6, 4, 3),
            (36, 166, 9, 6, 15, 2),
            (21, 164, 7, 10, 21, 4),
            (3, 178, 11, 13, 0, 9),
            (20, 180, 9, 11, 11, 10),
            (3, 150, 5, 8, 8, 4),
        ],
        _ => &[
            (21, 164, 7, 10, 4, 1),
            (21, 150, 8, 6, 12, 0),
            (3, 150, 5, 8, 19, 4),
            (3, 178, 11, 13, 0, 8),
            (20, 180, 9, 11, 9, 9),
            (36, 149, 10, 9, 17, 8),
            (37, 183, 5, 7, 24, 10),
        ],
    };
    for &(sx, sy, w, h, dx, dy) in parts {
        comp.piece(src(PACK_VEG, sx, sy + so, w, h), dx, dy);
    }
    comp.trim().finish(3)
}

fn pack_reeds(v: u8) -> SpriteImage {
    let s = if v == 0 {
        src(PACK_VEG, 145, 166, 15, 26) // tall cattail
    } else {
        src(PACK_VEG, 120, 166, 24, 26) // reed clump with cattail bud
    };
    Comp::from_src(s).finish(3)
}

/// Glowing mushrooms: pack toadstools (tan, orange-red, blue) with faint glow motes.
fn pack_glowcap(v: u8) -> SpriteImage {
    let mut comp = Comp::new(30, 24);
    let parts: &[(i32, i32, i32, i32, i32, i32)] = if v == 0 {
        &[
            (49, 338, 14, 14, 1, 8),
            (19, 353, 11, 14, 12, 8),
            (21, 341, 5, 7, 23, 15),
        ]
    } else {
        &[
            (36, 340, 8, 9, 2, 11),
            (3, 353, 11, 14, 7, 8),
            (19, 353, 11, 14, 16, 8),
            (64, 353, 14, 7, 0, 15),
        ]
    };
    for &(sx, sy, w, h, dx, dy) in parts {
        comp.piece(src(PACK_VEG, sx, sy, w, h), dx, dy);
    }
    let mut comp = comp.trim();
    let glow = [140, 214, 240];
    let motes: &[(i32, i32)] = if v == 0 {
        &[(6, 0), (18, 1), (24, 3), (2, 4), (25, 8), (9, 1)]
    } else {
        &[(5, 1), (24, 1), (1, 6), (25, 5), (15, 2), (11, 0)]
    };
    for &(mx, my) in motes {
        comp.mote(mx, my, glow, 104);
    }
    comp.finish(3)
}

/// Cactus stays procedural (the free pack has no desert cactus). It is painted in the
/// Pixel Crawler style: warm-umber 1 px outline and crisp faceted planes, tinted by the
/// biome's prop palette.
fn procedural_cactus(v: u8, pal: &PropPalette) -> SpriteImage {
    let (w, h, sr) = if v == 0 {
        (34u32, 41u32, 3u32)
    } else {
        (38u32, 37u32, 3u32)
    };
    let mut c = Canvas::new(w, h);
    let base = h as i32 - 1 - sr as i32;
    // Draw one row above the base line so the 1 px outline lands on the base row.
    draw_cactus(&mut c, v, pal, base - 1);
    c.outline(PACK_OUTLINE);
    c.ground_shadow(w as i32 / 2, base + 1, 11, 2);
    c.finish(sr)
}

/// Paint one prop variant using the biome's prop palette.
/// All flora (trees, bushes, wildflowers, grasses, ferns, reeds, mushrooms, glowcaps,
/// cacti/succulents) pull from the embedded ArtCraft CLI flora atlas (195 unique sprites),
/// `GrassTuft` pulls from the embedded project-owned G1 grass atlas (60 sprites, 10 biomes
/// × 6 variants), and `Rock` pulls from the embedded R1 rock atlas (216 original sprites).
pub fn prop_sprite(kind: PropKind, variant: u8, def: &BiomeDef) -> SpriteImage {
    if kind == PropKind::Rock {
        return crate::terrain::rock_atlas::rock_sprite_for(variant, def.biome);
    }
    if kind == PropKind::GrassTuft {
        if let Some(spr) = crate::terrain::grass_atlas::grass_sprite_for(variant, def.biome) {
            return spr;
        }
    }
    if let Some(spr) = crate::terrain::flora_atlas::flora_sprite_for(kind, variant, def.biome) {
        return spr;
    }
    let v = variant % kind.variant_count().max(1);
    match kind {
        PropKind::Oak => pack_oak(v),
        PropKind::AutumnOak => pack_autumn_oak(v),
        PropKind::Pine => pack_pine(v),
        PropKind::SnowPine => pack_snow_pine(v),
        PropKind::Acacia => pack_acacia(v),
        PropKind::JungleTree => pack_jungle_tree(v),
        PropKind::DeadTree => pack_dead_tree(v, def),
        PropKind::Cactus => procedural_cactus(v, &def.prop_palette),
        PropKind::Rock => pack_rock(v, def),
        PropKind::Bush => pack_bush(v, def),
        PropKind::FlowerClump => pack_flower_clump(v, def),
        PropKind::GrassTuft => pack_grass_tuft(v, def),
        PropKind::Reeds => pack_reeds(v),
        PropKind::Glowcap => pack_glowcap(v),
    }
}


// ============================================================================
// Explorer player (delegates to the 8-direction 20×32 `player_art` set)
// ============================================================================

/// One explorer frame from the 8-direction 20×32 hero animation set (legacy 2-frame API:
/// 0 = resting idle, 1 = mid-stride walk contact). The cell-terrain runtime/previews
/// keep using this wrapper; the smooth-terrain runtime uses `player_art::frame` to
/// play the full clip catalogue.
pub fn player_frame(facing: Facing, frame: u8) -> SpriteImage {
    crate::player_art::legacy_frame(facing, frame)
}

/// Grounded soft contact shadow from the player set (18×6, soft alpha bands).
pub fn player_shadow() -> SpriteImage {
    crate::player_art::shadow_frame(0)
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use terrain_engine::{biome_def, Biome};

    #[test]
    fn pack_prop_sprites_are_sane_for_every_biome() {
        for biome in Biome::ALL {
            let def = biome_def(biome);
            for kind in PropKind::ALL {
                for v in 0..kind.variant_count() {
                    let art = prop_sprite(kind, v, &def);
                    let min_w = if kind == PropKind::GrassTuft { 14 } else { 18 };
                    assert!(
                        art.width >= min_w && art.height >= 16,
                        "{kind:?} v{v} unexpectedly small: {}x{}",
                        art.width,
                        art.height
                    );
                    // V6 hero trees are authored natively up to ~276 x 232 px (giant class);
                    // undergrowth/rocks/cacti keep their smaller bounds.
                    let (max_w, max_h) = if matches!(
                        kind,
                        PropKind::Oak
                            | PropKind::AutumnOak
                            | PropKind::Pine
                            | PropKind::SnowPine
                            | PropKind::Acacia
                            | PropKind::JungleTree
                            | PropKind::DeadTree
                    ) {
                        (290, 232)
                    } else {
                        (130, 180)
                    };
                    assert!(
                        art.width <= max_w && art.height <= max_h,
                        "{kind:?} v{v} unexpectedly large: {}x{}",
                        art.width,
                        art.height
                    );
                    assert_eq!(art.pixels.len(), (art.width * art.height * 4) as usize);
                    assert!(art.base_offset_y >= 2);
                    let opaque = art.pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
                    assert!(opaque > 120, "{kind:?} v{v} nearly empty ({opaque} px)");
                    let soft = art
                        .pixels
                        .chunks_exact(4)
                        .filter(|p| p[3] > 0 && p[3] < 255)
                        .count();
                    assert!(soft > 0, "{kind:?} v{v} has no soft ground shadow");
                    // The base anchor must sit on a row that carries sprite pixels.
                    let base_row = (art.height - art.base_offset_y - 1) as usize;
                    let w = art.width as usize;
                    // Pack shrubs carry authored translucent shadow rows, so any
                    // non-zero alpha counts as content on the base row.
                    let base_px = (0..w)
                        .filter(|&x| art.pixels[(base_row * w + x) * 4 + 3] > 0)
                        .count();
                    assert!(base_px > 0, "{kind:?} v{v} base row {base_row} is empty");
                }
            }
        }
    }

    #[test]
    fn pack_prop_sprites_print_sizes() {
        let def = biome_def(Biome::EmeraldMeadow);
        for kind in PropKind::ALL {
            for v in 0..kind.variant_count() {
                let art = prop_sprite(kind, v, &def);
                println!(
                    "{kind:?} v{v}: {}x{} base_offset_y={}",
                    art.width, art.height, art.base_offset_y
                );
            }
        }
    }
}
