//! Pixel-art particle VFX for the Emerald Cenote lagoon and Emerald Gorge River.
//!
//! Design rules (kept deliberately strict so the effects sit in the same pixel
//! grid as the water shader and the sprites):
//! - Every sprite is a hand-authored or procedurally rasterised 1:1 pixel frame
//!   packed into one small nearest-filtered atlas. Nothing is runtime-scaled,
//!   rotated or alpha-faded: rings are pre-drawn expanding stages, fades step
//!   through the water palette (foam -> shoal -> shallow), sparkles twinkle
//!   through discrete frames.
//! - Splash animation runs at 12 FPS, ambient drift/animations tick at 8 FPS,
//!   while ballistic droplets integrate every frame and snap to integer pixels
//!   when drawn.
//! - Sprites live in a fixed pool parented to the water canvas, so emitting a
//!   burst or a wading footfall never spawns or despawns entities.
//! - One system covers the whole game: splash tiers (step-in, click, jump
//!   landing, heavy right click), ambient life, river current floats + boulder
//!   spray, the wading/swimming wake trail (foam chevrons, spray and treading
//!   rings driven by `PlayerState`'s water posture) and the land trail: shaped
//!   boot prints in dry/wet sand plus 1px sand grains kicked off the heel.
//! - The simulation is pure data (`ParticleState`) and unit-testable without a
//!   renderer; Bevy systems only translate resources into events and sprites.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    sprite::Anchor,
    window::PrimaryWindow,
};

use crate::sky_pass::SkyPassCamera;
use crate::waterflock::FishSchool;
use crate::player::{PlayerState, WaterPosture, classify_water_posture};
use crate::water::{
    BEACH_SURF_BOULDERS, PERSPECTIVE_Y_SCALE, RIVER_FLOW_MAX_PX_PER_SEC, RIVER_STREAM_BOULDERS,
    RockSmashEvent, SplashBurstEvent, TileKind, VIEW_HEIGHT, VIEW_WIDTH, WATERFALL_BOT_Y,
    WATERFALL_HALF_W, WATERFALL_TOP_Y, WATERFALL_X, WaterCanvasSprite, WaterParticleQueue,
    WaterSceneKind, WaterSim, beach_shore_y, river_center_y, river_half_width,
};

pub struct WaterParticlesPlugin;

impl Plugin for WaterParticlesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ParticleState>()
            .add_systems(PostStartup, (setup_particle_assets, setup_particle_pool).chain())
            .add_systems(
                Update,
                (
                    sync_particle_scene,
                    emit_splash_events,
                    emit_ambient_effects,
                    track_player_fx,
                    track_fish_fx,
                    track_drag_fx,
                    step_particle_simulation,
                    sync_particle_sprites,
                    sync_footprint_decals,
                )
                    .chain(),
            );
    }
}

// ============================================================================
// TUNING
// ============================================================================

const MAX_PARTICLES: usize = 320;
const POOL_SIZE: usize = MAX_PARTICLES;
/// Reserve room so ambient life never crowds out gameplay feedback.
const AMBIENT_HEADROOM: usize = 48;

const AMBIENT_FPS: f32 = 8.0;
const AMBIENT_TICK: f32 = 1.0 / AMBIENT_FPS;

const GRAVITY: f32 = 300.0;
const AIR_DRAG: f32 = 0.55;
const FIREFLY_MAX: usize = 8;
const RIVER_FLOAT_MAX: usize = 22;
/// Live boot-print budget; the oldest print is recycled beyond this.
const PRINT_MAX: usize = 64;
const PRINT_DRY_LIFE: f32 = 3.4;
const PRINT_WET_LIFE: f32 = 4.8;
/// How many dark wet prints a freshly-dried player leaves on dry sand.
const WET_PRINTS_ON_EXIT: u8 = 6;

// ============================================================================
// PALETTE + SPRITES (1:1 virtual pixels)
// ============================================================================

fn palette_rgba(ch: char) -> [u8; 4] {
    match ch {
        '.' => [0, 0, 0, 0],
        'W' => [255, 255, 255, 255],
        'F' => [235, 253, 251, 255],
        'A' => [190, 246, 238, 255],
        'S' => [148, 240, 220, 255],
        'C' => [60, 194, 200, 255],
        'B' => [27, 138, 184, 255],
        'D' => [20, 80, 144, 255],
        'P' => [252, 198, 212, 255],
        'Q' => [244, 160, 186, 255],
        'R' => [206, 112, 144, 255],
        'p' => [255, 244, 224, 255],
        'q' => [250, 224, 186, 255],
        'r' => [226, 186, 148, 255],
        'G' => [146, 210, 96, 255],
        'H' => [84, 156, 78, 255],
        'I' => [44, 96, 58, 255],
        'Y' => [255, 252, 200, 255],
        'Z' => [248, 226, 130, 255],
        'O' => [196, 200, 118, 255],
        'M' => [235, 253, 251, 255],
        'N' => [206, 244, 240, 255],
        'U' => [168, 226, 230, 255],
        // footprint / sand-kick palette (tuned against dry & wet sand tiles)
        'a' => [148, 116, 76, 255],  // dry-sand print core
        'b' => [182, 148, 98, 255],  // dry-sand print soft shade
        'd' => [100, 76, 52, 255],   // wet-sand print core
        'e' => [132, 102, 66, 255],  // wet-sand print soft shade
        'f' => [198, 226, 222, 255], // wet-sand sky glint
        'g' => [242, 214, 152, 255], // sand grain light
        'h' => [212, 178, 118, 255], // sand grain mid
        _ => [255, 0, 255, 255], // unknown glyph -> magenta, caught by tests
    }
}

#[cfg(test)]
fn is_known_glyph(ch: char) -> bool {
    matches!(
        ch,
        '.' | 'W'
            | 'F'
            | 'A'
            | 'S'
            | 'C'
            | 'B'
            | 'D'
            | 'P'
            | 'Q'
            | 'R'
            | 'p'
            | 'q'
            | 'r'
            | 'G'
            | 'H'
            | 'I'
            | 'Y'
            | 'Z'
            | 'O'
            | 'M'
            | 'N'
            | 'U'
            | 'a'
            | 'b'
            | 'd'
            | 'e'
            | 'f'
            | 'g'
            | 'h'
    )
}

/// Hand-drawn frames. Droplets use an upright teardrop with a white glint on
/// top-left, shoal body, and a shallow/mid underside. All rows must match width.
const ASCII_SPRITES: &[(&str, &[&str])] = &[
    // ---- droplets (white glint, shaded turquoise body, cerulean underside) ----
    ("drop_1", &["W"]),
    ("drop_2a", &["W.", "CB"]),
    ("drop_2b", &["W.", "FS", "CB"]),
    ("drop_3", &[".WF", "WFS", "FCB", ".CB"]),
    ("drop_4", &[".WF.", "WFFS", "WFCB", "FSCB", ".CB."]),
    // ---- rising crown spikes (white tip, foam body, cerulean base) ----
    ("streak_s", &["W", "F", "S", "C", "B"]),
    ("streak_m", &[".W", ".F", "WF", "FS", "SC", "CB", ".B"]),
    (
        "streak_l",
        &["..W", "..F", ".WF", ".FS", "WFS", "FSC", "SCB", "SCB", ".CB"],
    ),
    // ---- foam flecks / pips ----
    ("fleck_0", &["FF"]),
    ("fleck_2", &["F"]),
    ("fleck_3", &["S"]),
    ("fleck_4", &["FS", "SC"]),
    // ---- sparkles (foam core, shoal arms) ----
    ("spark_1", &["W"]),
    ("spark_1s", &["S"]),
    ("spark_plus", &[".F.", "SWS", ".F."]),
    ("spark_star", &["..F..", "..S..", "FSWSF", "..S..", "..F.."]),
    // ---- waterfall mist (4x3 -> 8x5, widen on the second frame) ----
    ("mist_a0", &[".MM.", "MNNN", ".NU."]),
    ("mist_a1", &[".MFM.", "MFNNN", ".NNU."]),
    ("mist_b0", &["..MM..", ".MNNN.", "MNNNNU", ".NNUU."]),
    ("mist_b1", &["..MMM..", ".MFNNN.", "MNNNNUU", ".NNUUU."]),
    (
        "mist_c0",
        &["...MM...", "..MNNN..", ".MNNNNN.", "MNNNNNUU", ".NNUUUU."],
    ),
    (
        "mist_c1",
        &[
            "...MMM...",
            "..MFNNN..",
            ".MNNNNNN.",
            "MNNNNNNUU",
            ".NNUUUUU.",
        ],
    ),
    // ---- blossom petals (pink + rare cream) ----
    ("petal_a", &[".PP.", "PQQR", ".QR."]),
    ("petal_b", &[".PQ", "PQR"]),
    ("petal_c", &["PQ"]),
    ("petal_f1", &["PPQR", ".QR."]),
    ("petal_out", &[".P..", "..Q.", ".Q.."]),
    ("petal_cr_a", &[".pp.", "pqqr", ".qr."]),
    ("petal_cr_b", &[".pq", "pqr"]),
    ("petal_cr_c", &["pq"]),
    ("petal_cr_f1", &["ppqr", ".qr."]),
    ("petal_cr_out", &[".p..", "..q.", ".q.."]),
    // ---- shore leaves ----
    ("leaf_a", &[".GG.", "GHHG", ".II."]),
    ("leaf_b", &[".GH", "GHI"]),
    ("leaf_c", &["GH"]),
    ("leaf_f1", &["GHHG", ".II."]),
    ("leaf_out", &[".G..", "..H.", ".H.."]),
    // ---- wading / swimming wake crests (V-arms of foam that break into dots) ----
    ("wake_0", &["..FFF", ".FFS.", "FSC.."]),
    ("wake_1", &[".FFF", "FSC."]),
    ("wake_2", &["FF.", "SC."]),
    ("wake_3", &["FS"]),
    ("wake_4", &["S"]),
    // ---- boot prints (base = right foot: vertical points down, horizontal points right) ----
    ("print_d_v0", &[".bb.", ".aa.", "..a.", "baaa", ".baa"]),
    ("print_d_v1", &[".bb.", ".aa.", "..b.", "baaa", ".bbb"]),
    ("print_d_v2", &[".b..", "..a.", "..b.", "b.aa", "..b."]),
    ("print_d_v3", &["....", "..b.", "....", ".a..", "...."]),
    ("print_d_h0", &["....bb", "bbaaab", "bb.aab"]),
    ("print_d_h1", &["....bb", "bbaaab", "bb.bbb"]),
    ("print_d_h2", &["....b.", "b.a..b", "b..a.."]),
    ("print_d_h3", &["....b.", "..a...", "......"]),
    ("print_w_v0", &[".ee.", ".dd.", "..e.", "eddd", ".eef"]),
    ("print_w_v1", &[".ee.", ".dd.", "..d.", "eddd", ".eee"]),
    ("print_w_v2", &[".e..", "..d.", "..e.", "e.dd", "..e."]),
    ("print_w_v3", &["....", "..e.", "....", ".d..", "...."]),
    ("print_w_h0", &["....ee", "eeddde", "ee.def"]),
    ("print_w_h1", &["....ee", "eeddde", "ee.dde"]),
    ("print_w_h2", &["....e.", "e.d..e", "e..d.."]),
    ("print_w_h3", &["....e.", "..d...", "......"]),
    // ---- kicked-up sand grains ----
    ("grain_0", &["g"]),
    ("grain_1", &["h"]),
    ("grain_2", &["a"]),
    // ---- fireflies ----
    ("fly_core", &["Y"]),
    ("fly_dim", &["O"]),
    ("fly_plus", &[".Z.", "ZYZ", ".Z."]),
    // ---- bubbles ----
    ("bubble_s", &[".F.", "F.F", ".S."]),
    ("bubble_m", &[".FF.", "W..F", "F..F", ".SS."]),
];

#[derive(Clone)]
struct RawSprite {
    name: &'static str,
    w: u16,
    h: u16,
    pixels: Vec<u8>,
}

#[inline]
fn set_px(buf: &mut [u8], w: usize, x: usize, y: usize, rgba: [u8; 4]) {
    let i = (y * w + x) * 4;
    buf[i..i + 4].copy_from_slice(&rgba);
}

fn parse_ascii(name: &'static str, rows: &[&str]) -> RawSprite {
    let h = rows.len() as u16;
    let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0) as u16;
    let mut pixels = vec![0u8; w as usize * h as usize * 4];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            set_px(&mut pixels, w as usize, x, y, palette_rgba(ch));
        }
    }
    RawSprite {
        name,
        w,
        h,
        pixels,
    }
}

fn hash_u32(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h
}

/// Pre-drawn flattened ripple ring. Arcs break into dashes and step down the
/// water palette as the ring expands; the sprite itself never scales at runtime.
fn gen_ring(w: u16, h: u16, stage: usize, stages: usize, seed: u32) -> Vec<u8> {
    let mut px = vec![0u8; w as usize * h as usize * 4];
    let wf = w as f32;
    let hf = h as f32;
    let cx = (wf - 1.0) * 0.5;
    let cy = (hf - 1.0) * 0.5;
    let rx = ((wf - 1.0) * 0.5).max(1.0);
    let ry = ((hf - 1.0) * 0.5).max(1.0);
    let t = if stages > 1 {
        stage as f32 / (stages - 1) as f32
    } else {
        0.5
    };
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let d = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
            let grad = ((dx / (rx * rx)).powi(2) + (dy / (ry * ry)).powi(2)).sqrt();
            if grad < 1.0e-6 {
                continue;
            }
            let dist_px = (d - 1.0).abs() * d / grad;
            if dist_px > 0.72 {
                continue;
            }
            let theta = (dy / ry).atan2(dx / rx);
            let arc = theta * (rx + ry) * 0.5;
            let piece_len = if rx > 20.0 { 3.6 } else { 2.8 };
            let piece_f = arc / piece_len;
            let piece = piece_f.floor() as i32;
            let frac = piece_f - piece_f.floor();
            let roll = (hash_u32((piece as u32) ^ seed, stage as u32 + 17) & 0xFFFF) as f32 / 65535.0;
            let back = dy < 0.0;
            // Gaps multiply as the ring ages; the back arc stays a little more solid.
            let gap_thresh = (0.03 + 0.40 * t) * if back { 0.72 } else { 1.15 };
            if roll < gap_thresh {
                continue;
            }
            // Later stages drop the ends of arc pieces so rings read as dashes.
            if t > 0.35 && (frac < 0.14 || frac > 0.86) && roll < 0.75 {
                continue;
            }
            let col = if t < 0.32 {
                if back {
                    if roll > 0.30 { 'W' } else { 'F' }
                } else if roll > 0.35 {
                    'F'
                } else {
                    'S'
                }
            } else if t < 0.70 {
                if back {
                    if roll > 0.50 { 'F' } else { 'S' }
                } else if roll > 0.55 {
                    'S'
                } else {
                    'C'
                }
            } else {
                if ((x as i32 + y as i32 * 2 + stage as i32) & 1) == 0 && roll < 0.82 {
                    continue;
                }
                if back {
                    if roll > 0.86 { 'F' } else { 'S' }
                } else if roll > 0.72 {
                    'S'
                } else {
                    'C'
                }
            };
            set_px(&mut px, w as usize, x as usize, y as usize, palette_rgba(col));
        }
    }
    px
}

/// Flattened foam burst that flashes on the water at the instant of impact.
fn gen_impact(w: u16, h: u16, stage: usize, stages: usize, seed: u32) -> Vec<u8> {
    let mut px = vec![0u8; w as usize * h as usize * 4];
    let wf = w as f32;
    let hf = h as f32;
    let rx = wf * 0.5;
    let ry = hf * 0.5;
    let t = if stages > 1 {
        stage as f32 / (stages - 1) as f32
    } else {
        0.5
    };
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 + 0.5 - wf * 0.5;
            let dy = y as f32 + 0.5 - hf * 0.5;
            let d = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
            if d > 1.02 {
                continue;
            }
            let theta = (dy / ry).atan2(dx / rx);
            let ang_idx = ((theta + std::f32::consts::PI) * 7.0) as u32;
            let edge_n = (hash_u32(ang_idx ^ seed, 91) & 0xFF) as f32 / 255.0;
            let edge = 0.93 + edge_n * 0.11;
            if d > edge {
                continue;
            }
            // Ragged holes open up as the impact flash breaks apart.
            let cell = hash_u32((x as u32) / 2 + seed, (y as u32) / 2 + 31);
            let cell_roll = (cell & 0xFFFF) as f32 / 65535.0;
            let hole_thresh = 0.13 + 0.52 * t;
            if cell_roll < hole_thresh {
                continue;
            }
            if t > 0.38 && d < 0.45 + 0.22 * ((cell >> 16) & 1) as f32 {
                continue;
            }
            let shade = (hash_u32(x as u32 ^ 17, y as u32 ^ seed) & 0xFF) as f32 / 255.0;
            // A turquoise underside keeps the white cap readable over bright shoals.
            let underside = d > 0.68 && dy > 0.0;
            let col = if underside {
                if shade > 0.42 { 'S' } else { 'C' }
            } else if d > 0.80 && shade < 0.30 {
                'S'
            } else if shade > 0.35 {
                'F'
            } else {
                'W'
            };
            set_px(&mut px, w as usize, x as usize, y as usize, palette_rgba(col));
        }
    }
    px
}

