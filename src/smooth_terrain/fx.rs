//! Context-aware player particle FX for the smooth-terrain game.
//!
//! A self-contained, renderer-independent particle simulation plus a small Bevy
//! adapter that renders it through one nearest-filtered pixel-sprite atlas and a
//! fixed pool of top-level sprite entities. Nothing here reads or mutates the water
//! particle module, the player, or the terrain runtime: the runtime pushes
//! [`PlayerFxEvent`]s into [`PlayerFxQueue`] and this plugin consumes them in
//! [`PlayerFxSet`] (`ingest -> step -> sync`, chained inside the set).
//!
//! Design rules (same pixel discipline as the rest of the project):
//! - 1:1 hand-authored pixel masks in one small nearest-filtered atlas; every
//!   pixel alpha is 0 or 255. There are no alpha fades, runtime scale, rotation or
//!   smooth animation: dust puffs grow then erode through pre-drawn frames while
//!   the tint steps `dust_light -> dust_mid -> dust_deep`, glints twinkle through
//!   discrete frames and rings expand through three pre-drawn dashed stages.
//! - Masks are grayscale white (`W` 255, `S` 200, `D` 148, `.` transparent) and
//!   are tinted per biome with `Sprite.color`, so the whole atlas stays under
//!   128 px wide while every biome gets its own palette.
//! - The pure simulation ([`PlayerFxSim`]) never touches Bevy resources. Positions
//!   are world pixels / ground screen rows (`x` right, `y` DOWN), the same
//!   convention as the player transform `(x, -y, z)` in `runtime.rs`; `lift` is
//!   the visual height above the ground row.
//! - Layers are fixed z bands: ground decals at [`Z_GROUND`] (behind every
//!   sprite), back dust at [`Z_BACK`] (below the entire prop/player band, even
//!   tall off-screen-base canopies and uphill hops), front dust at [`Z_FRONT`]
//!   (above every sprite and prop). No camera dependency is needed.
//! - Capacity is hard-bounded: at most [`FX_POOL_SIZE`] live particles. Ambient
//!   motes are additionally capped at [`FX_AMBIENT_CAP`] and cannot spawn while
//!   fewer than [`FX_AMBIENT_HEADROOM`] slots remain free, so gameplay bursts
//!   (landings above all) always have room.
//!
//! Integration:
//! ```ignore
//! app.add_plugins(PlayerFxPlugin)
//!     .configure_sets(Update, PlayerFxSet.after(SmoothSet::Move));
//! // while moving:
//! fx.push(PlayerFxEvent::Footstep { x, y: ground_screen_y, dir, theme, run, side });
//! ```
//!
//! Biome dust palettes (`theme_palette`), for reference:
//!
//! | Biome | dust light | dust mid | dust deep |
//! |---|---|---|---|
//! | EmeraldMeadow | 246,232,196 | 222,198,152 | 176,148,104 |
//! | AutumnWoodland | 242,206,150 | 214,166,108 | 162,112,66 |
//! | BorealTaiga | 214,220,206 | 174,186,172 | 124,138,128 |
//! | SnowyAlpine | 255,255,255 | 216,236,252 | 168,206,240 |
//! | GloamfenMarsh | 172,156,102 | 134,118,78 | 88,76,54 |
//! | SunlitSavanna | 252,232,170 | 230,194,116 | 178,136,72 |
//! | SunbakedDesert | 255,238,190 | 246,214,146 | 206,158,98 |
//! | Rainforest | 172,134,92 | 130,96,64 | 88,62,42 |
//! | HighlandRock | 226,224,214 | 188,186,178 | 136,134,130 |

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    sprite::Anchor,
};
use terrain_smooth::Biome;

// ============================================================================
// PUBLIC CONTRACT
// ============================================================================

/// Hard pool / live-particle budget. The simulation never exceeds this.
pub const FX_POOL_SIZE: usize = 192;

/// Maximum ambient motes alive at once (kept well below the pool budget).
pub const FX_AMBIENT_CAP: usize = 26;

/// Slots reserved for gameplay bursts: ambient never spawns while fewer than
/// this many pool slots are free.
pub const FX_AMBIENT_HEADROOM: usize = 40;

/// Default deterministic seed for the plugin's simulation.
pub const FX_SEED: u64 = 0xF00D_5EED_1234_ABCD;

/// Fixed z band for ground decals (rings, motion streaks): behind every sprite
/// and prop (tiles are z = 0; props/player occupy roughly 2.365..=2.80).
pub const Z_GROUND: f32 = 2.30;
/// Fixed z band for dust behind the player: below the whole prop band
/// (lowest visible prop z ≈ 2.365) and below the player even at the highest
/// uphill hop (player z ≥ ≈ 2.42).
pub const Z_BACK: f32 = 2.33;
/// Fixed z band for dust in front of everything: above tall trees whose
/// off-screen base rows reach z ≈ 2.80, and above the player.
pub const Z_FRONT: f32 = 3.00;

/// Which foot produced a footfall (drives sideways spread and chip parity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FootSide {
    Left,
    Right,
}

/// Everything the runtime can tell the player FX simulation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerFxEvent {
    /// Ground footfall behind the heel. (x, y) = world px, y DOWN, on the ground screen row. `dir` = normalized movement direction (dx, dy). `run` = sprint.
    Footstep { x: f32, y: f32, dir: [f32; 2], theme: Biome, run: bool, side: FootSide },
    /// Jump push-off at feet.
    Takeoff { x: f32, y: f32, dir: [f32; 2], theme: Biome },
    /// Highest point of a hop (subtle sparkle/wisp). `y` is the AIR screen row
    /// (`ground_y - jump_z`); the sim floats the glints 8–12px above it.
    Apex { x: f32, y: f32, theme: Biome },
    /// Landing at feet. `impact` 0..=1: a normal Space hop lands at ≈0.56 (full tier,
    /// 6–8 puffs, no ring); impacts < 0.38 are a reserved gentle soft tier; `heavy` =
    /// dropped off a cliff (always the ring tier, even if impact is low).
    Land { x: f32, y: f32, theme: Biome, impact: f32, heavy: bool },
    /// Direction reversal / skid scuff. `dir` = NEW movement direction.
    Skid { x: f32, y: f32, dir: [f32; 2], theme: Biome },
    /// Walking into a cliff/blocked wall. `dir` = intended direction at wall.
    Bump { x: f32, y: f32, dir: [f32; 2], theme: Biome },
    /// Periodic subtle biome ambient mote near the player (lead calls every ~0.25–0.5s).
    Ambient { x: f32, y: f32, theme: Biome },
    /// Wading footfall at the water surface: foam fleck + aqua droplets kicked up.
    WaterStep { x: f32, y: f32, dir: [f32; 2], depth: f32, run: bool, side: FootSide, theme: Biome },
    /// Swimming stroke catch at the water surface: small foam glint + droplets off the hand.
    WaterStroke { x: f32, y: f32, dir: [f32; 2], side: FootSide, sprint: bool, theme: Biome },
    /// Remove all live particles (seed/biome teleport).
    Clear,
}

/// Per-frame event queue. Push during movement; the plugin drains it (in order)
/// in `PlayerFxSet` on the same frame when ordered after movement.
#[derive(Resource, Default, Debug)]
pub struct PlayerFxQueue {
    pub events: Vec<PlayerFxEvent>,
}

impl PlayerFxQueue {
    pub fn push(&mut self, ev: PlayerFxEvent) {
        self.events.push(ev);
    }

    pub fn clear_pending(&mut self) {
        self.events.clear();
    }
}

/// All player-FX `Update` systems run in this set, chained
/// (`ingest -> step -> sync`). Order it after movement.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlayerFxSet;

/// Adds the player particle FX: queue resource, atlas, sprite pool and the
/// chained ingest/step/sync systems. Works without a camera (world-space x/y).
pub struct PlayerFxPlugin;

impl Plugin for PlayerFxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerFxQueue>()
            .init_resource::<PlayerFxState>()
            .add_systems(
                Startup,
                (setup_player_fx_assets, setup_player_fx_pool).chain(),
            )
            .add_systems(
                Update,
                (ingest_player_fx_events, step_player_fx, sync_player_fx_sprites)
                    .chain()
                    .in_set(PlayerFxSet),
            );
    }
}

// ============================================================================
// PALETTES (per biome: dust triad + chips + glints + streak + ring)
// ============================================================================

/// All particle colours for one biome. Masks are tinted with these at draw time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FxPalette {
    /// Young dust: brightest tone, also the tint of drifting mist/fluff motes.
    pub dust_light: [u8; 3],
    /// Mid-life dust.
    pub dust_mid: [u8; 3],
    /// Old, breaking-up dust and the underside tone.
    pub dust_deep: [u8; 3],
    /// Primary chip colour (grass blades, leaves, grit).
    pub chip_a: [u8; 3],
    /// Secondary chip colour (blossom, red leaves, lichen, white snow clumps).
    pub chip_b: [u8; 3],
    /// Sparkle / glint / pollen / droplet colour.
    pub glint: [u8; 3],
    /// Firefly / warm glow colour.
    pub glow: [u8; 3],
    /// Motion-streak colour (also sand wisps).
    pub streak: [u8; 3],
    /// Ground ring, young.
    pub ring_light: [u8; 3],
    /// Ground ring, old.
    pub ring_deep: [u8; 3],
}

impl FxPalette {
    /// `[dust_light, dust_mid, dust_deep]`.
    pub fn dust(&self) -> [[u8; 3]; 3] {
        [self.dust_light, self.dust_mid, self.dust_deep]
    }
}

/// Ambient-life flavour associated with a biome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientFlavor {
    /// Meadow: pale pollen glints drifting up.
    Pollen,
    /// Autumn: tumbling leaves (plus a few gold motes).
    LeafFall,
    /// Taiga: cool mist motes and the occasional pine needle.
    Mist,
    /// Alpine: snowflakes drifting down-left with a slight sway.
    Snow,
    /// Marsh: blinking yellow-green fireflies and bog motes.
    MarshFirefly,
    /// Savanna: golden seed fluff and slow straw blades.
    Fluff,
    /// Desert: wind-blown sand streaks near the ground.
    SandWisp,
    /// Rainforest: fireflies and falling aqua droplets.
    RainforestMotes,
    /// Highland: grey grit flecks and pale lichen glints.
    Grit,
}

/// Particles per biome. Tuned to read on that biome's painted ground
/// (`terrain_smooth::biome_def(theme).ground`) while matching the warm,
/// saturated Pixel Crawler palette used by the props and the hero.
pub fn theme_palette(theme: Biome) -> FxPalette {
    match theme {
        Biome::EmeraldMeadow => FxPalette {
            dust_light: [246, 232, 196],
            dust_mid: [222, 198, 152],
            dust_deep: [176, 148, 104],
            chip_a: [166, 226, 100],
            chip_b: [250, 230, 140],
            glint: [255, 246, 186],
            glow: [250, 236, 150],
            streak: [232, 214, 168],
            ring_light: [250, 238, 206],
            ring_deep: [206, 184, 136],
        },
        Biome::AutumnWoodland => FxPalette {
            dust_light: [242, 206, 150],
            dust_mid: [214, 166, 108],
            dust_deep: [162, 112, 66],
            chip_a: [244, 150, 62],
            chip_b: [214, 86, 56],
            glint: [252, 220, 120],
            glow: [255, 190, 90],
            streak: [236, 186, 120],
            ring_light: [248, 214, 160],
            ring_deep: [200, 150, 94],
        },
        Biome::BorealTaiga => FxPalette {
            dust_light: [214, 220, 206],
            dust_mid: [174, 186, 172],
            dust_deep: [124, 138, 128],
            chip_a: [146, 196, 132],
            chip_b: [222, 232, 214],
            glint: [206, 244, 250],
            glow: [160, 226, 232],
            streak: [200, 214, 204],
            ring_light: [222, 228, 220],
            ring_deep: [156, 170, 164],
        },
        Biome::SnowyAlpine => FxPalette {
            dust_light: [255, 255, 255],
            dust_mid: [216, 236, 252],
            dust_deep: [168, 206, 240],
            chip_a: [150, 186, 226],
            chip_b: [246, 250, 255],
            glint: [206, 238, 255],
            glow: [148, 200, 244],
            streak: [232, 244, 255],
            // The ring is blue on purpose: pure white vanishes on snow ground.
            ring_light: [156, 198, 240],
            ring_deep: [110, 154, 208],
        },
        Biome::GloamfenMarsh => FxPalette {
            // Lightened a touch from raw bog-brown so dust still reads on dark marsh ground.
            dust_light: [172, 156, 102],
            dust_mid: [134, 118, 78],
            dust_deep: [88, 76, 54],
            chip_a: [188, 174, 100],
            chip_b: [120, 148, 96],
            glint: [128, 222, 198],
            glow: [206, 242, 120],
            streak: [126, 118, 84],
            ring_light: [170, 166, 112],
            ring_deep: [108, 102, 66],
        },
        Biome::SunlitSavanna => FxPalette {
            dust_light: [252, 232, 170],
            dust_mid: [230, 194, 116],
            dust_deep: [178, 136, 72],
            chip_a: [255, 226, 124],
            chip_b: [190, 140, 70],
            glint: [255, 246, 214],
            glow: [250, 224, 150],
            streak: [244, 218, 148],
            ring_light: [255, 236, 180],
            ring_deep: [206, 164, 94],
        },
        Biome::SunbakedDesert => FxPalette {
            dust_light: [255, 238, 190],
            dust_mid: [246, 214, 146],
            dust_deep: [206, 158, 98],
            chip_a: [132, 92, 56],
            chip_b: [176, 120, 70],
            glint: [255, 252, 230],
            glow: [255, 236, 160],
            streak: [250, 226, 170],
            ring_light: [255, 244, 204],
            ring_deep: [222, 180, 116],
        },
        Biome::Rainforest => FxPalette {
            // Deep soil, lifted slightly for contrast on the dark forest floor.
            dust_light: [172, 134, 92],
            dust_mid: [130, 96, 64],
            dust_deep: [88, 62, 42],
            chip_a: [170, 232, 110],
            chip_b: [104, 168, 88],
            glint: [150, 236, 228],
            glow: [196, 250, 140],
            streak: [150, 130, 92],
            ring_light: [176, 142, 98],
            ring_deep: [112, 82, 56],
        },
        Biome::HighlandRock => FxPalette {
            dust_light: [226, 224, 214],
            dust_mid: [188, 186, 178],
            dust_deep: [136, 134, 130],
            chip_a: [196, 202, 210],
            chip_b: [222, 196, 110],
            glint: [236, 232, 210],
            glow: [214, 224, 190],
            streak: [210, 206, 196],
            ring_light: [234, 232, 224],
            ring_deep: [166, 164, 158],
        },
    }
}

/// Ambient flavour for a biome.
pub fn ambient_flavor(theme: Biome) -> AmbientFlavor {
    match theme {
        Biome::EmeraldMeadow => AmbientFlavor::Pollen,
        Biome::AutumnWoodland => AmbientFlavor::LeafFall,
        Biome::BorealTaiga => AmbientFlavor::Mist,
        Biome::SnowyAlpine => AmbientFlavor::Snow,
        Biome::GloamfenMarsh => AmbientFlavor::MarshFirefly,
        Biome::SunlitSavanna => AmbientFlavor::Fluff,
        Biome::SunbakedDesert => AmbientFlavor::SandWisp,
        Biome::Rainforest => AmbientFlavor::RainforestMotes,
        Biome::HighlandRock => AmbientFlavor::Grit,
    }
}

// ============================================================================
// PIXEL MASKS + ATLAS
// ============================================================================

/// Mask glyphs: `.` transparent, `W` full white, `S` soft mid, `D` deep shade.
/// Tints multiply these grayscale values, so one mask yields a shaded sprite in
/// any palette colour. Alpha is always 0 or 255.
fn mask_rgba(ch: char) -> [u8; 4] {
    match ch {
        '.' => [0, 0, 0, 0],
        'W' => [255, 255, 255, 255],
        'S' => [200, 200, 200, 255],
        'D' => [148, 148, 148, 255],
        _ => [255, 0, 255, 255], // unknown glyph -> magenta, caught by tests
    }
}

#[cfg(test)]
fn is_known_glyph(ch: char) -> bool {
    matches!(ch, '.' | 'W' | 'S' | 'D')
}