fn push_generated_set(
    raw: &mut Vec<RawSprite>,
    names: &[(&'static str, u16, u16)],
    seed: u32,
    impact: bool,
) {
    let stages = names.len();
    for (i, &(name, w, h)) in names.iter().enumerate() {
        let pixels = if impact {
            gen_impact(w, h, i, stages, seed)
        } else {
            gen_ring(w, h, i, stages, seed)
        };
        raw.push(RawSprite {
            name,
            w,
            h,
            pixels,
        });
    }
}

fn build_raw_sprites() -> Vec<RawSprite> {
    let mut raw: Vec<RawSprite> = ASCII_SPRITES
        .iter()
        .map(|&(name, rows)| parse_ascii(name, rows))
        .collect();

    // Pre-drawn ring stages (small / medium / heavy / bubble-pop).
    push_generated_set(
        &mut raw,
        &[
            ("ring_a0", 13, 9),
            ("ring_a1", 17, 11),
            ("ring_a2", 21, 13),
            ("ring_a3", 25, 15),
        ],
        0x00A1_CE01,
        false,
    );
    push_generated_set(
        &mut raw,
        &[
            ("ring_b0", 25, 17),
            ("ring_b1", 29, 19),
            ("ring_b2", 33, 21),
            ("ring_b3", 37, 23),
            ("ring_b4", 41, 25),
        ],
        0x00B0_0002,
        false,
    );
    push_generated_set(
        &mut raw,
        &[
            ("ring_c0", 41, 27),
            ("ring_c1", 45, 29),
            ("ring_c2", 49, 31),
            ("ring_c3", 53, 33),
            ("ring_c4", 55, 35),
            ("ring_c5", 57, 37),
            ("ring_c6", 59, 39),
            ("ring_c7", 61, 39),
        ],
        0x00C0_0003,
        false,
    );
    push_generated_set(
        &mut raw,
        &[("ring_pop0", 7, 5), ("ring_pop1", 11, 7)],
        0x00D0_0004,
        false,
    );

    // Impact flashes.
    push_generated_set(
        &mut raw,
        &[("impact_s0", 13, 9), ("impact_s1", 13, 9)],
        0x0010_0005,
        true,
    );
    push_generated_set(
        &mut raw,
        &[("impact_m0", 25, 17), ("impact_m1", 25, 17)],
        0x0020_0006,
        true,
    );
    push_generated_set(
        &mut raw,
        &[("impact_l0", 41, 27), ("impact_l1", 41, 27)],
        0x0030_0007,
        true,
    );

    raw
}

#[derive(Clone, Copy, Debug)]
struct AtlasFrame {
    x: u16,
    y: u16,
    w: u16,
    h: u16,
}

impl AtlasFrame {
    fn rect(&self) -> Rect {
        Rect::new(
            self.x as f32,
            self.y as f32,
            (self.x + self.w) as f32,
            (self.y + self.h) as f32,
        )
    }
}

struct AtlasData {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    frames: HashMap<&'static str, AtlasFrame>,
}

const ATLAS_WIDTH: u16 = 256;
const ATLAS_PAD: u16 = 1;

fn pack_atlas(raw: Vec<RawSprite>) -> AtlasData {
    let mut order: Vec<usize> = (0..raw.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(raw[i].h), std::cmp::Reverse(raw[i].w)));

    let mut placed: Vec<Option<(u16, u16)>> = vec![None; raw.len()];
    let mut x = ATLAS_PAD;
    let mut y = ATLAS_PAD;
    let mut shelf_h = 0u16;
    for &i in &order {
        let s = &raw[i];
        if x + s.w + ATLAS_PAD > ATLAS_WIDTH {
            x = ATLAS_PAD;
            y += shelf_h + ATLAS_PAD;
            shelf_h = 0;
        }
        placed[i] = Some((x, y));
        x += s.w + ATLAS_PAD;
        shelf_h = shelf_h.max(s.h);
    }

    let width = ATLAS_WIDTH.max(1);
    let height = (y + shelf_h + ATLAS_PAD).max(1);
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let mut frames = HashMap::new();
    for (i, s) in raw.iter().enumerate() {
        let (fx, fy) = placed[i].unwrap_or((0, 0));
        for row in 0..s.h as usize {
            let src = row * s.w as usize * 4;
            let dst = ((fy as usize + row) * width as usize + fx as usize) * 4;
            rgba[dst..dst + s.w as usize * 4].copy_from_slice(&s.pixels[src..src + s.w as usize * 4]);
        }
        frames.insert(
            s.name,
            AtlasFrame {
                x: fx,
                y: fy,
                w: s.w,
                h: s.h,
            },
        );
    }
    AtlasData {
        width: width as u32,
        height: height as u32,
        rgba,
        frames,
    }
}

fn build_atlas_data() -> AtlasData {
    pack_atlas(build_raw_sprites())
}

fn make_atlas_image(data: &AtlasData) -> Image {
    let mut img = Image::new(
        Extent3d {
            width: data.width,
            height: data.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data.rgba.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("particle_atlas_nearest".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    img
}

// ============================================================================
// ANIMATIONS (frame sequences + integer cadence)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnchorMode {
    /// Bottom-centre sits on the particle's ground cell (droplets, petals, mist).
    Base,
    /// Sprite centre sits on the particle's ground cell (rings, impacts, sparkles).
    Center,
}

#[derive(Debug)]
struct Anim {
    frames: &'static [&'static str],
    fps: f32,
    looping: bool,
    anchor: AnchorMode,
}

impl Anim {
    fn duration(&self) -> f32 {
        if self.fps <= 0.0 {
            0.0
        } else {
            self.frames.len() as f32 / self.fps
        }
    }

    fn frame_index(&self, age: f32) -> usize {
        let n = self.frames.len();
        if n == 0 || self.fps <= 0.0 {
            return 0;
        }
        let raw = (age.max(0.0) * self.fps).floor() as usize;
        if self.looping {
            raw % n
        } else {
            raw.min(n - 1)
        }
    }
}

macro_rules! def_anim {
    ($name:ident, [$($frame:literal),+ $(,)?], $fps:expr, $looping:expr, $anchor:ident) => {
        static $name: Anim = Anim {
            frames: &[$($frame),+],
            fps: $fps,
            looping: $looping,
            anchor: AnchorMode::$anchor,
        };
    };
}

// droplets
def_anim!(DROP_TINY, ["drop_1"], 0.0, false, Base);
def_anim!(DROP_S, ["drop_2a"], 0.0, false, Base);
def_anim!(DROP_M, ["drop_2b"], 0.0, false, Base);
def_anim!(DROP_L, ["drop_3"], 0.0, false, Base);
def_anim!(DROP_XL, ["drop_4"], 0.0, false, Base);
// crown spikes
def_anim!(STREAK_S, ["streak_s"], 0.0, false, Base);
def_anim!(STREAK_M, ["streak_m"], 0.0, false, Base);
def_anim!(STREAK_L, ["streak_l"], 0.0, false, Base);
// surface flecks
def_anim!(
    FLECK_BIG,
    ["fleck_4", "fleck_0", "fleck_2", "fleck_3"],
    8.0,
    false,
    Center
);
def_anim!(FLECK_SMALL, ["fleck_2", "fleck_3"], 8.0, false, Center);
def_anim!(PIP, ["fleck_4", "fleck_2", "fleck_3"], 12.0, false, Center);
// drifting foam riding the river current (looping shimmer)
def_anim!(
    FLOAT_FOAM,
    ["fleck_4", "fleck_0", "fleck_2", "fleck_3"],
    8.0,
    true,
    Center
);
// wading / swimming wake crests
def_anim!(
    WAKE_BIG,
    ["wake_0", "wake_1", "wake_2", "wake_3", "wake_4"],
    8.0,
    false,
    Center
);
def_anim!(WAKE_SMALL, ["wake_2", "wake_3", "wake_4"], 8.0, false, Center);
// boot prints (static frames; the kind steps through stages 0-3 as they crumble)
def_anim!(PRINT_D_V0, ["print_d_v0"], 0.0, false, Center);
def_anim!(PRINT_D_V1, ["print_d_v1"], 0.0, false, Center);
def_anim!(PRINT_D_V2, ["print_d_v2"], 0.0, false, Center);
def_anim!(PRINT_D_V3, ["print_d_v3"], 0.0, false, Center);
def_anim!(PRINT_D_H0, ["print_d_h0"], 0.0, false, Center);
def_anim!(PRINT_D_H1, ["print_d_h1"], 0.0, false, Center);
def_anim!(PRINT_D_H2, ["print_d_h2"], 0.0, false, Center);
def_anim!(PRINT_D_H3, ["print_d_h3"], 0.0, false, Center);
def_anim!(PRINT_W_V0, ["print_w_v0"], 0.0, false, Center);
def_anim!(PRINT_W_V1, ["print_w_v1"], 0.0, false, Center);
def_anim!(PRINT_W_V2, ["print_w_v2"], 0.0, false, Center);
def_anim!(PRINT_W_V3, ["print_w_v3"], 0.0, false, Center);
def_anim!(PRINT_W_H0, ["print_w_h0"], 0.0, false, Center);
def_anim!(PRINT_W_H1, ["print_w_h1"], 0.0, false, Center);
def_anim!(PRINT_W_H2, ["print_w_h2"], 0.0, false, Center);
def_anim!(PRINT_W_H3, ["print_w_h3"], 0.0, false, Center);
// kicked-up sand grains
def_anim!(GRAIN_LIGHT, ["grain_0"], 0.0, false, Base);
def_anim!(GRAIN_MID, ["grain_1"], 0.0, false, Base);
def_anim!(GRAIN_REST, ["grain_2"], 0.0, false, Base);
// sparkles
def_anim!(
    SPARK_5,
    ["spark_1", "spark_plus", "spark_star", "spark_plus", "spark_1s"],
    10.0,
    false,
    Center
);
def_anim!(GLINT, ["spark_1", "spark_plus", "spark_1s"], 10.0, false, Center);
def_anim!(GLINT_S, ["spark_1", "spark_1s"], 8.0, false, Center);
// pre-drawn ripples
def_anim!(
    RING_S,
    ["ring_a0", "ring_a1", "ring_a2", "ring_a3"],
    8.0,
    false,
    Center
);
def_anim!(
    RING_M,
    ["ring_b0", "ring_b1", "ring_b2", "ring_b3", "ring_b4"],
    8.0,
    false,
    Center
);
def_anim!(
    RING_L,
    [
        "ring_c0", "ring_c1", "ring_c2", "ring_c3", "ring_c4", "ring_c5", "ring_c6", "ring_c7"
    ],
    8.0,
    false,
    Center
);
def_anim!(RING_POP, ["ring_pop0", "ring_pop1"], 10.0, false, Center);
// impacts
def_anim!(IMPACT_S, ["impact_s0", "impact_s1"], 12.0, false, Center);
def_anim!(IMPACT_M, ["impact_m0", "impact_m1"], 12.0, false, Center);
def_anim!(IMPACT_L, ["impact_l0", "impact_l1"], 12.0, false, Center);
// waterfall mist
def_anim!(MIST_A, ["mist_a0", "mist_a1"], 8.0, false, Base);
def_anim!(MIST_B, ["mist_b0", "mist_b1"], 8.0, false, Base);
def_anim!(MIST_C, ["mist_c0", "mist_c1"], 8.0, false, Base);
// petals
def_anim!(
    PETAL_TUMBLE,
    ["petal_a", "petal_b", "petal_c", "petal_b"],
    8.0,
    true,
    Base
);
def_anim!(PETAL_FLOAT, ["petal_a", "petal_f1"], 4.0, true, Base);
def_anim!(PETAL_OUT, ["petal_out", "petal_c"], 8.0, false, Base);
def_anim!(
    PETAL_CR_TUMBLE,
    ["petal_cr_a", "petal_cr_b", "petal_cr_c", "petal_cr_b"],
    8.0,
    true,
    Base
);
def_anim!(PETAL_CR_FLOAT, ["petal_cr_a", "petal_cr_f1"], 4.0, true, Base);
def_anim!(PETAL_CR_OUT, ["petal_cr_out", "petal_cr_c"], 8.0, false, Base);
// leaves
def_anim!(
    LEAF_TUMBLE,
    ["leaf_a", "leaf_b", "leaf_c", "leaf_b"],
    8.0,
    true,
    Base
);
def_anim!(LEAF_FLOAT, ["leaf_a", "leaf_f1"], 4.0, true, Base);
def_anim!(LEAF_OUT, ["leaf_out", "leaf_c"], 8.0, false, Base);
// fireflies
def_anim!(FLY_CORE, ["fly_core"], 0.0, false, Base);
def_anim!(FLY_DIM, ["fly_dim"], 0.0, false, Base);
def_anim!(FLY_PLUS, ["fly_plus"], 0.0, false, Base);
// bubbles
def_anim!(BUBBLE_S, ["bubble_s"], 0.0, false, Base);
def_anim!(BUBBLE_M, ["bubble_m"], 0.0, false, Base);

#[cfg(test)]
const ALL_ANIMS: &[&Anim] = &[
    &DROP_TINY,
    &DROP_S,
    &DROP_M,
    &DROP_L,
    &DROP_XL,
    &STREAK_S,
    &STREAK_M,
    &STREAK_L,
    &FLECK_BIG,
    &FLECK_SMALL,
    &PIP,
    &FLOAT_FOAM,
    &WAKE_BIG,
    &WAKE_SMALL,
    &PRINT_D_V0,
    &PRINT_D_V1,
    &PRINT_D_V2,
    &PRINT_D_V3,
    &PRINT_D_H0,
    &PRINT_D_H1,
    &PRINT_D_H2,
    &PRINT_D_H3,
    &PRINT_W_V0,
    &PRINT_W_V1,
    &PRINT_W_V2,
    &PRINT_W_V3,
    &PRINT_W_H0,
    &PRINT_W_H1,
    &PRINT_W_H2,
    &PRINT_W_H3,
    &GRAIN_LIGHT,
    &GRAIN_MID,
    &GRAIN_REST,
    &SPARK_5,
    &GLINT,
    &GLINT_S,
    &RING_S,
    &RING_M,
    &RING_L,
    &RING_POP,
    &IMPACT_S,
    &IMPACT_M,
    &IMPACT_L,
    &MIST_A,
    &MIST_B,
    &MIST_C,
    &PETAL_TUMBLE,
    &PETAL_FLOAT,
    &PETAL_OUT,
    &PETAL_CR_TUMBLE,
    &PETAL_CR_FLOAT,
    &PETAL_CR_OUT,
    &LEAF_TUMBLE,
    &LEAF_FLOAT,
    &LEAF_OUT,
    &FLY_CORE,
    &FLY_DIM,
    &FLY_PLUS,
    &BUBBLE_S,
    &BUBBLE_M,
];

// ============================================================================
// PARTICLE WORLD (pure, renderer-independent)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropClass {
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrintSurface {
    Dry,
    Wet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrintAxis {
    /// Base print points down the screen (toes at the bottom).
    Vertical,
    /// Base print points right (toes on the right).
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DriftKind {
    PetalPink,
    PetalCream,
    Leaf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FloatKind {
    Petal,
    Leaf,
    Foam,
}

fn float_anim(kind: FloatKind) -> &'static Anim {
    match kind {
        FloatKind::Petal => &PETAL_FLOAT,
        FloatKind::Leaf => &LEAF_FLOAT,
        FloatKind::Foam => &FLOAT_FOAM,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    /// Boot prints sunk into sand: baked into the terrain texture, never sprites.
    Ground,
    /// Ripples, flecks, floating petals and bubbles: below the player's feet.
    Surface,
    /// Airborne droplets, crowns, sparkles and fireflies: y-sorted against actors.
    Air,
    /// Waterfall mist, kept behind actors near the falls.
    Mist,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Drop {
        class: DropClass,
    },
    Spike {
        class: DropClass,
        split: bool,
    },
    Impact,
    Ring,
    Fleck,
    Sparkle,
    Mist,
    Drift {
        variant: DriftKind,
        phase: f32,
        landed: bool,
        out_at: f32,
    },
    Firefly {
        home: Vec2,
        base_z: f32,
        phase: f32,
        blink: f32,
        period: f32,
        speed: f32,
    },
    Bubble {
        wobble: f32,
    },
    /// Petal, leaf or foam fleck carried by the river current (8 FPS ticks).
    RiverFloat { phase: f32 },
    /// Shaped boot print in sand; steps through fresh -> settled -> eroded -> sparse.
    Footprint {
        surface: PrintSurface,
        axis: PrintAxis,
    },
    /// Sand grain kicked up by a footstep; arcs, settles, then fades out.
    Grain { resting: bool },
    /// White-topped thread of water sliding down the Cenote fall face (staggered columns).
    FallStreak,
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    kind: Kind,
    pos: Vec2,
    z: f32,
    vel: Vec2,
    vz: f32,
    age: f32,
    ttl: f32,
    tick: i32,
    anim: &'static Anim,
    layer: Layer,
    flip_x: bool,
    flip_y: bool,
}

impl Particle {
    #[allow(clippy::too_many_arguments)]
    fn new(
        kind: Kind,
        pos: Vec2,
        z: f32,
        vel: Vec2,
        vz: f32,
        anim: &'static Anim,
        layer: Layer,
        delay: f32,
        life: f32,
    ) -> Self {
        Self {
            kind,
            pos,
            z,
            vel,
            vz,
            age: -delay,
            ttl: delay + life,
            tick: -1,
            anim,
            layer,
            flip_x: false,
            flip_y: false,
        }
    }

    fn one_shot(
        kind: Kind,
        pos: Vec2,
        z: f32,
        anim: &'static Anim,
        layer: Layer,
        delay: f32,
        vel: Vec2,
        vz: f32,
    ) -> Self {
        Self::new(
            kind,
            pos,
            z,
            vel,
            vz,
            anim,
            layer,
            delay,
            anim.duration() + 0.021,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ripple {
    x: f32,
    y: f32,
    radius: f32,
    strength: f32,
}

pub trait SurfaceView {
    fn kind_at(&self, vx: f32, vy: f32) -> TileKind;
    fn depth_at(&self, vx: f32, vy: f32) -> f32;
    /// `(flow_x, flow_y, speed)` at a view position; zero in still water.
    fn flow_at(&self, _vx: f32, _vy: f32) -> (f32, f32, f32) {
        (0.0, 0.0, 0.0)
    }
    /// Live Beach swash run-up reach (view px up the sand) at this column; zero off the beach.
    fn swash_reach_at(&self, _vx: f32) -> f32 {
        0.0
    }
    /// Live Cenote waterfall falling-stream energy (0..1) at a view spot; zero off the fall.
    fn waterfall_flow_at(&self, _vx: f32, _vy: f32) -> f32 {
        0.0
    }
}

struct SimSurface<'a>(&'a WaterSim);

impl SurfaceView for SimSurface<'_> {
    fn kind_at(&self, vx: f32, vy: f32) -> TileKind {
        let ix = vx.round() as i32;
        let iy = vy.round() as i32;
        if !self.0.in_view_bounds(ix, iy) {
            return TileKind::CliffWall;
        }
        self.0.view_kinds[self.0.vidx(ix as usize, iy as usize)]
    }

    fn depth_at(&self, vx: f32, vy: f32) -> f32 {
        let ix = vx.round() as i32;
        let iy = vy.round() as i32;
        if !self.0.in_view_bounds(ix, iy) {
            return 0.0;
        }
        self.0.view_depth[self.0.vidx(ix as usize, iy as usize)]
    }

    fn flow_at(&self, vx: f32, vy: f32) -> (f32, f32, f32) {
        self.0.sample_flow_view(vx, vy)
    }

    fn swash_reach_at(&self, vx: f32) -> f32 {
        self.0.beach_swash_reach_at(vx)
    }

    fn waterfall_flow_at(&self, vx: f32, vy: f32) -> f32 {
        self.0.waterfall_flow_view(vx, vy)
    }
}

fn is_open_water(surface: &dyn SurfaceView, x: f32, y: f32) -> bool {
    surface.kind_at(x, y) == TileKind::Water && surface.depth_at(x, y) > 0.01
}

fn drop_anim_for(class: DropClass) -> &'static Anim {
    match class {
        DropClass::Tiny => &DROP_TINY,
        DropClass::Small => &DROP_S,
        DropClass::Medium => &DROP_M,
        DropClass::Large => &DROP_L,
        DropClass::Huge => &DROP_XL,
    }
}

fn streak_anim_for(class: DropClass) -> &'static Anim {
    match class {
        DropClass::Tiny | DropClass::Small => &STREAK_S,
        DropClass::Medium => &STREAK_M,
        DropClass::Large | DropClass::Huge => &STREAK_L,
    }
}

fn print_anim(surface: PrintSurface, axis: PrintAxis, stage: usize) -> &'static Anim {
    match (surface, axis, stage.min(3)) {
        (PrintSurface::Dry, PrintAxis::Vertical, 0) => &PRINT_D_V0,
        (PrintSurface::Dry, PrintAxis::Vertical, 1) => &PRINT_D_V1,
        (PrintSurface::Dry, PrintAxis::Vertical, 2) => &PRINT_D_V2,
        (PrintSurface::Dry, PrintAxis::Vertical, _) => &PRINT_D_V3,
        (PrintSurface::Dry, PrintAxis::Horizontal, 0) => &PRINT_D_H0,
        (PrintSurface::Dry, PrintAxis::Horizontal, 1) => &PRINT_D_H1,
        (PrintSurface::Dry, PrintAxis::Horizontal, 2) => &PRINT_D_H2,
        (PrintSurface::Dry, PrintAxis::Horizontal, _) => &PRINT_D_H3,
        (PrintSurface::Wet, PrintAxis::Vertical, 0) => &PRINT_W_V0,
        (PrintSurface::Wet, PrintAxis::Vertical, 1) => &PRINT_W_V1,
        (PrintSurface::Wet, PrintAxis::Vertical, 2) => &PRINT_W_V2,
        (PrintSurface::Wet, PrintAxis::Vertical, _) => &PRINT_W_V3,
        (PrintSurface::Wet, PrintAxis::Horizontal, 0) => &PRINT_W_H0,
        (PrintSurface::Wet, PrintAxis::Horizontal, 1) => &PRINT_W_H1,
        (PrintSurface::Wet, PrintAxis::Horizontal, 2) => &PRINT_W_H2,
        (PrintSurface::Wet, PrintAxis::Horizontal, _) => &PRINT_W_H3,
    }
}

/// Crumble stage of a boot print at `age` seconds into its lifetime.
fn footprint_stage(surface: PrintSurface, age: f32, ttl: f32) -> usize {
    match surface {
        PrintSurface::Dry => {
            if age < 0.12 {
                0
            } else if age < ttl * 0.62 {
                1
            } else if age < ttl * 0.85 {
                2
            } else {
                3
            }
        }
        PrintSurface::Wet => {
            if age < 1.0 {
                0
            } else if age < ttl * 0.55 {
                1
            } else if age < ttl * 0.82 {
                2
            } else {
                3
            }
        }
    }
}

/// ASCII pixel rows for a named frame in the particle atlas.
fn ascii_rows(name: &str) -> Option<&'static [&'static str]> {
    ASCII_SPRITES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, rows)| *rows)
}

/// Base print sprites are right-foot prints pointing down (vertical) or right
/// (horizontal). Mirror them per foot and per heading to get the other three.
fn footstep_flips(dir: Vec2, side: f32) -> (PrintAxis, bool, bool) {
    if dir.y.abs() >= dir.x.abs() {
        (PrintAxis::Vertical, side > 0.0, dir.y < 0.0)
    } else {
        (PrintAxis::Horizontal, dir.x < 0.0, side > 0.0)
    }
}

fn drift_fall_anim(variant: DriftKind) -> &'static Anim {
    match variant {
        DriftKind::PetalPink => &PETAL_TUMBLE,
        DriftKind::PetalCream => &PETAL_CR_TUMBLE,
        DriftKind::Leaf => &LEAF_TUMBLE,
    }
}

fn drift_float_anim(variant: DriftKind) -> &'static Anim {
    match variant {
        DriftKind::PetalPink => &PETAL_FLOAT,
        DriftKind::PetalCream => &PETAL_CR_FLOAT,
        DriftKind::Leaf => &LEAF_FLOAT,
    }
}