/// Hand-drawn frames (1:1 pixel masks). All rows of a frame share one width.
const ASCII_SPRITES: &[(&str, &[&str])] = &[
    // ---- dust puffs: grow through the first frames, then break into specks ----
    ("puff_a", &["WW", "SD"]),
    ("puff_b", &[".WW", "WSD"]),
    ("puff_c", &[".WW.", "WSSW", "SDDD"]),
    ("puff_d", &[".WW..", "WSSSW", "WSDDD"]),
    ("puff_e", &[".WWW..", "WSS.WS", "WSDDDD"]),
    ("puff_f", &[".WW.W..", "WSS.SW.", "WSSWWSW", "SSDDDDD"]),
    ("puff_g", &[".W.W.", "S..S."]),
    ("puff_h", &["W.S."]),
    // ---- leaves (tumble loop: wide -> tilted -> edge-on -> tilted) ----
    ("leaf_a", &[".WW.", "WWSS", ".SS."]),
    ("leaf_b", &[".WW", "WSS"]),
    ("leaf_c", &[".W", "WS", "S."]),
    // ---- grass / straw blade ----
    ("blade_a", &["W.", "WS", "S."]),
    // ---- pebbles / grit ----
    ("grit_a", &["WS", "SD"]),
    ("grit_b", &["WS"]),
    // ---- snowflakes (plus, small, x-twinkle) ----
    ("snow_a", &[".W.", "WSW", ".W."]),
    ("snow_b", &["W.W", ".S.", "W.W"]),
    ("snow_s", &[".W", "WS"]),
    // ---- glints / sparkles: dot -> dash -> cross ----
    ("glint_0", &["W"]),
    ("glint_1", &["WSW"]),
    ("glint_2", &[".S.", "SWS", ".S."]),
    // ---- firefly / mote: 3x3 X-glow, single-pixel dim blink ----
    ("fly_a", &["S.S", ".W.", "S.S"]),
    ("fly_b", &["S"]),
    // ---- motion streaks: dim tail -> bright leading head (right / down) ----
    ("streak_h3", &["SWW"]),
    ("streak_h4", &["SSWW"]),
    ("streak_h5", &["SSWWW"]),
    ("streak_v3", &["S", "W", "W"]),
    ("streak_v4", &["S", "S", "W", "W"]),
    ("streak_v5", &["S", "S", "W", "W", "W"]),
    // ---- rainforest droplet ----
    ("drop_a", &["S", "W"]),
];

/// Generated dashed ground rings: three pre-drawn expanding stages.
// Ground rings start wider than the 18×6 hero shadow so the heavy-drop ring is
// readable around the 20×32 pack character from its very first stage (36×10 at the last).
const RING_SPRITES: [(&str, u16, u16); 3] = [("ring_0", 20, 6), ("ring_1", 28, 8), ("ring_2", 36, 10)];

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
            set_px(&mut pixels, w as usize, x, y, mask_rgba(ch));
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

/// Pre-drawn flattened ground-impact ring: a 1 px elliptical band in 3/4
/// perspective. Stage 0 (smallest) is nearly solid; later stages break into
/// dashed arcs with lace holes, so the ring disperses without alpha fades.
fn gen_dust_ring(w: u16, h: u16, stage: usize, seed: u32) -> Vec<u8> {
    let mut px = vec![0u8; w as usize * h as usize * 4];
    let rx = (w as f32 - 1.0) * 0.5;
    let ry = (h as f32 - 1.0) * 0.5;
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let band = if h <= 4 { 0.80 } else { 0.70 };
    let piece_len = if w >= 20 {
        4.2
    } else if w >= 16 {
        3.4
    } else {
        2.6
    };
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
                continue;
            }
            let nx = dx / rx;
            let ny = dy / ry;
            let d = (nx * nx + ny * ny).sqrt();
            if d < 1e-4 {
                continue;
            }
            // Approximate pixel distance to the ellipse outline.
            let grad = ((nx / rx) * (nx / rx) + (ny / ry) * (ny / ry)).sqrt();
            let dist_px = (d - 1.0).abs() * d / grad.max(1e-5);
            if dist_px > band {
                continue;
            }
            let theta = ny.atan2(nx);
            let arc = theta * (rx + ry) * 0.5;
            let piece_f = arc / piece_len;
            let piece = piece_f.floor() as i32;
            let frac = piece_f - piece_f.floor();
            let roll = (hash_u32((piece as u32) ^ seed, stage as u32 * 17 + 5) & 0xFFFF) as f32 / 65535.0;
            // Gaps multiply as the ring ages; stage 0 stays nearly closed.
            let gap = match stage {
                0 => 0.08,
                1 => 0.26,
                _ => 0.44,
            };
            if roll < gap {
                continue;
            }
            // Later stages drop the ends of arc pieces so the ring reads as dashes.
            if stage > 0 && (frac < 0.16 || frac > 0.84) && roll < 0.82 {
                continue;
            }
            // Lace holes along the front arc on the last stage.
            if stage == 2 && ny >= 0.0 && ((x as i32 + 2 * y as i32) % 3 == 0) {
                continue;
            }
            let back = ny < -0.15;
            let ch = if back {
                if roll > 0.62 { 'W' } else { 'S' }
            } else if stage == 0 {
                if roll > 0.55 { 'S' } else { 'D' }
            } else if roll > 0.78 {
                'S'
            } else {
                'D'
            };
            set_px(&mut px, w as usize, x as usize, y as usize, mask_rgba(ch));
        }
    }
    px
}

fn build_raw_sprites() -> Vec<RawSprite> {
    let mut raw: Vec<RawSprite> = ASCII_SPRITES
        .iter()
        .map(|&(name, rows)| parse_ascii(name, rows))
        .collect();
    for (i, &(name, w, h)) in RING_SPRITES.iter().enumerate() {
        raw.push(RawSprite {
            name,
            w,
            h,
            pixels: gen_dust_ring(w, h, i, 0xD057_0001),
        });
    }
    raw
}

/// One frame's location inside the atlas (and its 1:1 pixel size).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FxFrameInfo {
    pub name: &'static str,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl FxFrameInfo {
    /// Bevy sprite `rect` in atlas pixels.
    pub fn rect(&self) -> Rect {
        Rect::new(
            self.x as f32,
            self.y as f32,
            (self.x + self.w) as f32,
            (self.y + self.h) as f32,
        )
    }
}

/// Renderer-independent snapshot of the atlas, for tooling/previews/tests.
#[derive(Clone, Debug)]
pub struct FxAtlasPreview {
    pub width: u32,
    pub height: u32,
    /// RGBA8 rows, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
    /// Frames sorted by atlas position.
    pub frames: Vec<FxFrameInfo>,
}

struct FxAtlasData {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    frames: HashMap<&'static str, FxFrameInfo>,
}

const ATLAS_WIDTH: u16 = 128;
const ATLAS_PAD: u16 = 1;

fn pack_atlas(raw: Vec<RawSprite>) -> FxAtlasData {
    let mut order: Vec<usize> = (0..raw.len()).collect();
    order.sort_by_key(|&i| {
        (
            std::cmp::Reverse(raw[i].h),
            std::cmp::Reverse(raw[i].w),
            raw[i].name,
        )
    });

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
            rgba[dst..dst + s.w as usize * 4]
                .copy_from_slice(&s.pixels[src..src + s.w as usize * 4]);
        }
        frames.insert(
            s.name,
            FxFrameInfo {
                name: s.name,
                x: fx,
                y: fy,
                w: s.w,
                h: s.h,
            },
        );
    }
    FxAtlasData {
        width: width as u32,
        height: height as u32,
        rgba,
        frames,
    }
}

fn build_atlas_data() -> FxAtlasData {
    pack_atlas(build_raw_sprites())
}

/// All atlas frame names, in authoring order (tests / tooling).
pub fn preview_frames() -> Vec<&'static str> {
    build_raw_sprites().iter().map(|s| s.name).collect()
}

/// Builds the atlas pixels + frame table without touching Bevy, for the static
/// preview binary and tests.
pub fn build_atlas_preview() -> FxAtlasPreview {
    let data = build_atlas_data();
    let mut frames: Vec<FxFrameInfo> = data.frames.values().copied().collect();
    frames.sort_by(|a, b| (a.y, a.x, a.name).cmp(&(b.y, b.x, b.name)));
    FxAtlasPreview {
        width: data.width,
        height: data.height,
        rgba: data.rgba,
        frames,
    }
}

fn make_atlas_image(data: &FxAtlasData) -> Image {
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
        label: Some("player_fx_atlas_nearest".into()),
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
// ANIMATIONS (discrete pre-drawn frame sequences)
// ============================================================================

/// How a frame anchors to the particle's ground point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxAnchor {
    /// Bottom-centre of the frame sits on the ground row (dust puffs).
    BottomCenter,
    /// Frame centre sits on the particle point (chips, rings, glints, motes).
    Center,
}

/// One discrete frame sequence.
#[derive(Clone, Copy, Debug)]
pub struct FxAnimDef {
    pub frames: &'static [&'static str],
    pub fps: f32,
    pub looping: bool,
    pub anchor: FxAnchor,
}

impl FxAnimDef {
    /// Seconds until the last frame is reached (infinite loops report one cycle).
    pub fn duration(&self) -> f32 {
        if self.fps > 0.0 {
            self.frames.len() as f32 / self.fps
        } else {
            0.0
        }
    }

    /// Frame index for `age` seconds (clamped to the last frame for one-shots).
    pub fn frame_index(&self, age: f32, offset: u8) -> usize {
        let n = self.frames.len();
        if n == 0 {
            return 0;
        }
        let raw = if self.fps > 0.0 {
            (age.max(0.0) * self.fps).floor() as usize
        } else {
            0
        };
        let idx = raw.saturating_add(offset as usize);
        if self.looping {
            idx % n
        } else {
            idx.min(n - 1)
        }
    }
}

macro_rules! fx_anim {
    ($name:ident, [$($frame:literal),+ $(,)?], $fps:expr, $looping:expr, $anchor:ident) => {
        static $name: FxAnimDef = FxAnimDef {
            frames: &[$($frame),+],
            fps: $fps,
            looping: $looping,
            anchor: FxAnchor::$anchor,
        };
    };
}

// Puffs: grow then erode. Durations: Tiny 5/18 ≈ 0.278 s, Mid 6/19 ≈ 0.316 s,
// Big 6/13 ≈ 0.462 s.
fx_anim!(ANIM_PUFF_TINY, ["puff_a", "puff_b", "puff_c", "puff_g", "puff_h"], 18.0, false, BottomCenter);
fx_anim!(ANIM_PUFF_MID, ["puff_b", "puff_c", "puff_d", "puff_e", "puff_g", "puff_h"], 19.0, false, BottomCenter);
fx_anim!(ANIM_PUFF_BIG, ["puff_c", "puff_d", "puff_e", "puff_f", "puff_g", "puff_h"], 13.0, false, BottomCenter);
// Ground ring: 3 stages / 8 fps = 0.375 s.
fx_anim!(ANIM_RING, ["ring_0", "ring_1", "ring_2"], 8.0, false, Center);
// Ambient tumble loop: 4 frames / 6 fps.
fx_anim!(ANIM_LEAF_TUMBLE, ["leaf_a", "leaf_b", "leaf_c", "leaf_b"], 6.0, true, Center);
fx_anim!(ANIM_LEAF, ["leaf_a"], 0.0, false, Center);
fx_anim!(ANIM_BLADE, ["blade_a"], 0.0, false, Center);
fx_anim!(ANIM_GRIT, ["grit_a"], 0.0, false, Center);
fx_anim!(ANIM_GRIT_SMALL, ["grit_b"], 0.0, false, Center);
// Snow twinkle: plus -> small -> x -> small, 5 fps.
fx_anim!(ANIM_SNOW, ["snow_a", "snow_s", "snow_b", "snow_s"], 5.0, true, Center);
// One-shot glint: dot -> dash -> cross -> dash -> dot, 5 / 12 s ≈ 0.417 s.
fx_anim!(ANIM_GLINT, ["glint_0", "glint_1", "glint_2", "glint_1", "glint_0"], 12.0, false, Center);
// Ambient pollen twinkle loop, 4 frames / 4 fps = 1 s cycle.
fx_anim!(ANIM_POLLEN, ["glint_0", "glint_1", "glint_2", "glint_1"], 4.0, true, Center);
// Firefly blink: bright X-glow one frame, dim dot three frames, 5 fps.
fx_anim!(ANIM_FLY, ["fly_a", "fly_b", "fly_b", "fly_b"], 5.0, true, Center);
// Mist mote flicker, 2 frames / 2 fps = 1 s cycle.
fx_anim!(ANIM_MIST, ["puff_a", "puff_b"], 2.0, true, Center);
fx_anim!(ANIM_DROP, ["drop_a"], 0.0, false, Center);
// Motion streaks (horizontal / vertical, 3–5 px).
fx_anim!(ANIM_STREAK_H3, ["streak_h3"], 0.0, false, Center);
fx_anim!(ANIM_STREAK_H4, ["streak_h4"], 0.0, false, Center);
fx_anim!(ANIM_STREAK_H5, ["streak_h5"], 0.0, false, Center);
fx_anim!(ANIM_STREAK_V3, ["streak_v3"], 0.0, false, Center);
fx_anim!(ANIM_STREAK_V4, ["streak_v4"], 0.0, false, Center);
fx_anim!(ANIM_STREAK_V5, ["streak_v5"], 0.0, false, Center);

/// Every frame sequence the simulation can play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxAnim {
    PuffTiny,
    PuffMid,
    PuffBig,
    Ring,
    LeafTumble,
    Leaf,
    Blade,
    Grit,
    GritSmall,
    Snow,
    Glint,
    Pollen,
    Fly,
    Mist,
    Drop,
    StreakH3,
    StreakH4,
    StreakH5,
    StreakV3,
    StreakV4,
    StreakV5,
}

impl FxAnim {
    pub const ALL: [FxAnim; 21] = [
        FxAnim::PuffTiny,
        FxAnim::PuffMid,
        FxAnim::PuffBig,
        FxAnim::Ring,
        FxAnim::LeafTumble,
        FxAnim::Leaf,
        FxAnim::Blade,
        FxAnim::Grit,
        FxAnim::GritSmall,
        FxAnim::Snow,
        FxAnim::Glint,
        FxAnim::Pollen,
        FxAnim::Fly,
        FxAnim::Mist,
        FxAnim::Drop,
        FxAnim::StreakH3,
        FxAnim::StreakH4,
        FxAnim::StreakH5,
        FxAnim::StreakV3,
        FxAnim::StreakV4,
        FxAnim::StreakV5,
    ];

    pub fn def(self) -> &'static FxAnimDef {
        match self {
            FxAnim::PuffTiny => &ANIM_PUFF_TINY,
            FxAnim::PuffMid => &ANIM_PUFF_MID,
            FxAnim::PuffBig => &ANIM_PUFF_BIG,
            FxAnim::Ring => &ANIM_RING,
            FxAnim::LeafTumble => &ANIM_LEAF_TUMBLE,
            FxAnim::Leaf => &ANIM_LEAF,
            FxAnim::Blade => &ANIM_BLADE,
            FxAnim::Grit => &ANIM_GRIT,
            FxAnim::GritSmall => &ANIM_GRIT_SMALL,
            FxAnim::Snow => &ANIM_SNOW,
            FxAnim::Glint => &ANIM_GLINT,
            FxAnim::Pollen => &ANIM_POLLEN,
            FxAnim::Fly => &ANIM_FLY,
            FxAnim::Mist => &ANIM_MIST,
            FxAnim::Drop => &ANIM_DROP,
            FxAnim::StreakH3 => &ANIM_STREAK_H3,
            FxAnim::StreakH4 => &ANIM_STREAK_H4,
            FxAnim::StreakH5 => &ANIM_STREAK_H5,
            FxAnim::StreakV3 => &ANIM_STREAK_V3,
            FxAnim::StreakV4 => &ANIM_STREAK_V4,
            FxAnim::StreakV5 => &ANIM_STREAK_V5,
        }
    }

    pub fn frame_count(self) -> usize {
        self.def().frames.len()
    }

    /// Seconds to play the whole sequence once (or one cycle when looping).
    pub fn duration(self) -> f32 {
        self.def().duration()
    }
}

// ============================================================================
// PARTICLE DATA (pure, renderer-independent)
// ============================================================================

/// Which fixed z band a particle draws in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxLayer {
    /// Ground decals (rings, motion streaks): behind every sprite and prop.
    Ground,
    /// Dust behind the player / above-screen-foot-row particles.
    Back,
    /// Dust and motes in front of the player and props.
    Front,
}

impl FxLayer {
    pub fn z(self) -> f32 {
        match self {
            FxLayer::Ground => Z_GROUND,
            FxLayer::Back => Z_BACK,
            FxLayer::Front => Z_FRONT,
        }
    }
}

/// Palette role; dust and rings step their tint over life, the rest are fixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxTone {
    /// Dust puff: `dust_light -> dust_mid -> dust_deep` over life.
    Dust,
    /// Constant `dust_light` (ambient mist / fluff motes).
    DustLight,
    /// `chip_a`.
    Chip,
    /// `chip_b`.
    ChipAlt,
    /// `glint` (sparkles, pollen, droplets).
    Glint,
    /// `glow` (fireflies, warm accents).
    Glow,
    /// `streak` (motion streaks, sand wisps).
    Streak,
    /// Ground ring: `ring_light -> ring_deep` over life.
    Ring,
    /// Water splash droplets / wake foam body (cool aqua, biome-independent).
    Water,
    /// Water foam highlight (near-white, biome-independent).
    WaterHi,
}

/// Motion model. `lift` (visual height above the ground) is integrated
/// separately from the ground-plane position for every variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxMotion {
    /// Dust: ground drag + a small lift arc, settles on the ground.
    Dust,
    /// Ballistic chip: short lift arc, lands, rests briefly, vanishes.
    Chip,
    /// Static ground decal that plays an expanding sequence.
    Ring,
    /// Ground motion streak: fast, heavy drag, no lift.
    Streak,
    /// Twinkling glint that floats up a few pixels.
    Sparkle,
    /// Slow ambient drift (pollen, snow, sand wisps, droplets, grit): sway via render offset.
    Drift,
    /// Tumbling ambient leaf / needle: drifts and falls with sway.
    LeafFall,
    /// Wandering firefly: sinusoidal sway on both axes.
    Firefly,
}

/// One live particle. Pure data: no Bevy types, no handles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxParticle {
    pub anim: FxAnim,
    pub tone: FxTone,
    pub motion: FxMotion,
    pub layer: FxLayer,
    pub theme: Biome,
    /// Ground-plane anchor, world px, `y` DOWN.
    pub x: f32,
    pub y: f32,
    /// Visual height above the ground row in px (0 = on the ground).
    pub lift: f32,
    /// Ground-plane velocity (px/s).
    pub vx: f32,
    pub vy: f32,
    /// Lift velocity (px/s, positive = up).
    pub vl: f32,
    pub age: f32,
    pub ttl: f32,
    /// Lift gravity (px/s², pulls `lift` down). 0 for non-ballistic motion.
    pub gravity: f32,
    /// Velocity damping (1/s) on ground velocity and lift velocity.
    pub drag: f32,
    /// Horizontal sway amplitude (px) added at draw time (0 = none).
    pub sway: f32,
    pub sway_freq: f32,
    pub sway_phase: f32,
    /// Starting frame for looping animations (desyncs twinkles).
    pub frame_offset: u8,
    pub flip_x: bool,
    pub flip_y: bool,
    /// Ambient motes are counted against [`FX_AMBIENT_CAP`].
    pub ambient: bool,
}

fn particle(
    anim: FxAnim,
    tone: FxTone,
    motion: FxMotion,
    layer: FxLayer,
    theme: Biome,
    x: f32,
    y: f32,
) -> FxParticle {
    FxParticle {
        anim,
        tone,
        motion,
        layer,
        theme,
        x,
        y,
        lift: 0.0,
        vx: 0.0,
        vy: 0.0,
        vl: 0.0,
        age: 0.0,
        ttl: anim.duration().max(0.05),
        gravity: 0.0,
        drag: 0.0,
        sway: 0.0,
        sway_freq: 0.0,
        sway_phase: 0.0,
        frame_offset: 0,
        flip_x: false,
        flip_y: false,
        ambient: false,
    }
}

/// Ground-plane y decides whether dust is behind or in front of the player:
/// particles spawned toward the camera (larger world y) draw above the sprite,
/// those above the feet row draw behind it.
fn layer_for_ground(ground_y: f32, event_y: f32) -> FxLayer {
    if ground_y > event_y + 0.6 {
        FxLayer::Front
    } else {
        FxLayer::Back
    }
}

fn unit_dir(dir: [f32; 2]) -> (f32, f32) {
    let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
    if len.is_finite() && len > 1e-4 {
        (dir[0] / len, dir[1] / len)
    } else {
        (0.0, 1.0)
    }
}

fn finite_xy(x: f32, y: f32) -> bool {
    x.is_finite() && y.is_finite()
}

/// Gravity for chip arcs (px/s²). Chip lifetimes are derived from this so every
/// chip lands and then rests briefly before vanishing.
const CHIP_GRAVITY: f32 = 340.0;

// ============================================================================
// DETERMINISTIC RNG
// ============================================================================

#[derive(Clone, Debug)]
struct FxRng {
    state: u64,
}

impl FxRng {
    fn new(seed: u64) -> Self {
        let state = seed ^ 0x9E37_79B9_7F4A_7C15;
        Self {
            state: if state == 0 { 0xD1B5_4A32_D192_ED03 } else { state },
        }
    }

    /// xorshift64* — small, fast, deterministic.
    fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    /// Uniform in `[0, 1)`.
    fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }

    /// Uniform in `[-m, m]`.
    fn sym(&mut self, m: f32) -> f32 {
        self.range(-m, m)
    }

    fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    fn index(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u32() as usize) % n
        }
    }
}

// ============================================================================
// PURE SIMULATION
// ============================================================================

/// Pure particle world: emission rules, deterministic RNG and stepping.
///
/// Budget guarantees: live particles never exceed [`FX_POOL_SIZE`]; overflow is
/// dropped silently (no panics). Ambient motes never exceed [`FX_AMBIENT_CAP`]
/// and stop spawning once fewer than [`FX_AMBIENT_HEADROOM`] pool slots remain.
pub struct PlayerFxSim {
    particles: Vec<FxParticle>,
    rng: FxRng,
    /// Footstep parity (drives the alternating chip flick).
    step_count: u32,
}

impl Default for PlayerFxSim {
    fn default() -> Self {
        Self::new(FX_SEED)
    }
}

impl PlayerFxSim {
    pub fn new(seed: u64) -> Self {
        Self {
            particles: Vec::with_capacity(FX_POOL_SIZE),
            rng: FxRng::new(seed),
            step_count: 0,
        }
    }

    /// Re-seeds the RNG (deterministic streams for previews/tests).
    pub fn reseed(&mut self, seed: u64) {
        self.rng = FxRng::new(seed);
    }

    /// Live particles, oldest first (order is not meaningful after removals).
    pub fn particles(&self) -> &[FxParticle] {
        &self.particles
    }