fn drift_out_anim(variant: DriftKind) -> &'static Anim {
    match variant {
        DriftKind::PetalPink => &PETAL_OUT,
        DriftKind::PetalCream => &PETAL_CR_OUT,
        DriftKind::Leaf => &LEAF_OUT,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SplashStyle {
    /// Small entry splash (stepping into water, push-off, wake flourishes).
    Small,
    /// Left click ripple.
    Click,
    /// Jump landing in water.
    Landing,
    /// Right click heavy burst.
    Heavy,
}

/// The existing producers describe splashes by `(count, speed, ring_scale)`;
/// classify them without touching the water/player/waterflock modules.
fn classify_splash(burst: &SplashBurstEvent) -> SplashStyle {
    if burst.ring_scale >= 1.25 {
        SplashStyle::Heavy
    } else if burst.ring_scale > 0.0 {
        SplashStyle::Click
    } else if burst.count >= 8 || burst.speed >= 40.0 {
        SplashStyle::Landing
    } else {
        SplashStyle::Small
    }
}

#[derive(Clone, Copy, Debug)]
struct AmbientTimers {
    mist: f32,
    spray: f32,
    petal: f32,
    leaf: f32,
    glint: f32,
    bubble: f32,
    firefly: f32,
    river_float: f32,
    boulder_spray: f32,
    shore_break: f32,
    wf_streak: f32,
    wf_froth: f32,
}

impl AmbientTimers {
    fn for_scene(scene: WaterSceneKind) -> Self {
        let mut t = Self {
            mist: 0.0,
            spray: 0.0,
            petal: 0.0,
            leaf: 0.0,
            glint: 0.45,
            bubble: 1.6,
            firefly: 0.6,
            river_float: 0.0,
            boulder_spray: 0.0,
            shore_break: 0.0,
            wf_streak: 0.0,
            wf_froth: 0.0,
        };
        match scene {
            WaterSceneKind::Cenote => {
                t.mist = 0.05;
                t.spray = 0.10;
                t.petal = 1.4;
                t.leaf = 5.5;
                t.firefly = 0.2;
                t.wf_streak = 0.02;
                t.wf_froth = 0.06;
            }
            WaterSceneKind::River => {
                t.river_float = 0.08;
                t.boulder_spray = 0.10;
                t.firefly = 0.5;
            }
            WaterSceneKind::Beach => {
                // `boulder_spray` drives boulder sea-spray, `spray` drives ambient shoreline
                // surf flecks and `shore_break` paces the wave-synchronized breaking-surf spray.
                t.boulder_spray = 0.10;
                t.spray = 0.28;
                t.shore_break = 0.05;
                t.glint = 0.32;
                t.bubble = 2.2;
            }
            WaterSceneKind::Pond => {
                // Still pond: drifting blossom petals, rare shore leaves, glints, bubbles
                // and twilight fireflies — no waterfall mist or surf spray.
                t.petal = 1.6;
                t.leaf = 5.0;
                t.glint = 0.40;
                t.bubble = 1.8;
                t.firefly = 0.25;
            }
            WaterSceneKind::Swamp => {
                // Stagnant mire: low marsh mist, bog-gas bubbles, drifting leaves and a
                // thick twilight firefly swarm — no petals, waterfall spray or sun glints.
                t.mist = 0.35;
                t.leaf = 3.5;
                t.glint = 99.0;
                t.bubble = 0.8;
                t.firefly = 0.15;
            }
            WaterSceneKind::Ocean => {
                // Open ocean: sun glints, sparse wind-blown spray flecks and deep bubbles —
                // no petals, leaves, fireflies, shore foam or waterfall mist.
                t.spray = 0.7;
                t.glint = 0.26;
                t.bubble = 2.8;
                t.firefly = 99.0;
            }
        }
        t
    }
}

#[derive(Debug)]
struct Tracker {
    prev_player_pos: Option<Vec2>,
    prev_jump_z: f32,
    wade_dist_accum: f32,
    wade_step_left: bool,
    swim_idle_timer: f32,
    land_dist_accum: f32,
    land_step_left: bool,
    wet_prints_left: u8,
    was_in_water: bool,
    prev_fish_panic: Vec<f32>,
    drag_last: Option<Vec2>,
    drag_accum: f32,
}

const FIREFLY_ZONES: &[(f32, f32, f32, f32)] = &[
    (92.0, 198.0, 60.0, 92.0),
    (330.0, 430.0, 60.0, 96.0),
    (68.0, 150.0, 118.0, 216.0),
    (404.0, 460.0, 118.0, 226.0),
    (160.0, 392.0, 222.0, 252.0),
];

#[derive(Resource)]
pub struct ParticleState {
    particles: Vec<Particle>,
    rng: u64,
    scene_revision: u64,
    timers: AmbientTimers,
    tracker: Tracker,
}

impl Default for ParticleState {
    fn default() -> Self {
        Self {
            particles: Vec::with_capacity(MAX_PARTICLES),
            rng: 0x1357_9BDF_2468_ACE1,
            scene_revision: 0,
            timers: AmbientTimers::for_scene(WaterSceneKind::default()),
            tracker: Tracker::default(),
        }
    }
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            prev_player_pos: None,
            prev_jump_z: 0.0,
            wade_dist_accum: 0.0,
            wade_step_left: false,
            swim_idle_timer: 0.0,
            land_dist_accum: 0.0,
            land_step_left: false,
            wet_prints_left: 0,
            was_in_water: false,
            prev_fish_panic: Vec::new(),
            drag_last: None,
            drag_accum: 0.0,
        }
    }
}

fn next_rand(rng: &mut u64) -> f32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *rng = x;
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

fn rand_range(rng: &mut u64, a: f32, b: f32) -> f32 {
    a + (b - a) * next_rand(rng)
}

impl ParticleState {
    /// Drop every live particle and restart timers/trackers when the scene changes.
    fn sync_scene(&mut self, scene_revision: u64, scene_kind: WaterSceneKind) {
        if self.scene_revision == scene_revision {
            return;
        }
        self.scene_revision = scene_revision;
        self.particles.clear();
        self.timers = AmbientTimers::for_scene(scene_kind);
        self.tracker = Tracker::default();
    }

    // ---- low level helpers ----

    fn push(&mut self, p: Particle) {
        if self.particles.len() < MAX_PARTICLES {
            self.particles.push(p);
        }
    }

    fn emit_impact(&mut self, anim: &'static Anim, x: f32, y: f32, delay: f32) {
        self.push(Particle::one_shot(
            Kind::Impact,
            Vec2::new(x, y),
            0.0,
            anim,
            Layer::Surface,
            delay,
            Vec2::ZERO,
            0.0,
        ));
    }

    fn emit_ring(&mut self, anim: &'static Anim, x: f32, y: f32, delay: f32) {
        self.push(Particle::one_shot(
            Kind::Ring,
            Vec2::new(x, y),
            0.0,
            anim,
            Layer::Surface,
            delay,
            Vec2::ZERO,
            0.0,
        ));
    }

    fn emit_pip(&mut self, x: f32, y: f32, delay: f32) {
        self.push(Particle::one_shot(
            Kind::Sparkle,
            Vec2::new(x, y),
            0.0,
            &PIP,
            Layer::Surface,
            delay,
            Vec2::ZERO,
            0.0,
        ));
    }

    fn emit_ring_pop(&mut self, x: f32, y: f32, delay: f32) {
        self.push(Particle::one_shot(
            Kind::Ring,
            Vec2::new(x, y),
            0.0,
            &RING_POP,
            Layer::Surface,
            delay,
            Vec2::ZERO,
            0.0,
        ));
    }

    fn emit_sparkle(&mut self, x: f32, y: f32, z: f32, delay: f32) {
        let anim: &'static Anim = if next_rand(&mut self.rng) < 0.7 {
            &SPARK_5
        } else {
            &GLINT
        };
        let vel = Vec2::new(
            rand_range(&mut self.rng, -5.0, 5.0),
            rand_range(&mut self.rng, -3.0, 3.0) * PERSPECTIVE_Y_SCALE,
        );
        let vz = rand_range(&mut self.rng, 4.0, 10.0);
        let life = anim.duration() + 0.02;
        self.push(Particle::new(
            Kind::Sparkle,
            Vec2::new(x, y),
            z,
            vel,
            vz,
            anim,
            Layer::Air,
            delay,
            life,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_fleck(
        &mut self,
        x: f32,
        y: f32,
        r_min: f32,
        r_max: f32,
        spd_min: f32,
        spd_max: f32,
        delay: f32,
    ) {
        let ang = next_rand(&mut self.rng) * TAU;
        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
        let r = rand_range(&mut self.rng, r_min, r_max);
        let spd = rand_range(&mut self.rng, spd_min, spd_max);
        let anim: &'static Anim = if next_rand(&mut self.rng) < 0.55 {
            &FLECK_BIG
        } else {
            &FLECK_SMALL
        };
        let life = anim.duration() + 0.02;
        self.push(Particle::new(
            Kind::Fleck,
            Vec2::new(x + dir.x * r, y + dir.y * r),
            0.0,
            dir * spd,
            0.0,
            anim,
            Layer::Surface,
            delay,
            life,
        ));
    }

    fn emit_drop(
        &mut self,
        x: f32,
        y: f32,
        z: f32,
        vel: Vec2,
        vz: f32,
        class: DropClass,
        delay: f32,
    ) {
        self.push(Particle::new(
            Kind::Drop { class },
            Vec2::new(x, y),
            z,
            vel,
            vz,
            drop_anim_for(class),
            Layer::Air,
            delay,
            3.0,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_spike(
        &mut self,
        x: f32,
        y: f32,
        vel: Vec2,
        vz: f32,
        class: DropClass,
        split: bool,
        delay: f32,
    ) {
        self.push(Particle::new(
            Kind::Spike { class, split },
            Vec2::new(x, y),
            0.0,
            vel,
            vz,
            streak_anim_for(class),
            Layer::Air,
            delay,
            3.5,
        ));
    }

    fn emit_bubbles(&mut self, x: f32, y: f32, count: usize, spread: f32) {
        for _ in 0..count {
            let ang = next_rand(&mut self.rng) * TAU;
            let r = next_rand(&mut self.rng) * spread;
            let pos = Vec2::new(x + ang.cos() * r, y + ang.sin() * r * PERSPECTIVE_Y_SCALE);
            let anim: &'static Anim = if next_rand(&mut self.rng) < 0.5 {
                &BUBBLE_S
            } else {
                &BUBBLE_M
            };
            let life = rand_range(&mut self.rng, 0.8, 1.4);
            let vz = rand_range(&mut self.rng, 8.0, 12.0);
            let wobble = next_rand(&mut self.rng) * TAU;
            self.push(Particle::new(
                Kind::Bubble { wobble },
                pos,
                0.0,
                Vec2::ZERO,
                vz,
                anim,
                Layer::Surface,
                0.0,
                life,
            ));
        }
    }

    // ---- splash compositions ----

    /// Dramatic synchronized wave-smashing-into-boulder plume:
    /// tall vertical crown spikes, wide ballistic droplet shower fanning over the rock,
    /// billowing sea-mist clouds, expanding rings, flecks, and sunlit sparkles.
    fn emit_rock_smash(&mut self, ev: &RockSmashEvent) {
        let strength = ev.strength.clamp(0.7, 1.35);
        let nose_x = ev.bx;
        let nose_y = ev.by + ev.bry + 1.0;

        // 1. Waterline crash flash + staggered expanding rings at the boulder nose
        self.emit_impact(&IMPACT_M, nose_x, nose_y, 0.0);
        self.emit_ring(&RING_M, nose_x, nose_y + 0.5, 0.0);
        self.emit_ring(&RING_S, nose_x - ev.brx * 0.45, nose_y - 1.2, 0.06);
        self.emit_ring(&RING_S, nose_x + ev.brx * 0.45, nose_y - 1.2, 0.06);

        // 2. Tall upward water crown shooting up the seaward rock face
        let jx = rand_range(&mut self.rng, -2.0, 2.0);
        let c_vx = rand_range(&mut self.rng, -4.0, 4.0);
        let c_vz = rand_range(&mut self.rng, 114.0, 138.0) * strength;
        self.emit_spike(
            nose_x + jx,
            nose_y - 1.5,
            Vec2::new(c_vx, -3.5 * PERSPECTIVE_Y_SCALE),
            c_vz,
            DropClass::Huge,
            false,
            0.0,
        );
        for side in [-1.0f32, 1.0] {
            let sx = nose_x + side * ev.brx * rand_range(&mut self.rng, 0.38, 0.72);
            let sy = nose_y - rand_range(&mut self.rng, 1.0, 3.2);
            let svx = side * rand_range(&mut self.rng, 14.0, 28.0);
            let svy = -rand_range(&mut self.rng, 5.0, 12.0) * PERSPECTIVE_Y_SCALE;
            let svz = rand_range(&mut self.rng, 88.0, 116.0) * strength;
            let sd = rand_range(&mut self.rng, 0.0, 0.04);
            self.emit_spike(sx, sy, Vec2::new(svx, svy), svz, DropClass::Large, false, sd);

            // Outer angled spray wing peeling past the boulder flank
            let wvx = side * rand_range(&mut self.rng, 22.0, 36.0);
            let wvy = -rand_range(&mut self.rng, 8.0, 18.0) * PERSPECTIVE_Y_SCALE;
            let wvz = rand_range(&mut self.rng, 68.0, 92.0) * strength;
            let wd = rand_range(&mut self.rng, 0.03, 0.08);
            self.emit_spike(
                nose_x + side * ev.brx * 0.92,
                ev.by + ev.bry * 0.45,
                Vec2::new(wvx, wvy),
                wvz,
                DropClass::Medium,
                false,
                wd,
            );
        }

        // 3. Realistic ballistic droplet fan (heavy drops near rock, fine spray soaring over!)
        let classes = [
            DropClass::Huge,
            DropClass::Large,
            DropClass::Large,
            DropClass::Large,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Small,
            DropClass::Small,
            DropClass::Small,
            DropClass::Small,
            DropClass::Tiny,
            DropClass::Tiny,
            DropClass::Tiny,
            DropClass::Tiny,
        ];
        for (i, class) in classes.into_iter().enumerate() {
            // Fan strongly upward & shoreward (-PI*0.92 .. -PI*0.08) so spray explodes over the boulder
            let spread = rand_range(&mut self.rng, -1.32, 1.32);
            let dir_x = spread.sin();
            let dir_y = -spread.cos().max(0.18) * PERSPECTIVE_Y_SCALE;
            let spd_base = match class {
                DropClass::Huge => rand_range(&mut self.rng, 18.0, 32.0),
                DropClass::Large => rand_range(&mut self.rng, 26.0, 48.0),
                DropClass::Medium => rand_range(&mut self.rng, 34.0, 62.0),
                DropClass::Small => rand_range(&mut self.rng, 42.0, 74.0),
                DropClass::Tiny => rand_range(&mut self.rng, 46.0, 82.0),
            };
            let vz = match class {
                DropClass::Huge => rand_range(&mut self.rng, 72.0, 96.0),
                DropClass::Large => rand_range(&mut self.rng, 84.0, 118.0),
                DropClass::Medium => rand_range(&mut self.rng, 92.0, 130.0),
                DropClass::Small => rand_range(&mut self.rng, 98.0, 138.0),
                DropClass::Tiny => rand_range(&mut self.rng, 86.0, 128.0),
            } * strength;
            let ox = rand_range(&mut self.rng, -ev.brx * 0.65, ev.brx * 0.65);
            let oy = rand_range(&mut self.rng, -1.5, 2.0);
            let delay = if i % 4 == 0 {
                rand_range(&mut self.rng, 0.04, 0.13)
            } else {
                rand_range(&mut self.rng, 0.0, 0.05)
            };
            self.emit_drop(
                nose_x + ox,
                nose_y + oy,
                0.5,
                Vec2::new(dir_x * spd_base, dir_y * spd_base),
                vz,
                class,
                delay,
            );
        }

        // 4. Billowing sea-mist plumes lingering briefly over the wet boulder
        for i in 0..4 {
            let anim: &'static Anim = match i % 3 {
                0 => &MIST_A,
                1 => &MIST_B,
                _ => &MIST_C,
            };
            let mx = nose_x + rand_range(&mut self.rng, -ev.brx * 0.68, ev.brx * 0.68);
            let my = nose_y - rand_range(&mut self.rng, 0.0, 3.5);
            let mz = rand_range(&mut self.rng, 0.8, 3.2);
            let vx = (mx - nose_x) * 1.15 + rand_range(&mut self.rng, -6.0, 6.0);
            let vy = -rand_range(&mut self.rng, 10.0, 18.0);
            let vz = rand_range(&mut self.rng, 10.0, 20.0) * strength;
            let life = rand_range(&mut self.rng, 0.52, 0.92);
            self.push(Particle::new(
                Kind::Mist,
                Vec2::new(mx, my),
                mz,
                Vec2::new(vx, vy),
                vz,
                anim,
                Layer::Mist,
                0.0,
                life,
            ));
        }

        // 5. Crisp sparkling flecks hanging at the spray crest
        for _ in 0..7 {
            let delay = rand_range(&mut self.rng, 0.0, 0.12);
            let fx = nose_x + rand_range(&mut self.rng, -ev.brx * 0.4, ev.brx * 0.4);
            self.emit_fleck(fx, nose_y - 1.0, 4.5, 13.5, 10.0, 17.0, delay);
        }
        for _ in 0..2 {
            let spx = nose_x + rand_range(&mut self.rng, -ev.brx * 0.55, ev.brx * 0.55);
            let spy = nose_y - rand_range(&mut self.rng, 2.0, 6.5);
            let spz = rand_range(&mut self.rng, 4.0, 11.0);
            let spd = rand_range(&mut self.rng, 0.02, 0.10);
            self.emit_sparkle(spx, spy, spz, spd);
        }
    }

    fn emit_burst(&mut self, burst: &SplashBurstEvent, _surface: &dyn SurfaceView) {
        let (x, y) = (burst.view_x, burst.view_y);
        match classify_splash(burst) {
            SplashStyle::Small => self.emit_small_splash(x, y, 1.0),
            SplashStyle::Click => self.emit_medium_splash(x, y, false),
            SplashStyle::Landing => self.emit_medium_splash(x, y, true),
            SplashStyle::Heavy => self.emit_heavy_splash(x, y),
        }
    }

    /// Small splash: two short crown spikes, a couple of drops, a small ring,
    /// a flash and a few drifting flecks.
    fn emit_small_splash(&mut self, x: f32, y: f32, strength: f32) {
        self.emit_impact(&IMPACT_S, x, y, 0.0);
        self.emit_ring(&RING_S, x, y, 0.0);

        // Centre plume plus two shorter side plumes.
        let jx = rand_range(&mut self.rng, -0.8, 0.8);
        let vz = rand_range(&mut self.rng, 86.0, 104.0) * strength;
        self.emit_spike(x + jx, y - 2.2, Vec2::new(0.0, -0.5), vz, DropClass::Large, false, 0.0);
        for side in [-1.0f32, 1.0] {
            let sx = x + side * rand_range(&mut self.rng, 3.0, 4.8);
            let sy = y + rand_range(&mut self.rng, -1.4, 0.8);
            let vz = rand_range(&mut self.rng, 68.0, 86.0) * strength;
            let vx = side * rand_range(&mut self.rng, 5.0, 10.0);
            let vy = rand_range(&mut self.rng, -1.0, 1.2);
            self.emit_spike(sx, sy, Vec2::new(vx, vy * PERSPECTIVE_Y_SCALE), vz, DropClass::Medium, false, 0.0);
        }

        let count = 4 + (next_rand(&mut self.rng) < 0.5) as usize;
        for i in 0..count {
            let ang = next_rand(&mut self.rng) * TAU;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
            let r = rand_range(&mut self.rng, 1.5, 5.0);
            let class = if i == 0 {
                DropClass::Large
            } else if i <= 2 {
                DropClass::Medium
            } else {
                DropClass::Small
            };
            let spd = rand_range(&mut self.rng, 16.0, 30.0) * strength;
            let vz = rand_range(&mut self.rng, 46.0, 68.0) * strength;
            self.emit_drop(x + dir.x * r, y + dir.y * r, 0.0, dir * spd, vz, class, 0.0);
        }

        for _ in 0..5 {
            let delay = rand_range(&mut self.rng, 0.0, 0.06);
            self.emit_fleck(x, y, 4.0, 8.5, 7.0, 11.0, delay);
        }
        if next_rand(&mut self.rng) < 0.4 {
            let sx = x + rand_range(&mut self.rng, -3.0, 3.0);
            let delay = rand_range(&mut self.rng, 0.0, 0.05);
            self.emit_sparkle(sx, y - 1.0, 2.0, delay);
        }
    }

    /// Left click / jump landing: five crown spikes, seven drops plus two
    /// delayed, main ring plus a smaller delayed ring, flecks and sparkles.
    fn emit_medium_splash(&mut self, x: f32, y: f32, landing: bool) {
        self.emit_impact(&IMPACT_M, x, y, 0.0);
        self.emit_ring(&RING_M, x, y, 0.0);
        self.emit_ring(&RING_S, x, y, 0.125);

        // Crown: tall centre-back plume, two side and two shorter front spikes.
        let jx = rand_range(&mut self.rng, -1.0, 1.0);
        let vx = rand_range(&mut self.rng, -3.0, 3.0);
        let vz = rand_range(&mut self.rng, 118.0, 140.0);
        self.emit_spike(x + jx, y - 6.0, Vec2::new(vx, -0.5), vz, DropClass::Huge, false, 0.0);
        for side in [-1.0f32, 1.0] {
            let sx = x + side * rand_range(&mut self.rng, 6.5, 9.0);
            let sy = y - rand_range(&mut self.rng, 0.5, 2.0);
            let vx = side * rand_range(&mut self.rng, 6.0, 13.0);
            let vz = rand_range(&mut self.rng, 96.0, 116.0);
            self.emit_spike(sx, sy, Vec2::new(vx, 0.0), vz, DropClass::Large, false, 0.0);
            let fx = x + side * rand_range(&mut self.rng, 3.0, 4.4);
            let fy = y + rand_range(&mut self.rng, 3.6, 5.2);
            let vx = side * rand_range(&mut self.rng, 4.0, 8.0);
            let vz = rand_range(&mut self.rng, 78.0, 98.0);
            self.emit_spike(fx, fy, Vec2::new(vx, 1.0), vz, DropClass::Medium, false, 0.0);
        }

        let classes = [
            DropClass::Huge,
            DropClass::Large,
            DropClass::Large,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Small,
            DropClass::Small,
            DropClass::Medium,
        ];
        for class in classes {
            let ang = next_rand(&mut self.rng) * TAU;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
            let r = rand_range(&mut self.rng, 2.2, 7.2);
            let spd = rand_range(&mut self.rng, 50.0, 84.0);
            let vz = rand_range(&mut self.rng, 62.0, 112.0);
            self.emit_drop(x + dir.x * r, y + dir.y * r, 0.0, dir * spd, vz, class, 0.0);
        }
        for i in 0..2 {
            let ang = next_rand(&mut self.rng) * TAU;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
            let class = if i == 0 {
                DropClass::Large
            } else {
                DropClass::Medium
            };
            let spd = rand_range(&mut self.rng, 46.0, 74.0);
            let vz = rand_range(&mut self.rng, 72.0, 100.0);
            self.emit_drop(x + dir.x * 2.4, y + dir.y * 2.4, 0.0, dir * spd, vz, class, 0.083);
        }

        for _ in 0..6 {
            let delay = rand_range(&mut self.rng, 0.0, 0.125);
            self.emit_fleck(x, y, 5.0, 10.5, 8.0, 13.0, delay);
        }
        for _ in 0..2 {
            let sx = x + rand_range(&mut self.rng, -7.0, 7.0);
            let sy = y + rand_range(&mut self.rng, -3.0, 2.0);
            let z = rand_range(&mut self.rng, 1.5, 4.0);
            let delay = rand_range(&mut self.rng, 0.0, 0.12);
            self.emit_sparkle(sx, sy, z, delay);
        }
        if landing {
            self.emit_bubbles(x, y, 2, 7.0);
        } else {
            self.emit_bubbles(x, y, 1, 5.0);
        }
    }

    /// Right click: nine-strong crown around the rim, 16 drops + 5 delayed,
    /// three expanding rings, a delayed rebound jet that splits in two, and
    /// plenty of foam/sparkle accents.
    fn emit_heavy_splash(&mut self, x: f32, y: f32) {
        self.emit_impact(&IMPACT_L, x, y, 0.0);
        self.emit_ring(&RING_L, x, y, 0.0);
        self.emit_ring(&RING_M, x, y, 0.14);
        self.emit_ring(&RING_S, x, y, 0.28);

        for i in 0..9 {
            let theta = -std::f32::consts::FRAC_PI_2
                + TAU * (i as f32) / 9.0
                + rand_range(&mut self.rng, -0.12, 0.12);
            let sin_t = theta.sin();
            let cos_t = theta.cos();
            let back = (-sin_t).max(0.0);
            let px = x + cos_t * rand_range(&mut self.rng, 11.0, 14.0);
            let py = y + sin_t * rand_range(&mut self.rng, 6.5, 9.0);
            let vz = if i == 0 {
                rand_range(&mut self.rng, 128.0, 152.0)
            } else if back > 0.5 {
                rand_range(&mut self.rng, 108.0, 132.0)
            } else if sin_t < 0.35 {
                rand_range(&mut self.rng, 92.0, 112.0)
            } else {
                rand_range(&mut self.rng, 74.0, 94.0)
            };
            let class = if vz > 105.0 {
                DropClass::Huge
            } else {
                DropClass::Medium
            };
            let vx = cos_t * rand_range(&mut self.rng, 5.0, 14.0);
            self.emit_spike(px, py, Vec2::new(vx, sin_t * 3.0), vz, class, false, 0.0);
        }

        let classes = [
            DropClass::Huge,
            DropClass::Large,
            DropClass::Large,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Small,
            DropClass::Small,
            DropClass::Small,
            DropClass::Medium,
            DropClass::Medium,
            DropClass::Large,
            DropClass::Small,
            DropClass::Tiny,
            DropClass::Medium,
        ];
        for class in classes {
            let ang = next_rand(&mut self.rng) * TAU;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
            let r = rand_range(&mut self.rng, 3.0, 11.0);
            let spd = rand_range(&mut self.rng, 58.0, 98.0);
            let vz = rand_range(&mut self.rng, 66.0, 132.0);
            self.emit_drop(x + dir.x * r, y + dir.y * r, 0.0, dir * spd, vz, class, 0.0);
        }
        let delayed_classes = [
            DropClass::Medium,
            DropClass::Large,
            DropClass::Small,
            DropClass::Medium,
            DropClass::Small,
        ];
        let delays = [0.083, 0.083, 0.167, 0.167, 0.25];
        for (i, class) in delayed_classes.into_iter().enumerate() {
            let ang = next_rand(&mut self.rng) * TAU;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
            let r = rand_range(&mut self.rng, 2.0, 8.0);
            let spd = rand_range(&mut self.rng, 48.0, 80.0);
            let vz = rand_range(&mut self.rng, 70.0, 108.0);
            self.emit_drop(x + dir.x * r, y + dir.y * r, 0.0, dir * spd, vz, class, delays[i]);
        }

        // Rebound jet: rises from the settling centre and splits into two drops.
        let jx = x + rand_range(&mut self.rng, -1.2, 1.2);
        let jy = y + rand_range(&mut self.rng, -0.5, 0.5);
        let jvx = rand_range(&mut self.rng, -3.0, 3.0);
        let jvz = rand_range(&mut self.rng, 88.0, 102.0);
        self.emit_spike(jx, jy, Vec2::new(jvx, 0.0), jvz, DropClass::Large, true, 0.34);

        for _ in 0..9 {
            let delay = rand_range(&mut self.rng, 0.0, 0.25);
            self.emit_fleck(x, y, 7.0, 15.0, 9.0, 16.0, delay);
        }
        for _ in 0..3 {
            let sx = x + rand_range(&mut self.rng, -12.0, 12.0);
            let sy = y + rand_range(&mut self.rng, -5.0, 3.0);
            let z = rand_range(&mut self.rng, 2.0, 5.0);
            let delay = rand_range(&mut self.rng, 0.0, 0.22);
            self.emit_sparkle(sx, sy, z, delay);
        }
        self.emit_bubbles(x, y, 2, 9.0);
    }

    fn emit_fish_splash(&mut self, x: f32, y: f32) {
        self.emit_ring_pop(x, y, 0.0);
        self.emit_pip(x, y, 0.0);
        let ox = x + rand_range(&mut self.rng, -3.0, 3.0);
        let oy = y + rand_range(&mut self.rng, -2.0, 2.0);
        self.emit_pip(ox, oy, 0.06);
        for _ in 0..2 {
            let ang = next_rand(&mut self.rng) * TAU;
            let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
            let spd = rand_range(&mut self.rng, 10.0, 20.0);
            let vz = rand_range(&mut self.rng, 28.0, 44.0);
            let class = if next_rand(&mut self.rng) < 0.5 {
                DropClass::Tiny
            } else {
                DropClass::Small
            };
            self.emit_drop(x, y, 0.0, dir * spd, vz, class, 0.0);
        }
        self.emit_fleck(x, y, 1.0, 4.0, 7.0, 11.0, 0.0);
        self.emit_fleck(x, y, 1.0, 4.0, 7.0, 11.0, 0.06);
        if next_rand(&mut self.rng) < 0.4 {
            let sx = x + rand_range(&mut self.rng, -2.0, 2.0);
            self.emit_sparkle(sx, y, 1.0, 0.02);
        }
    }

    /// One wading/swimming footstep: a froth chevron peels off the leading side,
    /// a smaller crest trails the other side, plus optional spray droplets/bubbles.
    fn emit_wake_step(
        &mut self,
        foot: Vec2,
        dir: Vec2,
        perp: Vec2,
        side: f32,
        posture: WaterPosture,
        sprinting: bool,
    ) {
        let swim = posture == WaterPosture::Swim;
        let power = match posture {
            WaterPosture::Dry => return,
            WaterPosture::WadeAnkle => 0.85,
            WaterPosture::WadeKnee => 1.0,
            WaterPosture::WadeWaist => 1.15,
            WaterPosture::Swim => 1.25,
        };
        let out = perp * side;
        let lead_pos = foot + out * if swim { 1.6 } else { 1.0 };
        let lead_vel = (out * rand_range(&mut self.rng, 8.0, 13.0)
            - dir * rand_range(&mut self.rng, 4.0, 8.0))
            * Vec2::new(1.0, 0.72);
        let big = sprinting
            || matches!(posture, WaterPosture::WadeWaist | WaterPosture::Swim)
            || next_rand(&mut self.rng) < 0.45;
        self.push_wake_crest(lead_pos, lead_vel, side, big, 0.0);

        // Trailing chevron on the opposite side, staggered by one 8 FPS tick.
        let trail_pos = foot - out * if swim { 2.6 } else { 1.9 } - dir * 1.2;
        let trail_vel = (-out * rand_range(&mut self.rng, 5.0, 9.0)
            - dir * rand_range(&mut self.rng, 3.0, 6.0))
            * Vec2::new(1.0, 0.72);
        self.push_wake_crest(trail_pos, trail_vel, -side, false, AMBIENT_TICK);

        // Threadbare foam fleck right at the footfall.
        let fl_delay = rand_range(&mut self.rng, 0.0, 0.05);
        self.emit_fleck(foot.x, foot.y, 0.5, 2.2, 6.0, 10.0, fl_delay);

        // Spray droplets only when sprinting or in deeper water.
        let drop_chance = if sprinting {
            0.78
        } else {
            match posture {
                WaterPosture::WadeAnkle => 0.16,
                WaterPosture::WadeKnee => 0.30,
                WaterPosture::WadeWaist => 0.45,
                WaterPosture::Swim => 0.50,
                WaterPosture::Dry => 0.0,
            }
        };
        if next_rand(&mut self.rng) < drop_chance {
            let count = if sprinting { 2 } else { 1 };
            for _ in 0..count {
                let class = if matches!(posture, WaterPosture::WadeWaist | WaterPosture::Swim) {
                    DropClass::Small
                } else {
                    DropClass::Tiny
                };
                let dv = (out * rand_range(&mut self.rng, 6.0, 12.0)
                    - dir * rand_range(&mut self.rng, 5.0, 10.0))
                    * Vec2::new(1.0, 0.72);
                let vz = rand_range(&mut self.rng, 26.0, 44.0) * power;
                let jx = rand_range(&mut self.rng, -1.0, 1.0);
                let jy = rand_range(&mut self.rng, -1.0, 1.0);
                self.emit_drop(foot.x + jx, foot.y + jy, 0.0, dv, vz, class, 0.0);
            }
        }
        if (swim || sprinting) && next_rand(&mut self.rng) < 0.16 {
            self.emit_bubbles(foot.x, foot.y, 1, 3.0);
        }
    }

    fn push_wake_crest(&mut self, pos: Vec2, vel: Vec2, side: f32, big: bool, delay: f32) {
        let anim = if big { &WAKE_BIG } else { &WAKE_SMALL };
        let life = anim.duration() + 0.021;
        let mut crest = Particle::new(
            Kind::Fleck,
            pos,
            0.0,
            vel,
            0.0,
            anim,
            Layer::Surface,
            delay,
            life,
        );
        crest.flip_x = side < 0.0;
        self.push(crest);
    }

    /// Stamp a shaped boot print into the sand, capping the trail at `PRINT_MAX`.
    /// Wet feet (or wet-sand tiles) use the darker, glossy print that dries faster.
    fn emit_footprint(&mut self, pos: Vec2, dir: Vec2, side: f32, tile: TileKind) {
        let wet_feet = self.tracker.wet_prints_left > 0;
        if wet_feet {
            self.tracker.wet_prints_left -= 1;
        }
        let surface = if tile == TileKind::WetSand || wet_feet {
            PrintSurface::Wet
        } else {
            PrintSurface::Dry
        };
        let (axis, flip_x, flip_y) = footstep_flips(dir, side);
        let live = self
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::Footprint { .. }))
            .count();
        if live >= PRINT_MAX {
            let oldest = self
                .particles
                .iter()
                .enumerate()
                .filter(|(_, p)| matches!(p.kind, Kind::Footprint { .. }))
                .max_by(|a, b| a.1.age.total_cmp(&b.1.age))
                .map(|(i, _)| i);
            if let Some(idx) = oldest {
                self.particles.swap_remove(idx);
            }
        }
        let life = if surface == PrintSurface::Wet {
            PRINT_WET_LIFE
        } else {
            PRINT_DRY_LIFE
        };
        let mut p = Particle::new(
            Kind::Footprint { surface, axis },
            pos,
            0.0,
            Vec2::ZERO,
            0.0,
            print_anim(surface, axis, 0),
            Layer::Ground,
            0.0,
            life,
        );
        p.flip_x = flip_x;
        p.flip_y = flip_y;
        self.push(p);
    }

    /// A few 1px sand grains kicked backward/outward off a dry-sand footfall.
    fn emit_sand_grains(&mut self, pos: Vec2, dir: Vec2, side: f32, count: usize) {
        let perp = Vec2::new(-dir.y, dir.x);
        for i in 0..count {
            let back = rand_range(&mut self.rng, 7.0, 15.0);
            let flip_side = if i == 0 { 1.0 } else { -0.7 };
            let out = side * flip_side * rand_range(&mut self.rng, 3.0, 7.0);
            let vx = -dir.x * back + perp.x * out;
            let vy = (-dir.y * back + perp.y * out) * 0.72;
            let vz = rand_range(&mut self.rng, 22.0, 38.0);
            let anim = if next_rand(&mut self.rng) < 0.6 {
                &GRAIN_LIGHT
            } else {
                &GRAIN_MID
            };
            let jx = rand_range(&mut self.rng, -1.0, 1.0);
            let jy = rand_range(&mut self.rng, -0.8, 0.8);
            let mut p = Particle::new(
                Kind::Grain { resting: false },
                Vec2::new(pos.x + jx, pos.y + jy),
                0.0,
                Vec2::new(vx, vy),
                vz,
                anim,
                Layer::Surface,
                0.0,
                1.2,
            );
            p.flip_x = i % 2 == 1;
            self.push(p);
        }
    }

    fn emit_drag_spray(&mut self, x: f32, y: f32) {
        let ang = next_rand(&mut self.rng) * TAU;
        let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
        let class = if next_rand(&mut self.rng) < 0.5 {
            DropClass::Tiny
        } else {
            DropClass::Small
        };
        let spd = rand_range(&mut self.rng, 8.0, 18.0);
        let vz = rand_range(&mut self.rng, 22.0, 38.0);
        let dx = rand_range(&mut self.rng, -1.5, 1.5);
        let dy = rand_range(&mut self.rng, -1.0, 1.0);
        self.emit_drop(x + dx, y + dy, 0.0, dir * spd, vz, class, 0.0);
        self.emit_fleck(x, y, 1.0, 4.0, 6.0, 11.0, 0.0);
    }

    // ---- ambient life ----