    pub fn len(&self) -> usize {
        self.particles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Number of live ambient motes.
    pub fn ambient_live(&self) -> usize {
        self.particles.iter().filter(|p| p.ambient).count()
    }

    /// Removes every live particle (position in the queue: combined with other
    /// events in order).
    pub fn clear(&mut self) {
        self.particles.clear();
    }

    /// Handles all events in order. `Clear` empties the live set at its position.
    pub fn handle_all(&mut self, events: impl IntoIterator<Item = PlayerFxEvent>) {
        for ev in events {
            self.handle(ev);
        }
    }

    /// Applies one event, spawning its particles (dropping overflow silently).
    pub fn handle(&mut self, ev: PlayerFxEvent) {
        match ev {
            PlayerFxEvent::Footstep {
                x,
                y,
                dir,
                theme,
                run,
                side,
            } => {
                if finite_xy(x, y) {
                    self.emit_footstep(x, y, dir, theme, run, side);
                }
            }
            PlayerFxEvent::Takeoff { x, y, dir, theme } => {
                if finite_xy(x, y) {
                    self.emit_takeoff(x, y, dir, theme);
                }
            }
            PlayerFxEvent::Apex { x, y, theme } => {
                if finite_xy(x, y) {
                    self.emit_apex(x, y, theme);
                }
            }
            PlayerFxEvent::Land {
                x,
                y,
                theme,
                impact,
                heavy,
            } => {
                if finite_xy(x, y) {
                    self.emit_land(x, y, theme, impact, heavy);
                }
            }
            PlayerFxEvent::Skid { x, y, dir, theme } => {
                if finite_xy(x, y) {
                    self.emit_skid(x, y, dir, theme);
                }
            }
            PlayerFxEvent::Bump { x, y, dir, theme } => {
                if finite_xy(x, y) {
                    self.emit_bump(x, y, dir, theme);
                }
            }
            PlayerFxEvent::Ambient { x, y, theme } => {
                if finite_xy(x, y) {
                    self.emit_ambient(x, y, theme);
                }
            }
            PlayerFxEvent::WaterStep { x, y, dir, depth, run, side, theme } => {
                if finite_xy(x, y) {
                    self.emit_water_step(x, y, dir, depth, run, side, theme);
                }
            }
            PlayerFxEvent::WaterStroke { x, y, dir, side, sprint, theme } => {
                if finite_xy(x, y) {
                    self.emit_water_stroke(x, y, dir, side, sprint, theme);
                }
            }
            PlayerFxEvent::Clear => self.particles.clear(),
        }
    }

    /// Advances the simulation by `dt` seconds (clamped to `0..=0.05`). Expired
    /// particles are removed with `swap_remove` (no per-frame allocation).
    pub fn step(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.05) } else { 0.0 };
        if dt <= 0.0 {
            return;
        }
        let mut i = 0;
        while i < self.particles.len() {
            if self.particles[i].age + dt >= self.particles[i].ttl {
                self.particles.swap_remove(i);
                continue;
            }
            let p = &mut self.particles[i];
            p.age += dt;
            let damp = (-p.drag * dt).exp();
            p.vx *= damp;
            p.vy *= damp;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            if p.vl != 0.0 || p.gravity != 0.0 {
                p.vl -= p.gravity * dt;
                p.vl *= damp;
                p.lift += p.vl * dt;
                if p.lift <= 0.0 {
                    p.lift = 0.0;
                    if p.vl < 0.0 {
                        p.vl = 0.0;
                        if p.motion == FxMotion::Chip {
                            // Touchdown: skid to a stop, then rest until ttl.
                            p.vx *= 0.3;
                            p.vy *= 0.3;
                            p.gravity = 0.0;
                            p.drag = 0.0;
                        }
                    }
                }
            }
            i += 1;
        }
    }

    // ---- emission primitives -------------------------------------------------

    fn push(&mut self, p: FxParticle) {
        if self.particles.len() < FX_POOL_SIZE {
            self.particles.push(p);
        }
    }

    /// Dust puff: `y` is the ground-plane row, `lift` the initial upward lift
    /// velocity (px/s), `gravity` the downward pull on lift, `drag` the damping.
    #[allow(clippy::too_many_arguments)]
    fn spawn_puff(
        &mut self,
        theme: Biome,
        anim: FxAnim,
        x: f32,
        ground_y: f32,
        vx: f32,
        vy: f32,
        lift: f32,
        gravity: f32,
        drag: f32,
        event_y: f32,
    ) {
        let ttl = anim.duration() * self.rng.range(1.0, 1.15);
        let p = FxParticle {
            ttl,
            vx,
            vy,
            vl: lift,
            gravity,
            drag,
            layer: layer_for_ground(ground_y, event_y),
            flip_x: self.rng.chance(0.5),
            sway_phase: self.rng.range(0.0, TAU),
            ..particle(anim, FxTone::Dust, FxMotion::Dust, FxLayer::Back, theme, x, ground_y)
        };
        self.push(p);
    }

    /// Ballistic chip / leaf / pebble. `lift` is the initial upward velocity;
    /// ttl is the flight time plus a short rest so chips land before vanishing.
    fn spawn_chip(
        &mut self,
        theme: Biome,
        x: f32,
        ground_y: f32,
        vx: f32,
        vy: f32,
        lift: f32,
        event_y: f32,
    ) {
        let anim = self.chip_anim(theme);
        let tone = self.chip_tone(theme);
        let (sway, sway_freq) = if anim == FxAnim::Leaf {
            (self.rng.range(1.5, 3.2), 14.0)
        } else {
            (0.0, 0.0)
        };
        let ttl = (2.0 * lift / CHIP_GRAVITY).max(0.08) + self.rng.range(0.05, 0.10);
        let p = FxParticle {
            ttl,
            vx,
            vy,
            vl: lift,
            gravity: CHIP_GRAVITY,
            drag: 0.7,
            layer: layer_for_ground(ground_y, event_y),
            sway,
            sway_freq,
            sway_phase: self.rng.range(0.0, TAU),
            flip_x: self.rng.chance(0.5),
            ..particle(anim, tone, FxMotion::Chip, FxLayer::Back, theme, x, ground_y)
        };
        self.push(p);
    }

    fn chip_anim(&mut self, theme: Biome) -> FxAnim {
        let r = self.rng.unit();
        match theme {
            Biome::EmeraldMeadow => {
                if r < 0.65 {
                    FxAnim::Blade
                } else {
                    FxAnim::Leaf
                }
            }
            Biome::AutumnWoodland => FxAnim::Leaf,
            Biome::BorealTaiga => {
                if r < 0.70 {
                    FxAnim::Blade
                } else {
                    FxAnim::Grit
                }
            }
            Biome::SnowyAlpine => FxAnim::Grit,
            Biome::GloamfenMarsh => {
                if r < 0.60 {
                    FxAnim::Blade
                } else {
                    FxAnim::Grit
                }
            }
            Biome::SunlitSavanna => {
                if r < 0.85 {
                    FxAnim::Blade
                } else {
                    FxAnim::Grit
                }
            }
            Biome::SunbakedDesert => FxAnim::Grit,
            Biome::Rainforest => {
                if r < 0.85 {
                    FxAnim::Leaf
                } else {
                    FxAnim::Blade
                }
            }
            Biome::HighlandRock => FxAnim::Grit,
        }
    }

    fn chip_tone(&mut self, theme: Biome) -> FxTone {
        let r = self.rng.unit();
        match theme {
            // Orange / red / gold leaves.
            Biome::AutumnWoodland => {
                if r < 0.45 {
                    FxTone::Chip
                } else if r < 0.80 {
                    FxTone::ChipAlt
                } else {
                    FxTone::Glint
                }
            }
            // White snow clumps mostly, blue ice sometimes.
            Biome::SnowyAlpine => {
                if r < 0.60 {
                    FxTone::ChipAlt
                } else {
                    FxTone::Chip
                }
            }
            _ => {
                match theme {
                    // Straw-yellow blades blend into sunlit ground: mix in more dry-brown chips.
                    Biome::SunlitSavanna => {
                        if r < 0.56 {
                            FxTone::Chip
                        } else {
                            FxTone::ChipAlt
                        }
                    }
                    _ => {
                        if r < 0.68 {
                            FxTone::Chip
                        } else {
                            FxTone::ChipAlt
                        }
                    }
                }
            }
        }
    }

    /// Ground motion streak. Horizontal or vertical frames are picked from the
    /// dominant velocity axis; flips keep the bright leading end forward.
    fn spawn_streak(&mut self, theme: Biome, x: f32, y: f32, vx: f32, vy: f32, len: u8) {
        let (anim, flip_x, flip_y) = streak_anim(vx, vy, len);
        let ttl = self.rng.range(0.13, 0.23);
        let p = FxParticle {
            ttl,
            vx,
            vy,
            drag: 8.0,
            flip_x,
            flip_y,
            ..particle(anim, FxTone::Streak, FxMotion::Streak, FxLayer::Ground, theme, x, y)
        };
        self.push(p);
    }

    fn spawn_ring(&mut self, theme: Biome, x: f32, y: f32) {
        let anim = FxAnim::Ring;
        let ttl = anim.duration() * self.rng.range(1.0, 1.08);
        let p = FxParticle {
            ttl,
            ..particle(anim, FxTone::Ring, FxMotion::Ring, FxLayer::Ground, theme, x, y)
        };
        self.push(p);
    }

    fn spawn_glint(&mut self, theme: Biome, x: f32, y: f32, lift: f32, tone: FxTone) {
        let anim = FxAnim::Glint;
        let p = FxParticle {
            lift,
            vx: self.rng.sym(6.0),
            vy: self.rng.sym(2.0),
            vl: self.rng.range(2.0, 8.0),
            ttl: anim.duration() * self.rng.range(0.82, 1.0),
            drag: 2.0,
            layer: FxLayer::Front,
            flip_x: self.rng.chance(0.5),
            ..particle(anim, tone, FxMotion::Sparkle, FxLayer::Front, theme, x, y)
        };
        self.push(p);
    }

    // ---- gameplay events -----------------------------------------------------

    fn emit_footstep(
        &mut self,
        x: f32,
        y: f32,
        dir: [f32; 2],
        theme: Biome,
        run: bool,
        side: FootSide,
    ) {
        let (dx, dy) = unit_dir(dir);
        let (px, py) = (-dy, dx);
        let ss = if side == FootSide::Left { -1.0 } else { 1.0 };
        self.step_count = self.step_count.wrapping_add(1);
        let odd_step = self.step_count & 1 == 1;

        if run {
            // 4–5 larger, faster puffs kicked behind the heel.
            let n = 4 + usize::from(self.rng.chance(0.5));
            for _ in 0..n {
                let along = self.rng.range(1.8, 6.5);
                let across = ss * self.rng.range(0.4, 3.8) + self.rng.sym(1.6);
                let gx = x - dx * along + px * across;
                let gy = y - dy * along + py * across;
                let speed = self.rng.range(22.0, 40.0);
                let cross = ss * self.rng.range(1.0, 7.0) + self.rng.sym(8.0);
                let lift = self.rng.range(10.0, 22.0);
                self.spawn_puff(
                    theme,
                    FxAnim::PuffMid,
                    gx,
                    gy,
                    -dx * speed + px * cross,
                    -dy * speed + py * cross,
                    lift,
                    36.0,
                    4.6,
                    y,
                );
            }
            // 1–2 chips.
            let chips = 1 + usize::from(self.rng.chance(0.5));
            for _ in 0..chips {
                let along = self.rng.range(1.5, 5.0);
                let across = ss * self.rng.range(0.5, 3.5) + self.rng.sym(2.0);
                let gx = x - dx * along + px * across;
                let gy = y - dy * along + py * across;
                let speed = self.rng.range(22.0, 40.0);
                let cross = self.rng.sym(16.0) + ss * self.rng.range(2.0, 10.0);
                let vl = self.rng.range(38.0, 58.0);
                self.spawn_chip(
                    theme,
                    gx,
                    gy,
                    -dx * speed + px * cross,
                    -dy * speed + py * cross,
                    vl,
                    y,
                );
            }
            // Occasional short ground streak behind the heel.
            if self.rng.chance(0.55) {
                let along = self.rng.range(2.0, 5.0);
                let across = ss * self.rng.range(0.0, 2.0) + self.rng.sym(1.0);
                let speed = self.rng.range(42.0, 70.0);
                let len = 3 + self.rng.index(3) as u8;
                self.spawn_streak(
                    theme,
                    x - dx * along + px * across,
                    y - dy * along + py * across,
                    -dx * speed,
                    -dy * speed,
                    len,
                );
            }
        } else {
            // 2–3 small low puffs behind the heel (readable at 1× on noisy ground
            // without matching the run burst).
            let n = 2 + usize::from(self.rng.chance(0.4));
            for _ in 0..n {
                let along = self.rng.range(1.5, 4.5);
                let across = ss * self.rng.range(0.3, 2.4) + self.rng.sym(1.0);
                let gx = x - dx * along + px * across;
                let gy = y - dy * along + py * across;
                let speed = self.rng.range(10.0, 19.0);
                let cross = self.rng.sym(6.0);
                let lift = self.rng.range(5.0, 12.0);
                self.spawn_puff(
                    theme,
                    FxAnim::PuffTiny,
                    gx,
                    gy,
                    -dx * speed + px * cross,
                    -dy * speed + py * cross,
                    lift,
                    30.0,
                    5.2,
                    y,
                );
            }
            // Every other step flicks a biome chip off the heel.
            if odd_step && self.rng.chance(0.85) {
                let along = self.rng.range(1.5, 4.0);
                let across = ss * self.rng.range(0.5, 3.0) + self.rng.sym(1.5);
                let gx = x - dx * along + px * across;
                let gy = y - dy * along + py * across;
                let speed = self.rng.range(14.0, 26.0);
                let cross = self.rng.sym(12.0);
                let vl = self.rng.range(30.0, 44.0);
                self.spawn_chip(
                    theme,
                    gx,
                    gy,
                    -dx * speed + px * cross,
                    -dy * speed + py * cross,
                    vl,
                    y,
                );
            }
        }
    }

    fn emit_takeoff(&mut self, x: f32, y: f32, dir: [f32; 2], theme: Biome) {
        let (dx, dy) = unit_dir(dir);
        let (px, py) = (-dy, dx);
        // 4–6 small puffs pushed sideways/outward from the feet.
        let n = 4 + self.rng.index(3);
        for i in 0..n {
            let ss = if i % 2 == 0 { 1.0 } else { -1.0 };
            let across = ss * (0.35 + 0.65 * self.rng.unit());
            let along = -self.rng.range(0.5, 4.0);
            let r = self.rng.range(0.8, 3.0);
            let gx = x + px * across * r + dx * along;
            let gy = y + py * across * r + dy * along;
            let speed = self.rng.range(14.0, 28.0);
            let back = self.rng.range(2.0, 10.0);
            let lift = self.rng.range(6.0, 16.0);
            self.spawn_puff(
                theme,
                FxAnim::PuffTiny,
                gx,
                gy,
                px * across * speed - dx * back,
                py * across * speed - dy * back,
                lift,
                32.0,
                4.8,
                y,
            );
        }
        // A couple of chips flicked outward.
        let chips = 2 + self.rng.index(2);
        for _ in 0..chips {
            let ss = if self.rng.chance(0.5) { 1.0 } else { -1.0 };
            let across = ss * self.rng.range(0.35, 1.0);
            let r = self.rng.range(1.0, 3.0);
            let gx = x + px * across * r - dx * self.rng.range(0.0, 2.0);
            let gy = y + py * across * r - dy * self.rng.range(0.0, 2.0);
            let speed = self.rng.range(16.0, 34.0);
            let back = self.rng.range(2.0, 10.0);
            let vl = self.rng.range(34.0, 56.0);
            self.spawn_chip(
                theme,
                gx,
                gy,
                px * across * speed - dx * back,
                py * across * speed - dy * back,
                vl,
                y,
            );
        }
    }

    fn emit_apex(&mut self, x: f32, y: f32, theme: Biome) {
        // 1–2 tiny twinkling glints floating 8–12 px above the air position.
        let n = 1 + usize::from(self.rng.chance(0.5));
        for i in 0..n {
            let lift = self.rng.range(8.0, 12.0)
                + if i > 0 {
                    self.rng.range(2.0, 5.0)
                } else {
                    0.0
                };
            let gx = x + self.rng.sym(5.0);
            let gy = y + self.rng.sym(2.0);
            let tone = if self.rng.chance(0.22) {
                FxTone::Glow
            } else {
                FxTone::Glint
            };
            self.spawn_glint(theme, gx, gy, lift, tone);
        }
    }

    fn emit_land(&mut self, x: f32, y: f32, theme: Biome, impact: f32, heavy: bool) {
        let imp = if impact.is_finite() {
            impact.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let heavy_landing = heavy || imp >= 0.7;
        let level = if heavy_landing { imp.max(0.72) } else { imp };
        // Larger bursts start from a later (bigger) pre-drawn puff stage; sizes
        // never come from Transform scale.
        let (n_puffs, anim) = if heavy_landing {
            (9 + self.rng.index(4), FxAnim::PuffBig)
        } else if imp >= 0.38 {
            (6 + self.rng.index(3), FxAnim::PuffMid)
        } else {
            (4 + self.rng.index(2), FxAnim::PuffTiny)
        };
        let strength = 0.72 + 0.7 * level;
        for i in 0..n_puffs {
            // Radial burst flattened vertically for the 3/4 view.
            let ang = TAU * (i as f32 + self.rng.range(0.12, 0.88)) / n_puffs as f32;
            let (sx, sy) = (ang.cos(), ang.sin());
            let r0 = self.rng.range(1.0, 4.2) * (0.8 + 0.5 * level);
            let gx = x + sx * r0;
            let gy = y + sy * r0 * 0.55;
            let speed = self.rng.range(16.0, 30.0) * strength;
            let lift = self.rng.range(6.0, 14.0) * (0.8 + 0.75 * level);
            let gravity = 36.0 + 14.0 * level;
            let drag = 5.0 - 0.8 * level;
            self.spawn_puff(
                theme,
                anim,
                gx,
                gy,
                sx * speed,
                sy * speed * 0.55,
                lift,
                gravity,
                drag,
                y,
            );
        }
        if heavy_landing {
            // One ground ring (3 pre-drawn stages, ~0.4 s).
            self.spawn_ring(theme, x, y);
        }
        // Chips: none/one on a soft hop, 1–2 on a full hop, 2–4 on a heavy drop.
        let chips = if heavy_landing {
            2 + self.rng.index(3)
        } else if imp >= 0.38 {
            1 + usize::from(self.rng.chance(0.6))
        } else {
            usize::from(self.rng.chance(0.35))
        };
        for _ in 0..chips {
            let ang = self.rng.range(0.0, TAU);
            let (sx, sy) = (ang.cos(), ang.sin());
            let r0 = self.rng.range(1.0, 4.0);
            let gx = x + sx * r0;
            let gy = y + sy * r0 * 0.55;
            let speed = self.rng.range(18.0, 38.0) * strength;
            let vl = self.rng.range(38.0, 60.0) * (0.82 + 0.3 * level);
            self.spawn_chip(theme, gx, gy, sx * speed, sy * speed * 0.55, vl, y);
        }
        // Streaks: 0 (soft), occasional 1 (full hop), 1–2 (heavy drop).
        let streaks = if heavy_landing {
            1 + self.rng.index(2)
        } else if imp >= 0.38 {
            usize::from(self.rng.chance(0.3))
        } else {
            0
        };
        for _ in 0..streaks {
            let base = if self.rng.chance(0.5) { 0.0 } else { PI };
            let ang = if self.rng.chance(0.75) {
                base + self.rng.sym(0.42)
            } else {
                self.rng.range(0.0, TAU)
            };
            let (sx, sy) = (ang.cos(), ang.sin());
            let r0 = self.rng.range(2.0, 6.0);
            let speed = self.rng.range(40.0, 68.0) * strength;
            let len = 3 + self.rng.index(3) as u8;
            self.spawn_streak(
                theme,
                x + sx * r0,
                y + sy * r0 * 0.5,
                sx * speed,
                sy * speed * 0.5,
                len,
            );
        }
    }

    fn emit_skid(&mut self, x: f32, y: f32, dir: [f32; 2], theme: Biome) {
        let (dx, dy) = unit_dir(dir);
        let (px, py) = (-dy, dx);
        // 3–4 puffs kicked opposite the NEW direction (i.e. along old motion).
        let n = 3 + self.rng.index(2);
        for i in 0..n {
            let ss = if i % 2 == 0 { 1.0 } else { -1.0 };
            let along = self.rng.range(2.0, 6.0);
            let across = ss * self.rng.range(0.5, 4.0) + self.rng.sym(1.5);
            let gx = x - dx * along + px * across;
            let gy = y - dy * along + py * across;
            let speed = self.rng.range(16.0, 32.0);
            let cross = ss * self.rng.range(2.0, 10.0) + self.rng.sym(6.0);
            let lift = self.rng.range(3.0, 9.0);
            self.spawn_puff(
                theme,
                FxAnim::PuffMid,
                gx,
                gy,
                -dx * speed + px * cross,
                -dy * speed + py * cross,
                lift,
                30.0,
                5.2,
                y,
            );
        }
        // A ground streak (sometimes two) along old motion.
        let n_streaks = 1 + usize::from(self.rng.chance(0.3));
        for i in 0..n_streaks {
            let along = self.rng.range(2.0, 5.0);
            let across = if i == 0 {
                0.0
            } else {
                self.rng.sym(3.0)
            };
            let speed = self.rng.range(44.0, 72.0);
            let len = 3 + self.rng.index(3) as u8;
            self.spawn_streak(
                theme,
                x - dx * along + px * across,
                y - dy * along + py * across,
                -dx * speed,
                -dy * speed,
                len,
            );
        }
        // Occasional chip kicked along old motion.
        if self.rng.chance(0.5) {
            let along = self.rng.range(1.5, 4.0);
            let across = self.rng.sym(3.0);
            let speed = self.rng.range(16.0, 30.0);
            let cross = self.rng.sym(12.0);
            let vl = self.rng.range(32.0, 48.0);
            self.spawn_chip(
                theme,
                x - dx * along + px * across,
                y - dy * along + py * across,
                -dx * speed + px * cross,
                -dy * speed + py * cross,
                vl,
                y,
            );
        }
    }

    fn emit_bump(&mut self, x: f32, y: f32, dir: [f32; 2], theme: Biome) {
        let (dx, dy) = unit_dir(dir);
        let (px, py) = (-dy, dx);
        // Two small puffs at the wall contact side, pushed back off the wall.
        for i in 0..2 {
            let ss = if i == 0 { -1.0 } else { 1.0 };
            let contact = self.rng.range(2.0, 4.5);
            let across = ss * self.rng.range(2.5, 5.0);
            let gx = x + dx * contact + px * across;
            let gy = y + dy * contact + py * across;
            let back = self.rng.range(7.0, 15.0);
            let cross = ss * self.rng.range(1.0, 5.0) + self.rng.sym(3.0);
            let lift = self.rng.range(5.0, 12.0);
            self.spawn_puff(
                theme,
                FxAnim::PuffTiny,
                gx,
                gy,
                -dx * back + px * cross,
                -dy * back + py * cross,
                lift,
                28.0,
                5.0,
                y,
            );
        }
        // One chip at the contact side.
        let contact = self.rng.range(2.0, 4.5);
        let across = self.rng.sym(3.5);
        let gx = x + dx * contact + px * across;
        let gy = y + dy * contact + py * across;
        let back = self.rng.range(16.0, 30.0);
        let cross_x = self.rng.sym(12.0);
        let cross_y = self.rng.sym(12.0);
        let vl = self.rng.range(30.0, 46.0);
        self.spawn_chip(
            theme,
            gx,
            gy,
            -dx * back + px * cross_x,
            -dy * back + py * cross_y,
            vl,
            y,
        );
    }

    // ---- ambient life --------------------------------------------------------

    fn can_spawn_ambient(&self) -> bool {
        self.ambient_live() < FX_AMBIENT_CAP
            && self.particles.len() < FX_POOL_SIZE.saturating_sub(FX_AMBIENT_HEADROOM)
    }

    fn push_ambient(&mut self, p: FxParticle) {
        if self.can_spawn_ambient() {
            self.push(FxParticle { ambient: true, ..p });
        }
    }

    fn ambient_base_pos(&mut self, x: f32, y: f32, min_h: f32, max_h: f32) -> (f32, f32) {
        (x + self.rng.sym(38.0), y - self.rng.range(min_h, max_h))
    }

    fn emit_ambient(&mut self, x: f32, y: f32, theme: Biome) {
        if !self.can_spawn_ambient() {
            return;
        }
        match ambient_flavor(theme) {
            AmbientFlavor::Pollen => {
                self.ambient_pollen(theme, x, y, 1.2, 2.6);
                if self.rng.chance(0.40) {
                    self.ambient_pollen(theme, x, y, 1.0, 2.2);
                }
            }
            AmbientFlavor::LeafFall => {
                self.ambient_leaf(theme, x, y);
                if self.rng.chance(0.35) {
                    self.ambient_pollen(theme, x, y, 1.0, 2.0);
                }
            }
            AmbientFlavor::Mist => {
                self.ambient_mist(theme, x, y);
                if self.rng.chance(0.35) {
                    self.ambient_needle(theme, x, y);
                }
            }
            AmbientFlavor::Snow => {
                self.ambient_snow(theme, x, y);
                if self.rng.chance(0.45) {
                    self.ambient_snow(theme, x, y);
                }
            }
            AmbientFlavor::MarshFirefly => {
                self.ambient_firefly(theme, x, y);
                if self.rng.chance(0.35) {
                    self.ambient_bog_mote(theme, x, y);
                }
            }
            AmbientFlavor::Fluff => {
                if self.rng.chance(0.6) {
                    self.ambient_pollen(theme, x, y, 1.3, 2.6);
                    if self.rng.chance(0.40) {
                        self.ambient_straw(theme, x, y);
                    }
                } else {
                    self.ambient_straw(theme, x, y);
                    if self.rng.chance(0.40) {
                        self.ambient_pollen(theme, x, y, 1.3, 2.6);
                    }
                }
            }
            AmbientFlavor::SandWisp => {
                let sign = if self.rng.chance(0.5) { 1.0 } else { -1.0 };
                self.ambient_wisp(theme, x, y, sign);
                if self.rng.chance(0.35) {
                    if self.rng.chance(0.5) {
                        self.ambient_wisp(theme, x, y, sign);
                    } else {
                        self.ambient_grit(theme, x, y, FxAnim::GritSmall, FxTone::Chip, 0.8, 1.6);
                    }
                }
            }
            AmbientFlavor::RainforestMotes => {
                if self.rng.chance(0.5) {
                    self.ambient_firefly(theme, x, y);
                    if self.rng.chance(0.35) {
                        self.ambient_droplet(theme, x, y);
                    }
                } else {
                    self.ambient_droplet(theme, x, y);
                    if self.rng.chance(0.35) {
                        self.ambient_firefly(theme, x, y);
                    }
                }
            }
            AmbientFlavor::Grit => {
                if self.rng.chance(0.6) {
                    let tone = if self.rng.chance(0.5) {
                        FxTone::Chip
                    } else {
                        FxTone::ChipAlt
                    };
                    self.ambient_grit(theme, x, y, FxAnim::GritSmall, tone, 1.4, 2.8);
                    if self.rng.chance(0.35) {
                        self.ambient_pollen(theme, x, y, 1.2, 2.4);
                    }
                } else {
                    self.ambient_pollen(theme, x, y, 1.2, 2.4);
                    if self.rng.chance(0.35) {
                        self.ambient_grit(theme, x, y, FxAnim::GritSmall, FxTone::Chip, 1.4, 2.8);
                    }
                }
            }
        }
    }

    fn ambient_pollen(&mut self, theme: Biome, x: f32, y: f32, ttl_min: f32, ttl_max: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 2.0, 26.0);
        let anim = FxAnim::Pollen;
        let p = FxParticle {
            vx: self.rng.sym(6.0),
            vy: -self.rng.range(1.0, 5.0),
            ttl: self.rng.range(ttl_min, ttl_max),
            sway: self.rng.range(2.0, 4.5),
            sway_freq: self.rng.range(1.4, 2.6),
            sway_phase: self.rng.range(0.0, TAU),
            frame_offset: self.rng.index(anim.frame_count()) as u8,
            flip_x: self.rng.chance(0.5),
            ..particle(anim, FxTone::Glint, FxMotion::Drift, FxLayer::Front, theme, gx, gy)
        };
        self.push_ambient(p);
    }

    fn ambient_leaf(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 6.0, 26.0);
        let anim = FxAnim::LeafTumble;
        let tone = match self.rng.index(3) {
            0 => FxTone::Chip,
            1 => FxTone::ChipAlt,
            _ => FxTone::Glint,
        };
        let p = FxParticle {
            vx: self.rng.sym(9.0),
            vy: self.rng.range(6.5, 13.0),
            ttl: self.rng.range(1.6, 3.0),
            sway: self.rng.range(4.5, 9.0),
            sway_freq: self.rng.range(1.6, 2.6),
            sway_phase: self.rng.range(0.0, TAU),
            frame_offset: self.rng.index(anim.frame_count()) as u8,
            flip_x: self.rng.chance(0.5),
            ..particle(anim, tone, FxMotion::LeafFall, FxLayer::Front, theme, gx, gy)
        };
        self.push_ambient(p);
    }

    fn ambient_mist(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 4.0, 26.0);
        let anim = FxAnim::Mist;
        let p = FxParticle {
            vx: self.rng.sym(6.0),
            vy: self.rng.sym(2.5) - 0.8,
            ttl: self.rng.range(1.4, 2.6),
            sway: self.rng.range(2.0, 4.0),
            sway_freq: self.rng.range(1.2, 2.2),
            sway_phase: self.rng.range(0.0, TAU),
            frame_offset: self.rng.index(anim.frame_count()) as u8,
            flip_x: self.rng.chance(0.5),
            ..particle(anim, FxTone::DustLight, FxMotion::Drift, FxLayer::Front, theme, gx, gy)
        };
        self.push_ambient(p);
    }

    fn ambient_needle(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 4.0, 24.0);
        let p = FxParticle {
            vx: self.rng.sym(8.0),
            vy: self.rng.range(5.0, 10.0),
            ttl: self.rng.range(1.4, 2.4),
            sway: self.rng.range(3.0, 6.0),
            sway_freq: self.rng.range(1.8, 2.6),
            sway_phase: self.rng.range(0.0, TAU),
            flip_x: self.rng.chance(0.5),
            ..particle(
                FxAnim::Blade,
                FxTone::Chip,
                FxMotion::LeafFall,
                FxLayer::Front,
                theme,
                gx,
                gy,
            )
        };
        self.push_ambient(p);
    }

    fn ambient_snow(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 6.0, 26.0);
        let anim = FxAnim::Snow;
        let tone = if self.rng.chance(0.55) {
            FxTone::Glow
        } else {
            FxTone::Glint
        };
        let p = FxParticle {
            vx: -self.rng.range(4.0, 12.0),
            vy: self.rng.range(8.0, 17.0),
            ttl: self.rng.range(1.3, 2.6),
            sway: self.rng.range(3.0, 6.0),
            sway_freq: self.rng.range(1.8, 2.6),
            sway_phase: self.rng.range(0.0, TAU),
            frame_offset: self.rng.index(anim.frame_count()) as u8,
            flip_x: self.rng.chance(0.5),
            ..particle(anim, tone, FxMotion::Drift, FxLayer::Front, theme, gx, gy)
        };
        self.push_ambient(p);
    }

    fn ambient_firefly(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 3.0, 26.0);
        let anim = FxAnim::Fly;
        let p = FxParticle {
            vx: self.rng.sym(4.0),
            vy: self.rng.sym(2.5),
            ttl: self.rng.range(1.6, 3.0),
            sway: self.rng.range(6.0, 11.0),
            sway_freq: self.rng.range(1.3, 2.3),
            sway_phase: self.rng.range(0.0, TAU),
            frame_offset: self.rng.index(anim.frame_count()) as u8,
            flip_x: self.rng.chance(0.5),
            ..particle(anim, FxTone::Glow, FxMotion::Firefly, FxLayer::Front, theme, gx, gy)
        };
        self.push_ambient(p);
    }

    fn ambient_bog_mote(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 0.0, 18.0);
        let p = FxParticle {
            vx: self.rng.sym(4.0),
            vy: -self.rng.range(4.0, 9.0),
            ttl: self.rng.range(1.2, 2.2),
            sway: 1.5,
            sway_freq: 2.0,
            sway_phase: self.rng.range(0.0, TAU),
            ..particle(
                FxAnim::GritSmall,
                FxTone::Glint,
                FxMotion::Drift,
                FxLayer::Front,
                theme,
                gx,
                gy,
            )
        };
        self.push_ambient(p);
    }

    fn ambient_straw(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 2.0, 24.0);
        let p = FxParticle {
            vx: self.rng.sym(7.0),
            vy: self.rng.range(4.0, 9.0),
            ttl: self.rng.range(1.2, 2.2),
            sway: self.rng.range(3.0, 6.0),
            sway_freq: self.rng.range(1.6, 2.4),
            sway_phase: self.rng.range(0.0, TAU),
            flip_x: self.rng.chance(0.5),
            ..particle(
                FxAnim::Blade,
                FxTone::Chip,
                FxMotion::LeafFall,
                FxLayer::Front,
                theme,
                gx,
                gy,
            )
        };
        self.push_ambient(p);
    }

    fn ambient_wisp(&mut self, theme: Biome, x: f32, y: f32, sign: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 1.0, 14.0);
        let anim = match 3 + self.rng.index(3) {
            3 => FxAnim::StreakH3,
            4 => FxAnim::StreakH4,
            _ => FxAnim::StreakH5,
        };
        let layer = layer_for_ground(gy, y);
        let p = FxParticle {
            vx: sign * self.rng.range(24.0, 50.0),
            vy: self.rng.sym(3.0),
            ttl: self.rng.range(1.0, 1.8),
            drag: 0.25,
            layer,
            flip_x: sign < 0.0,
            ..particle(anim, FxTone::Streak, FxMotion::Drift, layer, theme, gx, gy)
        };
        self.push_ambient(p);
    }

    fn ambient_grit(
        &mut self,
        theme: Biome,
        x: f32,
        y: f32,
        anim: FxAnim,
        tone: FxTone,
        ttl_min: f32,
        ttl_max: f32,
    ) {
        let (gx, gy) = self.ambient_base_pos(x, y, 2.0, 22.0);
        let p = FxParticle {
            vx: self.rng.sym(8.0),
            vy: self.rng.sym(2.5),
            ttl: self.rng.range(ttl_min, ttl_max),
            sway: self.rng.range(1.2, 2.4),
            sway_freq: self.rng.range(1.5, 2.5),
            sway_phase: self.rng.range(0.0, TAU),
            flip_x: self.rng.chance(0.5),
            ..particle(anim, tone, FxMotion::Drift, FxLayer::Front, theme, gx, gy)
        };
        self.push_ambient(p);
    }

    fn ambient_droplet(&mut self, theme: Biome, x: f32, y: f32) {
        let (gx, gy) = self.ambient_base_pos(x, y, 6.0, 22.0);
        let p = FxParticle {
            vx: self.rng.sym(2.5),
            vy: self.rng.range(16.0, 28.0),
            ttl: self.rng.range(0.65, 1.05),
            ..particle(
                FxAnim::Drop,
                FxTone::Glint,
                FxMotion::Drift,
                FxLayer::Front,
                theme,
                gx,
                gy,
            )
        };
        self.push_ambient(p);
    }

    // ---- water splash / wake foam -------------------------------------------

    /// Wading footfall: a small foam fleck on the water surface plus aqua droplets kicked
    /// up from the leading foot (deeper water and running steps splash harder).
    #[allow(clippy::too_many_arguments)]
    fn emit_water_step(
        &mut self,
        x: f32,
        y: f32,
        dir: [f32; 2],
        depth: f32,
        run: bool,
        side: FootSide,
        theme: Biome,
    ) {
        let (dx, dy) = unit_dir(dir);
        let (px, py) = (-dy, dx);
        let ss = if side == FootSide::Left { -1.0 } else { 1.0 };
        let frac = (depth / 0.36).clamp(0.0, 1.0);
        let foot_x = x + dx * 2.0 + px * ss * 2.4;
        let foot_y = y + dy * 1.0 + py * ss * 1.4;

        // Foam flecks on the water surface (behind the player, above the water overlay).
        let flecks = 1 + usize::from(run || frac > 0.55);
        for i in 0..flecks {
            let puff = FxAnim::PuffTiny;
            let ttl = puff.duration() * self.rng.range(1.0, 1.25);
            let ox = if i == 0 { 0.0 } else { -dx * 3.0 + px * ss * 1.5 };
            let oy = if i == 0 { 0.0 } else { -dy * 1.0 + py * ss * 0.8 };
            let p = FxParticle {
                ttl,
                vx: -dx * self.rng.range(4.0, 10.0) + px * ss * self.rng.range(1.0, 4.0),
                vy: -dy * self.rng.range(1.5, 4.0) + py * ss * self.rng.range(1.0, 3.0),
                vl: self.rng.range(6.0, 14.0) * (0.7 + 0.5 * frac),
                gravity: 60.0,
                drag: 7.0,
                layer: FxLayer::Back,
                flip_x: self.rng.chance(0.5),
                ..particle(
                    puff,
                    FxTone::WaterHi,
                    FxMotion::Dust,
                    FxLayer::Back,
                    theme,
                    foot_x + ox,
                    foot_y + oy,
                )
            };
            self.push(p);
        }

        // Aqua droplets kicked up from the footfall.
        let n = 1 + usize::from(run) + usize::from(frac > 0.5);
        for _ in 0..n {
            let spread = self.rng.range(-16.0, 16.0) + ss * 6.0;
            let lift = self.rng.range(26.0, 44.0)
                * (0.7 + 0.5 * frac)
                * if run { 1.15 } else { 1.0 };
            let flight = (2.0 * lift / 260.0).max(0.08);
            let drop = FxParticle {
                ttl: flight + self.rng.range(0.05, 0.12),
                vx: -dx * self.rng.range(10.0, 26.0) + px * spread,
                vy: -dy * self.rng.range(4.0, 10.0) + py * spread * 0.35,
                vl: lift,
                gravity: 260.0,
                drag: 1.6,
                layer: FxLayer::Front,
                flip_x: self.rng.chance(0.5),
                ..particle(
                    FxAnim::Drop,
                    FxTone::Water,
                    FxMotion::Chip,
                    FxLayer::Front,
                    theme,
                    foot_x,
                    foot_y,
                )
            };
            self.push(drop);
        }
    }

    /// Swimming-stroke catch: a foam glint on the surface at the catching hand plus 1–2
    /// droplets flicked off it.
    #[allow(clippy::too_many_arguments)]
    fn emit_water_stroke(
        &mut self,
        x: f32,
        y: f32,
        dir: [f32; 2],
        side: FootSide,
        sprint: bool,
        theme: Biome,
    ) {
        let (dx, dy) = unit_dir(dir);
        let (px, py) = (-dy, dx);
        let ss = if side == FootSide::Left { -1.0 } else { 1.0 };
        let hand_x = x + dx * 2.5 + px * ss * 5.0;
        let hand_y = y - 3.0 + dy * 1.2 + py * ss * 1.5;

        let puff = FxAnim::PuffTiny;
        let p = FxParticle {
            ttl: puff.duration() * self.rng.range(0.9, 1.15),
            vx: -dx * self.rng.range(3.0, 8.0) + px * ss * self.rng.range(1.0, 3.0),
            vy: -dy * self.rng.range(1.0, 3.0),
            vl: self.rng.range(4.0, 9.0),
            gravity: 55.0,
            drag: 7.0,
            layer: FxLayer::Back,
            flip_x: self.rng.chance(0.5),
            ..particle(
                puff,
                FxTone::WaterHi,
                FxMotion::Dust,
                FxLayer::Back,
                theme,
                hand_x,
                hand_y,
            )
        };
        self.push(p);

        let n = 1 + usize::from(sprint);
        for _ in 0..n {
            let lift = self.rng.range(18.0, 32.0);
            let flight = (2.0 * lift / 240.0).max(0.08);
            let drop = FxParticle {
                ttl: flight + self.rng.range(0.04, 0.10),
                vx: -dx * self.rng.range(8.0, 18.0) + px * ss * self.rng.range(8.0, 18.0),
                vy: -dy * self.rng.range(3.0, 8.0) + py * ss * self.rng.range(2.0, 6.0),
                vl: lift,
                gravity: 240.0,
                drag: 1.8,
                layer: FxLayer::Front,
                flip_x: self.rng.chance(0.5),
                ..particle(
                    FxAnim::Drop,
                    FxTone::Water,
                    FxMotion::Chip,
                    FxLayer::Front,
                    theme,
                    hand_x,
                    hand_y,
                )
            };
            self.push(drop);
        }
    }
}