    fn tick_ambient(&mut self, dt: f32, surface: &dyn SurfaceView, scene: WaterSceneKind) {
        let room = self.particles.len() < MAX_PARTICLES - AMBIENT_HEADROOM;

        match scene {
            WaterSceneKind::Cenote => {
                // --- Waterfall sheet: short white-topped streaks sliding down the fall ---
                // Two or three staggered stream columns, never a row (the classic pixel
                // waterfall motion), aimed on the live flow-weighted stream columns.
                self.timers.wf_streak -= dt;
                if self.timers.wf_streak <= 0.0 {
                    self.timers.wf_streak = rand_range(&mut self.rng, 0.028, 0.05);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::FallStreak))
                        .count();
                    if room && alive < 14 {
                        self.emit_fall_streak(surface);
                    }
                }

                // --- Mist bank rolling off the foot (flow-weighted columns) ---
                // Bigger, denser puffs than before: strong streams throw wider mist.
                self.timers.mist -= dt;
                if self.timers.mist <= 0.0 {
                    self.timers.mist = rand_range(&mut self.rng, 0.11, 0.18);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Mist))
                        .count();
                    if room && alive < 7 {
                        self.emit_mist_puff(surface);
                    }
                }

                // --- Impact spray line: droplet fan + foam fleck + small jet per burst ---
                // Every burst erupts at the live flow-weighted stream column, with a
                // compact crown + ring on the strongest streams, so the pool splashes
                // hardest where the fall actually lands.
                self.timers.spray -= dt;
                if self.timers.spray <= 0.0 {
                    self.timers.spray = rand_range(&mut self.rng, 0.05, 0.084);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| {
                            matches!(p.kind, Kind::Drop { .. } | Kind::Spike { .. })
                                && (p.pos.x - WATERFALL_X).abs() < 30.0
                                && (p.pos.y - WATERFALL_BOT_Y).abs() < 40.0
                        })
                        .count();
                    if room && alive < 16 {
                        self.emit_waterfall_spray(surface);
                    }
                }

                // --- Whitewater fizz in the foam ring at the foot: popping bubbles and
                //     drifting foam flecks where the streams churn the pool surface ---
                self.timers.wf_froth -= dt;
                if self.timers.wf_froth <= 0.0 {
                    self.timers.wf_froth = rand_range(&mut self.rng, 0.08, 0.15);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| {
                            matches!(p.kind, Kind::Bubble { .. })
                                && (p.pos.x - WATERFALL_X).abs() < 26.0
                                && (p.pos.y - WATERFALL_BOT_Y).abs() < 14.0
                        })
                        .count();
                    if room && alive < 6 {
                        self.emit_waterfall_froth(surface);
                    }
                }

                // Blossom petals over the lagoon (1 every 4-9 s, max 3 alive).
                self.timers.petal -= dt;
                if self.timers.petal <= 0.0 {
                    self.timers.petal = rand_range(&mut self.rng, 4.0, 9.0);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| {
                            matches!(
                                p.kind,
                                Kind::Drift {
                                    variant: DriftKind::PetalPink | DriftKind::PetalCream,
                                    ..
                                }
                            )
                        })
                        .count();
                    if room && alive < 3 {
                        self.emit_petal(surface);
                    }
                }

                // Shore leaves (shore only, rare, max 2 alive).
                self.timers.leaf -= dt;
                if self.timers.leaf <= 0.0 {
                    self.timers.leaf = rand_range(&mut self.rng, 8.0, 15.0);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Drift { variant: DriftKind::Leaf, .. }))
                        .count();
                    if room && alive < 2 {
                        self.emit_leaf(surface);
                    }
                }
            }
            WaterSceneKind::River => {
                // White water popping off the upstream face of stream boulders.
                self.timers.boulder_spray -= dt;
                if self.timers.boulder_spray <= 0.0 {
                    self.timers.boulder_spray = rand_range(&mut self.rng, 0.13, 0.21);
                    let wisps = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Mist))
                        .count();
                    if room && wisps < 6 {
                        self.emit_boulder_spray();
                    }
                }

                // Petals, leaves and foam flecks riding the current downstream.
                self.timers.river_float -= dt;
                if self.timers.river_float <= 0.0 {
                    self.timers.river_float = rand_range(&mut self.rng, 0.55, 0.95);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::RiverFloat { .. }))
                        .count();
                    if room && alive < RIVER_FLOAT_MAX {
                        self.emit_river_float(surface);
                    }
                }
            }
            WaterSceneKind::Beach => {
                // Light ambient sea-spray hiss off boulders between the big wave-smash crashes.
                self.timers.boulder_spray -= dt;
                if self.timers.boulder_spray <= 0.0 {
                    self.timers.boulder_spray = rand_range(&mut self.rng, 0.36, 0.62);
                    let wisps = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Mist))
                        .count();
                    if room && wisps < 14 {
                        self.emit_beach_surf_spray();
                    }
                }
                // Light foam flecks and spray skipping off the breaking shoreline.
                self.timers.spray -= dt;
                if self.timers.spray <= 0.0 {
                    self.timers.spray = rand_range(&mut self.rng, 0.42, 0.72);
                    if room {
                        self.emit_surf_fleck(surface);
                    }
                }
                // Wave-synchronized shore break: spray bursts only while a live crest is
                // actually washing up the beach (the strongest swash section wins the scan).
                self.timers.shore_break -= dt;
                if self.timers.shore_break <= 0.0 {
                    self.timers.shore_break = rand_range(&mut self.rng, 0.055, 0.10);
                    if room {
                        self.emit_shore_break_spray(surface);
                    }
                }
            }
            WaterSceneKind::Pond => {
                // Calm meadow pond: drifting blossom petals over the open mirror water.
                self.timers.petal -= dt;
                if self.timers.petal <= 0.0 {
                    self.timers.petal = rand_range(&mut self.rng, 4.0, 8.5);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| {
                            matches!(
                                p.kind,
                                Kind::Drift {
                                    variant: DriftKind::PetalPink | DriftKind::PetalCream,
                                    ..
                                }
                            )
                        })
                        .count();
                    if room && alive < 3 {
                        self.emit_petal(surface);
                    }
                }

                // Shore leaves (bank only, rare, max 2 alive).
                self.timers.leaf -= dt;
                if self.timers.leaf <= 0.0 {
                    self.timers.leaf = rand_range(&mut self.rng, 8.0, 14.0);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Drift { variant: DriftKind::Leaf, .. }))
                        .count();
                    if room && alive < 2 {
                        self.emit_leaf(surface);
                    }
                }
            }
            WaterSceneKind::Swamp => {
                // Low marsh mist wisps drift over the murky open water.
                self.timers.mist -= dt;
                if self.timers.mist <= 0.0 {
                    self.timers.mist = rand_range(&mut self.rng, 0.55, 1.05);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Mist))
                        .count();
                    if room && alive < 5 {
                        self.emit_swamp_mist(surface);
                    }
                }

                // Brown leaves tumble from the bank and rest on the scummy surface.
                self.timers.leaf -= dt;
                if self.timers.leaf <= 0.0 {
                    self.timers.leaf = rand_range(&mut self.rng, 4.0, 8.0);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Drift { variant: DriftKind::Leaf, .. }))
                        .count();
                    if room && alive < 3 {
                        self.emit_leaf(surface);
                    }
                }

                // Bog-gas bubbles rise from the deep peat hollows.
                self.timers.bubble -= dt;
                if self.timers.bubble <= 0.0 {
                    self.timers.bubble = rand_range(&mut self.rng, 0.9, 1.8);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| matches!(p.kind, Kind::Bubble { .. }))
                        .count();
                    if room && alive < 6 {
                        if let Some(pt) =
                            self.random_water_point(surface, 0.26, 0.95, 90.0, 430.0, 96.0, 226.0)
                        {
                            self.emit_bubbles(pt.x, pt.y, 1, 1.5);
                        }
                    }
                }
            }
            WaterSceneKind::Ocean => {
                // Wind-blown spray flecks skipping off the swells (tiny, sparse).
                self.timers.spray -= dt;
                if self.timers.spray <= 0.0 {
                    self.timers.spray = rand_range(&mut self.rng, 0.55, 0.95);
                    let alive = self
                        .particles
                        .iter()
                        .filter(|p| {
                            matches!(p.kind, Kind::Mist)
                                || matches!(p.kind, Kind::Fleck)
                        })
                        .count();
                    if room && alive < 14 {
                        self.emit_ocean_spray(surface);
                    }
                }
            }
        }

        // Sunlit surface glints, staggered screen-wide (max 8 alive).
        // Swamp water is murky blackwater: no bright sun glints there.
        if !matches!(scene, WaterSceneKind::Swamp) {
            self.timers.glint -= dt;
        }
        if !matches!(scene, WaterSceneKind::Swamp) && self.timers.glint <= 0.0 {
            self.timers.glint = rand_range(&mut self.rng, 0.13, 0.26);
            let alive = self
                .particles
                .iter()
                .filter(|p| matches!(p.kind, Kind::Sparkle) && p.layer == Layer::Surface)
                .count();
            if room && alive < 8 {
                if let Some(pt) = self.random_water_point(surface, 0.02, 0.85, 118.0, 442.0, 72.0, 242.0) {
                    let anim: &'static Anim = if next_rand(&mut self.rng) < 0.72 {
                        &GLINT
                    } else {
                        &GLINT_S
                    };
                    self.push(Particle::one_shot(
                        Kind::Sparkle,
                        pt,
                        0.0,
                        anim,
                        Layer::Surface,
                        0.0,
                        Vec2::ZERO,
                        0.0,
                    ));
                }
            }
        }

        // Occasional bubbles in deeper water.
        self.timers.bubble -= dt;
        if self.timers.bubble <= 0.0 {
            self.timers.bubble = rand_range(&mut self.rng, 2.0, 3.6);
            let alive = self
                .particles
                .iter()
                .filter(|p| matches!(p.kind, Kind::Bubble { .. }))
                .count();
            if room && alive < 4 {
                if let Some(pt) = self.random_water_point(surface, 0.22, 0.95, 130.0, 430.0, 78.0, 238.0) {
                    self.emit_bubbles(pt.x, pt.y, 1, 1.5);
                }
            }
        }

        // Fireflies drift around the shaded banks (Cenote & River only).
        let flies = self
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::Firefly { .. }))
            .count();
        if !matches!(scene, WaterSceneKind::Beach | WaterSceneKind::Ocean) && flies < FIREFLY_MAX {
            self.timers.firefly -= dt;
            if self.timers.firefly <= 0.0 {
                self.timers.firefly = if matches!(scene, WaterSceneKind::Swamp) {
                    rand_range(&mut self.rng, 0.20, 0.45)
                } else {
                    rand_range(&mut self.rng, 0.45, 0.85)
                };
                if room {
                    self.emit_firefly(surface, scene);
                }
            }
        } else {
            self.timers.firefly = self.timers.firefly.min(0.4);
        }
    }

    fn emit_river_float(&mut self, surface: &dyn SurfaceView) {
        for _ in 0..10 {
            let lx = rand_range(&mut self.rng, 2.0, 26.0);
            let hw = river_half_width(lx);
            let ly = river_center_y(lx) + rand_range(&mut self.rng, -0.72, 0.72) * hw;
            if !is_open_water(surface, lx, ly) {
                continue;
            }
            let pick = next_rand(&mut self.rng);
            let variant = if pick < 0.30 {
                FloatKind::Petal
            } else if pick < 0.70 {
                FloatKind::Leaf
            } else {
                FloatKind::Foam
            };
            let phase = next_rand(&mut self.rng) * TAU;
            self.push(Particle::new(
                Kind::RiverFloat { phase },
                Vec2::new(lx, ly),
                0.0,
                Vec2::ZERO,
                0.0,
                float_anim(variant),
                Layer::Surface,
                0.0,
                26.0,
            ));
            return;
        }
    }

    fn emit_boulder_spray(&mut self) {
        let n = RIVER_STREAM_BOULDERS.len();
        let idx = ((next_rand(&mut self.rng) * n as f32) as usize) % n;
        let (bx, by, brx, bry) = RIVER_STREAM_BOULDERS[idx];
        let sx = bx - brx + rand_range(&mut self.rng, -1.0, 2.5);
        let sy = by + rand_range(&mut self.rng, -0.65, 0.65) * bry;

        if next_rand(&mut self.rng) < 0.6 {
            let anim: &'static Anim = if next_rand(&mut self.rng) < 0.6 {
                &MIST_A
            } else {
                &MIST_B
            };
            let vx = rand_range(&mut self.rng, -16.0, -6.0);
            let vy = rand_range(&mut self.rng, -4.0, 4.0);
            let vz = rand_range(&mut self.rng, 5.0, 11.0);
            let life = rand_range(&mut self.rng, 0.35, 0.6);
            let z = rand_range(&mut self.rng, 0.0, 1.5);
            self.push(Particle::new(
                Kind::Mist,
                Vec2::new(sx, sy),
                z,
                Vec2::new(vx, vy),
                vz,
                anim,
                Layer::Mist,
                0.0,
                life,
            ));
        }
        let drops = 1 + (next_rand(&mut self.rng) < 0.5) as usize;
        for _ in 0..drops {
            let class = if next_rand(&mut self.rng) < 0.6 {
                DropClass::Tiny
            } else {
                DropClass::Small
            };
            let vx = rand_range(&mut self.rng, -16.0, -4.0);
            let vy = rand_range(&mut self.rng, -8.0, 8.0) * PERSPECTIVE_Y_SCALE;
            let vz = rand_range(&mut self.rng, 18.0, 36.0);
            let dx = rand_range(&mut self.rng, -1.0, 1.0);
            let dy = rand_range(&mut self.rng, -1.5, 1.5);
            self.emit_drop(sx + dx, sy + dy, 0.0, Vec2::new(vx, vy), vz, class, 0.0);
        }
    }

    fn emit_beach_surf_spray(&mut self) {
        let n = BEACH_SURF_BOULDERS.len();
        let idx = ((next_rand(&mut self.rng) * n as f32) as usize) % n;
        let (bx, by, brx, bry) = BEACH_SURF_BOULDERS[idx];
        let sx = bx + rand_range(&mut self.rng, -0.6, 0.6) * brx;
        let sy = by + bry + rand_range(&mut self.rng, 0.0, 2.5);

        if next_rand(&mut self.rng) < 0.65 {
            let anim: &'static Anim = if next_rand(&mut self.rng) < 0.55 {
                &MIST_A
            } else if next_rand(&mut self.rng) < 0.5 {
                &MIST_B
            } else {
                &MIST_C
            };
            let vx = rand_range(&mut self.rng, -5.0, 5.0);
            let vy = -rand_range(&mut self.rng, 7.0, 13.0);
            let vz = rand_range(&mut self.rng, 6.0, 12.0);
            let life = rand_range(&mut self.rng, 0.4, 0.7);
            let z = rand_range(&mut self.rng, 0.0, 1.5);
            self.push(Particle::new(
                Kind::Mist,
                Vec2::new(sx, sy),
                z,
                Vec2::new(vx, vy),
                vz,
                anim,
                Layer::Mist,
                0.0,
                life,
            ));
        }
        let drops = 1 + (next_rand(&mut self.rng) < 0.5) as usize;
        for _ in 0..drops {
            let class = if next_rand(&mut self.rng) < 0.55 {
                DropClass::Tiny
            } else {
                DropClass::Small
            };
            let vx = rand_range(&mut self.rng, -12.0, 12.0);
            let vy = -rand_range(&mut self.rng, 4.0, 12.0) * PERSPECTIVE_Y_SCALE;
            let vz = rand_range(&mut self.rng, 26.0, 48.0);
            let dx = rand_range(&mut self.rng, -2.0, 2.0);
            let dy = rand_range(&mut self.rng, -1.0, 1.0);
            self.emit_drop(sx + dx, sy + dy, 0.0, Vec2::new(vx, vy), vz, class, 0.0);
        }
    }

    /// Open-ocean wind-blown spray fleck: a single tiny droplet popping off the open water
    /// with an optional foam fleck, anywhere over the deep swell field.
    fn emit_ocean_spray(&mut self, surface: &dyn SurfaceView) {
        for _ in 0..8 {
            let x = rand_range(&mut self.rng, 24.0, 456.0);
            let y = rand_range(&mut self.rng, 30.0, 250.0);
            if !is_open_water(surface, x, y) {
                continue;
            }
            if surface.depth_at(x, y) < 0.36 {
                continue;
            }
            let class = if next_rand(&mut self.rng) < 0.7 {
                DropClass::Tiny
            } else {
                DropClass::Small
            };
            let vx = rand_range(&mut self.rng, -7.0, 7.0);
            let vy = rand_range(&mut self.rng, 2.0, 7.0) * PERSPECTIVE_Y_SCALE;
            let vz = rand_range(&mut self.rng, 22.0, 40.0);
            self.emit_drop(x, y, 0.0, Vec2::new(vx, vy), vz, class, 0.0);
            if next_rand(&mut self.rng) < 0.55 {
                self.emit_fleck(x, y, 0.0, 3.0, 5.0, 9.0, 0.0);
            }
            return;
        }
    }

    fn emit_surf_fleck(&mut self, surface: &dyn SurfaceView) {
        for _ in 0..8 {
            let x = rand_range(&mut self.rng, 28.0, 452.0);
            let y = beach_shore_y(x) + rand_range(&mut self.rng, 2.0, 16.0);
            if !is_open_water(surface, x, y) {
                continue;
            }
            // Skip the sheltered calm East Tide Pool so breaking spray stays in active surf
            if surface.flow_at(x, y).2 < 0.38 {
                continue;
            }
            let class = if next_rand(&mut self.rng) < 0.65 {
                DropClass::Tiny
            } else {
                DropClass::Small
            };
            let vx = rand_range(&mut self.rng, -6.0, 6.0);
            let vy = -rand_range(&mut self.rng, 2.0, 7.0) * PERSPECTIVE_Y_SCALE;
            let vz = rand_range(&mut self.rng, 20.0, 36.0);
            self.emit_drop(x, y, 0.0, Vec2::new(vx, vy), vz, class, 0.0);
            if next_rand(&mut self.rng) < 0.5 {
                let delay = rand_range(&mut self.rng, 0.0, 0.06);
                self.emit_fleck(x, y, 0.0, 3.0, 5.0, 9.0, delay);
            }
            return;
        }
    }

    /// Wave-synchronized shore break: scans the surf line for the strongest live swash
    /// run-up and throws a handful of spray droplets plus foam flecks right where that
    /// crest is breaking. Bigger run-ups (the last wave of a set) throw the most spray.
    fn emit_shore_break_spray(&mut self, surface: &dyn SurfaceView) {
        let mut best_x = 0.0_f32;
        let mut best_reach = 0.0_f32;
        let mut x = 44.0_f32;
        while x <= 436.0 {
            let reach = surface.swash_reach_at(x);
            if reach > best_reach {
                best_reach = reach;
                best_x = x;
            }
            x += 8.0;
        }
        if best_reach < 6.5 {
            return;
        }
        let strength = ((best_reach - 6.5) / 11.0).clamp(0.0, 1.0);
        let bx = best_x + rand_range(&mut self.rng, -5.0, 5.0);
        let shore_y = beach_shore_y(bx);
        let drops = 2 + (strength * 3.0) as usize;
        for _ in 0..drops {
            let px = bx + rand_range(&mut self.rng, -8.0, 8.0);
            let py = shore_y + rand_range(&mut self.rng, 0.5, 5.0);
            if !is_open_water(surface, px, py) {
                continue;
            }
            let class = if next_rand(&mut self.rng) < 0.55 {
                DropClass::Tiny
            } else {
                DropClass::Small
            };
            let vx = rand_range(&mut self.rng, -9.0, 9.0);
            let vy =
                -rand_range(&mut self.rng, 4.0, 10.0 + 8.0 * strength) * PERSPECTIVE_Y_SCALE;
            let vz = rand_range(&mut self.rng, 24.0, 40.0 + 14.0 * strength);
            self.emit_drop(px, py, 0.0, Vec2::new(vx, vy), vz, class, 0.0);
        }
        // Foam froth sitting right on the advancing swash lip.
        let flecks = 1 + usize::from(strength > 0.45);
        for _ in 0..flecks {
            let fx = bx + rand_range(&mut self.rng, -9.0, 9.0);
            let fy = beach_shore_y(fx) - rand_range(&mut self.rng, 0.5, best_reach * 0.55);
            self.emit_fleck(fx, fy, 1.0, 3.5, 4.0, 9.0, 0.0);
        }
    }

    fn random_water_point(
        &mut self,
        surface: &dyn SurfaceView,
        min_depth: f32,
        max_depth: f32,
        x0: f32,
        x1: f32,
        y0: f32,
        y1: f32,
    ) -> Option<Vec2> {
        for _ in 0..10 {
            let x = rand_range(&mut self.rng, x0, x1);
            let y = rand_range(&mut self.rng, y0, y1);
            if surface.kind_at(x, y) == TileKind::Water {
                let d = surface.depth_at(x, y);
                if d >= min_depth && d <= max_depth {
                    return Some(Vec2::new(x, y));
                }
            }
        }
        None
    }

    /// Picks a column across the waterfall foot weighted by the live exit-stream energy
    /// (`SurfaceView::waterfall_flow_at`). Returns `(view_x, local_flow)`. Falls back to a
    /// uniform column with neutral flow when no field is available (plain test views).
    fn pick_waterfall_column(&mut self, surface: &dyn SurfaceView) -> (f32, f32) {
        let exit_y = WATERFALL_BOT_Y - 0.5;
        let x_lo = WATERFALL_X - WATERFALL_HALF_W;
        let x_hi = WATERFALL_X + WATERFALL_HALF_W;
        let mut total = 0.0_f32;
        let mut x = x_lo + 0.5;
        while x < x_hi {
            total += surface.waterfall_flow_at(x, exit_y).max(0.0);
            x += 1.0;
        }
        if total <= 0.01 {
            return (
                WATERFALL_X
                    + rand_range(&mut self.rng, -WATERFALL_HALF_W * 0.9, WATERFALL_HALF_W * 0.9),
                0.5,
            );
        }
        let mut pick = next_rand(&mut self.rng) * total;
        let mut x = x_lo + 0.5;
        while x < x_hi {
            let f = surface.waterfall_flow_at(x, exit_y).max(0.0);
            if pick <= f {
                return (x, f.clamp(0.0, 1.0));
            }
            pick -= f;
            x += 1.0;
        }
        (WATERFALL_X, 0.5)
    }

    /// Waterfall foot mist lifted off a live falling stream (flow-weighted column); stronger
    /// streams throw the puff wider and faster off the impact line.
    fn emit_mist_puff(&mut self, surface: &dyn SurfaceView) {
        let (col_x, flow) = self.pick_waterfall_column(surface);
        let x = col_x + rand_range(&mut self.rng, -2.2, 2.2);
        let y = WATERFALL_BOT_Y - 0.5 + next_rand(&mut self.rng) * 5.0;
        let roll = next_rand(&mut self.rng);
        // Strong streams throw the big billow; weak threads only a small wisp.
        let big = 0.28 + 0.34 * flow;
        let anim: &'static Anim = if roll < big {
            &MIST_C
        } else if roll < big + 0.42 {
            &MIST_B
        } else {
            &MIST_A
        };
        let side = if x < WATERFALL_X { -1.0 } else { 1.0 };
        let lift = 0.65 + 0.70 * flow;
        let vx = side * rand_range(&mut self.rng, 5.0, 13.0) * lift
            + rand_range(&mut self.rng, -2.0, 2.0);
        let vy = rand_range(&mut self.rng, 2.0, 6.0);
        let vz = rand_range(&mut self.rng, 5.0, 9.0) * (0.7 + 0.5 * flow);
        let z = rand_range(&mut self.rng, 0.0, 2.0);
        let life = rand_range(&mut self.rng, 0.6, 1.0);
        self.push(Particle::new(
            Kind::Mist,
            Vec2::new(x, y),
            z,
            Vec2::new(vx, vy),
            vz,
            anim,
            Layer::Mist,
            0.0,
            life,
        ));
    }

    fn emit_swamp_mist(&mut self, surface: &dyn SurfaceView) {
        for _ in 0..8 {
            let x = rand_range(&mut self.rng, 60.0, 430.0);
            let y = rand_range(&mut self.rng, 96.0, 226.0);
            if surface.kind_at(x, y) != TileKind::Water || surface.depth_at(x, y) < 0.10 {
                continue;
            }
            let roll = next_rand(&mut self.rng);
            let anim: &'static Anim = if roll < 0.4 {
                &MIST_A
            } else if roll < 0.8 {
                &MIST_B
            } else {
                &MIST_C
            };
            let vel = Vec2::new(
                rand_range(&mut self.rng, 2.0, 6.0),
                rand_range(&mut self.rng, -1.5, 1.5),
            );
            let vz = rand_range(&mut self.rng, 1.0, 2.5);
            let z = rand_range(&mut self.rng, 0.0, 1.5);
            let life = rand_range(&mut self.rng, 1.4, 2.4);
            self.push(Particle::new(
                Kind::Mist,
                Vec2::new(x, y),
                z,
                vel,
                vz,
                anim,
                Layer::Mist,
                0.0,
                life,
            ));
            return;
        }
    }

    /// White-topped fall streak sliding down the sheet: threads of our water racing down a
    /// live stream column (short 1x5 streak mostly, a 1px bead now and then), staggered
    /// across the face and dying where they meet the plunge line.
    fn emit_fall_streak(&mut self, surface: &dyn SurfaceView) {
        let (col_x, flow) = self.pick_waterfall_column(surface);
        let x = (col_x + rand_range(&mut self.rng, -2.6, 2.6))
            .clamp(WATERFALL_X - 11.5, WATERFALL_X + 11.5);
        let y0 = rand_range(
            &mut self.rng,
            WATERFALL_TOP_Y + 12.5,
            WATERFALL_BOT_Y - 7.0,
        );
        let vy = rand_range(&mut self.rng, 74.0, 102.0) * (0.86 + 0.28 * flow);
        let vx = rand_range(&mut self.rng, -2.5, 2.5);
        let ttl = ((WATERFALL_BOT_Y + 1.0 - y0) / vy).clamp(0.06, 0.45);
        let long = next_rand(&mut self.rng) < 0.68;
        let anim: &'static Anim = if long { &STREAK_S } else { &DROP_TINY };
        let mut p = Particle::new(
            Kind::FallStreak,
            Vec2::new(x, y0),
            0.0,
            Vec2::new(vx, vy),
            0.0,
            anim,
            Layer::Mist,
            0.0,
            ttl,
        );
        p.flip_y = long; // white head leads the fall, the blue tail trails up the sheet
        self.push(p);
    }

    /// Waterfall foot spray burst: small water jets bursting up off the impact line (they
    /// turn into droplets at their apex), a droplet fan and a foam fleck — all at the live
    /// flow-weighted stream column. Strong streams add a compact crown + expanding ring.
    fn emit_waterfall_spray(&mut self, surface: &dyn SurfaceView) {
        let (col_x, flow) = self.pick_waterfall_column(surface);
        let x = col_x + rand_range(&mut self.rng, -1.8, 1.8);
        let y = WATERFALL_BOT_Y + rand_range(&mut self.rng, -0.3, 2.4);
        let lift = 0.72 + 0.55 * flow;

        // Small crown-jet ticks that become droplets at the apex: the churning splash line.
        let jets = 1 + usize::from(flow > 0.52 && next_rand(&mut self.rng) < 0.7);
        for i in 0..jets {
            let jx = x + rand_range(&mut self.rng, -3.2, 3.2);
            let jy = y + rand_range(&mut self.rng, -0.8, 0.8);
            let jvx = rand_range(&mut self.rng, -3.5, 3.5);
            let jvy = rand_range(&mut self.rng, -0.6, 0.6) * PERSPECTIVE_Y_SCALE;
            let jvz = rand_range(&mut self.rng, 24.0, 42.0) * (0.72 + 0.5 * lift);
            let class = if i == 0 && flow > 0.72 {
                DropClass::Small
            } else {
                DropClass::Tiny
            };
            let delay = rand_range(&mut self.rng, 0.0, 0.03);
            self.emit_spike(jx, jy - 0.6, Vec2::new(jvx, jvy), jvz, class, false, delay);
        }

        // Droplet fan scattering outward from the splash line.
        let drops = 1 + usize::from(next_rand(&mut self.rng) < 0.45 + 0.3 * flow);
        for i in 0..drops {
            let dx = x + rand_range(&mut self.rng, -2.6, 2.6);
            let dy = y + rand_range(&mut self.rng, -0.6, 1.2);
            let vx = rand_range(&mut self.rng, -16.0, 16.0) * lift;
            let vy = rand_range(&mut self.rng, -1.2, 4.6) * PERSPECTIVE_Y_SCALE;
            let vz = rand_range(&mut self.rng, 26.0, 50.0) * lift;
            let class = if i == 0 && next_rand(&mut self.rng) < 0.3 {
                DropClass::Small
            } else {
                DropClass::Tiny
            };
            self.emit_drop(dx, dy, 0.0, Vec2::new(vx, vy), vz, class, 0.0);
        }

        // White foam fleck skipping across the impact line.
        let delay = rand_range(&mut self.rng, 0.0, 0.04);
        self.emit_fleck(x, y + 0.5, 1.0, 3.4, 5.0, 11.0, delay);

        // Strongest streams throw a compact crown splash + expanding impact ring.
        if flow > 0.58 && next_rand(&mut self.rng) < 0.45 {
            self.emit_waterfall_crown(x, y + 0.6, flow);
        }
    }

    /// Whitewater fizz in the foam ring at the foot: bubbles that rise and pop into little
    /// ripple rings (`Bubble` physics) plus a drifting foam fleck, at a live stream column.
    fn emit_waterfall_froth(&mut self, surface: &dyn SurfaceView) {
        let (col_x, flow) = self.pick_waterfall_column(surface);
        let x = col_x + rand_range(&mut self.rng, -3.4, 3.4);
        let y = WATERFALL_BOT_Y + rand_range(&mut self.rng, 0.4, 3.0);
        let count = 1 + usize::from(flow > 0.66 && next_rand(&mut self.rng) < 0.65);
        self.emit_bubbles(x, y, count, 2.4);
        if next_rand(&mut self.rng) < 0.55 {
            let fx = x + rand_range(&mut self.rng, -4.0, 4.0);
            let fy = y + rand_range(&mut self.rng, -1.0, 1.6);
            let delay = rand_range(&mut self.rng, 0.0, 0.05);
            self.emit_fleck(fx, fy, 1.0, 3.0, 3.0, 7.0, delay);
        }
    }

    /// Compact crown splash where a strong falling stream meets the plunge pool: one short
    /// centre jet, up to two side jets, a small expanding ring and a couple of flung drops.
    fn emit_waterfall_crown(&mut self, x: f32, y: f32, flow: f32) {
        self.emit_ring(&RING_S, x, y + 0.4, 0.0);
        let power = 0.70 + 0.55 * flow.clamp(0.0, 1.0);
        let jx = rand_range(&mut self.rng, -0.8, 0.8);
        let vz = rand_range(&mut self.rng, 46.0, 62.0) * power;
        let jvx = rand_range(&mut self.rng, -1.5, 1.5);
        self.emit_spike(
            x + jx,
            y - 1.4,
            Vec2::new(jvx, -0.4),
            vz,
            DropClass::Small,
            false,
            0.0,
        );
        for side in [-1.0_f32, 1.0] {
            if next_rand(&mut self.rng) < 0.72 {
                let sx_off = rand_range(&mut self.rng, 2.2, 5.4);
                let vz2 = rand_range(&mut self.rng, 26.0, 40.0) * power;
                let svx = side * rand_range(&mut self.rng, 2.0, 6.0);
                let sdel = rand_range(&mut self.rng, 0.0, 0.03);
                self.emit_spike(
                    x + side * sx_off,
                    y - 0.4,
                    Vec2::new(svx, 0.0),
                    vz2,
                    DropClass::Tiny,
                    false,
                    sdel,
                );
            }
        }
        for side in [-1.0_f32, 1.0] {
            if next_rand(&mut self.rng) < 0.6 {
                let vx = side * rand_range(&mut self.rng, 6.0, 13.0);
                let vz = rand_range(&mut self.rng, 34.0, 52.0) * power;
                let dx_off = rand_range(&mut self.rng, 1.0, 3.0);
                let dy_off = rand_range(&mut self.rng, -0.5, 0.6);
                let dvy = rand_range(&mut self.rng, -0.5, 1.5) * PERSPECTIVE_Y_SCALE;
                self.emit_drop(
                    x + side * dx_off,
                    y + dy_off,
                    0.0,
                    Vec2::new(vx, dvy),
                    vz,
                    DropClass::Tiny,
                    0.0,
                );
            }
        }
    }

    fn emit_petal(&mut self, surface: &dyn SurfaceView) {
        let cream = next_rand(&mut self.rng) < 0.18;
        for _ in 0..8 {
            let x = rand_range(&mut self.rng, 110.0, 390.0);
            let y = rand_range(&mut self.rng, 55.0, 150.0);
            let z0 = rand_range(&mut self.rng, 20.0, 32.0);
            let vz = -rand_range(&mut self.rng, 4.5, 6.0);
            let vel = Vec2::new(
                rand_range(&mut self.rng, 11.0, 14.0),
                rand_range(&mut self.rng, 2.0, 4.0),
            );
            let t_land = z0 / -vz;
            let lx = x + vel.x * t_land;
            let ly = y + vel.y * t_land;
            let kind = surface.kind_at(lx, ly);
            if kind != TileKind::Water && kind != TileKind::LilyPad {
                continue;
            }
            self.spawn_petal(x, y, z0, vel, vz, cream);
            return;
        }
        // Fallback: drop straight over open water near the centre of the cove.
        if let Some(pt) = self.random_water_point(surface, 0.05, 0.8, 160.0, 400.0, 85.0, 200.0) {
            let z0 = rand_range(&mut self.rng, 20.0, 32.0);
            let vz = -rand_range(&mut self.rng, 4.5, 6.0);
            self.spawn_petal(
                pt.x,
                pt.y,
                z0,
                Vec2::new(11.0, 2.0),
                vz,
                cream,
            );
        }
    }

    fn spawn_petal(&mut self, x: f32, y: f32, z0: f32, vel: Vec2, vz: f32, cream: bool) {
        let variant = if cream {
            DriftKind::PetalCream
        } else {
            DriftKind::PetalPink
        };
        let anim = drift_fall_anim(variant);
        let phase = next_rand(&mut self.rng) * TAU;
        self.push(Particle::new(
            Kind::Drift {
                variant,
                phase,
                landed: false,
                out_at: 0.0,
            },
            Vec2::new(x, y),
            z0,
            vel,
            vz,
            anim,
            Layer::Air,
            0.0,
            20.0,
        ));
    }

    fn emit_leaf(&mut self, surface: &dyn SurfaceView) {
        for _ in 0..10 {
            let lx = rand_range(&mut self.rng, 50.0, 430.0);
            let ly = rand_range(&mut self.rng, 70.0, 252.0);
            match surface.kind_at(lx, ly) {
                TileKind::Grass | TileKind::DrySand | TileKind::WetSand => {}
                _ => continue,
            }
            let z0 = rand_range(&mut self.rng, 20.0, 32.0);
            let vz = -rand_range(&mut self.rng, 5.0, 7.0);
            let vel = Vec2::new(
                rand_range(&mut self.rng, 7.0, 11.0),
                rand_range(&mut self.rng, 1.5, 3.0),
            );
            let t_land = z0 / -vz;
            let x = lx - vel.x * t_land;
            let y = ly - vel.y * t_land;
            if x < 8.0 || x > 470.0 || y < 8.0 || y > 262.0 {
                continue;
            }
            let phase = next_rand(&mut self.rng) * TAU;
            self.push(Particle::new(
                Kind::Drift {
                    variant: DriftKind::Leaf,
                    phase,
                    landed: false,
                    out_at: 0.0,
                },
                Vec2::new(x, y),
                z0,
                vel,
                vz,
                &LEAF_TUMBLE,
                Layer::Air,
                0.0,
                20.0,
            ));
            return;
        }
    }

    fn emit_firefly(&mut self, surface: &dyn SurfaceView, scene: WaterSceneKind) {
        for _ in 0..10 {
            let (x, y) = match scene {
                WaterSceneKind::Cenote => {
                    let z_idx = ((next_rand(&mut self.rng) * FIREFLY_ZONES.len() as f32) as usize)
                        % FIREFLY_ZONES.len();
                    let zone = FIREFLY_ZONES[z_idx];
                    (
                        rand_range(&mut self.rng, zone.0, zone.1),
                        rand_range(&mut self.rng, zone.2, zone.3),
                    )
                }
                WaterSceneKind::River => {
                    let rx = rand_range(&mut self.rng, 40.0, 440.0);
                    let side = if next_rand(&mut self.rng) < 0.5 { -1.0 } else { 1.0 };
                    let off = river_half_width(rx) + rand_range(&mut self.rng, 4.0, 20.0);
                    (rx, river_center_y(rx) + side * off)
                }
                WaterSceneKind::Beach | WaterSceneKind::Ocean => return,
                WaterSceneKind::Pond => {
                    let rx = rand_range(&mut self.rng, 76.0, 408.0);
                    let ry = rand_range(&mut self.rng, 68.0, 250.0);
                    (rx, ry)
                }
                WaterSceneKind::Swamp => {
                    // Fireflies swarm low over the mossy banks around the whole mire.
                    let rx = rand_range(&mut self.rng, 36.0, 444.0);
                    let ry = rand_range(&mut self.rng, 66.0, 254.0);
                    (rx, ry)
                }
            };
            if x < 2.0 || x > VIEW_WIDTH as f32 - 2.0 || y < 2.0 || y > VIEW_HEIGHT as f32 - 2.0 {
                continue;
            }
            if surface.kind_at(x, y) == TileKind::Water || surface.depth_at(x, y) > 0.05 {
                continue;
            }
            let base_z = rand_range(&mut self.rng, 6.0, 18.0);
            let phase = next_rand(&mut self.rng) * TAU;
            let blink = rand_range(&mut self.rng, 0.0, 2.4);
            let period = rand_range(&mut self.rng, 1.8, 3.2);
            let speed = rand_range(&mut self.rng, 1.4, 2.4);
            let life = rand_range(&mut self.rng, 5.0, 9.0);
            self.push(Particle::new(
                Kind::Firefly {
                    home: Vec2::new(x, y),
                    base_z,
                    phase,
                    blink,
                    period,
                    speed,
                },
                Vec2::new(x, y),
                base_z,
                Vec2::ZERO,
                0.0,
                &FLY_DIM,
                Layer::Air,
                0.0,
                life,
            ));
            return;
        }
    }

    // ---- simulation ----

    /// Advance every live particle and return the ripples that should be fed
    /// into the water solver (droplet landings, drifting petals, bubble pops).
    fn step(&mut self, dt: f32, surface: &dyn SurfaceView) -> Vec<Ripple> {
        let mut ripples = Vec::new();
        let mut spawns: Vec<Particle> = Vec::new();
        let mut i = 0;
        while i < self.particles.len() {
            let mut p = self.particles[i];
            p.age += dt;
            let alive = if p.age < 0.0 {
                true
            } else {
                let alive = simulate_particle(
                    &mut p,
                    dt,
                    surface,
                    &mut ripples,
                    &mut spawns,
                    &mut self.rng,
                );
                alive && p.age < p.ttl
            };
            if alive {
                self.particles[i] = p;
                i += 1;
            } else {
                self.particles.swap_remove(i);
            }
        }
        for p in spawns {
            self.push(p);
        }
        ripples
    }
}

fn advance_ambient(p: &mut Particle) -> bool {
    let t = (p.age * AMBIENT_FPS).floor() as i32;
    if t != p.tick {
        let ticks = (t - p.tick) as f32 * AMBIENT_TICK;
        p.tick = t;
        p.pos += p.vel * ticks;
        p.z += p.vz * ticks;
        true
    } else {
        false
    }
}

fn land_droplet(
    p: &Particle,
    class: DropClass,
    surface: &dyn SurfaceView,
    ripples: &mut Vec<Ripple>,
    spawns: &mut Vec<Particle>,
    rng: &mut u64,
) {
    if !is_open_water(surface, p.pos.x, p.pos.y) {
        return;
    }
    let roll = next_rand(rng);
    let pos = Vec2::new(p.pos.x, p.pos.y);
    match class {
        DropClass::Tiny => {
            if roll < 0.35 {
                spawns.push(Particle::one_shot(
                    Kind::Sparkle,
                    pos,
                    0.0,
                    &PIP,
                    Layer::Surface,
                    0.0,
                    Vec2::ZERO,
                    0.0,
                ));
            }
        }
        DropClass::Small => {
            if roll < 0.55 {
                ripples.push(Ripple {
                    x: p.pos.x,
                    y: p.pos.y,
                    radius: 1.2,
                    strength: -0.13,
                });
                spawns.push(Particle::one_shot(
                    Kind::Sparkle,
                    pos,
                    0.0,
                    &PIP,
                    Layer::Surface,
                    0.0,
                    Vec2::ZERO,
                    0.0,
                ));
            }
        }
        DropClass::Medium => {
            ripples.push(Ripple {
                x: p.pos.x,
                y: p.pos.y,
                radius: 1.5,
                strength: -0.22,
            });
            spawns.push(Particle::one_shot(
                Kind::Sparkle,
                pos,
                0.0,
                &PIP,
                Layer::Surface,
                0.0,
                Vec2::ZERO,
                0.0,
            ));
            if roll < 0.20 {
                spawns.push(Particle::one_shot(
                    Kind::Ring,
                    pos,
                    0.0,
                    &RING_POP,
                    Layer::Surface,
                    0.0,
                    Vec2::ZERO,
                    0.0,
                ));
            }
        }
        DropClass::Large | DropClass::Huge => {
            ripples.push(Ripple {
                x: p.pos.x,
                y: p.pos.y,
                radius: 1.9,
                strength: -0.32,
            });
            spawns.push(Particle::one_shot(
                Kind::Sparkle,
                pos,
                0.0,
                &PIP,
                Layer::Surface,
                0.0,
                Vec2::ZERO,
                0.0,
            ));
            if roll < 0.65 {
                spawns.push(Particle::one_shot(
                    Kind::Ring,
                    pos,
                    0.0,
                    &RING_POP,
                    Layer::Surface,
                    0.0,
                    Vec2::ZERO,
                    0.0,
                ));
            }
        }
    }
}

fn simulate_particle(
    p: &mut Particle,
    dt: f32,
    surface: &dyn SurfaceView,
    ripples: &mut Vec<Ripple>,
    spawns: &mut Vec<Particle>,
    rng: &mut u64,
) -> bool {
    match p.kind {
        Kind::Drop { class } => {
            p.vel *= (1.0 - AIR_DRAG * dt).max(0.0);
            p.pos += p.vel * dt;
            p.z += p.vz * dt;
            p.vz -= GRAVITY * dt;
            if p.pos.x < -24.0
                || p.pos.x > VIEW_WIDTH as f32 + 24.0
                || p.pos.y < -24.0
                || p.pos.y > VIEW_HEIGHT as f32 + 24.0
            {
                return false;
            }
            if p.z <= 0.0 && p.vz < 0.0 {
                land_droplet(p, class, surface, ripples, spawns, rng);
                return false;
            }
            true
        }
        Kind::Spike { class, split } => {
            p.vel *= (1.0 - AIR_DRAG * dt).max(0.0);
            p.pos += p.vel * dt;
            p.z += p.vz * dt;
            p.vz -= GRAVITY * dt;
            if p.vz <= 0.0 {
                // Apex: the rising column breaks into a falling teardrop.
                p.kind = Kind::Drop { class };
                p.anim = drop_anim_for(class);
                if split {
                    let ang = next_rand(rng) * TAU;
                    let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
                    let mut child = *p;
                    child.kind = Kind::Drop {
                        class: DropClass::Medium,
                    };
                    child.pos += Vec2::new(rand_range(rng, -1.0, 1.0), 0.0);
                    child.vel = dir * rand_range(rng, 14.0, 26.0);
                    child.vz = rand_range(rng, 8.0, 30.0);
                    child.anim = &DROP_M;
                    child.ttl = child.age + 2.0;
                    spawns.push(child);
                }
                return true;
            }
            if p.z <= 0.0 {
                return false;
            }
            true
        }
        Kind::Impact | Kind::Ring => true,
        Kind::Fleck => {
            if advance_ambient(p) {
                p.vel *= 0.86;
            }
            true
        }
        Kind::Sparkle => {
            if advance_ambient(p) {
                p.vel *= 0.82;
                p.vz *= 0.82;
            }
            true
        }
        Kind::Mist => {
            if advance_ambient(p) {
                let k = (1.0 - 0.55 * AMBIENT_TICK).clamp(0.0, 1.0);
                p.vel *= k;
                p.vz *= k;
            }
            true
        }
        Kind::FallStreak => {
            // Threads slide straight down the falling sheet every frame (not 8 FPS-stepped,
            // so the fast fall stays smooth) and die where they meet the plunge line.
            p.pos += p.vel * dt;
            p.pos.y < WATERFALL_BOT_Y + 1.5
        }
        Kind::Bubble { wobble } => {
            if advance_ambient(p) {
                let t = p.age;
                p.pos.x += (t * 2.4 + wobble).sin() * 0.9;
            }
            if p.age >= p.ttl {
                let pos = Vec2::new(p.pos.x, p.pos.y);
                spawns.push(Particle::one_shot(
                    Kind::Ring,
                    pos,
                    0.0,
                    &RING_POP,
                    Layer::Surface,
                    0.0,
                    Vec2::ZERO,
                    0.0,
                ));
                spawns.push(Particle::one_shot(
                    Kind::Sparkle,
                    pos,
                    0.0,
                    &PIP,
                    Layer::Surface,
                    0.0,
                    Vec2::ZERO,
                    0.0,
                ));
                let ang = next_rand(rng) * TAU;
                let dir = Vec2::new(ang.cos(), ang.sin() * PERSPECTIVE_Y_SCALE);
                spawns.push(Particle::new(
                    Kind::Drop {
                        class: DropClass::Tiny,
                    },
                    Vec2::new(p.pos.x, p.pos.y),
                    0.0,
                    dir * rand_range(rng, 6.0, 14.0),
                    rand_range(rng, 18.0, 32.0),
                    &DROP_TINY,
                    Layer::Air,
                    0.0,
                    1.5,
                ));
                return false;
            }
            true
        }
        Kind::RiverFloat { phase } => {
            if advance_ambient(p) {
                let (fx, fy, fspd) = surface.flow_at(p.pos.x, p.pos.y);
                let (dx, dy) = if fspd > 0.01 {
                    let speed = RIVER_FLOW_MAX_PX_PER_SEC * 0.92;
                    let bob = (p.age * 3.0 + phase).sin() * 1.4;
                    (fx * speed * AMBIENT_TICK, (fy * speed + bob) * AMBIENT_TICK)
                } else {
                    (4.0 * AMBIENT_TICK, 0.0)
                };
                let nx = p.pos.x + dx;
                let ny = p.pos.y + dy;
                if is_open_water(surface, nx, ny) {
                    p.pos = Vec2::new(nx, ny);
                } else if is_open_water(surface, p.pos.x, p.pos.y + dy) {
                    p.pos.y += dy;
                } else {
                    return false;
                }
            }
            if p.pos.x > VIEW_WIDTH as f32 + 2.0 {
                return false;
            }
            true
        }
        Kind::Footprint { surface, axis } => {
            // Prints stay intact most of their life, then crumble with fixed masks:
            // dry = fresh -> settled collapsed -> dithered -> sparse specks
            // wet = glossy glint -> dried (glint gone) -> dithered -> sparse specks
            let stage = footprint_stage(surface, p.age, p.ttl);
            let want = print_anim(surface, axis, stage);
            if !std::ptr::eq(p.anim, want) {
                p.anim = want;
            }
            true
        }
        Kind::Grain { resting } => {
            if !resting {
                p.vel *= (1.0 - 1.5 * dt).max(0.0);
                p.pos += p.vel * dt;
                p.z += p.vz * dt;
                p.vz -= 260.0 * dt;
                if p.z <= 0.0 && p.vz < 0.0 {
                    p.z = 0.0;
                    p.vel = Vec2::ZERO;
                    p.vz = 0.0;
                    p.anim = &GRAIN_REST;
                    p.kind = Kind::Grain { resting: true };
                    p.ttl = p.age + 0.5;
                }
            }
            true
        }
        Kind::Drift {
            variant,
            phase,
            landed,
            out_at,
        } => {
            if !landed {
                if advance_ambient(p) {
                    p.flip_x = ((p.tick / 2) & 1) == 1;
                    p.pos.x += (p.tick as f32 * 1.25 + phase).sin() * 0.85;
                }
                if p.z <= 0.0 {
                    let water = is_open_water(surface, p.pos.x, p.pos.y);
                    if water {
                        if matches!(variant, DriftKind::PetalPink | DriftKind::PetalCream) {
                            ripples.push(Ripple {
                                x: p.pos.x,
                                y: p.pos.y,
                                radius: 1.1,
                                strength: -0.10,
                            });
                        }
                        spawns.push(Particle::one_shot(
                            Kind::Sparkle,
                            Vec2::new(p.pos.x, p.pos.y),
                            0.0,
                            &PIP,
                            Layer::Surface,
                            0.0,
                            Vec2::ZERO,
                            0.0,
                        ));
                    }
                    p.z = 0.0;
                    p.vel = Vec2::ZERO;
                    p.vz = 0.0;
                    p.flip_x = false;
                    p.layer = Layer::Surface;
                    p.anim = drift_float_anim(variant);
                    let rest = rand_range(rng, 2.2, 4.2);
                    p.ttl = p.age + rest + drift_out_anim(variant).duration() + 0.03;
                    p.kind = Kind::Drift {
                        variant,
                        phase,
                        landed: true,
                        out_at: p.age + rest,
                    };
                    p.tick = -1;
                }
            } else if p.age >= out_at && !std::ptr::eq(p.anim, drift_out_anim(variant)) {
                p.anim = drift_out_anim(variant);
                p.tick = -1;
            }
            true
        }
        Kind::Firefly {
            home,
            base_z,
            phase,
            blink,
            period,
            speed,
        } => {
            if advance_ambient(p) {
                let t = p.age;
                let x = home.x
                    + (t * speed + phase).sin() * 2.4
                    + (t * speed * 2.1 + phase).sin() * 0.6;
                let y = home.y
                    + (t * speed * 0.7 + phase * 1.7).sin() * 2.0 * PERSPECTIVE_Y_SCALE;
                p.pos = Vec2::new(x, y);
                p.z = base_z + (t * 0.9 + blink).sin() * 1.2;
                let cyc = (t + blink) % period;
                p.anim = if cyc < 0.10 {
                    &FLY_CORE
                } else if cyc < 0.26 {
                    &FLY_PLUS
                } else if cyc < 0.36 {
                    &FLY_CORE
                } else {
                    &FLY_DIM
                };
                if p.ttl - p.age < 0.45 {
                    p.anim = &FLY_DIM;
                }
            }
            true
        }
    }
}

// ============================================================================
// BEVY ASSETS + SPRITE POOL
// ============================================================================

#[derive(Resource)]
struct ParticleAtlas {
    image: Handle<Image>,
    frames: HashMap<&'static str, AtlasFrame>,
}