/// Picks the streak frames + flips for a velocity: dominant axis, bright end
/// leading (`flip_x` when moving left, `flip_y` when moving up).
fn streak_anim(vx: f32, vy: f32, len: u8) -> (FxAnim, bool, bool) {
    let len = len.clamp(3, 5);
    if vx.abs() >= vy.abs() {
        let anim = match len {
            3 => FxAnim::StreakH3,
            4 => FxAnim::StreakH4,
            _ => FxAnim::StreakH5,
        };
        (anim, vx < 0.0, false)
    } else {
        let anim = match len {
            3 => FxAnim::StreakV3,
            4 => FxAnim::StreakV4,
            _ => FxAnim::StreakV5,
        };
        (anim, false, vy < 0.0)
    }
}

// ============================================================================
// PURE RENDER HELPERS (shared by the Bevy adapter, previews and tests)
// ============================================================================

/// Frame name to draw for a particle at its current age.
pub fn particle_frame_name(p: &FxParticle) -> &'static str {
    let def = p.anim.def();
    def.frames[def.frame_index(p.age, p.frame_offset)]
}

/// RGBA tint for a particle (alpha always 255; no alpha fades anywhere).
/// Dust and rings step their palette tone over life; other roles are constant.
pub fn particle_rgba(p: &FxParticle) -> [u8; 4] {
    let pal = theme_palette(p.theme);
    let life = if p.ttl > 0.0 {
        (p.age / p.ttl).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let rgb = match p.tone {
        FxTone::Dust => {
            if life < 0.34 {
                pal.dust_light
            } else if life < 0.67 {
                pal.dust_mid
            } else {
                pal.dust_deep
            }
        }
        FxTone::DustLight => pal.dust_light,
        FxTone::Chip => pal.chip_a,
        FxTone::ChipAlt => pal.chip_b,
        FxTone::Glint => pal.glint,
        FxTone::Glow => pal.glow,
        FxTone::Streak => pal.streak,
        FxTone::Ring => {
            if life < 0.5 {
                pal.ring_light
            } else {
                pal.ring_deep
            }
        }
        // Water splashes keep their own cool aqua/white so they read as water on every
        // biome's ground (no warm biome palette bleeding into splash droplets).
        FxTone::Water => [176, 232, 236],
        FxTone::WaterHi => [240, 253, 252],
    };
    [rgb[0], rgb[1], rgb[2], 255]
}

/// Sway offset added to the anchor at draw time (px, y DOWN).
fn sway_offset(p: &FxParticle) -> (f32, f32) {
    if p.sway <= 0.0 || p.sway_freq <= 0.0 {
        return (0.0, 0.0);
    }
    let t = p.age * p.sway_freq + p.sway_phase;
    match p.motion {
        FxMotion::Firefly => (t.sin() * p.sway, (t * 0.71 + 1.3).sin() * p.sway * 0.55),
        _ => (t.sin() * p.sway, 0.0),
    }
}

/// Draw anchor in world px (`y` DOWN), lift and sway applied.
pub fn particle_draw_pos(p: &FxParticle) -> (f32, f32) {
    let (sx, sy) = sway_offset(p);
    (p.x + sx, p.y - p.lift + sy)
}

/// Top-left corner (world px, `y` DOWN) for a `frame_w × frame_h` cell drawn
/// with `Anchor::BOTTOM_LEFT`, honoring the animation's anchor mode.
pub fn particle_top_left(p: &FxParticle, frame_w: u16, frame_h: u16) -> (f32, f32) {
    let (x, y) = particle_draw_pos(p);
    let hw = (frame_w / 2) as f32;
    match p.anim.def().anchor {
        FxAnchor::BottomCenter => (x - hw, y - frame_h as f32),
        FxAnchor::Center => (x - hw, y - (frame_h / 2) as f32),
    }
}

/// Bottom-left corner (world px, `y` DOWN) of the drawn cell. Bevy sprites use
/// y-UP world space and `Anchor::BOTTOM_LEFT` puts the *bottom-left* corner on
/// the transform, so the adapter sets `translation = (x, -y)` of this point.
pub fn particle_bottom_left(p: &FxParticle, frame_w: u16, frame_h: u16) -> (f32, f32) {
    let (tlx, tly) = particle_top_left(p, frame_w, frame_h);
    (tlx, tly + frame_h as f32)
}

/// z coordinate for the particle's fixed layer band.
pub fn particle_z(p: &FxParticle) -> f32 {
    p.layer.z()
}

// ============================================================================
// BEVY ADAPTER (atlas + pooled sprites + chained systems)
// ============================================================================

#[derive(Resource)]
struct PlayerFxAtlas {
    image: Handle<Image>,
    frames: HashMap<&'static str, FxFrameInfo>,
}

/// Marks one pooled FX sprite entity.
#[derive(Component)]
pub struct PlayerFxSprite;

#[derive(Resource, Default)]
struct PlayerFxPool {
    entities: Vec<Entity>,
    visible_len: usize,
}

#[derive(Resource)]
struct PlayerFxState {
    sim: PlayerFxSim,
}

impl Default for PlayerFxState {
    fn default() -> Self {
        Self {
            sim: PlayerFxSim::new(FX_SEED),
        }
    }
}

fn setup_player_fx_assets(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let data = build_atlas_data();
    let image = make_atlas_image(&data);
    commands.insert_resource(PlayerFxAtlas {
        image: images.add(image),
        frames: data.frames,
    });
}

fn setup_player_fx_pool(mut commands: Commands, atlas: Res<PlayerFxAtlas>) {
    let sprite = Sprite {
        image: atlas.image.clone(),
        color: Color::WHITE,
        ..default()
    };
    let mut entities = Vec::with_capacity(FX_POOL_SIZE);
    for _ in 0..FX_POOL_SIZE {
        let entity = commands
            .spawn((
                PlayerFxSprite,
                sprite.clone(),
                Anchor::BOTTOM_LEFT,
                Transform::from_xyz(0.0, 0.0, Z_GROUND),
                Visibility::Hidden,
            ))
            .id();
        entities.push(entity);
    }
    commands.insert_resource(PlayerFxPool {
        entities,
        visible_len: 0,
    });
}

/// Drains the queue in order into the simulation. Never panics; overflow is
/// dropped inside the simulation.
fn ingest_player_fx_events(mut queue: ResMut<PlayerFxQueue>, mut state: ResMut<PlayerFxState>) {
    if queue.events.is_empty() {
        return;
    }
    for ev in queue.events.drain(..) {
        state.sim.handle(ev);
    }
}

fn step_player_fx(time: Res<Time>, mut state: ResMut<PlayerFxState>) {
    state.sim.step(time.delta_secs());
}

fn sync_player_fx_sprites(
    state: Res<PlayerFxState>,
    atlas: Res<PlayerFxAtlas>,
    mut pool: ResMut<PlayerFxPool>,
    mut q: Query<(&mut Transform, &mut Sprite, &mut Visibility), With<PlayerFxSprite>>,
) {
    let n = state.sim.particles.len().min(pool.entities.len());
    for i in 0..n {
        let p = &state.sim.particles[i];
        let Some(frame) = atlas.frames.get(particle_frame_name(p)) else {
            if let Ok((_, _, mut vis)) = q.get_mut(pool.entities[i]) {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
            }
            continue;
        };
        let Ok((mut tf, mut sprite, mut vis)) = q.get_mut(pool.entities[i]) else {
            continue;
        };
        // Anchor::BOTTOM_LEFT: the transform is the sprite's bottom-left corner in
        // Bevy's y-up world, i.e. `-y_down` of the cell's bottom edge.
        let (blx, bly) = particle_bottom_left(p, frame.w, frame.h);
        let rgba = particle_rgba(p);
        sprite.rect = Some(frame.rect());
        sprite.flip_x = p.flip_x;
        sprite.flip_y = p.flip_y;
        sprite.color = Color::srgb_u8(rgba[0], rgba[1], rgba[2]);
        tf.translation = Vec3::new(blx.round(), -bly.round(), particle_z(p));
        tf.scale = Vec3::ONE;
        if *vis != Visibility::Visible {
            *vis = Visibility::Visible;
        }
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

// ============================================================================
// TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use terrain_smooth::biome_def;

    fn single(ev: PlayerFxEvent) -> PlayerFxSim {
        let mut sim = PlayerFxSim::new(FX_SEED);
        sim.handle(ev);
        sim
    }

    fn count(sim: &PlayerFxSim, f: impl Fn(&FxParticle) -> bool) -> usize {
        sim.particles().iter().filter(|p| f(p)).count()
    }

    fn puffs(sim: &PlayerFxSim) -> usize {
        count(sim, |p| p.motion == FxMotion::Dust)
    }

    fn chips(sim: &PlayerFxSim) -> usize {
        count(sim, |p| p.motion == FxMotion::Chip)
    }

    fn rings(sim: &PlayerFxSim) -> usize {
        count(sim, |p| p.motion == FxMotion::Ring)
    }

    fn streaks(sim: &PlayerFxSim) -> usize {
        count(sim, |p| p.motion == FxMotion::Streak)
    }

    fn glints(sim: &PlayerFxSim) -> usize {
        count(sim, |p| p.motion == FxMotion::Sparkle)
    }

    fn all_event_variants() -> Vec<PlayerFxEvent> {
        let mut events = Vec::new();
        for (i, theme) in Biome::ALL.iter().enumerate() {
            let side = if i % 2 == 0 {
                FootSide::Left
            } else {
                FootSide::Right
            };
            let dir = match i % 4 {
                0 => [1.0, 0.0],
                1 => [0.0, 1.0],
                2 => [-0.7, 0.7],
                _ => [0.0, -1.0],
            };
            events.push(PlayerFxEvent::Footstep {
                x: 100.0 + i as f32,
                y: 120.0,
                dir,
                theme: *theme,
                run: false,
                side,
            });
            events.push(PlayerFxEvent::Footstep {
                x: 100.0 + i as f32,
                y: 120.0,
                dir,
                theme: *theme,
                run: true,
                side,
            });
            events.push(PlayerFxEvent::Takeoff {
                x: 100.0,
                y: 120.0,
                dir,
                theme: *theme,
            });
            events.push(PlayerFxEvent::Apex {
                x: 100.0,
                y: 110.0,
                theme: *theme,
            });
            events.push(PlayerFxEvent::Land {
                x: 100.0,
                y: 120.0,
                theme: *theme,
                impact: 0.25,
                heavy: false,
            });
            events.push(PlayerFxEvent::Land {
                x: 100.0,
                y: 120.0,
                theme: *theme,
                impact: 0.5,
                heavy: false,
            });
            events.push(PlayerFxEvent::Land {
                x: 100.0,
                y: 120.0,
                theme: *theme,
                impact: 0.9,
                heavy: true,
            });
            events.push(PlayerFxEvent::Skid {
                x: 100.0,
                y: 120.0,
                dir,
                theme: *theme,
            });
            events.push(PlayerFxEvent::Bump {
                x: 100.0,
                y: 120.0,
                dir,
                theme: *theme,
            });
            events.push(PlayerFxEvent::Ambient {
                x: 100.0,
                y: 120.0,
                theme: *theme,
            });
        }
        events
    }

    #[test]
    fn atlas_frames_fit_and_alpha_is_binary() {
        // Hand-authored rows: rectangular, known glyphs, unique names.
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
        assert_eq!(raw.len(), ASCII_SPRITES.len() + RING_SPRITES.len());
        let mut names: Vec<&str> = raw.iter().map(|s| s.name).collect();
        names.sort_unstable();
        let unique = names.len();
        names.dedup();
        assert_eq!(unique, names.len(), "duplicate frame names");
        for s in &raw {
            assert!(s.w > 0 && s.h > 0, "{} has zero size", s.name);
            assert_eq!(
                s.pixels.len(),
                s.w as usize * s.h as usize * 4,
                "{} buffer size mismatch",
                s.name
            );
            let opaque = s.pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
            assert!(opaque > 0, "{} is fully transparent", s.name);
            for px in s.pixels.chunks_exact(4) {
                assert!(
                    px[3] == 0 || px[3] == 255,
                    "{} bakes soft alpha ({}) — fades must step the palette",
                    s.name,
                    px[3]
                );
                if px[3] == 0 {
                    assert_eq!(&px[..3], &[0, 0, 0], "{} has hidden RGB under alpha 0", s.name);
                } else {
                    assert_ne!(&px[..3], &[255, 0, 255], "{} kept a placeholder pixel", s.name);
                    assert_eq!(px[0], px[1], "{} mask must be neutral gray", s.name);
                    assert_eq!(px[1], px[2], "{} mask must be neutral gray", s.name);
                }
            }
        }

        let data = build_atlas_data();
        assert!(data.width <= 256 && data.height <= 256, "atlas too large: {}x{}", data.width, data.height);
        assert_eq!(data.width * data.height * 4, data.rgba.len() as u32);
        assert_eq!(data.frames.len(), raw.len());
        for (name, frame) in &data.frames {
            assert!(
                frame.x as u32 + frame.w as u32 <= data.width
                    && frame.y as u32 + frame.h as u32 <= data.height,
                "{name} spills outside the atlas"
            );
            // Padding cells stay fully transparent.
            for y in frame.y as u32..frame.y as u32 + frame.h as u32 {
                for x in frame.x as u32..frame.x as u32 + frame.w as u32 {
                    let px = &data.rgba[((y * data.width + x) * 4) as usize..][..4];
                    assert!(px[3] == 0 || px[3] == 255, "{name} alpha must be 0/255 in the atlas");
                }
            }
        }
        // Every animation frame resolves, and every frame is used by an animation.
        let mut used = std::collections::HashSet::new();
        for anim in FxAnim::ALL {
            let def = anim.def();
            assert!(!def.frames.is_empty(), "{anim:?} has no frames");
            for name in def.frames {
                assert!(data.frames.contains_key(name), "{anim:?} frame {name} missing");
                used.insert(*name);
            }
        }
        assert_eq!(used.len(), data.frames.len(), "atlas has unreferenced frames");
        // Preview helpers agree.
        let preview = build_atlas_preview();
        assert_eq!(preview.frames.len(), data.frames.len());
        assert_eq!(preview.width, data.width);
        let preview_names = preview_frames();
        assert_eq!(preview_names.len(), raw.len());
        for f in &preview.frames {
            assert!(preview_names.contains(&f.name), "preview frame {} has no name", f.name);
            assert!(f.x as u32 + f.w as u32 <= preview.width && f.y as u32 + f.h as u32 <= preview.height);
        }
        for name in preview_names {
            assert!(preview.frames.iter().any(|f| f.name == name), "frame {name} missing from preview");
        }
        // The ring stages are the documented sizes.
        let sizes: Vec<(u16, u16)> = RING_SPRITES.iter().map(|&(n, _, _)| {
            let f = data.frames[n];
            (f.w, f.h)
        }).collect();
        assert_eq!(sizes, vec![(20, 6), (28, 8), (36, 10)]);
    }

    #[test]
    fn palettes_are_distinct_valid_and_contrast_with_ground() {
        let mut lights = Vec::new();
        let mut mids = Vec::new();
        let mut deeps = Vec::new();
        for theme in Biome::ALL {
            let pal = theme_palette(theme);
            assert_eq!(pal.dust(), [pal.dust_light, pal.dust_mid, pal.dust_deep]);
            for c in [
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
            ] {
                assert_ne!(c, [255, 0, 255], "placeholder colour for {theme:?}");
                let lum = c[0] as u32 + c[1] as u32 + c[2] as u32;
                assert!(lum > 90, "palette colour {c:?} is too dark to read ({theme:?})");
            }
            // Dust light must be brighter than dust deep (light -> deep over life).
            let lum = |c: [u8; 3]| c[0] as u32 + c[1] as u32 + c[2] as u32;
            assert!(lum(pal.dust_light) > lum(pal.dust_mid), "{theme:?} dust must darken");
            assert!(lum(pal.dust_mid) > lum(pal.dust_deep), "{theme:?} dust must darken");
            // Young dust must read against the biome's base ground tone.
            let ground = biome_def(theme).ground[1];
            let d = |a: [i32; 3], b: [i32; 3]| {
                (((a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2) + (a[2] - b[2]).pow(2)) as f32).sqrt()
            };
            let g = [ground[0] as i32, ground[1] as i32, ground[2] as i32];
            let light = [pal.dust_light[0] as i32, pal.dust_light[1] as i32, pal.dust_light[2] as i32];
            assert!(
                d(light, g) > 45.0,
                "{theme:?} dust_light blends into its ground: {:?} vs {:?}",
                pal.dust_light,
                ground
            );
            lights.push(pal.dust_light);
            mids.push(pal.dust_mid);
            deeps.push(pal.dust_deep);
        }
        let distinct = |v: Vec<[u8; 3]>| {
            let n = v.len();
            let mut sorted = v.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), n, "dust colours are not distinct: {v:?}");
        };
        distinct(lights);
        distinct(mids);
        distinct(deeps);
        // Every biome gets its own ambient flavour.
        let mut flavors = Vec::new();
        for theme in Biome::ALL {
            let f = ambient_flavor(theme);
            assert!(!flavors.contains(&f), "duplicate ambient flavour {f:?}");
            flavors.push(f);
        }
        assert_eq!(flavors.len(), Biome::ALL.len());
    }

    #[test]
    fn footstep_budgets_walk_versus_run() {
        // Single-step budgets across seeds (avoid sampling luck).
        for seed in [1u64, 7, 99, 1234] {
            for i in 0..24 {
                let side = if i % 2 == 0 {
                    FootSide::Left
                } else {
                    FootSide::Right
                };
                let dir = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]][i % 4];
                let mut walk = PlayerFxSim::new(seed);
                walk.handle(PlayerFxEvent::Footstep {
                    x: 50.0,
                    y: 60.0,
                    dir,
                    theme: Biome::EmeraldMeadow,
                    run: false,
                    side,
                });
                assert!((2..=3).contains(&puffs(&walk)), "walk puffs {}", puffs(&walk));
                assert!(chips(&walk) <= 1, "walk chips {}", chips(&walk));
                assert_eq!(streaks(&walk), 0, "walk must not streak");
                assert_eq!(rings(&walk), 0);
                assert!(walk.len() <= 4);

                let mut run = PlayerFxSim::new(seed);
                run.handle(PlayerFxEvent::Footstep {
                    x: 50.0,
                    y: 60.0,
                    dir,
                    theme: Biome::AutumnWoodland,
                    run: true,
                    side,
                });
                assert!((4..=5).contains(&puffs(&run)), "run puffs {}", puffs(&run));
                assert!((1..=2).contains(&chips(&run)), "run chips {}", chips(&run));
                assert!(streaks(&run) <= 1, "run streaks {}", streaks(&run));
                assert!(run.len() >= 5 && run.len() <= 8);
                assert!(run.len() > walk.len(), "run must spawn more than walk");
                assert!(run.particles().iter().all(|p| p.motion != FxMotion::Dust || p.anim == FxAnim::PuffMid));
                assert!(walk.particles().iter().all(|p| p.motion != FxMotion::Dust || p.anim == FxAnim::PuffTiny));
            }
        }
        // Over a whole walk/run cycle, run is visibly stronger in every category.
        let mut walk = PlayerFxSim::new(77);
        let mut run = PlayerFxSim::new(77);
        let dirs = [
            [1.0, 0.0],
            [-1.0, 0.0],
            [0.0, 1.0],
            [0.0, -1.0],
            [0.7, 0.7],
            [-0.6, 0.8],
            [0.0, -1.0],
            [0.8, -0.6],
        ];
        for (i, dir) in dirs.iter().enumerate() {
            let side = if i % 2 == 0 {
                FootSide::Left
            } else {
                FootSide::Right
            };
            let ev = |run: bool| PlayerFxEvent::Footstep {
                x: 100.0,
                y: 100.0,
                dir: *dir,
                theme: Biome::EmeraldMeadow,
                run,
                side,
            };
            walk.handle(ev(false));
            run.handle(ev(true));
        }
        assert!(puffs(&run) >= 32 && puffs(&walk) <= 24 && puffs(&walk) >= 16);
        assert!(puffs(&run) > puffs(&walk));
        assert!(chips(&run) >= 8 && chips(&walk) <= 4);
        assert!(chips(&run) > chips(&walk));
        assert!(run.len() >= 40 && walk.len() <= 32);
        assert!(run.len() > walk.len());
    }

    #[test]
    fn landing_tiers_scale_and_heavy_has_ring() {
        let land = |impact: f32, heavy: bool| {
            single(PlayerFxEvent::Land {
                x: 120.0,
                y: 140.0,
                theme: Biome::EmeraldMeadow,
                impact,
                heavy,
            })
        };
        let soft = land(0.25, false);
        let full = land(0.5, false);
        let heavy = land(0.9, true);
        let flagged = land(0.3, true);
        let threshold = land(0.75, false);

        assert!((4..=5).contains(&puffs(&soft)), "soft puffs {}", puffs(&soft));
        assert!((6..=8).contains(&puffs(&full)), "full puffs {}", puffs(&full));
        assert!((9..=12).contains(&puffs(&heavy)), "heavy puffs {}", puffs(&heavy));
        assert!((9..=12).contains(&puffs(&flagged)), "heavy flag must force the heavy burst");
        assert!((9..=12).contains(&puffs(&threshold)), "impact >= 0.7 is a heavy drop");

        assert_eq!(rings(&soft), 0);
        assert_eq!(rings(&full), 0);
        assert_eq!(rings(&heavy), 1);
        assert_eq!(rings(&flagged), 1);
        assert_eq!(rings(&threshold), 1);
        assert!(chips(&soft) <= 1);
        assert!((1..=2).contains(&chips(&full)), "full chips {}", chips(&full));
        assert!((2..=4).contains(&chips(&heavy)), "heavy chips {}", chips(&heavy));
        assert_eq!(streaks(&soft), 0);
        assert!(streaks(&full) <= 1);
        assert!((1..=2).contains(&streaks(&heavy)), "heavy streaks {}", streaks(&heavy));

        assert!(heavy.len() > full.len(), "heavy {} vs full {}", heavy.len(), full.len());
        assert!(full.len() > soft.len(), "full {} vs soft {}", full.len(), soft.len());

        // Size comes from the pre-drawn frame sequence, never Transform scale.
        assert!(soft.particles().iter().all(|p| p.motion != FxMotion::Dust || p.anim == FxAnim::PuffTiny));
        assert!(full.particles().iter().all(|p| p.motion != FxMotion::Dust || p.anim == FxAnim::PuffMid));
        assert!(heavy.particles().iter().all(|p| p.motion != FxMotion::Dust || p.anim == FxAnim::PuffBig));
        // Heavy bursts reach the big 7x4 puff stage.
        let mut big_seen = false;
        for p in heavy.particles() {
            if p.anim == FxAnim::PuffBig {
                for t in [0.0, 0.1, 0.2, 0.3] {
                    let mut q = *p;
                    q.age = t;
                    if particle_frame_name(&q) == "puff_f" {
                        big_seen = true;
                    }
                }
            }
        }
        assert!(big_seen, "heavy landing should show the biggest puff frame");

        // Heavy bursts use the ground ring layer and a dashed ring sequence.
        for p in heavy.particles() {
            if p.motion == FxMotion::Ring {
                assert_eq!(p.layer, FxLayer::Ground);
                let names: Vec<&str> = [0.0, 0.15, 0.3]
                    .iter()
                    .map(|&t| {
                        let mut q = *p;
                        q.age = t;
                        particle_frame_name(&q)
                    })
                    .collect();
                assert_eq!(names, vec!["ring_0", "ring_1", "ring_2"]);
            }
        }
        // Everything is gone within ~0.55 s.
        let max_ttl = heavy
            .particles()
            .iter()
            .map(|p| p.ttl)
            .fold(0.0f32, f32::max);
        assert!(max_ttl <= 0.551, "heavy landing ttl {max_ttl} exceeds 0.55 s");
        assert!(max_ttl > 0.45, "heavy landing should linger near half a second");
    }

    #[test]
    fn takeoff_apex_skid_and_bump_budgets() {
        let takeoff = single(PlayerFxEvent::Takeoff {
            x: 80.0,
            y: 90.0,
            dir: [1.0, 0.0],
            theme: Biome::SunlitSavanna,
        });
        assert!((4..=6).contains(&puffs(&takeoff)), "takeoff puffs {}", puffs(&takeoff));
        assert!((2..=3).contains(&chips(&takeoff)), "takeoff chips {}", chips(&takeoff));
        assert_eq!(rings(&takeoff), 0);
        assert_eq!(streaks(&takeoff), 0);
        assert!(takeoff.len() <= 9);

        let apex = single(PlayerFxEvent::Apex {
            x: 80.0,
            y: 78.0,
            theme: Biome::EmeraldMeadow,
        });
        assert!((1..=2).contains(&glints(&apex)), "apex glints {}", glints(&apex));
        assert_eq!(apex.len(), glints(&apex));
        for p in apex.particles() {
            assert_eq!(p.anim, FxAnim::Glint);
            assert_eq!(p.layer, FxLayer::Front);
            assert!(p.lift >= 8.0 && p.lift <= 17.5, "apex lift {}", p.lift);
            assert!(p.ttl <= FxAnim::Glint.duration() + 1e-4);
            assert!(p.y <= 78.0 + 3.0);
        }

        let skid = single(PlayerFxEvent::Skid {
            x: 80.0,
            y: 90.0,
            dir: [-1.0, 0.0],
            theme: Biome::SunbakedDesert,
        });
        assert!((3..=4).contains(&puffs(&skid)), "skid puffs {}", puffs(&skid));
        assert!((1..=2).contains(&streaks(&skid)), "skid streaks {}", streaks(&skid));
        assert!(chips(&skid) <= 1);
        assert_eq!(rings(&skid), 0);
        // Puffs and streaks are kicked opposite the NEW direction (to the right).
        for p in skid.particles() {
            if p.motion == FxMotion::Dust || p.motion == FxMotion::Streak {
                assert!(p.vx > 0.0, "skid kick should oppose new dir: vx {}", p.vx);
            }
        }
        let max_ttl = skid.particles().iter().map(|p| p.ttl).fold(0.0f32, f32::max);
        assert!(max_ttl <= 0.40, "skid ttl {max_ttl}");

        let bump = single(PlayerFxEvent::Bump {
            x: 80.0,
            y: 90.0,
            dir: [1.0, 0.0],
            theme: Biome::GloamfenMarsh,
        });
        assert_eq!(puffs(&bump), 2);
        assert_eq!(chips(&bump), 1);
        assert_eq!(bump.len(), 3);
        for p in bump.particles() {
            if p.motion == FxMotion::Dust || p.motion == FxMotion::Chip {
                assert!(p.vx < 0.0, "bump should push away from the wall (+x): vx {}", p.vx);
            }
        }
        let max_ttl = bump.particles().iter().map(|p| p.ttl).fold(0.0f32, f32::max);
        assert!(max_ttl <= 0.40, "bump ttl {max_ttl}");
    }

    #[test]
    fn pool_never_exceeds_budget_when_every_event_is_spammed() {
        let events = all_event_variants();
        let mut sim = PlayerFxSim::new(4242);
        for round in 0..100 {
            for ev in &events {
                sim.handle(*ev);
                assert!(sim.len() <= FX_POOL_SIZE, "pool overflow at round {round}: {}", sim.len());
                assert!(sim.ambient_live() <= FX_AMBIENT_CAP);
            }
            if round % 7 == 0 {
                sim.step(1.0 / 60.0);
            }
        }
        assert!(sim.len() <= FX_POOL_SIZE);
        // Overflow is dropped silently: the pool is full but consistent.
        assert!(sim.len() >= FX_POOL_SIZE - 20, "spam should fill the pool, got {}", sim.len());
        // Huge / NaN / negative dt are clamped, never panic, never break budgets.
        for dt in [1.0f32, 100.0, 0.5, -1.0, 0.0, f32::NAN, f32::INFINITY] {
            sim.step(dt);
            assert!(sim.len() <= FX_POOL_SIZE);
        }
        for p in sim.particles() {
            assert!(p.age.is_finite() && p.ttl.is_finite() && p.age <= p.ttl + 1e-3);
        }
    }

    #[test]
    fn particles_stay_finite_under_long_play() {
        let events = all_event_variants();
        let mut sim = PlayerFxSim::new(31337);
        for frame in 0..1800 {
            // A busy player: events every few frames, ambience every ~0.36 s.
            if frame % 3 == 0 {
                let ev = events[(frame / 3) % events.len()];
                if !matches!(ev, PlayerFxEvent::Ambient { .. }) {
                    sim.handle(ev);
                }
            }
            if frame % 21 == 0 {
                sim.handle(PlayerFxEvent::Ambient {
                    x: 100.0 + frame as f32 * 0.2,
                    y: 120.0,
                    theme: Biome::ALL[frame % Biome::ALL.len()],
                });
            }
            sim.step(1.0 / 60.0);
            assert!(sim.len() <= FX_POOL_SIZE);
            assert!(sim.ambient_live() <= FX_AMBIENT_CAP);
            for p in sim.particles() {
                assert!(p.x.is_finite(), "x not finite: {p:?}");
                assert!(p.y.is_finite(), "y not finite: {p:?}");
                assert!(p.lift.is_finite() && p.lift >= 0.0, "lift: {p:?}");
                assert!(p.vx.is_finite() && p.vy.is_finite() && p.vl.is_finite(), "vel: {p:?}");
                assert!(p.age.is_finite() && p.age >= 0.0 && p.age < p.ttl + 1e-3);
                assert!(p.ttl.is_finite() && p.ttl > 0.0 && p.ttl < 4.0);
                let (fx, fy) = particle_draw_pos(p);
                assert!(fx.is_finite() && fy.is_finite());
                let rgba = particle_rgba(p);
                assert_eq!(rgba[3], 255, "particle alpha must stay opaque");
            }
        }
    }

    #[test]
    fn everything_expires_without_new_events_and_clear_empties() {
        let events = all_event_variants();
        let mut sim = PlayerFxSim::new(2024);
        for ev in &events {
            sim.handle(*ev);
        }
        assert!(!sim.is_empty());
        let mut t = 0.0f32;
        while t < 6.0 {
            sim.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        assert!(sim.is_empty(), "transients (including ambient) should expire: {}", sim.len());

        // Every event type also expires on its own (this catches looping frames
        // that never die or attached ambient clocks).
        for theme in Biome::ALL {
            let mut s = PlayerFxSim::new(11);
            s.handle(PlayerFxEvent::Ambient { x: 10.0, y: 20.0, theme });
            assert!(!s.is_empty());
            for _ in 0..400 {
                s.step(1.0 / 60.0);
            }
            assert!(s.is_empty(), "ambient for {theme:?} never expired");
        }

        let mut s = single(PlayerFxEvent::Land {
            x: 10.0,
            y: 20.0,
            theme: Biome::Rainforest,
            impact: 0.9,
            heavy: true,
        });
        let spawned = s.len();
        assert!(spawned >= 12);
        s.handle(PlayerFxEvent::Clear);
        assert!(s.is_empty());
        // Clear inside a batch applies at its position (later events still spawn).
        let mut s2 = PlayerFxSim::new(FX_SEED);
        s2.handle_all([
            PlayerFxEvent::Land {
                x: 10.0,
                y: 20.0,
                theme: Biome::EmeraldMeadow,
                impact: 0.5,
                heavy: false,
            },
            PlayerFxEvent::Clear,
        ]);
        assert!(s2.is_empty(), "Clear after Land must leave nothing");
        s2.handle_all([
            PlayerFxEvent::Clear,
            PlayerFxEvent::Land {
                x: 10.0,
                y: 20.0,
                theme: Biome::EmeraldMeadow,
                impact: 0.9,
                heavy: true,
            },
        ]);
        assert!(puffs(&s2) >= 9);
        assert_eq!(rings(&s2), 1);
    }

    #[test]
    fn queue_api_round_trip() {
        let mut q = PlayerFxQueue::default();
        assert!(q.events.is_empty());
        q.push(PlayerFxEvent::Clear);
        q.push(PlayerFxEvent::Apex {
            x: 1.0,
            y: 2.0,
            theme: Biome::SnowyAlpine,
        });
        assert_eq!(q.events.len(), 2);
        q.clear_pending();
        assert!(q.events.is_empty());
        q.push(PlayerFxEvent::Clear);
        let mut drained = Vec::new();
        for ev in q.events.drain(..) {
            drained.push(ev);
        }
        assert_eq!(drained.len(), 1);
        assert!(q.events.is_empty());
    }

    #[test]
    fn ambient_is_capped_and_yields_headroom_to_landings() {
        // Ambient accumulations stay under the cap for every biome.
        for theme in Biome::ALL {
            let mut sim = PlayerFxSim::new(77_000 + theme as u64);
            let mut max_ambient = 0usize;
            for _ in 0..420 {
                let before = sim.len();
                sim.handle(PlayerFxEvent::Ambient {
                    x: 100.0,
                    y: 150.0,
                    theme,
                });
                let spawned = sim.len() - before;
                assert!(spawned <= 2, "one Ambient call spawned {spawned} particles");
                assert_eq!(sim.ambient_live(), sim.len(), "only ambient particles expected");
                max_ambient = max_ambient.max(sim.ambient_live());
                assert!(sim.ambient_live() <= FX_AMBIENT_CAP, "ambient cap exceeded: {}", sim.ambient_live());
                sim.step(1.0 / 30.0);
                assert!(sim.len() <= FX_POOL_SIZE);
            }
            assert!(max_ambient >= 6, "ambient should accumulate for {theme:?}, max {max_ambient}");
            assert!(max_ambient <= FX_AMBIENT_CAP);
        }

        // Single Ambient calls: 1–2 motes, within ±38 px x / up to 26 px above y.
        for theme in Biome::ALL {
            for call in 0..30 {
                let mut sim = PlayerFxSim::new(500 + call as u64 * 31);
                let (x, y) = (200.0f32, 180.0f32);
                sim.handle(PlayerFxEvent::Ambient { x, y, theme });
                assert!(
                    (1..=2).contains(&sim.len()),
                    "{theme:?} call {call} spawned {}",
                    sim.len()
                );
                for p in sim.particles() {
                    assert!(p.ambient, "ambient particle must be flagged");
                    assert!(p.layer != FxLayer::Ground, "ambient motes float above the ground layer");
                    assert!((p.x - x).abs() <= 38.0 + 1e-3, "ambient x out of range: {}", p.x - x);
                    assert!(p.y <= y + 1e-3 && p.y >= y - 26.0 - 1e-3, "ambient y out of range: {}", p.y - y);
                    assert!(p.ttl >= 0.6 && p.ttl <= 3.0 + 1e-3, "ambient ttl {}", p.ttl);
                }
            }
        }

    }

    #[test]
    fn ambient_headroom_blocks_spawns_when_pool_is_busy() {
        let mut sim = PlayerFxSim::new(9);
        // Fill the pool with gameplay bursts only.
        let mut guard = 0;
        while sim.len() < FX_POOL_SIZE {
            sim.handle(PlayerFxEvent::Takeoff {
                x: 50.0,
                y: 50.0,
                dir: [1.0, 0.0],
                theme: Biome::EmeraldMeadow,
            });
            guard += 1;
            assert!(guard < 200, "takeoff failed to fill the pool");
        }
        assert_eq!(sim.len(), FX_POOL_SIZE);
        assert_eq!(sim.ambient_live(), 0);
        sim.handle(PlayerFxEvent::Ambient {
            x: 50.0,
            y: 50.0,
            theme: Biome::EmeraldMeadow,
        });
        assert_eq!(sim.len(), FX_POOL_SIZE, "full pool must not grow from ambient");
        assert_eq!(sim.ambient_live(), 0, "ambient must not spawn into headroom-protected pool");
        // Once enough slots free up (but fewer than headroom), ambient still waits.
        for _ in 0..14 {
            sim.step(1.0 / 60.0);
            if sim.len() < FX_POOL_SIZE - FX_AMBIENT_HEADROOM {
                break;
            }
            let before = sim.len();
            sim.handle(PlayerFxEvent::Ambient {
                x: 50.0,
                y: 50.0,
                theme: Biome::EmeraldMeadow,
            });
            assert_eq!(sim.len(), before, "ambient spawned inside the reserve");
            assert_eq!(sim.ambient_live(), 0);
        }
        // Drain until below the headroom threshold, then ambient may spawn again.
        for _ in 0..120 {
            sim.step(1.0 / 60.0);
        }
        assert!(sim.len() < FX_POOL_SIZE - FX_AMBIENT_HEADROOM);
        let before = sim.len();
        sim.handle(PlayerFxEvent::Ambient {
            x: 50.0,
            y: 50.0,
            theme: Biome::EmeraldMeadow,
        });
        assert!(sim.len() > before, "ambient should resume once the reserve is free");
        // Heavy landings always fit in the reserve even right after ambient fill.
        sim.handle(PlayerFxEvent::Land {
            x: 50.0,
            y: 50.0,
            theme: Biome::EmeraldMeadow,
            impact: 0.9,
            heavy: true,
        });
        assert!(puffs(&sim) >= 9);
        assert_eq!(rings(&sim), 1);
    }

    #[test]
    fn deterministic_given_seed_and_divergent_across_seeds() {
        let events = all_event_variants();
        let run = |seed: u64| {
            let mut sim = PlayerFxSim::new(seed);
            let mut track = Vec::new();
            for round in 0..12 {
                for ev in &events {
                    sim.handle(*ev);
                }
                sim.step(1.0 / 60.0);
                for p in sim.particles() {
                    let mut q = *p;
                    q.age = round as f32 * 0.1;
                    track.push((p.x, p.y, p.lift, p.vx, p.ttl, particle_frame_name(p), particle_rgba(&q)));
                }
            }
            track
        };
        assert_eq!(run(12345), run(12345), "same seed must replay identically");
        assert_ne!(run(12345), run(54321), "different seeds should differ");
    }

    #[test]
    fn dust_frames_step_and_colors_fade_by_palette_not_alpha() {
        // Frames step in discrete order and dust colours go light -> mid -> deep.
        let pal = theme_palette(Biome::SunlitSavanna);
        for anim in [FxAnim::PuffTiny, FxAnim::PuffMid, FxAnim::PuffBig] {
            let def = anim.def();
            let mut frames = Vec::new();
            for i in 0..def.frames.len() {
                frames.push(def.frames[i]);
            }
            assert_eq!(frames.last(), Some(&"puff_h"), "{anim:?} must end sparse");
            assert_eq!(frames[frames.len() - 2], "puff_g", "{anim:?} must erode before the end");
            assert!(frames[1..frames.len() - 2]
                .iter()
                .any(|f| *f == "puff_c" || *f == "puff_d" || *f == "puff_e"));
            // One-shot frames clamp at the end (never vanish while large).
            assert_eq!(def.frame_index(100.0, 0), def.frames.len() - 1);
        }
        // A particle at 0%, 40%, 80% life gets progressively deeper tints.
        let mut p = particle(
            FxAnim::PuffMid,
            FxTone::Dust,
            FxMotion::Dust,
            FxLayer::Back,
            Biome::SunlitSavanna,
            0.0,
            0.0,
        );
        p.ttl = 1.0;
        p.age = 0.05;
        assert_eq!(particle_rgba(&p), [pal.dust_light[0], pal.dust_light[1], pal.dust_light[2], 255]);
        p.age = 0.45;
        assert_eq!(particle_rgba(&p), [pal.dust_mid[0], pal.dust_mid[1], pal.dust_mid[2], 255]);
        p.age = 0.85;
        assert_eq!(particle_rgba(&p), [pal.dust_deep[0], pal.dust_deep[1], pal.dust_deep[2], 255]);
        assert_eq!(particle_frame_name(&p), "puff_h", "late life is the sparse frame");
        // Ring steps ring_light -> ring_deep around mid-life.
        let mut ring = particle(
            FxAnim::Ring,
            FxTone::Ring,
            FxMotion::Ring,
            FxLayer::Ground,
            Biome::SunlitSavanna,
            0.0,
            0.0,
        );
        ring.ttl = 1.0;
        ring.age = 0.1;
        assert_eq!(particle_rgba(&ring)[..3], pal.ring_light[..3]);
        ring.age = 0.8;
        assert_eq!(particle_rgba(&ring)[..3], pal.ring_deep[..3]);
        // Glint frames play 1x1 -> 3x1 -> 3x3 -> 3x1 -> 1x1.
        let g = particle(
            FxAnim::Glint,
            FxTone::Glint,
            FxMotion::Sparkle,
            FxLayer::Front,
            Biome::EmeraldMeadow,
            0.0,
            0.0,
        );
        let names: Vec<&str> = [0.0, 0.1, 0.2, 0.3, 0.4]
            .iter()
            .map(|&t| {
                let mut q = g;
                q.age = t;
                particle_frame_name(&q)
            })
            .collect();
        assert_eq!(names, vec!["glint_0", "glint_1", "glint_2", "glint_1", "glint_0"]);
        // Looping ambient twinkles keep cycling.
        let mut fly = particle(
            FxAnim::Fly,
            FxTone::Glow,
            FxMotion::Firefly,
            FxLayer::Front,
            Biome::GloamfenMarsh,
            0.0,
            0.0,
        );
        fly.frame_offset = 1;
        fly.age = 0.0;
        assert_eq!(particle_frame_name(&fly), "fly_b");
        fly.age = 0.59;
        assert_eq!(particle_frame_name(&fly), "fly_b");
        fly.age = 0.61;
        assert_eq!(particle_frame_name(&fly), "fly_a");
    }

    #[test]
    fn anchor_and_layer_math_is_pixel_exact() {
        assert!(Z_GROUND < Z_BACK && Z_BACK < Z_FRONT);
        assert!(Z_GROUND < 2.36, "ground layer must sit behind tiles/contacts");
        assert!(
            Z_BACK < 2.365,
            "back dust must sit below the lowest visible prop z (2.365): {Z_BACK}"
        );
        assert!(Z_BACK < 2.42, "back dust must sit below the highest-uphill hop player z");
        assert!(
            Z_FRONT > 2.80,
            "front dust must sit above tall off-screen-base trees (z≈2.80): {Z_FRONT}"
        );
        // BottomCenter puff: anchor sits on the ground row, bottom-centre.
        let mut p = particle(
            FxAnim::PuffTiny,
            FxTone::Dust,
            FxMotion::Dust,
            FxLayer::Back,
            Biome::EmeraldMeadow,
            50.0,
            80.0,
        );
        assert_eq!(particle_top_left(&p, 4, 3), (48.0, 77.0));
        p.lift = 2.0;
        assert_eq!(particle_top_left(&p, 4, 3), (48.0, 75.0));
        p.lift = 0.0;
        p.flip_x = true;
        assert_eq!(particle_top_left(&p, 4, 3), (48.0, 77.0), "flip must not move the anchor");
        // Anchor::BOTTOM_LEFT transform = bottom-left cell corner in y-DOWN space.
        // The rendered bottom row must equal the ground row, never one height above it.
        assert_eq!(particle_bottom_left(&p, 4, 3), (48.0, 80.0));
        assert_eq!(particle_bottom_left(&p, 4, 3).1 - p.y, 0.0, "puff bottom row sits on the ground row");
        assert_eq!(particle_bottom_left(&p, 4, 3).1 - 3.0, 77.0, "y-down top row");
        // Center glint: 3x3 cell centred on the draw point.
        let mut g = particle(
            FxAnim::Glint,
            FxTone::Glint,
            FxMotion::Sparkle,
            FxLayer::Front,
            Biome::EmeraldMeadow,
            50.0,
            60.0,
        );
        g.age = 0.2; // 3x3 cross
        assert_eq!(particle_frame_name(&g), "glint_2");
        assert_eq!(particle_top_left(&g, 3, 3), (49.0, 59.0));
        // Center anchor: bottom edge is one pixel below the centre row (h=3 -> 60+1).
        assert_eq!(particle_bottom_left(&g, 3, 3), (49.0, 62.0));
        assert_eq!(particle_bottom_left(&g, 3, 3).1 - 3.0, 59.0);
        // Layer rule: dust toward the camera is Front, above the feet row is Back.
        assert_eq!(layer_for_ground(80.0, 80.0), FxLayer::Back);
        assert_eq!(layer_for_ground(81.0, 80.0), FxLayer::Front);
        assert_eq!(layer_for_ground(79.5, 80.0), FxLayer::Back);
        // Footsteps heading north kick dust toward the camera -> Front layer.
        let north = single(PlayerFxEvent::Footstep {
            x: 50.0,
            y: 80.0,
            dir: [0.0, -1.0],
            theme: Biome::EmeraldMeadow,
            run: true,
            side: FootSide::Left,
        });
        assert!(
            north.particles().iter().any(|p| p.motion == FxMotion::Dust && p.layer == FxLayer::Front),
            "north footstep dust lands toward camera"
        );
        for p in north.particles() {
            if p.motion == FxMotion::Dust || p.motion == FxMotion::Chip {
                assert!(p.vy > 0.0, "north footstep kicks backward/down-screen: vy {}", p.vy);
            }
        }
        // Footsteps heading south kick dust up-screen -> Back layer.
        let south = single(PlayerFxEvent::Footstep {
            x: 50.0,
            y: 80.0,
            dir: [0.0, 1.0],
            theme: Biome::EmeraldMeadow,
            run: true,
            side: FootSide::Right,
        });
        for p in south.particles() {
            if p.motion == FxMotion::Dust || p.motion == FxMotion::Chip {
                assert!(p.layer == FxLayer::Back, "south footstep dust above feet row");
                assert!(p.vy < 0.0, "south footstep kicks back/up-screen: vy {}", p.vy);
            }
        }
    }

    #[test]
    fn plugin_runs_headless_and_syncs_the_pool() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
        app.init_asset::<Image>();
        app.add_plugins(PlayerFxPlugin);
        app.update(); // Startup: assets + pool, then one Update pass.

        // The pool exists and starts fully hidden.
        let pool_len = app.world().resource::<PlayerFxPool>().entities.len();
        assert_eq!(pool_len, FX_POOL_SIZE);
        let visible = |app: &mut App| {
            let mut q = app.world_mut().query_filtered::<&Visibility, With<PlayerFxSprite>>();
            q.iter(app.world())
                .filter(|v| **v == Visibility::Visible)
                .count()
        };
        assert_eq!(visible(&mut app), 0);

        // Push events; the next Update drains the queue and the same frame's sync
        // shows exactly one sprite per live particle with a rect + tint.
        app.world_mut()
            .resource_mut::<PlayerFxQueue>()
            .push(PlayerFxEvent::Land {
                x: 120.0,
                y: 140.0,
                theme: Biome::SnowyAlpine,
                impact: 0.9,
                heavy: true,
            });
        app.world_mut()
            .resource_mut::<PlayerFxQueue>()
            .push(PlayerFxEvent::Ambient {
                x: 120.0,
                y: 136.0,
                theme: Biome::SnowyAlpine,
            });
        app.update();
        assert!(
            app.world().resource::<PlayerFxQueue>().events.is_empty(),
            "queue must be drained every frame"
        );
        let sim_len = app.world().resource::<PlayerFxState>().sim.len();
        assert!(sim_len >= 12);
        assert_eq!(visible(&mut app), sim_len.min(FX_POOL_SIZE));

        // Rects, tints and transforms were synced (no scale, hidden slots stay hidden).
        {
            let world = app.world_mut();
            let mut q = world.query_filtered::<(&Sprite, &Transform, &Visibility), With<PlayerFxSprite>>();
            let mut shown = 0;
            for (sprite, tf, vis) in q.iter(world) {
                if *vis != Visibility::Visible {
                    assert!(sprite.rect.is_none() || shown < FX_POOL_SIZE);
                    continue;
                }
                shown += 1;
                assert!(sprite.rect.is_some(), "visible FX sprite needs a rect");
                assert_eq!(tf.scale, Vec3::ONE, "sprites are never scaled");
                let r = sprite.rect.unwrap();
                assert!(
                    r.max.x - r.min.x <= 24.0 && r.max.y - r.min.y <= 6.0,
                    "frame rect exceeds the largest ring stage (36×10): {r:?}"
                );
                assert!(matches!(sprite.color, Color::Srgba(_)));
            }
            assert_eq!(shown, sim_len.min(FX_POOL_SIZE));
        }

        // Clear empties the simulation and hides every pooled sprite again.
        app.world_mut()
            .resource_mut::<PlayerFxQueue>()
            .push(PlayerFxEvent::Clear);
        app.update();
        assert!(app.world().resource::<PlayerFxState>().sim.is_empty());
        assert_eq!(visible(&mut app), 0);

        // Queue semantics in-app: Land then Clear in the same frame ends empty;
        // Clear then Land ends with the landing burst.
        {
            let mut queue = app.world_mut().resource_mut::<PlayerFxQueue>();
            queue.push(PlayerFxEvent::Land {
                x: 10.0,
                y: 20.0,
                theme: Biome::EmeraldMeadow,
                impact: 0.5,
                heavy: false,
            });
            queue.push(PlayerFxEvent::Clear);
        }
        app.update();
        assert!(app.world().resource::<PlayerFxState>().sim.is_empty());
        {
            let mut queue = app.world_mut().resource_mut::<PlayerFxQueue>();
            queue.push(PlayerFxEvent::Clear);
            queue.push(PlayerFxEvent::Land {
                x: 10.0,
                y: 20.0,
                theme: Biome::EmeraldMeadow,
                impact: 0.9,
                heavy: true,
            });
        }
        app.update();
        let sim = &app.world().resource::<PlayerFxState>().sim;
        assert!(sim.particles().iter().filter(|p| p.motion == FxMotion::Ring).count() == 1);
        assert!(sim.particles().iter().filter(|p| p.motion == FxMotion::Dust).count() >= 9);

        // Anchor check: for a single walk footstep, every visible pooled sprite's
        // BOTTOM_LEFT transform must put its bottom row at the particle's ground
        // row (minus lift), not one whole sprite height above it.
        {
            let mut queue = app.world_mut().resource_mut::<PlayerFxQueue>();
            queue.push(PlayerFxEvent::Clear);
            queue.push(PlayerFxEvent::Footstep {
                x: 200.0,
                y: 160.0,
                dir: [1.0, 0.0],
                theme: Biome::EmeraldMeadow,
                run: false,
                side: FootSide::Left,
            });
        }
        app.update();
        let particles: Vec<FxParticle> = app
            .world()
            .resource::<PlayerFxState>()
            .sim
            .particles()
            .to_vec();
        assert!(!particles.is_empty(), "footstep must spawn particles");
        let frames: HashMap<&'static str, FxFrameInfo> = app
            .world()
            .resource::<PlayerFxAtlas>()
            .frames
            .clone();
        let entities: Vec<Entity> = app.world().resource::<PlayerFxPool>().entities.clone();
        for (i, p) in particles.iter().enumerate() {
            let frame = frames
                .get(particle_frame_name(p))
                .unwrap_or_else(|| panic!("frame missing for {p:?}"));
            let (blx, bly) = particle_bottom_left(p, frame.w, frame.h);
            let (tf, vis, spr) = {
                let world = app.world_mut();
                let mut q = world.query_filtered::<(&Transform, &Visibility, &Sprite), With<PlayerFxSprite>>();
                let (tf, vis, sprite) = q.get(world, entities[i]).expect("pooled sprite exists");
                (*tf, vis.clone(), sprite.clone())
            };
            assert_eq!(vis, Visibility::Visible);
            // x: left edge (rounding may differ by at most the usual half pixel).
            assert!((tf.translation.x - blx.round()).abs() <= 1.0, "x of {p:?}");
            // y: transform.y = -(bottom edge in y-down world).
            let bottom_row_ydown = -tf.translation.y;
            assert_eq!(
                bottom_row_ydown,
                bly.round(),
                "BOTTOM_LEFT sprite bottom row must be the cell's bottom edge ({p:?}, frame {})",
                frame.name
            );
            if p.motion == FxMotion::Dust {
                // Bottom row sits on the ground row minus the tiny lift (and rounding),
                // never a full sprite height above it.
                let expect = (p.y - p.lift).round();
                assert!(
                    (bottom_row_ydown - expect).abs() <= 1.0,
                    "puff bottom row {bottom_row_ydown} vs ground row {expect} (frame {} h={})",
                    frame.name,
                    frame.h
                );
                assert!(
                    bottom_row_ydown >= 160.0 - 6.0,
                    "footstep dust drawn far above the event ground row: {bottom_row_ydown}"
                );
            }
            assert_eq!(spr.rect, Some(frame.rect()));
            assert_eq!(tf.translation.z, particle_z(p));
        }

        // Stepping on with no new events expires everything and hides all sprites.
        for _ in 0..70 {
            app.update();
        }
        assert!(app.world().resource::<PlayerFxState>().sim.is_empty());
        assert_eq!(visible(&mut app), 0);
    }

    #[test]
    fn water_steps_and_strokes_spawn_aqua_splash_fx() {
        for side in [FootSide::Left, FootSide::Right] {
            let step = single(PlayerFxEvent::WaterStep {
                x: 120.0,
                y: 140.0,
                dir: [1.0, 0.0],
                depth: 0.16,
                run: false,
                side,
                theme: Biome::SunbakedDesert,
            });
            assert!(
                (2..=4).contains(&step.len()),
                "a wading step stays a small splash, got {} particles",
                step.len()
            );
            assert_eq!(puffs(&step), 1, "one foam fleck on a calm shallow step");
            assert_eq!(chips(&step), 1, "one aqua droplet on a calm shallow step");
            for p in step.particles() {
                match p.tone {
                    FxTone::Water => {
                        assert_eq!(p.anim, FxAnim::Drop);
                        assert_eq!(particle_rgba(p), [176, 232, 236, 255]);
                    }
                    FxTone::WaterHi => {
                        assert_eq!(p.anim, FxAnim::PuffTiny);
                        assert_eq!(particle_rgba(p), [240, 253, 252, 255]);
                    }
                    other => panic!("unexpected tone in water splash: {other:?}"),
                }
            }
        }

        // Deeper + running wading steps splash bigger than a shallow walk step.
        let shallow = single(PlayerFxEvent::WaterStep {
            x: 120.0,
            y: 140.0,
            dir: [1.0, 0.0],
            depth: 0.08,
            run: false,
            side: FootSide::Left,
            theme: Biome::EmeraldMeadow,
        });
        let deep = single(PlayerFxEvent::WaterStep {
            x: 120.0,
            y: 140.0,
            dir: [1.0, 0.0],
            depth: 0.32,
            run: true,
            side: FootSide::Left,
            theme: Biome::EmeraldMeadow,
        });
        assert!(
            deep.len() > shallow.len(),
            "deep run step {} vs shallow walk {}",
            deep.len(),
            shallow.len()
        );
        assert!(puffs(&deep) >= 2, "deep run step kicks extra foam");
        assert!(chips(&deep) >= 3, "deep run step kicks more droplets");

        // Swim strokes: one foam glint + droplets, more when sprinting.
        let stroke = single(PlayerFxEvent::WaterStroke {
            x: 120.0,
            y: 140.0,
            dir: [1.0, 0.0],
            side: FootSide::Right,
            sprint: false,
            theme: Biome::SunlitSavanna,
        });
        let fast = single(PlayerFxEvent::WaterStroke {
            x: 120.0,
            y: 140.0,
            dir: [1.0, 0.0],
            side: FootSide::Right,
            sprint: true,
            theme: Biome::SunlitSavanna,
        });
        assert_eq!(puffs(&stroke), 1, "each stroke has one foam glint");
        assert_eq!(chips(&stroke), 1);
        assert!(fast.len() > stroke.len(), "sprint strokes flick more droplets");

        // Everything expires quickly (no splash leftovers on the surface).
        let mut sim = single(PlayerFxEvent::WaterStep {
            x: 120.0,
            y: 140.0,
            dir: [0.0, 1.0],
            depth: 0.3,
            run: true,
            side: FootSide::Left,
            theme: Biome::GloamfenMarsh,
        });
        for _ in 0..80 {
            sim.step(0.05);
        }
        assert_eq!(sim.len(), 0, "water splash particles must expire");
    }
}