#[derive(Component)]
struct ParticleSprite;

#[derive(Resource)]
struct ParticlePool {
    entities: Vec<Entity>,
    visible_len: usize,
}

fn setup_particle_assets(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let data = build_atlas_data();
    let image = make_atlas_image(&data);
    commands.insert_resource(ParticleAtlas {
        image: images.add(image),
        frames: data.frames,
    });
}

fn setup_particle_pool(
    mut commands: Commands,
    atlas: Res<ParticleAtlas>,
    canvas_q: Query<Entity, With<WaterCanvasSprite>>,
) {
    let Ok(canvas) = canvas_q.single() else {
        return;
    };
    let mut entities = Vec::with_capacity(POOL_SIZE);
    commands.entity(canvas).with_children(|parent| {
        for _ in 0..POOL_SIZE {
            let entity = parent
                .spawn((
                    ParticleSprite,
                    Sprite {
                        image: atlas.image.clone(),
                        color: Color::WHITE,
                        ..default()
                    },
                    Anchor::BOTTOM_LEFT,
                    Transform::from_xyz(0.0, 0.0, 0.0),
                    Visibility::Hidden,
                ))
                .id();
            entities.push(entity);
        }
    });
    commands.insert_resource(ParticlePool {
        entities,
        visible_len: 0,
    });
}

// ============================================================================
// BEVY SYSTEMS
// ============================================================================

fn sync_particle_scene(
    sim: Res<WaterSim>,
    mut queue: ResMut<WaterParticleQueue>,
    mut state: ResMut<ParticleState>,
) {
    if state.scene_revision != sim.scene_revision {
        state.sync_scene(sim.scene_revision, sim.scene_kind);
        queue.bursts.clear();
        queue.rock_smashes.clear();
    }
}

fn emit_splash_events(
    mut queue: ResMut<WaterParticleQueue>,
    sim: Res<WaterSim>,
    mut state: ResMut<ParticleState>,
) {
    if queue.bursts.is_empty() && queue.rock_smashes.is_empty() {
        return;
    }
    let surface = SimSurface(&sim);
    for burst in queue.bursts.drain(..) {
        state.emit_burst(&burst, &surface);
    }
    for smash in queue.rock_smashes.drain(..) {
        state.emit_rock_smash(&smash);
    }
}

fn emit_ambient_effects(time: Res<Time>, sim: Res<WaterSim>, mut state: ResMut<ParticleState>) {
    let dt = time.delta_secs().min(0.05);
    let surface = SimSurface(&sim);
    state.tick_ambient(dt, &surface, sim.scene_kind);
}

fn track_player_fx(
    time: Res<Time>,
    sim: Res<WaterSim>,
    player: Option<Res<PlayerState>>,
    mut state: ResMut<ParticleState>,
) {
    let Some(player) = player else { return };
    let dt = time.delta_secs().min(0.05);
    let prev = state.tracker.prev_player_pos.unwrap_or(player.pos);
    let moved_vec = player.pos - prev;
    let moved = moved_vec.length();
    let dir = if moved > 0.001 {
        moved_vec / moved
    } else {
        Vec2::ZERO
    };

    // Pushing off the water surface while jumping (wading or swimming).
    if state.tracker.prev_jump_z <= 0.2
        && player.jump_z > 0.2
        && sim.wading_depth(player.pos.x, player.pos.y) > 0.02
    {
        state.emit_small_splash(player.pos.x, player.pos.y, 0.9);
    }

    let posture = if player.swimming {
        WaterPosture::Swim
    } else if player.wading {
        let d = player
            .wade_depth
            .max(sim.wading_depth(player.pos.x, player.pos.y));
        match classify_water_posture(d) {
            WaterPosture::Dry => WaterPosture::WadeAnkle,
            other => other,
        }
    } else {
        WaterPosture::Dry
    };
    let in_water = posture != WaterPosture::Dry;

    // Stepping out of the water leaves a short trail of dark, glossy wet prints.
    if in_water {
        state.tracker.wet_prints_left = 0;
    } else if state.tracker.was_in_water {
        state.tracker.wet_prints_left = WET_PRINTS_ON_EXIT;
    }
    state.tracker.was_in_water = in_water;

    if in_water && dir != Vec2::ZERO && moved > 0.04 && player.jump_z <= 1.0 {
        let perp = Vec2::new(-dir.y, dir.x);
        let interval = match posture {
            WaterPosture::Swim => {
                if player.sprinting { 7.5 } else { 9.0 }
            }
            WaterPosture::WadeWaist => {
                if player.sprinting { 7.6 } else { 9.0 }
            }
            _ => {
                if player.sprinting { 8.0 } else { 9.5 }
            }
        };
        state.tracker.wade_dist_accum += moved;
        if state.tracker.wade_dist_accum >= interval {
            state.tracker.wade_dist_accum = 0.0;
            state.tracker.wade_step_left = !state.tracker.wade_step_left;
            let side = if state.tracker.wade_step_left { -1.0 } else { 1.0 };
            let swim = posture == WaterPosture::Swim;
            let base = player.pos + Vec2::new(0.0, if swim { -1.6 } else { 0.0 });
            let foot = base + perp * (side * if swim { 4.2 } else { 2.6 })
                - dir * if swim { 2.0 } else { 1.4 };
            state.emit_wake_step(foot, dir, perp, side, posture, player.sprinting);
        }
        state.tracker.swim_idle_timer = state.tracker.swim_idle_timer.min(0.5);
    } else if posture == WaterPosture::Swim && player.jump_z <= 0.5 {
        // Gentle treading ring while floating still in deep water.
        state.tracker.swim_idle_timer -= dt;
        if state.tracker.swim_idle_timer <= 0.0 {
            state.tracker.swim_idle_timer = rand_range(&mut state.rng, 0.75, 1.15);
            let ox = rand_range(&mut state.rng, -2.5, 2.5);
            let oy = rand_range(&mut state.rng, -1.5, 1.5) - 1.0;
            let px = player.pos.x + ox;
            let py = player.pos.y + oy;
            state.emit_ring_pop(px, py, 0.0);
            state.emit_fleck(px, py, 0.5, 2.0, 5.0, 8.0, 0.0);
            if next_rand(&mut state.rng) < 0.35 {
                state.emit_bubbles(px, py, 1, 2.5);
            }
        }
    } else {
        state.tracker.wade_dist_accum = 0.0;
        state.tracker.swim_idle_timer = state.tracker.swim_idle_timer.min(0.5);
    }

    // Land footsteps: shaped boot prints in dry/wet sand, plus a tiny sand kick.
    if !in_water && dir != Vec2::ZERO && moved > 0.04 && player.jump_z <= 0.5 {
        let interval = if player.sprinting { 6.4 } else { 8.2 };
        state.tracker.land_dist_accum += moved;
        if state.tracker.land_dist_accum >= interval {
            state.tracker.land_dist_accum = 0.0;
            state.tracker.land_step_left = !state.tracker.land_step_left;
            let side = if state.tracker.land_step_left { -1.0 } else { 1.0 };
            let perp = Vec2::new(-dir.y, dir.x);
            let foot = player.pos + perp * (side * 2.8) - dir * 1.2;
            let surface_kind = {
                let surface = SimSurface(&sim);
                surface.kind_at(foot.x, foot.y)
            };
            if matches!(surface_kind, TileKind::DrySand | TileKind::WetSand) {
                let wet_feet = state.tracker.wet_prints_left > 0;
                state.emit_footprint(foot, dir, side, surface_kind);
                if surface_kind == TileKind::DrySand && !wet_feet {
                    let grains = if player.sprinting {
                        3
                    } else if next_rand(&mut state.rng) < 0.5 {
                        2
                    } else {
                        1
                    };
                    if grains > 0 {
                        state.emit_sand_grains(foot, dir, side, grains);
                    }
                }
            }
        }
    } else if in_water || player.jump_z > 0.5 {
        state.tracker.land_dist_accum = 0.0;
    }

    state.tracker.prev_player_pos = Some(player.pos);
    state.tracker.prev_jump_z = player.jump_z;
}

fn track_fish_fx(fish: Option<Res<FishSchool>>, mut state: ResMut<ParticleState>) {
    let Some(fish) = fish else { return };
    if state.tracker.prev_fish_panic.len() != fish.fish.len() {
        state
            .tracker
            .prev_fish_panic
            .resize(fish.fish.len(), 0.0);
    }
    let mut starts = Vec::new();
    for (i, f) in fish.fish.iter().enumerate() {
        let prev = state.tracker.prev_fish_panic[i];
        if f.panic_timer > 0.45 && f.panic_timer - prev > 0.35 {
            starts.push(f.pos);
        }
        state.tracker.prev_fish_panic[i] = f.panic_timer;
    }
    for pos in starts {
        state.emit_fish_splash(pos.x, pos.y);
    }
}

fn cursor_to_view(
    cursor: Vec2,
    camera: &Camera,
    cam_tf: &GlobalTransform,
    canvas_tf: &Transform,
) -> Option<Vec2> {
    let scale = canvas_tf.scale.x.max(0.01);
    let vw = VIEW_WIDTH as f32;
    let vh = VIEW_HEIGHT as f32;
    let world = camera.viewport_to_world_2d(cam_tf, cursor).ok()?;
    let lx = (world.x - canvas_tf.translation.x) / scale;
    let ly = (world.y - canvas_tf.translation.y) / scale;
    let vx = lx + vw * 0.5;
    let vy = vh * 0.5 - ly;
    if vx >= 0.0 && vy >= 0.0 && vx < vw && vy < vh {
        Some(Vec2::new(vx, vy))
    } else {
        None
    }
}

fn track_drag_fx(
    mouse: Res<ButtonInput<MouseButton>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), (With<Camera2d>, Without<SkyPassCamera>)>,
    canvas_q: Query<&Transform, With<WaterCanvasSprite>>,
    sim: Res<WaterSim>,
    mut state: ResMut<ParticleState>,
) {
    if !mouse.pressed(MouseButton::Left) {
        state.tracker.drag_last = None;
        state.tracker.drag_accum = 0.0;
        return;
    }
    let (Ok(window), Ok((camera, cam_tf)), Ok(canvas_tf)) =
        (window_q.single(), camera_q.single(), canvas_q.single())
    else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        state.tracker.drag_last = None;
        return;
    };
    let Some(v) = cursor_to_view(cursor, camera, cam_tf, canvas_tf) else {
        state.tracker.drag_last = None;
        return;
    };
    if !is_open_water(&SimSurface(&sim), v.x, v.y) {
        state.tracker.drag_last = None;
        state.tracker.drag_accum = 0.0;
        return;
    }
    if mouse.just_pressed(MouseButton::Left) {
        state.tracker.drag_last = Some(v);
        state.tracker.drag_accum = 0.0;
        return;
    }
    match state.tracker.drag_last {
        Some(last) => {
            state.tracker.drag_accum += (v - last).length();
            if state.tracker.drag_accum >= 6.0 {
                state.tracker.drag_accum = 0.0;
                state.tracker.drag_last = Some(v);
                state.emit_drag_spray(v.x, v.y);
            }
        }
        None => {
            state.tracker.drag_last = Some(v);
            state.tracker.drag_accum = 0.0;
        }
    }
}

fn step_particle_simulation(
    time: Res<Time>,
    mut sim: ResMut<WaterSim>,
    mut state: ResMut<ParticleState>,
) {
    let dt = time.delta_secs().min(0.05);
    let ripples = {
        let surface = SimSurface(&sim);
        state.step(dt, &surface)
    };
    for r in ripples {
        sim.inject_disturbance_view(r.x, r.y, r.radius, r.strength);
    }
}

fn layer_z(layer: Layer, view_y: f32) -> f32 {
    let t = (view_y / VIEW_HEIGHT as f32).clamp(0.0, 1.0);
    match layer {
        // Prints are baked into the terrain layer, not drawn from the sprite pool.
        Layer::Ground => 0.58 + t * 0.08,
        Layer::Surface => 0.82 + t * 0.40, // 0.82..1.22: under the player's feet (1.5)
        Layer::Air => 0.95 + t * 1.18,     // 0.95..2.13: y-sorted against actors
        Layer::Mist => 1.16,
    }
}

fn particle_translation(p: &Particle, frame: &AtlasFrame, anchor: AnchorMode) -> (f32, f32) {
    // Bottom-left corner of the view cell the particle occupies; integer
    // coordinates keep every sprite pixel on the virtual pixel grid.
    let cell_x = p.pos.x.round() as i32 - (VIEW_WIDTH as i32) / 2;
    let cell_y = (VIEW_HEIGHT as i32) / 2 - 1 - p.pos.y.round() as i32 + p.z.round() as i32;
    let w = frame.w as i32;
    let h = frame.h as i32;
    let ox = (w - 1) / 2;
    let oy = match anchor {
        AnchorMode::Base => 0,
        AnchorMode::Center => (h - 1) / 2,
    };
    ((cell_x - ox) as f32, (cell_y - oy) as f32)
}

fn sync_particle_sprites(
    state: Res<ParticleState>,
    atlas: Res<ParticleAtlas>,
    mut pool: ResMut<ParticlePool>,
    mut q: Query<(&mut Transform, &mut Sprite, &mut Visibility), With<ParticleSprite>>,
) {
    let n = state.particles.len().min(pool.entities.len());
    for i in 0..n {
        let p = &state.particles[i];
        let Ok((mut tf, mut sprite, mut vis)) = q.get_mut(pool.entities[i]) else {
            continue;
        };
        // Boot prints are baked into the terrain texture, never drawn as sprites.
        if matches!(p.kind, Kind::Footprint { .. }) {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        let frame = if p.age >= 0.0 && p.age < p.ttl {
            p.anim
                .frames
                .get(p.anim.frame_index(p.age))
                .and_then(|name| atlas.frames.get(name))
        } else {
            None
        };
        let Some(frame) = frame else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Visible {
            *vis = Visibility::Visible;
        }
        sprite.rect = Some(frame.rect());
        sprite.flip_x = p.flip_x;
        sprite.flip_y = p.flip_y;
        let (tx, ty) = particle_translation(p, frame, p.anim.anchor);
        tf.translation = Vec3::new(tx, ty, layer_z(p.layer, p.pos.y));
        tf.scale = Vec3::ONE;
    }
    if pool.visible_len > n {
        let end = pool.visible_len.min(pool.entities.len());
        for i in n..end {
            if let Ok((_, _, mut vis)) = q.get_mut(pool.entities[i]) {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }
    pool.visible_len = n;
}

/// Bakes live boot prints into the terrain texture so they sink into the sand
/// underneath water, foam, reflections, the player and every other object,
/// instead of floating above the scene as sprites.
fn sync_footprint_decals(
    state: Res<ParticleState>,
    sim: Res<WaterSim>,
    mut images: ResMut<Assets<Image>>,
    mut had_prints: Local<bool>,
) {
    let live = state.particles.iter().any(|p| {
        matches!(p.kind, Kind::Footprint { .. }) && p.age >= 0.0 && p.age < p.ttl
    });
    if !live && !*had_prints {
        return;
    }
    let Some(mut img) = images.get_mut(&sim.scene_tex) else {
        return;
    };
    let Some(data) = img.data.as_mut() else {
        return;
    };
    let vw = sim.view_w;
    let vh = sim.view_h;
    if data.len() < vw * vh * 4 {
        return;
    }
    // Restore the clean terrain, then stamp every live print on top.
    for (i, rgba) in sim.terrain_rgba.iter().enumerate() {
        data[i * 4..i * 4 + 4].copy_from_slice(rgba);
    }
    if live {
        for p in &state.particles {
            let Kind::Footprint { surface, axis } = p.kind else {
                continue;
            };
            if p.age < 0.0 || p.age >= p.ttl {
                continue;
            }
            let stage = footprint_stage(surface, p.age, p.ttl);
            let anim = print_anim(surface, axis, stage);
            let Some(frame_name) = anim.frames.first().copied() else {
                continue;
            };
            let Some(rows) = ascii_rows(frame_name) else {
                continue;
            };
            let h = rows.len();
            let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
            if w == 0 || h == 0 {
                continue;
            }
            let ox = (w - 1) as i32 / 2;
            let oy = (h - 1) as i32 / 2;
            let base_vx = p.pos.x.round() as i32 - ox;
            let base_vy = p.pos.y.round() as i32 - oy;
            for r in 0..h {
                let vy = base_vy + r as i32;
                if vy < 0 || vy >= vh as i32 {
                    continue;
                }
                let sr = if p.flip_y { h - 1 - r } else { r };
                let row = rows[sr];
                for c in 0..w {
                    let vx = base_vx + c as i32;
                    if vx < 0 || vx >= vw as i32 {
                        continue;
                    }
                    let sc = if p.flip_x { w - 1 - c } else { c };
                    let Some(ch) = row.chars().nth(sc) else {
                        continue;
                    };
                    if ch == '.' {
                        continue;
                    }
                    let idx = vy as usize * vw + vx as usize;
                    // Sand only: never paint over rock, grass, water or cliffs.
                    if !matches!(
                        sim.view_kinds[idx],
                        TileKind::DrySand | TileKind::WetSand
                    ) {
                        continue;
                    }
                    let off = idx * 4;
                    data[off..off + 4].copy_from_slice(&palette_rgba(ch));
                }
            }
        }
    }
    *had_prints = live;
}

// ============================================================================
// TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    struct TestLagoon;

    impl SurfaceView for TestLagoon {
        fn kind_at(&self, vx: f32, vy: f32) -> TileKind {
            let dx = (vx - 278.0) / 150.0;
            let dy = (vy - 155.0) / 85.0;
            if vx >= 0.0 && vx <= 480.0 && vy >= 0.0 && vy <= 270.0 && dx * dx + dy * dy <= 1.0 {
                TileKind::Water
            } else {
                TileKind::Grass
            }
        }

        fn depth_at(&self, vx: f32, vy: f32) -> f32 {
            if self.kind_at(vx, vy) == TileKind::Water {
                0.4
            } else {
                0.0
            }
        }
    }

    fn burst(x: f32, y: f32, count: usize, speed: f32, ring_scale: f32) -> SplashBurstEvent {
        SplashBurstEvent {
            view_x: x,
            view_y: y,
            count,
            speed,
            ring_scale,
        }
    }

    fn count_kind(state: &ParticleState, f: impl Fn(&Kind) -> bool) -> usize {
        state.particles.iter().filter(|p| f(&p.kind)).count()
    }

    #[test]
    fn atlas_is_well_formed() {
        // ASCII frames: rectangular, known glyphs, unique names.
        for &(name, rows) in ASCII_SPRITES {
            assert!(!rows.is_empty(), "{name} has no rows");
            let w = rows[0].len();
            assert!(w > 0, "{name} has zero width");
            for row in rows {
                assert_eq!(row.len(), w, "{name} has a ragged row: {row:?}");
                for ch in row.chars() {
                    assert!(is_known_glyph(ch), "{name} uses unknown glyph {ch:?}");
                }
            }
        }
        let raw = build_raw_sprites();
        let mut names: Vec<&str> = raw.iter().map(|s| s.name).collect();
        names.sort_unstable();
        let unique = names.len();
        names.dedup();
        assert_eq!(unique, names.len(), "duplicate sprite names");
        for s in &raw {
            assert!(s.w > 0 && s.h > 0, "{} has zero size", s.name);
            let opaque = s.pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
            assert!(opaque > 0, "{} is fully transparent", s.name);
            for px in s.pixels.chunks_exact(4) {
                assert!(
                    px[3] == 0 || px[3] == 255,
                    "{} bakes soft alpha ({}), fades must step the palette",
                    s.name,
                    px[3]
                );
            }
        }

        let data = build_atlas_data();
        assert_eq!(data.frames.len(), raw.len());
        for (name, frame) in &data.frames {
            assert!(
                frame.x as u32 + frame.w as u32 <= data.width
                    && frame.y as u32 + frame.h as u32 <= data.height,
                "{name} spills outside the atlas"
            );
        }
        for anim in ALL_ANIMS {
            assert!(!anim.frames.is_empty());
            for frame in anim.frames {
                assert!(data.frames.contains_key(frame), "anim frame {frame} is missing");
            }
        }
        assert!(
            data.width * data.height * 4 == data.rgba.len() as u32,
            "atlas buffer size mismatch"
        );
    }

    #[test]
    fn splash_tiers_scale_with_intent() {
        let surface = TestLagoon;
        let mut small = ParticleState::default();
        small.emit_burst(&burst(280.0, 155.0, 4, 24.0, 0.0), &surface);
        let mut click = ParticleState::default();
        click.emit_burst(&burst(280.0, 155.0, 10, 48.0, 1.0), &surface);
        let mut heavy = ParticleState::default();
        heavy.emit_burst(&burst(280.0, 155.0, 18, 68.0, 1.5), &surface);

        let is_drop = |k: &Kind| matches!(k, Kind::Drop { .. });
        let is_spike = |k: &Kind| matches!(k, Kind::Spike { .. });
        let is_ring = |k: &Kind| matches!(k, Kind::Ring);

        assert_eq!(count_kind(&small, is_ring), 1);
        assert_eq!(count_kind(&small, is_spike), 3);
        assert!((4..=5).contains(&count_kind(&small, is_drop)));

        assert_eq!(count_kind(&click, is_ring), 2);
        assert_eq!(count_kind(&click, is_spike), 5);
        assert_eq!(count_kind(&click, is_drop), 11); // 9 immediate + 2 delayed
        assert_eq!(count_kind(&click, |k| matches!(k, Kind::Fleck)), 6);

        assert_eq!(count_kind(&heavy, is_ring), 3);
        assert_eq!(count_kind(&heavy, is_spike), 10); // 9 crown plumes + delayed rebound jet
        assert_eq!(count_kind(&heavy, is_drop), 21); // 16 immediate + 5 delayed
        assert_eq!(count_kind(&heavy, |k| matches!(k, Kind::Fleck)), 9);
        assert!(heavy.particles.len() > click.particles.len());
        assert!(click.particles.len() > small.particles.len());
    }

    #[test]
    fn droplets_land_and_never_vanish_midair() {
        let surface = TestLagoon;
        let mut state = ParticleState::default();
        state.emit_burst(&burst(280.0, 155.0, 18, 68.0, 1.5), &surface);
        let mut ripples = Vec::new();
        let mut saw_drops_rise = false;
        let mut max_live = 0usize;
        for _ in 0..480 {
            ripples.extend(state.step(1.0 / 60.0, &surface));
            max_live = max_live.max(state.particles.len());
            if state
                .particles
                .iter()
                .any(|p| matches!(p.kind, Kind::Drop { .. }) && p.z > 4.0)
            {
                saw_drops_rise = true;
            }
            // No Drop/Spike particle may survive past its safety ttl, and none
            // should be culled while still high above the water.
            for p in &state.particles {
                if matches!(p.kind, Kind::Drop { .. } | Kind::Spike { .. }) {
                    assert!(
                        p.age < 3.5,
                        "ballistic particle outlived its flight safety window"
                    );
                }
            }
        }
        assert!(saw_drops_rise, "droplets never left the surface");
        assert!(max_live > 20, "heavy splash was far too sparse");
        assert!(!ripples.is_empty(), "droplet landings never rippled the water");
        assert_eq!(
            count_kind(&state, |k| matches!(k, Kind::Drop { .. } | Kind::Spike { .. })),
            0,
            "every droplet should have landed within 8 seconds"
        );
        assert!(
            state.particles.is_empty(),
            "burst VFX should be fully gone after 8 seconds, left: {:?}",
            state
                .particles
                .iter()
                .map(|p| format!("{:?}@{:.2}", p.kind, p.age))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn particle_cap_is_enforced() {
        let surface = TestLagoon;
        let mut state = ParticleState::default();
        for _ in 0..40 {
            state.emit_burst(&burst(280.0, 155.0, 18, 68.0, 1.5), &surface);
        }
        assert!(state.particles.len() <= MAX_PARTICLES);
        for _ in 0..120 {
            let _ = state.step(1.0 / 60.0, &surface);
            assert!(state.particles.len() <= MAX_PARTICLES);
        }
    }

    struct TestRiver;

    impl SurfaceView for TestRiver {
        fn kind_at(&self, vx: f32, vy: f32) -> TileKind {
            if vx >= 0.0
                && vx <= 480.0
                && vy >= 0.0
                && vy <= 270.0
                && (vy - river_center_y(vx)).abs() < river_half_width(vx) * 0.85
            {
                TileKind::Water
            } else {
                TileKind::Grass
            }
        }

        fn depth_at(&self, vx: f32, vy: f32) -> f32 {
            if self.kind_at(vx, vy) == TileKind::Water {
                0.4
            } else {
                0.0
            }
        }

        fn flow_at(&self, _vx: f32, _vy: f32) -> (f32, f32, f32) {
            (1.0, 0.0, 1.0)
        }
    }

    #[test]
    fn river_scene_has_current_life_and_clean_switch() {
        let lagoon = TestLagoon;
        let river = TestRiver;
        let mut state = ParticleState::default();
        state.emit_burst(&burst(200.0, 120.0, 10, 48.0, 1.0), &lagoon);
        assert!(!state.particles.is_empty());
        state.sync_scene(7, WaterSceneKind::River);
        assert!(
            state.particles.is_empty(),
            "scene switch must clear every old particle"
        );
        state.sync_scene(7, WaterSceneKind::River); // idempotent

        let mut saw_float = false;
        let mut saw_spray = false;
        let mut max_floats = 0usize;
        for _ in 0..(40 * 60) {
            state.tick_ambient(1.0 / 60.0, &river, WaterSceneKind::River);
            let _ = state.step(1.0 / 60.0, &river);
            let floats = count_kind(&state, |k| matches!(k, Kind::RiverFloat { .. }));
            max_floats = max_floats.max(floats);
            assert!(floats <= RIVER_FLOAT_MAX, "too many river floats: {floats}");
            assert!(state.particles.len() <= MAX_PARTICLES);
            saw_float |= floats > 0;
            saw_spray |= state
                .particles
                .iter()
                .any(|p| matches!(p.kind, Kind::Mist) || matches!(p.kind, Kind::Drop { .. }));
            for p in &state.particles {
                if matches!(p.kind, Kind::RiverFloat { .. }) {
                    assert!(
                        is_open_water(&river, p.pos.x, p.pos.y),
                        "a floating petal/leaf/foam left the channel at {:?}",
                        p.pos
                    );
                }
            }
        }
        assert!(saw_float, "no petals/leaves/foam floated down the river");
        assert!(saw_spray, "no boulder spray ever spawned");
        assert!(max_floats >= 3, "the current should carry several floats");
    }

    #[test]
    fn wake_steps_emit_crests_and_spray_that_settle() {
        let surface = TestLagoon;
        let mut state = ParticleState::default();
        let dir = Vec2::new(1.0, 0.0);
        let perp = Vec2::new(0.0, 1.0);
        for posture in [
            WaterPosture::WadeAnkle,
            WaterPosture::WadeKnee,
            WaterPosture::WadeWaist,
            WaterPosture::Swim,
        ] {
            let before = state.particles.len();
            state.emit_wake_step(
                Vec2::new(200.0, 130.0),
                dir,
                perp,
                1.0,
                posture,
                false,
            );
            assert!(
                state.particles.len() > before,
                "wake step for {posture:?} emitted nothing"
            );
        }
        // Each step: 2 wake crests + 1 foam fleck.
        assert_eq!(
            count_kind(&state, |k| matches!(k, Kind::Fleck)),
            12,
            "expected 2 crests + 1 fleck per wake step"
        );
        for _ in 0..240 {
            let _ = state.step(1.0 / 60.0, &surface);
        }
        assert!(
            state.particles.is_empty(),
            "wake crests and spray should settle within 4 seconds"
        );
    }

    #[test]
    fn footprints_are_shaped_ground_decals_with_clean_lifecycle() {
        let surface = TestLagoon;
        let mut state = ParticleState::default();
        // Mirrors follow travel heading + foot side; base prints point down / right.
        let (axis_r, fx_r, fy_r) = footstep_flips(Vec2::new(1.0, 0.0), -1.0);
        assert_eq!(axis_r, PrintAxis::Horizontal);
        assert!(!fx_r && !fy_r);
        let (_, fx_l, fy_l) = footstep_flips(Vec2::new(-1.0, 0.0), -1.0);
        assert!(fx_l && !fy_l);
        let (axis_up, _, fy_up) = footstep_flips(Vec2::new(0.0, -1.0), -1.0);
        assert_eq!(axis_up, PrintAxis::Vertical);
        assert!(fy_up);
        let (axis_d, fx_d, fy_d) = footstep_flips(Vec2::new(0.0, 1.0), 1.0);
        assert_eq!(axis_d, PrintAxis::Vertical);
        assert!(fx_d && !fy_d);

        // Wet feet leave dark wet prints on dry sand for the first steps, then dry prints.
        state.tracker.wet_prints_left = 2;
        let dir = Vec2::new(1.0, 0.0);
        state.emit_footprint(Vec2::new(120.0, 120.0), dir, 1.0, TileKind::DrySand);
        state.emit_footprint(Vec2::new(128.0, 120.0), dir, -1.0, TileKind::DrySand);
        state.emit_footprint(Vec2::new(136.0, 120.0), dir, 1.0, TileKind::DrySand);
        let prints: Vec<Particle> = state
            .particles
            .iter()
            .copied()
            .filter(|p| matches!(p.kind, Kind::Footprint { .. }))
            .collect();
        assert_eq!(prints.len(), 3);
        assert_eq!(prints[0].layer, Layer::Ground);
        assert!(prints[0].anim.frames[0].starts_with("print_w_"));
        assert!(prints[1].anim.frames[0].starts_with("print_w_"));
        assert!(prints[2].anim.frames[0].starts_with("print_d_"));
        assert!(
            prints[0].ttl > prints[2].ttl,
            "wet prints should outlast dry ones"
        );
        assert!(prints[0].flip_y != prints[1].flip_y, "alternating feet mirror");

        // Stage progression on a dry horizontal print: h0 -> h1 -> h2 -> h3.
        let mut seen = [false; 4];
        for _ in 0..(6 * 60) {
            let _ = state.step(1.0 / 60.0, &surface);
            for p in &state.particles {
                if matches!(p.kind, Kind::Footprint { .. }) {
                    let name = p.anim.frames[0];
                    for (i, suffix) in ["_h0", "_h1", "_h2", "_h3"].iter().enumerate() {
                        if name.ends_with(suffix) {
                            seen[i] = true;
                        }
                    }
                }
            }
        }
        assert!(
            seen.iter().all(|s| *s),
            "footprint missed a crumble stage: {seen:?}"
        );
        assert!(
            state.particles.is_empty(),
            "footprints should be gone once their lifetime ends"
        );
    }

    #[test]
    fn footprint_trail_is_capped_and_grains_settle() {
        let surface = TestLagoon;
        let mut state = ParticleState::default();
        let dir = Vec2::new(1.0, 0.0);
        for i in 0..(PRINT_MAX + 20) {
            state.emit_footprint(
                Vec2::new(100.0 + (i % 40) as f32, 120.0),
                dir,
                if i % 2 == 0 { 1.0 } else { -1.0 },
                TileKind::DrySand,
            );
        }
        assert_eq!(
            count_kind(&state, |k| matches!(k, Kind::Footprint { .. })),
            PRINT_MAX,
            "live boot-print budget should recycle the oldest print"
        );
        state.emit_sand_grains(Vec2::new(120.0, 120.0), dir, 1.0, 3);
        let mut peak = 0.0_f32;
        for _ in 0..300 {
            let _ = state.step(1.0 / 60.0, &surface);
            for p in &state.particles {
                if matches!(p.kind, Kind::Grain { .. }) {
                    peak = peak.max(p.z);
                }
            }
        }
        assert!(peak > 1.0, "kicked sand grains should arc upward");
        assert_eq!(
            count_kind(&state, |k| matches!(k, Kind::Grain { .. })),
            0,
            "grains should settle and vanish"
        );
    }

    #[test]
    fn ambient_world_stays_restrained() {
        let surface = TestLagoon;
        let mut state = ParticleState::default();
        let mut saw_petal = false;
        let mut saw_leaf = false;
        let mut saw_mist = false;
        let mut saw_bubble = false;
        let mut saw_firefly = false;
        let mut saw_glint = false;
        for _ in 0..(60 * 60) {
            state.tick_ambient(1.0 / 60.0, &surface, WaterSceneKind::Cenote);
            let _ = state.step(1.0 / 60.0, &surface);
            assert!(state.particles.len() <= MAX_PARTICLES);
            let flies = count_kind(&state, |k| matches!(k, Kind::Firefly { .. }));
            assert!(flies <= FIREFLY_MAX, "too many fireflies: {flies}");
            let mist = count_kind(&state, |k| matches!(k, Kind::Mist));
            assert!(mist <= 7, "too many mist puffs: {mist}");
            let bubbles = count_kind(&state, |k| matches!(k, Kind::Bubble { .. }));
            // Ambient pool bubbles (cap 4) plus the waterfall foot froth fizz (cap 6).
            assert!(bubbles <= 11, "too many bubbles: {bubbles}");
            let petals = count_kind(
                &state,
                |k| {
                    matches!(
                        k,
                        Kind::Drift {
                            variant: DriftKind::PetalPink | DriftKind::PetalCream,
                            ..
                        }
                    )
                },
            );
            assert!(petals <= 3, "too many petals: {petals}");
            let leaves = count_kind(
                &state,
                |k| matches!(k, Kind::Drift { variant: DriftKind::Leaf, .. }),
            );
            assert!(leaves <= 2, "too many leaves: {leaves}");
            let glints = state
                .particles
                .iter()
                .filter(|p| {
                    matches!(p.kind, Kind::Sparkle)
                        && (std::ptr::eq(p.anim, &GLINT) || std::ptr::eq(p.anim, &GLINT_S))
                })
                .count();
            assert!(glints <= 8, "too many surface glints: {glints}");

            saw_petal |= petals > 0;
            saw_leaf |= leaves > 0;
            saw_mist |= mist > 0;
            saw_bubble |= bubbles > 0;
            saw_firefly |= flies > 0;
            saw_glint |= glints > 0;
        }
        assert!(saw_petal, "no petals ever spawned");
        assert!(saw_leaf, "no leaves ever spawned");
        assert!(saw_mist, "no waterfall mist ever spawned");
        assert!(saw_bubble, "no ambient bubbles ever spawned");
        assert!(saw_firefly, "no fireflies ever spawned");
        assert!(saw_glint, "no surface glints ever spawned");
    }

    struct TestWaterfallFlow {
        hot_x: f32,
    }

    impl SurfaceView for TestWaterfallFlow {
        fn kind_at(&self, vx: f32, vy: f32) -> TileKind {
            if vx >= 0.0 && vx <= 480.0 && vy >= 72.0 && vy <= 270.0 {
                TileKind::Water
            } else {
                TileKind::Grass
            }
        }

        fn depth_at(&self, vx: f32, vy: f32) -> f32 {
            if self.kind_at(vx, vy) == TileKind::Water {
                0.45
            } else {
                0.0
            }
        }

        fn waterfall_flow_at(&self, vx: f32, _vy: f32) -> f32 {
            if (vx - self.hot_x).abs() <= 3.0 {
                0.95
            } else {
                0.0
            }
        }
    }

    #[test]
    fn waterfall_spray_and_mist_follow_the_live_stream() {
        // Only one third of the fall carries strong live streams.
        let hot_x = WATERFALL_X + 11.0;
        let surface = TestWaterfallFlow { hot_x };
        let mut state = ParticleState::default();
        state.sync_scene(1, WaterSceneKind::Cenote);
        for _ in 0..(60 * 2) {
            state.tick_ambient(1.0 / 60.0, &surface, WaterSceneKind::Cenote);
        }
        let near_hot = |x: f32| (x - hot_x).abs() < 11.0;
        let drops: Vec<_> = state
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::Drop { .. } | Kind::Spike { .. }))
            .collect();
        let mists: Vec<_> = state
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::Mist))
            .collect();
        let rings: Vec<_> = state
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::Ring))
            .collect();
        assert!(
            drops.len() >= 6,
            "expected waterfall spray + crown jets, got {}",
            drops.len()
        );
        assert!(
            drops.iter().all(|p| near_hot(p.pos.x)),
            "spray should erupt only at the strong stream column: {:?}",
            drops.iter().map(|p| p.pos.x).collect::<Vec<_>>()
        );
        assert!(mists.len() >= 2, "expected mist puffs, got {}", mists.len());
        assert!(
            mists.iter().all(|p| near_hot(p.pos.x)),
            "mist should lift off the strong stream column: {:?}",
            mists.iter().map(|p| p.pos.x).collect::<Vec<_>>()
        );
        assert!(
            !rings.is_empty(),
            "expected a crown impact ring on the strong stream"
        );
        assert!(rings.iter().all(|p| near_hot(p.pos.x)));
        // Splashes stay at the pool surface right under the fall.
        for p in &drops {
            assert!(
                p.pos.y > WATERFALL_BOT_Y - 4.0 && p.pos.y < WATERFALL_BOT_Y + 8.0,
                "waterfall spray strayed from the impact line: {:?}",
                p.pos
            );
        }

        // White-topped fall streaks race down the sheet face inside the carved fall width.
        let streaks: Vec<_> = state
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::FallStreak))
            .collect();
        assert!(
            streaks.len() >= 4,
            "expected fall streaks sliding down the sheet, got {}",
            streaks.len()
        );
        for p in &streaks {
            assert!(
                near_hot(p.pos.x) && p.pos.x > WATERFALL_X - 12.0 && p.pos.x < WATERFALL_X + 12.0,
                "fall streak outside the strong stream / carved face: {:?}",
                p.pos
            );
            assert!(
                p.pos.y >= WATERFALL_TOP_Y + 12.0 && p.pos.y <= WATERFALL_BOT_Y - 6.0,
                "fall streak spawned off the falling face: {:?}",
                p.pos
            );
        }
        // One fixed step moves a streak straight down at its own fall speed.
        let mut streak = Particle::new(
            Kind::FallStreak,
            Vec2::new(hot_x, WATERFALL_TOP_Y + 14.0),
            0.0,
            Vec2::new(0.0, 90.0),
            0.0,
            &STREAK_S,
            Layer::Mist,
            0.0,
            0.4,
        );
        let mut ripples = Vec::new();
        let mut spawns = Vec::new();
        let mut rng = 7_u64;
        let alive = simulate_particle(
            &mut streak,
            1.0 / 60.0,
            &surface,
            &mut ripples,
            &mut spawns,
            &mut rng,
        );
        assert!(alive, "fall streak should stay alive in mid-fall");
        assert!(
            (streak.pos.y - (WATERFALL_TOP_Y + 14.0 + 1.5)).abs() < 0.01,
            "fall streak should slide down at its fall speed, y={}",
            streak.pos.y
        );

        // Whitewater fizz: popping bubbles and foam flecks churn in the foam ring at the foot.
        let foot_bubbles: Vec<_> = state
            .particles
            .iter()
            .filter(|p| {
                matches!(p.kind, Kind::Bubble { .. })
                    && (p.pos.x - hot_x).abs() < 12.0
                    && (p.pos.y - WATERFALL_BOT_Y).abs() < 8.0
            })
            .collect();
        assert!(
            foot_bubbles.len() >= 2,
            "expected froth bubbles at the strong stream's foot, got {}",
            foot_bubbles.len()
        );
    }

    #[test]
    fn simulation_is_deterministic() {
        let surface = TestLagoon;
        let mut a = ParticleState::default();
        let mut b = ParticleState::default();
        for s in [&mut a, &mut b] {
            s.emit_burst(&burst(280.0, 155.0, 18, 68.0, 1.5), &surface);
            s.emit_burst(&burst(230.0, 130.0, 10, 48.0, 1.0), &surface);
        }
        let mut ra = Vec::new();
        let mut rb = Vec::new();
        for _ in 0..300 {
            for s in [&mut a, &mut b] {
                s.tick_ambient(1.0 / 60.0, &surface, WaterSceneKind::Cenote);
            }
            ra.extend(a.step(1.0 / 60.0, &surface));
            rb.extend(b.step(1.0 / 60.0, &surface));
        }
        assert_eq!(ra, rb, "ripple stream diverged between identical runs");
        assert_eq!(
            format!("{:?}", a.particles),
            format!("{:?}", b.particles),
            "particle state diverged between identical runs"
        );
    }

    struct TestBeach {
        reach: f32,
    }

    impl SurfaceView for TestBeach {
        fn kind_at(&self, vx: f32, vy: f32) -> TileKind {
            if vx >= 0.0 && vx <= 480.0 && vy >= 0.0 && vy <= 270.0 {
                if vy >= beach_shore_y(vx) {
                    TileKind::Water
                } else {
                    TileKind::DrySand
                }
            } else {
                TileKind::CliffWall
            }
        }

        fn depth_at(&self, vx: f32, vy: f32) -> f32 {
            if self.kind_at(vx, vy) == TileKind::Water {
                ((vy - beach_shore_y(vx)).max(0.0) / 120.0).clamp(0.03, 0.95)
            } else {
                0.0
            }
        }

        fn swash_reach_at(&self, vx: f32) -> f32 {
            if (120.0..=320.0).contains(&vx) {
                self.reach
            } else {
                0.0
            }
        }
    }

    #[test]
    fn shore_break_spray_follows_strong_swash_and_stays_quiet_when_calm() {
        // Calm waterline: weak run-up never trips the synchronized shore-break spray.
        let calm = TestBeach { reach: 3.0 };
        let mut calm_state = ParticleState::default();
        calm_state.sync_scene(1, WaterSceneKind::Beach);
        for _ in 0..30 {
            calm_state.tick_ambient(0.05, &calm, WaterSceneKind::Beach);
        }
        let near_shore = |p: &Particle| {
            let shore_y = beach_shore_y(p.pos.x);
            p.pos.y >= shore_y - 1.0 && p.pos.y < shore_y + 7.0
        };
        let calm_shore_drops = calm_state
            .particles
            .iter()
            .filter(|p| matches!(p.kind, Kind::Drop { .. }) && near_shore(p))
            .count();

        // A live crest washing up the beach: droplets + foam flecks erupt at the waterline
        // of the strongest breaking section.
        let breaking = TestBeach { reach: 15.0 };
        let mut state = ParticleState::default();
        state.sync_scene(1, WaterSceneKind::Beach);
        for _ in 0..30 {
            state.tick_ambient(0.05, &breaking, WaterSceneKind::Beach);
        }
        let shore_drops: Vec<Particle> = state
            .particles
            .iter()
            .copied()
            .filter(|p| matches!(p.kind, Kind::Drop { .. }) && near_shore(p))
            .collect();
        let drops = shore_drops.len();
        let flecks = count_kind(&state, |k| matches!(k, Kind::Fleck));
        assert!(
            drops >= 8,
            "expected synchronized shore-break spray, got {drops} droplets"
        );
        assert!(flecks >= 4, "expected foam flecks on the swash lip, got {flecks}");
        assert!(
            calm_shore_drops == 0,
            "calm waterline should not burst spray, got {calm_shore_drops} droplets"
        );
        for p in &shore_drops {
            assert!(
                (105.0..=335.0).contains(&p.pos.x),
                "spray spawned away from the breaking section: {:?}",
                p.pos
            );
        }
    }
}
