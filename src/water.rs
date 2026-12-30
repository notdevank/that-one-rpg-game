use bevy::{
    asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    input::touch::Touches,
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
    },
    shader::ShaderRef,
    sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d},
    window::PrimaryWindow,
};

use std::sync::OnceLock;

use crate::sky_pass::{NightTintCanvas, SKY_TEX_HEIGHT, SKY_TEX_WIDTH, SkyPassCamera};
use crate::world_fx::{
    SkyState, WORLD_KIND_CANOPY, WORLD_KIND_GROUND, WORLD_KIND_LILY, WORLD_KIND_PUDDLE,
    WORLD_KIND_ROCK, WorldFxCanvas, WorldFxConfig,
};

// ============================================================================
// CRISP MODERN PIXEL-ART WATER SIMULATION (Sea of Stars / Eastward Vibe)
// Strict virtual pixel grid: 480×270 view, 240×135 physics, Nearest + Integer
// ============================================================================

/// Modern pixel-art virtual canvas dimensions (16:9, 2x=960x540, 3x=1440x810, 4x=1920x1080).
pub const VIEW_WIDTH: usize = 480;
pub const VIEW_HEIGHT: usize = 270;

/// Grid wave physics resolution (2x super-sampled onto the crisp virtual pixel grid).
pub const SIM_WIDTH: usize = 240;
pub const SIM_HEIGHT: usize = 135;

/// Default integer pixel scale at startup (480x270 @ 2x = 960x540; auto-fits up to 4x on 1080p).
pub const DEFAULT_PIXEL_SCALE: u32 = 2;
/// Strictly snap every virtual pixel to an exact integer physical pixel block.
pub const LOCK_INTEGER_SCALING: bool = true;

/// Fixed physics simulation tick rate (Hz) and substeps per tick.
pub const SIM_FIXED_HZ: f64 = 60.0;
pub const SIM_SUBSTEPS: usize = 2;

/// 3/4 top-down camera foreshortening ratio (Y / X) on the ground plane (~40° tilt).
pub const PERSPECTIVE_Y_SCALE: f32 = 0.64;

/// Longest baked shoreline-to-water reflection distance (`meta_tex.b` mirror distance, virtual
/// pixels). Water pixels mirror scene art across the first land row north of them at `y - 2*d`.
pub const REFL_DIST_MAX: usize = 96;
/// `meta_tex.b` packs reflection distance into `0..=230` (leaving `242` for lily pads and
/// `255` for wet sand), matching `reflect_shoreline_art()` in `water_pixel.wesl`.
pub const REFL_DIST_PACK: f32 = 230.0;

/// Wave propagation speed coefficient (c^2 along X) and shallow-water refraction slowing.
pub const WAVE_SPEED: f32 = 0.44;
pub const SHALLOW_SPEED_FACTOR: f32 = 0.46;
/// Amplitude retention per physics substep.
pub const DAMPING: f32 = 0.996;
/// Neumann reflection factor at shorelines, boulders, cliffs, and basin edges.
pub const BOUNDARY_REFLECTIVITY: f32 = 0.94;

/// Maximum normalized water depth the walkable character can wade into (`0.0..=1.0`).
pub const MAX_WADE_DEPTH: f32 = 0.36;

/// Pointer / footstep interaction disturbance parameters (in `SIM_WIDTH` grid units).
pub const CLICK_SPLASH_RADIUS: f32 = 3.8;
pub const CLICK_SPLASH_STRENGTH: f32 = -2.6;
pub const HEAVY_SPLASH_RADIUS: f32 = 6.2;
pub const HEAVY_SPLASH_STRENGTH: f32 = -4.6;
pub const DRAG_WAKE_RADIUS: f32 = 2.6;
pub const DRAG_WAKE_STRENGTH: f32 = -0.98;

/// Ambient ripples & swell tuning (`T` toggles ambient at runtime).
pub const AMBIENT_ENABLED_DEFAULT: bool = true;
pub const AMBIENT_DROP_INTERVAL_SECS: f32 = 0.78;
pub const AMBIENT_DROP_RADIUS: f32 = 2.2;
pub const AMBIENT_DROP_STRENGTH: f32 = -0.62;
pub const AMBIENT_SWELL_AMPLITUDE: f32 = 0.085;

/// Stepped pixel caustics (`C`), 2x2 Bayer ordered dither (`B`), foam & 8 FPS sparkles.
pub const CAUSTICS_ENABLED_DEFAULT: bool = true;
pub const CAUSTICS_STRENGTH: f32 = 1.0;
pub const BAYER_DITHER_ENABLED_DEFAULT: bool = true;
pub const WAVE_DEPTH_INFLUENCE: f32 = 0.30;
pub const WAVE_SLOPE_LIGHT_STRENGTH: f32 = 1.95;
pub const SHORE_FOAM_DEPTH: f32 = 0.042;
pub const CREST_FOAM_THRESHOLD: f32 = 0.44;
pub const SPARKLE_PEAK_THRESHOLD: f32 = 0.36;

/// Active water scene (`1` = Emerald Cenote Lagoon, `2` = Emerald Gorge River, `3` = Sunlit Cove Beach,
/// `4` = Stillwater Pond test scene with real sky-cubemap reflections, `5` = Gloamfen Swamp murky bog,
/// `6` = Open Ocean water-only shot, `Tab` = cycle the original three).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WaterSceneKind {
    Cenote,
    River,
    #[default]
    Beach,
    /// Isolated calm pond testbed: still water shaded with real skybox reflections.
    Pond,
    /// Stagnant murky bog: peat-stained water, duckweed scum mats, marsh mist and fireflies.
    Swamp,
    /// Dedicated water-only open-ocean shot: full-frame mid/deep sea, no shore in frame.
    Ocean,
}

impl WaterSceneKind {
    pub fn toggled(self) -> Self {
        // Keep the original three-scene Tab cycle untouched; Pond (`4`), Swamp (`5`) and
        // Ocean (`6`) are selected directly (or boot in their own binaries) and Tab returns to Cenote.
        match self {
            WaterSceneKind::Cenote => WaterSceneKind::River,
            WaterSceneKind::River => WaterSceneKind::Beach,
            WaterSceneKind::Beach => WaterSceneKind::Cenote,
            WaterSceneKind::Pond | WaterSceneKind::Swamp | WaterSceneKind::Ocean => {
                WaterSceneKind::Cenote
            }
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            WaterSceneKind::Cenote => "Emerald Cenote",
            WaterSceneKind::River => "Emerald Gorge River",
            WaterSceneKind::Beach => "Sunlit Cove Beach",
            WaterSceneKind::Pond => "Stillwater Pond",
            WaterSceneKind::Swamp => "Gloamfen Swamp",
            WaterSceneKind::Ocean => "Open Ocean",
        }
    }

    pub fn window_title(self) -> &'static str {
        match self {
            WaterSceneKind::Cenote => "Emerald Cenote Lagoon — Pixel Water Sim",
            WaterSceneKind::River => "Emerald Gorge River — Pixel Water Sim",
            WaterSceneKind::Beach => "Sunlit Cove Beach — Pixel Water Sim",
            WaterSceneKind::Pond => "Stillwater Pond — Sky Reflection Water Test",
            WaterSceneKind::Swamp => "Gloamfen Swamp — Pixel Water Sim",
            WaterSceneKind::Ocean => "Open Ocean — Pixel Water Sim",
        }
    }

    pub fn player_start(self) -> Vec2 {
        match self {
            WaterSceneKind::Cenote => Vec2::new(PLAYER_START_X, PLAYER_START_Y),
            WaterSceneKind::River => Vec2::new(RIVER_PLAYER_START_X, RIVER_PLAYER_START_Y),
            WaterSceneKind::Beach => Vec2::new(BEACH_PLAYER_START_X, BEACH_PLAYER_START_Y),
            WaterSceneKind::Pond => Vec2::new(POND_PLAYER_START_X, POND_PLAYER_START_Y),
            WaterSceneKind::Swamp => Vec2::new(SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y),
            WaterSceneKind::Ocean => Vec2::new(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y),
        }
    }

    pub fn shader_mode(self) -> f32 {
        match self {
            WaterSceneKind::Cenote => 0.0,
            WaterSceneKind::River => 1.0,
            WaterSceneKind::Beach => 2.0,
            WaterSceneKind::Pond => 3.0,
            WaterSceneKind::Swamp => 4.0,
            WaterSceneKind::Ocean => 5.0,
        }
    }
}

/// Scene the app boots into when the plugins start (`Beach` by default so the existing
/// `cargo run` entry point is unchanged; the `pond` binary inserts `Pond` explicitly).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct StartupScene(pub WaterSceneKind);

// --- Scene Landmark Coordinates (480×270 virtual pixel space) ---
pub const WATERFALL_X: f32 = 314.0;
pub const WATERFALL_TOP_Y: f32 = 18.0;
pub const WATERFALL_BOT_Y: f32 = 57.0;
pub const WATERFALL_HALF_W: f32 = 16.0;

pub const CENOTE_CX: f32 = 278.0;
pub const CENOTE_CY: f32 = 156.0;
pub const CENOTE_RX: f32 = 84.0;
pub const CENOTE_RY: f32 = 50.0;

pub const PLAYER_START_X: f32 = 72.0;
pub const PLAYER_START_Y: f32 = 162.0;

pub const RIVER_PLAYER_START_X: f32 = 112.0;
pub const RIVER_PLAYER_START_Y: f32 = 224.0;

pub const BEACH_PLAYER_START_X: f32 = 216.0;
pub const BEACH_PLAYER_START_Y: f32 = 82.0;

pub const BEACH_TIDE_POOL_CX: f32 = 392.0;
pub const BEACH_TIDE_POOL_CY: f32 = 142.0;
pub const BEACH_TIDE_POOL_RX: f32 = 34.0;
pub const BEACH_TIDE_POOL_RY: f32 = 17.0;

/// Stillwater Pond test scene geometry in `480×270` virtual pixel space.
pub const POND_CX: f32 = 240.0;
pub const POND_CY: f32 = 152.0;
pub const POND_RX: f32 = 104.0;
pub const POND_RY: f32 = 48.0;
pub const POND_PLAYER_START_X: f32 = 240.0;
pub const POND_PLAYER_START_Y: f32 = 236.0;

/// Pond sky-cubemap reflection tuning (`sky_params`: strength, wave-normal tilt, perspective fan).
pub const POND_SKY_REFLECTION_STRENGTH: f32 = 0.95;
pub const POND_SKY_WAVE_TILT: f32 = 0.52;
pub const POND_SKY_PERSPECTIVE: f32 = 1.0;

/// Swamp sky-cubemap reflection tuning: a muted, tea-stained mirror over the blackwater.
pub const SWAMP_SKY_REFLECTION_STRENGTH: f32 = 0.55;
pub const SWAMP_SKY_WAVE_TILT: f32 = 0.58;
pub const SWAMP_SKY_PERSPECTIVE: f32 = 0.92;

/// Per-scene sky reflection parameters `(enabled, strength, wave tilt, perspective fan)`.
/// Every water scene reflects the live pixel sky; deeper open water mirrors more while thin
/// shallows keep their refracted palette / surf readable.
pub fn sky_params_for_scene(scene: WaterSceneKind) -> Vec4 {
    match scene {
        WaterSceneKind::Pond => Vec4::new(
            1.0,
            POND_SKY_REFLECTION_STRENGTH,
            POND_SKY_WAVE_TILT,
            POND_SKY_PERSPECTIVE,
        ),
        WaterSceneKind::Swamp => Vec4::new(
            1.0,
            SWAMP_SKY_REFLECTION_STRENGTH,
            SWAMP_SKY_WAVE_TILT,
            SWAMP_SKY_PERSPECTIVE,
        ),
        WaterSceneKind::Cenote => Vec4::new(1.0, 0.70, 0.46, 1.0),
        // River: moderate sky mirror so calm bends glint sunlit sky, clouds, sun/moon and stars
        // while the emerald bands, current ribbons and whitewater stay crisp and dominant.
        WaterSceneKind::River => Vec4::new(1.0, 0.50, 0.44, 1.0),
        WaterSceneKind::Beach => Vec4::new(1.0, 0.78, 0.44, 1.0),
        WaterSceneKind::Ocean => Vec4::new(1.0, 0.85, 0.40, 1.0),
    }
}

/// Gloamfen Swamp geometry in `480×270` virtual pixel space.
pub const SWAMP_CX: f32 = 240.0;
pub const SWAMP_CY: f32 = 162.0;
pub const SWAMP_RX: f32 = 152.0;
pub const SWAMP_RY: f32 = 62.0;
pub const SWAMP_PLAYER_START_X: f32 = 240.0;
pub const SWAMP_PLAYER_START_Y: f32 = 246.0;

/// Dedicated Open Ocean scene geometry and swell tuning in `480×270` virtual pixel space.
pub const OCEAN_PLAYER_START_X: f32 = 240.0;
pub const OCEAN_PLAYER_START_Y: f32 = 208.0;
pub const OCEAN_SWELL_PERIOD_SECS: f32 = 2.55;
pub const OCEAN_SWELL_AMPLITUDE: f32 = 0.80;
pub const OCEAN_SWELL_LENGTH_PX: f32 = 40.0;
pub const OCEAN_SWELL_START_MIN: f32 = 20.0;
pub const OCEAN_SWELL_START_MAX: f32 = 62.0;

/// Exposed surf boulders `(cx, cy, rx, ry)` that split incoming waves and emit sea spray.
pub const BEACH_SURF_BOULDERS: [(f32, f32, f32, f32); 4] = [
    (78.0, 182.0, 16.0, 10.2),
    (128.0, 212.0, 11.5, 7.4),
    (292.0, 194.0, 14.5, 9.2),
    (404.0, 174.0, 13.5, 8.4),
];
/// Per-boulder smash cadence `(period_secs, phase_offset)` mirrored 1:1 in `src/water_pixel.wesl`.
/// Varied intervals ensure organic rolling impacts (deep outer rock crashes first).
pub const BEACH_BOULDER_SMASH_SPEC: [(f32, f32); 4] = [
    (3.60, 0.42),
    (3.10, 0.12),
    (3.40, 0.68),
    (3.90, 0.88),
];

/// Normalized wave-smash cycle `u ∈ [0, 1)` for surf boulder `idx` (0.0 = peak crash impact).
#[inline]
pub fn beach_boulder_smash_u(idx: usize, elapsed: f32) -> f32 {
    let (period, offset) = BEACH_BOULDER_SMASH_SPEC[idx % BEACH_BOULDER_SMASH_SPEC.len()];
    (elapsed / period + offset).rem_euclid(1.0)
}

/// Peak beach surf surge speed in view pixels/sec (gentle backwash/run-up push on wading player).
pub const BEACH_SURGE_MAX_PX_PER_SEC: f32 = 18.0;
/// Seconds a freshly swash-soaked patch of beach sand stays visibly wet before drying out.
pub const BEACH_WET_DRY_SECS: f32 = 6.0;
/// Widest swash run-up used to scale per-pixel drying (matches the shader's `rm` bound).
pub const BEACH_WET_MAX_REACH: f32 = 19.0;

/// Beach surf wave-train forcing (view-pixel units; injected into the live 2D wave PDE).
/// Waves arrive in sets of three (`BEACH_WAVE_SET_SIZE`), each crest a shore-parallel packet
/// (crest + trailing trough) that shoals, breaks, reflects off rocks/headlands and drives swash.
pub const BEACH_WAVE_SET_SIZE: u32 = 3;
pub const BEACH_WAVE_PERIOD_SECS: f32 = 1.55;
pub const BEACH_WAVE_SET_PAUSE_SECS: f32 = 2.35;
pub const BEACH_WAVE_OFFSHORE_MIN: f32 = 84.0;
pub const BEACH_WAVE_OFFSHORE_MAX: f32 = 116.0;
pub const BEACH_WAVE_LENGTH_PX: f32 = 30.0;
pub const BEACH_WAVE_AMPLITUDE: f32 = 0.86;
/// Legacy scripted wading-surge clock (still used to push wading characters on the beach).
pub const BEACH_WAVE_SPEED: f32 = 1.85;
pub const BEACH_WAVE_FREQ: f32 = 0.31;
pub const BEACH_WAVE_SHOAL_POW: f32 = 0.82;

/// Peak current velocity in view pixels/sec used to push particles, debris, and wading boots.
pub const RIVER_FLOW_MAX_PX_PER_SEC: f32 = 34.0;
/// Semi-Lagrangian PDE advection scale per physics substep (kept < 0.35 cells for stability).
pub const RIVER_PDE_ADVECT_SCALE: f32 = 0.22;
/// River rapids hero boulders `(cx, cy, rx, ry)` used for terrain, flow deflection, and spray.
pub const RIVER_STREAM_BOULDERS: [(f32, f32, f32, f32); 6] = [
    (82.0, 122.0, 11.5, 7.6),
    (188.0, 146.0, 15.0, 9.8),
    (264.0, 114.0, 12.5, 8.2),
    (302.0, 134.0, 17.5, 11.2),
    (358.0, 112.0, 12.0, 8.0),
    (418.0, 152.0, 14.0, 9.2),
];

// --- Strict 5-Band Water Palette (Sea of Stars / Eastward) ---
#[allow(dead_code)]
pub const COLOR_SHOAL: [u8; 4] = [148, 240, 220, 255];
#[allow(dead_code)]
pub const COLOR_SHALLOW: [u8; 4] = [60, 194, 200, 255];
#[allow(dead_code)]
pub const COLOR_MID: [u8; 4] = [27, 138, 184, 255];
#[allow(dead_code)]
pub const COLOR_DEEP: [u8; 4] = [20, 80, 144, 255];
#[allow(dead_code)]
pub const COLOR_ABYSS: [u8; 4] = [11, 36, 84, 255];
pub const COLOR_FOAM: [u8; 4] = [235, 253, 251, 255];

// --- Crisp 3-Tone Cel-Shaded Terrain Palettes (+ 1px Dark Rim Outlines) ---
const GRASS_HI: [u8; 4] = [126, 194, 94, 255];
const GRASS_MID: [u8; 4] = [74, 144, 72, 255];
const GRASS_SHAD: [u8; 4] = [44, 96, 58, 255];

const SAND_HI: [u8; 4] = [242, 214, 152, 255];
const SAND_MID: [u8; 4] = [212, 178, 118, 255];
const SAND_WET: [u8; 4] = [154, 122, 82, 255];
const SAND_RIM: [u8; 4] = [104, 80, 56, 255];

const CLIFF_HI: [u8; 4] = [188, 176, 152, 255];
const CLIFF_MID: [u8; 4] = [126, 120, 114, 255];
const CLIFF_SHAD: [u8; 4] = [72, 70, 78, 255];
const ROCK_OUTLINE: [u8; 4] = [34, 34, 44, 255];

const MOSS_HI: [u8; 4] = [108, 176, 88, 255];
const MOSS_MID: [u8; 4] = [62, 120, 68, 255];

const TREE_HI: [u8; 4] = [146, 210, 96, 255];
const TREE_MID: [u8; 4] = [68, 140, 72, 255];
const TREE_SHAD: [u8; 4] = [34, 82, 56, 255];
const TREE_OUTLINE: [u8; 4] = [20, 48, 38, 255];

const LILY_MID: [u8; 4] = [62, 134, 72, 255];

// --- Gloamfen Swamp Palette: hue-shifted wetland palette, light from top-left ---
// Peat mud / moss banks
const SWAMP_MUD_HI: [u8; 4] = [146, 122, 82, 255];
const SWAMP_MUD_MID: [u8; 4] = [113, 92, 61, 255];
const SWAMP_MUD_WET: [u8; 4] = [76, 60, 42, 255];
const SWAMP_MUD_DEEP: [u8; 4] = [47, 38, 28, 255];
const SWAMP_MOSS_HI: [u8; 4] = [150, 174, 94, 255];
const SWAMP_MOSS_MID: [u8; 4] = [100, 130, 72, 255];
const SWAMP_MOSS_SHAD: [u8; 4] = [64, 92, 58, 255];
const SWAMP_MOSS_DEEP: [u8; 4] = [42, 64, 46, 255];
const SWAMP_PUDDLE: [u8; 4] = [50, 66, 66, 255];
const SWAMP_PUDDLE_RIM: [u8; 4] = [86, 104, 94, 255];
// Cypress / willow / snag wood and foliage
const SWAMP_BARK_HI: [u8; 4] = [125, 103, 72, 255];
const SWAMP_BARK_MID: [u8; 4] = [90, 72, 53, 255];
const SWAMP_BARK_SHAD: [u8; 4] = [58, 47, 37, 255];
const SWAMP_BARK_DEEP: [u8; 4] = [34, 27, 22, 255];
const SWAMP_CANOPY_HI: [u8; 4] = [146, 174, 94, 255];
const SWAMP_CANOPY_MID: [u8; 4] = [96, 134, 74, 255];
const SWAMP_CANOPY_SHAD: [u8; 4] = [56, 92, 62, 255];
const SWAMP_CANOPY_DEEP: [u8; 4] = [34, 58, 44, 255];
const SWAMP_HANGMOSS_HI: [u8; 4] = [204, 204, 152, 255];
const SWAMP_HANGMOSS_MID: [u8; 4] = [162, 168, 112, 255];
const SWAMP_HANGMOSS_SHAD: [u8; 4] = [108, 118, 80, 255];
// Reeds, cattails, dock wood, lantern
const SWAMP_REED_HI: [u8; 4] = [196, 209, 109, 255];
const SWAMP_REED_MID: [u8; 4] = [143, 166, 85, 255];
const SWAMP_REED_SHAD: [u8; 4] = [90, 116, 64, 255];
const SWAMP_CATTAIL_HI: [u8; 4] = [186, 124, 68, 255];
const SWAMP_CATTAIL_MID: [u8; 4] = [140, 92, 52, 255];
const SWAMP_CATTAIL_SHAD: [u8; 4] = [86, 56, 34, 255];
const SWAMP_WOOD_HI: [u8; 4] = [176, 141, 94, 255];
const SWAMP_WOOD_MID: [u8; 4] = [135, 104, 63, 255];
const SWAMP_WOOD_SHAD: [u8; 4] = [90, 66, 41, 255];
const SWAMP_WOOD_DEEP: [u8; 4] = [51, 38, 26, 255];
const SWAMP_ROPE: [u8; 4] = [201, 179, 124, 255];
const SWAMP_LANTERN_HI: [u8; 4] = [255, 224, 138, 255];
const SWAMP_LANTERN_MID: [u8; 4] = [247, 169, 79, 255];
// Lily pads, swamp lotus, bog rock, glowcaps
const SWAMP_LILY_HI: [u8; 4] = [166, 207, 106, 255];
const SWAMP_LILY_MID: [u8; 4] = [106, 163, 87, 255];
const SWAMP_LILY_SHAD: [u8; 4] = [59, 115, 70, 255];
const SWAMP_LILY_RIM: [u8; 4] = [35, 76, 54, 255];
const SWAMP_LOTUS_HI: [u8; 4] = [255, 240, 244, 255];
const SWAMP_LOTUS_MID: [u8; 4] = [246, 196, 214, 255];
const SWAMP_LOTUS_SHAD: [u8; 4] = [222, 142, 178, 255];
const SWAMP_LOTUS_CORE: [u8; 4] = [255, 226, 122, 255];
const SWAMP_ROCK_HI: [u8; 4] = [154, 154, 134, 255];
const SWAMP_ROCK_MID: [u8; 4] = [106, 112, 104, 255];
const SWAMP_ROCK_SHAD: [u8; 4] = [64, 74, 72, 255];
const SWAMP_GLOWCAP_HI: [u8; 4] = [233, 255, 244, 255];
const SWAMP_GLOWCAP_MID: [u8; 4] = [159, 230, 208, 255];
const SWAMP_GLOWCAP_SHAD: [u8; 4] = [84, 156, 142, 255];
// Underwater bed (seen refracted in the warm silty shoals)
const SWAMP_BED_SILT_HI: [u8; 4] = [192, 174, 112, 255];
const SWAMP_BED_SILT_MID: [u8; 4] = [156, 142, 92, 255];
const SWAMP_BED_MUD: [u8; 4] = [106, 98, 66, 255];
const SWAMP_BED_DEEP: [u8; 4] = [63, 66, 48, 255];
const SWAMP_PEBBLE_HI: [u8; 4] = [214, 206, 168, 255];

// --- Sunlit Cove Beach Coastal Accents ---
const PALM_HI: [u8; 4] = [156, 218, 102, 255];
const PALM_MID: [u8; 4] = [74, 152, 74, 255];
const PALM_SHAD: [u8; 4] = [36, 90, 56, 255];
const TRUNK_HI: [u8; 4] = [184, 134, 88, 255];
const TRUNK_MID: [u8; 4] = [132, 92, 58, 255];
const TRUNK_SHAD: [u8; 4] = [84, 56, 38, 255];
const DRIFTWOOD_HI: [u8; 4] = [208, 188, 156, 255];
const DRIFTWOOD_MID: [u8; 4] = [156, 136, 108, 255];
const DRIFTWOOD_SHAD: [u8; 4] = [104, 88, 70, 255];
const SHELL_PINK: [u8; 4] = [248, 194, 186, 255];
const SHELL_PEARL: [u8; 4] = [250, 244, 228, 255];
const SHELL_OCHRE: [u8; 4] = [234, 182, 118, 255];
const STARFISH_CORAL: [u8; 4] = [242, 112, 78, 255];
const STARFISH_HI: [u8; 4] = [252, 168, 112, 255];
const COAST_SAND_HI: [u8; 4] = [250, 226, 168, 255];
const COAST_SAND_MID: [u8; 4] = [226, 194, 132, 255];
const COAST_SAND_WET: [u8; 4] = [170, 136, 94, 255];
const COAST_ROCK_HI: [u8; 4] = [194, 174, 146, 255];
const COAST_ROCK_MID: [u8; 4] = [132, 118, 108, 255];
const COAST_ROCK_SHAD: [u8; 4] = [74, 68, 74, 255];

// ============================================================================
// UNDERWATER BED ART — procedural pixel-art river / pond / beach / lagoon beds
// painted into `terrain_rgba` for every Water tile. The water shader samples this
// art through live refraction with depth absorption and caustic light, so shallow
// water shows a readable sunlit floor that gently dissolves into the depth bands.
// ============================================================================

#[derive(Clone, Copy)]
struct BedStoneTone {
    hi: [u8; 4],
    mid: [u8; 4],
    lo: [u8; 4],
}

#[derive(Clone, Copy)]
struct BedPalette {
    sand_hi: [u8; 4],
    sand_mid: [u8; 4],
    sand_lo: [u8; 4],
    sand_deep: [u8; 4],
    pebbles: [BedStoneTone; 4],
    stone_hi: [u8; 4],
    stone_mid: [u8; 4],
    stone_lo: [u8; 4],
    stone_deep: [u8; 4],
    stone_moss: [u8; 4],
    weed_hi: [u8; 4],
    weed_mid: [u8; 4],
    weed_lo: [u8; 4],
    leaf_hi: [u8; 4],
    leaf_lo: [u8; 4],
    shell_cols: [[u8; 4]; 3],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BedStyle {
    River,
    Pond,
    Beach,
    Cenote,
    Swamp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LilyBloom {
    PinkLotus,
    CreamLily,
    GoldenLily,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReedStyle {
    CattailIris,
    TropicalSedge,
    SwampIris,
}

/// Biome rules driving deterministic, habitat-aware procedural flora generation on any
/// water body (no hardcoded per-scene coordinate tables).
#[derive(Clone, Copy)]
struct FloraProfile {
    seed: i32,
    lily_bloom: LilyBloom,
    lily_prob: f32,
    royal_lily_prob: f32,
    hyacinth_prob: f32,
    lettuce_prob: f32,
    azolla_prob: f32,
    max_calm_flow: f32,
    lily_depth: (f32, f32),
    preserve_center_mirror: bool,
    reed_style: ReedStyle,
    reed_prob: f32,
    horsetail_prob: f32,
    marigold_prob: f32,
    fern_prob: f32,
    taro_prob: f32,
    liana_prob: f32,
    duckweed_prob: f32,
    sea_oats_prob: f32,
    morning_glory_prob: f32,
    tide_pool_prob: f32,
}

// ============================================================================
// PIXEL CRAWLER WATER ROCKS — cut directly from the embedded Pixel Crawler
// Free Pack `Rocks.png` and `Vegetation.png` sheets (Anokolisa) at native 1x
// scale, palette-remapped per biome, and composed into boulder clusters,
// slabs, pebble scatters, crystal outcrops, ore stones and mossy cobbles.
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WaterRockKind {
    PackGreyBoulder,
    PackEarthBoulder,
    PackDarkOchre,
    MossyLimestone,
    LayeredRiverSlate,
    BasaltColumn,
    GraniteRiverCobble,
    LichenSandstone,
    TidePoolVolcanic,
    CoralLimestone,
    WetBogGranite,
    SeaCrystalCluster,
    OreVeinedRock,
    ChalkRiverStone,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WaterRockShape {
    ChunkyBoulder,
    TallSpire,
    TwinCluster,
    SteppedShelf,
    BasaltTriad,
    CrystalFan,
    TwinPair,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShoreStoneKind {
    GreyTaupeCobble,
    EarthBrownPebble,
    WetRiverSlab,
    MossyFlatRock,
    BarnacleCoastalSlab,
    OreFleckPebble,
}

/// Deterministic Pixel Crawler rock archetype selector per biome & boulder seed.
fn pick_water_rock_kind(scene: WaterSceneKind, seed: i32) -> WaterRockKind {
    let r = hash2(seed.wrapping_mul(31).wrapping_add(7), seed.wrapping_mul(17).wrapping_sub(11));
    match scene {
        WaterSceneKind::River => {
            if r < 0.20 {
                WaterRockKind::LayeredRiverSlate
            } else if r < 0.36 {
                WaterRockKind::PackGreyBoulder
            } else if r < 0.50 {
                WaterRockKind::MossyLimestone
            } else if r < 0.62 {
                WaterRockKind::PackEarthBoulder
            } else if r < 0.72 {
                WaterRockKind::GraniteRiverCobble
            } else if r < 0.82 {
                WaterRockKind::BasaltColumn
            } else if r < 0.90 {
                WaterRockKind::ChalkRiverStone
            } else if r < 0.96 {
                WaterRockKind::OreVeinedRock
            } else {
                WaterRockKind::SeaCrystalCluster
            }
        }
        WaterSceneKind::Cenote => {
            if r < 0.24 {
                WaterRockKind::MossyLimestone
            } else if r < 0.42 {
                WaterRockKind::PackGreyBoulder
            } else if r < 0.58 {
                WaterRockKind::BasaltColumn
            } else if r < 0.72 {
                WaterRockKind::LayeredRiverSlate
            } else if r < 0.84 {
                WaterRockKind::SeaCrystalCluster
            } else if r < 0.93 {
                WaterRockKind::OreVeinedRock
            } else {
                WaterRockKind::ChalkRiverStone
            }
        }
        WaterSceneKind::Pond => {
            if r < 0.26 {
                WaterRockKind::MossyLimestone
            } else if r < 0.46 {
                WaterRockKind::PackGreyBoulder
            } else if r < 0.64 {
                WaterRockKind::PackEarthBoulder
            } else if r < 0.78 {
                WaterRockKind::GraniteRiverCobble
            } else if r < 0.90 {
                WaterRockKind::LichenSandstone
            } else {
                WaterRockKind::ChalkRiverStone
            }
        }
        WaterSceneKind::Beach => {
            if r < 0.36 {
                WaterRockKind::TidePoolVolcanic
            } else if r < 0.64 {
                WaterRockKind::CoralLimestone
            } else if r < 0.80 {
                WaterRockKind::BasaltColumn
            } else if r < 0.91 {
                WaterRockKind::PackEarthBoulder
            } else {
                WaterRockKind::PackDarkOchre
            }
        }
        WaterSceneKind::Swamp | WaterSceneKind::Ocean => {
            if r < 0.42 {
                WaterRockKind::WetBogGranite
            } else if r < 0.64 {
                WaterRockKind::PackDarkOchre
            } else if r < 0.82 {
                WaterRockKind::MossyLimestone
            } else {
                WaterRockKind::PackGreyBoulder
            }
        }
    }
}

/// Picks the silhouette / composition family for a rock kind, size & seed.
fn pick_water_rock_shape(kind: WaterRockKind, rx: f32, seed: i32) -> WaterRockShape {
    match kind {
        WaterRockKind::SeaCrystalCluster => return WaterRockShape::CrystalFan,
        WaterRockKind::BasaltColumn => return WaterRockShape::BasaltTriad,
        _ => {}
    }
    let r = hash2(seed.wrapping_mul(43).wrapping_add(13), seed.wrapping_mul(29).wrapping_sub(5));
    match kind {
        WaterRockKind::LayeredRiverSlate => {
            if r < 0.36 {
                WaterRockShape::SteppedShelf
            } else if r < 0.62 {
                WaterRockShape::TwinCluster
            } else if r < 0.82 {
                WaterRockShape::TwinPair
            } else {
                WaterRockShape::ChunkyBoulder
            }
        }
        WaterRockKind::OreVeinedRock => {
            if r < 0.44 && rx >= 11.0 {
                WaterRockShape::TallSpire
            } else if r < 0.78 {
                WaterRockShape::ChunkyBoulder
            } else {
                WaterRockShape::TwinPair
            }
        }
        _ => {
            if rx >= 11.0 && r < 0.28 {
                WaterRockShape::TallSpire
            } else if r < 0.46 {
                WaterRockShape::ChunkyBoulder
            } else if r < 0.62 {
                WaterRockShape::TwinCluster
            } else if r < 0.76 {
                WaterRockShape::SteppedShelf
            } else if r < 0.88 {
                WaterRockShape::TwinPair
            } else {
                WaterRockShape::ChunkyBoulder
            }
        }
    }
}

fn pick_shore_stone_kind(scene: WaterSceneKind, seed: i32) -> ShoreStoneKind {
    let r = hash2(seed.wrapping_mul(19).wrapping_add(5), seed.wrapping_mul(23).wrapping_add(3));
    match scene {
        WaterSceneKind::Beach | WaterSceneKind::Ocean => {
            if r < 0.62 {
                ShoreStoneKind::BarnacleCoastalSlab
            } else if r < 0.84 {
                ShoreStoneKind::EarthBrownPebble
            } else {
                ShoreStoneKind::GreyTaupeCobble
            }
        }
        WaterSceneKind::River => {
            if r < 0.28 {
                ShoreStoneKind::WetRiverSlab
            } else if r < 0.52 {
                ShoreStoneKind::GreyTaupeCobble
            } else if r < 0.72 {
                ShoreStoneKind::EarthBrownPebble
            } else if r < 0.88 {
                ShoreStoneKind::MossyFlatRock
            } else {
                ShoreStoneKind::OreFleckPebble
            }
        }
        WaterSceneKind::Cenote => {
            if r < 0.34 {
                ShoreStoneKind::MossyFlatRock
            } else if r < 0.60 {
                ShoreStoneKind::GreyTaupeCobble
            } else if r < 0.82 {
                ShoreStoneKind::WetRiverSlab
            } else {
                ShoreStoneKind::OreFleckPebble
            }
        }
        WaterSceneKind::Pond => {
            if r < 0.34 {
                ShoreStoneKind::MossyFlatRock
            } else if r < 0.62 {
                ShoreStoneKind::GreyTaupeCobble
            } else if r < 0.86 {
                ShoreStoneKind::EarthBrownPebble
            } else {
                ShoreStoneKind::WetRiverSlab
            }
        }
        WaterSceneKind::Swamp => {
            if r < 0.56 {
                ShoreStoneKind::MossyFlatRock
            } else {
                ShoreStoneKind::EarthBrownPebble
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Embedded Pixel Crawler sheets (`Rocks.png` 208x304, `Vegetation.png` 400x432)
// ----------------------------------------------------------------------------

struct PcSheet {
    w: i32,
    h: i32,
    px: Vec<[u8; 4]>,
}

impl PcSheet {
    fn decode(bytes: &[u8]) -> Self {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .expect("embedded Pixel Crawler PNG must decode")
            .to_rgba8();
        let (w, h) = (img.width() as i32, img.height() as i32);
        Self {
            w,
            h,
            px: img.into_raw().chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        }
    }

    #[inline]
    fn get(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            [0, 0, 0, 0]
        } else {
            self.px[(y * self.w + x) as usize]
        }
    }
}

fn pc_rocks_sheet() -> &'static PcSheet {
    static S: OnceLock<PcSheet> = OnceLock::new();
    S.get_or_init(|| {
        PcSheet::decode(include_bytes!(
            "../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Rocks.png"
        ))
    })
}

fn pc_veg_sheet() -> &'static PcSheet {
    static S: OnceLock<PcSheet> = OnceLock::new();
    S.get_or_init(|| {
        PcSheet::decode(include_bytes!(
            "../assets/Pixel Crawler - Free Pack/Environment/Props/Static/Vegetation.png"
        ))
    })
}

// ----------------------------------------------------------------------------
// Palettes: the 3 exact Pixel Crawler rock ramps + biome recolours
// (index 0 = outline / dark face, 1 = deep bevel, 2 = shade, 3 = mid, 4 = hi)
// ----------------------------------------------------------------------------

type PcRamp = [[u8; 4]; 5];

/// Grey-family source ramp used to decode every grey/brown/ochre pack sprite
/// (all three families share identical silhouette + tone maps).
const PC_RAMP_SRC: PcRamp = [
    [40, 28, 13, 255],
    [63, 53, 44, 255],
    [94, 82, 69, 255],
    [115, 104, 93, 255],
    [139, 130, 121, 255],
];
const PC_RAMP_GREY: PcRamp = PC_RAMP_SRC;
const PC_RAMP_BROWN: PcRamp = [
    [40, 28, 13, 255],
    [88, 53, 30, 255],
    [108, 67, 38, 255],
    [134, 89, 50, 255],
    [159, 108, 63, 255],
];
const PC_RAMP_OCHRE: PcRamp = [
    [22, 15, 9, 255],
    [48, 29, 14, 255],
    [62, 40, 12, 255],
    [79, 52, 14, 255],
    [97, 64, 16, 255],
];
const PC_RAMP_SLATE: PcRamp = [
    [18, 27, 35, 255],
    [37, 53, 67, 255],
    [57, 77, 94, 255],
    [77, 99, 118, 255],
    [108, 131, 150, 255],
];
const PC_RAMP_BASALT: PcRamp = [
    [14, 16, 20, 255],
    [33, 37, 44, 255],
    [51, 57, 66, 255],
    [72, 78, 88, 255],
    [102, 108, 118, 255],
];
const PC_RAMP_SAND: PcRamp = [
    [49, 31, 16, 255],
    [97, 66, 37, 255],
    [124, 88, 52, 255],
    [156, 115, 72, 255],
    [192, 152, 104, 255],
];
const PC_RAMP_CHALK: PcRamp = [
    [43, 40, 35, 255],
    [91, 86, 77, 255],
    [121, 115, 104, 255],
    [154, 148, 136, 255],
    [192, 186, 172, 255],
];
const PC_RAMP_BOG: PcRamp = [
    [21, 26, 17, 255],
    [48, 58, 40, 255],
    [69, 83, 58, 255],
    [94, 110, 79, 255],
    [125, 141, 106, 255],
];
const PC_RAMP_CORAL: PcRamp = [
    [48, 34, 28, 255],
    [98, 78, 68, 255],
    [130, 106, 94, 255],
    [168, 142, 126, 255],
    [206, 182, 164, 255],
];
const PC_RAMP_GRANITE: PcRamp = [
    [38, 28, 24, 255],
    [70, 56, 48, 255],
    [98, 82, 70, 255],
    [130, 112, 98, 255],
    [164, 144, 126, 255],
];

/// Foliage greens taken from `Vegetation.png` (dark outline -> bright new growth).
const PC_MOSS_6: [[u8; 4]; 6] = [
    [42, 53, 13, 255],
    [53, 80, 14, 255],
    [67, 102, 17, 255],
    [79, 122, 17, 255],
    [101, 151, 20, 255],
    [145, 151, 20, 255],
];
const PC_BOG_MOSS_6: [[u8; 4]; 6] = [
    [30, 40, 18, 255],
    [45, 62, 18, 255],
    [56, 82, 26, 255],
    [70, 100, 40, 255],
    [90, 122, 58, 255],
    [122, 150, 84, 255],
];
const PC_ALGAE_5: [[u8; 4]; 5] = [
    [28, 62, 46, 255],
    [40, 84, 54, 255],
    [58, 112, 64, 255],
    [80, 140, 76, 255],
    [108, 166, 88, 255],
];
const PC_LICHEN_4: [[u8; 4]; 4] = [
    [70, 78, 28, 255],
    [94, 102, 38, 255],
    [128, 134, 54, 255],
    [158, 164, 76, 255],
];
const PC_CORAL_4: [[u8; 4]; 4] = [
    [96, 52, 62, 255],
    [140, 72, 80, 255],
    [184, 98, 102, 255],
    [226, 154, 142, 255],
];
const PC_BARNACLE_3: [[u8; 4]; 3] = [
    [176, 166, 150, 255],
    [214, 206, 184, 255],
    [240, 236, 222, 255],
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum PcAccent {
    None,
    Moss,
    BogMoss,
    Algae,
    Lichen,
    Coral,
    Barnacle,
    Ore,
    Crystal,
}

fn water_rock_style(kind: WaterRockKind) -> (PcRamp, PcAccent) {
    match kind {
        WaterRockKind::PackGreyBoulder => (PC_RAMP_GREY, PcAccent::None),
        WaterRockKind::PackEarthBoulder => (PC_RAMP_BROWN, PcAccent::None),
        WaterRockKind::PackDarkOchre => (PC_RAMP_OCHRE, PcAccent::None),
        WaterRockKind::MossyLimestone => (PC_RAMP_GREY, PcAccent::Moss),
        WaterRockKind::LayeredRiverSlate => (PC_RAMP_SLATE, PcAccent::None),
        WaterRockKind::BasaltColumn => (PC_RAMP_BASALT, PcAccent::None),
        WaterRockKind::GraniteRiverCobble => (PC_RAMP_GRANITE, PcAccent::None),
        WaterRockKind::LichenSandstone => (PC_RAMP_SAND, PcAccent::Lichen),
        WaterRockKind::TidePoolVolcanic => (PC_RAMP_BASALT, PcAccent::Algae),
        WaterRockKind::CoralLimestone => (PC_RAMP_CORAL, PcAccent::Coral),
        WaterRockKind::WetBogGranite => (PC_RAMP_BOG, PcAccent::BogMoss),
        WaterRockKind::SeaCrystalCluster => (PC_RAMP_BASALT, PcAccent::Crystal),
        WaterRockKind::OreVeinedRock => (PC_RAMP_GREY, PcAccent::Ore),
        WaterRockKind::ChalkRiverStone => (PC_RAMP_CHALK, PcAccent::None),
    }
}

fn shore_stone_style(kind: ShoreStoneKind) -> (PcRamp, PcAccent) {
    match kind {
        ShoreStoneKind::GreyTaupeCobble => (PC_RAMP_GREY, PcAccent::None),
        ShoreStoneKind::EarthBrownPebble => (PC_RAMP_BROWN, PcAccent::None),
        ShoreStoneKind::WetRiverSlab => (PC_RAMP_SLATE, PcAccent::None),
        ShoreStoneKind::MossyFlatRock => (PC_RAMP_GREY, PcAccent::Moss),
        ShoreStoneKind::BarnacleCoastalSlab => (PC_RAMP_CORAL, PcAccent::Barnacle),
        ShoreStoneKind::OreFleckPebble => (PC_RAMP_OCHRE, PcAccent::Ore),
    }
}

// ----------------------------------------------------------------------------
// Sprite rects cut from the packed sheet
// ----------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct PcRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

const fn pc_rect(x: i32, y: i32, w: i32, h: i32) -> PcRect {
    PcRect { x, y, w, h }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PcSprite {
    Spire,
    Chunk,
    Med16,
    Med14,
    Small15,
    Small10,
    Peb11x9,
    Peb8x7,
    Peb8x6,
    Peb7x6,
    Peb7x5,
    Peb6x4,
}

impl PcSprite {
    fn rect(self) -> PcRect {
        match self {
            PcSprite::Spire => pc_rect(98, 19, 28, 43),
            PcSprite::Chunk => pc_rect(131, 19, 26, 27),
            PcSprite::Med16 => pc_rect(176, 17, 16, 14),
            PcSprite::Med14 => pc_rect(161, 19, 14, 11),
            PcSprite::Small15 => pc_rect(144, 51, 15, 10),
            PcSprite::Small10 => pc_rect(131, 53, 10, 7),
            PcSprite::Peb11x9 => pc_rect(177, 68, 11, 9),
            PcSprite::Peb8x7 => pc_rect(164, 69, 8, 7),
            PcSprite::Peb8x6 => pc_rect(181, 54, 8, 6),
            PcSprite::Peb7x6 => pc_rect(165, 54, 7, 6),
            PcSprite::Peb7x5 => pc_rect(148, 70, 7, 5),
            PcSprite::Peb6x4 => pc_rect(133, 71, 6, 4),
        }
    }

    fn size(self) -> (i32, i32) {
        let r = self.rect();
        (r.w, r.h)
    }
}

/// Pixel Crawler crystal shards (bottom-right of `Rocks.png`).
const PC_CRYS_MAIN: PcRect = pc_rect(146, 279, 12, 25);
const PC_CRYS_MED: PcRect = pc_rect(179, 289, 10, 15);
const PC_CRYS_SMALL: PcRect = pc_rect(164, 289, 8, 15);
/// Pixel Crawler ore chip rows (copper, silver, gold).
const PC_ORE_COPPER: [PcRect; 2] = [pc_rect(101, 119, 7, 4), pc_rect(116, 119, 7, 4)];
const PC_ORE_SILVER: [PcRect; 2] = [pc_rect(101, 151, 7, 4), pc_rect(116, 151, 7, 4)];
const PC_ORE_GOLD: [PcRect; 2] = [pc_rect(101, 183, 7, 4), pc_rect(116, 183, 7, 4)];
/// Small green sprigs from `Vegetation.png` perched on mossy rocks.
const PC_SPRIGS: [PcRect; 5] = [
    pc_rect(3, 150, 5, 8),
    pc_rect(36, 149, 10, 9),
    pc_rect(21, 164, 7, 10),
    pc_rect(3, 178, 11, 13),
    pc_rect(20, 180, 9, 11),
];

// ----------------------------------------------------------------------------
// Composition canvas + accent passes
// ----------------------------------------------------------------------------

struct PcCanvas {
    w: i32,
    h: i32,
    px: Vec<[u8; 4]>,
}

impl PcCanvas {
    fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            px: vec![[0, 0, 0, 0]; (w * h) as usize],
        }
    }

    #[inline]
    fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h && c[3] != 0 {
            self.px[(y * self.w + x) as usize] = c;
        }
    }

    #[inline]
    fn get(&self, x: i32, y: i32) -> [u8; 4] {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize]
        } else {
            [0, 0, 0, 0]
        }
    }

    fn stamp(
        &mut self,
        sheet: &PcSheet,
        rect: PcRect,
        dx: i32,
        dy: i32,
        remap: Option<(PcRamp, PcRamp)>,
    ) {
        for j in 0..rect.h {
            for i in 0..rect.w {
                let p = sheet.get(rect.x + i, rect.y + j);
                if p[3] == 0 {
                    continue;
                }
                let col = match remap {
                    Some((src, tgt)) => {
                        let mut c = p;
                        for k in 0..5 {
                            if p[0] == src[k][0] && p[1] == src[k][1] && p[2] == src[k][2] {
                                c = tgt[k];
                                break;
                            }
                        }
                        c
                    }
                    None => p,
                };
                self.put(dx + i, dy + j, col);
            }
        }
    }

    fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        let mut x0 = self.w;
        let mut y0 = self.h;
        let mut x1 = -1;
        let mut y1 = -1;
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
        if x1 < 0 { None } else { Some((x0, y0, x1, y1)) }
    }
}

#[inline]
fn pc_ramp_index(ramp: PcRamp, c: [u8; 4]) -> i32 {
    for (i, r) in ramp.iter().enumerate() {
        if r[0] == c[0] && r[1] == c[1] && r[2] == c[2] {
            return i as i32;
        }
    }
    -1
}

/// Moss cap over the sunlit crown of the main boulder, staying inside the pack's
/// tone map so the rock keeps its chunky faceted shading under the greenery.
fn apply_moss_overlay(
    cv: &mut PcCanvas,
    ramp: PcRamp,
    moss: &[[u8; 4]; 6],
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    seed: i32,
    with_sprig: bool,
) {
    let w = (x1 - x0 + 1).max(1) as f32;
    let h = (y1 - y0 + 1).max(1) as f32;
    let cx = x0 as f32 + w * 0.38;
    let cy = y0 as f32 + h * 0.30;
    let rx = (w * 0.48).max(1.0);
    let ry = (h * 0.36).max(1.0);
    for y in (y0 - 1)..=(y1 + 1) {
        for x in (x0 - 1)..=(x1 + 1) {
            let c = cv.get(x, y);
            if c[3] == 0 {
                continue;
            }
            let idx = pc_ramp_index(ramp, c);
            if idx <= 0 {
                continue;
            }
            let u = (x as f32 - cx) / rx;
            let v = (y as f32 - cy) / ry;
            let d = (u * u + v * v).sqrt();
            let noise = hash2(
                (seed ^ 0x51).wrapping_add((x >> 1).wrapping_mul(17)),
                (y >> 1).wrapping_mul(31),
            );
            if d + (noise - 0.5) * 0.45 < 1.0 {
                let mi = idx.min(4) as usize;
                let m = if idx >= 4 && v < -0.35 { moss[5] } else { moss[mi] };
                cv.put(x, y, m);
            }
        }
    }
    if with_sprig {
        let sprig = PC_SPRIGS[(seed.unsigned_abs() as usize) % PC_SPRIGS.len()];
        let sx = x0 + (w * 0.42) as i32 - sprig.w / 2;
        let sy = y0 - sprig.h + 2;
        cv.stamp(pc_veg_sheet(), sprig, sx, sy, None);
    }
}

/// Intertidal algae / seaweed skirt hugging the wet lower band of a coastal rock.
fn apply_algae_overlay(
    cv: &mut PcCanvas,
    ramp: PcRamp,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    seed: i32,
) {
    let h = (y1 - y0 + 1).max(1) as f32;
    let line = y0 as f32 + h * 0.66;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let c = cv.get(x, y);
            if c[3] == 0 {
                continue;
            }
            let idx = pc_ramp_index(ramp, c);
            if idx <= 0 {
                continue;
            }
            let wave = ((x as f32 * 0.5 + seed as f32 * 0.7).sin()) * 2.0;
            if (y as f32) > line + wave {
                let m = PC_ALGAE_5[((idx - 1) as usize).min(PC_ALGAE_5.len() - 1)];
                cv.put(x, y, m);
            }
        }
    }
}

/// Pale lichen blotches scattered across a warm sandstone face.
fn apply_lichen_overlay(
    cv: &mut PcCanvas,
    ramp: PcRamp,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    seed: i32,
) {
    let w = x1 - x0 + 1;
    let h = y1 - y0 + 1;
    for k in 0..4i32 {
        let hx = hash2((seed ^ 0x2A).wrapping_add(k * 97), 31 + k * 7);
        let hy = hash2((seed ^ 0x2B).wrapping_add(k * 53), 77 + k * 11);
        let cx = x0 + 3 + (hx * (w - 6).max(1) as f32) as i32;
        let cy = y0 + 3 + (hy * (h - 6).max(1) as f32) as i32;
        let rx = 2 + ((k * 7 + (hx * 10.0) as i32) % 2);
        let ry = 1 + ((k * 3 + (hy * 10.0) as i32) % 2);
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                if dx * dx * ry * ry + dy * dy * rx * rx <= rx * rx * ry * ry {
                    let c = cv.get(cx + dx, cy + dy);
                    if c[3] == 0 {
                        continue;
                    }
                    let idx = pc_ramp_index(ramp, c);
                    if idx >= 2 {
                        let m = PC_LICHEN_4[(idx - 2).min(3) as usize];
                        cv.put(cx + dx, cy + dy, m);
                    }
                }
            }
        }
    }
}

/// Dusty-rose coral polyp tufts tucked on pale coastal limestone.
fn apply_coral_overlay(
    cv: &mut PcCanvas,
    ramp: PcRamp,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    seed: i32,
) {
    let w = x1 - x0 + 1;
    let h = y1 - y0 + 1;
    for k in 0..3i32 {
        let hx = hash2((seed ^ 0x4C).wrapping_add(k * 61), 13 + k * 5);
        let hy = hash2((seed ^ 0x4D).wrapping_add(k * 37), 53 + k * 11);
        let cx = x0 + 4 + (hx * (w - 8).max(1) as f32) as i32;
        let cy = y0 + 4 + (hy * (h - 8).max(1) as f32) as i32;
        for (dx, dy) in [(0i32, 0i32), (1, 0), (0, 1), (-1, 1), (1, 1), (0, -1)] {
            let c = cv.get(cx + dx, cy + dy);
            if c[3] == 0 {
                continue;
            }
            let idx = pc_ramp_index(ramp, c);
            if idx >= 2 {
                let m = PC_CORAL_4[(idx - 1).clamp(0, 3) as usize];
                cv.put(cx + dx, cy + dy, m);
            }
        }
    }
}

/// Tiny pale barnacle flecks on tidal slabs.
fn apply_barnacle_overlay(
    cv: &mut PcCanvas,
    ramp: PcRamp,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    seed: i32,
) {
    let w = x1 - x0 + 1;
    let h = y1 - y0 + 1;
    for k in 0..4i32 {
        let hx = hash2((seed ^ 0x6A).wrapping_add(k * 41), 19 + k * 9);
        let hy = hash2((seed ^ 0x6B).wrapping_add(k * 29), 43 + k * 7);
        let cx = x0 + 3 + (hx * (w - 6).max(1) as f32) as i32;
        let cy = y0 + 3 + (hy * (h - 6).max(1) as f32) as i32;
        for (dx, dy) in [(0i32, 0i32), (1, 0), (0, 1)] {
            let c = cv.get(cx + dx, cy + dy);
            if c[3] == 0 {
                continue;
            }
            let idx = pc_ramp_index(ramp, c);
            if idx >= 2 {
                cv.put(cx + dx, cy + dy, PC_BARNACLE_3[(idx - 2).min(2) as usize]);
            }
        }
    }
}

/// Scatters pack ore chips (copper / silver / gold) onto the rock face.
fn apply_ore_overlay(
    cv: &mut PcCanvas,
    _ramp: PcRamp,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    seed: i32,
) {
    let rocks = pc_rocks_sheet();
    let metal = (seed.unsigned_abs() as usize) % 3;
    let chips: &[PcRect; 2] = match metal {
        0 => &PC_ORE_COPPER,
        1 => &PC_ORE_SILVER,
        _ => &PC_ORE_GOLD,
    };
    let count = if hash2(seed ^ 0x3D, 5) > 0.5 { 2 } else { 1 };
    let w = x1 - x0 + 1;
    let h = y1 - y0 + 1;
    let mut placed = 0i32;
    for attempt in 0..12i32 {
        if placed >= count {
            break;
        }
        let hx = hash2((seed ^ 0x3A).wrapping_add(attempt * 13), 7 + attempt);
        let hy = hash2((seed ^ 0x4B).wrapping_add(attempt * 17), 23 + attempt);
        let rect = chips[((seed.unsigned_abs() as usize) + attempt as usize) % 2];
        let px = x0 + 4 + (hx * (w - 10).max(1) as f32) as i32;
        let py = y0 + 4 + (hy * (h - 10).max(1) as f32) as i32;
        let mut ok = true;
        for j in 0..rect.h {
            for i in 0..rect.w {
                if rocks.get(rect.x + i, rect.y + j)[3] > 0 && cv.get(px + i, py + j)[3] == 0 {
                    ok = false;
                }
            }
        }
        if ok {
            cv.stamp(rocks, rect, px, py, None);
            placed += 1;
        }
    }
}

/// Grows a Pixel Crawler crystal cluster at the front-left base of the rock.
fn apply_crystal_overlay(
    cv: &mut PcCanvas,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    _seed: i32,
) {
    let rocks = pc_rocks_sheet();
    let _ = y0;
    let bx = x0 + ((x1 - x0 + 1) as f32 * 0.32) as i32;
    let by = y1 + 1;
    cv.stamp(rocks, PC_CRYS_SMALL, bx - PC_CRYS_SMALL.w - 2, by - PC_CRYS_SMALL.h + 2, None);
    cv.stamp(rocks, PC_CRYS_MAIN, bx - PC_CRYS_MAIN.w / 2, by - PC_CRYS_MAIN.h + 1, None);
    cv.stamp(rocks, PC_CRYS_MED, bx + PC_CRYS_MAIN.w / 2 + 1, by - PC_CRYS_MED.h + 1, None);
}

// ----------------------------------------------------------------------------
// Layout: pick a pack piece (or cluster of pieces) that fills the footprint
// ----------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct PcPiece {
    sprite: PcSprite,
    ox: i32,
    oy: i32,
}

fn pick_pc_companion(want_w: i32, seed: i32, k: i32) -> PcSprite {
    const CANDS: [PcSprite; 10] = [
        PcSprite::Peb6x4,
        PcSprite::Peb7x5,
        PcSprite::Peb7x6,
        PcSprite::Peb8x6,
        PcSprite::Peb8x7,
        PcSprite::Small10,
        PcSprite::Peb11x9,
        PcSprite::Med14,
        PcSprite::Small15,
        PcSprite::Med16,
    ];
    let want = want_w.clamp(6, 16);
    let jitter = if hash2((seed ^ 0x77).wrapping_add(k * 13), 0x37 + k * 19) > 0.5 { 1 } else { 0 };
    let mut best = CANDS[0];
    let mut best_d = i32::MAX;
    for (i, &s) in CANDS.iter().enumerate() {
        let w = s.size().0;
        if want >= 13 && w < 10 {
            continue;
        }
        if want <= 9 && w > 11 {
            continue;
        }
        let d = (w - want).abs() * 10 + ((i as i32 + jitter) % 3);
        if d < best_d {
            best_d = d;
            best = s;
        }
    }
    best
}

fn pc_rock_pieces(shape: WaterRockShape, tw: i32, seed: i32) -> Vec<PcPiece> {
    let v = (hash2((seed ^ 0x1F3).wrapping_mul(7), 0x37) * 1000.0) as i32;
    let mut pieces: Vec<PcPiece> = Vec::with_capacity(4);
    // Clean paired boulders sitting side by side (two similar-sized pack rocks).
    if shape == WaterRockShape::TwinPair {
        let (a, b, dx, dy) = if tw >= 36 {
            (PcSprite::Med16, PcSprite::Med16, 9, 1)
        } else if tw >= 30 {
            (PcSprite::Med16, PcSprite::Med16, 8, 1)
        } else if tw >= 26 {
            (PcSprite::Med16, PcSprite::Med16, 5, 1)
        } else if tw >= 22 {
            (PcSprite::Med14, PcSprite::Med14, 4, 1)
        } else if tw >= 18 {
            (PcSprite::Med14, PcSprite::Small10, 4, 1)
        } else if tw >= 14 {
            (PcSprite::Peb11x9, PcSprite::Peb8x6, 3, 1)
        } else {
            (PcSprite::Peb7x6, PcSprite::Peb6x4, 3, 1)
        };
        pieces.push(PcPiece { sprite: a, ox: -dx, oy: 0 });
        pieces.push(PcPiece { sprite: b, ox: dx, oy: dy });
        return pieces;
    }
    // Low, wide slab pair from medium pack rocks (clean horizontal stepping-stone silhouette).
    if shape == WaterRockShape::SteppedShelf {
        if tw >= 30 {
            let dx = if tw >= 34 { 9 } else { 7 };
            pieces.push(PcPiece { sprite: PcSprite::Med16, ox: -dx, oy: 0 });
            pieces.push(PcPiece { sprite: PcSprite::Med16, ox: dx, oy: 1 });
        } else if tw >= 23 {
            pieces.push(PcPiece { sprite: PcSprite::Med16, ox: -5, oy: 0 });
            pieces.push(PcPiece { sprite: PcSprite::Med16, ox: 5, oy: 1 });
        } else if tw >= 18 {
            pieces.push(PcPiece { sprite: PcSprite::Med14, ox: -2, oy: 0 });
            pieces.push(PcPiece { sprite: PcSprite::Small10, ox: 6, oy: 1 });
        } else if tw >= 13 {
            let sp = if v % 2 == 0 { PcSprite::Small15 } else { PcSprite::Med14 };
            pieces.push(PcPiece { sprite: sp, ox: 0, oy: 0 });
        } else {
            pieces.push(PcPiece { sprite: PcSprite::Small10, ox: 0, oy: 0 });
        }
        return pieces;
    }
    let tall = matches!(shape, WaterRockShape::TallSpire | WaterRockShape::BasaltTriad);

    if tall && tw >= 27 {
        pieces.push(PcPiece { sprite: PcSprite::Spire, ox: 0, oy: 0 });
    } else if tall && (14..27).contains(&tw) {
        let base = if tw >= 20 { PcSprite::Med14 } else { PcSprite::Small10 };
        let top = if v % 2 == 0 { PcSprite::Med14 } else { PcSprite::Small10 };
        let (_, bh) = base.size();
        let (_, th) = top.size();
        pieces.push(PcPiece { sprite: base, ox: 0, oy: 0 });
        pieces.push(PcPiece {
            sprite: top,
            ox: if v % 3 == 0 { 1 } else { -1 },
            oy: -(bh - th / 2),
        });
    } else if tw >= 23 {
        let sprite = if shape == WaterRockShape::ChunkyBoulder && v % 3 == 0 && tw >= 27 {
            PcSprite::Spire
        } else {
            PcSprite::Chunk
        };
        pieces.push(PcPiece { sprite, ox: 0, oy: 0 });
    } else if tw >= 19 {
        pieces.push(PcPiece { sprite: PcSprite::Med16, ox: 0, oy: 0 });
    } else if tw >= 14 {
        let sprite = match v % 3 {
            0 => PcSprite::Med14,
            1 => PcSprite::Small15,
            _ => PcSprite::Med16,
        };
        pieces.push(PcPiece { sprite, ox: 0, oy: 0 });
    } else {
        let sprite = match v % 4 {
            0 => PcSprite::Small10,
            1 => PcSprite::Peb11x9,
            2 => PcSprite::Peb8x7,
            _ => PcSprite::Peb8x6,
        };
        pieces.push(PcPiece { sprite, ox: 0, oy: 0 });
    }

    let measure = |p: &PcPiece| -> (i32, i32) {
        let (w, _) = p.sprite.size();
        let left = p.ox - w / 2;
        (left, left + w - 1)
    };
    let mut x0 = i32::MAX;
    let mut x1 = i32::MIN;
    for p in &pieces {
        let (l, r) = measure(p);
        x0 = x0.min(l);
        x1 = x1.max(r);
    }
    let max_comp = if tw >= 34 { 2 } else { 1 };
    for k in 0..max_comp {
        let cur_w = x1 - x0 + 1;
        let gap = tw - cur_w;
        if gap < 3 {
            break;
        }
        let comp = pick_pc_companion(gap + 4, seed, k);
        let (cw, ch) = comp.size();
        let right = ((v + k) % 2) == 0;
        let left = if right { x1 - 3 } else { x0 + 4 - cw };
        let ox = left + cw / 2;
        let oy = if ch <= 7 {
            2
        } else if ch <= 11 {
            1
        } else {
            0
        };
        let p = PcPiece { sprite: comp, ox, oy };
        let (l, r) = measure(&p);
        x0 = x0.min(l);
        x1 = x1.max(r);
        pieces.push(p);
    }
    pieces
}

fn compose_water_rock(kind: WaterRockKind, shape: WaterRockShape, tw: i32, seed: i32) -> PcCanvas {
    let (ramp, accent) = water_rock_style(kind);
    let pieces = pc_rock_pieces(shape, tw, seed);
    const AX: i32 = 44;
    const AY: i32 = 62;
    let mut cv = PcCanvas::new(96, 80);
    let rocks = pc_rocks_sheet();
    let mut main_bounds = (AX - 8, AY - 16, AX + 8, AY);
    for (pi, p) in pieces.iter().enumerate() {
        let r = p.sprite.rect();
        let left = AX + p.ox - r.w / 2;
        let top = AY + p.oy - r.h + 1;
        cv.stamp(rocks, r, left, top, Some((PC_RAMP_SRC, ramp)));
        if pi == 0 {
            main_bounds = (left, top, left + r.w - 1, top + r.h - 1);
        }
    }
    let (x0, y0, x1, y1) = main_bounds;
    match accent {
        PcAccent::None => {}
        PcAccent::Moss => apply_moss_overlay(&mut cv, ramp, &PC_MOSS_6, x0, y0, x1, y1, seed, true),
        PcAccent::BogMoss => {
            apply_moss_overlay(&mut cv, ramp, &PC_BOG_MOSS_6, x0, y0, x1, y1, seed, true)
        }
        PcAccent::Algae => apply_algae_overlay(&mut cv, ramp, x0, y0, x1, y1, seed),
        PcAccent::Lichen => apply_lichen_overlay(&mut cv, ramp, x0, y0, x1, y1, seed),
        PcAccent::Coral => apply_coral_overlay(&mut cv, ramp, x0, y0, x1, y1, seed),
        PcAccent::Barnacle => apply_barnacle_overlay(&mut cv, ramp, x0, y0, x1, y1, seed),
        PcAccent::Ore => apply_ore_overlay(&mut cv, ramp, x0, y0, x1, y1, seed),
        PcAccent::Crystal => apply_crystal_overlay(&mut cv, x0, y0, x1, y1, seed),
    }
    cv
}

fn compose_shore_stone(kind: ShoreStoneKind, tw: i32, seed: i32) -> PcCanvas {
    let (ramp, accent) = shore_stone_style(kind);
    let pieces = pc_rock_pieces(WaterRockShape::SteppedShelf, tw, seed);
    const AX: i32 = 36;
    const AY: i32 = 52;
    let mut cv = PcCanvas::new(80, 70);
    let rocks = pc_rocks_sheet();
    let mut main_bounds = (AX - 6, AY - 12, AX + 6, AY);
    for (pi, p) in pieces.iter().enumerate() {
        let r = p.sprite.rect();
        let left = AX + p.ox - r.w / 2;
        let top = AY + p.oy - r.h + 1;
        cv.stamp(rocks, r, left, top, Some((PC_RAMP_SRC, ramp)));
        if pi == 0 {
            main_bounds = (left, top, left + r.w - 1, top + r.h - 1);
        }
    }
    let (x0, y0, x1, y1) = main_bounds;
    match accent {
        PcAccent::Moss => apply_moss_overlay(&mut cv, ramp, &PC_MOSS_6, x0, y0, x1, y1, seed, false),
        PcAccent::Barnacle => apply_barnacle_overlay(&mut cv, ramp, x0, y0, x1, y1, seed),
        PcAccent::Ore => apply_ore_overlay(&mut cv, ramp, x0, y0, x1, y1, seed),
        _ => {}
    }
    cv
}

/// Crop a `PcCanvas` to its opaque bounding box and return `(width, height, bottom_pad, rgba)`.
fn crop_pc_canvas(cv: &PcCanvas, anchor_y: i32) -> (u32, u32, u32, Vec<u8>) {
    let mut x0 = cv.w;
    let mut y0 = cv.h;
    let mut x1 = -1i32;
    let mut y1 = -1i32;
    for y in 0..cv.h {
        for x in 0..cv.w {
            if cv.get(x, y)[3] != 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 < x0 || y1 < y0 {
        return (1, 1, 0, vec![0, 0, 0, 0]);
    }
    let w = (x1 - x0 + 1) as u32;
    let h = (y1 - y0 + 1) as u32;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in y0..=y1 {
        for x in x0..=x1 {
            let c = cv.get(x, y);
            let off = (((y - y0) as u32 * w + (x - x0) as u32) * 4) as usize;
            out[off..off + 4].copy_from_slice(&c);
        }
    }
    let bottom_pad = (y1 - anchor_y).max(0) as u32;
    (w, h, bottom_pad, out)
}

/// Render one deterministic procedural water rock sprite using the project's own
/// `water.rs` Pixel Crawler rock composer. Returns `(width, height, base_offset_y, rgba)`.
pub fn render_water_rock_sprite(
    scene: WaterSceneKind,
    width_px: i32,
    seed: i32,
) -> (u32, u32, u32, Vec<u8>) {
    let kind = pick_water_rock_kind(scene, seed);
    let shape = pick_water_rock_shape(kind, width_px as f32 * 0.5, seed);
    let cv = compose_water_rock(kind, shape, width_px.clamp(12, 44), seed);
    crop_pc_canvas(&cv, 62)
}

/// Render one deterministic procedural shore stone sprite using the project's own
/// `water.rs` stone composer. Returns `(width, height, base_offset_y, rgba)`.
pub fn render_shore_stone_sprite(
    scene: WaterSceneKind,
    width_px: i32,
    seed: i32,
) -> (u32, u32, u32, Vec<u8>) {
    let kind = pick_shore_stone_kind(scene, seed);
    let cv = compose_shore_stone(kind, width_px.clamp(8, 28), seed);
    crop_pc_canvas(&cv, 52)
}

/// Fallback single-pixel rock fill used during the initial terrain tile pass before
/// `paint_water_boulder` stamps the pack sprite: dark outline colour matches the
/// landed rock silhouette so any uncovered footprint pixel reads as grounded base.
fn paint_water_rock_pixel(
    kind: WaterRockKind,
    _fx: f32,
    _fy: f32,
    _nx: f32,
    _ny: f32,
    _seed: i32,
    _wet_edge: bool,
) -> [u8; 4] {
    water_rock_style(kind).0[0]
}

/// Fallback single-pixel shore stone fill used during the initial terrain tile pass
/// before `paint_shore_stone` stamps the pack sprite.
fn paint_shore_stone_pixel(
    kind: ShoreStoneKind,
    _fx: f32,
    _fy: f32,
    _nx: f32,
    _ny: f32,
    _seed: i32,
) -> [u8; 4] {
    shore_stone_style(kind).0[0]
}

/// Painted pixels of one rock sprite in view space (`x`,`y` = top-left of the opaque
/// bounds), collected during scene baking so the world-FX relief pass can put the real
/// sprite shape (not just the collision ellipse) into the live height field.
struct RockStamp {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    mask: Vec<bool>,
}

impl WaterSim {
    /// Stamps a pixel belonging to a water rock silhouette.
    /// Pixels over `TileKind::Water` switch to `TileKind::LilyPad` (keeping `view_solid = false`)
    /// so `water_pixel.wesl` draws the pack sprite crisp above the animated water without
    /// altering collision, flow deflection, or surf-smash geometry.
    /// Overhang pixels over land and cliff tiles (`CliffWall`, `CliffTop`, `Waterfall`) paint
    /// the full sprite silhouette in front of the backdrop while leaving the tile kinds
    /// untouched, so rock sprites sitting against cliffs or the waterfall edge are never cut.
    #[inline]
    fn put_boulder_px(&mut self, x: i32, y: i32, col: [u8; 4], allow_overhang: bool) -> bool {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        if x < 0 || y < 0 || x >= vw || y >= vh {
            return false;
        }
        let idx = self.vidx(x as usize, y as usize);
        let k = self.view_kinds[idx];
        match k {
            TileKind::Rock => {
                self.terrain_rgba[idx] = col;
                true
            }
            TileKind::Water if allow_overhang => {
                // Keep the Cenote waterfall plunge gully strictly open `TileKind::Water`.
                if self.scene_kind == WaterSceneKind::Cenote
                    && (y == 57 || y == 58 || y == 59 || y == 60 || y == 61)
                    && (x as f32 - WATERFALL_X).abs() <= 16.5
                {
                    return false;
                }
                self.view_kinds[idx] = TileKind::LilyPad;
                self.terrain_rgba[idx] = col;
                true
            }
            TileKind::Grass
            | TileKind::DrySand
            | TileKind::WetSand
            | TileKind::LilyPad
            | TileKind::FlatShoreStone
            | TileKind::CliffWall
            | TileKind::CliffTop
            | TileKind::Waterfall
                if allow_overhang =>
            {
                self.terrain_rgba[idx] = col;
                true
            }
            _ => false,
        }
    }

    /// Paints a Pixel Crawler boulder from the embedded pack sheets, composed
    /// and palette-remapped to fit the exact footprint ellipse (`rx`, `ry`).
    fn paint_water_boulder(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        kind: WaterRockKind,
        seed: i32,
    ) -> Option<RockStamp> {
        let tw = (rx * 2.0).round() as i32;
        let shape = pick_water_rock_shape(kind, rx, seed);
        let cv = compose_water_rock(kind, shape, tw, seed);
        let Some((x0, y0, x1, y1)) = cv.bounds() else { return None };
        let w = x1 - x0 + 1;
        let left = cx.round() as i32 - w / 2 - x0;
        let base_y = (cy + ry * 0.90).round() as i32;
        let top = base_y - y1;
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;

        // Fill the footprint ellipse's Rock pixels with the outline colour so any
        // uncovered corner pixel merges with the pack sprite's contour.
        let (ramp, _) = water_rock_style(kind);
        let fx0 = (cx - rx - 2.0).floor() as i32;
        let fx1 = (cx + rx + 2.0).ceil() as i32;
        let fy0 = (cy - ry - 2.0).floor() as i32;
        let fy1 = (cy + ry * 0.95).ceil() as i32;
        for y in fy0..=fy1 {
            for x in fx0..=fx1 {
                if x < 0 || y < 0 || x >= vw || y >= vh {
                    continue;
                }
                let idx = self.vidx(x as usize, y as usize);
                if self.view_kinds[idx] == TileKind::Rock {
                    self.terrain_rgba[idx] = ramp[0];
                }
            }
        }

        let spr_w = x1 - x0 + 1;
        let spr_h = y1 - y0 + 1;
        let mut mask = vec![false; (spr_w * spr_h) as usize];
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = cv.get(x, y);
                if c[3] == 0 {
                    continue;
                }
                if self.put_boulder_px(left + x, top + y, c, true) {
                    mask[((y - y0) * spr_w + (x - x0)) as usize] = true;
                }
            }
        }
        Some(RockStamp {
            x: left + x0,
            y: top + y0,
            w: spr_w,
            h: spr_h,
            mask,
        })
    }

    /// Bakes each painted rock sprite's silhouette into `world_rgba` as raised
    /// `WORLD_KIND_ROCK` terrain. The world-FX shader marches this height field toward the
    /// live sun/moon every frame, so rock cast shadows, contact AO and sun/sky fill shading
    /// follow the real-time sky (time of day, clouds and night) instead of a baked angle.
    fn bake_boulder_world_relief(&mut self, stamps: &[RockStamp]) {
        if stamps.is_empty() {
            return;
        }
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        for st in stamps {
            // Per-column bottom of the painted silhouette: height rises from the rock's own
            // contact line, so tall spires become tall casters and flat slabs stay low.
            let mut col_base = vec![-1i32; st.w.max(0) as usize];
            for xx in 0..st.w {
                for yy in (0..st.h).rev() {
                    if st.mask[(yy * st.w + xx) as usize] {
                        col_base[xx as usize] = yy;
                        break;
                    }
                }
            }
            for yy in 0..st.h {
                for xx in 0..st.w {
                    if !st.mask[(yy * st.w + xx) as usize] {
                        continue;
                    }
                    let base = col_base[xx as usize];
                    if base < 0 {
                        continue;
                    }
                    let tx = st.x + xx;
                    let ty = st.y + yy;
                    if tx < 0 || ty < 0 || tx >= vw || ty >= vh {
                        continue;
                    }
                    let idx = (ty as usize) * self.view_w + tx as usize;
                    // Open water tiles stay flat ground: the water shader draws the surface
                    // (painted overhang pixels already became LilyPad before this pass).
                    if self.view_kinds[idx] == TileKind::Water {
                        continue;
                    }
                    let h_px = ((base - yy) as f32 * 0.62).clamp(0.0, 18.0);
                    self.world_rgba[idx] = [
                        h_px.round().clamp(0.0, 255.0) as u8,
                        (0.30_f32 * 255.0).round() as u8,
                        WORLD_KIND_ROCK,
                        255,
                    ];
                }
            }
        }
    }

    /// Paints a Pixel Crawler flat stepping stone / bankside slab from the pack sheets.
    fn paint_shore_stone(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        kind: ShoreStoneKind,
        seed: i32,
    ) -> Option<RockStamp> {
        let tw = (rx * 2.0).round() as i32;
        let cv = compose_shore_stone(kind, tw, seed);
        let Some((x0, y0, x1, y1)) = cv.bounds() else { return None };
        let w = x1 - x0 + 1;
        let left = cx.round() as i32 - w / 2 - x0;
        let base_y = (cy + ry * 0.86).round() as i32;
        let top = base_y - y1;
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        let spr_w = x1 - x0 + 1;
        let spr_h = y1 - y0 + 1;
        let mut mask = vec![false; (spr_w * spr_h) as usize];
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = cv.get(x, y);
                if c[3] == 0 {
                    continue;
                }
                let wx = left + x;
                let wy = top + y;
                if wx < 1 || wy < 1 || wx >= vw - 1 || wy >= vh - 1 {
                    continue;
                }
                let idx = self.vidx(wx as usize, wy as usize);
                if matches!(
                    self.view_kinds[idx],
                    TileKind::FlatShoreStone | TileKind::WetSand | TileKind::DrySand | TileKind::Grass
                ) {
                    self.terrain_rgba[idx] = c;
                    mask[((y - y0) * spr_w + (x - x0)) as usize] = true;
                }
            }
        }
        Some(RockStamp {
            x: left + x0,
            y: top + y0,
            w: spr_w,
            h: spr_h,
            mask,
        })
    }

    /// Procedurally scatters tiny crisp Pixel Crawler pebbles & pebble pairs along damp
    /// `WetSand`/`DrySand` margins (exact pack sprites, palette-tinted per scene).
    fn paint_procedural_shore_cobbles(&mut self, scene: WaterSceneKind, seed: i32, prob: f32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        let cw = 20i32;
        let ch = 16i32;
        let nx = (vw + cw - 1) / cw;
        let ny = (vh + ch - 1) / ch;
        let rocks = pc_rocks_sheet();
        for cy in 0..ny {
            for cx in 0..nx {
                let cs = seed + 5107 + cx * 31 + cy * 73;
                if hash2(cs, 1) > prob {
                    continue;
                }
                let bx = cx * cw + 3 + (hash2(cs, 2) * (cw - 6).max(1) as f32) as i32;
                let by = cy * ch + 3 + (hash2(cs, 3) * (ch - 6).max(1) as f32) as i32;
                if bx < 4 || by < 4 || bx >= vw - 4 || by >= vh - 4 {
                    continue;
                }
                let k = self.view_kinds[self.vidx(bx as usize, by as usize)];
                if !matches!(k, TileKind::WetSand | TileKind::DrySand) {
                    continue;
                }
                let stone_kind = pick_shore_stone_kind(scene, cs);
                let (ramp, accent) = shore_stone_style(stone_kind);
                let count = 1 + (hash2(cs, 4) * 2.4) as i32;
                for m in 0..count {
                    let ms = cs + m * 17;
                    let sx = bx + ((hash2(ms, 5) - 0.5) * 9.0).round() as i32;
                    let sy = by + ((hash2(ms, 6) - 0.5) * 5.0).round() as i32;
                    let rx = 1.9 + hash2(ms, 7) * 2.2;
                    let sprite = if rx < 2.5 {
                        if hash2(ms, 9) > 0.5 { PcSprite::Peb6x4 } else { PcSprite::Peb7x5 }
                    } else if rx < 3.4 {
                        if hash2(ms, 9) > 0.5 { PcSprite::Peb7x6 } else { PcSprite::Peb8x6 }
                    } else if rx < 4.2 {
                        if hash2(ms, 9) > 0.5 { PcSprite::Peb8x7 } else { PcSprite::Peb11x9 }
                    } else {
                        PcSprite::Small10
                    };
                    let r = sprite.rect();
                    let mut pc = PcCanvas::new(r.w + 8, r.h + 8);
                    let lx = 4;
                    let ly = 4;
                    pc.stamp(rocks, r, lx, ly, Some((PC_RAMP_SRC, ramp)));
                    let (x0, y0, x1, y1) = (lx, ly, lx + r.w - 1, ly + r.h - 1);
                    match accent {
                        PcAccent::Moss => {
                            apply_moss_overlay(&mut pc, ramp, &PC_MOSS_6, x0, y0, x1, y1, ms, false);
                        }
                        PcAccent::Coral => apply_coral_overlay(&mut pc, ramp, x0, y0, x1, y1, ms),
                        PcAccent::Barnacle => {
                            apply_barnacle_overlay(&mut pc, ramp, x0, y0, x1, y1, ms);
                        }
                        PcAccent::Ore => apply_ore_overlay(&mut pc, ramp, x0, y0, x1, y1, ms),
                        _ => {}
                    }
                    let left = sx - r.w / 2 - lx;
                    let top = sy - r.h / 2 - ly;
                    let mut ok = true;
                    'chk: for j in 0..pc.h {
                        for i in 0..pc.w {
                            if pc.px[(j * pc.w + i) as usize][3] == 0 {
                                continue;
                            }
                            let wx = left + i;
                            let wy = top + j;
                            if wx < 1 || wy < 1 || wx >= vw - 1 || wy >= vh - 1 {
                                ok = false;
                                break 'chk;
                            }
                            if !matches!(
                                self.view_kinds[self.vidx(wx as usize, wy as usize)],
                                TileKind::WetSand | TileKind::DrySand
                            ) {
                                ok = false;
                                break 'chk;
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    for j in 0..pc.h {
                        for i in 0..pc.w {
                            let c = pc.px[(j * pc.w + i) as usize];
                            if c[3] == 0 {
                                continue;
                            }
                            let wx = left + i;
                            let wy = top + j;
                            let idx = self.vidx(wx as usize, wy as usize);
                            self.terrain_rgba[idx] = c;
                        }
                    }
                }
            }
        }
    }
}

const RIVER_BED: BedPalette = BedPalette {
            sand_hi: [242, 216, 156, 255],
            sand_mid: [212, 182, 124, 255],
            sand_lo: [174, 144, 98, 255],
            sand_deep: [136, 112, 80, 255],
            pebbles: [
                BedStoneTone { hi: [184, 204, 206, 255], mid: [138, 164, 172, 255], lo: [86, 114, 126, 255] },
                BedStoneTone { hi: [232, 204, 164, 255], mid: [194, 164, 124, 255], lo: [142, 114, 86, 255] },
                BedStoneTone { hi: [136, 154, 162, 255], mid: [98, 118, 132, 255], lo: [58, 76, 92, 255] },
                BedStoneTone { hi: [162, 194, 140, 255], mid: [112, 152, 108, 255], lo: [68, 106, 84, 255] },
            ],
            stone_hi: [208, 216, 206, 255],
            stone_mid: [158, 174, 176, 255],
            stone_lo: [102, 124, 138, 255],
            stone_deep: [62, 84, 100, 255],
            stone_moss: [122, 164, 112, 255],
            weed_hi: [126, 198, 144, 255],
            weed_mid: [68, 154, 114, 255],
            weed_lo: [36, 108, 90, 255],
            leaf_hi: [224, 168, 88, 255],
            leaf_lo: [158, 104, 56, 255],
            shell_cols: [[250, 244, 228, 255], [234, 182, 118, 255], [248, 194, 186, 255]],
};

const POND_BED: BedPalette = BedPalette {
            sand_hi: [232, 214, 162, 255],
            sand_mid: [202, 182, 132, 255],
            sand_lo: [166, 148, 106, 255],
            sand_deep: [130, 118, 88, 255],
            pebbles: [
                BedStoneTone { hi: [186, 206, 198, 255], mid: [140, 166, 166, 255], lo: [88, 116, 122, 255] },
                BedStoneTone { hi: [230, 204, 166, 255], mid: [192, 164, 124, 255], lo: [140, 114, 86, 255] },
                BedStoneTone { hi: [128, 148, 150, 255], mid: [92, 114, 120, 255], lo: [56, 76, 86, 255] },
                BedStoneTone { hi: [156, 190, 136, 255], mid: [108, 148, 104, 255], lo: [66, 102, 80, 255] },
            ],
            stone_hi: [204, 218, 206, 255],
            stone_mid: [150, 170, 168, 255],
            stone_lo: [96, 122, 128, 255],
            stone_deep: [58, 84, 94, 255],
            stone_moss: [116, 164, 108, 255],
            weed_hi: [130, 202, 148, 255],
            weed_mid: [72, 158, 118, 255],
            weed_lo: [38, 110, 92, 255],
            leaf_hi: [232, 164, 84, 255],
            leaf_lo: [196, 118, 62, 255],
            shell_cols: [[250, 244, 228, 255], [248, 194, 186, 255], [234, 182, 118, 255]],
};

const BEACH_BED: BedPalette = BedPalette {
            sand_hi: [250, 224, 160, 255],
            sand_mid: [228, 194, 130, 255],
            sand_lo: [192, 156, 102, 255],
            sand_deep: [156, 124, 84, 255],
            pebbles: [
                BedStoneTone { hi: [238, 208, 168, 255], mid: [200, 166, 126, 255], lo: [148, 116, 84, 255] },
                BedStoneTone { hi: [190, 206, 208, 255], mid: [144, 166, 170, 255], lo: [94, 116, 124, 255] },
                BedStoneTone { hi: [252, 246, 232, 255], mid: [230, 220, 200, 255], lo: [184, 174, 158, 255] },
                BedStoneTone { hi: [250, 192, 178, 255], mid: [228, 150, 136, 255], lo: [174, 102, 96, 255] },
            ],
            stone_hi: [174, 188, 192, 255],
            stone_mid: [126, 144, 152, 255],
            stone_lo: [80, 98, 112, 255],
            stone_deep: [48, 64, 82, 255],
            stone_moss: [106, 150, 114, 255],
            weed_hi: [112, 192, 134, 255],
            weed_mid: [60, 144, 108, 255],
            weed_lo: [30, 100, 86, 255],
            leaf_hi: [196, 162, 114, 255],
            leaf_lo: [148, 116, 82, 255],
            shell_cols: [[250, 244, 228, 255], [248, 194, 186, 255], [234, 182, 118, 255]],
};

const CENOTE_BED: BedPalette = BedPalette {
            sand_hi: [230, 214, 170, 255],
            sand_mid: [198, 184, 140, 255],
            sand_lo: [160, 148, 112, 255],
            sand_deep: [126, 118, 92, 255],
            pebbles: [
                BedStoneTone { hi: [216, 226, 216, 255], mid: [170, 186, 182, 255], lo: [116, 138, 142, 255] },
                BedStoneTone { hi: [182, 206, 212, 255], mid: [138, 166, 180, 255], lo: [88, 116, 134, 255] },
                BedStoneTone { hi: [230, 206, 170, 255], mid: [190, 162, 128, 255], lo: [138, 114, 90, 255] },
                BedStoneTone { hi: [162, 196, 144, 255], mid: [114, 154, 112, 255], lo: [70, 108, 86, 255] },
            ],
            stone_hi: [208, 220, 212, 255],
            stone_mid: [158, 176, 178, 255],
            stone_lo: [102, 126, 136, 255],
            stone_deep: [64, 88, 102, 255],
            stone_moss: [124, 170, 114, 255],
            weed_hi: [130, 204, 152, 255],
            weed_mid: [72, 160, 120, 255],
            weed_lo: [40, 112, 94, 255],
            leaf_hi: [224, 170, 96, 255],
            leaf_lo: [156, 108, 62, 255],
            shell_cols: [[250, 244, 228, 255], [248, 194, 186, 255], [234, 182, 118, 255]],
};

const SWAMP_BED: BedPalette = BedPalette {
            sand_hi: SWAMP_BED_SILT_HI,
            sand_mid: SWAMP_BED_SILT_MID,
            sand_lo: SWAMP_BED_MUD,
            sand_deep: SWAMP_BED_DEEP,
            pebbles: [
                BedStoneTone { hi: [206, 196, 150, 255], mid: [150, 142, 106, 255], lo: [92, 90, 72, 255] },
                BedStoneTone { hi: [120, 120, 96, 255], mid: [88, 90, 74, 255], lo: [56, 60, 50, 255] },
                BedStoneTone { hi: [162, 162, 112, 255], mid: [118, 122, 84, 255], lo: [76, 82, 58, 255] },
                BedStoneTone { hi: [156, 124, 88, 255], mid: [112, 86, 62, 255], lo: [72, 54, 42, 255] },
            ],
            stone_hi: [176, 176, 144, 255],
            stone_mid: [128, 132, 106, 255],
            stone_lo: [84, 90, 72, 255],
            stone_deep: [52, 58, 46, 255],
            stone_moss: [110, 132, 82, 255],
            weed_hi: [108, 148, 92, 255],
            weed_mid: [68, 106, 70, 255],
            weed_lo: [40, 68, 52, 255],
            leaf_hi: [150, 120, 78, 255],
            leaf_lo: [96, 76, 52, 255],
            shell_cols: [[196, 186, 148, 255], [150, 140, 108, 255], [120, 120, 96, 255]],
};

fn bed_palette(style: BedStyle) -> &'static BedPalette {
    match style {
        BedStyle::River => &RIVER_BED,
        BedStyle::Pond => &POND_BED,
        BedStyle::Beach => &BEACH_BED,
        BedStyle::Cenote => &CENOTE_BED,
        BedStyle::Swamp => &SWAMP_BED,
    }
}

/// Bed ripple phase: flow-aligned ridges on the river, shore-parallel ripples on the
/// beach, depth-contour rings in the still basins and broad silt waves in the swamp.
fn bed_sand_ripple(fx: f32, fy: f32, depth: f32, style: BedStyle, patch: f32) -> f32 {
    match style {
        BedStyle::River => {
            let cy = river_center_y(fx);
            let slope = river_center_slope(fx);
            let cross = (fy - cy) / (1.0 + slope * slope).sqrt();
            (cross * 0.58 + (fx * 0.055).sin() * 1.4 + (fx * 0.13 + cross * 0.12).sin() * 0.35).sin()
        }
        BedStyle::Beach => {
            let off = fy - beach_shore_y(fx);
            (off * 0.50 + (fx * 0.045).sin() * 1.5 + (fx * 0.12).cos() * 0.35).sin()
        }
        BedStyle::Pond | BedStyle::Cenote => {
            (depth * 92.0 + ((fx - 240.0) * 0.03).sin() * 0.9 + (fy * 0.05).cos() * 0.5 + patch * 1.6).sin()
        }
        BedStyle::Swamp => (depth * 68.0 + patch * 2.6).sin() * 0.75,
    }
}

#[inline]
fn bed_tone(
    ripple: f32,
    patch: f32,
    fine: f32,
    depth: f32,
    p: &BedPalette,
) -> [u8; 4] {
    if depth > 0.62 {
        return p.sand_deep;
    }
    if ripple > 0.86 && fine > 0.42 {
        return p.sand_hi;
    }
    if ripple > 0.46 || patch > 0.67 {
        return p.sand_hi;
    }
    if ripple < -0.46 || patch < 0.27 {
        return p.sand_lo;
    }
    p.sand_mid
}

#[derive(Clone, Copy)]
struct BedStoneLayer {
    cell_w: f32,
    cell_h: f32,
    max_rx: f32,
    max_ry: f32,
    min_rx: f32,
    prob: f32,
    salt: i32,
}

/// Three pixel-art stone scales: worn slabs, cobbles and small pebbles. Centers are kept
/// inside their cell so each stone fits without sampling neighbouring cells, and every
/// stone is lit from the top-left with a crisp highlight / body / shade triad.
const BED_STONE_LAYERS: [BedStoneLayer; 3] = [
    BedStoneLayer { cell_w: 48.0, cell_h: 30.0, max_rx: 13.0, max_ry: 7.0, min_rx: 5.5, prob: 1.0, salt: 13 },
    BedStoneLayer { cell_w: 23.0, cell_h: 14.0, max_rx: 5.6, max_ry: 3.2, min_rx: 2.2, prob: 1.0, salt: 29 },
    BedStoneLayer { cell_w: 11.0, cell_h: 7.0, max_rx: 2.4, max_ry: 1.5, min_rx: 1.1, prob: 1.0, salt: 53 },
];

fn bed_stone_prob(style: BedStyle, layer: usize) -> f32 {
    match (style, layer) {
        (BedStyle::River, 0) => 0.30,
        (BedStyle::River, 1) => 0.42,
        (BedStyle::River, _) => 0.42,
        (BedStyle::Pond, 0) => 0.22,
        (BedStyle::Pond, 1) => 0.40,
        (BedStyle::Pond, _) => 0.38,
        (BedStyle::Beach, 0) => 0.12,
        (BedStyle::Beach, 1) => 0.30,
        (BedStyle::Beach, _) => 0.46,
        (BedStyle::Cenote, 0) => 0.34,
        (BedStyle::Cenote, 1) => 0.42,
        (BedStyle::Cenote, _) => 0.40,
        (BedStyle::Swamp, 0) => 0.14,
        (BedStyle::Swamp, 1) => 0.26,
        (BedStyle::Swamp, _) => 0.30,
    }
}

fn bed_stone_at(fx: f32, fy: f32, style: BedStyle, p: &BedPalette) -> Option<[u8; 4]> {
    for (li, layer) in BED_STONE_LAYERS.iter().enumerate() {
        let prob = layer.prob * bed_stone_prob(style, li);
        let cx = (fx / layer.cell_w).floor() as i32;
        let cy = (fy / layer.cell_h).floor() as i32;
        let s = layer.salt;
        let gate = hash2(cx * 3 + li as i32 * 17 + s, cy * 5 - s * 3);
        if gate > prob {
            continue;
        }
        let mx = layer.max_rx + 1.0;
        let my = layer.max_ry + 1.0;
        let span_x = (layer.cell_w - 2.0 * mx).max(1.0);
        let span_y = (layer.cell_h - 2.0 * my).max(1.0);
        let x0 = cx as f32 * layer.cell_w;
        let y0 = cy as f32 * layer.cell_h;
        let center_x = x0 + mx + span_x * hash2(cx + 7 + s, cy + 13 - s);
        let center_y = y0 + my + span_y * hash2(cx - 11 - s, cy + 5 + s);
        let rx = layer.min_rx + (layer.max_rx - layer.min_rx) * hash2(cx + 19 + s, cy - 23 + s);
        let ry = (rx * (0.52 + 0.20 * hash2(cx - 31 + s, cy - 37 - s))).min(layer.max_ry);
        let dx = (fx - center_x) / rx;
        let dy = (fy - center_y) / ry;
        let u2 = dx * dx;
        let v2 = dy * dy;
        // Pebbles are crisp ellipses; worn slabs blend in a squarer superellipse (no powf).
        let d_ellipse = (u2 + v2).sqrt();
        let d = if li == 0 {
            0.55 * d_ellipse + 0.45 * (u2 * u2 + v2 * v2).sqrt().sqrt()
        } else {
            d_ellipse
        };
        if d > 1.0 {
            continue;
        }
        if li == 0 {
            // Worn slab / sunken boulder with a mossy top on some stones.
            let mossy = style != BedStyle::Beach && hash2(cx + 61 + s, cy - 67 - s) > 0.52;
            let lit = (-dx - dy) > 0.35;
            let dark = (dx + dy) > 0.30;
            if mossy && dy < -0.12 && dx < 0.55 && d < 0.88 {
                return Some(p.stone_moss);
            }
            if d > 0.80 && dark {
                return Some(p.stone_deep);
            }
            if lit {
                return Some(p.stone_hi);
            }
            if dark {
                return Some(p.stone_lo);
            }
            return Some(p.stone_mid);
        }
        let vi = ((hash2(cx + li as i32 * 23 - s, cy - li as i32 * 29 + s) * 3.999) as usize).min(3);
        let tone = p.pebbles[vi];
        if d > 0.84 && (dx + dy) > 0.30 {
            return Some(tone.lo);
        }
        if (-dx - dy) > 0.30 {
            return Some(tone.hi);
        }
        if (dx + dy) > 0.32 {
            return Some(tone.lo);
        }
        return Some(tone.mid);
    }
    None
}

/// Paints one underwater bed pixel (sand ripples + pebbles / slabs) for `style`.
fn paint_bed_pixel(fx: f32, fy: f32, depth: f32, style: BedStyle) -> [u8; 4] {
    let p = bed_palette(style);
    // The shader fully dissolves the bed into the depth bands past this depth, so the deep
    // channel needs no per-pixel pebble / ripple work at bake time.
    if depth >= 0.47 {
        return p.sand_deep;
    }
    if let Some(c) = bed_stone_at(fx, fy, style, p) {
        return c;
    }
    let patch = value_noise2(fx * 0.037 + 4.3, fy * 0.037 - 1.7);
    let fine = value_noise2(fx * 0.17 - 2.2, fy * 0.17 + 5.1);
    let ripple = bed_sand_ripple(fx, fy, depth, style, patch) + (fine - 0.5) * 0.30;
    bed_tone(ripple, patch, fine, depth, p)
}

/// Returns the view index when `(ix, iy)` is a shallow-to-mid Water pixel that the shader
/// actually reveals as bed (so stamped plants / shells only land where they can be seen).
fn bed_water_idx(sim: &WaterSim, ix: i32, iy: i32) -> Option<usize> {
    if ix < 0 || iy < 0 || ix as usize >= sim.view_w || iy as usize >= sim.view_h {
        return None;
    }
    let idx = iy as usize * sim.view_w + ix as usize;
    if sim.view_kinds[idx] == TileKind::Water && (0.05..0.46).contains(&sim.view_depth[idx]) {
        Some(idx)
    } else {
        None
    }
}
const COCONUT_COL: [u8; 4] = [110, 74, 46, 255];

// ============================================================================
// BEVY PLUGIN & RESOURCES
// ============================================================================

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "water_pixel.wesl");

        app.add_plugins(Material2dPlugin::<WaterPixelMaterial>::default())
            .insert_resource(Time::<Fixed>::from_hz(SIM_FIXED_HZ))
            .init_resource::<StartupScene>()
            .init_resource::<WaterConfig>()
            .init_resource::<WaterScaleState>()
            .init_resource::<CharReflectionUniform>()
            .init_resource::<WaterParticleQueue>()
            .init_resource::<FishStartleQueue>()
            .add_systems(Startup, setup_water_scene)
            .add_systems(
                FixedUpdate,
                (emit_ambient_and_waterfall_ripples, step_water_physics).chain(),
            )
            .add_systems(
                Update,
                (
                    handle_water_hotkeys,
                    update_integer_pixel_scale,
                    handle_pointer_water_input,
                    sync_water_shader_and_textures,
                )
                    .chain(),
            );
    }
}

/// Marker component for the world-space water & terrain canvas mesh.
#[derive(Component)]
pub struct WaterCanvasSprite;

/// One splash burst queued for `WaterParticlesPlugin`.
#[derive(Clone, Copy, Debug)]
pub struct SplashBurstEvent {
    /// Position in `VIEW_WIDTH × VIEW_HEIGHT` (`480×270`) coordinates.
    pub view_x: f32,
    pub view_y: f32,
    pub count: usize,
    pub speed: f32,
    pub ring_scale: f32,
}

/// One synchronized wave-to-boulder crash event queued for `WaterParticlesPlugin`.
#[derive(Clone, Copy, Debug)]
pub struct RockSmashEvent {
    pub bx: f32,
    pub by: f32,
    pub brx: f32,
    pub bry: f32,
    pub strength: f32,
}

/// Shared queue of splash bursts emitted by pointer clicks, footsteps, jumps, waterfall, and rock smashes.
#[derive(Resource, Default)]
pub struct WaterParticleQueue {
    pub bursts: Vec<SplashBurstEvent>,
    pub rock_smashes: Vec<RockSmashEvent>,
}

/// Shared queue of water disturbances that startle nearby schooling fish `(view_x, view_y, radius)`.
#[derive(Resource, Default)]
pub struct FishStartleQueue {
    pub events: Vec<(f32, f32, f32)>,
}

/// Uniforms shared between Rust and `src/water_pixel.wesl`.
#[derive(ShaderType, Clone, Copy, Debug)]
pub struct WaterUniforms {
    pub time_and_params: Vec4,
    pub visual_params: Vec4,
    pub ambient_and_grid: Vec4,
    pub cenote_bounds: Vec4,
    pub waterfall: Vec4,
    pub char_info: Vec4,
    pub char_anim: Vec4,
    pub sun_info: Vec4,
    // (scene_mode: 0=Cenote 1=River 2=Beach 3=Pond, flow_uv_speed, flow_phase_freq, unused)
    pub flow_params: Vec4,
    // (sky_reflection_enabled, reflection_strength, wave_normal_tilt, perspective_strength)
    pub sky_params: Vec4,
    // (1.0, 0.0, world_fx_active, unused) — xy kept as identity sky sample rotation; z gates dynamic shadows.
    pub sky_rot: Vec4,
    // (day_factor, twilight_factor, night_factor, cloud_coverage)
    pub sky_mood: Vec4,
    // (wind_x, wind_z, cloud_time_secs, moon_visibility)
    pub sky_wind: Vec4,
    // (world_origin_x, world_origin_y, unused, unused) — view top-left in world screen px;
    // world-anchored surface patterns add this so they stay fixed in the world while the
    // camera scrolls. Zero in the fixed scenes.
    pub world_origin: Vec4,
}

/// Custom Bevy `Material2d` executing strict integer-snapped crisp pixel-art water shading.
#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WaterPixelMaterial {
    #[uniform(0)]
    pub uniforms: WaterUniforms,
    #[texture(1)]
    #[sampler(2)]
    pub scene_tex: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub meta_tex: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub sim_tex: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    pub flow_tex: Handle<Image>,
    /// Dynamic equirect sky texture rendered every frame by `crate::sky_pass` (sun, moon,
    /// stars, volumetric 3D clouds). Sampled through `sky_uv(dir)` in `water_pixel.wesl`.
    #[texture(9)]
    #[sampler(10)]
    pub sky_tex: Handle<Image>,
    /// Legacy 6-cell pixel-cloud atlas (`assets/clouds/cloud_atlas.png`), kept embedded and
    /// bound for compatibility; the live sky now draws procedural atmospheric cumulus in
    /// `sky_pass.wesl` and mirrors it in `water_pixel.wesl`.
    #[texture(11)]
    #[sampler(12)]
    pub cloud_tex: Handle<Image>,
    /// When true the material alpha-blends: solid land pixels are output transparent so
    /// terrain sprites underneath show through (used by the open-world smooth-terrain
    /// water overlay). The fixed 480×270 scenes keep this false (opaque full canvas).
    pub blend: bool,
}

impl Material2d for WaterPixelMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("water_pixel.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        if self.blend {
            AlphaMode2d::Blend
        } else {
            AlphaMode2d::Opaque
        }
    }
}

/// Registers the embedded `water_pixel.wesl` shader asset for apps that add
/// `Material2dPlugin::<WaterPixelMaterial>` without the full `WaterPlugin` (for example the
/// smooth-terrain showcase's open-world water overlay).
pub fn register_embedded_water_shader(app: &mut App) {
    embedded_asset!(app, "water_pixel.wesl");
}

/// Runtime copy of the tuning constants so values can be toggled dynamically.
#[derive(Resource, Clone)]
pub struct WaterConfig {
    pub perspective_y_scale: f32,
    pub wave_speed: f32,
    pub shallow_speed_factor: f32,
    pub damping: f32,
    pub boundary_reflectivity: f32,
    pub ambient_enabled: bool,
    pub ambient_interval_secs: f32,
    pub ambient_swell_amplitude: f32,
    pub caustics_enabled: bool,
    pub caustics_strength: f32,
    pub bayer_dither_enabled: bool,
    pub lock_integer_scaling: bool,
    #[allow(dead_code)]
    pub wave_depth_influence: f32,
    pub wave_slope_light_strength: f32,
    pub shore_foam_depth: f32,
    pub crest_foam_threshold: f32,
    pub sparkle_threshold: f32,
}

impl Default for WaterConfig {
    fn default() -> Self {
        Self {
            perspective_y_scale: PERSPECTIVE_Y_SCALE,
            wave_speed: WAVE_SPEED,
            shallow_speed_factor: SHALLOW_SPEED_FACTOR,
            damping: DAMPING,
            boundary_reflectivity: BOUNDARY_REFLECTIVITY,
            ambient_enabled: AMBIENT_ENABLED_DEFAULT,
            ambient_interval_secs: AMBIENT_DROP_INTERVAL_SECS,
            ambient_swell_amplitude: AMBIENT_SWELL_AMPLITUDE,
            caustics_enabled: CAUSTICS_ENABLED_DEFAULT,
            caustics_strength: CAUSTICS_STRENGTH,
            bayer_dither_enabled: BAYER_DITHER_ENABLED_DEFAULT,
            lock_integer_scaling: LOCK_INTEGER_SCALING,
            wave_depth_influence: WAVE_DEPTH_INFLUENCE,
            wave_slope_light_strength: WAVE_SLOPE_LIGHT_STRENGTH,
            shore_foam_depth: SHORE_FOAM_DEPTH,
            crest_foam_threshold: CREST_FOAM_THRESHOLD,
            sparkle_threshold: SPARKLE_PEAK_THRESHOLD,
        }
    }
}

/// Live character reflection parameters written by `PlayerPlugin` and consumed by the shader.
#[derive(Resource, Clone, Copy, Debug)]
pub struct CharReflectionUniform {
    pub view_x: f32,
    pub view_y: f32,
    pub wading: bool,
    pub wade_depth: f32,
    pub facing: f32,
    pub bob_px: f32,
    pub walk_phase: f32,
    pub jump_height: f32,
}

impl Default for CharReflectionUniform {
    fn default() -> Self {
        Self {
            view_x: PLAYER_START_X,
            view_y: PLAYER_START_Y,
            wading: false,
            wade_depth: 0.0,
            facing: 3.0,
            bob_px: 0.0,
            walk_phase: 0.0,
            jump_height: 0.0,
        }
    }
}

/// Tracks active integer pixel scaling for razor-sharp pixel presentation.
#[derive(Resource)]
pub struct WaterScaleState {
    pub manual_scale: Option<u32>,
    pub active_scale: u32,
}

impl Default for WaterScaleState {
    fn default() -> Self {
        Self {
            manual_scale: None,
            active_scale: DEFAULT_PIXEL_SCALE,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TileKind {
    Water,
    DrySand,
    WetSand,
    Grass,
    CliffWall,
    CliffTop,
    Waterfall,
    Tree,
    LilyPad,
    Rock,
    FlatShoreStone,
}

/// Grid wave physics state (`sim_w × sim_h`) + crisp pixel world art (`view_w × view_h`).
#[derive(Resource)]
pub struct WaterSim {
    pub scene_kind: WaterSceneKind,
    pub scene_revision: u64,

    pub view_w: usize,
    pub view_h: usize,
    pub width: usize,
    pub height: usize,
    pub solid: Vec<bool>,
    /// Per-cell solid reflection factor (beach: rock/cliff walls bounce, sand shoreline absorbs).
    pub solid_refl: Vec<f32>,
    pub depth: Vec<f32>,
    pub curr: Vec<f32>,
    pub prev: Vec<f32>,
    pub foam: Vec<f32>,
    pub flow_x: Vec<f32>,
    pub flow_y: Vec<f32>,
    pub flow_speed: Vec<f32>,

    pub view_solid: Vec<bool>,
    pub view_depth: Vec<f32>,
    pub view_shadow: Vec<f32>,
    pub view_refl_dist: Vec<u8>,
    pub view_kinds: Vec<TileKind>,
    pub terrain_rgba: Vec<[u8; 4]>,
    pub view_flow_x: Vec<f32>,
    pub view_flow_y: Vec<f32>,
    pub view_flow_speed: Vec<f32>,
    pub view_obstacle_foam: Vec<f32>,
    /// Live swash wetness of the Beach sand (view resolution, 0 = dry, 1 = freshly soaked).
    /// Soaked by the surf run-up each fixed tick, then dried slowly; packed into `flow_tex`
    /// alpha on solid sand cells so the beach shader can keep the sand dark after backwash.
    pub view_wetness: Vec<f32>,
    /// Set when `view_wetness` advanced so the render sync uploads `flow_tex` once per tick.
    pub beach_wet_dirty: bool,
    /// Live falling-water flow on the Cenote waterfall face (view res, 0 = no water ..
    /// 1 = strongest stream). Fed from broad rivulets at the lip, advected downward as a
    /// smooth curtain, and a wet impulse where streams leave the foot into the pool.
    pub wf_flow: Vec<f32>,
    /// Set when `wf_flow` advanced so the render sync uploads `flow_tex` for the Cenote fall.
    pub wf_dirty: bool,
    /// Baked swamp surface-vegetation map packed into `flow_tex` for the Swamp scene:
    /// `R = duckweed density (0..255)`, `G = sunlit highlight bias`, `B = algae streak density`, `A = 255`.
    pub view_swamp_veg: Vec<[u8; 4]>,
    /// World-shader inputs baked per pixel: `[height_px, gloss, kind_code, canopy_density]`.
    /// Populated by the Pond scene; zeroed for the original scenes so the world shader stays off.
    pub world_rgba: Vec<[u8; 4]>,

    #[allow(dead_code)]
    pub scene_tex: Handle<Image>,
    #[allow(dead_code)]
    pub meta_tex: Handle<Image>,
    pub sim_tex: Handle<Image>,
    #[allow(dead_code)]
    pub flow_tex: Handle<Image>,
    pub material_handle: Handle<WaterPixelMaterial>,
    #[allow(dead_code)]
    pub world_tex: Handle<Image>,
    /// Live equirect sky render target (mode 0 of `sky_pass.wesl`), sampled by water & world.
    pub sky_tex: Handle<Image>,
    /// Live cloud-shadow render target (mode 1 of `sky_pass.wesl`), sampled by `world_shader.wesl`.
    pub cloud_shadow_tex: Handle<Image>,
    /// Real-time contact-hardening sun/moon shadow mask target (R = coverage, G = contact
    /// closeness) rendered offscreen by `WorldFxPlugin` and sampled by `world_shader.wesl`.
    pub world_shadow_mask_tex: Handle<Image>,
    /// 6-cell pixel-art cloud atlas shared with the sky pass and the water reflections.
    pub cloud_tex: Handle<Image>,

    pub elapsed: f32,
    pub ambient_timer: f32,
    pub waterfall_timer: f32,
    pub river_ripple_timer: f32,
    pub beach_wave_timer: f32,
    pub beach_wave_seq: u32,
    pub beach_smash_prev: [f32; 4],
    pub ocean_swell_timer: f32,
    pub ocean_swell_seq: u32,
    pub rng_state: u64,
    /// Deterministic world seed driving procedural aquatic & shoreline flora placement
    /// (also passed to `water_pixel.wesl` via `flow_params.w` for submerged flora).
    pub flora_seed: u64,
    pub prev_cursor_sim: Option<(i32, i32)>,
    pub last_ripple_count: u64,
}

// --- Discrete Cel-Shading Pattern Helpers ---

#[inline]
fn default_flora_seed(scene: WaterSceneKind) -> u64 {
    0x2B99_2DD2_u64 ^ ((scene as u64).wrapping_mul(0x9E37_79B9))
}

#[inline]
fn hash2(ix: i32, iy: i32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(374_761_393) ^ (iy as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

#[inline]
fn smoothstep_f(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn value_noise2(x: f32, y: f32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    let l1 = a + (b - a) * ux;
    let l2 = c + (d - c) * ux;
    l1 + (l2 - l1) * uy
}

// Low-frequency cluster noise quantized into discrete 3-tone pixel clusters.
fn cluster_noise(x: f32, y: f32, cell: f32) -> f32 {
    let qx = (x / cell).floor();
    let qy = (y / cell).floor();
    value_noise2(qx * 0.48, qy * 0.48)
}

/// Evaluates organic asymmetric lagoon coastline SDF (< 0.0 inside water, >= 0.0 on land).
fn lagoon_sdf(fx: f32, fy: f32) -> f32 {
    let cx = 266.0_f32;
    let cy = 153.0_f32;
    let dx = fx - cx;
    let dy = fy - cy;
    let ang = dy.atan2(dx);
    let wave = 0.092 * (ang * 2.0 - 0.8).sin()
        + 0.070 * (ang * 3.0 + 0.7).cos()
        + 0.044 * (ang * 5.0 - 1.3).sin();
    let beach_cov = (-((fy - 164.0) / 64.0).powi(2)).exp() * (-((fx - 124.0) / 68.0).powi(2)).exp();
    let plunge_bay = (-((fx - WATERFALL_X) / 52.0).powi(2)).exp() * (-((fy - 74.0) / 40.0).powi(2)).exp();
    let rx = 160.0 * (1.0 + wave) + beach_cov * 14.0;
    let ry = 99.0 * (1.0 + wave * 0.75) + plunge_bay * 10.0;
    let norm = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
    let north_line = 58.0 + 7.5 * ((fx - 195.0) * 0.017).sin() - plunge_bay * 7.5;
    let north_clip = (north_line - fy) / 66.0;
    norm.max(1.0 + north_clip) - 1.0
}

/// Evaluates the still pond's organic basin SDF (`< 0.0` inside water, `>= 0.0` on land).
fn pond_sdf(fx: f32, fy: f32) -> f32 {
    let dx = fx - POND_CX;
    let dy = fy - POND_CY;
    let ang = dy.atan2(dx);
    let wave = 0.085 * (ang * 2.0 + 0.6).sin()
        + 0.060 * (ang * 3.0 - 0.4).cos()
        + 0.040 * (ang * 5.0 + 1.2).sin()
        + 0.022 * (ang * 7.0 - 0.8).sin();
    let rx = POND_RX * (1.0 + wave);
    let ry = POND_RY * (1.0 + wave * 0.75);
    // Gentle inlet bite on the north-west bank and a rounded south-east lobe.
    let bite = (-((fx - 168.0) / 30.0).powi(2) - ((fy - 112.0) / 20.0).powi(2)).exp();
    let lobe = (-((fx - 292.0) / 28.0).powi(2) - ((fy - 186.0) / 14.0).powi(2)).exp();
    let r = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
    r + bite * 0.10 - lobe * 0.08 - 1.0
}

/// Evaluates the swamp's sprawling marsh basin SDF (`< 0.0` inside water, `>= 0.0` on land):
/// a wide peat basin with a west arm and an east bog lobe.
fn swamp_sdf(fx: f32, fy: f32) -> f32 {
    let dx = fx - SWAMP_CX;
    let dy = fy - SWAMP_CY;
    let ang = dy.atan2(dx);
    let wave = 0.15 * (ang * 2.0 + 0.3).sin()
        + 0.10 * (ang * 3.0 - 0.9).cos()
        + 0.070 * (ang * 5.0 + 1.4).sin()
        + 0.040 * (ang * 8.0 + 0.2).sin();
    let rx = SWAMP_RX * (1.0 + wave);
    let ry = SWAMP_RY * (1.0 + wave * 0.7);
    let arm = (-((fx - 92.0) / 46.0).powi(2) - ((fy - 144.0) / 25.0).powi(2)).exp();
    let lobe = (-((fx - 392.0) / 42.0).powi(2) - ((fy - 178.0) / 27.0).powi(2)).exp();
    let cove = (-((fx - 310.0) / 26.0).powi(2) - ((fy - 108.0) / 14.0).powi(2)).exp();
    let peninsula = (-((fx - 296.0) / 20.0).powi(2) - ((fy - 214.0) / 13.0).powi(2)).exp();
    let bite = (-((fx - 152.0) / 18.0).powi(2) - ((fy - 116.0) / 11.0).powi(2)).exp();
    let r = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
    r * 0.90 - arm * 0.12 - lobe * 0.10 - cove * 0.06 + peninsula * 0.10 + bite * 0.08 - 1.0
}

/// Distance to a swamp tree's canopy outline (`< 0.0` inside the crown). `kind`: 0 cypress, 1 willow, 2 snag.
fn swamp_tree_canopy_d(
    fx: f32,
    fy: f32,
    tx: f32,
    ty: f32,
    rx: f32,
    ry: f32,
    kind: u8,
) -> f32 {
    if kind == 2 {
        return 2.0;
    }
    let wobble = 1.0 + (value_noise2(fx * 0.11 + tx * 0.13, fy * 0.11 + ty * 0.17) - 0.5) * 0.24;
    let tier = |cx: f32, cy: f32, erx: f32, ery: f32| -> f32 {
        (((fx - cx) / erx).powi(2) + ((fy - cy) / ery).powi(2)).sqrt()
    };
    let mut best = 9.0_f32;
    if kind == 0 {
        // Layered conical cypress crown.
        best = best.min(tier(tx, ty - ry * 0.55, rx * 0.42, ry * 0.42));
        best = best.min(tier(tx, ty - ry * 0.22, rx * 0.68, ry * 0.40));
        best = best.min(tier(tx, ty + ry * 0.12, rx * 0.94, ry * 0.42));
        best = best.min(tier(tx, ty + ry * 0.42, rx * 0.78, ry * 0.36));
    } else {
        // Broad weeping willow dome with drooping side lobes.
        best = best.min(tier(tx, ty, rx, ry));
        best = best.min(tier(tx - rx * 0.70, ty + ry * 0.42, rx * 0.44, ry * 0.68));
        best = best.min(tier(tx + rx * 0.70, ty + ry * 0.42, rx * 0.44, ry * 0.68));
    }
    best / wobble - 1.0
}

/// True when `(fx, fy)` is inside the trunk / buttress base of a swamp tree.
fn swamp_tree_trunk(
    fx: f32,
    fy: f32,
    tx: f32,
    ty: f32,
    _rx: f32,
    ry: f32,
    base_y: f32,
    kind: u8,
) -> bool {
    let top = ty + ry * 0.28;
    if fy < top || fy > base_y + 1.0 {
        return false;
    }
    let u = ((fy - top) / (base_y - top).max(1.0)).clamp(0.0, 1.0);
    let mut half_w = match kind {
        0 => 1.6 + 2.8 * u * u, // buttressed cypress trunk
        1 => 1.5 + 1.0 * u,
        _ => 1.3 + 1.4 * u,
    };
    if kind == 0 && fy > base_y - 2.5 {
        half_w += 1.5; // flared roots at the waterline
    }
    (fx - tx).abs() <= half_w
}

/// True when `(fx, fy)` lies on one of a dead snag's bare branches.
fn swamp_tree_snag_branch(fx: f32, fy: f32, tx: f32, ty: f32, rx: f32, ry: f32) -> bool {
    let segs: [(f32, f32, f32, f32, f32); 6] = [
        (tx, ty - ry * 0.10, tx - rx * 0.72, ty - ry * 0.85, 1.5),
        (tx, ty - ry * 0.30, tx + rx * 0.66, ty - ry * 0.72, 1.4),
        (tx, ty - ry * 0.48, tx - rx * 0.34, ty - ry * 1.28, 1.15),
        (tx, ty - ry * 0.58, tx + rx * 0.32, ty - ry * 1.22, 1.15),
        (tx - rx * 0.38, ty - ry * 0.44, tx - rx * 0.84, ty - ry * 0.60, 1.0),
        (tx + rx * 0.34, ty - ry * 0.38, tx + rx * 0.84, ty - ry * 0.52, 1.0),
    ];
    for &(ax, ay, bx, by, w) in &segs {
        if seg_dist(fx, fy, ax, ay, bx, by) <= w {
            return true;
        }
    }
    false
}

/// True when `(fx, fy)` belongs to a swamp tree (canopy, trunk or snag branches).
fn swamp_tree_pixel(
    fx: f32,
    fy: f32,
    tx: f32,
    ty: f32,
    rx: f32,
    ry: f32,
    base_y: f32,
    kind: u8,
) -> bool {
    swamp_tree_trunk(fx, fy, tx, ty, rx, ry, base_y, kind)
        || swamp_tree_canopy_d(fx, fy, tx, ty, rx, ry, kind) <= 0.0
        || (kind == 2 && swamp_tree_snag_branch(fx, fy, tx, ty, rx, ry))
}

/// Shortest distance from point `(px, py)` to segment `a -> b`.
fn seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = (abx * abx + aby * aby).max(1e-6);
    let t = (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0);
    let cx = ax + abx * t;
    let cy = ay + aby * t;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// S-curve river centerline Y in `480×270` virtual pixel coordinates.
pub fn river_center_y(fx: f32) -> f32 {
    let t = fx / VIEW_WIDTH as f32;
    112.0 + 42.0 * t + 28.0 * (t * std::f32::consts::PI * 2.15 - 0.55).sin()
        - 10.0 * (t * std::f32::consts::PI * 3.8 + 0.4).cos()
}

/// Derivative `d(center_y)/dx` used for the base downstream channel tangent.
pub fn river_center_slope(fx: f32) -> f32 {
    let eps = 1.0_f32;
    (river_center_y(fx + eps) - river_center_y(fx - eps)) / (2.0 * eps)
}

/// River channel half-width: wide calm wading bend around x=130, tight rapids chute around x=295.
pub fn river_half_width(fx: f32) -> f32 {
    let bend_pool = 12.0 * (-((fx - 130.0) / 76.0).powi(2)).exp();
    let rapids_chute = -10.5 * (-((fx - 295.0) / 62.0).powi(2)).exp();
    let organic = 4.0 * (fx * 0.024 + 0.6).sin();
    (48.0 + bend_pool + rapids_chute + organic).clamp(32.0, 66.0)
}

/// Signed distance to river channel (`< 0.0` inside river, `>= 0.0` on banks).
fn river_sdf(fx: f32, fy: f32) -> f32 {
    let cy = river_center_y(fx);
    let hw = river_half_width(fx);
    let edge_warp = (value_noise2(fx * 0.045 + 1.3, fy * 0.045 - 0.8) - 0.5) * 10.0;
    let dist_from_center = (fy - cy).abs();
    (dist_from_center + edge_warp - hw) / hw.max(24.0)
}

/// Scalloped sunlit cove beach shoreline Y in `480×270` virtual pixel coords (ocean is `fy >= beach_shore_y`).
/// Mirrors `beach_shore_y` in `src/water_pixel.wesl` so breaking waves & swash align seamlessly.
pub fn beach_shore_y(fx: f32) -> f32 {
    let t = (fx - 216.0) / 230.0;
    let cove = 112.0 + 18.0 * (t * t).min(1.5);
    let scallop = (fx * 0.022 + 0.4).sin() * 5.2 + (fx * 0.056 - 1.1).sin() * 2.4;
    cove + scallop
}

/// Local tangent slope `d(beach_shore_y)/dx` used to compute shore-normal surf vectors.
pub fn beach_shore_slope(fx: f32) -> f32 {
    let eps = 2.0_f32;
    (beach_shore_y(fx + eps) - beach_shore_y(fx - eps)) / (2.0 * eps)
}

/// Upper coastal dune-grass ridge Y curve curving around the crescent bay.
fn beach_dune_y(fx: f32) -> f32 {
    let t = (fx - 220.0) / 225.0;
    let ridge = 38.0 + 16.0 * (t * t).min(1.4);
    let wobble = (fx * 0.017 + 0.5).sin() * 6.5 + (fx * 0.039 - 0.9).sin() * 3.0;
    ridge + wobble
}

/// Baked depth field for the dedicated Open Ocean scene (`480×270` view coords): a gentle
/// top-to-bottom shelf dropping from fresh mid-ocean blue to the abyss, shaped by broad
/// low-frequency banks so the depth-band contours drift organically across the frame.
pub fn ocean_depth_at(fx: f32, fy: f32) -> f32 {
    let ty = (fy / VIEW_HEIGHT as f32).clamp(0.0, 1.0);
    let base = 0.42 + 0.52 * ty.powf(0.92);
    let bank = (value_noise2(fx * 0.010 + 2.7, fy * 0.014 - 1.3) - 0.5) * 0.20;
    let drift = (value_noise2(fx * 0.026 - 4.1, fy * 0.030 + 2.2) - 0.5) * 0.06;
    (base + bank * (0.25 + 0.75 * ty) + drift).clamp(0.38, 0.97)
}

impl WaterSim {
    #[allow(dead_code)]
    pub fn new(
        view_w: usize,
        view_h: usize,
        sim_w: usize,
        sim_h: usize,
        scene_tex: Handle<Image>,
        meta_tex: Handle<Image>,
        sim_tex: Handle<Image>,
        material_handle: Handle<WaterPixelMaterial>,
    ) -> Self {
        Self::new_with_scene(
            WaterSceneKind::Cenote,
            view_w,
            view_h,
            sim_w,
            sim_h,
            scene_tex,
            meta_tex,
            sim_tex,
            Handle::default(),
            material_handle,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_scene(
        scene_kind: WaterSceneKind,
        view_w: usize,
        view_h: usize,
        sim_w: usize,
        sim_h: usize,
        scene_tex: Handle<Image>,
        meta_tex: Handle<Image>,
        sim_tex: Handle<Image>,
        flow_tex: Handle<Image>,
        material_handle: Handle<WaterPixelMaterial>,
    ) -> Self {
        let mut sim = Self::new_blank(
            scene_kind,
            view_w,
            view_h,
            sim_w,
            sim_h,
            scene_tex,
            meta_tex,
            sim_tex,
            flow_tex,
            material_handle,
        );
        sim.rebuild_active_scene();
        sim
    }

    /// Creates a blank simulation with allocated maps and NO fixed scene baked. Used by
    /// external world drivers (the smooth-terrain open-world water window), which fill the
    /// depth / solid / flow maps themselves from world hydrology.
    #[allow(clippy::too_many_arguments)]
    pub fn new_blank(
        scene_kind: WaterSceneKind,
        view_w: usize,
        view_h: usize,
        sim_w: usize,
        sim_h: usize,
        scene_tex: Handle<Image>,
        meta_tex: Handle<Image>,
        sim_tex: Handle<Image>,
        flow_tex: Handle<Image>,
        material_handle: Handle<WaterPixelMaterial>,
    ) -> Self {
        let sim_len = sim_w * sim_h;
        let view_len = view_w * view_h;
        Self {
            scene_kind,
            scene_revision: 1,
            view_w,
            view_h,
            width: sim_w,
            height: sim_h,
            solid: vec![false; sim_len],
            solid_refl: vec![1.0; sim_len],
            depth: vec![1.0; sim_len],
            curr: vec![0.0; sim_len],
            prev: vec![0.0; sim_len],
            foam: vec![0.0; sim_len],
            flow_x: vec![0.0; sim_len],
            flow_y: vec![0.0; sim_len],
            flow_speed: vec![0.0; sim_len],
            view_solid: vec![false; view_len],
            view_depth: vec![1.0; view_len],
            view_shadow: vec![0.0; view_len],
            view_refl_dist: vec![0; view_len],
            view_kinds: vec![TileKind::Water; view_len],
            terrain_rgba: vec![[0, 0, 0, 255]; view_len],
            view_flow_x: vec![0.0; view_len],
            view_flow_y: vec![0.0; view_len],
            view_flow_speed: vec![0.0; view_len],
            view_obstacle_foam: vec![0.0; view_len],
            view_wetness: vec![0.0; view_len],
            beach_wet_dirty: false,
            wf_flow: vec![0.0; view_len],
            wf_dirty: false,
            view_swamp_veg: vec![[0, 0, 0, 0]; view_len],
            world_rgba: vec![[0, 0, 0, 0]; view_len],
            scene_tex,
            meta_tex,
            sim_tex,
            flow_tex,
            material_handle,
            world_tex: Handle::default(),
            sky_tex: Handle::default(),
            cloud_shadow_tex: Handle::default(),
            world_shadow_mask_tex: Handle::default(),
            cloud_tex: Handle::default(),
            elapsed: 0.0,
            ambient_timer: 0.4,
            waterfall_timer: 0.0,
            river_ripple_timer: 0.05,
            beach_wave_timer: 0.15,
            beach_wave_seq: 0,
            beach_smash_prev: [0.42, 0.12, 0.68, 0.88],
            ocean_swell_timer: 0.55,
            ocean_swell_seq: 0,
            rng_state: 0x9E37_79B9_7F4A_7C15,
            flora_seed: default_flora_seed(scene_kind),
            prev_cursor_sim: None,
            last_ripple_count: 0,
        }
    }

    /// Rebuilds the active scene using a new deterministic flora seed so procedural worlds
    /// (and tests) can re-roll all aquatic & shoreline vegetation cleanly.
    #[allow(dead_code)]
    pub fn rebuild_with_flora_seed(&mut self, seed: u64) {
        self.flora_seed = seed;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        self.rebuild_active_scene();
    }

    pub fn rebuild_active_scene(&mut self) {
        self.reset_waves();
        self.view_flow_x.fill(0.0);
        self.view_flow_y.fill(0.0);
        self.view_flow_speed.fill(0.0);
        self.view_obstacle_foam.fill(0.0);
        self.view_wetness.fill(0.0);
        self.beach_wet_dirty = false;
        self.wf_flow.fill(0.0);
        self.wf_dirty = false;
        self.view_swamp_veg.fill([0, 0, 0, 0]);
        self.world_rgba.fill([0, 0, 0, 0]);
        self.flow_x.fill(0.0);
        self.flow_y.fill(0.0);
        self.flow_speed.fill(0.0);
        match self.scene_kind {
            WaterSceneKind::Cenote => self.build_cenote_scene(),
            WaterSceneKind::River => self.build_river_scene(),
            WaterSceneKind::Beach => self.build_beach_scene(),
            WaterSceneKind::Pond => self.build_pond_scene(),
            WaterSceneKind::Swamp => self.build_swamp_scene(),
            WaterSceneKind::Ocean => self.build_ocean_scene(),
        }
    }

    /// Switches between Cenote Lagoon, River, Beach, Pond, Swamp and the Open Ocean scene,
    /// re-baking terrain/meta/flow textures immediately.
    pub fn switch_scene(&mut self, next: WaterSceneKind, images: &mut Assets<Image>) {
        if self.scene_kind == next {
            return;
        }
        self.scene_kind = next;
        self.flora_seed = default_flora_seed(next);
        self.scene_revision = self.scene_revision.wrapping_add(1);
        self.prev_cursor_sim = None;
        self.rebuild_active_scene();

        if let Some(mut img) = images.get_mut(&self.scene_tex)
            && let Some(data) = img.data.as_mut()
        {
            for (i, rgba) in self.terrain_rgba.iter().enumerate() {
                data[i * 4..i * 4 + 4].copy_from_slice(rgba);
            }
        }
        if let Some(mut img) = images.get_mut(&self.meta_tex)
            && let Some(data) = img.data.as_mut()
        {
            self.pack_meta_rgba(data);
        }
        if let Some(mut img) = images.get_mut(&self.flow_tex)
            && let Some(data) = img.data.as_mut()
        {
            self.pack_flow_rgba(data);
        }
        if let Some(mut img) = images.get_mut(&self.world_tex)
            && let Some(data) = img.data.as_mut()
        {
            self.pack_world_rgba(data);
        }

        // Seed gentle opening wave disturbances appropriate to the scene
        match next {
            WaterSceneKind::Cenote => {
                self.inject_disturbance_view(WATERFALL_X, WATERFALL_BOT_Y + 10.0, 4.4, -2.0);
                self.inject_disturbance_view(256.0, 158.0, 3.8, -1.6);
            }
            WaterSceneKind::River => {
                for &(bx, by, brx, _) in &RIVER_STREAM_BOULDERS {
                    self.inject_disturbance_view(bx - brx - 2.0, by, 3.2, -1.2);
                }
            }
            WaterSceneKind::Beach => {
                for &(bx, by, _, bry) in &BEACH_SURF_BOULDERS {
                    self.inject_disturbance_view(bx, by + bry + 2.5, 4.2, -1.5);
                }
                self.inject_disturbance_view(200.0, 188.0, 7.0, -1.2);
            }
            WaterSceneKind::Pond => {
                self.inject_disturbance_view(POND_CX - 26.0, POND_CY + 6.0, 4.6, -1.35);
                self.inject_disturbance_view(POND_CX + 34.0, POND_CY - 8.0, 3.6, -1.0);
            }
            WaterSceneKind::Swamp => {
                // Thick stagnant mire: just two low, slow opening swells.
                self.inject_disturbance_view(SWAMP_CX - 42.0, SWAMP_CY + 8.0, 4.2, -1.05);
                self.inject_disturbance_view(SWAMP_CX + 58.0, SWAMP_CY - 4.0, 3.8, -0.95);
            }
            WaterSceneKind::Ocean => {
                self.ocean_swell_timer = 0.2;
                self.ocean_swell_seq = 0;
                self.inject_ocean_swell(44.0, 40.0, OCEAN_SWELL_AMPLITUDE, 1);
                self.inject_ocean_swell(118.0, 46.0, OCEAN_SWELL_AMPLITUDE * 0.8, 2);
            }
        }
    }

    /// Samples normalized 2D flow/surf vector `(vx, vy)` and speed/exposure magnitude `(0..=1)` in view coords.
    #[inline]
    pub fn sample_flow_view(&self, vx: f32, vy: f32) -> (f32, f32, f32) {
        if !matches!(self.scene_kind, WaterSceneKind::River | WaterSceneKind::Beach) {
            return (0.0, 0.0, 0.0);
        }
        let ix = vx.round() as i32;
        let iy = vy.round() as i32;
        if !self.in_view_bounds(ix, iy) {
            return (0.0, 0.0, 0.0);
        }
        let idx = self.vidx(ix as usize, iy as usize);
        if self.view_solid[idx] {
            return (0.0, 0.0, 0.0);
        }
        (
            self.view_flow_x[idx],
            self.view_flow_y[idx],
            self.view_flow_speed[idx],
        )
    }

    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }

    #[inline]
    pub fn vidx(&self, x: usize, y: usize) -> usize {
        y * self.view_w + x
    }

    #[inline]
    pub fn in_view_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.view_w && (y as usize) < self.view_h
    }

    /// Clears all active waves and transient splash foam back to a calm surface.
    pub fn reset_waves(&mut self) {
        self.curr.fill(0.0);
        self.prev.fill(0.0);
        self.foam.fill(0.0);
    }

    /// Returns total absolute wave energy across water cells.
    #[allow(dead_code)]
    pub fn total_wave_energy(&self) -> f32 {
        self.curr
            .iter()
            .zip(self.solid.iter())
            .filter(|(_, is_solid)| !**is_solid)
            .map(|(h, _)| h.abs())
            .sum()
    }

    /// Converts view coordinates (`480×270`) to simulation grid coordinates (`240×135`).
    #[inline]
    pub fn view_to_sim(&self, vx: f32, vy: f32) -> (f32, f32) {
        (
            vx * (self.width as f32 / self.view_w as f32),
            vy * (self.height as f32 / self.view_h as f32),
        )
    }

    /// Returns normalized water depth (`0.0` on dry land/stone, `> 0.0` in water).
    pub fn wading_depth(&self, vx: f32, vy: f32) -> f32 {
        let ix = vx.round() as i32;
        let iy = vy.round() as i32;
        if !self.in_view_bounds(ix, iy) {
            return 0.0;
        }
        let idx = self.vidx(ix as usize, iy as usize);
        if matches!(self.view_kinds[idx], TileKind::Water | TileKind::LilyPad) {
            self.view_depth[idx]
        } else {
            0.0
        }
    }

    /// Checks whether the walkable character's foot position `(vx, vy)` is allowed.
    #[allow(dead_code)]
    pub fn can_player_stand(&self, vx: f32, vy: f32) -> bool {
        if vx < 14.0
            || vy < 40.0
            || vx > (self.view_w as f32 - 15.0)
            || vy > (self.view_h as f32 - 10.0)
        {
            return false;
        }

        for (ox, oy) in [(0.0, 0.0), (-4.0, 0.0), (4.0, 0.0)] {
            let ix = (vx + ox).round() as i32;
            let iy = (vy + oy).round() as i32;
            if !self.in_view_bounds(ix, iy) {
                return false;
            }
            let idx = self.vidx(ix as usize, iy as usize);
            let walkable = match self.view_kinds[idx] {
                TileKind::Grass
                | TileKind::DrySand
                | TileKind::WetSand
                | TileKind::FlatShoreStone => true,
                TileKind::Water | TileKind::LilyPad => self.view_depth[idx] <= MAX_WADE_DEPTH,
                TileKind::CliffWall
                | TileKind::CliffTop
                | TileKind::Waterfall
                | TileKind::Tree
                | TileKind::Rock => false,
            };
            if !walkable {
                return false;
            }
        }
        true
    }

    /// Checks whether the character can walk or **swim** at `(vx, vy)`.
    /// Unlike [`Self::can_player_stand`], deep water and lily pads are swimmable;
    /// cliffs, boulders, rocks, trees, and the waterfall remain solid.
    pub fn can_player_enter(&self, vx: f32, vy: f32) -> bool {
        if vx < 14.0
            || vy < 40.0
            || vx > (self.view_w as f32 - 15.0)
            || vy > (self.view_h as f32 - 10.0)
        {
            return false;
        }

        for (ox, oy) in [(0.0, 0.0), (-4.0, 0.0), (4.0, 0.0)] {
            let ix = (vx + ox).round() as i32;
            let iy = (vy + oy).round() as i32;
            if !self.in_view_bounds(ix, iy) {
                return false;
            }
            let idx = self.vidx(ix as usize, iy as usize);
            let passable = match self.view_kinds[idx] {
                TileKind::Grass
                | TileKind::DrySand
                | TileKind::WetSand
                | TileKind::FlatShoreStone
                | TileKind::Water
                | TileKind::LilyPad => true,
                TileKind::CliffWall
                | TileKind::CliffTop
                | TileKind::Waterfall
                | TileKind::Tree
                | TileKind::Rock => false,
            };
            if !passable {
                return false;
            }
        }
        true
    }

    /// Injects a smooth 3/4-foreshortened elliptical disturbance into `SIM` water cells `(cx, cy)`.
    pub fn inject_disturbance(&mut self, cx: f32, cy: f32, radius: f32, strength: f32) -> bool {
        let y_scale = PERSPECTIVE_Y_SCALE.clamp(0.35, 1.0);
        let rx_ceil = radius.ceil() as i32;
        let ry_ceil = (radius * y_scale).ceil() as i32;
        let min_x = (cx.floor() as i32 - rx_ceil).max(0);
        let max_x = (cx.ceil() as i32 + rx_ceil).min(self.width as i32 - 1);
        let min_y = (cy.floor() as i32 - ry_ceil).max(0);
        let max_y = (cy.ceil() as i32 + ry_ceil).min(self.height as i32 - 1);

        let r2 = radius * radius;
        let mut injected = false;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let idx = self.idx(x as usize, y as usize);
                if self.solid[idx] {
                    continue;
                }
                let dx = x as f32 - cx;
                let dy = (y as f32 - cy) / y_scale;
                let d2 = dx * dx + dy * dy;
                if d2 <= r2 {
                    let t = 1.0 - (d2.sqrt() / radius);
                    let falloff = t * t * (3.0 - 2.0 * t);
                    let delta = strength * falloff;
                    self.curr[idx] = (self.curr[idx] + delta).clamp(-6.0, 6.0);
                    self.prev[idx] = (self.prev[idx] + delta * 0.82).clamp(-6.0, 6.0);
                    if strength.abs() > 1.2 {
                        self.foam[idx] = (self.foam[idx] + 0.34 * falloff).min(1.0);
                    }
                    injected = true;
                }
            }
        }

        if injected {
            self.last_ripple_count += 1;
        }
        injected
    }

    pub fn inject_disturbance_view(
        &mut self,
        vx: f32,
        vy: f32,
        radius: f32,
        strength: f32,
    ) -> bool {
        let (sx, sy) = self.view_to_sim(vx, vy);
        self.inject_disturbance(sx, sy, radius, strength)
    }

    /// Tops up the live foam apron where the Cenote falls hit the pool. The sim's own foam
    /// decay keeps it boiling, and the wave field carries the whitewater out into the pool.
    pub fn seed_waterfall_foam(&mut self) {
        let sx_ratio = self.width as f32 / self.view_w as f32;
        let sy_ratio = self.height as f32 / self.view_h as f32;
        let cx = WATERFALL_X * sx_ratio;
        let cy = (WATERFALL_BOT_Y + 4.2) * sy_ratio;
        let half_w = (WATERFALL_HALF_W * 1.75 + 3.0) * sx_ratio;
        let half_h = 5.2 * sy_ratio;
        let min_x = (cx - half_w - 1.0).floor().max(0.0) as usize;
        let max_x = ((cx + half_w + 1.0).ceil() as usize).min(self.width - 1);
        let min_y = (cy - half_h - 1.0).floor().max(0.0) as usize;
        let max_y = ((cy + half_h + 1.0).ceil() as usize).min(self.height - 1);
        let t = self.elapsed;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let idx = y * self.width + x;
                if self.solid[idx] {
                    continue;
                }
                let fx = x as f32 + 0.5;
                let fy = y as f32 + 0.5;
                let dx = (fx - cx) / half_w;
                let dy = (fy - cy) / half_h;
                let n1 = value_noise2(fx * 0.42 + t * 1.6, fy * 0.55 - t * 1.1);
                let n2 = value_noise2(fx * 0.90 - t * 2.2 + 7.3, fy * 0.80 + t * 1.7);
                let edge = (dx * dx + dy * dy).sqrt()
                    + (n1 - 0.5) * 0.75
                    + (n2 - 0.5) * 0.34
                    + 0.10 * (fx * 0.28 + t * 1.9).sin();
                let pulse = 0.86 + 0.14 * (t * 2.1 + fx * 0.06).sin();
                let boost = (1.0 - smoothstep_f(0.30, 1.10, edge)) * 0.94 * pulse;
                if boost > 0.03 {
                    self.foam[idx] = self.foam[idx].max(boost);
                }
            }
        }
    }

    /// Injects one shore-parallel surf wave packet into the beach PDE: a crest ridge with a
    /// trailing trough behind it, arriving in 2-3 laterally gated breaking sections. `crest_offset`
    /// is the crest's distance from the waterline (view px), `wavelength` the crest-to-crest
    /// spacing (view px) and `strength` the sim height amplitude. The packet's `prev` copy is
    /// shifted seaward so the wave equation carries it shoreward; everything after that
    /// (shoaling, breaking, reflection off boulders/headlands, tide-pool diffraction) is live.
    pub fn inject_beach_wave(&mut self, crest_offset: f32, wavelength: f32, strength: f32, seed: u32) {
        let w = self.width;
        let h = self.height;
        let view_w = self.view_w as f32;
        let view_h = self.view_h as f32;
        let sx_ratio = w as f32 / view_w;
        let sy_ratio = h as f32 / view_h;
        let seed_f = seed as f32;
        let crest_sigma = 6.5_f32;
        let trough_sigma = 9.0_f32;
        let trough_gain = 0.72_f32;
        let y_shift = 0.9_f32; // view px of seaward shift in prev => shoreward travel
        let prof = |off: f32| -> f32 {
            let dc = (off - crest_offset) / crest_sigma;
            let dt = (off - (crest_offset + wavelength * 0.5)) / trough_sigma;
            strength * ((-dc * dc).exp() - trough_gain * (-dt * dt).exp())
        };
        for x in 0..w {
            let vx = (x as f32 + 0.5) / sx_ratio;
            // Fade out toward the headlands; the cliff corners are solid rock in the sim.
            let bay = smoothstep_f(12.0, 30.0, vx) * (1.0 - smoothstep_f(view_w - 30.0, view_w - 12.0, vx));
            if bay <= 0.01 {
                continue;
            }
            // 2-3 breaking sections along the bay (gaps where the crest is lower).
            let n1 = value_noise2(vx * 0.012 + 0.5 + seed_f * 1.71, 3.1 + seed_f * 0.37);
            let n2 = value_noise2(vx * 0.030 + 2.3 + seed_f * 0.53, 7.7);
            let env = smoothstep_f(0.30, 0.58, 0.72 * n1 + 0.34 * n2);
            let amp = bay * (0.34 + 0.66 * env);
            let shore_y = beach_shore_y(vx);
            let curve = 6.0 * ((vx * 0.013 + 0.6 + seed_f * 1.1).sin())
                + 3.0 * ((vx * 0.029 - 0.4 + seed_f * 0.7).sin())
                + 2.0 * ((vx * 0.061 + seed_f * 2.3).sin());
            let crest = (crest_offset + curve).max(8.0);
            let y0 = ((shore_y + crest - 20.0) * sy_ratio).floor().max(0.0) as usize;
            let y1 = (((shore_y + crest + wavelength * 0.5 + 28.0) * sy_ratio).ceil() as usize).min(h - 1);
            for y in y0..=y1 {
                let idx = y * w + x;
                if self.solid[idx] {
                    continue;
                }
                let vy = (y as f32 + 0.5) / sy_ratio;
                let off = vy - shore_y;
                let add_c = prof(off) * amp;
                let add_p = prof(off - y_shift) * amp;
                if add_c.abs() < 0.002 && add_p.abs() < 0.002 {
                    continue;
                }
                self.curr[idx] = (self.curr[idx] + add_c).clamp(-6.0, 6.0);
                self.prev[idx] = (self.prev[idx] + add_p).clamp(-6.0, 6.0);
            }
        }
    }

    /// Advances the beach surf clock: incoming wave trains arrive in sets of three, each
    /// crest stronger than the last, followed by a brief lull. Called once per frame.
    pub fn advance_beach_surf_clock(&mut self, dt: f32) {
        self.beach_wave_timer -= dt;
        if self.beach_wave_timer > 0.0 {
            return;
        }
        let seq = self.beach_wave_seq;
        self.beach_wave_seq = seq.wrapping_add(1);
        let in_set = seq % BEACH_WAVE_SET_SIZE;
        if in_set + 1 == BEACH_WAVE_SET_SIZE {
            self.beach_wave_timer = BEACH_WAVE_SET_PAUSE_SECS * (0.86 + 0.28 * self.next_rand_f32());
        } else {
            self.beach_wave_timer = BEACH_WAVE_PERIOD_SECS * (0.86 + 0.28 * self.next_rand_f32());
        }
        let set_wave = (in_set + 1) as f32 / BEACH_WAVE_SET_SIZE as f32;
        // Each set builds: the third wave is a noticeably bigger surge that runs further up
        // the sand and leaves the longest wet line behind it.
        let strength = BEACH_WAVE_AMPLITUDE
            * (0.62 + 0.68 * set_wave)
            * (0.90 + 0.20 * self.next_rand_f32());
        let offset = BEACH_WAVE_OFFSHORE_MIN
            + self.next_rand_f32() * (BEACH_WAVE_OFFSHORE_MAX - BEACH_WAVE_OFFSHORE_MIN);
        let wavelength = BEACH_WAVE_LENGTH_PX * (0.86 + 0.34 * self.next_rand_f32());
        self.inject_beach_wave(offset, wavelength, strength, (seq % 7) + 1);
    }

    /// Swash run-up reach (view px up the sand) for one view column, mirroring the beach
    /// swash shader: the probe reads the live PDE height + foam just off the waterline
    /// (`shore_y + 3`, nearest-sampled on the sim grid) to drive `rise`, while the lateral
    /// lobe envelope and the calm east cove set the column's maximum reach.
    pub fn beach_swash_reach_at(&self, fx: f32) -> f32 {
        if self.scene_kind != WaterSceneKind::Beach {
            return 0.0;
        }
        let shore_y = beach_shore_y(fx);
        let sx = (fx * (self.width as f32 / self.view_w as f32)).floor() as i32;
        let sy = ((shore_y + 3.0) * (self.height as f32 / self.view_h as f32)).floor() as i32;
        if sx < 0 || sy < 0 || sx as usize >= self.width || sy as usize >= self.height {
            return 0.0;
        }
        let si = self.idx(sx as usize, sy as usize);
        let (sp_h, sp_f) = if self.solid[si] {
            (0.0, 0.0)
        } else {
            (self.curr[si].clamp(-1.5, 1.5), self.foam[si].clamp(0.0, 1.0))
        };
        let rise = (0.20 + 2.0 * sp_h + 0.55 * sp_f).clamp(0.0, 1.0);
        let lobe = (0.60
            + 0.26 * (fx * 0.026 + 1.9).sin()
            + 0.15 * (fx * 0.057 - 0.4).sin()
            + 0.24 * (value_noise2(fx * 0.033, 6.3) - 0.5))
            .clamp(0.28, 1.0);
        let in_cove = smoothstep_f(338.0, 354.0, fx) * (1.0 - smoothstep_f(436.0, 452.0, fx));
        let calm = 1.0 - 0.58 * in_cove;
        let rm = 2.5 + 16.0 * lobe * calm;
        2.0 + (rm - 2.0) * rise
    }

    /// Advances the Beach sand wetness field from the live swash: every column's run-up
    /// soaks the sand up to its swash reach, while previously soaked sand dries slowly.
    /// The outer run-up dries first, so the wet/dry boundary retreats toward the waterline
    /// and the sand stays visibly dark and damp after the backwash has drained.
    pub fn advance_beach_wetness(&mut self, dt: f32) {
        if self.scene_kind != WaterSceneKind::Beach {
            return;
        }
        let dt = dt.max(0.0);
        let vw = self.view_w;
        let vh = self.view_h;

        // 1. Dry: per-pixel rate depends on distance up the beach (high-water edge dries first)
        //    with a gentle per-column chop so the retreating wet edge stays ragged.
        for x in 0..vw {
            let fx = x as f32 + 0.5;
            let shore_y = beach_shore_y(fx);
            for y in 0..vh {
                let idx = y * vw + x;
                let w = self.view_wetness[idx];
                if w <= 0.0 {
                    continue;
                }
                let py = y as f32 + 0.5;
                let dist_up = (shore_y - py).max(0.0);
                let depth_t = (dist_up / BEACH_WET_MAX_REACH).clamp(0.0, 1.0);
                let chop = 0.82 + 0.36 * value_noise2(fx * 0.045, 7.7 + y as f32 * 0.006);
                let dry_secs = BEACH_WET_DRY_SECS * (0.55 + 0.45 * (1.0 - depth_t)) * chop;
                self.view_wetness[idx] = (w - dt / dry_secs.max(0.2)).max(0.0);
            }
        }

        // 2. Soak: the current swash resets every sand pixel it covers to freshly wet.
        for x in 0..vw {
            let fx = x as f32 + 0.5;
            let reach = self.beach_swash_reach_at(fx);
            if reach <= 0.0 {
                continue;
            }
            let shore_y = beach_shore_y(fx);
            // Pixels whose centre lies within `reach` of the waterline (shader: dist_up <= reach).
            let top = (shore_y - reach - 0.5).ceil().max(0.0) as usize;
            let limit = (top + 26).min(vh);
            for y in top..limit {
                let idx = y * vw + x;
                if matches!(self.view_kinds[idx], TileKind::WetSand | TileKind::DrySand) {
                    self.view_wetness[idx] = 1.0;
                }
            }
        }
        self.beach_wet_dirty = true;
    }

    /// Advances the live falling water on the Cenote waterfall face once per fixed tick.
    /// The cascade is a procedural flow field rather than a fixed sprite: a few broad
    /// rivulets are fed over the lip, advected down the face with a gentle lateral sway and
    /// wide lateral mixing (smooth, band-readable streams like the pool's own water), the
    /// sheet drifts slowly in time, and the strongest exiting streams punch small
    /// disturbances into the plunge pool so the waterfall drives real waves below it.
    pub fn advance_waterfall_flow(&mut self, dt: f32) {
        if self.scene_kind != WaterSceneKind::Cenote {
            return;
        }
        let vw = self.view_w;
        let vh = self.view_h;
        let cx = WATERFALL_X;
        let y0 = (WATERFALL_TOP_Y as usize).min(vh - 1);
        let y1 = (WATERFALL_BOT_Y as usize).min(vh - 1);
        let x0 = (cx - WATERFALL_HALF_W - 2.0).max(0.0).floor() as usize;
        let x1 = ((cx + WATERFALL_HALF_W + 2.0).ceil() as usize).min(vw - 1);
        // Tiny test grids may not contain the waterfall box at all.
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let t = self.elapsed;
        let tick = (dt * SIM_FIXED_HZ as f32).clamp(0.0, 4.0);

        // 1. Advect the stream energy one pixel down per tick (≈60 px/s). A broad sideways
        //    blend keeps the curtain made of smooth, readable ribbons (~4-10 px wide) that
        //    sway gently as they descend — the same flat water bands as the pool, flowing down.
        for y in (y0 + 1..=y1).rev() {
            let depth = (y - y0) as f32 / (y1 - y0).max(1) as f32;
            let sway = ((y as f32 * 0.26 + t * 2.2).sin() * 0.9).round() as i32;
            for x in x0..=x1 {
                let sx = (x as i32 + sway).clamp(x0 as i32, x1 as i32) as usize;
                let up = (y - 1) * vw + sx;
                let ul = (y - 1) * vw + sx.saturating_sub(1);
                let ur = (y - 1) * vw + (sx + 1).min(vw - 1);
                let blend = 0.50 * self.wf_flow[up]
                    + 0.25 * self.wf_flow[ul]
                    + 0.25 * self.wf_flow[ur];
                let wob = (value_noise2(x as f32 * 0.15 + t * 1.1, y as f32 * 0.085 - t * 2.9)
                    - 0.5)
                    * 0.11
                    * depth;
                self.wf_flow[y * vw + x] = (blend + wob).clamp(0.0, 1.0);
            }
        }

        // 2. Source: a few broad rivulets spilling over the lip, fading toward the carved
        //    edges (low-frequency noise only, so the sheet stays smooth and band-readable).
        for x in x0..=x1 {
            let u = (x as f32 + 0.5 - cx) / WATERFALL_HALF_W;
            let edge = (1.0 - u.abs()).clamp(0.0, 1.0);
            let n1 = value_noise2(x as f32 * 0.085 + t * 0.9, t * 0.8);
            let n2 = value_noise2(x as f32 * 0.19 - t * 1.3, 7.7 + t * 1.2);
            let n3 = value_noise2(x as f32 * 0.045 + t * 0.5, 3.3);
            let src = edge * (0.26 + 0.42 * n1 + 0.24 * n2 + 0.16 * n3);
            self.wf_flow[y0 * vw + x] = src.clamp(0.0, 1.0);
        }

        // 3. Couple the cascade to the pool: the strongest streams leaving the foot punch
        //    small live disturbances into the PDE (on top of the timed impact dabs).
        for x in x0..=x1 {
            let f = self.wf_flow[y1 * vw + x];
            if f > 0.55 && self.next_rand_f32() < (f - 0.45) * 0.10 * tick {
                let vx = x as f32 + 0.5;
                let vy = WATERFALL_BOT_Y + 2.4 + self.next_rand_f32() * 2.2;
                self.inject_disturbance_view(vx, vy, 2.2 + 1.2 * f, -0.35 - 0.45 * f);
            }
        }
        self.wf_dirty = true;
    }

    /// Live waterfall falling-stream energy (`0..1`) at a view position, for the particle
    /// system to aim spray, mist and impact crowns at the strongest falling streams.
    /// Zero off the Cenote fall (and in every other scene).
    pub fn waterfall_flow_view(&self, vx: f32, vy: f32) -> f32 {
        if self.scene_kind != WaterSceneKind::Cenote {
            return 0.0;
        }
        let ix = vx.floor() as i32;
        let iy = vy.floor() as i32;
        if ix < 0 || iy < 0 || ix as usize >= self.view_w || iy as usize >= self.view_h {
            return 0.0;
        }
        self.wf_flow[iy as usize * self.view_w + ix as usize]
    }

    /// Injects a broad open-ocean ground swell into the PDE: a long crest with a trailing
    /// trough that rolls **upward** across the frame (the `prev` copy is shifted up so the
    /// wave equation carries it toward the top sponge). `crest_up` is the crest's distance
    /// above the bottom edge (view px), `wavelength` the crest-to-trough spacing and
    /// `strength` the PDE height amplitude.
    pub fn inject_ocean_swell(&mut self, crest_up: f32, wavelength: f32, strength: f32, seed: u32) {
        let w = self.width;
        let h = self.height;
        let view_w = self.view_w as f32;
        let view_h = self.view_h as f32;
        let sx_ratio = w as f32 / view_w;
        let sy_ratio = h as f32 / view_h;
        let seed_f = seed as f32;
        let crest_sigma = 7.5_f32;
        let trough_sigma = 11.0_f32;
        let trough_gain = 0.58_f32;
        let up_shift = 1.1_f32;
        let prof = |d: f32| -> f32 {
            let dc = d / crest_sigma;
            let dt = (d - wavelength * 0.5) / trough_sigma;
            strength * ((-dc * dc).exp() - trough_gain * (-dt * dt).exp())
        };
        for x in 0..w {
            let vx = (x as f32 + 0.5) / sx_ratio;
            // Long rolling swell sections with soft gaps along the crest.
            let n1 = value_noise2(vx * 0.010 + seed_f * 1.37, 2.3 + seed_f * 0.61);
            let n2 = value_noise2(vx * 0.026 + 3.1 + seed_f * 0.47, 7.9);
            let env = smoothstep_f(0.28, 0.58, 0.70 * n1 + 0.36 * n2);
            let amp = 0.38 + 0.62 * env;
            let curve = 4.5 * ((vx * 0.012 + 0.4 + seed_f * 1.3).sin())
                + 2.4 * ((vx * 0.027 - 0.7 + seed_f * 0.9).sin())
                + 1.6 * ((vx * 0.055 + seed_f * 2.1).sin());
            let crest = crest_up + curve;
            let y0 = ((view_h - (crest + wavelength * 0.5 + 32.0)) * sy_ratio)
                .floor()
                .max(0.0) as usize;
            let y1 = (((view_h - (crest - 32.0)) * sy_ratio).ceil())
                .clamp(0.0, (h - 1) as f32) as usize;
            if y0 > y1 || y0 >= h {
                continue;
            }
            for y in y0..=y1 {
                let idx = y * w + x;
                if self.solid[idx] {
                    continue;
                }
                let vy = (y as f32 + 0.5) / sy_ratio;
                let up = view_h - vy;
                let d = up - crest;
                let add_c = prof(d) * amp;
                let add_p = prof(d + up_shift) * amp;
                if add_c.abs() < 0.002 && add_p.abs() < 0.002 {
                    continue;
                }
                self.curr[idx] = (self.curr[idx] + add_c).clamp(-6.0, 6.0);
                self.prev[idx] = (self.prev[idx] + add_p).clamp(-6.0, 6.0);
            }
        }
    }

    /// Advances the open-ocean ground-swell clock: one broad swell rolls up the frame at a
    /// semi-regular cadence with varying wavelength, strength and a gently bent crest.
    pub fn advance_ocean_swell_clock(&mut self, dt: f32) {
        self.ocean_swell_timer -= dt;
        if self.ocean_swell_timer > 0.0 {
            return;
        }
        self.ocean_swell_timer = OCEAN_SWELL_PERIOD_SECS * (0.82 + 0.40 * self.next_rand_f32());
        let strength = OCEAN_SWELL_AMPLITUDE * (0.84 + 0.28 * self.next_rand_f32());
        let crest_up = OCEAN_SWELL_START_MIN
            + self.next_rand_f32() * (OCEAN_SWELL_START_MAX - OCEAN_SWELL_START_MIN);
        let wavelength = OCEAN_SWELL_LENGTH_PX * (0.86 + 0.32 * self.next_rand_f32());
        let seed = 1 + (self.ocean_swell_seq % 7);
        self.ocean_swell_seq = self.ocean_swell_seq.wrapping_add(1);
        self.inject_ocean_swell(crest_up, wavelength, strength, seed);
    }

    pub fn inject_wake_segment(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        radius: f32,
        strength: f32,
    ) {
        let dx = (x1 - x0) as f32;
        let dy = (y1 - y0) as f32;
        let dist = (dx * dx + dy * dy).sqrt();
        let steps = (dist / 1.5).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let px = x0 as f32 + dx * t;
            let py = y0 as f32 + dy * t;
            self.inject_disturbance(px, py, radius, strength);
        }
    }

    /// Advances the damped anisotropic 9-point wave PDE by one fixed substep.
    pub fn step_physics_substep(&mut self, cfg: &WaterConfig) {
        let w = self.width;
        let h = self.height;
        let base_speed = cfg.wave_speed.clamp(0.05, 0.90);
        let shallow_min = cfg.shallow_speed_factor.clamp(0.15, 1.0);
        let base_damping = cfg.damping.clamp(0.85, 0.9995);
        // Beach surf waves must survive the long shoreward run & stay lively in the surf zone;
        // open-ocean ground swells travel the full frame; thick stagnant swamp water damps
        // ripples noticeably faster.
        let damping = match self.scene_kind {
            WaterSceneKind::Beach => base_damping.max(0.9982),
            WaterSceneKind::Ocean => base_damping.max(0.9984),
            WaterSceneKind::Swamp => base_damping.min(0.992),
            _ => base_damping,
        };
        let refl = cfg.boundary_reflectivity.clamp(0.0, 1.0);
        let is_beach = self.scene_kind == WaterSceneKind::Beach;
        let y_scale = cfg.perspective_y_scale.clamp(0.35, 1.0);
        let y_ratio_sq = y_scale * y_scale;

        // Active-region bounds. The stencil only moves energy one cell per substep, so
        // find the bounding box of every nonzero wave/foam cell, pad it by one cell, and
        // run the physics only inside it. Outside the box curr/prev/foam are exactly zero
        // and stay zero (writing `prev[idx] = next` there would write 0 over 0). In the
        // open world the water field is calm almost everywhere, so this turns the full
        // grid stencil into a cheap zero scan when nothing is moving.
        let mut ax0 = w;
        let mut ax1 = 0usize;
        let mut ay0 = h;
        let mut ay1 = 0usize;
        for buf in [&self.curr, &self.prev, &self.foam] {
            for y in 0..h {
                let row = &buf[y * w..(y + 1) * w];
                if let Some(first) = row.iter().position(|&v| v != 0.0) {
                    let last = row.iter().rposition(|&v| v != 0.0).unwrap_or(first);
                    ax0 = ax0.min(first);
                    ax1 = ax1.max(last + 1);
                    ay0 = ay0.min(y);
                    ay1 = ay1.max(y + 1);
                }
            }
        }
        if ax0 >= ax1 || ay0 >= ay1 {
            // Completely calm: every cell (including solid ones) already holds zeros.
            return;
        }
        let x0 = ax0.saturating_sub(1);
        let y0 = ay0.saturating_sub(1);
        let x1 = (ax1 + 1).min(w);
        let y1 = (ay1 + 1).min(h);

        for y in y0..y1 {
            for x in x0..x1 {
                let idx = y * w + x;
                if self.solid[idx] {
                    self.prev[idx] = 0.0;
                    self.foam[idx] = 0.0;
                    continue;
                }

                let c = self.curr[idx];
                let p = self.prev[idx];

                let sample = |nx: isize, ny: isize| -> f32 {
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        return c * refl;
                    }
                    let n_idx = ny as usize * w + nx as usize;
                    if self.solid[n_idx] {
                        if is_beach {
                            c * self.solid_refl[n_idx]
                        } else {
                            c * refl
                        }
                    } else {
                        self.curr[n_idx]
                    }
                };

                let ix = x as isize;
                let iy = y as isize;

                let hl = sample(ix - 1, iy);
                let hr = sample(ix + 1, iy);
                let hu = sample(ix, iy - 1);
                let hd = sample(ix, iy + 1);
                let hul = sample(ix - 1, iy - 1);
                let hur = sample(ix + 1, iy - 1);
                let hdl = sample(ix - 1, iy + 1);
                let hdr = sample(ix + 1, iy + 1);

                let d2x = (5.0 / 6.0) * (hl - 2.0 * c + hr)
                    + (1.0 / 12.0) * ((hul - 2.0 * hu + hur) + (hdl - 2.0 * hd + hdr));
                let d2y = (5.0 / 6.0) * (hu - 2.0 * c + hd)
                    + (1.0 / 12.0) * ((hul - 2.0 * hl + hdl) + (hur - 2.0 * hr + hdr));
                let laplacian = 0.3 * (d2x + y_ratio_sq * d2y);

                let speed_sq =
                    (base_speed * (shallow_min + (1.0 - shallow_min) * self.depth[idx])).min(0.82);

                let next = (damping * (2.0 * c - damping * p + speed_sq * laplacian))
                    .clamp(-6.0, 6.0);

                let vertical_speed = (next - c).abs();
                let shore_boost = if self.depth[idx] < 0.24 { 1.45 } else { 1.0 };
                let mut splash_energy = vertical_speed * shore_boost;
                if is_beach {
                    // Whitewater where a wave slams solid rock / cliffs (reflections & collisions).
                    let mut near_solid = false;
                    for (ox, oy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                        let nx = ix + ox;
                        let ny = iy + oy;
                        if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                            near_solid = true;
                        } else if self.solid[ny as usize * w + nx as usize] {
                            near_solid = true;
                        }
                    }
                    if near_solid {
                        splash_energy *= 1.85;
                    }
                    // Breaking crests in the shallows.
                    if self.depth[idx] < 0.28 {
                        splash_energy *= 1.30;
                    }
                    if splash_energy > 0.105 {
                        self.foam[idx] =
                            (self.foam[idx] + (splash_energy - 0.105) * 1.25).min(1.0);
                    }
                    // Fading whitewater trails behind crests.
                    self.foam[idx] *= 0.980;
                } else {
                    let splash_energy = vertical_speed * shore_boost;
                    if splash_energy > 0.34 {
                        self.foam[idx] =
                            (self.foam[idx] + (splash_energy - 0.34) * 0.62).min(1.0);
                    }
                    self.foam[idx] *= 0.962;
                }

                self.prev[idx] = next;
            }
        }

        std::mem::swap(&mut self.curr, &mut self.prev);

        // Beach: soft absorbing sponge along the open-sea edge so outgoing/reflected swells
        // leave the bay instead of bouncing straight back off the bottom of the screen.
        if is_beach {
            let sponge = 8.min(h);
            for y in (h - sponge)..h {
                let t = (y - (h - sponge)) as f32 / sponge as f32;
                let k = 1.0 - 0.34 * t * t;
                for x in 0..w {
                    let idx = y * w + x;
                    self.curr[idx] *= k;
                    self.prev[idx] *= k;
                }
            }
        }

        // Open Ocean: soft absorbing sponge along the top edge so ground swells that roll
        // off the far side of the frame are heavily damped instead of bouncing back down.
        if self.scene_kind == WaterSceneKind::Ocean {
            let sponge = 8.min(h);
            for y in 0..sponge {
                let t = (sponge - y) as f32 / sponge as f32;
                let k = 1.0 - 0.34 * t * t;
                for x in 0..w {
                    let idx = y * w + x;
                    self.curr[idx] *= k;
                    self.prev[idx] *= k;
                }
            }
        }

        // Semi-Lagrangian downstream advection for flowing scenes (River):
        // gently carries ripples, wakes, and transient splash foam along the vector field.
        if self.scene_kind == WaterSceneKind::River {
            let max_shift = RIVER_PDE_ADVECT_SCALE.clamp(0.0, 0.35);
            let curr_src = self.curr.clone();
            let prev_src = self.prev.clone();
            let foam_src = self.foam.clone();

            let sample_bilin = |buf: &[f32], sx: f32, sy: f32, fallback: f32| -> f32 {
                let x0 = sx.floor() as isize;
                let y0 = sy.floor() as isize;
                let fx = sx - x0 as f32;
                let fy = sy - y0 as f32;
                let mut acc = 0.0_f32;
                let mut w_sum = 0.0_f32;
                for (ox, oy, wt) in [
                    (0isize, 0isize, (1.0 - fx) * (1.0 - fy)),
                    (1, 0, fx * (1.0 - fy)),
                    (0, 1, (1.0 - fx) * fy),
                    (1, 1, fx * fy),
                ] {
                    let nx = x0 + ox;
                    let ny = y0 + oy;
                    if nx >= 0 && ny >= 0 && nx < w as isize && ny < h as isize {
                        let ni = ny as usize * w + nx as usize;
                        if !self.solid[ni] {
                            acc += buf[ni] * wt;
                            w_sum += wt;
                        }
                    }
                }
                if w_sum > 0.001 { acc / w_sum } else { fallback }
            };

            for y in 0..h {
                for x in 0..w {
                    let idx = y * w + x;
                    if self.solid[idx] {
                        continue;
                    }
                    let spd = self.flow_speed[idx];
                    if spd < 0.02 {
                        continue;
                    }
                    let sx = x as f32 - self.flow_x[idx] * max_shift;
                    let sy = y as f32 - self.flow_y[idx] * max_shift;
                    // Blend lightly with unadvected value to avoid numerical dissipation on sharp ripples
                    let blend = 0.62 * spd.clamp(0.0, 1.0);
                    self.curr[idx] = curr_src[idx] * (1.0 - blend)
                        + sample_bilin(&curr_src, sx, sy, curr_src[idx]) * blend;
                    self.prev[idx] = prev_src[idx] * (1.0 - blend)
                        + sample_bilin(&prev_src, sx, sy, prev_src[idx]) * blend;
                    self.foam[idx] = foam_src[idx] * (1.0 - blend)
                        + sample_bilin(&foam_src, sx, sy, foam_src[idx]) * blend;
                }
            }
        }
    }

    pub fn next_rand_f32(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        ((x >> 40) as f32) / ((1u64 << 24) as f32)
    }

    /// Stamps underwater bed dressing (weed / seagrass tufts, sunken leaves, seabed shells)
    /// onto shallow-to-mid Water pixels after the main terrain paint. Only pixels the shader
    /// actually reveals as bed are touched, and the beach's starfish stay protected.
    fn stamp_bed_dressing(&mut self, style: BedStyle) {
        let p = bed_palette(style);
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        let (weed_cw, weed_ch, weed_prob, weed_max_h, seed) = match style {
            BedStyle::River => (27, 19, 0.16_f32, 6_i32, 101_i32),
            BedStyle::Pond => (25, 17, 0.22_f32, 9_i32, 211_i32),
            BedStyle::Beach => (27, 17, 0.14_f32, 7_i32, 307_i32),
            BedStyle::Cenote => (24, 17, 0.20_f32, 8_i32, 409_i32),
            BedStyle::Swamp => (29, 19, 0.12_f32, 6_i32, 503_i32),
        };
        // Swaying-look weed / seagrass tufts rooted on the bed.
        let cx_n = (vw + weed_cw - 1) / weed_cw;
        let cy_n = (vh + weed_ch - 1) / weed_ch;
        for cy in 0..cy_n {
            for cx in 0..cx_n {
                if hash2(cx * 7 + seed, cy * 5 - seed) > weed_prob {
                    continue;
                }
                let base_x = cx * weed_cw
                    + 2
                    + (hash2(cx * 3 + seed + 1, cy * 3 - seed + 2) * (weed_cw - 4) as f32) as i32;
                let base_y = cy * weed_ch
                    + weed_ch / 2
                    + (hash2(cx + seed + 9, cy - seed + 4) * (weed_ch / 2 - 2) as f32) as i32;
                let Some(base_idx) = bed_water_idx(self, base_x, base_y) else {
                    continue;
                };
                if self.view_depth[base_idx] > 0.37 {
                    continue;
                }
                let blades = 2 + (hash2(cx + seed + 31, cy + seed + 17) * 3.0) as i32;
                for b in 0..blades {
                    let off = b - blades / 2;
                    let bx = base_x + off * 2
                        + (hash2(cx + b * 13 + seed, cy - b * 7) * 2.0) as i32
                        - 1;
                    let hgt = 3 + (hash2(cx * 5 + b * 17 + seed, cy * 3 - b * 11)
                        * weed_max_h as f32) as i32;
                    let lean = hash2(cx + b * 29 + seed, cy + b * 3) * 2.0 - 1.0;
                    for k in 0..hgt {
                        let t = k as f32 / hgt.max(1) as f32;
                        let px = bx + (t * t * lean * 1.8).round() as i32;
                        let py = base_y - k;
                        if let Some(idx) = bed_water_idx(self, px, py) {
                            let col = if k + 1 == hgt {
                                p.weed_hi
                            } else if k * 2 < hgt {
                                p.weed_lo
                            } else {
                                p.weed_mid
                            };
                            self.terrain_rgba[idx] = col;
                        }
                    }
                }
            }
        }
        // Fallen leaves (still basins / river) or tiny seabed shells (beach).
        let (dcw, dch, dprob) = match style {
            BedStyle::Beach => (19, 13, 0.34_f32),
            BedStyle::River => (29, 21, 0.18_f32),
            BedStyle::Pond => (31, 23, 0.26_f32),
            BedStyle::Cenote => (33, 23, 0.20_f32),
            BedStyle::Swamp => (37, 25, 0.14_f32),
        };
        let dnx = (vw + dcw - 1) / dcw;
        let dny = (vh + dch - 1) / dch;
        for cy in 0..dny {
            for cx in 0..dnx {
                if hash2(cx * 11 - seed, cy * 13 + seed) > dprob {
                    continue;
                }
                let px = cx * dcw
                    + 2
                    + (hash2(cx * 5 + seed + 7, cy * 7 - seed + 3) * (dcw - 4) as f32) as i32;
                let py = cy * dch
                    + 2
                    + (hash2(cx + seed + 21, cy - seed + 11) * (dch - 4) as f32) as i32;
                let Some(idx) = bed_water_idx(self, px, py) else {
                    continue;
                };
                if self.view_depth[idx] > 0.40 {
                    continue;
                }
                if style == BedStyle::Beach {
                    let cur = self.terrain_rgba[idx];
                    if cur == STARFISH_CORAL || cur == STARFISH_HI {
                        continue;
                    }
                    let vi = (hash2(cx + seed + 3, cy - seed + 5) * 2.999) as usize;
                    self.terrain_rgba[idx] = p.shell_cols[vi.min(2)];
                    if let Some(idx2) = bed_water_idx(self, px + 1, py) {
                        let c2 = self.terrain_rgba[idx2];
                        if c2 != STARFISH_CORAL && c2 != STARFISH_HI {
                            self.terrain_rgba[idx2] = p.shell_cols[(vi + 1).min(2)];
                        }
                    }
                } else {
                    // 3-pixel sunken leaf
                    self.terrain_rgba[idx] = p.leaf_hi;
                    if let Some(idx2) = bed_water_idx(self, px - 1, py + 1) {
                        self.terrain_rgba[idx2] = p.leaf_lo;
                    }
                    if let Some(idx3) = bed_water_idx(self, px + 1, py) {
                        self.terrain_rgba[idx3] = p.leaf_lo;
                    }
                }
            }
        }
    }

    /// Paints crisp cel-shaded floating lily pads with true open-water wedge cutouts, radial
    /// veins, optional companion buds, and sculpted multi-petal lotus/water-lily blossoms.
    /// Pixels inside the notch remain `TileKind::Water` so animated water shows through.
    fn paint_lily_pads(
        &mut self,
        lilies: &[(f32, f32, f32, f32, bool)],
        bloom: LilyBloom,
        seed_base: i32,
    ) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        let (bl_hi, bl_mid, bl_shad, core_hi, core_lo) = match bloom {
            LilyBloom::PinkLotus => (
                [255, 224, 234, 255],
                [246, 166, 192, 255],
                [206, 110, 148, 255],
                [255, 228, 116, 255],
                [226, 166, 62, 255],
            ),
            LilyBloom::CreamLily => (
                [255, 252, 240, 255],
                [240, 228, 200, 255],
                [198, 186, 166, 255],
                [254, 218, 96, 255],
                [218, 152, 54, 255],
            ),
            LilyBloom::GoldenLily => (
                [255, 242, 166, 255],
                [242, 200, 92, 255],
                [192, 140, 56, 255],
                [255, 250, 210, 255],
                [210, 128, 48, 255],
            ),
        };
        const PAD_SUN: [u8; 4] = [156, 218, 112, 255];
        const PAD_HI: [u8; 4] = [118, 192, 96, 255];
        const PAD_MID: [u8; 4] = [58, 138, 76, 255];
        const PAD_SHAD: [u8; 4] = [38, 102, 66, 255];
        const PAD_RIM: [u8; 4] = [24, 64, 48, 255];

        for (i, &(cx, cy, lrx, lry, has_flower)) in lilies.iter().enumerate() {
            let notch_ang = (hash2(seed_base + i as i32 * 13, 7) - 0.5) * 2.2;
            let (ca, sa) = (notch_ang.cos(), notch_ang.sin());
            let x0 = (cx - lrx - 1.5).floor().max(0.0) as i32;
            let x1 = (cx + lrx + 1.5).ceil().min((vw - 1) as f32) as i32;
            let y0 = (cy - lry - 1.5).floor().max(0.0) as i32;
            let y1 = (cy + lry + 1.5).ceil().min((vh - 1) as f32) as i32;

            for y in y0..=y1 {
                for x in x0..=x1 {
                    let idx = self.vidx(x as usize, y as usize);
                    if self.view_kinds[idx] != TileKind::Water {
                        continue;
                    }
                    let nx = (x as f32 - cx) / lrx;
                    let ny = (y as f32 - cy) / lry;
                    let ang = ny.atan2(nx);
                    // Subtle organic scallop around the outer pad edge
                    let edge_r = 1.0 + 0.045 * (ang * 6.0 + i as f32 * 1.9).sin();
                    let r2 = (nx * nx + ny * ny) / (edge_r * edge_r);
                    if r2 > 1.0 {
                        continue;
                    }
                    // True open-water V-notch rotated per pad
                    let rx = nx * ca + ny * sa;
                    let ry = -nx * sa + ny * ca;
                    if rx > 0.08 && ry.abs() < 0.09 + 0.34 * rx {
                        continue;
                    }

                    let mut c = PAD_MID;
                    if r2 > 0.72 {
                        c = PAD_RIM;
                    } else if nx + ny < -0.50 {
                        c = PAD_SUN;
                    } else if nx + ny < -0.14 {
                        c = PAD_HI;
                    } else if nx + ny > 0.38 {
                        c = PAD_SHAD;
                    }
                    // Subtle radial veins fanning from the notch heart
                    if r2 > 0.14 && r2 < 0.68 {
                        let v = (ang * 4.5 + i as f32 * 0.7).sin();
                        if v > 0.91 {
                            c = PAD_SHAD;
                        } else if v < -0.92 && nx + ny < 0.05 {
                            c = PAD_SUN;
                        }
                    }

                    if has_flower {
                        let fr = (nx * nx + ny * ny).sqrt();
                        let petals = match bloom {
                            LilyBloom::PinkLotus => 6.0,
                            LilyBloom::CreamLily => 5.0,
                            LilyBloom::GoldenLily => 5.0,
                        };
                        let petal_len = 0.42 + 0.22 * (ang * petals + 0.35 + i as f32).cos();
                        if fr < 0.13 {
                            c = if nx + ny < 0.0 { core_hi } else { core_lo };
                        } else if fr < petal_len {
                            let side = nx * 0.68 + ny * 0.72;
                            c = if side < -0.12 {
                                bl_hi
                            } else if side > 0.22 {
                                bl_shad
                            } else {
                                bl_mid
                            };
                        } else if fr < petal_len + 0.09 && ny > 0.0 {
                            // Tiny cool petal contact shade on the pad beneath the bloom
                            c = PAD_SHAD;
                        }
                    }

                    self.view_kinds[idx] = TileKind::LilyPad;
                    self.terrain_rgba[idx] = c;
                }
            }
        }
    }

    /// Paints shoreline/emergent reed beds with curving blade leaves, velvety brown cattails,
    /// blue-flag water irises, pickerelweed spikes, or white arrowhead blossoms.
    /// Water-side pixels become `TileKind::LilyPad` (crisp above water, passable & non-blocking).
    fn paint_reed_bed(
        &mut self,
        cx: f32,
        cy: f32,
        spread_x: f32,
        spread_y: f32,
        count: i32,
        style: ReedStyle,
        seed: i32,
    ) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const REED_HI: [u8; 4] = [174, 214, 112, 255];
        const REED_MID: [u8; 4] = [104, 166, 86, 255];
        const REED_SHAD: [u8; 4] = [56, 114, 68, 255];
        const REED_BASE: [u8; 4] = [32, 72, 54, 255];
        const CAT_HI: [u8; 4] = [184, 118, 66, 255];
        const CAT_MID: [u8; 4] = [134, 82, 48, 255];
        const CAT_SHAD: [u8; 4] = [80, 48, 34, 255];
        const IRIS_HI: [u8; 4] = [166, 186, 250, 255];
        const IRIS_MID: [u8; 4] = [96, 120, 224, 255];
        const IRIS_SHAD: [u8; 4] = [58, 68, 152, 255];
        const PICK_HI: [u8; 4] = [212, 168, 246, 255];
        const PICK_MID: [u8; 4] = [148, 102, 206, 255];
        const PICK_SHAD: [u8; 4] = [92, 58, 140, 255];
        const ARR_HI: [u8; 4] = [252, 252, 242, 255];
        const ARR_MID: [u8; 4] = [216, 228, 214, 255];

        let can_paint = |k: TileKind| -> bool {
            matches!(k, TileKind::Water | TileKind::Grass | TileKind::DrySand | TileKind::WetSand)
        };

        for i in 0..count {
            let s = seed + i * 17;
            let r1 = hash2(s, 1);
            let r2 = hash2(s, 2);
            let r3 = hash2(s, 3);
            let r4 = hash2(s, 4);
            let r5 = hash2(s, 5);
            let bx = cx + (r1 - 0.5) * spread_x * 2.0;
            let by = cy + (r2 - 0.5) * spread_y * 2.0;
            let bix = bx.round() as i32;
            let biy = by.round() as i32;
            if bix < 1 || biy < 1 || bix >= vw - 1 || biy >= vh - 1 {
                continue;
            }
            if !can_paint(self.view_kinds[self.vidx(bix as usize, biy as usize)]) {
                continue;
            }

            let hgt = match style {
                ReedStyle::CattailIris => 7.0 + r3 * 8.0,
                ReedStyle::TropicalSedge => 6.0 + r3 * 7.0,
                ReedStyle::SwampIris => 6.0 + r3 * 6.5,
            };
            let lean = (r4 - 0.5) * 3.8;
            let steps = hgt.ceil() as i32;
            let head_kind = match style {
                ReedStyle::CattailIris => {
                    if r5 < 0.42 {
                        1u8 // cattail
                    } else if r5 < 0.62 {
                        2u8 // blue-flag iris
                    } else {
                        0u8
                    }
                }
                ReedStyle::TropicalSedge => {
                    if r5 < 0.34 {
                        3u8 // white arrowhead bloom
                    } else {
                        0u8
                    }
                }
                ReedStyle::SwampIris => {
                    if r5 < 0.68 {
                        4u8 // pickerelweed / swamp iris spike
                    } else {
                        0u8
                    }
                }
            };

            let mut tip: Option<(i32, i32)> = None;
            for step in 0..=steps {
                let u = step as f32 / steps.max(1) as f32;
                let sx = (bx + lean * u * u + (step as f32 * 0.75 + r4 * 5.0).sin() * 0.35).round() as i32;
                let sy = (by - step as f32).round() as i32;
                if sx < 1 || sy < 1 || sx >= vw - 1 || sy >= vh - 1 {
                    break;
                }
                let ix = self.vidx(sx as usize, sy as usize);
                let k = self.view_kinds[ix];
                if !can_paint(k) {
                    break;
                }
                if k == TileKind::Water {
                    self.view_kinds[ix] = TileKind::LilyPad;
                }
                self.terrain_rgba[ix] = if step == 0 {
                    REED_BASE
                } else if u > 0.62 && r1 > 0.32 {
                    REED_HI
                } else if u > 0.28 {
                    REED_MID
                } else {
                    REED_SHAD
                };
                if step >= steps - 1 {
                    tip = Some((sx, sy));
                }
            }

            if let Some((tx, ty)) = tip {
                match head_kind {
                    1 => {
                        // Velvety 2x4 cattail head + 1px sunlit tip spike
                        for dy in 0..4i32 {
                            for dx in 0..2i32 {
                                let hx = tx + dx;
                                let hy = ty + dy + 1;
                                if hx < 1 || hy < 1 || hx >= vw - 1 || hy >= vh - 1 {
                                    continue;
                                }
                                let ix = self.vidx(hx as usize, hy as usize);
                                if can_paint(self.view_kinds[ix]) {
                                    if self.view_kinds[ix] == TileKind::Water {
                                        self.view_kinds[ix] = TileKind::LilyPad;
                                    }
                                    self.terrain_rgba[ix] = if dy == 3 {
                                        CAT_SHAD
                                    } else if dx == 0 {
                                        CAT_HI
                                    } else {
                                        CAT_MID
                                    };
                                }
                            }
                        }
                        if ty >= 1 {
                            let ix = self.vidx(tx as usize, (ty - 1) as usize);
                            if can_paint(self.view_kinds[ix]) {
                                if self.view_kinds[ix] == TileKind::Water {
                                    self.view_kinds[ix] = TileKind::LilyPad;
                                }
                                self.terrain_rgba[ix] = REED_HI;
                            }
                        }
                    }
                    2 => {
                        // Blue-flag water iris cluster (3-4 crisp cel petals)
                        for &(ox, oy, col) in &[
                            (-1i32, 0i32, IRIS_HI),
                            (0, -1, IRIS_HI),
                            (1, 0, IRIS_MID),
                            (0, 0, IRIS_MID),
                            (0, 1, IRIS_SHAD),
                        ] {
                            let hx = tx + ox;
                            let hy = ty + oy;
                            if hx < 1 || hy < 1 || hx >= vw - 1 || hy >= vh - 1 {
                                continue;
                            }
                            let ix = self.vidx(hx as usize, hy as usize);
                            if can_paint(self.view_kinds[ix]) {
                                if self.view_kinds[ix] == TileKind::Water {
                                    self.view_kinds[ix] = TileKind::LilyPad;
                                }
                                self.terrain_rgba[ix] = col;
                            }
                        }
                    }
                    3 => {
                        // Crisp white arrowhead blossom
                        for &(ox, oy, col) in &[
                            (0i32, -1i32, ARR_HI),
                            (-1, 0, ARR_HI),
                            (1, 0, ARR_MID),
                            (0, 0, [252, 218, 108, 255]),
                        ] {
                            let hx = tx + ox;
                            let hy = ty + oy;
                            if hx < 1 || hy < 1 || hx >= vw - 1 || hy >= vh - 1 {
                                continue;
                            }
                            let ix = self.vidx(hx as usize, hy as usize);
                            if can_paint(self.view_kinds[ix]) {
                                if self.view_kinds[ix] == TileKind::Water {
                                    self.view_kinds[ix] = TileKind::LilyPad;
                                }
                                self.terrain_rgba[ix] = col;
                            }
                        }
                    }
                    4 => {
                        // Tall tapered violet-indigo pickerelweed flower spike
                        for &(ox, oy, col) in &[
                            (0i32, -2i32, PICK_HI),
                            (0, -1, PICK_HI),
                            (-1, 0, PICK_MID),
                            (0, 0, PICK_MID),
                            (1, 0, PICK_SHAD),
                            (0, 1, PICK_SHAD),
                        ] {
                            let hx = tx + ox;
                            let hy = ty + oy;
                            if hx < 1 || hy < 1 || hx >= vw - 1 || hy >= vh - 1 {
                                continue;
                            }
                            let ix = self.vidx(hx as usize, hy as usize);
                            if can_paint(self.view_kinds[ix]) {
                                if self.view_kinds[ix] == TileKind::Water {
                                    self.view_kinds[ix] = TileKind::LilyPad;
                                }
                                self.terrain_rgba[ix] = col;
                            }
                        }
                    }
                    _ => {}
                }
            }

            // Arching low side leaf blade sprouting near the base
            if steps > 4 {
                let dir = if r4 >= 0.5 { 1.0 } else { -1.0 };
                for step in 1..=3i32 {
                    let lx = (bx + dir * step as f32 * 0.9).round() as i32;
                    let ly = (by - step as f32 * 0.85).round() as i32;
                    if lx < 1 || ly < 1 || lx >= vw - 1 || ly >= vh - 1 {
                        continue;
                    }
                    let ix = self.vidx(lx as usize, ly as usize);
                    if can_paint(self.view_kinds[ix]) {
                        if self.view_kinds[ix] == TileKind::Water {
                            self.view_kinds[ix] = TileKind::LilyPad;
                        }
                        self.terrain_rgba[ix] = if step == 3 {
                            REED_HI
                        } else if step == 2 {
                            REED_MID
                        } else {
                            REED_SHAD
                        };
                    }
                }
            }
        }
    }

    /// Paints a lush 3/4 top-down arching bank fern rosette on land tiles (`Grass`, `DrySand`,
    /// `WetSand`, or `CliffTop`).
    fn paint_bank_fern(&mut self, cx: f32, cy: f32, radius: f32, fronds: i32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const FERN_HI: [u8; 4] = [148, 212, 108, 255];
        const FERN_MID: [u8; 4] = [78, 152, 78, 255];
        const FERN_SHAD: [u8; 4] = [38, 92, 62, 255];
        const FERN_OUT: [u8; 4] = [20, 52, 42, 255];

        let ok_land = |k: TileKind| -> bool {
            matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand | TileKind::CliffTop)
        };

        for f in 0..fronds {
            let base_ang = (f as f32 / fronds.max(1) as f32) * std::f32::consts::TAU
                + (hash2(seed + f * 7, 3) - 0.5) * 0.45;
            let len = radius * (0.72 + 0.34 * hash2(seed + f * 11, 5));
            let steps = (len * 1.4).ceil() as i32;
            for step in 0..=steps {
                let u = step as f32 / steps.max(1) as f32;
                let dx = base_ang.cos() * len * u;
                let dy = base_ang.sin() * len * u * 0.68 - (u * (1.0 - u)) * 3.0;
                let px = (cx + dx).round() as i32;
                let py = (cy + dy).round() as i32;
                if px < 1 || py < 1 || px >= vw - 1 || py >= vh - 1 {
                    continue;
                }
                let ix = self.vidx(px as usize, py as usize);
                if !ok_land(self.view_kinds[ix]) {
                    continue;
                }
                let lit = -(dx * 0.55 + dy * 0.75) + u * 2.4;
                self.terrain_rgba[ix] = if u < 0.16 {
                    FERN_OUT
                } else if lit > 1.8 {
                    FERN_HI
                } else if lit < -1.0 {
                    FERN_SHAD
                } else {
                    FERN_MID
                };
                // Tiny leaflet shoulders midway down each frond
                if (0.28..=0.72).contains(&u) && step % 2 == 0 {
                    let ox = (-base_ang.sin()).round() as i32;
                    let oy = (base_ang.cos() * 0.68).round() as i32;
                    for sgn in [-1i32, 1i32] {
                        let lx = px + ox * sgn;
                        let ly = py + oy * sgn;
                        if lx >= 1 && ly >= 1 && lx < vw - 1 && ly < vh - 1 {
                            let lix = self.vidx(lx as usize, ly as usize);
                            if ok_land(self.view_kinds[lix]) {
                                self.terrain_rgba[lix] = if sgn < 0 || lit > 0.6 {
                                    FERN_MID
                                } else {
                                    FERN_SHAD
                                };
                            }
                        }
                    }
                }
            }
        }
    }

    /// Paints heart-shaped tropical elephant-ear / taro leaves suited to the Emerald Cenote.
    fn paint_taro_cluster(&mut self, cx: f32, cy: f32, count: i32, scale: f32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const TARO_HI: [u8; 4] = [138, 210, 118, 255];
        const TARO_MID: [u8; 4] = [66, 146, 86, 255];
        const TARO_SHAD: [u8; 4] = [34, 92, 66, 255];
        const TARO_VEIN: [u8; 4] = [174, 228, 144, 255];
        const TARO_OUT: [u8; 4] = [20, 52, 42, 255];

        let ok_land = |k: TileKind| -> bool {
            matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand | TileKind::CliffTop)
        };

        for i in 0..count {
            let s = seed + i * 23;
            let ang = (i as f32 / count.max(1) as f32) * std::f32::consts::TAU
                + (hash2(s, 1) - 0.5) * 0.5;
            let dist = scale * (0.45 + 0.45 * hash2(s, 2));
            let lx = cx + ang.cos() * dist;
            let ly = cy + ang.sin() * dist * 0.65;
            let r = scale * (0.58 + 0.30 * hash2(s, 3));
            let (ca, sa) = (ang.cos(), ang.sin());
            let span = (r * 1.4).ceil() as i32;

            for dy in -span..=span {
                for dx in -span..=span {
                    let px = lx.round() as i32 + dx;
                    let py = ly.round() as i32 + dy;
                    if px < 1 || py < 1 || px >= vw - 1 || py >= vh - 1 {
                        continue;
                    }
                    let ix = self.vidx(px as usize, py as usize);
                    if !ok_land(self.view_kinds[ix]) {
                        continue;
                    }
                    let u = (dx as f32 * ca + dy as f32 * sa) / r;
                    let v = (-dx as f32 * sa + dy as f32 * ca) / (r * 0.85);
                    // Tapered heart silhouette pointing outward along `u`
                    let half_w = (0.78 * (1.0 - (u * 0.85).clamp(-1.0, 1.0)) * (u + 1.05).max(0.0).sqrt()).max(0.0);
                    let d = v.abs() / half_w.max(0.05);
                    let in_notch = u < -0.25 && v.abs() < 0.20 * (-u);
                    if u < -0.95 || u > 1.15 || d > 1.0 || in_notch {
                        continue;
                    }
                    let is_edge = d > 0.78 || u > 0.92;
                    let is_vein = v.abs() < 0.14 && u > -0.25 && u < 0.75;
                    self.terrain_rgba[ix] = if is_edge {
                        TARO_OUT
                    } else if is_vein {
                        TARO_VEIN
                    } else if ((dx + dy) as f32) < -r * 0.2 {
                        TARO_HI
                    } else if dy as f32 > r * 0.25 {
                        TARO_SHAD
                    } else {
                        TARO_MID
                    };
                }
            }
        }
    }

    /// Paints sparse, organic clusters of floating duckweed / azolla strictly on calm water
    /// edges (`TileKind::Water` -> `TileKind::LilyPad`).
    fn paint_duckweed_fringe(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, clusters: i32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const DK_HI: [u8; 4] = [166, 212, 108, 255];
        const DK_MID: [u8; 4] = [108, 168, 86, 255];
        const DK_SHAD: [u8; 4] = [62, 118, 70, 255];

        for c in 0..clusters {
            let s = seed + c * 19;
            let ang = hash2(s, 1) * std::f32::consts::TAU;
            let rr = hash2(s, 2).sqrt();
            let px0 = (cx + ang.cos() * rx * rr).round() as i32;
            let py0 = (cy + ang.sin() * ry * rr).round() as i32;
            let dots = 2 + (hash2(s, 3) * 3.0) as i32;
            for d in 0..dots {
                let ox = ((hash2(s + d * 5, 4) - 0.5) * 4.5).round() as i32;
                let oy = ((hash2(s + d * 7, 5) - 0.5) * 3.0).round() as i32;
                let x = px0 + ox;
                let y = py0 + oy;
                if x < 1 || y < 1 || x >= vw - 1 || y >= vh - 1 {
                    continue;
                }
                let ix = self.vidx(x as usize, y as usize);
                if self.view_kinds[ix] != TileKind::Water {
                    continue;
                }
                self.view_kinds[ix] = TileKind::LilyPad;
                self.terrain_rgba[ix] = if d == 0 {
                    DK_HI
                } else if d % 2 == 1 {
                    DK_MID
                } else {
                    DK_SHAD
                };
            }
        }
    }

    /// Paints curving coastal sea-oats & dune grass tufts strictly on beach land tiles.
    fn paint_sea_oats(&mut self, cx: f32, cy: f32, spread_x: f32, count: i32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const OAT_HI: [u8; 4] = [184, 206, 112, 255];
        const OAT_MID: [u8; 4] = [122, 158, 86, 255];
        const OAT_SHAD: [u8; 4] = [74, 108, 66, 255];
        const PLUME_HI: [u8; 4] = [250, 224, 148, 255];
        const PLUME_MID: [u8; 4] = [212, 174, 96, 255];

        let ok_land = |k: TileKind| -> bool {
            matches!(k, TileKind::DrySand | TileKind::WetSand | TileKind::Grass)
        };

        for i in 0..count {
            let s = seed + i * 13;
            let bx = cx + (hash2(s, 1) - 0.5) * spread_x * 2.0;
            let by = cy + (hash2(s, 2) - 0.5) * 4.5;
            let bix = bx.round() as i32;
            let biy = by.round() as i32;
            if bix < 1 || biy < 1 || bix >= vw - 1 || biy >= vh - 1 {
                continue;
            }
            if !ok_land(self.view_kinds[self.vidx(bix as usize, biy as usize)]) {
                continue;
            }
            let lean = (hash2(s, 3) - 0.5) * 5.2;
            let hgt = 5 + (hash2(s, 4) * 5.0) as i32;
            let has_plume = hash2(s, 5) > 0.42;
            let mut tip: Option<(i32, i32)> = None;
            for step in 0..=hgt {
                let u = step as f32 / hgt.max(1) as f32;
                let px = (bx + lean * u * u).round() as i32;
                let py = (by - step as f32).round() as i32;
                if px < 1 || py < 1 || px >= vw - 1 || py >= vh - 1 {
                    break;
                }
                let ix = self.vidx(px as usize, py as usize);
                if !ok_land(self.view_kinds[ix]) {
                    break;
                }
                self.terrain_rgba[ix] = if u > 0.65 {
                    OAT_HI
                } else if u > 0.25 {
                    OAT_MID
                } else {
                    OAT_SHAD
                };
                tip = Some((px, py));
            }
            if has_plume {
                if let Some((tx, ty)) = tip {
                    let pdir = if lean >= 0.0 { 1i32 } else { -1i32 };
                    for &(ox, oy, col) in &[
                        (0i32, 0i32, PLUME_HI),
                        (pdir, 1, PLUME_HI),
                        (pdir, 2, PLUME_MID),
                    ] {
                        let hx = tx + ox;
                        let hy = ty + oy;
                        if hx >= 1 && hy >= 1 && hx < vw - 1 && hy < vh - 1 {
                            let ix = self.vidx(hx as usize, hy as usize);
                            if ok_land(self.view_kinds[ix]) {
                                self.terrain_rgba[ix] = col;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Paints a single tide-pool coral fan (0), sea anemone rosette (1), or olive sea-lettuce
    /// pad (2) strictly onto `TileKind::Water`, respecting `keep_clear` exclusion discs.
    fn paint_tide_pool_item(
        &mut self,
        cx: i32,
        cy: i32,
        variant: u8,
        keep_clear: &[(f32, f32, f32)],
    ) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const CORAL_HI: [u8; 4] = [254, 178, 138, 255];
        const CORAL_MID: [u8; 4] = [234, 108, 92, 255];
        const CORAL_SHAD: [u8; 4] = [156, 62, 74, 255];
        const ANEM_HI: [u8; 4] = [238, 168, 232, 255];
        const ANEM_MID: [u8; 4] = [176, 98, 186, 255];
        const ANEM_CORE: [u8; 4] = [254, 214, 128, 255];
        const LETT_HI: [u8; 4] = [148, 218, 132, 255];
        const LETT_MID: [u8; 4] = [74, 162, 102, 255];
        const LETT_SHAD: [u8; 4] = [38, 108, 78, 255];

        let mut put = |x: i32, y: i32, col: [u8; 4]| {
            if x < 1 || y < 1 || x >= vw - 1 || y >= vh - 1 {
                return;
            }
            let fx = x as f32;
            let fy = y as f32;
            if keep_clear
                .iter()
                .any(|&(kx, ky, kr)| (fx - kx) * (fx - kx) + (fy - ky) * (fy - ky) <= kr * kr)
            {
                return;
            }
            let ix = self.vidx(x as usize, y as usize);
            if self.view_kinds[ix] == TileKind::Water {
                self.terrain_rgba[ix] = col;
            }
        };

        match variant % 6 {
            0 => {
                // Branching terracotta coral fan
                for &(ox, oy, c) in &[
                    (0, 0, CORAL_SHAD),
                    (0, -1, CORAL_MID),
                    (-1, -2, CORAL_MID),
                    (1, -2, CORAL_MID),
                    (-2, -3, CORAL_HI),
                    (0, -3, CORAL_HI),
                    (2, -3, CORAL_HI),
                    (-3, -4, CORAL_HI),
                    (1, -4, CORAL_HI),
                    (3, -4, CORAL_MID),
                ] {
                    put(cx + ox, cy + oy, c);
                }
            }
            1 => {
                // Sea anemone rosette (emerald/plum with golden core)
                for &(ox, oy, c) in &[
                    (0, 0, ANEM_CORE),
                    (-1, -1, ANEM_HI),
                    (1, -1, ANEM_HI),
                    (-2, 0, ANEM_MID),
                    (2, 0, ANEM_MID),
                    (-1, 1, ANEM_MID),
                    (1, 1, ANEM_MID),
                    (0, -2, ANEM_HI),
                    (0, 1, ANEM_MID),
                ] {
                    put(cx + ox, cy + oy, c);
                }
            }
            2 => {
                // Ruffled olive sea-lettuce pad
                for &(ox, oy, c) in &[
                    (-1, 0, LETT_HI),
                    (0, -1, LETT_HI),
                    (0, 0, LETT_MID),
                    (1, 0, LETT_MID),
                    (2, 0, LETT_SHAD),
                    (0, 1, LETT_SHAD),
                    (1, 1, LETT_SHAD),
                ] {
                    put(cx + ox, cy + oy, c);
                }
            }
            3 => {
                // Branching pink coralline algae (Corallina)
                const CAL_HI: [u8; 4] = [248, 178, 210, 255];
                const CAL_MID: [u8; 4] = [214, 118, 162, 255];
                const CAL_SHAD: [u8; 4] = [142, 68, 108, 255];
                for &(ox, oy, c) in &[
                    (0, 0, CAL_SHAD),
                    (-1, -1, CAL_MID),
                    (0, -1, CAL_MID),
                    (1, -1, CAL_MID),
                    (-2, -2, CAL_HI),
                    (0, -2, CAL_HI),
                    (2, -2, CAL_MID),
                    (-1, 1, CAL_SHAD),
                    (1, 1, CAL_SHAD),
                ] {
                    put(cx + ox, cy + oy, c);
                }
            }
            4 => {
                // Miniature golden-olive Sea Palm (Postelsia palmaeformis)
                const SP_HI: [u8; 4] = [204, 198, 106, 255];
                const SP_MID: [u8; 4] = [132, 136, 62, 255];
                const SP_SHAD: [u8; 4] = [74, 86, 48, 255];
                for &(ox, oy, c) in &[
                    (0, 1, SP_SHAD),
                    (0, 0, SP_SHAD),
                    (0, -1, SP_MID),
                    (0, -2, SP_MID),
                    (-2, -3, SP_HI),
                    (-1, -3, SP_HI),
                    (0, -3, SP_MID),
                    (1, -3, SP_HI),
                    (2, -3, SP_MID),
                    (-3, -2, SP_MID),
                    (3, -2, SP_SHAD),
                    (-1, -4, SP_HI),
                    (1, -4, SP_HI),
                ] {
                    put(cx + ox, cy + oy, c);
                }
            }
            _ => {
                // Royal-purple gorgonian sea fan
                const GORG_HI: [u8; 4] = [212, 146, 232, 255];
                const GORG_MID: [u8; 4] = [156, 78, 178, 255];
                const GORG_SHAD: [u8; 4] = [94, 42, 118, 255];
                for &(ox, oy, c) in &[
                    (0, 0, GORG_SHAD),
                    (0, -1, GORG_MID),
                    (-1, -2, GORG_MID),
                    (1, -2, GORG_MID),
                    (-2, -3, GORG_HI),
                    (-1, -3, GORG_HI),
                    (0, -3, GORG_MID),
                    (1, -3, GORG_HI),
                    (2, -4, GORG_HI),
                    (-2, -4, GORG_HI),
                ] {
                    put(cx + ox, cy + oy, c);
                }
            }
        }
    }

    /// Paints a giant royal platter waterlily (*Victoria amazonica*) with upturned chartreuse
    /// rim, quilted radial/concentric ribs, and purplish-plum outer underside band on the south lip.
    fn paint_royal_platter_lily(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const RIM_HI: [u8; 4] = [184, 224, 108, 255];
        const RIM_MID: [u8; 4] = [118, 176, 86, 255];
        const PLUM_SIDE: [u8; 4] = [118, 56, 76, 255];
        const PLUM_RIM: [u8; 4] = [62, 34, 52, 255];
        const PAD_HI: [u8; 4] = [108, 184, 96, 255];
        const PAD_MID: [u8; 4] = [54, 134, 78, 255];
        const PAD_SHAD: [u8; 4] = [34, 92, 64, 255];
        const VEIN_HI: [u8; 4] = [152, 206, 118, 255];

        let notch_ang = (hash2(seed, 1) - 0.5) * 2.0;
        let (ca, sa) = (notch_ang.cos(), notch_ang.sin());
        let x0 = (cx - rx - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + rx + 1.5).ceil().min((vw - 1) as f32) as i32;
        let y0 = (cy - ry - 1.5).floor().max(0.0) as i32;
        let y1 = (cy + ry + 2.5).ceil().min((vh - 1) as f32) as i32;

        for y in y0..=y1 {
            for x in x0..=x1 {
                let idx = self.vidx(x as usize, y as usize);
                if self.view_kinds[idx] != TileKind::Water {
                    continue;
                }
                let nx = (x as f32 - cx) / rx;
                let ny = (y as f32 - cy) / ry;
                let r2 = nx * nx + ny * ny;
                // Show iconic purplish-plum ribbed vertical wall on the south front edge
                if r2 > 1.0 {
                    let wy = (y as f32 - cy - 1.6) / ry;
                    if ny > 0.35 && nx * nx + wy * wy <= 1.0 {
                        self.view_kinds[idx] = TileKind::LilyPad;
                        self.terrain_rgba[idx] = if nx * nx + wy * wy > 0.78 {
                            PLUM_RIM
                        } else {
                            PLUM_SIDE
                        };
                    }
                    continue;
                }
                // Narrow drainage notch on the upturned platter rim
                let rx_l = nx * ca + ny * sa;
                let ry_l = -nx * sa + ny * ca;
                if rx_l > 0.62 && ry_l.abs() < 0.14 {
                    continue;
                }
                let ang = ny.atan2(nx);
                let rr = r2.sqrt();
                let rad_vein = (ang * 6.0).sin().abs() > 0.94 && rr > 0.18 && rr < 0.80;
                let ring_vein = (rr > 0.44 && rr < 0.50) || (rr > 0.70 && rr < 0.75);
                let c = if rr > 0.86 {
                    if ny > 0.35 {
                        PLUM_SIDE
                    } else if nx + ny < 0.05 {
                        RIM_HI
                    } else {
                        RIM_MID
                    }
                } else if rr > 0.78 && ny < -0.15 {
                    RIM_HI
                } else if rad_vein || ring_vein {
                    if nx + ny < 0.15 { VEIN_HI } else { PAD_SHAD }
                } else if nx + ny < -0.22 {
                    PAD_HI
                } else if nx + ny > 0.34 {
                    PAD_SHAD
                } else {
                    PAD_MID
                };
                self.view_kinds[idx] = TileKind::LilyPad;
                self.terrain_rgba[idx] = c;
            }
        }
    }

    /// Paints a floating Water Hyacinth (*Eichhornia crassipes*) rosette with glossy green
    /// spoon leaves and its iconic lavender-violet flower spike + golden peacock eye.
    fn paint_water_hyacinth(&mut self, cx: f32, cy: f32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const LEAF_HI: [u8; 4] = [138, 212, 102, 255];
        const LEAF_MID: [u8; 4] = [66, 152, 74, 255];
        const LEAF_SHAD: [u8; 4] = [34, 96, 58, 255];
        const LAV_HI: [u8; 4] = [226, 198, 254, 255];
        const LAV_MID: [u8; 4] = [174, 128, 232, 255];
        const LAV_SHAD: [u8; 4] = [116, 76, 174, 255];
        const EYE_GOLD: [u8; 4] = [254, 224, 98, 255];

        let mut put = |x: i32, y: i32, col: [u8; 4]| {
            if x >= 1 && y >= 1 && x < vw - 1 && y < vh - 1 {
                let ix = self.vidx(x as usize, y as usize);
                if self.view_kinds[ix] == TileKind::Water {
                    self.view_kinds[ix] = TileKind::LilyPad;
                    self.terrain_rgba[ix] = col;
                }
            }
        };

        let ix = cx.round() as i32;
        let iy = cy.round() as i32;
        // Rosette of 4 rounded glossy leaves radiating around the base
        for k in 0..4 {
            let ang = (k as f32) * std::f32::consts::FRAC_PI_2 + hash2(seed + k * 7, 1) * 0.45;
            let lx = ix + (ang.cos() * 3.0).round() as i32;
            let ly = iy + (ang.sin() * 2.0).round() as i32;
            for &(ox, oy, c) in &[
                (-1, -1, LEAF_HI),
                (0, -1, LEAF_HI),
                (-1, 0, LEAF_MID),
                (0, 0, LEAF_MID),
                (1, 0, LEAF_SHAD),
                (0, 1, LEAF_SHAD),
            ] {
                put(lx + ox, ly + oy, c);
            }
        }
        // Upright lavender flower spike with signature yellow upper-petal eye
        for &(ox, oy, c) in &[
            (0, -5, LAV_HI),
            (-1, -4, LAV_HI),
            (0, -4, EYE_GOLD),
            (1, -4, LAV_MID),
            (-1, -3, LAV_MID),
            (0, -3, LAV_MID),
            (1, -3, LAV_SHAD),
            (0, -2, LAV_SHAD),
        ] {
            put(ix + ox, iy + oy, c);
        }
    }

    /// Paints a scalloped floating Water Lettuce (*Pistia stratiotes*) velvety sage rosette.
    fn paint_water_lettuce(&mut self, cx: f32, cy: f32, r: f32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const WL_HI: [u8; 4] = [194, 224, 146, 255];
        const WL_MID: [u8; 4] = [132, 182, 108, 255];
        const WL_SHAD: [u8; 4] = [74, 126, 78, 255];
        const WL_HEART: [u8; 4] = [44, 88, 62, 255];

        let rot = hash2(seed, 1) * std::f32::consts::TAU;
        let rx = r;
        let ry = r * 0.70;
        let x0 = (cx - rx - 1.0).floor().max(1.0) as i32;
        let x1 = (cx + rx + 1.0).ceil().min((vw - 2) as f32) as i32;
        let y0 = (cy - ry - 1.0).floor().max(1.0) as i32;
        let y1 = (cy + ry + 1.0).ceil().min((vh - 2) as f32) as i32;

        for y in y0..=y1 {
            for x in x0..=x1 {
                let idx = self.vidx(x as usize, y as usize);
                if self.view_kinds[idx] != TileKind::Water {
                    continue;
                }
                let nx = (x as f32 - cx) / rx;
                let ny = (y as f32 - cy) / ry;
                let ang = ny.atan2(nx) + rot;
                let lobe = 0.84 + 0.16 * (ang * 7.0).cos();
                let rr = (nx * nx + ny * ny).sqrt() / lobe;
                if rr > 1.0 {
                    continue;
                }
                self.view_kinds[idx] = TileKind::LilyPad;
                self.terrain_rgba[idx] = if rr < 0.24 {
                    WL_HEART
                } else if rr > 0.78 {
                    if nx + ny < 0.1 { WL_HI } else { WL_SHAD }
                } else if (ang * 7.0).cos() > 0.45 && nx + ny < 0.25 {
                    WL_HI
                } else if ny > 0.22 {
                    WL_SHAD
                } else {
                    WL_MID
                };
            }
        }
    }

    /// Paints a small floating crimson-burgundy *Azolla* (mosquito fern) mat for rich warm
    /// color contrast against emerald & turquoise water.
    fn paint_azolla_patch(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const AZ_HI: [u8; 4] = [214, 108, 92, 255];
        const AZ_MID: [u8; 4] = [158, 62, 68, 255];
        const AZ_SHAD: [u8; 4] = [98, 42, 56, 255];

        let clusters = 5 + (hash2(seed, 1) * 4.0) as i32;
        for c in 0..clusters {
            let s = seed + c * 17;
            let ang = hash2(s, 2) * std::f32::consts::TAU;
            let d = hash2(s, 3).sqrt();
            let px0 = (cx + ang.cos() * rx * d).round() as i32;
            let py0 = (cy + ang.sin() * ry * d).round() as i32;
            for &(ox, oy) in &[(0i32, 0i32), (1, 0), (0, 1), (-1, 0)] {
                if hash2(s + ox * 5 + oy * 11, 4) < 0.35 && (ox != 0 || oy != 0) {
                    continue;
                }
                let x = px0 + ox;
                let y = py0 + oy;
                if x < 1 || y < 1 || x >= vw - 1 || y >= vh - 1 {
                    continue;
                }
                let ix = self.vidx(x as usize, y as usize);
                if self.view_kinds[ix] != TileKind::Water {
                    continue;
                }
                self.view_kinds[ix] = TileKind::LilyPad;
                self.terrain_rgba[ix] = if ox <= 0 && oy <= 0 {
                    AZ_HI
                } else if oy > 0 {
                    AZ_SHAD
                } else {
                    AZ_MID
                };
            }
        }
    }

    /// Paints upright segmented Horsetail Rushes (*Equisetum*) with dark node rings and golden
    /// cone tips along rocky/damp banks and shallow edges.
    fn paint_horsetail_clump(&mut self, cx: f32, cy: f32, count: i32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const HT_HI: [u8; 4] = [148, 206, 114, 255];
        const HT_MID: [u8; 4] = [78, 152, 86, 255];
        const HT_NODE: [u8; 4] = [32, 68, 52, 255];
        const HT_CONE: [u8; 4] = [232, 194, 96, 255];

        let ok = |k: TileKind| {
            matches!(k, TileKind::Water | TileKind::WetSand | TileKind::DrySand | TileKind::Grass)
        };
        for i in 0..count {
            let s = seed + i * 19;
            let bx = (cx + (hash2(s, 1) - 0.5) * 9.0).round() as i32;
            let by = (cy + (hash2(s, 2) - 0.5) * 3.0).round() as i32;
            let hgt = 7 + (hash2(s, 3) * 7.0) as i32;
            for step in 0..=hgt {
                let px = bx + if step > 5 && hash2(s, 4) > 0.65 { 1 } else { 0 };
                let py = by - step;
                if px < 1 || py < 1 || px >= vw - 1 || py >= vh - 1 {
                    break;
                }
                let ix = self.vidx(px as usize, py as usize);
                if !ok(self.view_kinds[ix]) {
                    break;
                }
                if self.view_kinds[ix] == TileKind::Water {
                    self.view_kinds[ix] = TileKind::LilyPad;
                }
                self.terrain_rgba[ix] = if step == hgt {
                    HT_CONE
                } else if step > 0 && step % 3 == 0 {
                    HT_NODE
                } else if step > hgt / 2 {
                    HT_HI
                } else {
                    HT_MID
                };
            }
        }
    }

    /// Paints a Golden Marsh Marigold (*Caltha palustris*) mound with dark glossy leaves and
    /// warm butter-gold cup blooms along damp river/pond banks.
    fn paint_marsh_marigold(&mut self, cx: f32, cy: f32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const MM_LEAF_HI: [u8; 4] = [88, 162, 82, 255];
        const MM_LEAF_SHAD: [u8; 4] = [34, 88, 56, 255];
        const MM_GOLD_HI: [u8; 4] = [254, 232, 104, 255];
        const MM_GOLD_MID: [u8; 4] = [242, 184, 58, 255];
        const MM_CORE: [u8; 4] = [196, 112, 34, 255];

        let ok_land = |k: TileKind| matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand);
        let mut put = |x: i32, y: i32, col: [u8; 4]| {
            if x >= 1 && y >= 1 && x < vw - 1 && y < vh - 1 {
                let ix = self.vidx(x as usize, y as usize);
                if ok_land(self.view_kinds[ix]) {
                    self.terrain_rgba[ix] = col;
                }
            }
        };

        let ix = cx.round() as i32;
        let iy = cy.round() as i32;
        // Rounded dark leaf cushion
        for dy in -2..=2i32 {
            for dx in -4..=4i32 {
                if dx * dx * 2 + dy * dy * 5 <= 30 {
                    put(
                        ix + dx,
                        iy + dy,
                        if dx + dy < 0 { MM_LEAF_HI } else { MM_LEAF_SHAD },
                    );
                }
            }
        }
        // 3..=4 bright butter-gold cup blooms perched above the foliage
        let blooms = 3 + (hash2(seed, 1) * 1.9) as i32;
        for b in 0..blooms {
            let s = seed + b * 11;
            let bx = ix + ((hash2(s, 2) - 0.5) * 6.5).round() as i32;
            let by = iy + ((hash2(s, 3) - 0.5) * 3.5).round() as i32 - 1;
            put(bx, by, MM_CORE);
            put(bx - 1, by, MM_GOLD_HI);
            put(bx, by - 1, MM_GOLD_HI);
            put(bx + 1, by, MM_GOLD_MID);
            put(bx, by + 1, MM_GOLD_MID);
        }
    }

    /// Drapes lush tropical curtain liana vines straight downward across `TileKind::CliffWall`
    /// faces (like Mexico's Ik Kil cenote and shaded river gorges).
    fn paint_cliff_liana_vines(&mut self, seed: i32, prob: f32, keep_clear: &[(f32, f32, f32)]) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const VN_HI: [u8; 4] = [142, 212, 108, 255];
        const VN_MID: [u8; 4] = [68, 146, 82, 255];
        const VN_SHAD: [u8; 4] = [30, 82, 58, 255];
        const VN_BLOOM: [u8; 4] = [252, 186, 208, 255];

        let mut x = 2i32;
        while x < vw - 2 {
            let step = 4 + (hash2(seed + x * 7, 1) * 5.0) as i32;
            if hash2(seed + x * 13, 2) > prob {
                x += step;
                continue;
            }
            for y in 2..vh - 3 {
                let ix = self.vidx(x as usize, y as usize);
                if self.view_kinds[ix] != TileKind::CliffWall {
                    continue;
                }
                let prev = self.view_kinds[self.vidx(x as usize, (y - 1) as usize)];
                if prev != TileKind::CliffTop && prev != TileKind::Grass {
                    continue;
                }
                if keep_clear
                    .iter()
                    .any(|&(kx, ky, kr)| (x as f32 - kx).powi(2) + (y as f32 - ky).powi(2) <= kr * kr)
                {
                    break;
                }
                let max_len = 8 + (hash2(seed + x * 19 + y, 3) * 18.0) as i32;
                let has_bloom = hash2(seed + x * 23, 4) > 0.78;
                for d in 0..max_len {
                    let vx = x + ((d as f32 * 0.55 + x as f32).sin() * 0.7).round() as i32;
                    let vy = y + d;
                    if vx < 1 || vy < 1 || vx >= vw - 1 || vy >= vh - 1 {
                        break;
                    }
                    let vix = self.vidx(vx as usize, vy as usize);
                    if self.view_kinds[vix] != TileKind::CliffWall {
                        break;
                    }
                    let c = if d % 3 == 0 {
                        VN_HI
                    } else if d > max_len - 3 {
                        VN_SHAD
                    } else {
                        VN_MID
                    };
                    self.terrain_rgba[vix] = c;
                    // Tiny alternating side leaflets every few pixels
                    if d % 2 == 1 {
                        let lx = vx + if (d / 2) % 2 == 0 { 1 } else { -1 };
                        if lx >= 1 && lx < vw - 1 {
                            let lix = self.vidx(lx as usize, vy as usize);
                            if self.view_kinds[lix] == TileKind::CliffWall {
                                self.terrain_rgba[lix] = if has_bloom && d == max_len / 2 {
                                    VN_BLOOM
                                } else if d < max_len / 2 {
                                    VN_HI
                                } else {
                                    VN_SHAD
                                };
                            }
                        }
                    }
                }
                break;
            }
            x += step;
        }
    }

    /// Paints creeping coastal Beach Morning Glory / Railroad Vine (*Ipomoea pes-caprae*)
    /// runners with magenta-pink trumpet blossoms across upper dry sand & dune edges.
    fn paint_morning_glory_vine(&mut self, cx: f32, cy: f32, seed: i32) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        const MG_LEAF_HI: [u8; 4] = [108, 178, 92, 255];
        const MG_LEAF_SHAD: [u8; 4] = [44, 102, 62, 255];
        const MG_PINK_HI: [u8; 4] = [254, 172, 214, 255];
        const MG_PINK_MID: [u8; 4] = [226, 98, 166, 255];
        const MG_THROAT: [u8; 4] = [255, 240, 248, 255];

        let ok_sand = |k: TileKind| matches!(k, TileKind::DrySand | TileKind::Grass);
        let mut put = |x: i32, y: i32, col: [u8; 4]| {
            if x >= 1 && y >= 1 && x < vw - 1 && y < vh - 1 {
                let ix = self.vidx(x as usize, y as usize);
                if ok_sand(self.view_kinds[ix]) {
                    self.terrain_rgba[ix] = col;
                }
            }
        };

        let ang = hash2(seed, 1) * std::f32::consts::TAU;
        let len = 12 + (hash2(seed, 2) * 10.0) as i32;
        for step in 0..len {
            let f = step as f32;
            let sway = (f * 0.45 + seed as f32).sin() * 2.2;
            let px = (cx + ang.cos() * f - ang.sin() * sway).round() as i32;
            let py = (cy + (ang.sin() * f + ang.cos() * sway) * 0.55).round() as i32;
            put(px, py, if step % 2 == 0 { MG_LEAF_SHAD } else { MG_LEAF_HI });
            if step % 3 == 1 {
                put(px, py - 1, MG_LEAF_HI);
            }
            if step % 5 == 2 {
                // Vivid magenta-pink trumpet blossom
                put(px, py - 1, MG_THROAT);
                put(px - 1, py - 1, MG_PINK_HI);
                put(px + 1, py - 1, MG_PINK_HI);
                put(px, py - 2, MG_PINK_HI);
                put(px, py, MG_PINK_MID);
            }
        }
    }

    /// Deterministically populates aquatic and shoreline flora by reading the live terrain,
    /// bathymetry (`view_depth`), shade (`view_shadow`), rock/tree/cliff adjacency, and flow
    /// speed/exposure (`view_flow_speed`). Designed for procedural worlds: zero hardcoded
    /// per-scene placement coordinates.
    fn generate_procedural_flora(&mut self, profile: FloraProfile, keep_clear: &[(f32, f32, f32)]) {
        let vw = self.view_w as i32;
        let vh = self.view_h as i32;
        let seed = profile.seed;

        let is_clear = |x: f32, y: f32| -> bool {
            keep_clear
                .iter()
                .all(|&(kx, ky, kr)| (x - kx) * (x - kx) + (y - ky) * (y - ky) > kr * kr)
        };

        let has_kind_near = |sim: &WaterSim, x: i32, y: i32, r: i32, step: i32, pred: &dyn Fn(TileKind) -> bool| -> bool {
            let mut dy = -r;
            while dy <= r {
                let mut dx = -r;
                while dx <= r {
                    if dx * dx + dy * dy <= r * r {
                        let nx = x + dx;
                        let ny = y + dy;
                        if nx >= 0 && ny >= 0 && nx < vw && ny < vh {
                            if pred(sim.view_kinds[sim.vidx(nx as usize, ny as usize)]) {
                                return true;
                            }
                        }
                    }
                    dx += step;
                }
                dy += step;
            }
            false
        };

        // Count how many of 8 compass directions hit Rock/CliffWall within `max_dist`.
        // Identifies sheltered tide pools, coves, and rock pockets on any procedural coast.
        let rock_shelter_rays = |sim: &WaterSim, x: i32, y: i32, max_dist: i32| -> u32 {
            let dirs: [(i32, i32); 8] = [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
                (-1, -1),
            ];
            let mut hits = 0u32;
            for (dx, dy) in dirs {
                let mut d = 4i32;
                while d <= max_dist {
                    let nx = x + dx * d;
                    let ny = y + dy * d;
                    if nx < 0 || ny < 0 || nx >= vw || ny >= vh {
                        break;
                    }
                    let k = sim.view_kinds[sim.vidx(nx as usize, ny as usize)];
                    if matches!(k, TileKind::Rock | TileKind::CliffWall) {
                        hits += 1;
                        break;
                    }
                    d += 4;
                }
            }
            hits
        };

        // Compute optional center-water exclusion zone (keeps mirror lakes like Pond open).
        let (mirror_cx, mirror_cy, mirror_r2) = if profile.preserve_center_mirror {
            let mut sx = 0.0_f64;
            let mut sy = 0.0_f64;
            let mut cnt = 0.0_f64;
            let mut max_d = 0.0_f32;
            for y in (0..vh).step_by(4) {
                for x in (0..vw).step_by(4) {
                    let idx = self.vidx(x as usize, y as usize);
                    if self.view_kinds[idx] == TileKind::Water {
                        sx += x as f64;
                        sy += y as f64;
                        cnt += 1.0;
                        max_d = max_d.max(self.view_depth[idx]);
                    }
                }
            }
            if cnt > 0.0 {
                let r = (max_d * 38.0).max(20.0);
                ((sx / cnt) as f32, (sy / cnt) as f32, r * r)
            } else {
                (0.0, 0.0, 0.0)
            }
        } else {
            (0.0, 0.0, 0.0)
        };

        // 1. Procedural lily pad & blossom clusters in calm shallow/mid water coves.
        if profile.lily_prob > 0.0 {
            let cw = 36i32;
            let ch = 28i32;
            let mut hubs: Vec<(f32, f32)> = Vec::new();
            let mut lilies: Vec<(f32, f32, f32, f32, bool)> = Vec::new();
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;

            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + cx * 31 + cy * 97;
                    let hx = cx * cw + 6 + (hash2(cs, 1) * (cw - 12).max(1) as f32) as i32;
                    let hy = cy * ch + 5 + (hash2(cs, 2) * (ch - 10).max(1) as f32) as i32;
                    if hx < 10 || hy < 10 || hx >= vw - 10 || hy >= vh - 10 {
                        continue;
                    }
                    let idx = self.vidx(hx as usize, hy as usize);
                    if self.view_kinds[idx] != TileKind::Water {
                        continue;
                    }
                    let d = self.view_depth[idx];
                    if d < profile.lily_depth.0 || d > profile.lily_depth.1 {
                        continue;
                    }
                    if self.view_flow_speed[idx] > profile.max_calm_flow {
                        continue;
                    }
                    let fx = hx as f32;
                    let fy = hy as f32;
                    if !is_clear(fx, fy) {
                        continue;
                    }
                    if profile.preserve_center_mirror {
                        let mdx = fx - mirror_cx;
                        let mdy = (fy - mirror_cy) * 1.4;
                        if mdx * mdx + mdy * mdy < mirror_r2 {
                            continue;
                        }
                    }
                    // Prefer sheltered coves near land, rocks, or shaded banks.
                    let sheltered = has_kind_near(self, hx, hy, 22, 4, &|k| {
                        matches!(
                            k,
                            TileKind::Rock
                                | TileKind::WetSand
                                | TileKind::DrySand
                                | TileKind::CliffWall
                                | TileKind::Tree
                        )
                    }) || self.view_shadow[idx] > 0.5;
                    let p_boost = if sheltered { 1.45 } else { 0.35 };
                    if hash2(cs, 3) > (profile.lily_prob * p_boost).min(0.95) {
                        continue;
                    }
                    if hubs
                        .iter()
                        .any(|&(ox, oy)| (fx - ox) * (fx - ox) + (fy - oy) * (fy - oy) < 42.0 * 42.0)
                    {
                        continue;
                    }
                    hubs.push((fx, fy));

                    // Build a cozy varied cluster of 2..=4 pads around the hub
                    let main_rx = 6.2 + hash2(cs, 4) * 1.6;
                    let main_ry = main_rx * 0.64;
                    let has_bloom = hash2(cs, 5) < 0.72;
                    lilies.push((fx, fy, main_rx, main_ry, has_bloom));

                    let companions = 1 + (hash2(cs, 6) * 2.8) as i32;
                    for k in 0..companions {
                        let ang = (k as f32 / companions.max(1) as f32) * std::f32::consts::TAU
                            + hash2(cs + k * 13, 7) * 1.1;
                        let dist = main_rx + 3.6 + hash2(cs + k * 17, 8) * 5.0;
                        let px = fx + ang.cos() * dist;
                        let py = fy + ang.sin() * dist * 0.66;
                        if !is_clear(px, py) {
                            continue;
                        }
                        let pix = px.round() as i32;
                        let piy = py.round() as i32;
                        if pix < 6 || piy < 6 || pix >= vw - 6 || piy >= vh - 6 {
                            continue;
                        }
                        let pidx = self.vidx(pix as usize, piy as usize);
                        if self.view_kinds[pidx] != TileKind::Water
                            || self.view_flow_speed[pidx] > profile.max_calm_flow * 1.15
                        {
                            continue;
                        }
                        let crx = 4.0 + hash2(cs + k * 19, 9) * 2.0;
                        let cry = crx * 0.64;
                        let c_bloom = !has_bloom && k == 0 && hash2(cs, 10) < 0.6;
                        lilies.push((px, py, crx, cry, c_bloom));
                    }
                }
            }
            if !lilies.is_empty() {
                self.paint_lily_pads(&lilies, profile.lily_bloom, seed);
            }
        }

        // 2. Procedural emergent reed / cattail / iris / sedge / pickerelweed beds along
        //    calm water-to-land margins.
        if profile.reed_prob > 0.0 {
            let cw = 26i32;
            let ch = 20i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 401 + cx * 43 + cy * 79;
                    if hash2(cs, 1) > profile.reed_prob {
                        continue;
                    }
                    let rx = cx * cw + 3 + (hash2(cs, 2) * (cw - 6).max(1) as f32) as i32;
                    let ry = cy * ch + 3 + (hash2(cs, 3) * (ch - 6).max(1) as f32) as i32;
                    if rx < 6 || ry < 10 || rx >= vw - 6 || ry >= vh - 6 {
                        continue;
                    }
                    if !is_clear(rx as f32, ry as f32) {
                        continue;
                    }
                    let idx = self.vidx(rx as usize, ry as usize);
                    let k = self.view_kinds[idx];
                    let ok_margin = if k == TileKind::Water {
                        self.view_depth[idx] <= 0.14
                            && self.view_flow_speed[idx] <= profile.max_calm_flow
                            && has_kind_near(self, rx, ry, 10, 3, &|nk| {
                                matches!(
                                    nk,
                                    TileKind::WetSand | TileKind::DrySand | TileKind::Grass
                                )
                            })
                    } else if matches!(k, TileKind::WetSand | TileKind::DrySand) {
                        has_kind_near(self, rx, ry, 9, 3, &|nk| nk == TileKind::Water)
                            && !has_kind_near(self, rx, ry, 7, 3, &|nk| {
                                matches!(nk, TileKind::CliffWall | TileKind::Waterfall)
                            })
                    } else {
                        false
                    };
                    if !ok_margin {
                        continue;
                    }
                    // Organic noise clumping so stands gather into natural bays
                    if value_noise2(rx as f32 * 0.032 + seed as f32 * 0.17, ry as f32 * 0.032) < 0.34 {
                        continue;
                    }
                    let spread_x = 6.5 + hash2(cs, 4) * 5.0;
                    let spread_y = 2.0 + hash2(cs, 5) * 1.4;
                    let count = 6 + (hash2(cs, 6) * 4.5) as i32;
                    self.paint_reed_bed(
                        rx as f32,
                        ry as f32,
                        spread_x,
                        spread_y,
                        count,
                        profile.reed_style,
                        cs,
                    );
                }
            }
        }

        // 3. Procedural damp bankside ferns & tropical elephant-ear taro near rocks/cliffs/trees.
        if profile.fern_prob > 0.0 || profile.taro_prob > 0.0 {
            let cw = 28i32;
            let ch = 22i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 907 + cx * 53 + cy * 71;
                    let fx_i = cx * cw + 4 + (hash2(cs, 1) * (cw - 8).max(1) as f32) as i32;
                    let fy_i = cy * ch + 4 + (hash2(cs, 2) * (ch - 8).max(1) as f32) as i32;
                    if fx_i < 6 || fy_i < 6 || fx_i >= vw - 6 || fy_i >= vh - 6 {
                        continue;
                    }
                    if !is_clear(fx_i as f32, fy_i as f32) {
                        continue;
                    }
                    let k = self.view_kinds[self.vidx(fx_i as usize, fy_i as usize)];
                    if !matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::CliffTop) {
                        continue;
                    }
                    let near_feature = has_kind_near(self, fx_i, fy_i, 16, 4, &|nk| {
                        matches!(nk, TileKind::Rock | TileKind::CliffWall | TileKind::Tree)
                    });
                    let near_water = has_kind_near(self, fx_i, fy_i, 24, 5, &|nk| {
                        matches!(nk, TileKind::Water | TileKind::WetSand)
                    });
                    if !near_feature && !near_water {
                        continue;
                    }
                    let roll = hash2(cs, 3);
                    if profile.taro_prob > 0.0 && near_feature && roll < profile.taro_prob {
                        let cnt = 3 + (hash2(cs, 4) * 2.0) as i32;
                        let sc = 5.6 + hash2(cs, 5) * 1.6;
                        self.paint_taro_cluster(fx_i as f32, fy_i as f32, cnt, sc, cs);
                    } else if profile.fern_prob > 0.0
                        && roll < profile.taro_prob + profile.fern_prob
                    {
                        let rad = 7.4 + hash2(cs, 6) * 2.2;
                        let fronds = 5 + (hash2(cs, 7) * 2.2) as i32;
                        self.paint_bank_fern(fx_i as f32, fy_i as f32, rad, fronds, cs);
                    }
                }
            }
        }

        // 4. Procedural lee-side duckweed fringe strictly on calm shallow water near pads/rocks.
        if profile.duckweed_prob > 0.0 {
            let cw = 28i32;
            let ch = 22i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 1409 + cx * 37 + cy * 89;
                    if hash2(cs, 1) > profile.duckweed_prob {
                        continue;
                    }
                    let dx = cx * cw + 4 + (hash2(cs, 2) * (cw - 8).max(1) as f32) as i32;
                    let dy = cy * ch + 4 + (hash2(cs, 3) * (ch - 8).max(1) as f32) as i32;
                    if dx < 6 || dy < 6 || dx >= vw - 6 || dy >= vh - 6 {
                        continue;
                    }
                    if !is_clear(dx as f32, dy as f32) {
                        continue;
                    }
                    let idx = self.vidx(dx as usize, dy as usize);
                    if self.view_kinds[idx] != TileKind::Water
                        || self.view_depth[idx] > 0.28
                        || self.view_flow_speed[idx] > profile.max_calm_flow
                    {
                        continue;
                    }
                    if !has_kind_near(self, dx, dy, 12, 3, &|nk| {
                        matches!(nk, TileKind::LilyPad | TileKind::Rock)
                    }) {
                        continue;
                    }
                    let rx = 9.0 + hash2(cs, 4) * 7.0;
                    let ry = 4.5 + hash2(cs, 5) * 4.0;
                    let clusters = 5 + (hash2(cs, 6) * 5.0) as i32;
                    self.paint_duckweed_fringe(dx as f32, dy as f32, rx, ry, clusters, cs);
                }
            }
        }

        // 5. Procedural coastal sea-oats & dune grass on upper dry sand/grass near palms/rocks.
        if profile.sea_oats_prob > 0.0 {
            let cw = 32i32;
            let ch = 20i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 1877 + cx * 41 + cy * 67;
                    if hash2(cs, 1) > profile.sea_oats_prob {
                        continue;
                    }
                    let ox = cx * cw + 4 + (hash2(cs, 2) * (cw - 8).max(1) as f32) as i32;
                    let oy = cy * ch + 4 + (hash2(cs, 3) * (ch - 8).max(1) as f32) as i32;
                    if ox < 8 || oy < 12 || ox >= vw - 8 || oy >= vh - 8 {
                        continue;
                    }
                    if !is_clear(ox as f32, oy as f32) {
                        continue;
                    }
                    let k = self.view_kinds[self.vidx(ox as usize, oy as usize)];
                    if !matches!(k, TileKind::DrySand | TileKind::Grass) {
                        continue;
                    }
                    // Stay back from the wet swash line and cluster near dunes/trees/headlands
                    let too_wet = has_kind_near(self, ox, oy, 16, 4, &|nk| nk == TileKind::Water);
                    let anchored = has_kind_near(self, ox, oy, 30, 5, &|nk| {
                        matches!(nk, TileKind::Tree | TileKind::Rock)
                    });
                    if too_wet || !anchored {
                        continue;
                    }
                    let spread = 10.0 + hash2(cs, 4) * 7.0;
                    let cnt = 5 + (hash2(cs, 5) * 4.5) as i32;
                    self.paint_sea_oats(ox as f32, oy as f32, spread, cnt, cs);
                }
            }
        }

        // 6. Procedural sheltered tide-pool flora: coral fans, anemones & olive sea-lettuce
        //    detected directly from rock-shelter ray hits & low wave exposure.
        if profile.tide_pool_prob > 0.0 {
            let cw = 18i32;
            let ch = 14i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 2251 + cx * 29 + cy * 83;
                    if hash2(cs, 1) > profile.tide_pool_prob {
                        continue;
                    }
                    let px = cx * cw + 3 + (hash2(cs, 2) * (cw - 6).max(1) as f32) as i32;
                    let py = cy * ch + 3 + (hash2(cs, 3) * (ch - 6).max(1) as f32) as i32;
                    if px < 8 || py < 8 || px >= vw - 8 || py >= vh - 8 {
                        continue;
                    }
                    if !is_clear(px as f32, py as f32) {
                        continue;
                    }
                    let idx = self.vidx(px as usize, py as usize);
                    if self.view_kinds[idx] != TileKind::Water || self.view_depth[idx] > 0.34 {
                        continue;
                    }
                    // Sheltered water surrounded by boulders on >= 3 compass rays (any tide pool!)
                    let sheltered = rock_shelter_rays(self, px, py, 48) >= 3
                        && self.view_flow_speed[idx] < 0.65;
                    if !sheltered {
                        continue;
                    }
                    let variant = (hash2(cs, 4) * 6.0) as u8;
                    self.paint_tide_pool_item(px, py, variant, keep_clear);
                }
            }
        }

        // 7. Giant royal platter waterlilies (Victoria amazonica) in calm deep-edge coves.
        if profile.royal_lily_prob > 0.0 {
            let cw = 52i32;
            let ch = 38i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            let mut placed: Vec<(f32, f32)> = Vec::new();
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 2711 + cx * 47 + cy * 89;
                    if hash2(cs, 1) > profile.royal_lily_prob {
                        continue;
                    }
                    let px = cx * cw + 10 + (hash2(cs, 2) * (cw - 20).max(1) as f32) as i32;
                    let py = cy * ch + 8 + (hash2(cs, 3) * (ch - 16).max(1) as f32) as i32;
                    if px < 14 || py < 12 || px >= vw - 14 || py >= vh - 12 {
                        continue;
                    }
                    let fx = px as f32;
                    let fy = py as f32;
                    if !is_clear(fx, fy) {
                        continue;
                    }
                    let idx = self.vidx(px as usize, py as usize);
                    if self.view_kinds[idx] != TileKind::Water
                        || self.view_depth[idx] < 0.14
                        || self.view_depth[idx] > 0.46
                        || self.view_flow_speed[idx] > profile.max_calm_flow
                    {
                        continue;
                    }
                    if placed.len() >= 3
                        || placed.iter().any(|&(ox, oy)| (fx - ox).powi(2) + (fy - oy).powi(2) < 58.0 * 58.0)
                    {
                        continue;
                    }
                    let rx = 9.0 + hash2(cs, 4) * 2.4;
                    let ry = rx * 0.64;
                    self.paint_royal_platter_lily(fx, fy, rx, ry, cs);
                    placed.push((fx, fy));
                }
            }
        }

        // 8. Floating Water Hyacinth (lavender + gold eye), Water Lettuce rosettes, and
        //    crimson-burgundy Azolla mosquito fern mats on calm shallow coves.
        if profile.hyacinth_prob > 0.0 || profile.lettuce_prob > 0.0 || profile.azolla_prob > 0.0 {
            let cw = 32i32;
            let ch = 24i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 3181 + cx * 59 + cy * 73;
                    let px = cx * cw + 5 + (hash2(cs, 1) * (cw - 10).max(1) as f32) as i32;
                    let py = cy * ch + 5 + (hash2(cs, 2) * (ch - 10).max(1) as f32) as i32;
                    if px < 8 || py < 8 || px >= vw - 8 || py >= vh - 8 {
                        continue;
                    }
                    let fx = px as f32;
                    let fy = py as f32;
                    if !is_clear(fx, fy) {
                        continue;
                    }
                    if profile.preserve_center_mirror {
                        let mdx = fx - mirror_cx;
                        let mdy = (fy - mirror_cy) * 1.4;
                        if mdx * mdx + mdy * mdy < mirror_r2 {
                            continue;
                        }
                    }
                    let idx = self.vidx(px as usize, py as usize);
                    if self.view_kinds[idx] != TileKind::Water
                        || self.view_depth[idx] < 0.06
                        || self.view_depth[idx] > 0.34
                        || self.view_flow_speed[idx] > profile.max_calm_flow
                    {
                        continue;
                    }
                    if !has_kind_near(self, px, py, 20, 4, &|nk| {
                        matches!(nk, TileKind::Rock | TileKind::WetSand | TileKind::LilyPad)
                    }) {
                        continue;
                    }
                    let r = hash2(cs, 3);
                    if profile.hyacinth_prob > 0.0 && r < profile.hyacinth_prob * 0.45 {
                        self.paint_water_hyacinth(fx, fy, cs);
                    } else if profile.lettuce_prob > 0.0
                        && r < profile.hyacinth_prob * 0.45 + profile.lettuce_prob * 0.45
                    {
                        let rad = 3.2 + hash2(cs, 4) * 1.6;
                        self.paint_water_lettuce(fx, fy, rad, cs);
                    } else if profile.azolla_prob > 0.0
                        && r < profile.hyacinth_prob * 0.45
                            + profile.lettuce_prob * 0.45
                            + profile.azolla_prob * 0.55
                    {
                        self.paint_azolla_patch(fx, fy, 7.5, 4.2, cs);
                    }
                }
            }
        }

        // 9. Jointed Horsetail Rushes (Equisetum) & Golden Marsh Marigolds along damp banks.
        if profile.horsetail_prob > 0.0 || profile.marigold_prob > 0.0 {
            let cw = 30i32;
            let ch = 22i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 3691 + cx * 43 + cy * 97;
                    let px = cx * cw + 4 + (hash2(cs, 1) * (cw - 8).max(1) as f32) as i32;
                    let py = cy * ch + 4 + (hash2(cs, 2) * (ch - 8).max(1) as f32) as i32;
                    if px < 8 || py < 12 || px >= vw - 8 || py >= vh - 8 {
                        continue;
                    }
                    if !is_clear(px as f32, py as f32) {
                        continue;
                    }
                    let idx = self.vidx(px as usize, py as usize);
                    let k = self.view_kinds[idx];
                    let near_water = has_kind_near(self, px, py, 14, 3, &|nk| nk == TileKind::Water);
                    if !near_water {
                        continue;
                    }
                    let r = hash2(cs, 3);
                    if profile.horsetail_prob > 0.0
                        && r < profile.horsetail_prob * 0.55
                        && matches!(k, TileKind::WetSand | TileKind::DrySand | TileKind::Water)
                        && (k != TileKind::Water
                            || (self.view_depth[idx] <= 0.10
                                && self.view_flow_speed[idx] <= profile.max_calm_flow))
                    {
                        let cnt = 4 + (hash2(cs, 4) * 3.0) as i32;
                        self.paint_horsetail_clump(px as f32, py as f32, cnt, cs);
                    } else if profile.marigold_prob > 0.0
                        && matches!(k, TileKind::Grass | TileKind::DrySand)
                        && r < profile.horsetail_prob * 0.55 + profile.marigold_prob * 0.55
                    {
                        self.paint_marsh_marigold(px as f32, py as f32, cs);
                    }
                }
            }
        }

        // 10. Tropical hanging liana curtain vines draped straight over CliffWall faces.
        if profile.liana_prob > 0.0 {
            self.paint_cliff_liana_vines(seed + 4127, profile.liana_prob, keep_clear);
        }

        // 11. Creeping magenta-pink Beach Morning Glory / Railroad Vine runners on upper dunes.
        if profile.morning_glory_prob > 0.0 {
            let cw = 36i32;
            let ch = 22i32;
            let nx_cells = (vw + cw - 1) / cw;
            let ny_cells = (vh + ch - 1) / ch;
            for cy in 0..ny_cells {
                for cx in 0..nx_cells {
                    let cs = seed + 4583 + cx * 37 + cy * 61;
                    if hash2(cs, 1) > profile.morning_glory_prob {
                        continue;
                    }
                    let px = cx * cw + 6 + (hash2(cs, 2) * (cw - 12).max(1) as f32) as i32;
                    let py = cy * ch + 5 + (hash2(cs, 3) * (ch - 10).max(1) as f32) as i32;
                    if px < 10 || py < 12 || px >= vw - 10 || py >= vh - 10 {
                        continue;
                    }
                    if !is_clear(px as f32, py as f32) {
                        continue;
                    }
                    let k = self.view_kinds[self.vidx(px as usize, py as usize)];
                    if !matches!(k, TileKind::DrySand | TileKind::Grass) {
                        continue;
                    }
                    let too_wet = has_kind_near(self, px, py, 16, 4, &|nk| nk == TileKind::Water);
                    let anchored = has_kind_near(self, px, py, 32, 5, &|nk| {
                        matches!(nk, TileKind::Tree | TileKind::Rock)
                    });
                    if !too_wet && anchored {
                        self.paint_morning_glory_vine(px as f32, py as f32, cs);
                    }
                }
            }
        }
    }

    /// Builds the crisp cel-shaded `480×270` **Emerald Cenote Lagoon** pixel art scene.
    fn build_cenote_scene(&mut self) {
        let vw = self.view_w;
        let vh = self.view_h;
        let y_scale = PERSPECTIVE_Y_SCALE.clamp(0.35, 1.0);

        let trees: [(f32, f32, f32); 8] = [
            (44.0, 68.0, 32.0),
            (98.0, 36.0, 28.0),
            (180.0, 26.0, 25.0),
            (242.0, 20.0, 22.0),
            (394.0, 42.0, 34.0),
            (440.0, 112.0, 30.0),
            (414.0, 204.0, 30.0),
            (64.0, 240.0, 30.0),
        ];

        let rocks: [(f32, f32, f32, f32); 6] = [
            (169.0, 86.0, 18.0, 11.0),
            (288.0, 52.0, 14.0, 10.0),
            (340.0, 52.0, 14.0, 10.0),
            (378.0, 174.0, 18.0, 11.5),
            (400.0, 136.0, 14.0, 9.5),
            (146.0, 228.0, 16.0, 9.5),
        ];

        let shore_stones: [(f32, f32, f32, f32); 3] = [
            (126.0, 148.0, 9.0, 5.8),
            (136.0, 171.0, 10.5, 6.5),
            (122.0, 190.0, 8.5, 5.2),
        ];

        let tree_lobe_d = |fx: f32, fy: f32, tx: f32, ty: f32, tr: f32| -> f32 {
            let lobes: [(f32, f32, f32); 6] = [
                (0.0, 0.0, 0.62),
                (-0.42, 0.14, 0.48),
                (0.42, 0.12, 0.46),
                (-0.26, -0.34, 0.45),
                (0.28, -0.32, 0.44),
                (0.02, 0.34, 0.44),
            ];
            let mut min_d = 9.0_f32;
            for (ox, oy, rs) in lobes {
                let lx = tx + ox * tr;
                let ly = ty + oy * tr * 0.78;
                let lr = tr * rs;
                let d = (((fx - lx) / lr).powi(2) + ((fy - ly) / (lr * 0.80)).powi(2)).sqrt();
                min_d = min_d.min(d);
            }
            min_d
        };

        let rock_d = |fx: f32, fy: f32, rx: f32, ry: f32, rrx: f32, rry: f32| -> f32 {
            let base = (((fx - rx) / rrx).powi(2) + ((fy - ry) / rry).powi(2)).sqrt();
            let wobble = (value_noise2(fx * 0.14 + rx * 0.1, fy * 0.14 + ry * 0.1) - 0.5) * 0.22;
            base + wobble
        };

        // 1. Classify virtual pixel grid
        for y in 0..vh {
            for x in 0..vw {
                let fx = x as f32;
                let fy = y as f32;
                let idx = self.vidx(x, y);

                let sdf = lagoon_sdf(fx, fy);
                let edge_warp = (value_noise2(fx * 0.042, fy * 0.042) - 0.5) * 0.036;
                let d_land = sdf + edge_warp;

                let mut kind = TileKind::Water;
                if d_land >= 0.0 {
                    let wf_gorge = (-((fx - WATERFALL_X) / 70.0).powi(2)).exp();
                    let end_taper =
                        smoothstep_f(86.0, 160.0, fx) * (1.0 - smoothstep_f(360.0, 420.0, fx));
                    let cliff_lip =
                        21.0 + wf_gorge * 7.5 + 6.0 * (value_noise2(fx * 0.035, fy * 0.035) - 0.5);
                    let cliff_height =
                        (28.0 + wf_gorge * 18.0 + 7.5 * ((fx - 158.0) * 0.02).sin()) * end_taper;
                    let cliff_bottom = cliff_lip + cliff_height;

                    let beach_w = if fx < 225.0 {
                        (-((fy - 165.0) / 57.0).powi(2)).exp()
                    } else {
                        0.0
                    };
                    let max_sand = 0.070 + 0.165 * beach_w;

                    if cliff_height > 4.5 && fy < cliff_bottom {
                        kind = if fy < cliff_lip {
                            TileKind::CliffTop
                        } else {
                            TileKind::CliffWall
                        };
                    } else if d_land < 0.035 {
                        kind = TileKind::WetSand;
                    } else if d_land < max_sand {
                        kind = TileKind::DrySand;
                    } else {
                        kind = TileKind::Grass;
                    }
                }

                let wf_rel_y =
                    ((fy - WATERFALL_TOP_Y) / (WATERFALL_BOT_Y - WATERFALL_TOP_Y)).clamp(0.0, 1.0);
                let wf_hw_here = (WATERFALL_HALF_W * (0.86 + 0.20 * wf_rel_y)).floor();
                if (fx - WATERFALL_X).abs() <= wf_hw_here
                    && fy >= WATERFALL_TOP_Y + 1.0
                    && fy <= WATERFALL_BOT_Y
                {
                    kind = TileKind::Waterfall;
                }

                // Carve the plunge gully under the falls so the pool meets the cascade across
                // its full width (previously a cliff lip notched both sides of the foot).
                let plunge_dx = fx - WATERFALL_X;
                if plunge_dx >= -15.5
                    && plunge_dx <= 14.5
                    && fy > WATERFALL_BOT_Y + 1.0
                    && fy <= WATERFALL_BOT_Y + 3.5
                    && kind == TileKind::CliffWall
                {
                    kind = TileKind::Water;
                }

                // Lily pads are painted after bed dressing so their wedge notches remain real
                // animated `TileKind::Water` instead of flat cyan stickers.
                for &(sx, sy, srx, sry) in &shore_stones {
                    if ((fx - sx) / srx).powi(2) + ((fy - sy) / sry).powi(2) <= 1.0 {
                        kind = TileKind::FlatShoreStone;
                    }
                }
                for &(rx, ry, rrx, rry) in &rocks {
                    if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.0 {
                        kind = TileKind::Rock;
                    }
                }
                for &(tx, ty, tr) in &trees {
                    if tree_lobe_d(fx, fy, tx, ty, tr) <= 1.0 && d_land >= -0.02 {
                        kind = TileKind::Tree;
                    }
                }

                self.view_kinds[idx] = kind;
                self.view_solid[idx] = !matches!(kind, TileKind::Water | TileKind::LilyPad);
            }
        }

        // 2. Foreshortened 3/4 Distance Transform
        let mut nearest = vec![(10_000i32, 10_000i32); vw * vh];
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    nearest[idx] = (0, 0);
                }
            }
        }
        let inv_y = 1.0 / y_scale;
        let metric = |dx: i32, dy: i32| -> f32 {
            let fx = dx as f32;
            let fy = dy as f32 * inv_y;
            fx * fx + fy * fy
        };
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(-1isize, 0isize), (0, -1), (-1, -1), (1, -1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }
        for y in (0..vh).rev() {
            for x in (0..vw).rev() {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(1isize, 0isize), (0, 1), (1, 1), (-1, 1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }

        // 3. Explicit 2-Tier Cenote Bathymetry scaled cleanly to 480×270
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    self.view_depth[idx] = 0.0;
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let (dx, dy) = nearest[idx];
                let shore_dist = metric(dx, dy).sqrt();

                let shelf = (shore_dist / 63.0).clamp(0.0, 1.0).powf(0.88) * 0.28;
                let n_warp = (value_noise2(fx * 0.032 + 3.1, fy * 0.032 - 1.7) - 0.5) * 0.22;
                let cen_r = (((fx - CENOTE_CX) / CENOTE_RX).powi(2)
                    + ((fy - CENOTE_CY) / CENOTE_RY).powi(2))
                .sqrt()
                    + n_warp;

                let drop_wall = 1.0 - smoothstep_f(0.76, 1.08, cen_r);
                let abyss_bowl = (1.0 - smoothstep_f(0.0, 0.85, cen_r)) * 0.30;
                let wf_r = (((fx - WATERFALL_X) / 42.0).powi(2)
                    + ((fy - (WATERFALL_BOT_Y + 16.0)) / 27.0).powi(2))
                .sqrt();
                let wf_basin = (1.0 - smoothstep_f(0.25, 1.0, wf_r)) * 0.22;

                let shore_clamp = smoothstep_f(0.0, 18.0, shore_dist);
                self.view_depth[idx] =
                    (shelf + (drop_wall * 0.44 + abyss_bowl + wf_basin) * shore_clamp)
                        .clamp(0.03, 1.0);
            }
        }

        // Downsample solid & depth into `SIM_WIDTH × SIM_HEIGHT` (`240×135`)
        let sx_ratio = (vw / self.width.max(1)).max(1);
        let sy_ratio = (vh / self.height.max(1)).max(1);
        for sy in 0..self.height {
            for sx in 0..self.width {
                let vx = (sx * sx_ratio).min(vw - 1);
                let vy = (sy * sy_ratio).min(vh - 1);
                let v_idx = self.vidx(vx, vy);
                let s_idx = self.idx(sx, sy);
                self.solid[s_idx] = self.view_solid[v_idx];
                self.depth[s_idx] = self.view_depth[v_idx];
            }
        }

        // 4. Hard-edged cast shadows & vertical reflection distance map
        self.view_shadow.fill(0.0);
        self.view_refl_dist.fill(0);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    continue;
                }
                let mut sh = 0.0_f32;
                for step in 1..=10usize {
                    let sx = x as isize - (step as f32 * 0.4).round() as isize;
                    let sy = y as isize - step as isize;
                    if sx >= 0 && sy >= 0 && (sx as usize) < vw && (sy as usize) < vh {
                        let k = self.view_kinds[self.vidx(sx as usize, sy as usize)];
                        if matches!(k, TileKind::CliffWall | TileKind::Rock | TileKind::Tree) {
                            sh = 1.0;
                            break;
                        }
                    }
                }
                self.view_shadow[idx] = sh;

                for d in 1..=REFL_DIST_MAX {
                    if y < d {
                        break;
                    }
                    let up_k = self.view_kinds[self.vidx(x, y - d)];
                    if !matches!(up_k, TileKind::Water | TileKind::LilyPad) {
                        // First land row north of this water pixel: the shoreline the water
                        // shader mirrors scene art across (grass, sand, trees, rocks, cliffs).
                        self.view_refl_dist[idx] = d as u8;
                        break;
                    }
                }
            }
        }

        // 5. Bake CRISP 3-tone cel-shaded pixel clusters with 1px dark rim/edge accents!
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];
                let cl = cluster_noise(fx, fy, 4.0);
                let south_water = y + 1 < vh && !self.view_solid[self.vidx(x, y + 1)];
                let any_neighbor_diff = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                    let nx = x as i32 + ox;
                    let ny = y as i32 + oy;
                    self.in_view_bounds(nx, ny)
                        && self.view_kinds[self.vidx(nx as usize, ny as usize)] != kind
                });

                let color = match kind {
                    TileKind::Water => {
                        paint_bed_pixel(fx, fy, self.view_depth[idx], BedStyle::Cenote)
                    }
                    TileKind::LilyPad => LILY_MID,
                    TileKind::DrySand => {
                        // Crisp 3-tone pixel sand clusters + 1px dark rim against water
                        let n_outer = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                            let nx = x as i32 + ox;
                            let ny = y as i32 + oy;
                            self.in_view_bounds(nx, ny)
                                && self.view_kinds[self.vidx(nx as usize, ny as usize)] == TileKind::Grass
                        });
                        if n_outer && cl > 0.48 {
                            GRASS_SHAD
                        } else if cl > 0.62 {
                            SAND_HI
                        } else if cl < 0.24 {
                            SAND_WET
                        } else {
                            SAND_MID
                        }
                    }
                    TileKind::WetSand => {
                        if south_water {
                            SAND_RIM
                        } else if cl > 0.68 {
                            SAND_MID
                        } else {
                            SAND_WET
                        }
                    }
                    TileKind::Grass => {
                        // Clean broad 3-tone cel meadow patches (no noisy 4x4 camo!) + crisp rare grass blades
                        let patch = value_noise2(fx * 0.048, fy * 0.048);
                        if patch > 0.66 {
                            GRASS_HI
                        } else if patch < 0.28 {
                            GRASS_SHAD
                        } else if (x % 19 == 4 && y % 17 == 6) || (x % 29 == 11 && y % 23 == 9) {
                            GRASS_HI
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffTop => {
                        if south_water || (y + 1 < vh && self.view_kinds[self.vidx(x, y + 1)] == TileKind::CliffWall) {
                            MOSS_HI
                        } else if cl > 0.62 {
                            GRASS_HI
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffWall => {
                        // Crisp 3-tone stepped rock strata + dark 1px base edge + hanging moss clusters
                        let north_top = y > 0 && self.view_kinds[self.vidx(x, y - 1)] == TileKind::CliffTop;
                        let vine = cluster_noise(fx, fy * 0.5, 3.0);
                        if south_water {
                            ROCK_OUTLINE
                        } else if north_top || (fy < 36.0 && vine > 0.56) {
                            if vine > 0.72 { MOSS_HI } else { MOSS_MID }
                        } else if (y % 9 == 0 && cl > 0.35) || fy > 48.0 {
                            CLIFF_SHAD
                        } else if fy < 30.0 || cl > 0.64 {
                            CLIFF_HI
                        } else {
                            CLIFF_MID
                        }
                    }
                    TileKind::Waterfall => [26, 40, 52, 255], // wet stone behind the shader-drawn fall
                    TileKind::FlatShoreStone => {
                        let mut c = CLIFF_MID;
                        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
                            let nx = (fx - sx) / srx;
                            let ny = (fy - sy) / sry;
                            if nx * nx + ny * ny <= 1.05 {
                                let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 11);
                                c = paint_shore_stone_pixel(sk, fx, fy, nx, ny, si as i32 + 11);
                            }
                        }
                        c
                    }
                    TileKind::Rock => {
                        let mut c = CLIFF_MID;
                        let wet_edge = south_water
                            || (y + 2 < vh && self.view_kinds[self.vidx(x, y + 2)] == TileKind::Water);
                        for (ri, &(rx, ry, rrx, rry)) in rocks.iter().enumerate() {
                            if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.02 {
                                let nx = (fx - rx) / rrx;
                                let ny = (fy - ry) / rry;
                                let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 37);
                                let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
                                c = paint_water_rock_pixel(rk, fx, fy, nx, ny, rk_seed, wet_edge);
                            }
                        }
                        c
                    }
                    TileKind::Tree => {
                        if any_neighbor_diff {
                            TREE_OUTLINE
                        } else {
                            let mut c = TREE_MID;
                            for &(tx, ty, tr) in &trees {
                                if tree_lobe_d(fx, fy, tx, ty, tr) <= 1.04 {
                                    let nx = (fx - tx) / tr;
                                    let ny = (fy - ty) / (tr * 0.80);
                                    let lit = -(nx * 0.6 + ny * 0.8) + (cl - 0.5) * 0.55;
                                    c = if lit > 0.32 {
                                        TREE_HI
                                    } else if lit < -0.26 {
                                        TREE_SHAD
                                    } else {
                                        TREE_MID
                                    };
                                }
                            }
                            c
                        }
                    }
                };
                self.terrain_rgba[idx] = color;
            }
        }

        self.stamp_bed_dressing(BedStyle::Cenote);
        self.paint_procedural_shore_cobbles(self.scene_kind, (self.flora_seed & 0x7FFF) as i32, 0.34);
        let mut rock_stamps = Vec::new();
        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
            let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 11);
            if let Some(st) = self.paint_shore_stone(sx, sy, srx, sry, sk, si as i32 + 11) {
                rock_stamps.push(st);
            }
        }
        for (ri, &(rx, ry, rrx, rry)) in rocks.iter().enumerate() {
            let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 37);
            let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
            if let Some(st) = self.paint_water_boulder(rx, ry, rrx, rry, rk, rk_seed) {
                rock_stamps.push(st);
            }
        }

        // Procedural Cenote flora driven by bathymetry, rocks, cliff shadows, and `flora_seed`
        // (keeps player start, west beach entry, and waterfall plunge gully clear).
        let keep_clear: [(f32, f32, f32); 2] = [
            (PLAYER_START_X, PLAYER_START_Y, 34.0),
            (WATERFALL_X, WATERFALL_BOT_Y + 6.0, 26.0),
        ];
        self.generate_procedural_flora(
            FloraProfile {
                seed: (self.flora_seed & 0x7FFF) as i32,
                lily_bloom: LilyBloom::PinkLotus,
                lily_prob: 0.42,
                royal_lily_prob: 0.42,
                hyacinth_prob: 0.20,
                lettuce_prob: 0.26,
                azolla_prob: 0.24,
                max_calm_flow: 1.0,
                lily_depth: (0.06, 0.42),
                preserve_center_mirror: false,
                reed_style: ReedStyle::TropicalSedge,
                reed_prob: 0.36,
                horsetail_prob: 0.18,
                marigold_prob: 0.0,
                fern_prob: 0.38,
                taro_prob: 0.28,
                liana_prob: 0.44,
                duckweed_prob: 0.30,
                sea_oats_prob: 0.0,
                morning_glory_prob: 0.0,
                tide_pool_prob: 0.0,
            },
            &keep_clear,
        );

        // 5. Bake world-shader inputs: [height_px, gloss, kind_code, canopy_density].
        //    Consumed by `world_shader.wesl` for height-field sun shadows, contact AO, sky
        //    fill/rim lights and wet-sand / wet-rock / cliff sky reflections.
        self.world_rgba.fill([0, 0, 0, 0]);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];

                let mut height = 0.0_f32;
                let mut gloss = 0.0_f32;
                let mut code = WORLD_KIND_GROUND;
                let mut density = 0.0_f32;

                match kind {
                    TileKind::Tree => {
                        code = WORLD_KIND_CANOPY;
                        for &(tx, ty, tr) in &trees {
                            let d = tree_lobe_d(fx, fy, tx, ty, tr);
                            if d <= 1.0 {
                                let dome = (1.0 - d * d).max(0.0).sqrt() * tr * 0.62;
                                height = height.max(dome);
                                density = density.max(1.0 - d);
                            }
                        }
                    }
                    TileKind::Rock => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(rx, ry, rrx, rry) in &rocks {
                            let d = rock_d(fx, fy, rx, ry, rrx, rry);
                            if d <= 1.0 {
                                height = height.max((1.0 - d * d).max(0.0).sqrt() * rry * 1.35);
                            }
                        }
                        let near = 1.0 - (lagoon_sdf(fx, fy).max(0.0) / 0.115).clamp(0.0, 1.0);
                        gloss = 0.22 + 0.30 * near;
                    }
                    TileKind::FlatShoreStone => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(sx, sy, srx, sry) in &shore_stones {
                            let r2 = ((fx - sx) / srx).powi(2) + ((fy - sy) / sry).powi(2);
                            if r2 <= 1.0 {
                                height = height.max((1.0 - r2).max(0.0).sqrt() * sry);
                            }
                        }
                        let near = 1.0 - (lagoon_sdf(fx, fy).max(0.0) / 0.115).clamp(0.0, 1.0);
                        gloss = 0.28 + 0.26 * near;
                    }
                    TileKind::CliffTop | TileKind::CliffWall => {
                        // Lagoon ring cliffs: derive the real height from the same lips used
                        // to classify them, so the cliff top casts deep shadows into the cove
                        // and the wall face picks up sky rim light.
                        let wf_gorge = (-((fx - WATERFALL_X) / 70.0).powi(2)).exp();
                        let end_taper = smoothstep_f(86.0, 160.0, fx)
                            * (1.0 - smoothstep_f(360.0, 420.0, fx));
                        let cliff_lip = 21.0 + wf_gorge * 7.5
                            + 6.0 * (value_noise2(fx * 0.035, fy * 0.035) - 0.5);
                        let cliff_height =
                            (28.0 + wf_gorge * 18.0 + 7.5 * ((fx - 158.0) * 0.02).sin())
                                * end_taper;
                        let cliff_bottom = cliff_lip + cliff_height;
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        height = if kind == TileKind::CliffTop {
                            cliff_height * 0.45
                        } else {
                            ((cliff_bottom - fy).clamp(0.0, cliff_height)) * 0.45
                        };
                        gloss = 0.05;
                    }
                    TileKind::LilyPad => {
                        code = WORLD_KIND_LILY;
                        gloss = 0.22;
                    }
                    TileKind::WetSand => {
                        gloss = 0.16;
                    }
                    TileKind::DrySand => {
                        let dl = lagoon_sdf(fx, fy).max(0.0);
                        gloss = ((0.12 - dl) / 0.085).clamp(0.0, 1.0) * 0.10;
                    }
                    _ => {}
                }

                self.world_rgba[idx] = [
                    height.round().clamp(0.0, 255.0) as u8,
                    (gloss.clamp(0.0, 1.0) * 255.0).round() as u8,
                    code,
                    (density.clamp(0.0, 1.0) * 255.0).round() as u8,
                ];
            }
        }
        self.bake_boulder_world_relief(&rock_stamps);
    }

    /// Builds the crisp cel-shaded `480×270` **Stillwater Pond** test scene: a calm
    /// enclosed pond ringed by a grassy meadow, sandy banks, shoreline stones, boulders,
    /// lily pads and shade trees. Its deep water is the testbed for the real sky-cubemap
    /// reflection path in `water_pixel.wesl` (scene mode 3).
    fn build_pond_scene(&mut self) {
        let vw = self.view_w;
        let vh = self.view_h;
        let y_scale = PERSPECTIVE_Y_SCALE.clamp(0.35, 1.0);

        let trees: [(f32, f32, f32); 10] = [
            (72.0, 64.0, 30.0),
            (146.0, 34.0, 27.0),
            (236.0, 20.0, 24.0),
            (320.0, 30.0, 28.0),
            (404.0, 62.0, 31.0),
            (440.0, 136.0, 26.0),
            (426.0, 212.0, 29.0),
            (356.0, 244.0, 26.0),
            (56.0, 150.0, 28.0),
            (62.0, 232.0, 30.0),
        ];

        let rocks: [(f32, f32, f32, f32); 5] = [
            (150.0, 128.0, 15.0, 9.5),
            (330.0, 166.0, 14.0, 9.0),
            (204.0, 210.0, 13.0, 8.0),
            (345.0, 106.0, 11.0, 7.5),
            (116.0, 186.0, 12.0, 8.0),
        ];

        let shore_stones: [(f32, f32, f32, f32); 3] = [
            (208.0, 214.0, 9.0, 5.6),
            (238.0, 220.0, 10.0, 6.0),
            (262.0, 213.0, 7.8, 4.8),
        ];

        // Small still puddles on the bank for the world shader's sky-mirror gloss.
        let puddles: [(f32, f32, f32, f32); 4] = [
            (152.0, 222.0, 9.0, 4.0),
            (324.0, 222.0, 10.5, 4.2),
            (322.0, 98.0, 7.5, 3.2),
            (136.0, 108.0, 7.0, 3.0),
        ];

        let tree_lobe_d = |fx: f32, fy: f32, tx: f32, ty: f32, tr: f32| -> f32 {
            let lobes: [(f32, f32, f32); 6] = [
                (0.0, 0.0, 0.62),
                (-0.42, 0.14, 0.48),
                (0.42, 0.12, 0.46),
                (-0.26, -0.34, 0.45),
                (0.28, -0.32, 0.44),
                (0.02, 0.34, 0.44),
            ];
            let mut min_d = 9.0_f32;
            for (ox, oy, rs) in lobes {
                let lx = tx + ox * tr;
                let ly = ty + oy * tr * 0.78;
                let lr = tr * rs;
                let d = (((fx - lx) / lr).powi(2) + ((fy - ly) / (lr * 0.80)).powi(2)).sqrt();
                min_d = min_d.min(d);
            }
            min_d
        };

        let rock_d = |fx: f32, fy: f32, rx: f32, ry: f32, rrx: f32, rry: f32| -> f32 {
            let base = (((fx - rx) / rrx).powi(2) + ((fy - ry) / rry).powi(2)).sqrt();
            let wobble = (value_noise2(fx * 0.14 + rx * 0.1, fy * 0.14 + ry * 0.1) - 0.5) * 0.22;
            base + wobble
        };

        // 1. Classify virtual pixel grid
        for y in 0..vh {
            for x in 0..vw {
                let fx = x as f32;
                let fy = y as f32;
                let idx = self.vidx(x, y);

                let sdf = pond_sdf(fx, fy);
                let edge_warp = (value_noise2(fx * 0.042, fy * 0.042) - 0.5) * 0.036;
                let d_land = sdf + edge_warp;

                let mut kind = TileKind::Water;
                if d_land >= 0.0 {
                    // Wider golden sand apron on the south bank where the player enters.
                    let south_beach =
                        smoothstep_f(0.0, 1.0, (fy - POND_CY) / POND_RY) * 0.060;
                    let max_sand = 0.075 + south_beach;
                    if d_land < 0.032 {
                        kind = TileKind::WetSand;
                    } else if d_land < max_sand {
                        kind = TileKind::DrySand;
                    } else {
                        kind = TileKind::Grass;
                    }
                }

                // Lily pads are painted after bed dressing so their wedge notches remain real
                // animated `TileKind::Water`.
                for &(sx, sy, srx, sry) in &shore_stones {
                    if ((fx - sx) / srx).powi(2) + ((fy - sy) / sry).powi(2) <= 1.0 {
                        kind = TileKind::FlatShoreStone;
                    }
                }
                for &(rx, ry, rrx, rry) in &rocks {
                    if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.0 {
                        kind = TileKind::Rock;
                    }
                }
                for &(tx, ty, tr) in &trees {
                    if tree_lobe_d(fx, fy, tx, ty, tr) <= 1.0 && d_land >= -0.02 {
                        kind = TileKind::Tree;
                    }
                }

                self.view_kinds[idx] = kind;
                self.view_solid[idx] = !matches!(kind, TileKind::Water | TileKind::LilyPad);
            }
        }

        // 2. Foreshortened 3/4 Distance Transform
        let mut nearest = vec![(10_000i32, 10_000i32); vw * vh];
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    nearest[idx] = (0, 0);
                }
            }
        }
        let inv_y = 1.0 / y_scale;
        let metric = |dx: i32, dy: i32| -> f32 {
            let fx = dx as f32;
            let fy = dy as f32 * inv_y;
            fx * fx + fy * fy
        };
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(-1isize, 0isize), (0, -1), (-1, -1), (1, -1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }
        for y in (0..vh).rev() {
            for x in (0..vw).rev() {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(1isize, 0isize), (0, 1), (1, 1), (-1, 1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }

        // 3. Pond bathymetry: gentle sandy shelf into a rounded mirror pool with a deep heart.
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    self.view_depth[idx] = 0.0;
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let (dx, dy) = nearest[idx];
                let shore_dist = metric(dx, dy).sqrt();

                let shelf = (shore_dist / 54.0).clamp(0.0, 1.0).powf(0.82) * 0.30;
                let n_warp = (value_noise2(fx * 0.034 + 2.3, fy * 0.034 - 1.1) - 0.5) * 0.16;
                let pond_r = (((fx - POND_CX) / POND_RX).powi(2)
                    + ((fy - POND_CY) / POND_RY).powi(2))
                .sqrt()
                    + n_warp;
                let deep_bowl = (1.0 - smoothstep_f(0.16, 0.82, pond_r)) * 0.52;
                let shore_clamp = smoothstep_f(0.0, 14.0, shore_dist);
                self.view_depth[idx] = (shelf + deep_bowl * shore_clamp).clamp(0.03, 1.0);
            }
        }

        // Downsample solid & depth into `SIM_WIDTH × SIM_HEIGHT` (`240×135`)
        let sx_ratio = (vw / self.width.max(1)).max(1);
        let sy_ratio = (vh / self.height.max(1)).max(1);
        for sy in 0..self.height {
            for sx in 0..self.width {
                let vx = (sx * sx_ratio).min(vw - 1);
                let vy = (sy * sy_ratio).min(vh - 1);
                let v_idx = self.vidx(vx, vy);
                let s_idx = self.idx(sx, sy);
                self.solid[s_idx] = self.view_solid[v_idx];
                self.depth[s_idx] = self.view_depth[v_idx];
            }
        }

        // 4. Hard-edged cast shadows & vertical reflection distance map
        self.view_shadow.fill(0.0);
        self.view_refl_dist.fill(0);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    continue;
                }
                let mut sh = 0.0_f32;
                for step in 1..=10usize {
                    let sx = x as isize - (step as f32 * 0.4).round() as isize;
                    let sy = y as isize - step as isize;
                    if sx >= 0 && sy >= 0 && (sx as usize) < vw && (sy as usize) < vh {
                        let k = self.view_kinds[self.vidx(sx as usize, sy as usize)];
                        if matches!(k, TileKind::CliffWall | TileKind::Rock | TileKind::Tree) {
                            sh = 1.0;
                            break;
                        }
                    }
                }
                self.view_shadow[idx] = sh;

                for d in 1..=REFL_DIST_MAX {
                    if y < d {
                        break;
                    }
                    let up_k = self.view_kinds[self.vidx(x, y - d)];
                    if !matches!(up_k, TileKind::Water | TileKind::LilyPad) {
                        // First land row north of this water pixel: the shoreline the water
                        // shader mirrors scene art across (grass, sand, trees, rocks, cliffs).
                        self.view_refl_dist[idx] = d as u8;
                        break;
                    }
                }
            }
        }

        // 5. Bake CRISP 3-tone cel-shaded pixel clusters with 1px dark rim/edge accents!
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];
                let cl = cluster_noise(fx, fy, 4.0);
                let south_water = y + 1 < vh && !self.view_solid[self.vidx(x, y + 1)];
                let any_neighbor_diff = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                    let nx = x as i32 + ox;
                    let ny = y as i32 + oy;
                    self.in_view_bounds(nx, ny)
                        && self.view_kinds[self.vidx(nx as usize, ny as usize)] != kind
                });

                let color = match kind {
                    TileKind::Water => {
                        paint_bed_pixel(fx, fy, self.view_depth[idx], BedStyle::Pond)
                    }
                    TileKind::LilyPad => LILY_MID,
                    TileKind::DrySand => {
                        // Crisp 3-tone pixel sand clusters + 1px dark rim against grass
                        let n_outer = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                            let nx = x as i32 + ox;
                            let ny = y as i32 + oy;
                            self.in_view_bounds(nx, ny)
                                && self.view_kinds[self.vidx(nx as usize, ny as usize)] == TileKind::Grass
                        });
                        if n_outer && cl > 0.48 {
                            GRASS_SHAD
                        } else if cl > 0.62 {
                            SAND_HI
                        } else if cl < 0.24 {
                            SAND_WET
                        } else {
                            SAND_MID
                        }
                    }
                    TileKind::WetSand => {
                        if south_water {
                            SAND_RIM
                        } else if cl > 0.68 {
                            SAND_MID
                        } else {
                            SAND_WET
                        }
                    }
                    TileKind::Grass => {
                        // Clean broad 3-tone cel meadow patches + crisp rare grass blades
                        let patch = value_noise2(fx * 0.048, fy * 0.048);
                        if patch > 0.66 {
                            GRASS_HI
                        } else if patch < 0.28 {
                            GRASS_SHAD
                        } else if (x % 19 == 4 && y % 17 == 6) || (x % 29 == 11 && y % 23 == 9) {
                            GRASS_HI
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffTop => {
                        if south_water || (y + 1 < vh && self.view_kinds[self.vidx(x, y + 1)] == TileKind::CliffWall) {
                            MOSS_HI
                        } else if cl > 0.62 {
                            GRASS_HI
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffWall => {
                        // Crisp 3-tone stepped rock strata + dark 1px base edge + hanging moss clusters
                        let north_top = y > 0 && self.view_kinds[self.vidx(x, y - 1)] == TileKind::CliffTop;
                        let vine = cluster_noise(fx, fy * 0.5, 3.0);
                        if south_water {
                            ROCK_OUTLINE
                        } else if north_top || (fy < 36.0 && vine > 0.56) {
                            if vine > 0.72 { MOSS_HI } else { MOSS_MID }
                        } else if (y % 9 == 0 && cl > 0.35) || fy > 48.0 {
                            CLIFF_SHAD
                        } else if fy < 30.0 || cl > 0.64 {
                            CLIFF_HI
                        } else {
                            CLIFF_MID
                        }
                    }
                    TileKind::Waterfall => COLOR_SHALLOW, // animated strictly pixel-snapped in shader
                    TileKind::FlatShoreStone => {
                        let mut c = CLIFF_MID;
                        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
                            let nx = (fx - sx) / srx;
                            let ny = (fy - sy) / sry;
                            if nx * nx + ny * ny <= 1.05 {
                                let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 11);
                                c = paint_shore_stone_pixel(sk, fx, fy, nx, ny, si as i32 + 11);
                            }
                        }
                        c
                    }
                    TileKind::Rock => {
                        let mut c = CLIFF_MID;
                        let wet_edge = south_water
                            || (y + 2 < vh && self.view_kinds[self.vidx(x, y + 2)] == TileKind::Water);
                        for (ri, &(rx, ry, rrx, rry)) in rocks.iter().enumerate() {
                            if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.02 {
                                let nx = (fx - rx) / rrx;
                                let ny = (fy - ry) / rry;
                                let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 37);
                                let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
                                c = paint_water_rock_pixel(rk, fx, fy, nx, ny, rk_seed, wet_edge);
                            }
                        }
                        c
                    }
                    TileKind::Tree => {
                        if any_neighbor_diff {
                            TREE_OUTLINE
                        } else {
                            let mut c = TREE_MID;
                            for &(tx, ty, tr) in &trees {
                                if tree_lobe_d(fx, fy, tx, ty, tr) <= 1.04 {
                                    let nx = (fx - tx) / tr;
                                    let ny = (fy - ty) / (tr * 0.80);
                                    let lit = -(nx * 0.6 + ny * 0.8) + (cl - 0.5) * 0.55;
                                    c = if lit > 0.32 {
                                        TREE_HI
                                    } else if lit < -0.26 {
                                        TREE_SHAD
                                    } else {
                                        TREE_MID
                                    };
                                }
                            }
                            c
                        }
                    }
                };
                self.terrain_rgba[idx] = color;
            }
        }

        self.stamp_bed_dressing(BedStyle::Pond);
        self.paint_procedural_shore_cobbles(self.scene_kind, (self.flora_seed & 0x7FFF) as i32, 0.38);
        let mut rock_stamps = Vec::new();
        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
            let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 11);
            if let Some(st) = self.paint_shore_stone(sx, sy, srx, sry, sk, si as i32 + 11) {
                rock_stamps.push(st);
            }
        }
        for (ri, &(rx, ry, rrx, rry)) in rocks.iter().enumerate() {
            let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 37);
            let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
            if let Some(st) = self.paint_water_boulder(rx, ry, rrx, rry, rk, rk_seed) {
                rock_stamps.push(st);
            }
        }

        // Procedural Pond flora: cream water lilies, cattails/blue-flag irises, mossy bank ferns,
        // and lee duckweed — keeps the central mirror sky reflection and south entry open.
        let keep_clear: [(f32, f32, f32); 2] = [
            (POND_PLAYER_START_X, POND_PLAYER_START_Y, 26.0),
            (POND_PLAYER_START_X, POND_CY + POND_RY - 2.0, 20.0),
        ];
        self.generate_procedural_flora(
            FloraProfile {
                seed: (self.flora_seed & 0x7FFF) as i32,
                lily_bloom: LilyBloom::CreamLily,
                lily_prob: 0.56,
                royal_lily_prob: 0.0,
                hyacinth_prob: 0.36,
                lettuce_prob: 0.34,
                azolla_prob: 0.20,
                max_calm_flow: 1.0,
                lily_depth: (0.05, 0.44),
                preserve_center_mirror: true,
                reed_style: ReedStyle::CattailIris,
                reed_prob: 0.42,
                horsetail_prob: 0.28,
                marigold_prob: 0.36,
                fern_prob: 0.40,
                taro_prob: 0.0,
                liana_prob: 0.0,
                duckweed_prob: 0.34,
                sea_oats_prob: 0.0,
                morning_glory_prob: 0.0,
                tide_pool_prob: 0.0,
            },
            &keep_clear,
        );

        // 6. Bake world-shader inputs: [height_px, gloss, kind_code, canopy_density].
        //    Consumed by `world_shader.wesl` for real height-field sun shadows, contact AO,
        //    sky ambient/rim light and wet-sand / puddle cubemap reflections.
        self.world_rgba.fill([0, 0, 0, 0]);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];

                let mut height = 0.0_f32;
                let mut gloss = 0.0_f32;
                let mut code = WORLD_KIND_GROUND;
                let mut density = 0.0_f32;

                match kind {
                    TileKind::Tree => {
                        code = WORLD_KIND_CANOPY;
                        for &(tx, ty, tr) in &trees {
                            let d = tree_lobe_d(fx, fy, tx, ty, tr);
                            if d <= 1.0 {
                                let dome = (1.0 - d * d).max(0.0).sqrt() * tr * 0.62;
                                height = height.max(dome);
                                density = density.max(1.0 - d);
                            }
                        }
                    }
                    TileKind::Rock => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(rx, ry, rrx, rry) in &rocks {
                            let d = rock_d(fx, fy, rx, ry, rrx, rry);
                            if d <= 1.0 {
                                let dome = (1.0 - d * d).max(0.0).sqrt() * rry * 1.35;
                                height = height.max(dome);
                            }
                        }
                        // Water-adjacent boulders gain a wet sheen; dry bank rocks keep light dew.
                        let near = 1.0 - (pond_sdf(fx, fy).max(0.0) / 0.115).clamp(0.0, 1.0);
                        gloss = 0.34 + 0.46 * near;
                    }
                    TileKind::FlatShoreStone => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(sx, sy, srx, sry) in &shore_stones {
                            let r2 = ((fx - sx) / srx).powi(2) + ((fy - sy) / sry).powi(2);
                            if r2 <= 1.0 {
                                height = height.max((1.0 - r2).max(0.0).sqrt() * sry);
                            }
                        }
                        let near = 1.0 - (pond_sdf(fx, fy).max(0.0) / 0.115).clamp(0.0, 1.0);
                        gloss = 0.44 + 0.36 * near;
                    }
                    TileKind::LilyPad => {
                        code = WORLD_KIND_LILY;
                        gloss = 0.30;
                    }
                    TileKind::WetSand => {
                        gloss = 1.0;
                    }
                    TileKind::DrySand => {
                        // Damp golden sand fading toward the dry meadow.
                        let dl = pond_sdf(fx, fy).max(0.0);
                        gloss = ((0.105 - dl) / 0.070).clamp(0.0, 1.0) * 0.55;
                    }
                    _ => {}
                }

                // Still puddles on the bank: flat sky mirrors (stronger than the wet-sand film).
                if matches!(kind, TileKind::Grass | TileKind::DrySand | TileKind::WetSand) {
                    for &(px_c, py_c, prx, pry) in &puddles {
                        if ((fx - px_c) / prx).powi(2) + ((fy - py_c) / pry).powi(2) <= 1.0 {
                            code = WORLD_KIND_PUDDLE;
                            gloss = 1.0;
                            height = 0.0;
                            density = 0.0;
                        }
                    }
                }

                self.world_rgba[idx] = [
                    height.round().clamp(0.0, 255.0) as u8,
                    (gloss.clamp(0.0, 1.0) * 255.0).round() as u8,
                    code,
                    (density.clamp(0.0, 1.0) * 255.0).round() as u8,
                ];
            }
        }
        self.bake_boulder_world_relief(&rock_stamps);
    }

    /// Builds the dedicated **Open Ocean** water-only shot: the whole `480×270` frame is
    /// deep open sea (no shore, islands, rocks or props in view). The baked depth field drops
    /// from fresh mid-ocean blue at the top to the abyss along the bottom, with broad
    /// low-frequency banks warping the depth-band contours; the shader layers rolling swell
    /// arcs, wave marks, live PDE ground swells, whitecaps, glints and sparkles on top.
    fn build_ocean_scene(&mut self) {
        let vw = self.view_w;
        let vh = self.view_h;
        // Every tile is open water: no solid cells, no reflections, no world-FX data.
        self.view_solid.fill(false);
        self.view_shadow.fill(0.0);
        self.view_refl_dist.fill(0);
        self.view_kinds.fill(TileKind::Water);
        self.view_flow_x.fill(0.0);
        self.view_flow_y.fill(0.0);
        self.view_flow_speed.fill(0.0);
        self.view_obstacle_foam.fill(0.0);
        self.view_swamp_veg.fill([0, 0, 0, 0]);
        self.world_rgba.fill([0, 0, 0, 0]);

        // 1. Bake the open-sea depth field and a matching deep-water bed colour.
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let d = ocean_depth_at(x as f32, y as f32);
                self.view_depth[idx] = d;
                self.terrain_rgba[idx] = if d > 0.80 {
                    [8, 38, 82, 255]
                } else if d > 0.56 {
                    [12, 56, 110, 255]
                } else {
                    [18, 78, 136, 255]
                };
            }
        }

        // 2. Downsample depth into the `SIM_WIDTH × SIM_HEIGHT` PDE grid (all cells open).
        let sx_ratio = (vw / self.width.max(1)).max(1);
        let sy_ratio = (vh / self.height.max(1)).max(1);
        for sy in 0..self.height {
            for sx in 0..self.width {
                let vx = (sx * sx_ratio).min(vw - 1);
                let vy = (sy * sy_ratio).min(vh - 1);
                let v_idx = self.vidx(vx, vy);
                let s_idx = self.idx(sx, sy);
                self.solid[s_idx] = false;
                self.depth[s_idx] = self.view_depth[v_idx];
            }
        }
    }

    /// Builds the crisp cel-shaded `480×270` **Gloamfen Swamp** pixel-art scene: a wide
    /// peat-blackwater basin with mud/moss banks, mossy hummock islets, layered cypress,
    /// weeping willows and bare snags wreathed in hanging moss, a plank boardwalk with a
    /// warm lantern, a hollow fallen log with glowcaps, reed and cattail beds, lily pads
    /// and swamp lotus, plus a baked duckweed/algae surface map in `flow_tex`.
    /// Also bakes `world_tex` so the world-FX overlay adds dynamic sun shadows, contact AO,
    /// sky fill and wet-mud / puddle reflections.
    fn build_swamp_scene(&mut self) {
        let vw = self.view_w;
        let vh = self.view_h;
        let y_scale = PERSPECTIVE_Y_SCALE.clamp(0.35, 1.0);

        // ---- Feature tables --------------------------------------------------------
        // Swamp trees: (tx, ty, rx, ry, base_y, kind) with kind 0=cypress, 1=willow, 2=snag.
        let trees: [(f32, f32, f32, f32, f32, u8); 15] = [
            (72.0, 74.0, 32.0, 24.0, 98.0, 0),
            (150.0, 56.0, 34.0, 24.0, 98.0, 1),
            (232.0, 60.0, 30.0, 22.0, 100.0, 0),
            (300.0, 64.0, 22.0, 21.0, 100.0, 2),
            (378.0, 62.0, 34.0, 24.0, 100.0, 1),
            (440.0, 94.0, 28.0, 22.0, 120.0, 0),
            (34.0, 144.0, 26.0, 22.0, 174.0, 0),
            (34.0, 214.0, 28.0, 22.0, 240.0, 1),
            (462.0, 158.0, 26.0, 22.0, 188.0, 0),
            (452.0, 226.0, 25.0, 20.0, 246.0, 2),
            (102.0, 244.0, 24.0, 17.0, 260.0, 0),
            (372.0, 242.0, 26.0, 18.0, 260.0, 1),
            // Islet trees: cypress on the big hummock, willow on the east islet, snag on the west.
            (176.0, 128.0, 20.0, 16.0, 148.0, 0),
            (318.0, 124.0, 17.0, 13.0, 140.0, 1),
            (140.0, 176.0, 10.0, 8.0, 188.0, 2),
        ];

        let rocks: [(f32, f32, f32, f32); 4] = [
            (76.0, 190.0, 13.0, 8.0),
            (208.0, 204.0, 10.0, 6.0),
            (340.0, 216.0, 12.0, 7.5),
            (410.0, 142.0, 11.0, 7.0),
        ];
        // Fallen hollow log: solid capsule from (300, 202) to (348, 194).
        let (log_ax, log_ay, log_bx, log_by, log_r) =
            (300.0_f32, 202.0_f32, 348.0_f32, 194.0_f32, 6.2_f32);

        let islets: [(f32, f32, f32, f32); 3] = [
            (176.0, 138.0, 20.0, 10.0),
            (318.0, 130.0, 17.0, 9.0),
            (140.0, 184.0, 13.0, 6.5),
        ];

        let puddles: [(f32, f32, f32, f32); 5] = [
            (76.0, 224.0, 9.0, 3.6),
            (188.0, 232.0, 9.0, 3.6),
            (298.0, 234.0, 9.0, 3.6),
            (404.0, 208.0, 9.0, 3.6),
            (68.0, 174.0, 8.0, 3.2),
        ];

        // Lily / lotus pads: (cx, cy, rx, ry, flower)
        let lilies: [(f32, f32, f32, f32, bool); 13] = [
            (198.0, 182.0, 8.0, 4.6, false),
            (209.0, 177.5, 6.6, 3.8, true),
            (189.0, 188.5, 5.6, 3.2, false),
            (216.0, 187.0, 5.2, 3.0, false),
            (288.0, 190.0, 8.0, 4.6, true),
            (299.0, 184.0, 6.2, 3.6, false),
            (279.0, 180.0, 5.2, 3.0, false),
            (160.0, 152.0, 6.0, 3.4, false),
            (192.0, 158.0, 6.6, 3.6, true),
            (370.0, 196.0, 7.2, 4.0, false),
            (381.0, 190.0, 5.6, 3.2, true),
            (118.0, 160.0, 6.2, 3.5, false),
            (129.0, 153.5, 5.2, 3.0, true),
        ];

        // Reed / cattail beds: (cx, cy, spread_x, stalk_count)
        let reed_beds: [(f32, f32, f32, i32); 15] = [
            (78.0, 178.0, 11.0, 9),
            (100.0, 198.0, 13.0, 10),
            (124.0, 206.0, 10.0, 8),
            (88.0, 140.0, 12.0, 9),
            (204.0, 108.0, 11.0, 8),
            (270.0, 104.0, 11.0, 8),
            (336.0, 112.0, 10.0, 8),
            (420.0, 198.0, 11.0, 8),
            (430.0, 176.0, 9.0, 6),
            (214.0, 218.0, 8.0, 6),
            (268.0, 216.0, 8.0, 6),
            (196.0, 146.0, 6.0, 5),
            (334.0, 138.0, 6.0, 5),
            // Framing foreground stands at the bottom corners.
            (28.0, 262.0, 16.0, 10),
            (452.0, 262.0, 16.0, 10),
        ];

        let glow_clusters: [(i32, i32); 5] = [
            (322, 196),
            (166, 146),
            (146, 228),
            (333, 213),
            (206, 220),
        ];

        let rock_d = |fx: f32, fy: f32, rx: f32, ry: f32, rrx: f32, rry: f32| -> f32 {
            let base = (((fx - rx) / rrx).powi(2) + ((fy - ry) / rry).powi(2)).sqrt();
            let wobble = (value_noise2(fx * 0.14 + rx * 0.1, fy * 0.14 + ry * 0.1) - 0.5) * 0.22;
            base + wobble
        };

        let islet_edge_px = |fx: f32, fy: f32| -> Option<f32> {
            let mut best: Option<f32> = None;
            for &(ix, iy, irx, iry) in &islets {
                let nx = (fx - ix) / irx;
                let ny = (fy - iy) / iry;
                let e = (nx * nx + ny * ny).sqrt();
                if e <= 1.0 {
                    let edge = (1.0 - e) * irx.min(iry);
                    best = Some(best.map_or(edge, |b: f32| b.max(edge)));
                }
            }
            best
        };

        let dock_plank = |fx: f32, fy: f32| -> bool {
            let walkway = (232.0..=248.0).contains(&fx) && (192.0..=240.0).contains(&fy);
            let platform = (222.0..=258.0).contains(&fx) && (188.0..=199.0).contains(&fy);
            walkway || platform
        };
        let log_hit = |fx: f32, fy: f32| -> f32 { seg_dist(fx, fy, log_ax, log_ay, log_bx, log_by) };
        let puddle_at = |fx: f32, fy: f32| -> (f32, f32, f32) {
            let mut best = (9.0_f32, 0.0_f32, 0.0_f32);
            for &(px_c, py_c, prx, pry) in &puddles {
                let nx = (fx - px_c) / prx;
                let ny = (fy - py_c) / pry;
                let r2 = nx * nx + ny * ny;
                if r2 < best.0 {
                    best = (r2, nx, ny);
                }
            }
            best
        };

        // 1. Classify the virtual pixel grid (land, islets, boardwalk, rocks, log, trees).
        for y in 0..vh {
            for x in 0..vw {
                let fx = x as f32;
                let fy = y as f32;
                let idx = self.vidx(x, y);

                let sdf = swamp_sdf(fx, fy);
                let edge_warp = (value_noise2(fx * 0.040, fy * 0.040) - 0.5) * 0.060;
                let d_land = sdf + edge_warp;
                let islet_edge = islet_edge_px(fx, fy);

                let mut kind = TileKind::Water;
                if d_land >= 0.0 || islet_edge.is_some() {
                    let d_land_px = match islet_edge {
                        Some(edge_px) => edge_px,
                        None => d_land * SWAMP_RX,
                    };
                    let south_mud = smoothstep_f(0.0, 1.0, (fy - SWAMP_CY) / SWAMP_RY) * 6.0;
                    let mud_apron = 8.0 + south_mud;
                    kind = if d_land_px < 2.4 {
                        TileKind::WetSand
                    } else if d_land_px < mud_apron {
                        TileKind::DrySand
                    } else {
                        TileKind::Grass
                    };
                }
                if dock_plank(fx, fy) {
                    kind = TileKind::FlatShoreStone;
                }
                for &(rx, ry, rrx, rry) in &rocks {
                    if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.0 {
                        kind = TileKind::Rock;
                    }
                }
                if log_hit(fx, fy) <= log_r {
                    kind = TileKind::Rock;
                }
                for &(tx, ty, trx, try_, base_y, tkind) in &trees {
                    if swamp_tree_pixel(fx, fy, tx, ty, trx, try_, base_y, tkind) {
                        kind = TileKind::Tree;
                    }
                }

                self.view_kinds[idx] = kind;
                self.view_solid[idx] = !matches!(kind, TileKind::Water | TileKind::LilyPad);
            }
        }

        // 2. Foreshortened 3/4 Distance Transform (shore / islet distance for bathymetry).
        let mut nearest = vec![(10_000i32, 10_000i32); vw * vh];
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    nearest[idx] = (0, 0);
                }
            }
        }
        let inv_y = 1.0 / y_scale;
        let metric = |dx: i32, dy: i32| -> f32 {
            let fx = dx as f32;
            let fy = dy as f32 * inv_y;
            fx * fx + fy * fy
        };
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(-1isize, 0isize), (0, -1), (-1, -1), (1, -1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }
        for y in (0..vh).rev() {
            for x in (0..vw).rev() {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(1isize, 0isize), (0, 1), (1, 1), (-1, 1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }

        // 3. Swamp bathymetry: wide shallow silt shelf with deeper blackwater hollows.
        let mut shore_px = vec![0.0_f32; vw * vh];
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    self.view_depth[idx] = 0.0;
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let (dx, dy) = nearest[idx];
                let shore_dist = metric(dx, dy).sqrt();
                shore_px[idx] = shore_dist;

                let shelf = (shore_dist / 42.0).clamp(0.0, 1.0).powf(0.78) * 0.24;
                let n_warp = (value_noise2(fx * 0.031 + 1.7, fy * 0.031 - 2.1) - 0.5) * 0.12;
                let hollow_c = (((fx - (SWAMP_CX + 10.0)) / 70.0).powi(2)
                    + ((fy - (SWAMP_CY + 4.0)) / 30.0).powi(2))
                .sqrt()
                    + n_warp;
                let hollow_e = (((fx - 392.0) / 38.0).powi(2)
                    + ((fy - 178.0) / 22.0).powi(2))
                .sqrt()
                    + n_warp;
                let hollow_w = (((fx - 118.0) / 30.0).powi(2)
                    + ((fy - 152.0) / 15.0).powi(2))
                .sqrt()
                    + n_warp;
                let deep_c = (1.0 - smoothstep_f(0.20, 1.0, hollow_c)) * 0.50;
                let deep_e = (1.0 - smoothstep_f(0.25, 1.0, hollow_e)) * 0.34;
                let deep_w = (1.0 - smoothstep_f(0.30, 1.0, hollow_w)) * 0.22;
                let shore_clamp = smoothstep_f(0.0, 11.0, shore_dist);
                self.view_depth[idx] =
                    (shelf + (deep_c + deep_e + deep_w).min(0.62) * shore_clamp).clamp(0.03, 1.0);
            }
        }

        // Downsample solid & depth into `SIM_WIDTH × SIM_HEIGHT` (`240×135`).
        let sx_ratio = (vw / self.width.max(1)).max(1);
        let sy_ratio = (vh / self.height.max(1)).max(1);
        for sy in 0..self.height {
            for sx in 0..self.width {
                let vx = (sx * sx_ratio).min(vw - 1);
                let vy = (sy * sy_ratio).min(vh - 1);
                let v_idx = self.vidx(vx, vy);
                let s_idx = self.idx(sx, sy);
                self.solid[s_idx] = self.view_solid[v_idx];
                self.depth[s_idx] = self.view_depth[v_idx];
            }
        }

        // 4. Base terrain colour paint (bed, mud, moss, wood, bark, canopy, rock, log).
        for y in 0..vh {
            for x in 0..vw {
                let fx = x as f32;
                let fy = y as f32;
                let idx = self.vidx(x, y);
                let kind = self.view_kinds[idx];
                let cl = cluster_noise(fx, fy, 4.0);
                let peb = hash2(x as i32 * 7 + 13, y as i32 * 5 + 29);

                let mut color = match kind {
                    TileKind::Water => {
                        paint_bed_pixel(fx, fy, self.view_depth[idx], BedStyle::Swamp)
                    }
                    TileKind::WetSand => {
                        let south_water = y + 1 < vh && !self.view_solid[self.vidx(x, y + 1)];
                        if south_water {
                            SWAMP_MUD_DEEP
                        } else if cl > 0.64 {
                            SWAMP_MUD_MID
                        } else if cl < 0.32 {
                            SWAMP_MUD_DEEP
                        } else if peb > 0.96 {
                            SWAMP_MUD_HI
                        } else {
                            SWAMP_MUD_WET
                        }
                    }
                    TileKind::DrySand => {
                        let n_grass = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                            let nx = x as i32 + ox;
                            let ny = y as i32 + oy;
                            self.in_view_bounds(nx, ny)
                                && self.view_kinds[self.vidx(nx as usize, ny as usize)] == TileKind::Grass
                        });
                        if n_grass && cl > 0.44 {
                            SWAMP_MOSS_SHAD
                        } else if cl > 0.62 {
                            SWAMP_MUD_HI
                        } else if cl < 0.26 {
                            SWAMP_MUD_WET
                        } else if peb > 0.972 {
                            SWAMP_PEBBLE_HI
                        } else {
                            SWAMP_MUD_MID
                        }
                    }
                    TileKind::Grass => {
                        // Calm moss carpets: broad smooth patches, darker forest floor toward
                        // the screen edges and soft shade under each swamp tree crown.
                        let broad = value_noise2(fx * 0.030 + 1.0, fy * 0.038 + 2.0);
                        let mid = value_noise2(fx * 0.085 + 4.3, fy * 0.095 + 0.7);
                        let far = value_noise2(fx * 0.012 + 7.1, fy * 0.012 + 3.9);
                        let mut c = if broad + (mid - 0.5) * 0.45 > 0.63 {
                            SWAMP_MOSS_HI
                        } else if broad + (mid - 0.5) * 0.45 < 0.38 {
                            SWAMP_MOSS_SHAD
                        } else {
                            SWAMP_MOSS_MID
                        };
                        if far > 0.56 {
                            c = if c == SWAMP_MOSS_HI {
                                SWAMP_MOSS_MID
                            } else if c == SWAMP_MOSS_MID {
                                SWAMP_MOSS_SHAD
                            } else {
                                SWAMP_MOSS_DEEP
                            };
                        }
                        for &(tx, ty, trx, try_, base_y, _tk) in &trees {
                            if fy > ty - try_ * 0.2
                                && fy < base_y + 1.0
                                && ((fx - tx) / (trx * 0.86)).abs() < 1.0
                            {
                                c = if far > 0.5 {
                                    SWAMP_MOSS_DEEP
                                } else {
                                    SWAMP_MOSS_SHAD
                                };
                                break;
                            }
                        }
                        if hash2(x as i32 * 3 + 1, y as i32 * 7 + 2) > 0.985 {
                            c = SWAMP_MOSS_HI;
                        } else if hash2(x as i32 * 5 + 9, y as i32 * 3 + 4) < 0.012 {
                            c = SWAMP_MOSS_DEEP;
                        }
                        c
                    }
                    TileKind::CliffTop => {
                        if cl > 0.56 { SWAMP_MOSS_HI } else { SWAMP_MOSS_MID }
                    }
                    TileKind::CliffWall => {
                        if cl > 0.60 { SWAMP_ROCK_HI } else if cl < 0.34 { SWAMP_ROCK_SHAD } else { SWAMP_ROCK_MID }
                    }
                    TileKind::Waterfall => SWAMP_BED_DEEP,
                    TileKind::LilyPad => SWAMP_LILY_MID,
                    TileKind::FlatShoreStone => {
                        // Sunlit plank boardwalk with dark seams, grain flecks and mossy edges.
                        let row = (y as i32) / 5;
                        let seam = (y as i32) % 5 == 4;
                        let grain = hash2((x as i32) / 3 + row * 17, row * 5 + 1);
                        let edge = (x as i32) == 222
                            || (x as i32) == 258
                            || (y as i32 > 199 && ((x as i32) == 232 || (x as i32) == 248));
                        let butt = ((x as i32) + row * 7).rem_euclid(29) == 0;
                        let mut c = if seam {
                            SWAMP_WOOD_DEEP
                        } else if edge {
                            SWAMP_WOOD_SHAD
                        } else if butt {
                            SWAMP_WOOD_SHAD
                        } else if (y as i32) % 5 == 0 {
                            if grain > 0.40 { SWAMP_WOOD_HI } else { SWAMP_WOOD_MID }
                        } else if grain > 0.80 {
                            SWAMP_WOOD_HI
                        } else if grain < 0.22 {
                            SWAMP_WOOD_SHAD
                        } else {
                            SWAMP_WOOD_MID
                        };
                        // Nail heads at the plank ends.
                        let nail_x = (x as i32) == 234
                            || (x as i32) == 246
                            || ((y as i32) < 200 && ((x as i32) == 226 || (x as i32) == 254));
                        if nail_x && (y as i32) % 5 == 1 {
                            c = SWAMP_WOOD_DEEP;
                        }
                        if hash2(x as i32 + 31, y as i32 + 57) > 0.93
                            && ((x as i32) == 222 || (x as i32) == 258)
                        {
                            c = SWAMP_MOSS_SHAD;
                        }
                        c
                    }
                    TileKind::Rock => {
                        let dlog = log_hit(fx, fy);
                        if dlog <= log_r {
                            let abx = log_bx - log_ax;
                            let aby = log_by - log_ay;
                            let len = (abx * abx + aby * aby).sqrt();
                            let t = (((fx - log_ax) * abx + (fy - log_ay) * aby) / (len * len))
                                .clamp(0.0, 1.0);
                            let s = ((fx - log_ax) * aby - (fy - log_ay) * abx) / len;
                            if dlog > log_r - 1.0 {
                                SWAMP_BARK_DEEP
                            } else if t > 0.93 && dlog < log_r * 0.55 {
                                if ((dlog * 1.6) as i32) % 2 == 0 { SWAMP_BARK_SHAD } else { SWAMP_BARK_DEEP }
                            } else if s < -2.2 && cl > 0.38 {
                                if cluster_noise(fx * 1.3, fy * 1.3, 3.0) > 0.60 { SWAMP_MOSS_HI } else { SWAMP_MOSS_MID }
                            } else {
                                let stripe = ((t * len / 4.0).floor() as i32 + (s * 0.8).floor() as i32) & 1;
                                if s < -1.4 {
                                    SWAMP_BARK_HI
                                } else if s > 1.8 {
                                    SWAMP_BARK_SHAD
                                } else if stripe == 0 {
                                    SWAMP_BARK_MID
                                } else {
                                    SWAMP_BARK_SHAD
                                }
                            }
                        } else {
                            let mut c = SWAMP_ROCK_MID;
                            let wet_edge = (y + 1 < vh && self.view_kinds[self.vidx(x, y + 1)] == TileKind::Water)
                                || (y + 2 < vh && self.view_kinds[self.vidx(x, y + 2)] == TileKind::Water);
                            for (ri, &(rx, ry, rrx, rry)) in rocks.iter().enumerate() {
                                let d = rock_d(fx, fy, rx, ry, rrx, rry);
                                if d <= 1.0 {
                                    let nx = (fx - rx) / rrx;
                                    let ny = (fy - ry) / rry;
                                    let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 29 + 5);
                                    let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
                                    c = paint_water_rock_pixel(rk, fx, fy, nx, ny, rk_seed, wet_edge);
                                }
                            }
                            c
                        }
                    }
                    TileKind::Tree => {
                        let mut c = SWAMP_CANOPY_DEEP;
                        for &(tx, ty, trx, try_, base_y, tkind) in &trees {
                            if swamp_tree_trunk(fx, fy, tx, ty, trx, try_, base_y, tkind) {
                                let nx = (fx - tx) / 3.0;
                                let crevice = ((x as i32) + (y as i32) * 3) % 5 == 0;
                                c = if fy > base_y - 2.2 {
                                    SWAMP_BARK_DEEP
                                } else if crevice {
                                    SWAMP_BARK_SHAD
                                } else if nx < -0.25 {
                                    SWAMP_BARK_HI
                                } else if nx > 0.32 {
                                    SWAMP_BARK_SHAD
                                } else {
                                    SWAMP_BARK_MID
                                };
                                if tkind == 1
                                    && cluster_noise(fx * 1.4, fy * 1.4, 3.0) > 0.72
                                    && nx < 0.1
                                {
                                    c = SWAMP_MOSS_SHAD;
                                }
                                break;
                            }
                            if tkind == 2 {
                                if swamp_tree_snag_branch(fx, fy, tx, ty, trx, try_) {
                                    let lit = (fy - ty) / try_;
                                    c = if lit < -0.5 && cl > 0.5 {
                                        SWAMP_BARK_HI
                                    } else if cl > 0.66 && ((x as i32 + y as i32) % 4 == 0) {
                                        SWAMP_MOSS_SHAD
                                    } else if cl < 0.30 {
                                        SWAMP_BARK_DEEP
                                    } else {
                                        SWAMP_BARK_MID
                                    };
                                    break;
                                }
                                continue;
                            }
                            let cd = swamp_tree_canopy_d(fx, fy, tx, ty, trx, try_, tkind);
                            if cd <= 0.0 {
                                let nx = (fx - tx) / trx;
                                let ny = (fy - ty) / try_;
                                let leaf = cluster_noise(fx * 1.35, fy * 1.35, 3.0);
                                let lit = -(nx * 0.62 + ny * 0.90) + (leaf - 0.5) * 1.00;
                                let dab = hash2((x as i32) / 2 + 1, (y as i32) / 2 + 2);
                                c = if cd > -0.035 {
                                    SWAMP_CANOPY_DEEP
                                } else if dab > 0.94 && lit < 0.18 {
                                    SWAMP_CANOPY_DEEP
                                } else if lit > 0.26 {
                                    SWAMP_CANOPY_HI
                                } else if lit > -0.06 {
                                    SWAMP_CANOPY_MID
                                } else if lit > -0.42 {
                                    SWAMP_CANOPY_SHAD
                                } else {
                                    SWAMP_CANOPY_DEEP
                                };
                                if tkind == 1 && lit > 0.36 && dab > 0.52 {
                                    c = SWAMP_CANOPY_HI;
                                }
                                if tkind == 0 && ny > 0.45 && c == SWAMP_CANOPY_MID {
                                    c = SWAMP_CANOPY_SHAD;
                                }
                                break;
                            }
                        }
                        c
                    }
                };

                // Puddles on the bank (world-FX sky mirrors): dark wet mirror + pale sunlit rim.
                if matches!(kind, TileKind::Grass | TileKind::DrySand | TileKind::WetSand) {
                    let (r2, nx, ny) = puddle_at(fx, fy);
                    if r2 <= 1.0 {
                        color = if r2 > 0.72 && nx + ny < 0.15 {
                            SWAMP_PUDDLE_RIM
                        } else {
                            SWAMP_PUDDLE
                        };
                    }
                }

                self.terrain_rgba[idx] = color;
            }
        }

        self.stamp_bed_dressing(BedStyle::Swamp);
        let mut rock_stamps = Vec::new();
        for (ri, &(rx, ry, rrx, rry)) in rocks.iter().enumerate() {
            let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 29 + 5);
            let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
            if let Some(st) = self.paint_water_boulder(rx, ry, rrx, rry, rk, rk_seed) {
                rock_stamps.push(st);
            }
        }

        // 5. Surface overlay pass: lily pads & lotus, reeds/cattails, hanging moss, glowcaps,
        //    boardwalk dressing and floating leaves. Pixels painted over water become `LilyPad`
        //    so the water shader renders them crisp above the surface while remaining passable.
        // Cypress knees: short pale-brown root nubs poking out around the two big hummocks.
        for &(ix, iy, irx, iry) in &islets[..2] {
            for k in 0..9 {
                let seed = (ix as i32) * 11 + k * 7 + 23;
                let ang = (hash2(seed, 2) - 0.5) * std::f32::consts::PI;
                let dist = 1.10 + hash2(seed, 3) * 0.55;
                let kx = (ix + ang.cos() * irx * dist).round() as i32;
                let ky = (iy + ang.sin().abs().max(0.25) * iry * dist + 2.0).round() as i32;
                if kx < 2 || ky < 3 || kx >= vw as i32 - 2 || ky >= vh as i32 - 3 {
                    continue;
                }
                let ix0 = self.vidx(kx as usize, ky as usize);
                let kk = self.view_kinds[ix0];
                if kk == TileKind::Water {
                    self.view_kinds[ix0] = TileKind::LilyPad;
                } else if !matches!(kk, TileKind::Grass | TileKind::DrySand | TileKind::WetSand) {
                    continue;
                }
                for dy in 0..3i32 {
                    for dx in 0..2i32 {
                        let px = kx + dx;
                        let py = ky - dy;
                        if px < 1 || py < 1 || px >= vw as i32 - 1 || py >= vh as i32 - 1 {
                            continue;
                        }
                        let j = self.vidx(px as usize, py as usize);
                        let jk = self.view_kinds[j];
                        if jk == TileKind::Water {
                            self.view_kinds[j] = TileKind::LilyPad;
                        } else if !matches!(
                            jk,
                            TileKind::Grass | TileKind::DrySand | TileKind::WetSand
                        ) {
                            continue;
                        }
                        self.terrain_rgba[j] = if dx == 0 {
                            SWAMP_BARK_HI
                        } else if dy == 0 {
                            SWAMP_BARK_SHAD
                        } else {
                            SWAMP_BARK_MID
                        };
                    }
                }
            }
        }

        for &(cx, cy, lrx0, lry0, flower) in &lilies {
            let lrx = lrx0 * 1.15;
            let lry = lry0 * 1.15;
            let x0 = (cx - lrx - 1.0).floor().max(0.0) as usize;
            let x1 = (cx + lrx + 1.0).ceil().min((vw - 1) as f32) as usize;
            let y0 = (cy - lry - 1.0).floor().max(0.0) as usize;
            let y1 = (cy + lry + 1.0).ceil().min((vh - 1) as f32) as usize;
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let idx = self.vidx(x, y);
                    if self.view_kinds[idx] != TileKind::Water {
                        continue;
                    }
                    let fx = x as f32;
                    let fy = y as f32;
                    let nx = (fx - cx) / lrx;
                    let ny = (fy - cy) / lry;
                    let r2 = nx * nx + ny * ny;
                    if r2 > 1.0 {
                        continue;
                    }
                    // Open wedge notch pointing east.
                    if nx > 0.10 && ny.abs() < 0.10 + 0.34 * nx {
                        continue;
                    }
                    let mut c = SWAMP_LILY_MID;
                    if r2 > 0.70 {
                        c = SWAMP_LILY_RIM;
                    } else if nx + ny < -0.36 {
                        c = SWAMP_LILY_HI;
                    } else if nx + ny > 0.42 {
                        c = SWAMP_LILY_SHAD;
                    }
                    if r2 > 0.16 && r2 < 0.66 {
                        let ang = ny.atan2(nx);
                        let v = (ang * 4.5).sin();
                        if v > 0.90 {
                            c = SWAMP_LILY_SHAD;
                        } else if v < -0.93 && nx + ny < 0.0 {
                            c = SWAMP_LILY_HI;
                        }
                    }
                    if flower {
                        let fr = (nx * nx + ny * ny).sqrt();
                        let ang = ny.atan2(nx);
                        let petal_len = 0.44 + 0.20 * (ang * 5.0 + 0.35).cos();
                        if fr < 0.14 {
                            c = SWAMP_LOTUS_CORE;
                        } else if fr < petal_len {
                            let side = nx * 0.7 + ny * 0.7;
                            c = if side < -0.08 {
                                SWAMP_LOTUS_HI
                            } else if side > 0.20 {
                                SWAMP_LOTUS_SHAD
                            } else {
                                SWAMP_LOTUS_MID
                            };
                        }
                    }
                    self.view_kinds[idx] = TileKind::LilyPad;
                    self.terrain_rgba[idx] = c;
                }
            }
        }

        // Reed / cattail beds (water stalks become LilyPad pixels; bank stalks are pure paint).
        for (bi, &(cx, cy, spread, count)) in reed_beds.iter().enumerate() {
            for i in 0..count {
                let seed = bi as i32 * 37 + i * 11 + 5;
                let r1 = hash2(seed, 1);
                let r2 = hash2(seed, 2);
                let r3 = hash2(seed, 3);
                let r4 = hash2(seed, 4);
                let r5 = hash2(seed, 5);
                let bx = cx + (r1 - 0.5) * spread * 2.0;
                let by = cy + (r2 - 0.5) * 3.5;
                let hgt = 6.0 + r3 * 10.0;
                let lean = (r4 - 0.5) * 3.2;
                let cattail = r5 < 0.52;
                let steps = hgt.ceil() as i32;
                let mut tip: Option<(i32, i32)> = None;
                for s in 0..=steps {
                    let u = s as f32 / steps.max(1) as f32;
                    let sx = (bx + lean * u * u + (s as f32 * 0.9 + r4 * 6.0).sin() * 0.35).round() as i32;
                    let sy = (by - s as f32).round() as i32;
                    if sx < 0 || sy < 0 || sx >= vw as i32 || sy >= vh as i32 {
                        break;
                    }
                    let ix = self.vidx(sx as usize, sy as usize);
                    let k = self.view_kinds[ix];
                    let on_water = k == TileKind::Water;
                    let on_bank = matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand);
                    if !on_water && !on_bank {
                        break;
                    }
                    if on_bank {
                        let (pr2, _, _) = puddle_at(sx as f32, sy as f32);
                        if pr2 <= 1.0 {
                            break;
                        }
                    }
                    let c = if cattail && s >= steps - 2 && s >= 2 {
                        match s % 3 {
                            0 => SWAMP_CATTAIL_HI,
                            1 => SWAMP_CATTAIL_MID,
                            _ => SWAMP_CATTAIL_SHAD,
                        }
                    } else if u > 0.55 {
                        if r1 > 0.45 { SWAMP_REED_HI } else { SWAMP_REED_MID }
                    } else if u > 0.22 {
                        SWAMP_REED_MID
                    } else {
                        SWAMP_REED_SHAD
                    };
                    if on_water {
                        self.view_kinds[ix] = TileKind::LilyPad;
                    }
                    self.terrain_rgba[ix] = c;
                    if s >= steps - 2 {
                        tip = Some((sx, sy));
                    }
                }
                // Cattail head: 2px thick, 3 rows of warm brown near the tip.
                if cattail {
                    if let Some((tx, ty)) = tip {
                        for dy in 0..4 {
                            for dx in 0..2 {
                                let hx = tx + dx;
                                let hy = ty + dy;
                                if hx < 1 || hy < 1 || hx >= vw as i32 - 1 || hy >= vh as i32 - 1 {
                                    continue;
                                }
                                let ix = self.vidx(hx as usize, hy as usize);
                                let k = self.view_kinds[ix];
                                if k == TileKind::Water
                                    || matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand)
                                {
                                    if k == TileKind::Water {
                                        self.view_kinds[ix] = TileKind::LilyPad;
                                    }
                                    self.terrain_rgba[ix] = if dy == 3 {
                                        SWAMP_CATTAIL_SHAD
                                    } else if dx == 0 {
                                        SWAMP_CATTAIL_HI
                                    } else {
                                        SWAMP_CATTAIL_MID
                                    };
                                }
                            }
                        }
                    }
                }
                // One curved leaf blade from the base.
                if steps > 4 {
                    let dir = if r4 >= 0.0 { 1.0 } else { -1.0 };
                    for s in 1..=3 {
                        let lx = (bx + dir * s as f32 * 0.8).round() as i32;
                        let ly = (by - s as f32 * 1.1).round() as i32;
                        if lx < 0 || ly < 0 || lx >= vw as i32 || ly >= vh as i32 {
                            continue;
                        }
                        let ix = self.vidx(lx as usize, ly as usize);
                        let k = self.view_kinds[ix];
                        if k == TileKind::Water
                            || matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand)
                        {
                            if k == TileKind::Water {
                                self.view_kinds[ix] = TileKind::LilyPad;
                            }
                            self.terrain_rgba[ix] = if s > 1 { SWAMP_REED_MID } else { SWAMP_REED_SHAD };
                        }
                    }
                }
            }
        }

        // Hanging moss strands draped from every cypress/willow crown (dangling onto bank & water).
        for &(tx, ty, trx, try_, _base_y, tkind) in &trees {
            if tkind == 2 {
                continue;
            }
            let strand_count = (trx * if tkind == 0 { 0.42 } else { 0.58 }).round() as i32;
            for s in 0..strand_count {
                let seed = (tx as i32) * 13 + s * 7 + 101;
                let r1 = hash2(seed, 11);
                let r2 = hash2(seed, 13);
                let r3 = hash2(seed, 17);
                let hx = tx + (r1 - 0.5) * trx * 1.62;
                let dent = ((hx - tx) / trx).clamp(-1.0, 1.0);
                let bottom = if tkind == 0 {
                    ty + try_ * (0.42 + 0.44 * (1.0 - dent * dent).max(0.0).sqrt())
                } else {
                    ty + try_ * (0.60 + 0.52 * (1.0 - dent * dent).max(0.0).sqrt())
                };
                let len = (3.0 + r2 * if tkind == 0 { 11.0 } else { 18.0 }).round() as i32;
                let phase = r3 * 6.2831;
                for d in 0..len {
                    let mx = (hx + (d as f32 * 0.55 + phase).sin() * 0.8).round() as i32;
                    let my = (bottom + d as f32).round() as i32;
                    if mx < 1 || my < 1 || mx >= vw as i32 - 1 || my >= vh as i32 - 1 {
                        continue;
                    }
                    let ix = self.vidx(mx as usize, my as usize);
                    let k = self.view_kinds[ix];
                    if k == TileKind::Water {
                        self.view_kinds[ix] = TileKind::LilyPad;
                    } else if !matches!(
                        k,
                        TileKind::Grass | TileKind::DrySand | TileKind::WetSand | TileKind::Tree
                    ) {
                        continue;
                    }
                    if matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand) {
                        let (pr2, _, _) = puddle_at(mx as f32, my as f32);
                        if pr2 <= 1.0 {
                            continue;
                        }
                    }
                    let t = d as f32 / len.max(1) as f32;
                    for &(wx, wc) in &[
                        (0i32, if d == 0 {
                            SWAMP_HANGMOSS_SHAD
                        } else if t < 0.32 && r3 > 0.42 {
                            SWAMP_HANGMOSS_HI
                        } else if t < 0.78 {
                            SWAMP_HANGMOSS_MID
                        } else {
                            SWAMP_HANGMOSS_SHAD
                        }),
                        (1i32, if t < 0.62 { SWAMP_HANGMOSS_MID } else { SWAMP_HANGMOSS_SHAD }),
                    ] {
                        // 2px-wide curtains for some willows, single threads for cypresses;
                        // skip the second column at the very bottom so tips taper.
                        if wx == 1 && (tkind == 0 || r2 < 0.42 || t > 0.82) {
                            continue;
                        }
                        let wx_i = mx + wx;
                        if wx_i < 1 || wx_i >= vw as i32 - 1 {
                            continue;
                        }
                        let wix = self.vidx(wx_i as usize, my as usize);
                        let wk = self.view_kinds[wix];
                        if wk == TileKind::Water {
                            self.view_kinds[wix] = TileKind::LilyPad;
                        } else if !matches!(
                            wk,
                            TileKind::Grass | TileKind::DrySand | TileKind::WetSand | TileKind::Tree
                        ) {
                            continue;
                        }
                        self.terrain_rgba[wix] = wc;
                    }
                }
            }
        }

        // Bank tufts, sunlit blades and tiny pale blossoms scattered on moss and mud.
        for gy in (40..vh as i32 - 4).step_by(7) {
            for gx in (10..vw as i32 - 10).step_by(8) {
                let h1 = hash2(gx * 3 + 7, gy * 5 + 11);
                if h1 < 0.48 {
                    continue;
                }
                let jx = gx + (hash2(gx + 3, gy + 7) * 6.0) as i32;
                let jy = gy + (hash2(gx + 9, gy + 1) * 4.0) as i32;
                if jx < 3 || jy < 4 || jx >= vw as i32 - 3 || jy >= vh as i32 - 3 {
                    continue;
                }
                let ix = self.vidx(jx as usize, jy as usize);
                let k = self.view_kinds[ix];
                if !matches!(k, TileKind::Grass | TileKind::DrySand | TileKind::WetSand) {
                    continue;
                }
                let (pr2, _, _) = puddle_at(jx as f32, jy as f32);
                if pr2 <= 1.0 {
                    continue;
                }
                let up1 = self.vidx(jx as usize, (jy - 1) as usize);
                let up2 = self.vidx(jx as usize, (jy - 2) as usize);
                let on_bank = |ix2: usize| -> bool {
                    matches!(
                        self.view_kinds[ix2],
                        TileKind::Grass | TileKind::DrySand | TileKind::WetSand
                    )
                };
                if !on_bank(up1) {
                    continue;
                }
                let fl = hash2(gx * 7 + 3, gy * 3 + 5);
                if fl > 0.93 && on_bank(up2) {
                    self.terrain_rgba[up1] = SWAMP_LOTUS_HI;
                    self.terrain_rgba[up2] = SWAMP_LOTUS_MID;
                    let left = self.vidx((jx - 1) as usize, (jy - 1) as usize);
                    if on_bank(left) {
                        self.terrain_rgba[left] = SWAMP_LOTUS_MID;
                    }
                    self.terrain_rgba[ix] = SWAMP_REED_SHAD;
                } else if fl > 0.84 && on_bank(up2) {
                    self.terrain_rgba[ix] = SWAMP_REED_SHAD;
                    self.terrain_rgba[up1] = SWAMP_REED_HI;
                    self.terrain_rgba[up2] = SWAMP_MOSS_HI;
                } else {
                    self.terrain_rgba[ix] = if fl > 0.5 { SWAMP_MOSS_HI } else { SWAMP_MOSS_SHAD };
                    self.terrain_rgba[up1] = if fl > 0.3 { SWAMP_MOSS_MID } else { SWAMP_MOSS_HI };
                }
            }
        }

        // Glowing mushrooms (glowcaps) on the log, islets and damp banks.
        for (ci, &(gcx, gcy)) in glow_clusters.iter().enumerate() {
            for m in 0..3 {
                let seed = ci as i32 * 19 + m * 5 + 3;
                let gx = gcx + (hash2(seed, 1) * 9.0) as i32 - 4;
                let gy = gcy + (hash2(seed, 2) * 4.0) as i32 - 2;
                if gx < 3 || gy < 6 || gx >= vw as i32 - 3 || gy >= vh as i32 - 2 {
                    continue;
                }
                let base = self.vidx(gx as usize, gy as usize);
                let k = self.view_kinds[base];
                if !matches!(
                    k,
                    TileKind::Grass | TileKind::DrySand | TileKind::WetSand | TileKind::Rock | TileKind::Tree
                ) {
                    continue;
                }
                let stem = self.vidx(gx as usize, (gy - 1) as usize);
                self.terrain_rgba[stem] = SWAMP_HANGMOSS_HI;
                for dx in -1..=1 {
                    let hx = gx + dx;
                    let hy = gy - 2;
                    if hx < 1 || hy < 1 || hx >= vw as i32 - 1 {
                        continue;
                    }
                    let ix = self.vidx(hx as usize, hy as usize);
                    let kk = self.view_kinds[ix];
                    if matches!(
                        kk,
                        TileKind::Grass | TileKind::DrySand | TileKind::WetSand | TileKind::Rock | TileKind::Tree | TileKind::LilyPad
                    ) {
                        self.terrain_rgba[ix] = if dx == 0 { SWAMP_GLOWCAP_HI } else { SWAMP_GLOWCAP_MID };
                    }
                }
                let edge = self.vidx((gx + 1) as usize, (gy - 2) as usize);
                if matches!(
                    self.view_kinds[edge],
                    TileKind::Grass | TileKind::DrySand | TileKind::WetSand | TileKind::Rock | TileKind::Tree
                ) {
                    self.terrain_rgba[edge] = SWAMP_GLOWCAP_SHAD;
                }
            }
        }

        // Boardwalk dressing: corner posts, rope coil, and the hanging amber lantern on its post.
        for py in 179..=199usize {
            for lx in [224usize, 225usize] {
                let ix = self.vidx(lx, py);
                let k = self.view_kinds[ix];
                let top_post = py <= 187;
                if top_post {
                    if k != TileKind::Water {
                        continue;
                    }
                    self.view_kinds[ix] = TileKind::LilyPad;
                } else if k != TileKind::FlatShoreStone {
                    continue;
                }
                self.terrain_rgba[ix] = if lx == 224 && (py % 3) != 0 {
                    SWAMP_BARK_HI
                } else if lx == 225 {
                    SWAMP_BARK_SHAD
                } else {
                    SWAMP_BARK_MID
                };
            }
        }
        for py in 175..=179usize {
            for px in 221..=228usize {
                let ix = self.vidx(px, py);
                let k = self.view_kinds[ix];
                if k == TileKind::Water {
                    self.view_kinds[ix] = TileKind::LilyPad;
                } else if k != TileKind::FlatShoreStone && k != TileKind::LilyPad {
                    continue;
                }
                let c = if py == 175 || py == 179 || px == 221 || px == 228 {
                    SWAMP_WOOD_DEEP
                } else if px == 224 && py == 177 {
                    SWAMP_LANTERN_HI
                } else if (223..=226).contains(&px) && (176..=178).contains(&py) {
                    if (px + py) % 2 == 0 { SWAMP_LANTERN_HI } else { SWAMP_LANTERN_MID }
                } else {
                    SWAMP_WOOD_MID
                };
                self.terrain_rgba[ix] = c;
            }
        }
        for px in 222..=230usize {
            let ix = self.vidx(px, 180);
            let k = self.view_kinds[ix];
            if k == TileKind::Water {
                self.view_kinds[ix] = TileKind::LilyPad;
                self.terrain_rgba[ix] = SWAMP_WOOD_SHAD;
            } else if k == TileKind::LilyPad {
                self.terrain_rgba[ix] = SWAMP_WOOD_SHAD;
            }
        }
        for &(cx_p, cy_p) in &[(221usize, 188usize), (258, 188), (221, 198), (258, 198)] {
            for dy in 0..2 {
                for dx in 0..2 {
                    let ix = self.vidx(cx_p + dx, cy_p + dy);
                    if matches!(self.view_kinds[ix], TileKind::FlatShoreStone) {
                        self.terrain_rgba[ix] = if dy == 0 { SWAMP_WOOD_HI } else { SWAMP_WOOD_SHAD };
                    }
                }
            }
        }
        for px in 227..=231usize {
            let ix = self.vidx(px, 190);
            if matches!(self.view_kinds[ix], TileKind::FlatShoreStone) {
                self.terrain_rgba[ix] = if px % 2 == 0 { SWAMP_ROPE } else { SWAMP_WOOD_SHAD };
            }
        }

        // A few floating autumn leaves drifting on open water.
        let float_leaves: [(i32, i32, u8); 8] = [
            (170, 170, 0), (226, 172, 1), (270, 168, 0), (312, 200, 1),
            (96, 176, 0), (356, 182, 1), (240, 176, 0), (132, 182, 1),
        ];
        for &(lx, ly, tone) in &float_leaves {
            if lx < 1 || ly < 1 || lx >= vw as i32 - 1 || ly >= vh as i32 - 1 {
                continue;
            }
            let ix = self.vidx(lx as usize, ly as usize);
            if self.view_kinds[ix] != TileKind::Water {
                continue;
            }
            self.view_kinds[ix] = TileKind::LilyPad;
            self.terrain_rgba[ix] = if tone == 0 { SWAMP_CATTAIL_HI } else { SWAMP_REED_HI };
            for &(ox, oy) in &[(1i32, 0i32), (0, -1)] {
                let hx = lx + ox;
                let hy = ly + oy;
                if hx < 0 || hy < 0 || hx >= vw as i32 || hy >= vh as i32 {
                    continue;
                }
                let ix2 = self.vidx(hx as usize, hy as usize);
                if self.view_kinds[ix2] == TileKind::Water {
                    self.view_kinds[ix2] = TileKind::LilyPad;
                    self.terrain_rgba[ix2] = if tone == 0 { SWAMP_CATTAIL_MID } else { SWAMP_CATTAIL_HI };
                }
            }
        }

        // Procedural pickerelweed / swamp iris spikes & mossy bank ferns accenting hummock
        // edges and banks (leaves existing duckweed map, boardwalk, and blackwater mirror intact).
        let keep_clear: [(f32, f32, f32); 3] = [
            (SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y, 24.0),
            (240.0, 206.0, 24.0), // boardwalk plank path
            (SWAMP_CX + 10.0, SWAMP_CY + 4.0, 28.0), // deep blackwater mirror
        ];
        self.generate_procedural_flora(
            FloraProfile {
                seed: (self.flora_seed & 0x7FFF) as i32,
                lily_bloom: LilyBloom::PinkLotus,
                lily_prob: 0.0, // Swamp already stamps its own signature lotus pads
                royal_lily_prob: 0.0,
                hyacinth_prob: 0.26,
                lettuce_prob: 0.32,
                azolla_prob: 0.30,
                max_calm_flow: 1.0,
                lily_depth: (0.06, 0.35),
                preserve_center_mirror: false,
                reed_style: ReedStyle::SwampIris,
                reed_prob: 0.24,
                horsetail_prob: 0.24,
                marigold_prob: 0.16,
                fern_prob: 0.32,
                taro_prob: 0.0,
                liana_prob: 0.0,
                duckweed_prob: 0.0, // Swamp uses baked view_swamp_veg duckweed map
                sea_oats_prob: 0.0,
                morning_glory_prob: 0.0,
                tide_pool_prob: 0.0,
            },
            &keep_clear,
        );

        // 6. Hard-edged cast shadows & vertical reflection distance map (final surface kinds).
        self.view_shadow.fill(0.0);
        self.view_refl_dist.fill(0);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    continue;
                }
                let mut sh = 0.0_f32;
                for step in 1..=10usize {
                    let sx = x as isize - (step as f32 * 0.4).round() as isize;
                    let sy = y as isize - step as isize;
                    if sx >= 0 && sy >= 0 && (sx as usize) < vw && (sy as usize) < vh {
                        let k = self.view_kinds[self.vidx(sx as usize, sy as usize)];
                        if matches!(k, TileKind::CliffWall | TileKind::Rock | TileKind::Tree) {
                            sh = 1.0;
                            break;
                        }
                    }
                }
                self.view_shadow[idx] = sh;

                for d in 1..=REFL_DIST_MAX {
                    if y < d {
                        break;
                    }
                    let up_k = self.view_kinds[self.vidx(x, y - d)];
                    if !matches!(up_k, TileKind::Water | TileKind::LilyPad) {
                        // First land row north of this water pixel: the shoreline the water
                        // shader mirrors scene art across (grass, sand, trees, rocks, cliffs).
                        self.view_refl_dist[idx] = d as u8;
                        break;
                    }
                }
            }
        }

        // 7. Bake world-shader inputs: [height_px, gloss, kind_code, canopy_density].
        self.world_rgba.fill([0, 0, 0, 0]);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];

                let mut height = 0.0_f32;
                let mut gloss = 0.0_f32;
                let mut code = WORLD_KIND_GROUND;
                let mut density = 0.0_f32;

                match kind {
                    TileKind::Tree => {
                        code = WORLD_KIND_CANOPY;
                        let mut best_d = 2.0_f32;
                        let mut best_ry = 1.0_f32;
                        for &(tx, ty, trx, try_, _base_y, tkind) in &trees {
                            let cd = swamp_tree_canopy_d(fx, fy, tx, ty, trx, try_, tkind);
                            if cd < best_d {
                                best_d = cd;
                                best_ry = try_;
                            }
                        }
                        if best_d <= 0.0 {
                            let inside = (-best_d).clamp(0.0, 1.0);
                            height = 10.0 + inside.sqrt() * best_ry * 0.9;
                            density = (0.08 + 0.90 * inside.powf(0.6)).clamp(0.0, 1.0);
                        } else {
                            height = 12.0;
                            density = 1.0;
                        }
                    }
                    TileKind::Rock => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        let dlog = log_hit(fx, fy);
                        if dlog <= log_r {
                            let t = (dlog / log_r).clamp(0.0, 1.0);
                            height = (1.0 - t * t).sqrt() * log_r * 1.15 + 1.0;
                            gloss = 0.30;
                        } else {
                            for &(rx, ry, rrx, rry) in &rocks {
                                let d = rock_d(fx, fy, rx, ry, rrx, rry);
                                if d <= 1.0 {
                                    height = height.max((1.0 - d * d).max(0.0).sqrt() * rry * 1.35);
                                }
                            }
                            let near = 1.0 - (swamp_sdf(fx, fy).max(0.0) / 0.115).clamp(0.0, 1.0);
                            gloss = 0.34 + 0.46 * near;
                        }
                    }
                    TileKind::FlatShoreStone => {
                        code = WORLD_KIND_ROCK;
                        height = 2.6;
                        gloss = 0.42;
                    }
                    TileKind::LilyPad => {
                        code = WORLD_KIND_LILY;
                        gloss = 0.24;
                    }
                    TileKind::WetSand => {
                        gloss = 1.0;
                    }
                    TileKind::DrySand => {
                        let dl = swamp_sdf(fx, fy).max(0.0);
                        gloss = ((0.12 - dl) / 0.08).clamp(0.0, 1.0) * 0.55;
                    }
                    _ => {}
                }

                if matches!(kind, TileKind::Grass | TileKind::DrySand | TileKind::WetSand) {
                    let (r2, _, _) = puddle_at(fx, fy);
                    if r2 <= 1.0 {
                        code = WORLD_KIND_PUDDLE;
                        gloss = 1.0;
                        height = 0.0;
                        density = 0.0;
                    }
                }

                self.world_rgba[idx] = [
                    height.round().clamp(0.0, 255.0) as u8,
                    (gloss.clamp(0.0, 1.0) * 255.0).round() as u8,
                    code,
                    (density.clamp(0.0, 1.0) * 255.0).round() as u8,
                ];
            }
        }

        // 8. Bake the duckweed / algae surface map into `view_swamp_veg` (packed into `flow_tex`).
        //    Coherent ragged mats hug the banks and islets, thin out over open water, leave the
        //    deep blackwater hollows and the dock-to-pool lane clear for sky & tree reflections.
        let mut veg_density = vec![0.0_f32; vw * vh];
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_kinds[idx] != TileKind::Water {
                    continue;
                }
                let depth = self.view_depth[idx];
                if depth >= 0.36 {
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let shore = shore_px[idx];
                let lane = if (148.0..=194.0).contains(&fy) {
                    (1.0 - ((fx - 247.0).abs() / 24.0)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let n_big = value_noise2(fx * 0.046 + 3.1, fy * 0.070 + 7.4);
                let n_med = value_noise2(fx * 0.115 + 11.7, fy * 0.150 + 2.9);
                let n_fine = value_noise2(fx * 0.300 + 1.3, fy * 0.360 + 5.2);
                let shore_bias = (1.0 - (shore / 26.0)).clamp(0.0, 1.0);
                let shallow_bias = (1.0 - (depth / 0.36)).clamp(0.0, 1.0);
                let mut v = n_big * 0.52 + n_med * 0.26 + n_fine * 0.12
                    + shore_bias * 0.34 + shallow_bias * 0.16 - 0.70;
                v *= 1.0 - lane * 0.92;
                if v > 0.0 {
                    let dens = (v / 0.34).clamp(0.0, 1.0);
                    let pit = hash2(x as i32 * 5 + 3, y as i32 * 3 + 7);
                    let dens = if dens < 0.75 && pit < 0.055 { 0.0 } else { dens };
                    veg_density[idx] = dens;
                }
            }
        }
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let d = veg_density[idx];
                if d <= 0.0 {
                    continue;
                }
                let dl = if x > 0 { veg_density[idx - 1] } else { 0.0 };
                let du = if y > 0 { veg_density[idx - vw] } else { 0.0 };
                let dr = if x + 1 < vw { veg_density[idx + 1] } else { 0.0 };
                let dd = if y + 1 < vh { veg_density[idx + vw] } else { 0.0 };
                let hi_edge = (d - dl).max(d - du).max(0.0);
                let dark_edge = (d - dr).max(d - dd).max(0.0);
                let fx = x as f32;
                let fy = y as f32;
                let fine = value_noise2(fx * 0.300 + 1.3, fy * 0.360 + 5.2);
                let g = (0.42 + hi_edge * 2.1 + (fine - 0.5) * 0.50 - dark_edge * 0.25)
                    .clamp(0.0, 1.0);
                let streak = value_noise2(fx * 0.026 + 5.0, fy * 0.130 + 9.0) * 0.58
                    + value_noise2(fx * 0.070 + 2.0, fy * 0.240 + 4.0) * 0.42;
                let alg_gate = if self.view_depth[idx] < 0.20 { 1.0 } else { 0.0 };
                let alg = ((streak - 0.56).clamp(0.0, 1.0) / 0.24 * alg_gate).clamp(0.0, 1.0);
                self.view_swamp_veg[idx] = [
                    (d * 255.0).round() as u8,
                    (g * 255.0).round() as u8,
                    (alg * 255.0).round() as u8,
                    255,
                ];
            }
        }
        self.bake_boulder_world_relief(&rock_stamps);
    }

    /// Builds the crisp cel-shaded `480×270` **Emerald Gorge River** pixel art scene,
    /// including a computed 2D potential-flow vector field around every mid-stream boulder
    /// and baked directional upstream cushion / flank / leeward wake foam masks.
    fn build_river_scene(&mut self) {
        let vw = self.view_w;
        let vh = self.view_h;
        let y_scale = PERSPECTIVE_Y_SCALE.clamp(0.35, 1.0);

        let trees: [(f32, f32, f32); 9] = [
            (32.0, 26.0, 29.0),
            (116.0, 24.0, 27.0),
            (184.0, 18.0, 24.0),
            (320.0, 18.0, 22.0),
            (436.0, 28.0, 30.0),
            (30.0, 232.0, 30.0),
            (242.0, 244.0, 28.0),
            (356.0, 238.0, 30.0),
            (452.0, 228.0, 28.0),
        ];

        // Combine the 6 mid-stream rapids boulders with 3 bankside framing rocks
        let bank_rocks: [(f32, f32, f32, f32); 3] = [
            (58.0, 66.0, 13.5, 8.8),
            (218.0, 82.0, 13.0, 8.4),
            (322.0, 180.0, 15.0, 9.6),
        ];
        let mut all_rocks: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(9);
        all_rocks.extend_from_slice(&RIVER_STREAM_BOULDERS);
        all_rocks.extend_from_slice(&bank_rocks);

        // Irregular flat stepping stones & bankside cobbles flanking the wading ramp (keeps x≈132 clear)
        let shore_stones: [(f32, f32, f32, f32); 5] = [
            (114.0, 203.0, 7.6, 4.6),
            (148.0, 191.0, 9.2, 5.4),
            (166.0, 182.0, 6.4, 4.0),
            (177.0, 173.0, 5.2, 3.4),
            (382.0, 194.0, 7.8, 4.7),
        ];

        let tree_lobe_d = |fx: f32, fy: f32, tx: f32, ty: f32, tr: f32| -> f32 {
            let lobes: [(f32, f32, f32); 6] = [
                (0.0, 0.0, 0.62),
                (-0.42, 0.14, 0.48),
                (0.42, 0.12, 0.46),
                (-0.26, -0.34, 0.45),
                (0.28, -0.32, 0.44),
                (0.02, 0.34, 0.44),
            ];
            let mut min_d = 9.0_f32;
            for (ox, oy, rs) in lobes {
                let lx = tx + ox * tr;
                let ly = ty + oy * tr * 0.78;
                let lr = tr * rs;
                let d = (((fx - lx) / lr).powi(2) + ((fy - ly) / (lr * 0.80)).powi(2)).sqrt();
                min_d = min_d.min(d);
            }
            min_d
        };

        let rock_d = |fx: f32, fy: f32, rx: f32, ry: f32, rrx: f32, rry: f32| -> f32 {
            let base = (((fx - rx) / rrx).powi(2) + ((fy - ry) / rry).powi(2)).sqrt();
            let wobble = (value_noise2(fx * 0.14 + rx * 0.1, fy * 0.14 + ry * 0.1) - 0.5) * 0.22;
            base + wobble
        };

        // 1. Classify river channel, gravel beach, north cut cliff, boulders, ford stones, lilies
        for y in 0..vh {
            for x in 0..vw {
                let fx = x as f32;
                let fy = y as f32;
                let idx = self.vidx(x, y);

                let cy = river_center_y(fx);
                let hw = river_half_width(fx);
                let d_land = river_sdf(fx, fy);
                let is_north_bank = fy < cy;

                let mut kind = TileKind::Water;
                if d_land >= 0.0 {
                    // North-east outer bend cut cliff for crisp depth & scanline reflections
                    let cliff_span = smoothstep_f(195.0, 232.0, fx)
                        * (1.0 - smoothstep_f(405.0, 444.0, fx));
                    let cliff_lip = cy - hw - 28.0
                        + 5.0 * (value_noise2(fx * 0.036, fy * 0.036) - 0.5);
                    let cliff_bot = cy - hw + 1.0;

                    // Wide golden gravel/sand bar on the south-west inner bend (walkable beach!)
                    let beach_w = if !is_north_bank {
                        (-((fx - 134.0) / 86.0).powi(2)).exp()
                    } else {
                        0.0
                    };
                    let south_exit_bar = if !is_north_bank {
                        (-((fx - 392.0) / 56.0).powi(2)).exp() * 0.45
                    } else {
                        0.0
                    };
                    let max_sand = 0.09 + 0.55 * beach_w + 0.28 * south_exit_bar;

                    if is_north_bank && cliff_span > 0.15 && fy < cliff_bot {
                        let height_here = (cliff_bot - cliff_lip) * cliff_span;
                        if height_here > 6.0 && fy > cliff_bot - height_here {
                            kind = if fy < cliff_bot - height_here + 8.0 {
                                TileKind::CliffTop
                            } else {
                                TileKind::CliffWall
                            };
                        } else if d_land < 0.08 {
                            kind = TileKind::WetSand;
                        } else {
                            kind = TileKind::Grass;
                        }
                    } else if d_land < 0.085 {
                        kind = TileKind::WetSand;
                    } else if d_land < max_sand {
                        kind = TileKind::DrySand;
                    } else {
                        kind = TileKind::Grass;
                    }
                }

                // Lily pads are painted after bed dressing so their wedge notches remain real
                // animated `TileKind::Water`.
                for &(sx, sy, srx, sry) in &shore_stones {
                    if ((fx - sx) / srx).powi(2) + ((fy - sy) / sry).powi(2) <= 1.0 {
                        kind = TileKind::FlatShoreStone;
                    }
                }
                for &(rx, ry, rrx, rry) in &all_rocks {
                    if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.0 {
                        kind = TileKind::Rock;
                    }
                }
                for &(tx, ty, tr) in &trees {
                    if tree_lobe_d(fx, fy, tx, ty, tr) <= 1.0 && d_land >= 0.04 {
                        kind = TileKind::Tree;
                    }
                }

                self.view_kinds[idx] = kind;
                self.view_solid[idx] = !matches!(kind, TileKind::Water | TileKind::LilyPad);
            }
        }

        // 2. Foreshortened 3/4 Distance Transform (for shallow shore ramp & foam rims)
        let mut nearest = vec![(10_000i32, 10_000i32); vw * vh];
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    nearest[idx] = (0, 0);
                }
            }
        }
        let inv_y = 1.0 / y_scale;
        let metric = |dx: i32, dy: i32| -> f32 {
            let fx = dx as f32;
            let fy = dy as f32 * inv_y;
            fx * fx + fy * fy
        };
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(-1isize, 0isize), (0, -1), (-1, -1), (1, -1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }
        for y in (0..vh).rev() {
            for x in (0..vw).rev() {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(1isize, 0isize), (0, 1), (1, 1), (-1, 1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }

        // 3. River Bathymetry: gentle sandy bend shallows + deeper thalweg trough + carved rapids chute
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    self.view_depth[idx] = 0.0;
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let (dx, dy) = nearest[idx];
                let shore_dist = metric(dx, dy).sqrt();
                let cy = river_center_y(fx);
                let hw = river_half_width(fx);
                let cross = ((fy - cy) / hw.max(20.0)).abs().clamp(0.0, 1.2);

                let thalweg = (1.0 - smoothstep_f(0.18, 0.92, cross)) * 0.48;
                let shelf = (shore_dist / 36.0).clamp(0.0, 1.0).powf(0.82) * 0.34;
                // Carve slightly deeper channel through the fast narrows chute (x ≈ 295)
                let chute_deep = (-((fx - 295.0) / 72.0).powi(2)).exp()
                    * (1.0 - smoothstep_f(0.0, 0.72, cross))
                    * 0.18;
                // Keep the south-west sandy wading shelf gently shallow and walkable
                let sand_ramp = (-((fx - 134.0) / 68.0).powi(2)).exp()
                    * smoothstep_f(cy + 4.0, cy + hw * 0.95, fy)
                    * 0.22;
                let n_warp = (value_noise2(fx * 0.038 + 2.4, fy * 0.038 - 1.1) - 0.5) * 0.09;
                let shore_clamp = smoothstep_f(0.0, 12.0, shore_dist);

                self.view_depth[idx] =
                    (shelf + (thalweg + chute_deep - sand_ramp + n_warp).max(0.0) * shore_clamp)
                        .clamp(0.03, 0.88);
            }
        }

        // 4. Computed 2D Potential-Flow Vector Field + Boulder Cushion/Flank/Wake Foam Masks
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let depth = self.view_depth[idx];
                let cy = river_center_y(fx);
                let hw = river_half_width(fx);
                let slope = river_center_slope(fx);

                // Base channel tangent (left -> right following S-curve)
                let t_len = (1.0 + slope * slope).sqrt();
                let mut vx = 1.0 / t_len;
                let mut vy = slope / t_len;

                // Subtle bank-repelling steering so streamlines curve smoothly inside banks
                let cross_signed = ((fy - cy) / hw.max(20.0)).clamp(-1.0, 1.0);
                vy -= cross_signed * 0.12 * smoothstep_f(0.55, 1.0, cross_signed.abs());

                // Venturi acceleration through the tight rapids chute (x ≈ 295)
                let venturi = (48.0 / hw.max(30.0)).clamp(0.76, 1.44);
                // Slower at shallow banks & calm backwaters, faster in the mid-channel thalweg
                let bank_fric = 0.28 + 0.72 * smoothstep_f(0.04, 0.44, depth);
                let base_mag = (0.58 * venturi * bank_fric).clamp(0.14, 1.0);

                vx *= base_mag;
                vy *= base_mag;

                let mut obs_foam = 0.0_f32;
                let mut wake_damp = 1.0_f32;

                // 2D potential flow (doublet deflection) around every mid-stream & bank boulder
                for &(rx, ry, rrx, rry) in &all_rocks {
                    let ux = (fx - rx) / rrx;
                    let uy = (fy - ry) / rry;
                    let r2 = ux * ux + uy * uy;
                    if !(0.20..=18.0).contains(&r2) {
                        continue;
                    }
                    let r = r2.sqrt();
                    let u0x = vx / rrx;
                    let u0y = vy / rry;
                    let s0 = (u0x * u0x + u0y * u0y).sqrt().max(1e-4);
                    let ex = u0x / s0;
                    let ey = u0y / s0;
                    let nx = -ey;
                    let ny = ex;

                    // Coordinates aligned with local current: xi < 0 upstream, xi > 0 downstream
                    let xi = ux * ex + uy * ey;
                    let eta = ux * nx + uy * ny;

                    // Inviscid doublet around radius a = 1.08 (parts water cleanly around rock)
                    let a2 = 1.08_f32 * 1.08_f32;
                    let inv_r4 = (a2 / (r2 * r2)).min(1.65);
                    let dv_xi = -inv_r4 * (xi * xi - eta * eta);
                    let dv_eta = -inv_r4 * (2.0 * xi * eta);
                    let dux = (dv_xi * ex + dv_eta * nx) * s0;
                    let duy = (dv_xi * ey + dv_eta * ny) * s0;
                    vx += dux * rrx * 0.85;
                    vy += duy * rry * 0.85;

                    let rock_speed_factor = (base_mag / 0.62).clamp(0.35, 1.35);

                    // (a) Tight upstream stagnation foam cushion where current hits the rock nose
                    if xi < -0.35 && xi > -1.85 && eta.abs() < 1.04 {
                        let rim_band = 1.0 - smoothstep_f(1.00, 1.38, r);
                        let nose_align = smoothstep_f(-0.30, -0.78, xi)
                            * (1.0 - smoothstep_f(0.35, 0.98, eta.abs()));
                        let cushion = rim_band * nose_align * 1.12 * rock_speed_factor;
                        obs_foam = obs_foam.max(cushion);
                    }

                    // (b) Delicate flanking shear ribbons wrapping the boulder shoulders
                    if xi > -0.92 && xi < 0.95 {
                        let flank_band = (1.0 - smoothstep_f(0.98, 1.24, r))
                            * smoothstep_f(0.48, 0.92, eta.abs());
                        obs_foam = obs_foam.max(flank_band * 0.72 * rock_speed_factor);
                    }

                    // (c) Leeward wake: sheltered calm eddy + slim perforated twin foam trails
                    if xi > 0.35 && xi < 4.4 && eta.abs() < 1.26 {
                        let along =
                            smoothstep_f(0.35, 0.92, xi) * (1.0 - smoothstep_f(1.6, 4.2, xi));
                        let core_shelter = 1.0 - smoothstep_f(0.0, 1.05, eta.abs());
                        wake_damp = wake_damp.min(1.0 - 0.64 * along * core_shelter);

                        // Gentle inward eddy swirl immediately behind the boulder
                        let swirl = -eta.signum() * along * (1.0 - core_shelter) * 0.14;
                        vx += (-0.10 * along * core_shelter + swirl * nx) * rock_speed_factor;
                        vy += swirl * ny * rock_speed_factor;

                        // Narrow lacy trailing ribbons peeling off boulder flanks
                        let lane = 1.0 - smoothstep_f(0.06, 0.28, (eta.abs() - 0.80).abs());
                        let wake_tail =
                            (1.0 - smoothstep_f(0.75, 3.8, xi)) * smoothstep_f(0.32, 0.80, xi);
                        // Sparse eddy speckle immediately behind the rock rim only
                        let rim_churn = (1.0 - smoothstep_f(0.95, 1.55, xi))
                            * (1.0 - smoothstep_f(0.18, 0.72, eta.abs()))
                            * 0.34;
                        obs_foam = obs_foam
                            .max((lane * wake_tail * 0.66 + rim_churn) * rock_speed_factor);
                    }
                }

                // Backwater lee eddies near the lily-pad coves stay super serene
                let lily_cove_1 = (-((fx - 95.0) / 34.0).powi(2) - ((fy - 168.0) / 24.0).powi(2)).exp();
                let lily_cove_2 = (-((fx - 398.0) / 28.0).powi(2) - ((fy - 98.0) / 20.0).powi(2)).exp();
                let calm_cove = 1.0 - (lily_cove_1.max(lily_cove_2) * 0.82);

                vx *= wake_damp * calm_cove;
                vy *= wake_damp * calm_cove;

                let speed = (vx * vx + vy * vy).sqrt().clamp(0.0, 1.0);
                let dir_scale = if speed > 1e-4 { speed / (vx * vx + vy * vy).sqrt() } else { 0.0 };
                self.view_flow_x[idx] = vx * dir_scale;
                self.view_flow_y[idx] = vy * dir_scale;
                self.view_flow_speed[idx] = speed;
                self.view_obstacle_foam[idx] = obs_foam.clamp(0.0, 1.0);
            }
        }

        // Downsample solid, depth, and flow field into `SIM_WIDTH × SIM_HEIGHT` (`240×135`)
        let sx_ratio = (vw / self.width.max(1)).max(1);
        let sy_ratio = (vh / self.height.max(1)).max(1);
        for sy in 0..self.height {
            for sx in 0..self.width {
                let vx = (sx * sx_ratio).min(vw - 1);
                let vy = (sy * sy_ratio).min(vh - 1);
                let v_idx = self.vidx(vx, vy);
                let s_idx = self.idx(sx, sy);
                self.solid[s_idx] = self.view_solid[v_idx];
                self.solid_refl[s_idx] = if self.view_solid[v_idx] {
                    match self.view_kinds[v_idx] {
                        // Rocks, cliffs & trees are hard walls: waves bounce off them.
                        TileKind::Rock | TileKind::CliffWall | TileKind::CliffTop | TileKind::Tree => 0.82,
                        // The sand shoreline absorbs wave energy and turns it into swash.
                        _ => 0.10,
                    }
                } else {
                    1.0
                };
                self.depth[s_idx] = self.view_depth[v_idx];
                self.flow_x[s_idx] = self.view_flow_x[v_idx];
                self.flow_y[s_idx] = self.view_flow_y[v_idx];
                self.flow_speed[s_idx] = self.view_flow_speed[v_idx];
            }
        }

        // 5. Hard-edged cast shadows & vertical reflection distance map
        self.view_shadow.fill(0.0);
        self.view_refl_dist.fill(0);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    continue;
                }
                let mut sh = 0.0_f32;
                for step in 1..=10usize {
                    let sx = x as isize - (step as f32 * 0.4).round() as isize;
                    let sy = y as isize - step as isize;
                    if sx >= 0 && sy >= 0 && (sx as usize) < vw && (sy as usize) < vh {
                        let k = self.view_kinds[self.vidx(sx as usize, sy as usize)];
                        if matches!(k, TileKind::CliffWall | TileKind::Rock | TileKind::Tree) {
                            sh = 1.0;
                            break;
                        }
                    }
                }
                self.view_shadow[idx] = sh;

                for d in 1..=REFL_DIST_MAX {
                    if y < d {
                        break;
                    }
                    let up_k = self.view_kinds[self.vidx(x, y - d)];
                    if !matches!(up_k, TileKind::Water | TileKind::LilyPad) {
                        // First land row north of this water pixel: the shoreline the water
                        // shader mirrors scene art across (grass, sand, trees, rocks, cliffs).
                        self.view_refl_dist[idx] = d as u8;
                        break;
                    }
                }
            }
        }

        // 6. Bake crisp 3-tone cel-shaded terrain & riverbed pixels
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];
                let cl = cluster_noise(fx, fy, 4.0);
                let south_water = y + 1 < vh && !self.view_solid[self.vidx(x, y + 1)];
                let any_neighbor_diff = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                    let nx = x as i32 + ox;
                    let ny = y as i32 + oy;
                    self.in_view_bounds(nx, ny)
                        && self.view_kinds[self.vidx(nx as usize, ny as usize)] != kind
                });

                let color = match kind {
                    TileKind::Water => {
                        paint_bed_pixel(fx, fy, self.view_depth[idx], BedStyle::River)
                    }
                    TileKind::LilyPad => LILY_MID,
                    TileKind::DrySand => {
                        let n_outer = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                            let nx = x as i32 + ox;
                            let ny = y as i32 + oy;
                            self.in_view_bounds(nx, ny)
                                && self.view_kinds[self.vidx(nx as usize, ny as usize)] == TileKind::Grass
                        });
                        let s_patch = value_noise2(fx * 0.068 + 2.3, fy * 0.068 - 1.7);
                        if n_outer && s_patch > 0.40 {
                            GRASS_SHAD
                        } else if s_patch > 0.68 {
                            SAND_HI
                        } else if s_patch < 0.24 {
                            SAND_WET
                        } else {
                            SAND_MID
                        }
                    }
                    TileKind::WetSand => {
                        let s_patch = value_noise2(fx * 0.075 + 0.8, fy * 0.075 - 0.5);
                        if south_water {
                            SAND_RIM
                        } else if s_patch > 0.70 {
                            SAND_MID
                        } else {
                            SAND_WET
                        }
                    }
                    TileKind::Grass => {
                        let patch = value_noise2(fx * 0.032 + 0.9, fy * 0.032 - 0.5);
                        let sub = value_noise2(fx * 0.085 - 1.4, fy * 0.085 + 2.1);
                        let near_bank = [(0i32, 1i32), (0, -1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                            let nx = x as i32 + ox;
                            let ny = y as i32 + oy;
                            self.in_view_bounds(nx, ny)
                                && matches!(
                                    self.view_kinds[self.vidx(nx as usize, ny as usize)],
                                    TileKind::DrySand | TileKind::WetSand | TileKind::Water
                                )
                        });
                        if near_bank && sub > 0.46 {
                            GRASS_SHAD
                        } else if patch > 0.65 {
                            GRASS_HI
                        } else if patch < 0.28 {
                            GRASS_SHAD
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffTop => {
                        let edge_lip = south_water
                            || (y + 1 < vh && self.view_kinds[self.vidx(x, y + 1)] == TileKind::CliffWall);
                        let edge2_lip =
                            y + 2 < vh && self.view_kinds[self.vidx(x, y + 2)] == TileKind::CliffWall;
                        if edge_lip {
                            MOSS_HI
                        } else if edge2_lip && cl > 0.48 {
                            MOSS_MID
                        } else if cl > 0.62 {
                            GRASS_HI
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffWall => {
                        let cy = river_center_y(fx);
                        let hw = river_half_width(fx);
                        let cliff_bot = cy - hw + 1.0;
                        let drop_dist = (cliff_bot - fy).max(0.0);
                        let north_top = y > 0 && self.view_kinds[self.vidx(x, y - 1)] == TileKind::CliffTop;
                        let north2_top = y > 1 && self.view_kinds[self.vidx(x, y - 2)] == TileKind::CliffTop;
                        let north3_top = y > 2 && self.view_kinds[self.vidx(x, y - 3)] == TileKind::CliffTop;
                        // Organic stepped limestone strata (no mechanical y % 7 ruler lines)
                        let warp_y = fy + (value_noise2(fx * 0.045 + 3.1, fy * 0.04) - 0.5) * 5.0;
                        let ledge_band = (warp_y * 0.145).sin();
                        let block_n = value_noise2(fx * 0.055 + 1.2, fy * 0.18 - 0.7);
                        let crack_x = value_noise2(fx * 0.28 + (warp_y * 0.08).floor() * 3.7, 2.4);
                        let is_crack = crack_x > 0.84 && block_n < 0.62 && drop_dist > 3.0;
                        let vine_col = value_noise2(fx * 0.19 + 5.1, 1.3);
                        let vine_drop = 2.0 + (vine_col * 6.5).floor();
                        let top_dist = (0..=8usize)
                            .find(|&d| y >= d && self.view_kinds[self.vidx(x, y - d)] == TileKind::CliffTop);
                        let is_vine = vine_col > 0.64
                            && top_dist.is_some_and(|d| (d as f32) <= vine_drop);

                        if south_water || drop_dist < 1.3 {
                            // Cool wet dark stone band grounding cliff into water (softer than flat black)
                            CLIFF_SHAD
                        } else if north_top || is_vine {
                            if (north_top && block_n > 0.42) || (is_vine && top_dist == Some(1)) {
                                MOSS_HI
                            } else {
                                MOSS_MID
                            }
                        } else if north2_top && block_n > 0.46 {
                            MOSS_MID
                        } else if north3_top && block_n > 0.72 {
                            MOSS_MID
                        } else if drop_dist < 3.6 || is_crack || ledge_band < -0.58 {
                            CLIFF_SHAD
                        } else if ledge_band > 0.52 && block_n > 0.44 {
                            CLIFF_HI
                        } else {
                            CLIFF_MID
                        }
                    }
                    TileKind::Waterfall => COLOR_SHALLOW,
                    TileKind::FlatShoreStone => {
                        let mut c = CLIFF_MID;
                        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
                            let nx = (fx - sx) / srx;
                            let ny = (fy - sy) / sry;
                            if nx * nx + ny * ny <= 1.05 {
                                let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 41);
                                c = paint_shore_stone_pixel(sk, fx, fy, nx, ny, si as i32 + 41);
                            }
                        }
                        c
                    }
                    TileKind::Rock => {
                        let mut c = CLIFF_MID;
                        let wet_edge = south_water
                            || (y + 2 < vh && self.view_kinds[self.vidx(x, y + 2)] == TileKind::Water);
                        for (ri, &(rx, ry, rrx, rry)) in all_rocks.iter().enumerate() {
                            if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.02 {
                                let nx = (fx - rx) / rrx;
                                let ny = (fy - ry) / rry;
                                let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 43 + 7);
                                let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
                                c = paint_water_rock_pixel(rk, fx, fy, nx, ny, rk_seed, wet_edge);
                            }
                        }
                        c
                    }
                    TileKind::Tree => {
                        if any_neighbor_diff {
                            TREE_OUTLINE
                        } else {
                            let mut c = TREE_MID;
                            for &(tx, ty, tr) in &trees {
                                let d = tree_lobe_d(fx, fy, tx, ty, tr);
                                if d <= 1.02 {
                                    let light = (fx - tx) * -0.55 + (fy - ty) * -0.75;
                                    c = if light > tr * 0.24 || (d > 0.68 && light > 0.0) {
                                        TREE_HI
                                    } else if light < -tr * 0.20 || fy > ty + tr * 0.22 {
                                        TREE_SHAD
                                    } else {
                                        TREE_MID
                                    };
                                }
                            }
                            c
                        }
                    }
                };
                self.terrain_rgba[idx] = color;
            }
        }

        self.stamp_bed_dressing(BedStyle::River);
        self.paint_procedural_shore_cobbles(self.scene_kind, (self.flora_seed & 0x7FFF) as i32, 0.44);
        let mut rock_stamps = Vec::new();
        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
            let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 41);
            if let Some(st) = self.paint_shore_stone(sx, sy, srx, sry, sk, si as i32 + 41) {
                rock_stamps.push(st);
            }
        }
        for (ri, &(rx, ry, rrx, rry)) in all_rocks.iter().enumerate() {
            let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 43 + 7);
            let rk = pick_water_rock_kind(self.scene_kind, rk_seed);
            if let Some(st) = self.paint_water_boulder(rx, ry, rrx, rry, rk, rk_seed) {
                rock_stamps.push(st);
            }
        }

        // Procedural River flora gated on low `view_flow_speed` so fast rapids stay clean
        // while calm bends & boulder eddies grow golden lilies, cattails/irises, ferns & duckweed.
        let keep_clear: [(f32, f32, f32); 2] = [
            (RIVER_PLAYER_START_X, RIVER_PLAYER_START_Y, 26.0),
            (132.0, 182.0, 16.0), // wading ramp into bend pool
        ];
        self.generate_procedural_flora(
            FloraProfile {
                seed: (self.flora_seed & 0x7FFF) as i32,
                lily_bloom: LilyBloom::GoldenLily,
                lily_prob: 0.44,
                royal_lily_prob: 0.0,
                hyacinth_prob: 0.24,
                lettuce_prob: 0.28,
                azolla_prob: 0.16,
                max_calm_flow: 0.44,
                lily_depth: (0.06, 0.40),
                preserve_center_mirror: false,
                reed_style: ReedStyle::CattailIris,
                reed_prob: 0.38,
                horsetail_prob: 0.36,
                marigold_prob: 0.38,
                fern_prob: 0.38,
                taro_prob: 0.0,
                liana_prob: 0.32,
                duckweed_prob: 0.28,
                sea_oats_prob: 0.0,
                morning_glory_prob: 0.0,
                tide_pool_prob: 0.0,
            },
            &keep_clear,
        );

        // 6. Bake world-shader inputs: [height_px, gloss, kind_code, canopy_density].
        //    Consumed by `world_shader.wesl` for height-field sun shadows, contact AO, sky
        //    fill/rim lights and wet-sand / wet-boulder / cliff sky reflections.
        self.world_rgba.fill([0, 0, 0, 0]);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];

                let mut height = 0.0_f32;
                let mut gloss = 0.0_f32;
                let mut code = WORLD_KIND_GROUND;
                let mut density = 0.0_f32;

                match kind {
                    TileKind::Tree => {
                        code = WORLD_KIND_CANOPY;
                        for &(tx, ty, tr) in &trees {
                            let d = tree_lobe_d(fx, fy, tx, ty, tr);
                            if d <= 1.0 {
                                let dome = (1.0 - d * d).max(0.0).sqrt() * tr * 0.62;
                                height = height.max(dome);
                                density = density.max(1.0 - d);
                            }
                        }
                    }
                    TileKind::Rock => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(rx, ry, rrx, rry) in &all_rocks {
                            let d = rock_d(fx, fy, rx, ry, rrx, rry);
                            if d <= 1.0 {
                                height = height.max((1.0 - d * d).max(0.0).sqrt() * rry * 1.35);
                            }
                        }
                        let near = 1.0 - (river_sdf(fx, fy).max(0.0) / 0.115).clamp(0.0, 1.0);
                        gloss = 0.22 + 0.30 * near;
                    }
                    TileKind::FlatShoreStone => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(sx, sy, srx, sry) in &shore_stones {
                            let r2 = ((fx - sx) / srx).powi(2) + ((fy - sy) / sry).powi(2);
                            if r2 <= 1.0 {
                                height = height.max((1.0 - r2).max(0.0).sqrt() * sry);
                            }
                        }
                        let near = 1.0 - (river_sdf(fx, fy).max(0.0) / 0.115).clamp(0.0, 1.0);
                        gloss = 0.28 + 0.26 * near;
                    }
                    TileKind::CliffTop | TileKind::CliffWall => {
                        // North cut cliff: height ramps up the wall face from the river bank to
                        // the plateau, so the top edge throws the long shadows across the river.
                        let cy = river_center_y(fx);
                        let hw = river_half_width(fx);
                        let cliff_span = smoothstep_f(195.0, 232.0, fx)
                            * (1.0 - smoothstep_f(405.0, 444.0, fx));
                        let cliff_lip = cy - hw - 28.0
                            + 5.0 * (value_noise2(fx * 0.036, fy * 0.036) - 0.5);
                        let cliff_bot = cy - hw + 1.0;
                        let cliff_h = ((cliff_bot - cliff_lip) * cliff_span).max(0.0);
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        height = if kind == TileKind::CliffTop {
                            cliff_h * 0.45
                        } else {
                            ((cliff_bot - fy).clamp(0.0, cliff_h)) * 0.45
                        };
                        gloss = 0.05;
                    }
                    TileKind::LilyPad => {
                        code = WORLD_KIND_LILY;
                        gloss = 0.22;
                    }
                    TileKind::WetSand => {
                        gloss = 0.16;
                    }
                    TileKind::DrySand => {
                        let dl = river_sdf(fx, fy).max(0.0);
                        gloss = ((0.12 - dl) / 0.085).clamp(0.0, 1.0) * 0.10;
                    }
                    _ => {}
                }

                self.world_rgba[idx] = [
                    height.round().clamp(0.0, 255.0) as u8,
                    (gloss.clamp(0.0, 1.0) * 255.0).round() as u8,
                    code,
                    (density.clamp(0.0, 1.0) * 255.0).round() as u8,
                ];
            }
        }
        self.bake_boulder_world_relief(&rock_stamps);
    }

    /// Builds the crisp cel-shaded `480×270` **Sunlit Cove Beach** pixel art scene:
    /// dunes & sea-oats, swaying-silhouette palm trees with curved trunks, weathered driftwood,
    /// scalloped golden sand & glistening wet-sand swash apron, shells, an east boulder-ringed
    /// tide pool with coral starfish, exposed surf boulders, and a shoreward exposure/foam map.
    fn build_beach_scene(&mut self) {
        let vw = self.view_w;
        let vh = self.view_h;
        let y_scale = PERSPECTIVE_Y_SCALE.clamp(0.35, 1.0);

        // Palm trees: (trunk_base_x, trunk_base_y, crown_x, crown_y, radius)
        let palms: [(f32, f32, f32, f32, f32); 4] = [
            (48.0, 82.0, 56.0, 44.0, 25.0),
            (130.0, 68.0, 144.0, 30.0, 24.0),
            (326.0, 64.0, 314.0, 28.0, 24.0),
            (442.0, 84.0, 430.0, 46.0, 25.0),
        ];

        // Tide-pool crescent rocks enclosing the calm east cove (north entry gap stays open!)
        let tide_pool_rocks: [(f32, f32, f32, f32); 4] = [
            (354.0, 142.0, 10.5, 7.0),
            (368.0, 160.0, 11.5, 7.4),
            (426.0, 158.0, 11.5, 7.4),
            (438.0, 140.0, 10.5, 7.0),
        ];

        // Coastal headland boulders framing left & right edges of the bay
        let headland_rocks: [(f32, f32, f32, f32); 5] = [
            (20.0, 116.0, 18.0, 11.5),
            (44.0, 130.0, 12.5, 8.0),
            (14.0, 144.0, 13.0, 8.8),
            (462.0, 126.0, 16.0, 10.5),
            (466.0, 148.0, 12.5, 8.5),
        ];

        let mut all_rocks: Vec<(f32, f32, f32, f32)> = Vec::new();
        all_rocks.extend_from_slice(&BEACH_SURF_BOULDERS);
        all_rocks.extend_from_slice(&tide_pool_rocks);
        all_rocks.extend_from_slice(&headland_rocks);

        let shore_stones: [(f32, f32, f32, f32); 5] = [
            (66.0, 116.0, 8.0, 4.6),
            (84.0, 112.0, 6.2, 3.8),
            (340.0, 118.0, 7.2, 4.4),
            (356.0, 122.0, 6.0, 3.6),
            (448.0, 116.0, 6.8, 4.0),
        ];

        // Weathered driftwood log resting on the upper-west golden sand
        let drift_cx = 166.0_f32;
        let drift_cy = 84.0_f32;
        let drift_hw = 19.0_f32;
        let drift_hh = 4.6_f32;
        let in_driftwood = |fx: f32, fy: f32| -> bool {
            let dx = fx - drift_cx;
            let curve_y = drift_cy + (dx * 0.08).sin() * 2.2 - dx * 0.06;
            let dy = (fy - curve_y).abs();
            dx.abs() <= drift_hw && dy <= drift_hh * (1.0 - (dx / (drift_hw + 6.0)).powi(2) * 0.45)
        };

        // Crisp organic palm canopy frond shape test
        let palm_frond_eval = |fx: f32, fy: f32, cx: f32, cy: f32, r: f32| -> (bool, f32, f32) {
            let dx = fx - cx;
            let dy = (fy - cy) * 1.12;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r * 1.16 {
                return (false, 0.0, 0.0);
            }
            if dist < 4.6 {
                return (true, 0.25, 0.0);
            }
            let ang = dy.atan2(dx);
            // 8 graceful arched palm fronds radiating around the crown
            let num = 8.0_f32;
            let sector = (ang + std::f32::consts::PI) / std::f32::consts::TAU * num;
            let frac = (sector.fract() - 0.5).abs() * 2.0; // 0 along spine, 1 between fronds
            let rn = dist / r;
            let arch_w = (1.0 - (rn - 0.36).abs() * 1.35).clamp(0.0, 1.0);
            let frond_len = 0.82 + 0.24 * (sector.floor() * 2.13).sin().abs();
            let hit = rn <= frond_len && frac <= 0.16 + 0.62 * arch_w;
            (hit, rn, frac)
        };

        let rock_d = |fx: f32, fy: f32, rx: f32, ry: f32, rrx: f32, rry: f32| -> f32 {
            let ang = (fy - ry).atan2(fx - rx);
            let edge = 1.0 + 0.11 * (ang * 3.0 + rx * 0.07).sin() + 0.07 * (ang * 5.0 - ry * 0.05).cos();
            let nx = (fx - rx) / (rrx * edge);
            let ny = (fy - ry) / (rry * edge);
            (nx * nx + ny * ny).sqrt()
        };

        // 1. Classify coastal terrain, dunes, wet swash apron, boulders, palms & tide pool
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let shore_y = beach_shore_y(fx);
                let dune_y = beach_dune_y(fx);
                let land_noise = (value_noise2(fx * 0.048 + 3.1, fy * 0.048 - 2.4) - 0.5) * 6.0;

                let mut kind = TileKind::Water;
                if fy < shore_y {
                    if fy < dune_y + land_noise * 0.7 {
                        kind = TileKind::Grass;
                    } else if fy > shore_y - 23.0 + land_noise * 0.35 {
                        // Wide glistening wet-sand zone for the animated surf swash run-up
                        kind = TileKind::WetSand;
                    } else {
                        kind = TileKind::DrySand;
                    }
                }

                // Frame the far left & right cove corners with low sunlit coastal cliff outcrops
                if (fx < 30.0 - (fy - 68.0).max(0.0) * 0.25 && fy < 116.0)
                    || (fx > 452.0 + (fy - 70.0).max(0.0) * 0.25 && fy < 114.0)
                {
                    kind = if fy < 74.0 + land_noise * 0.5 {
                        TileKind::CliffTop
                    } else {
                        TileKind::CliffWall
                    };
                }

                // Flat shoreline stepping stones
                if shore_stones.iter().any(|&(sx, sy, srx, sry)| {
                    let nx = (fx - sx) / srx;
                    let ny = (fy - sy) / sry;
                    nx * nx + ny * ny <= 1.0
                }) {
                    kind = TileKind::FlatShoreStone;
                }

                // Weathered driftwood & solid boulders
                if in_driftwood(fx, fy)
                    || all_rocks
                        .iter()
                        .any(|&(rx, ry, rrx, rry)| rock_d(fx, fy, rx, ry, rrx, rry) <= 1.0)
                {
                    kind = TileKind::Rock;
                }

                // Solid palm trunk base (narrow footprint so beach stays wide & playable)
                if palms.iter().any(|&(bx, by, _, _, _)| {
                    let nx = (fx - bx) / 4.2;
                    let ny = (fy - (by - 1.5)) / 3.4;
                    nx * nx + ny * ny <= 1.0
                }) {
                    kind = TileKind::Tree;
                }

                // Palm canopy fronds (high near dunes/headlands so sightlines remain open)
                if palms
                    .iter()
                    .any(|&(_, _, cx, cy, r)| palm_frond_eval(fx, fy, cx, cy, r).0)
                {
                    kind = TileKind::Tree;
                }

                self.view_kinds[idx] = kind;
                self.view_solid[idx] = !matches!(kind, TileKind::Water | TileKind::LilyPad);
            }
        }

        // 2. Foreshortened 3/4 Distance Transform from land/rocks into the ocean
        let mut nearest = vec![(10_000i32, 10_000i32); vw * vh];
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    nearest[idx] = (0, 0);
                }
            }
        }
        let inv_y = 1.0 / y_scale;
        let metric = |dx: i32, dy: i32| -> f32 {
            let fx = dx as f32;
            let fy = dy as f32 * inv_y;
            fx * fx + fy * fy
        };
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(-1isize, 0isize), (0, -1), (-1, -1), (1, -1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }
        for y in (0..vh).rev() {
            for x in (0..vw).rev() {
                let idx = self.vidx(x, y);
                let mut best = nearest[idx];
                let mut best_d2 = metric(best.0, best.1);
                for (ox, oy) in [(1isize, 0isize), (0, 1), (1, 1), (-1, 1)] {
                    let nx = x as isize + ox;
                    let ny = y as isize + oy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < vw && (ny as usize) < vh {
                        let nb = nearest[self.vidx(nx as usize, ny as usize)];
                        let cand = (nb.0 + ox as i32, nb.1 + oy as i32);
                        let d2 = metric(cand.0, cand.1);
                        if d2 < best_d2 {
                            best = cand;
                            best_d2 = d2;
                        }
                    }
                }
                nearest[idx] = best;
            }
        }

        // 3. Beach Bathymetry: wide wadeable shelf + subtle sandbar + calm tide pool + deep ocean
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    self.view_depth[idx] = 0.0;
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let shore_y = beach_shore_y(fx);
                let off_shore = (fy - shore_y).max(0.0);

                // Smooth wide coastal shelf out toward deep sapphire sea (luminous surf zone)
                let base_slope = (off_shore / 168.0).clamp(0.0, 1.0).powf(1.12) * 0.92;
                // Gentle diagonal shallow sandbar in the central-west bay so waves shoal & break naturally
                let sandbar = (-((fx - 208.0) / 96.0).powi(2) - ((off_shore - 56.0) / 21.0).powi(2))
                    .exp()
                    * 0.16;
                // Organic bathymetry ripples
                let warp = (value_noise2(fx * 0.032 + 1.9, fy * 0.032 - 0.7) - 0.5) * 0.055;

                // Sheltered calm shallow basin inside the east tide pool
                let tp_dx = (fx - BEACH_TIDE_POOL_CX) / BEACH_TIDE_POOL_RX;
                let tp_dy = (fy - BEACH_TIDE_POOL_CY) / BEACH_TIDE_POOL_RY;
                let tp_d = (tp_dx * tp_dx + tp_dy * tp_dy).sqrt();
                let in_tp = 1.0 - smoothstep_f(0.65, 1.15, tp_d);

                let (ndx, ndy) = nearest[idx];
                let rock_near = metric(ndx, ndy).sqrt();
                let shelf_taper = smoothstep_f(0.0, 14.0, rock_near);

                let ocean_d = (base_slope - sandbar + warp * shelf_taper).clamp(0.03, 0.96);
                let tp_depth = (0.08 + (1.0 - tp_d.min(1.0)) * 0.15).clamp(0.05, 0.25);
                let depth = ocean_d * (1.0 - in_tp) + tp_depth * in_tp;
                self.view_depth[idx] = (depth * (0.28 + 0.72 * shelf_taper)).clamp(0.03, 0.96);
            }
        }

        // 4. Shoreward Surf Direction, Wave Exposure & Boulder Whitewash Halo Map
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    continue;
                }
                let fx = x as f32;
                let fy = y as f32;
                let slope = beach_shore_slope(fx);
                // Shore-normal points northward (decreasing y) onto the beach
                let n_len = (1.0 + slope * slope).sqrt();
                let mut vx = slope / n_len;
                let mut vy = -1.0 / n_len;

                // Tide-pool shelter mask (0.08 inside pool, 1.0 out in open surf)
                let tp_dx = (fx - BEACH_TIDE_POOL_CX) / (BEACH_TIDE_POOL_RX * 1.15);
                let tp_dy = (fy - BEACH_TIDE_POOL_CY) / (BEACH_TIDE_POOL_RY * 1.18);
                let tp_d = (tp_dx * tp_dx + tp_dy * tp_dy).sqrt();
                let mut exposure = smoothstep_f(0.62, 1.18, tp_d);
                // Also reduce exposure slightly right inside the shallow lee behind tide-pool rocks
                if fx > 346.0 && fx < 444.0 && fy < 164.0 {
                    exposure = exposure.min(0.24 + 0.76 * smoothstep_f(0.75, 1.15, tp_d));
                }

                let mut obs_foam = 0.0_f32;
                for &(rx, ry, rrx, rry) in &all_rocks {
                    let ux = (fx - rx) / rrx;
                    let uy = (fy - ry) / rry;
                    let r2 = ux * ux + uy * uy;
                    if !(0.20..=14.0).contains(&r2) {
                        continue;
                    }
                    let r = r2.sqrt();
                    let is_surf_rock = BEACH_SURF_BOULDERS
                        .iter()
                        .any(|&(bx, by, _, _)| (bx - rx).abs() < 1.0 && (by - ry).abs() < 1.0);

                    // Gently bend oncoming surf vector around each boulder
                    if r > 0.9 && r < 2.8 {
                        let defl = (1.0 / r2.max(0.9)) * 0.55;
                        vx += (ux / r) * defl * 0.65;
                        vy += (uy / r) * defl * 0.35;
                    }

                    // Seaward splash collar where incoming waves hit the boulder front (uy > 0)
                    let sea_face = smoothstep_f(-0.35, 0.55, uy);
                    let ring_reach = if is_surf_rock { 1.88 } else { 1.44 };
                    let collar = (1.0 - smoothstep_f(0.95, ring_reach, r))
                        * (0.48 + 0.72 * sea_face)
                        * if is_surf_rock { 1.12 } else { 0.68 };
                    obs_foam = obs_foam.max(collar);

                    // Shoreward-wrapping chevron wash flanks peeling past exposed surf rocks
                    if is_surf_rock && uy < 0.25 && uy > -2.6 {
                        let flank_d = (ux.abs() - (1.02 + (0.25 - uy) * 0.28)).abs();
                        let wrap = (1.0 - smoothstep_f(0.0, 0.52, flank_d))
                            * smoothstep_f(-2.6, -0.9, uy)
                            * (1.0 - smoothstep_f(0.05, 0.25, uy));
                        obs_foam = obs_foam.max(wrap * 0.78);
                    }

                    // Sheltered foam-free pocket immediately shoreward (north) of exposed surf rocks
                    if is_surf_rock && uy < -0.45 && uy > -2.8 && ux.abs() < 1.15 {
                        let lee = (1.0 - smoothstep_f(0.0, 1.05, ux.abs()))
                            * smoothstep_f(-0.4, -1.0, uy)
                            * (1.0 - smoothstep_f(-1.6, -2.8, uy));
                        exposure *= 1.0 - 0.55 * lee;
                    }
                }

                let len = (vx * vx + vy * vy).sqrt().max(1e-4);
                self.view_flow_x[idx] = (vx / len).clamp(-1.0, 1.0);
                self.view_flow_y[idx] = (vy / len).clamp(-1.0, 1.0);
                self.view_flow_speed[idx] = exposure.clamp(0.0, 1.0);
                self.view_obstacle_foam[idx] = obs_foam.clamp(0.0, 1.0);
            }
        }

        // Downsample solid, depth, and flow field into `SIM_WIDTH × SIM_HEIGHT` (`240×135`)
        let sx_ratio = (vw / self.width.max(1)).max(1);
        let sy_ratio = (vh / self.height.max(1)).max(1);
        for sy in 0..self.height {
            for sx in 0..self.width {
                let vx = (sx * sx_ratio).min(vw - 1);
                let vy = (sy * sy_ratio).min(vh - 1);
                let v_idx = self.vidx(vx, vy);
                let s_idx = self.idx(sx, sy);
                self.solid[s_idx] = self.view_solid[v_idx];
                self.depth[s_idx] = self.view_depth[v_idx];
                self.flow_x[s_idx] = self.view_flow_x[v_idx];
                self.flow_y[s_idx] = self.view_flow_y[v_idx];
                self.flow_speed[s_idx] = self.view_flow_speed[v_idx];
            }
        }

        // 5. Hard-edged cast shadows & vertical reflection distance map
        self.view_shadow.fill(0.0);
        self.view_refl_dist.fill(0);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                if self.view_solid[idx] {
                    continue;
                }
                let mut sh = 0.0_f32;
                for step in 1..=10usize {
                    let sx = x as isize - (step as f32 * 0.4).round() as isize;
                    let sy = y as isize - step as isize;
                    if sx >= 0 && sy >= 0 && (sx as usize) < vw && (sy as usize) < vh {
                        let k = self.view_kinds[self.vidx(sx as usize, sy as usize)];
                        if matches!(k, TileKind::CliffWall | TileKind::Rock | TileKind::Tree) {
                            sh = 1.0;
                            break;
                        }
                    }
                }
                self.view_shadow[idx] = sh;

                for d in 1..=REFL_DIST_MAX {
                    if y < d {
                        break;
                    }
                    let up_k = self.view_kinds[self.vidx(x, y - d)];
                    if !matches!(up_k, TileKind::Water | TileKind::LilyPad) {
                        // First land row north of this water pixel: the shoreline the water
                        // shader mirrors scene art across (grass, sand, trees, rocks, cliffs).
                        self.view_refl_dist[idx] = d as u8;
                        break;
                    }
                }
            }
        }

        // 6. Bake crisp cel-shaded coastal pixel art (golden sand, shells, driftwood, palms, tide-pool starfish)
        let shells: [(i32, i32, u8); 14] = [
            (92, 92, 0),
            (114, 102, 1),
            (142, 96, 2),
            (192, 86, 1),
            (238, 92, 0),
            (268, 98, 2),
            (294, 88, 1),
            (322, 94, 0),
            (352, 96, 2),
            (378, 106, 1),
            (406, 104, 0),
            (164, 102, 1),
            (218, 96, 2),
            (336, 104, 0),
        ];
        let starfish: [(i32, i32); 2] = [(384, 146), (406, 138)];

        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];
                let cl = cluster_noise(fx, fy, 4.0);
                let south_water = y + 1 < vh && !self.view_solid[self.vidx(x, y + 1)];
                let any_neighbor_diff = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                    let nx = x as i32 + ox;
                    let ny = y as i32 + oy;
                    self.in_view_bounds(nx, ny)
                        && self.view_kinds[self.vidx(nx as usize, ny as usize)] != kind
                });

                let mut color = match kind {
                    TileKind::Water => {
                        paint_bed_pixel(fx, fy, self.view_depth[idx], BedStyle::Beach)
                    }
                    TileKind::LilyPad => LILY_MID,
                    TileKind::DrySand | TileKind::WetSand => {
                        // The swash apron is painted as ordinary golden dry sand: the live
                        // wetness field (flow_tex alpha) darkens whichever sand the surf has
                        // reached and lets it dry back out, instead of baking a static wet band.
                        let n_outer = [(0i32, -1i32), (0, 1), (-1, 0), (1, 0)].iter().any(|&(ox, oy)| {
                            let nx = x as i32 + ox;
                            let ny = y as i32 + oy;
                            self.in_view_bounds(nx, ny)
                                && self.view_kinds[self.vidx(nx as usize, ny as usize)] == TileKind::Grass
                        });
                        let s_patch = value_noise2(fx * 0.075 + 2.3, fy * 0.075 - 1.7);
                        let speckle = hash2(x as i32, y as i32);
                        if n_outer && s_patch > 0.44 {
                            GRASS_SHAD
                        } else if s_patch > 0.64 || speckle > 0.990 {
                            COAST_SAND_HI
                        } else if s_patch < 0.20 {
                            COAST_SAND_WET
                        } else {
                            COAST_SAND_MID
                        }
                    }
                    TileKind::Grass => {
                        let patch = value_noise2(fx * 0.036 + 0.9, fy * 0.036 - 0.5);
                        if patch > 0.66 {
                            GRASS_HI
                        } else if patch < 0.28 {
                            GRASS_SHAD
                        } else if (x % 19 == 5 && y % 13 == 7) || (x % 27 == 11 && y % 17 == 9) {
                            GRASS_HI
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffTop => {
                        if south_water || (y + 1 < vh && self.view_kinds[self.vidx(x, y + 1)] == TileKind::CliffWall) {
                            GRASS_HI
                        } else if cl > 0.60 {
                            GRASS_HI
                        } else {
                            GRASS_MID
                        }
                    }
                    TileKind::CliffWall => {
                        let north_top = y > 0 && self.view_kinds[self.vidx(x, y - 1)] == TileKind::CliffTop;
                        let strata_n = value_noise2(fx * 0.06, fy * 0.22);
                        if south_water {
                            ROCK_OUTLINE
                        } else if north_top {
                            GRASS_SHAD
                        } else if y % 7 == 0 && strata_n > 0.28 {
                            COAST_ROCK_SHAD
                        } else if (y % 7 == 1 || y % 7 == 2) && strata_n > 0.52 {
                            COAST_ROCK_HI
                        } else if strata_n < 0.24 {
                            COAST_ROCK_SHAD
                        } else {
                            COAST_ROCK_MID
                        }
                    }
                    TileKind::Waterfall => COLOR_SHALLOW,
                    TileKind::FlatShoreStone => {
                        let mut c = COAST_ROCK_MID;
                        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
                            let nx = (fx - sx) / srx;
                            let ny = (fy - sy) / sry;
                            if nx * nx + ny * ny <= 1.05 {
                                let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 73);
                                c = paint_shore_stone_pixel(sk, fx, fy, nx, ny, si as i32 + 73);
                            }
                        }
                        c
                    }
                    TileKind::Rock => {
                        if in_driftwood(fx, fy) {
                            let grain = (fx * 0.45 + fy * 0.9).sin();
                            let dy_norm = (fy - drift_cy) / drift_hh;
                            if any_neighbor_diff {
                                DRIFTWOOD_SHAD
                            } else if dy_norm < -0.35 || grain > 0.72 {
                                DRIFTWOOD_HI
                            } else if dy_norm > 0.42 {
                                DRIFTWOOD_SHAD
                            } else {
                                DRIFTWOOD_MID
                            }
                        } else {
                            let mut c = COAST_ROCK_MID;
                            let wet_edge = south_water
                                || (y + 2 < vh && self.view_kinds[self.vidx(x, y + 2)] == TileKind::Water);
                            for (ri, &(rx, ry, rrx, rry)) in all_rocks.iter().enumerate() {
                                if rock_d(fx, fy, rx, ry, rrx, rry) <= 1.02 {
                                    let nx = (fx - rx) / rrx;
                                    let ny = (fy - ry) / rry;
                                    let is_tp_rock = tide_pool_rocks
                                        .iter()
                                        .any(|&(bx, by, _, _)| (bx - rx).abs() < 1.0 && (by - ry).abs() < 1.0);
                                    let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 53 + 19);
                                    let rk = if is_tp_rock {
                                        if ri % 2 == 0 {
                                            WaterRockKind::TidePoolVolcanic
                                        } else {
                                            WaterRockKind::CoralLimestone
                                        }
                                    } else {
                                        pick_water_rock_kind(self.scene_kind, rk_seed)
                                    };
                                    c = paint_water_rock_pixel(rk, fx, fy, nx, ny, rk_seed, wet_edge);
                                }
                            }
                            c
                        }
                    }
                    TileKind::Tree => {
                        let mut is_crown = false;
                        let mut c = PALM_MID;
                        for &(_, _, cx, cy, r) in &palms {
                            let (hit, rn, frac) = palm_frond_eval(fx, fy, cx, cy, r);
                            if hit {
                                is_crown = true;
                                if any_neighbor_diff {
                                    c = TREE_OUTLINE;
                                } else if rn < 0.24 {
                                    c = COCONUT_COL;
                                } else {
                                    let light = (fx - cx) * -0.45 + (fy - cy) * -0.65;
                                    c = if frac < 0.26 && light > -4.0 {
                                        PALM_HI
                                    } else if light < -r * 0.22 || fy > cy + r * 0.35 {
                                        PALM_SHAD
                                    } else {
                                        PALM_MID
                                    };
                                }
                            }
                        }
                        if !is_crown {
                            // Palm trunk base cap
                            if any_neighbor_diff {
                                ROCK_OUTLINE
                            } else {
                                TRUNK_MID
                            }
                        } else {
                            c
                        }
                    }
                };

                // Paint crisp curved palm trunks rising behind the crown on DrySand / Grass
                if matches!(kind, TileKind::DrySand | TileKind::Grass | TileKind::WetSand) {
                    for &(bx, by, cx, cy, _) in &palms {
                        if fy >= cy + 3.0 && fy <= by + 1.0 {
                            let t_h = ((fy - cy) / (by - cy).max(1.0)).clamp(0.0, 1.0);
                            let bow = (t_h * std::f32::consts::PI).sin() * (bx - cx) * 0.35;
                            let trunk_x = cx + (bx - cx) * t_h + bow;
                            let half_w = 2.1 + t_h * 1.1;
                            let dx = fx - trunk_x;
                            if dx.abs() <= half_w + 0.8 {
                                if dx.abs() > half_w - 0.1 {
                                    color = ROCK_OUTLINE;
                                } else if (fy as i32) % 4 == 0 {
                                    color = TRUNK_SHAD;
                                } else if dx < -0.6 {
                                    color = TRUNK_HI;
                                } else {
                                    color = TRUNK_MID;
                                }
                            }
                        }
                    }
                }

                // Soft angled palm & driftwood shadows on dry sand
                if matches!(kind, TileKind::DrySand | TileKind::WetSand) {
                    let sh_drift = in_driftwood(fx - 3.0, fy - 3.0);
                    let sh_palm = palms.iter().any(|&(_, _, cx, cy, r)| {
                        let sx = (fx - (cx + 12.0)) / (r * 0.72);
                        let sy = (fy - (cy + 42.0)) / (r * 0.30);
                        sx * sx + sy * sy <= 1.0
                    });
                    if sh_drift || sh_palm {
                        color = COAST_SAND_WET;
                    }
                }

                // Crisp 2x2 pixel seashells along the high-tide line
                if matches!(kind, TileKind::DrySand | TileKind::WetSand) {
                    for &(sx, sy, variant) in &shells {
                        let dx = x as i32 - sx;
                        let dy = y as i32 - sy;
                        if (0..=1).contains(&dx) && (0..=1).contains(&dy) {
                            let pal = match variant {
                                0 => SHELL_PINK,
                                1 => SHELL_PEARL,
                                _ => SHELL_OCHRE,
                            };
                            color = if dx == 1 && dy == 1 { SAND_RIM } else { pal };
                        }
                    }
                }

                // Tiny bright coral starfish resting on the tide-pool floor
                if kind == TileKind::Water {
                    for &(sx, sy) in &starfish {
                        let dx = x as i32 - sx;
                        let dy = y as i32 - sy;
                        if dx.abs() <= 2 && dy.abs() <= 2 && (dx == 0 || dy == 0) {
                            color = if dx == 0 && dy == 0 {
                                STARFISH_HI
                            } else {
                                STARFISH_CORAL
                            };
                        }
                    }
                }

                self.terrain_rgba[idx] = color;
            }
        }

        self.stamp_bed_dressing(BedStyle::Beach);
        self.paint_procedural_shore_cobbles(self.scene_kind, (self.flora_seed & 0x7FFF) as i32, 0.24);
        let mut rock_stamps = Vec::new();
        for (si, &(sx, sy, srx, sry)) in shore_stones.iter().enumerate() {
            let sk = pick_shore_stone_kind(self.scene_kind, si as i32 + 73);
            if let Some(st) = self.paint_shore_stone(sx, sy, srx, sry, sk, si as i32 + 73) {
                rock_stamps.push(st);
            }
        }
        for (ri, &(rx, ry, rrx, rry)) in all_rocks.iter().enumerate() {
            let is_tp_rock = tide_pool_rocks
                .iter()
                .any(|&(bx, by, _, _)| (bx - rx).abs() < 1.0 && (by - ry).abs() < 1.0);
            let rk_seed = (self.flora_seed as i32).wrapping_add(ri as i32 * 53 + 19);
            let rk = if is_tp_rock {
                if ri % 2 == 0 {
                    WaterRockKind::TidePoolVolcanic
                } else {
                    WaterRockKind::CoralLimestone
                }
            } else {
                pick_water_rock_kind(self.scene_kind, rk_seed)
            };
            if let Some(st) = self.paint_water_boulder(rx, ry, rrx, rry, rk, rk_seed) {
                rock_stamps.push(st);
            }
        }

        // Procedural coastal flora: golden sea-oats on upper dunes near palms/headlands, and
        // tide-pool coral fans/anemones/sea-lettuce inside any rock-sheltered calm pocket
        // (keeps player start & starfish clear).
        let mut keep_clear: Vec<(f32, f32, f32)> = vec![(BEACH_PLAYER_START_X, BEACH_PLAYER_START_Y, 24.0)];
        for &(sx, sy) in &starfish {
            keep_clear.push((sx as f32, sy as f32, 4.5));
        }
        self.generate_procedural_flora(
            FloraProfile {
                seed: (self.flora_seed & 0x7FFF) as i32,
                lily_bloom: LilyBloom::CreamLily,
                lily_prob: 0.0,
                royal_lily_prob: 0.0,
                hyacinth_prob: 0.0,
                lettuce_prob: 0.0,
                azolla_prob: 0.0,
                max_calm_flow: 0.55,
                lily_depth: (0.0, 0.0),
                preserve_center_mirror: false,
                reed_style: ReedStyle::CattailIris,
                reed_prob: 0.0,
                horsetail_prob: 0.0,
                marigold_prob: 0.0,
                fern_prob: 0.0,
                taro_prob: 0.0,
                liana_prob: 0.0,
                duckweed_prob: 0.0,
                sea_oats_prob: 0.58,
                morning_glory_prob: 0.52,
                tide_pool_prob: 0.78,
            },
            &keep_clear,
        );

        // 7. Bake world-shader inputs: [height_px, gloss, kind_code, canopy_density].
        //    Consumed by `world_shader.wesl` for height-field sun shadows, contact AO, sky
        //    fill/rim lights and wet-sand / wet-boulder / palm-crown sky reflections.
        self.world_rgba.fill([0, 0, 0, 0]);
        for y in 0..vh {
            for x in 0..vw {
                let idx = self.vidx(x, y);
                let fx = x as f32;
                let fy = y as f32;
                let kind = self.view_kinds[idx];
                let shore_y = beach_shore_y(fx);

                let mut height = 0.0_f32;
                let mut gloss = 0.0_f32;
                let mut code = WORLD_KIND_GROUND;
                let mut density = 0.0_f32;

                match kind {
                    TileKind::Tree => {
                        // Palm crowns carry the full trunk height so their frond shadows stretch
                        // across the sand; the narrow trunk base tiles stay thin tall occluders.
                        let mut crown_hit = false;
                        for &(_bx, by, cx, cy, pr) in &palms {
                            let (hit, rn, _frac) = palm_frond_eval(fx, fy, cx, cy, pr);
                            if hit {
                                let trunk_h = (by - cy).max(0.0);
                                let dome = (1.0 - (rn * rn).min(1.0)).max(0.0).sqrt() * pr * 0.55;
                                code = WORLD_KIND_CANOPY;
                                height = height.max(trunk_h * 0.48 + dome * 0.7);
                                density = density.max((1.05 - rn).clamp(0.0, 1.0));
                                crown_hit = true;
                            }
                        }
                        if !crown_hit {
                            code = WORLD_KIND_ROCK;
                            density = 1.0;
                            for &(_, by, _, cy, _) in &palms {
                                height = height.max((by - cy).max(4.0) * 0.48);
                            }
                            gloss = 0.05;
                        }
                    }
                    TileKind::Rock => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(rx, ry, rrx, rry) in &all_rocks {
                            let d = rock_d(fx, fy, rx, ry, rrx, rry);
                            if d <= 1.0 {
                                height = height.max((1.0 - d * d).max(0.0).sqrt() * rry * 1.35);
                            }
                        }
                        // Surf boulders & tide-pool rocks sit in / beside water: wet sheen.
                        let near = if fy >= shore_y - 2.0 {
                            1.0
                        } else {
                            (1.0 - (shore_y - fy) / 14.0).clamp(0.0, 1.0)
                        };
                        gloss = 0.22 + 0.30 * near;
                    }
                    TileKind::FlatShoreStone => {
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        for &(sx, sy, srx, sry) in &shore_stones {
                            let r2 = ((fx - sx) / srx).powi(2) + ((fy - sy) / sry).powi(2);
                            if r2 <= 1.0 {
                                height = height.max((1.0 - r2).max(0.0).sqrt() * sry);
                            }
                        }
                        let near = (1.0 - (shore_y - fy) / 14.0).clamp(0.0, 1.0);
                        gloss = 0.28 + 0.26 * near;
                    }
                    TileKind::CliffTop | TileKind::CliffWall => {
                        // Low sunlit coastal cliff outcrops framing the cove corners.
                        code = WORLD_KIND_ROCK;
                        density = 1.0;
                        height = if kind == TileKind::CliffTop { 13.0 } else { 7.0 };
                        gloss = 0.05;
                    }
                    TileKind::WetSand => {
                        gloss = 0.16;
                    }
                    TileKind::DrySand => {
                        if in_driftwood(fx, fy) {
                            // Weathered driftwood log resting on the upper-west sand.
                            code = WORLD_KIND_ROCK;
                            density = 1.0;
                            height = 4.5;
                            gloss = 0.18;
                        } else {
                            // Damp golden sand fading toward the dry dune grass.
                            gloss = ((16.0 - (shore_y - fy)) / 16.0).clamp(0.0, 1.0) * 0.10;
                        }
                    }
                    _ => {}
                }

                self.world_rgba[idx] = [
                    height.round().clamp(0.0, 255.0) as u8,
                    (gloss.clamp(0.0, 1.0) * 255.0).round() as u8,
                    code,
                    (density.clamp(0.0, 1.0) * 255.0).round() as u8,
                ];
            }
        }
        self.bake_boulder_world_relief(&rock_stamps);
    }

    /// Packs `solid`, `depth`, `refl_dist`, and `shadow` into `meta_tex` (`Rgba8Unorm`).
    pub fn pack_meta_rgba(&self, out: &mut [u8]) {
        let n = self.view_w * self.view_h;
        if out.len() < n * 4 {
            return;
        }
        for i in 0..n {
            let off = i * 4;
            let solid_b = if self.view_solid[i] { 255u8 } else { 0u8 };
            let depth_b = (self.view_depth[i].clamp(0.0, 1.0) * 255.0).round() as u8;
            let refl_b = if self.view_solid[i] {
                if self.view_kinds[i] == TileKind::WetSand {
                    255u8
                } else {
                    0u8
                }
            } else if self.view_kinds[i] == TileKind::LilyPad {
                242u8
            } else {
                ((self.view_refl_dist[i] as f32 / REFL_DIST_MAX as f32).clamp(0.0, 1.0) * REFL_DIST_PACK).round() as u8
            };
            let shadow_b = (self.view_shadow[i].clamp(0.0, 1.0) * 255.0).round() as u8;
            out[off] = solid_b;
            out[off + 1] = depth_b;
            out[off + 2] = refl_b;
            out[off + 3] = shadow_b;
        }
    }

    /// Packs `(flow_x, flow_y, flow_speed/exposure, obstacle_foam)` into `flow_tex` (`Rgba8Unorm`).
    /// On the Beach scene, solid sand cells instead carry live swash wetness in the alpha
    /// channel (`0 = dry`, `255 = freshly soaked`) for the persistent wet-sand shader.
    /// On the Cenote scene inside the waterfall box, R carries the live falling-water flow
    /// (`0 = no water .. 1 = strongest stream`, alpha 255) for the procedural cascade shader.
    pub fn pack_flow_rgba(&self, out: &mut [u8]) {
        let n = self.view_w * self.view_h;
        if out.len() < n * 4 {
            return;
        }
        if self.scene_kind == WaterSceneKind::Cenote {
            let cx = WATERFALL_X;
            let top = WATERFALL_TOP_Y - 1.0;
            let bot = WATERFALL_BOT_Y + 2.0;
            let hw = WATERFALL_HALF_W + 2.0;
            for y in 0..self.view_h {
                let fy = y as f32 + 0.5;
                for x in 0..self.view_w {
                    let off = (y * self.view_w + x) * 4;
                    let fx = x as f32 + 0.5;
                    if (fx - cx).abs() <= hw && fy >= top && fy <= bot {
                        let flow = self.wf_flow[y * self.view_w + x].clamp(0.0, 1.0);
                        out[off] = (flow * 255.0).round() as u8;
                        out[off + 1] = 0;
                        out[off + 2] = 0;
                        out[off + 3] = 255;
                    } else {
                        out[off] = 0;
                        out[off + 1] = 0;
                        out[off + 2] = 0;
                        out[off + 3] = 0;
                    }
                }
            }
            return;
        }
        if self.scene_kind == WaterSceneKind::Swamp {
            // Swamp has no current field: `flow_tex` carries the baked duckweed/algae surface map.
            for i in 0..n {
                let off = i * 4;
                out[off..off + 4].copy_from_slice(&self.view_swamp_veg[i]);
            }
            return;
        }
        let has_flow = matches!(self.scene_kind, WaterSceneKind::River | WaterSceneKind::Beach);
        for i in 0..n {
            let off = i * 4;
            if self.view_solid[i] || !has_flow {
                out[off] = 128;
                out[off + 1] = 128;
                out[off + 2] = 0;
                out[off + 3] = if self.scene_kind == WaterSceneKind::Beach
                    && matches!(self.view_kinds[i], TileKind::WetSand | TileKind::DrySand)
                {
                    (self.view_wetness[i].clamp(0.0, 1.0) * 255.0).round() as u8
                } else {
                    0
                };
                continue;
            }
            out[off] = ((0.5 + self.view_flow_x[i].clamp(-1.0, 1.0) * 0.5) * 255.0).round() as u8;
            out[off + 1] =
                ((0.5 + self.view_flow_y[i].clamp(-1.0, 1.0) * 0.5) * 255.0).round() as u8;
            out[off + 2] = (self.view_flow_speed[i].clamp(0.0, 1.0) * 255.0).round() as u8;
            out[off + 3] = (self.view_obstacle_foam[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    /// Packs baked world-shader inputs `(height_px, gloss, kind_code, canopy_density)` into
    /// `world_tex` (`Rgba8Unorm`). All zero for scenes without world-FX data.
    pub fn pack_world_rgba(&self, out: &mut [u8]) {
        let n = self.view_w * self.view_h;
        if out.len() < n * 4 {
            return;
        }
        for i in 0..n {
            let off = i * 4;
            out[off..off + 4].copy_from_slice(&self.world_rgba[i]);
        }
    }

    /// Packs live wave height, `(dh/dx, dh/dy)`, and splash foam into `sim_tex` (`Rgba8Unorm`).
    pub fn pack_sim_rgba(&self, out: &mut [u8]) {
        let w = self.width;
        let h = self.height;
        if out.len() < w * h * 4 {
            return;
        }
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                let off = idx * 4;
                if self.solid[idx] {
                    out[off] = 128;
                    out[off + 1] = 128;
                    out[off + 2] = 128;
                    out[off + 3] = 0;
                    continue;
                }
                let c = self.curr[idx];
                let sample = |nx: isize, ny: isize| -> f32 {
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        return c;
                    }
                    let ni = ny as usize * w + nx as usize;
                    if self.solid[ni] { c } else { self.curr[ni] }
                };
                let dh_dx = (sample(x as isize + 1, y as isize) - sample(x as isize - 1, y as isize)) * 0.5;
                let dh_dy = (sample(x as isize, y as isize + 1) - sample(x as isize, y as isize - 1)) * 0.5;

                out[off] = ((0.5 + (c / 3.0).clamp(-0.5, 0.5)) * 255.0).round() as u8;
                out[off + 1] = ((0.5 + (dh_dx * 0.45).clamp(-0.5, 0.5)) * 255.0).round() as u8;
                out[off + 2] = ((0.5 + (dh_dy * 0.45).clamp(-0.5, 0.5)) * 255.0).round() as u8;
                out[off + 3] = (self.foam[idx].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
}

// ============================================================================
// BEVY SYSTEMS (All textures strictly ImageFilterMode::Nearest!)
// ============================================================================

fn make_image_nearest(
    width: u32,
    height: u32,
    format: TextureFormat,
    label: &'static str,
) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        format,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some(label.into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    image
}

/// Render-target image for the live equirect sky (linear filtering, horizontal wrap for the
/// equirect seam, clamp vertically). Rendered every frame by `SkyPassPlugin`.
fn make_sky_target_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8UnormSrgb, None);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("sky_equirect_linear".into()),
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Render-target image for the real-time cloud-shadow map (R = soft shadow coverage 0..1).
fn make_cloud_shadow_target_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8Unorm, None);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("cloud_shadow_linear".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Render-target image for the real-time world shadow mask (R = hard shadow coverage,
/// G = contact closeness 1 at ground contact .. 0 at tall crown/peak tips). Linear-filtered
/// so the world shader's contact-hardening Gaussian composite reads smooth penumbrae.
fn make_world_shadow_target_image(width: u32, height: u32) -> Image {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8Unorm, None);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("world_shadow_mask_linear".into()),
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// Legacy 6-cell pixel-cloud atlas, embedded at compile time from
/// `assets/clouds/cloud_atlas.png` (retained for compatibility; the live sky now renders
/// procedural cumulus banks in `sky_pass.wesl`).
fn make_cloud_atlas_image() -> Image {
    const CLOUD_ATLAS_PNG: &[u8] = include_bytes!("../assets/clouds/cloud_atlas.png");
    let decoded = image::load_from_memory_with_format(CLOUD_ATLAS_PNG, image::ImageFormat::Png)
        .expect("assets/clouds/cloud_atlas.png must be a valid PNG");
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut img = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        label: Some("cloud_atlas_nearest".into()),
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

fn setup_water_scene(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WaterPixelMaterial>>,
    cfg: Res<WaterConfig>,
    scale_state: Res<WaterScaleState>,
    startup: Res<StartupScene>,
) {
    let vw = VIEW_WIDTH as u32;
    let vh = VIEW_HEIGHT as u32;
    let sw = SIM_WIDTH as u32;
    let sh = SIM_HEIGHT as u32;

    let scene_img = make_image_nearest(vw, vh, TextureFormat::Rgba8UnormSrgb, "water_scene_nearest");
    let meta_img = make_image_nearest(vw, vh, TextureFormat::Rgba8Unorm, "water_meta_nearest");
    let sim_img = make_image_nearest(sw, sh, TextureFormat::Rgba8Unorm, "water_sim_nearest");
    let flow_img = make_image_nearest(vw, vh, TextureFormat::Rgba8Unorm, "water_flow_nearest");
    let world_img = make_image_nearest(vw, vh, TextureFormat::Rgba8Unorm, "water_world_fx_nearest");

    let scene_handle = images.add(scene_img);
    let meta_handle = images.add(meta_img);
    let sim_handle = images.add(sim_img);
    let flow_handle = images.add(flow_img);
    let world_handle = images.add(world_img);
    let sky_tex_handle = images.add(make_sky_target_image(SKY_TEX_WIDTH, SKY_TEX_HEIGHT));
    let cloud_shadow_tex_handle = images.add(make_cloud_shadow_target_image(vw, vh));
    let world_shadow_mask_tex_handle = images.add(make_world_shadow_target_image(vw, vh));
    let cloud_tex_handle = images.add(make_cloud_atlas_image());

    let initial_scene = startup.0;
    let scene_mode = initial_scene.shader_mode();

    let cenote_bounds = match initial_scene {
        WaterSceneKind::Beach => Vec4::new(
            BEACH_TIDE_POOL_CX,
            BEACH_TIDE_POOL_CY,
            BEACH_TIDE_POOL_RX,
            BEACH_TIDE_POOL_RY,
        ),
        WaterSceneKind::Pond => Vec4::new(POND_CX, POND_CY, POND_RX, POND_RY),
        WaterSceneKind::Swamp => Vec4::new(SWAMP_CX, SWAMP_CY, SWAMP_RX, SWAMP_RY),
        _ => Vec4::new(CENOTE_CX, CENOTE_CY, CENOTE_RX, CENOTE_RY),
    };

    let material_handle = materials.add(WaterPixelMaterial {
        uniforms: WaterUniforms {
            time_and_params: Vec4::new(
                0.0,
                cfg.perspective_y_scale,
                cfg.wave_slope_light_strength,
                if cfg.caustics_enabled {
                    cfg.caustics_strength
                } else {
                    0.0
                },
            ),
            visual_params: Vec4::new(
                cfg.shore_foam_depth,
                cfg.crest_foam_threshold,
                cfg.sparkle_threshold,
                if cfg.bayer_dither_enabled { 1.0 } else { 0.0 },
            ),
            ambient_and_grid: Vec4::new(
                cfg.ambient_swell_amplitude,
                if cfg.ambient_enabled { 1.0 } else { 0.0 },
                VIEW_WIDTH as f32,
                VIEW_HEIGHT as f32,
            ),
            cenote_bounds,
            waterfall: Vec4::new(WATERFALL_X, WATERFALL_TOP_Y, WATERFALL_BOT_Y, WATERFALL_HALF_W),
            char_info: Vec4::ZERO,
            char_anim: Vec4::ZERO,
            sun_info: Vec4::new(0.0, 1.0, 0.0, 1.0),
            flow_params: Vec4::new(
                scene_mode,
                32.0,
                0.85,
                (default_flora_seed(initial_scene) & 0x3FF) as f32,
            ),
            sky_params: sky_params_for_scene(initial_scene),
            sky_rot: Vec4::new(
                1.0,
                0.0,
                if matches!(initial_scene, WaterSceneKind::Pond | WaterSceneKind::Swamp) {
                    1.0
                } else {
                    0.0
                },
                0.0,
            ),
            sky_mood: Vec4::new(1.0, 0.0, 0.0, 0.53),
            sky_wind: Vec4::new(7.0, 2.5, 0.0, 0.0),
            world_origin: Vec4::ZERO,
        },
        scene_tex: scene_handle.clone(),
        meta_tex: meta_handle.clone(),
        sim_tex: sim_handle.clone(),
        flow_tex: flow_handle.clone(),
        sky_tex: sky_tex_handle.clone(),
        cloud_tex: cloud_tex_handle.clone(),
        blend: false,
    });

    let mut sim = WaterSim::new_with_scene(
        initial_scene,
        VIEW_WIDTH,
        VIEW_HEIGHT,
        SIM_WIDTH,
        SIM_HEIGHT,
        scene_handle.clone(),
        meta_handle.clone(),
        sim_handle.clone(),
        flow_handle.clone(),
        material_handle.clone(),
    );
    sim.world_tex = world_handle.clone();
    sim.sky_tex = sky_tex_handle;
    sim.cloud_shadow_tex = cloud_shadow_tex_handle;
    sim.world_shadow_mask_tex = world_shadow_mask_tex_handle;
    sim.cloud_tex = cloud_tex_handle;

    if let Some(mut img) = images.get_mut(&scene_handle)
        && let Some(data) = img.data.as_mut()
    {
        for (i, rgba) in sim.terrain_rgba.iter().enumerate() {
            data[i * 4..i * 4 + 4].copy_from_slice(rgba);
        }
    }
    if let Some(mut img) = images.get_mut(&meta_handle)
        && let Some(data) = img.data.as_mut()
    {
        sim.pack_meta_rgba(data);
    }
    if let Some(mut img) = images.get_mut(&flow_handle)
        && let Some(data) = img.data.as_mut()
    {
        sim.pack_flow_rgba(data);
    }
    if let Some(mut img) = images.get_mut(&world_handle)
        && let Some(data) = img.data.as_mut()
    {
        sim.pack_world_rgba(data);
    }

    match initial_scene {
        WaterSceneKind::Cenote => {
            sim.inject_disturbance_view(WATERFALL_X, WATERFALL_BOT_Y + 10.0, 4.4, -2.0);
            sim.inject_disturbance_view(256.0, 158.0, 3.8, -1.6);
        }
        WaterSceneKind::River => {
            for &(bx, by, brx, _) in &RIVER_STREAM_BOULDERS {
                sim.inject_disturbance_view(bx - brx - 2.0, by, 3.2, -1.2);
            }
        }
        WaterSceneKind::Beach => {
            for &(bx, by, _, bry) in &BEACH_SURF_BOULDERS {
                sim.inject_disturbance_view(bx, by + bry + 2.5, 4.2, -1.5);
            }
            sim.inject_disturbance_view(200.0, 188.0, 7.0, -1.2);
        }
        WaterSceneKind::Pond => {
            sim.inject_disturbance_view(POND_CX - 26.0, POND_CY + 6.0, 4.6, -1.35);
            sim.inject_disturbance_view(POND_CX + 34.0, POND_CY - 8.0, 3.6, -1.0);
        }
        WaterSceneKind::Swamp => {
            sim.inject_disturbance_view(SWAMP_CX - 42.0, SWAMP_CY + 8.0, 4.2, -1.05);
            sim.inject_disturbance_view(SWAMP_CX + 58.0, SWAMP_CY - 4.0, 3.8, -0.95);
        }
        WaterSceneKind::Ocean => {
            sim.ocean_swell_timer = 0.2;
            sim.ocean_swell_seq = 0;
            sim.inject_ocean_swell(44.0, 40.0, OCEAN_SWELL_AMPLITUDE, 1);
            sim.inject_ocean_swell(118.0, 46.0, OCEAN_SWELL_AMPLITUDE * 0.8, 2);
        }
    }

    commands.insert_resource(sim);
    commands.spawn((Camera2d, Msaa::Off));

    let mesh_handle = meshes.add(Rectangle::new(VIEW_WIDTH as f32, VIEW_HEIGHT as f32));
    commands.spawn((
        WaterCanvasSprite,
        Mesh2d(mesh_handle),
        MeshMaterial2d(material_handle),
        Transform::from_scale(Vec3::splat(scale_state.active_scale as f32)),
    ));
}

fn emit_ambient_and_waterfall_ripples(
    time: Res<Time<Fixed>>,
    cfg: Res<WaterConfig>,
    mut sim: ResMut<WaterSim>,
    mut particle_q: Option<ResMut<WaterParticleQueue>>,
) {
    let dt = time.delta_secs();
    sim.elapsed += dt;

    match sim.scene_kind {
        WaterSceneKind::Cenote => {
            // Rolling plunge churn: small impact dabs walk across the whole landing line
            // at ~9.5 Hz, with occasional heavier gulps that throw concentric rings down
            // the pool. The live foam apron keeps PDE whitewater boiling at the foot.
            sim.waterfall_timer -= dt;
            if sim.waterfall_timer <= 0.0 {
                sim.waterfall_timer = 0.105;
                let a = sim.next_rand_f32();
                let b = sim.next_rand_f32();
                let rx = WATERFALL_X + (a - 0.5) * WATERFALL_HALF_W * 1.85;
                let ry = WATERFALL_BOT_Y + 3.4 + b * 2.8;
                sim.inject_disturbance_view(rx, ry, 2.3 + b * 0.9, -(0.62 + a * 0.45));
                if sim.next_rand_f32() < 0.17 {
                    let gx = WATERFALL_X + (sim.next_rand_f32() - 0.5) * 12.0;
                    sim.inject_disturbance_view(gx, WATERFALL_BOT_Y + 5.0, 4.5, -1.5);
                }
            }
            sim.seed_waterfall_foam();
        }
        WaterSceneKind::River => {
            // Subtle standing wave disturbances ahead of rapids boulders & along the chute
            sim.river_ripple_timer -= dt;
            if sim.river_ripple_timer <= 0.0 {
                sim.river_ripple_timer = 0.15;
                let bi = (sim.next_rand_f32() * RIVER_STREAM_BOULDERS.len() as f32) as usize
                    % RIVER_STREAM_BOULDERS.len();
                let (bx, by, brx, bry) = RIVER_STREAM_BOULDERS[bi];
                let oy = (sim.next_rand_f32() - 0.5) * bry * 1.4;
                sim.inject_disturbance_view(bx - brx - 1.5, by + oy, 2.6, -0.72);

                // Extra live ripple inside the fast narrows chute (x ≈ 255..345)
                let cx = 250.0 + sim.next_rand_f32() * 90.0;
                let cy = river_center_y(cx) + (sim.next_rand_f32() - 0.5) * 44.0;
                sim.inject_disturbance_view(cx, cy, 2.3, -0.36);
            }
        }
        WaterSceneKind::Beach => {
            // 1. Synchronized dramatic wave-to-boulder smashes (locked 1:1 to shader crash visuals)
            let elapsed = sim.elapsed;
            for (i, &(bx, by, brx, bry)) in BEACH_SURF_BOULDERS.iter().enumerate() {
                let u = beach_boulder_smash_u(i, elapsed);
                let prev = sim.beach_smash_prev[i];
                sim.beach_smash_prev[i] = u;
                if u < prev {
                    // Wave just slammed this boulder's seaward face!
                    let strength = 0.88 + 0.28 * (brx / 16.0);
                    let impact_y = by + bry + 1.5;
                    sim.inject_disturbance_view(bx, impact_y, 4.6, -1.65 * strength);
                    sim.inject_disturbance_view(bx - brx * 0.55, by + bry * 0.65, 3.2, -1.15 * strength);
                    sim.inject_disturbance_view(bx + brx * 0.55, by + bry * 0.65, 3.2, -1.15 * strength);
                    if let Some(q) = particle_q.as_deref_mut() {
                        q.rock_smashes.push(RockSmashEvent {
                            bx,
                            by,
                            brx,
                            bry,
                            strength,
                        });
                    }
                }
            }

            // 2. Incoming wave trains (sets of three) through the live wave PDE.
            sim.advance_beach_surf_clock(dt);
        }
        WaterSceneKind::Pond => {
            // Still pond: no waterfall or surf clock — subtle life comes from the
            // ambient drop pass below plus fish, footsteps and pointer ripples.
        }
        WaterSceneKind::Swamp => {
            // Stagnant mire: no waterfall, rain or surf clock — slow thick swells come from
            // the sparse ambient upwellings below plus bog bubbles, fish, footsteps and clicks.
        }
        WaterSceneKind::Ocean => {
            // Open ocean: broad ground swells roll up the frame on the swell clock.
            sim.advance_ocean_swell_clock(dt);
        }
    }

    if !cfg.ambient_enabled {
        return;
    }

    sim.ambient_timer -= dt;
    if sim.ambient_timer <= 0.0 {
        sim.ambient_timer = cfg.ambient_interval_secs.max(0.18);
        match sim.scene_kind {
            WaterSceneKind::Cenote => {
                for _ in 0..10 {
                    let rx = 60.0 + sim.next_rand_f32() * 140.0;
                    let ry = 35.0 + sim.next_rand_f32() * 88.0;
                    let idx = sim.idx(rx as usize, ry as usize);
                    if !sim.solid[idx] && sim.depth[idx] > 0.16 {
                        let jitter = 0.72 + 0.5 * sim.next_rand_f32();
                        sim.inject_disturbance(
                            rx,
                            ry,
                            AMBIENT_DROP_RADIUS,
                            AMBIENT_DROP_STRENGTH * jitter,
                        );
                        break;
                    }
                }
            }
            WaterSceneKind::River => {
                // No random ambient drops: the current stays clean; waves come from the
                // boulder/chute ripples, splashes, wakes and pointer drags.
            }
            WaterSceneKind::Beach => {
                // No random ambient drops: the surf is driven by the incoming wave trains,
                // boulder smashes, splashes and wakes, which keeps the open sea clean.
            }
            WaterSceneKind::Pond => {
                for _ in 0..12 {
                    let ang = sim.next_rand_f32() * std::f32::consts::TAU;
                    let rad = sim.next_rand_f32().sqrt() * 0.80;
                    let vx = POND_CX + ang.cos() * POND_RX * rad;
                    let vy = POND_CY + ang.sin() * POND_RY * rad;
                    let (sx, sy) = sim.view_to_sim(vx, vy);
                    let ix = sx.round() as i32;
                    let iy = sy.round() as i32;
                    if ix >= 0
                        && iy >= 0
                        && (ix as usize) < sim.width
                        && (iy as usize) < sim.height
                    {
                        let idx = sim.idx(ix as usize, iy as usize);
                        if !sim.solid[idx] && sim.depth[idx] > 0.16 {
                            let jitter = 0.62 + 0.55 * sim.next_rand_f32();
                            sim.inject_disturbance(
                                sx,
                                sy,
                                AMBIENT_DROP_RADIUS * 0.92,
                                AMBIENT_DROP_STRENGTH * 0.80 * jitter,
                            );
                            break;
                        }
                    }
                }
            }
            WaterSceneKind::Swamp => {
                // Sparse bog-gas upwellings inside the peat basin: low, slow rings only.
                for _ in 0..12 {
                    let ang = sim.next_rand_f32() * std::f32::consts::TAU;
                    let rad = sim.next_rand_f32().sqrt() * 0.86;
                    let vx = SWAMP_CX + ang.cos() * SWAMP_RX * rad;
                    let vy = SWAMP_CY + ang.sin() * SWAMP_RY * rad;
                    let (sx, sy) = sim.view_to_sim(vx, vy);
                    let ix = sx.round() as i32;
                    let iy = sy.round() as i32;
                    if ix >= 0
                        && iy >= 0
                        && (ix as usize) < sim.width
                        && (iy as usize) < sim.height
                    {
                        let idx = sim.idx(ix as usize, iy as usize);
                        if !sim.solid[idx] && sim.depth[idx] > 0.18 {
                            let jitter = 0.45 + 0.50 * sim.next_rand_f32();
                            sim.inject_disturbance(
                                sx,
                                sy,
                                AMBIENT_DROP_RADIUS * 0.90,
                                AMBIENT_DROP_STRENGTH * 0.62 * jitter,
                            );
                            break;
                        }
                    }
                }
            }
            WaterSceneKind::Ocean => {
                // Sparse wind/life dimples: one small soft ring anywhere over open water.
                let vx = 40.0 + sim.next_rand_f32() * (VIEW_WIDTH as f32 - 80.0);
                let vy = 48.0 + sim.next_rand_f32() * 168.0;
                sim.inject_disturbance_view(vx, vy, 2.0, -0.36);
            }
        }
    }
}

fn step_water_physics(cfg: Res<WaterConfig>, mut sim: ResMut<WaterSim>) {
    for _ in 0..SIM_SUBSTEPS {
        sim.step_physics_substep(&cfg);
    }
    // Soak/dry the beach sand once per fixed tick (the wetness field runs on real seconds).
    sim.advance_beach_wetness(1.0 / SIM_FIXED_HZ as f32);
    // Advect the Cenote waterfall's falling-water flow field once per fixed tick.
    sim.advance_waterfall_flow(1.0 / SIM_FIXED_HZ as f32);
}

fn handle_water_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut cfg: ResMut<WaterConfig>,
    mut sim: ResMut<WaterSim>,
    mut scale_state: ResMut<WaterScaleState>,
    mut images: ResMut<Assets<Image>>,
    mut window_q: Query<&mut Window, With<PrimaryWindow>>,
) {
    let mut requested_scene: Option<WaterSceneKind> = None;
    if keys.just_pressed(KeyCode::Digit1) {
        requested_scene = Some(WaterSceneKind::Cenote);
    } else if keys.just_pressed(KeyCode::Digit2) {
        requested_scene = Some(WaterSceneKind::River);
    } else if keys.just_pressed(KeyCode::Digit3) {
        requested_scene = Some(WaterSceneKind::Beach);
    } else if keys.just_pressed(KeyCode::Digit4) {
        requested_scene = Some(WaterSceneKind::Pond);
    } else if keys.just_pressed(KeyCode::Digit5) {
        requested_scene = Some(WaterSceneKind::Swamp);
    } else if keys.just_pressed(KeyCode::Digit6) {
        requested_scene = Some(WaterSceneKind::Ocean);
    } else if keys.just_pressed(KeyCode::Tab) {
        requested_scene = Some(sim.scene_kind.toggled());
    }
    if let Some(next_scene) = requested_scene {
        sim.switch_scene(next_scene, &mut images);
        if let Ok(mut window) = window_q.single_mut() {
            window.title = next_scene.window_title().into();
        }
    }

    if keys.just_pressed(KeyCode::KeyT) {
        cfg.ambient_enabled = !cfg.ambient_enabled;
    }
    if keys.just_pressed(KeyCode::KeyC) {
        cfg.caustics_enabled = !cfg.caustics_enabled;
    }
    if keys.just_pressed(KeyCode::KeyB) {
        cfg.bayer_dither_enabled = !cfg.bayer_dither_enabled;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        sim.reset_waves();
    }
    if keys.just_pressed(KeyCode::Equal) || keys.just_pressed(KeyCode::NumpadAdd) {
        let next = scale_state.active_scale.saturating_add(1).min(8);
        scale_state.manual_scale = Some(next);
    }
    if keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::NumpadSubtract) {
        let next = scale_state.active_scale.saturating_sub(1).max(1);
        scale_state.manual_scale = Some(next);
    }
    if keys.just_pressed(KeyCode::Digit0) {
        scale_state.manual_scale = None;
    }
}

fn update_integer_pixel_scale(
    window_q: Query<&Window, With<PrimaryWindow>>,
    cfg: Res<WaterConfig>,
    mut scale_state: ResMut<WaterScaleState>,
    mut sprite_q: Query<
        &mut Transform,
        Or<(With<WaterCanvasSprite>, With<WorldFxCanvas>, With<NightTintCanvas>)>,
    >,
) {
    let Ok(window) = window_q.single() else { return };

    let phys_w = window.physical_width().max(1);
    let phys_h = window.physical_height().max(1);
    let scale_factor = window.scale_factor().max(0.5);

    let max_fit_int = (phys_w / VIEW_WIDTH as u32)
        .min(phys_h / VIEW_HEIGHT as u32)
        .max(1);

    let chosen_phys_scale = if cfg.lock_integer_scaling {
        match scale_state.manual_scale {
            Some(manual) => manual.min(max_fit_int).max(1),
            None => max_fit_int,
        }
    } else {
        scale_state.manual_scale.unwrap_or(max_fit_int).max(1)
    };

    scale_state.active_scale = chosen_phys_scale;
    // Scale the water canvas and the world-FX overlay canvas together (children of the water
    // canvas — fish, particles, player — inherit the same integer pixel scale).
    let scale = Vec3::splat(chosen_phys_scale as f32 / scale_factor);
    for mut canvas_tf in &mut sprite_q {
        canvas_tf.scale = scale;
    }
}

fn handle_pointer_water_input(
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    // Only the main world camera feeds pointer coordinates; the two offscreen sky-pass cameras
    // (SkyPassCamera) must be excluded or `single()` would fail and pointers would go dead.
    camera_q: Query<(&Camera, &GlobalTransform), (With<Camera2d>, Without<SkyPassCamera>)>,
    sprite_q: Query<&Transform, With<WaterCanvasSprite>>,
    mut sim: ResMut<WaterSim>,
    mut particle_q: ResMut<WaterParticleQueue>,
    mut startle_q: ResMut<FishStartleQueue>,
) {
    let Ok(window) = window_q.single() else { return };
    let Ok((camera, camera_tf)) = camera_q.single() else { return };
    let Ok(sprite_tf) = sprite_q.single() else { return };

    let scale = sprite_tf.scale.x.max(0.01);
    let vw = sim.view_w as f32;
    let vh = sim.view_h as f32;

    let screen_to_view = |screen_pos: Vec2| -> Option<(f32, f32)> {
        let world_pos = camera.viewport_to_world_2d(camera_tf, screen_pos).ok()?;
        let lx = (world_pos.x - sprite_tf.translation.x) / scale;
        let ly = (world_pos.y - sprite_tf.translation.y) / scale;
        let vx = lx + vw * 0.5;
        let vy = vh * 0.5 - ly;
        if vx >= 0.0 && vy >= 0.0 && vx < vw && vy < vh {
            Some((vx, vy))
        } else {
            None
        }
    };

    if let Some(cursor_pos) = window.cursor_position() {
        if let Some((vx, vy)) = screen_to_view(cursor_pos) {
            let (sx, sy) = sim.view_to_sim(vx, vy);
            let gx = sx.round() as i32;
            let gy = sy.round() as i32;

            if mouse_buttons.just_pressed(MouseButton::Left) {
                if sim.inject_disturbance(sx, sy, CLICK_SPLASH_RADIUS, CLICK_SPLASH_STRENGTH) {
                    particle_q.bursts.push(SplashBurstEvent {
                        view_x: vx,
                        view_y: vy,
                        count: 10,
                        speed: 48.0,
                        ring_scale: 1.0,
                    });
                    startle_q.events.push((vx, vy, 58.0));
                }
                sim.prev_cursor_sim = Some((gx, gy));
            } else if mouse_buttons.pressed(MouseButton::Left) {
                if let Some((px, py)) = sim.prev_cursor_sim {
                    if px != gx || py != gy {
                        sim.inject_wake_segment(
                            px,
                            py,
                            gx,
                            gy,
                            DRAG_WAKE_RADIUS,
                            DRAG_WAKE_STRENGTH,
                        );
                        startle_q.events.push((vx, vy, 40.0));
                    }
                }
                sim.prev_cursor_sim = Some((gx, gy));
            } else {
                sim.prev_cursor_sim = None;
            }

            if mouse_buttons.just_pressed(MouseButton::Right)
                && sim.inject_disturbance(sx, sy, HEAVY_SPLASH_RADIUS, HEAVY_SPLASH_STRENGTH)
            {
                particle_q.bursts.push(SplashBurstEvent {
                    view_x: vx,
                    view_y: vy,
                    count: 18,
                    speed: 68.0,
                    ring_scale: 1.5,
                });
                startle_q.events.push((vx, vy, 86.0));
            }
        } else {
            sim.prev_cursor_sim = None;
        }
    }

    for touch in touches.iter_just_pressed() {
        if let Some((vx, vy)) = screen_to_view(touch.position()) {
            let (sx, sy) = sim.view_to_sim(vx, vy);
            if sim.inject_disturbance(sx, sy, CLICK_SPLASH_RADIUS, CLICK_SPLASH_STRENGTH) {
                particle_q.bursts.push(SplashBurstEvent {
                    view_x: vx,
                    view_y: vy,
                    count: 10,
                    speed: 48.0,
                    ring_scale: 1.0,
                });
            }
        }
    }
    for touch in touches.iter() {
        if touches.just_pressed(touch.id()) {
            continue;
        }
        if let (Some((vx, vy)), Some((pvx, pvy))) = (
            screen_to_view(touch.position()),
            screen_to_view(touch.previous_position()),
        ) {
            let (sx, sy) = sim.view_to_sim(vx, vy);
            let (psx, psy) = sim.view_to_sim(pvx, pvy);
            sim.inject_wake_segment(
                psx.round() as i32,
                psy.round() as i32,
                sx.round() as i32,
                sy.round() as i32,
                DRAG_WAKE_RADIUS,
                DRAG_WAKE_STRENGTH,
            );
        }
    }
}

fn sync_water_shader_and_textures(
    cfg: Res<WaterConfig>,
    mut sim: ResMut<WaterSim>,
    char_refl: Res<CharReflectionUniform>,
    sky_state: Option<Res<SkyState>>,
    world_fx: Option<Res<WorldFxConfig>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WaterPixelMaterial>>,
) {
    if let Some(mut sim_img) = images.get_mut(&sim.sim_tex)
        && let Some(data) = sim_img.data.as_mut()
    {
        sim.pack_sim_rgba(data);
    }
    if (sim.beach_wet_dirty || sim.wf_dirty)
        && let Some(mut flow_img) = images.get_mut(&sim.flow_tex)
        && let Some(data) = flow_img.data.as_mut()
    {
        sim.pack_flow_rgba(data);
        sim.beach_wet_dirty = false;
        sim.wf_dirty = false;
    }

    if let Some(mut mat) = materials.get_mut(&sim.material_handle) {
        mat.uniforms.time_and_params = Vec4::new(
            sim.elapsed,
            cfg.perspective_y_scale,
            cfg.wave_slope_light_strength,
            if cfg.caustics_enabled {
                cfg.caustics_strength
            } else {
                0.0
            },
        );
        mat.uniforms.visual_params = Vec4::new(
            cfg.shore_foam_depth,
            cfg.crest_foam_threshold,
            cfg.sparkle_threshold,
            if cfg.bayer_dither_enabled { 1.0 } else { 0.0 },
        );
        mat.uniforms.ambient_and_grid = Vec4::new(
            cfg.ambient_swell_amplitude,
            if cfg.ambient_enabled { 1.0 } else { 0.0 },
            VIEW_WIDTH as f32,
            VIEW_HEIGHT as f32,
        );
        mat.uniforms.cenote_bounds = match sim.scene_kind {
            WaterSceneKind::Beach => Vec4::new(
                BEACH_TIDE_POOL_CX,
                BEACH_TIDE_POOL_CY,
                BEACH_TIDE_POOL_RX,
                BEACH_TIDE_POOL_RY,
            ),
            WaterSceneKind::Pond => Vec4::new(POND_CX, POND_CY, POND_RX, POND_RY),
            WaterSceneKind::Swamp => Vec4::new(SWAMP_CX, SWAMP_CY, SWAMP_RX, SWAMP_RY),
            _ => Vec4::new(CENOTE_CX, CENOTE_CY, CENOTE_RX, CENOTE_RY),
        };
        mat.uniforms.waterfall = Vec4::new(WATERFALL_X, WATERFALL_TOP_Y, WATERFALL_BOT_Y, WATERFALL_HALF_W);
        mat.uniforms.char_info = Vec4::new(
            char_refl.view_x,
            char_refl.view_y,
            if char_refl.wading { 1.0 } else { 0.0 },
            char_refl.facing,
        );
        mat.uniforms.char_anim = Vec4::new(
            char_refl.bob_px,
            char_refl.walk_phase,
            char_refl.jump_height,
            char_refl.wade_depth,
        );
        // Live sun direction + visibility for the analytic sun/moon/stars reflection overlay.
        let (sun_dir, sun_vis) = sky_state
            .as_deref()
            .map(|s| (s.sun_dir(), s.sun_visibility()))
            .unwrap_or((Vec3::new(0.0, 1.0, 0.0), 1.0));
        mat.uniforms.sun_info = Vec4::new(sun_dir.x, sun_dir.y, sun_dir.z, sun_vis);
        let (mood, wind) = match sky_state.as_deref() {
            Some(s) => (
                Vec4::new(s.day_factor(), s.twilight_factor(), s.night_factor(), s.cloud_coverage),
                Vec4::new(s.cloud_wind.x, s.cloud_wind.y, sim.elapsed, s.moon_visibility()),
            ),
            None => (
                Vec4::new(1.0, 0.0, 0.0, 0.53),
                Vec4::new(7.0, 2.5, sim.elapsed, 0.0),
            ),
        };
        mat.uniforms.sky_mood = mood;
        mat.uniforms.sky_wind = wind;
        mat.uniforms.flow_params = Vec4::new(
            sim.scene_kind.shader_mode(),
            if sim.scene_kind == WaterSceneKind::Beach {
                26.0
            } else {
                32.0
            },
            if sim.scene_kind == WaterSceneKind::Beach {
                0.72
            } else {
                0.85
            },
            (sim.flora_seed & 0x3FF) as f32,
        );
        mat.uniforms.sky_params = sky_params_for_scene(sim.scene_kind);
        // The dynamic sky texture is rendered in world space (sun/moon/stars/clouds at their
        // real azimuths), so sky lookups need no extra rotation: xy stays identity. z = world-FX
        // overlay active: every scene's baked static water shadow flag is ignored while the
        // dynamic world shader is drawing shadows (FX toggled off restores the baked look).
        let world_fx_on = world_fx.is_some_and(|fx| fx.enabled);
        mat.uniforms.sky_rot = Vec4::new(1.0, 0.0, if world_fx_on { 1.0 } else { 0.0 }, 0.0);
        mat.sky_tex = sim.sky_tex.clone();
        mat.cloud_tex = sim.cloud_tex.clone();
    }
}

// ============================================================================
// HEADLESS UNIT & ECS TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn test_sim(w: usize, h: usize) -> WaterSim {
        WaterSim::new(
            w * 2,
            h * 2,
            w,
            h,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn disturbance_propagates_to_neighbors() {
        let mut sim = test_sim(64, 64);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        let cfg = WaterConfig::default();
        assert!(sim.inject_disturbance(32.0, 32.0, 2.5, -2.0));

        let ring_idx = sim.idx(37, 32);
        assert_eq!(sim.curr[ring_idx], 0.0);

        for _ in 0..16 {
            sim.step_physics_substep(&cfg);
        }

        assert!(
            sim.curr[ring_idx].abs() > 0.02,
            "expected wave to propagate to (37, 32), got {}",
            sim.curr[ring_idx]
        );
    }

    #[test]
    fn shoreline_reflects_wave_energy() {
        let mut sim = test_sim(48, 48);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        for y in 0..48 {
            for x in 28..48 {
                let idx = sim.idx(x, y);
                sim.solid[idx] = true;
            }
        }

        let cfg = WaterConfig {
            damping: 0.996,
            boundary_reflectivity: 1.0,
            ..default()
        };

        sim.inject_disturbance(23.0, 24.0, 2.2, -3.0);

        let wall_adj = sim.idx(27, 24);
        let mut max_at_wall = 0.0_f32;
        for _ in 0..30 {
            sim.step_physics_substep(&cfg);
            max_at_wall = max_at_wall.max(sim.curr[wall_adj].abs());
        }

        assert!(
            max_at_wall > 0.12,
            "expected wave to reach & reflect at solid shoreline (max_at_wall = {max_at_wall})"
        );
        assert_eq!(sim.curr[sim.idx(28, 24)], 0.0);
    }

    #[test]
    fn damping_decays_wave_energy_over_time() {
        let mut sim = test_sim(48, 48);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        let cfg = WaterConfig {
            damping: 0.97,
            ..default()
        };
        sim.inject_disturbance(24.0, 24.0, 3.0, -3.0);
        let initial_energy = sim.total_wave_energy();

        for _ in 0..160 {
            sim.step_physics_substep(&cfg);
        }

        let final_energy = sim.total_wave_energy();
        assert!(
            final_energy < initial_energy * 0.25,
            "expected damping to decay energy: initial={initial_energy}, final={final_energy}"
        );
    }

    #[test]
    fn headless_fixed_update_steps_simulation() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(20)))
            .insert_resource(Time::<Fixed>::from_hz(SIM_FIXED_HZ))
            .init_resource::<WaterConfig>()
            .insert_resource(test_sim(64, 64))
            .add_systems(
                FixedUpdate,
                (emit_ambient_and_waterfall_ripples, step_water_physics).chain(),
            );

        {
            let mut sim = app.world_mut().resource_mut::<WaterSim>();
            sim.solid.fill(false);
            sim.depth.fill(1.0);
            sim.reset_waves();
            sim.inject_disturbance(32.0, 44.0, 3.0, -2.5);
        }

        for _ in 0..8 {
            app.update();
        }

        let sim = app.world().resource::<WaterSim>();
        assert!(sim.elapsed > 0.10, "expected simulation time to advance");
        assert!(
            sim.curr[sim.idx(37, 44)].abs() > 0.005,
            "expected FixedUpdate to propagate disturbance"
        );
    }

    #[test]
    fn wake_segment_creates_continuous_disturbance() {
        let mut sim = test_sim(64, 64);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        sim.inject_wake_segment(12, 32, 40, 32, DRAG_WAKE_RADIUS, DRAG_WAKE_STRENGTH);
        for x in 12..=40 {
            let idx = sim.idx(x, 32);
            assert!(
                sim.curr[idx] < -0.05,
                "expected continuous wake at x={x}, got {}",
                sim.curr[idx]
            );
        }
    }

    #[test]
    fn elliptical_3_4_wave_propagation_foreshortens_y() {
        let mut sim = test_sim(64, 64);
        sim.solid.fill(false);
        sim.depth.fill(1.0);
        sim.reset_waves();

        let cfg = WaterConfig::default();
        assert!(sim.inject_disturbance(32.0, 32.0, 2.5, -2.5));

        for _ in 0..14 {
            sim.step_physics_substep(&cfg);
        }

        let horiz = sim.curr[sim.idx(40, 32)].abs();
        let vert = sim.curr[sim.idx(32, 40)].abs();
        assert!(
            horiz > vert + 0.02,
            "expected 3/4 elliptical propagation (horiz={horiz}, vert={vert})"
        );
    }

    #[test]
    fn cenote_lagoon_walkability_and_depth_tiers() {
        let sim = WaterSim::new(
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        );

        assert!(sim.can_player_stand(PLAYER_START_X, PLAYER_START_Y));
        assert_eq!(sim.wading_depth(PLAYER_START_X, PLAYER_START_Y), 0.0);

        let cenote_d = sim.wading_depth(CENOTE_CX, CENOTE_CY);
        assert!(
            cenote_d >= 0.72,
            "expected deep sapphire cenote heart >= 0.72, got {cenote_d}"
        );
        assert!(!sim.can_player_stand(CENOTE_CX, CENOTE_CY));

        let mut found_wadeable = false;
        for wx in 80..180 {
            let d = sim.wading_depth(wx as f32, 162.0);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(wx as f32, 162.0) {
                found_wadeable = true;
                break;
            }
        }
        assert!(found_wadeable, "expected a walkable shallow sandy ramp into the lagoon");

        assert!(!sim.can_player_stand(WATERFALL_X, WATERFALL_BOT_Y - 10.0));
        assert!(sim.can_player_enter(CENOTE_CX, CENOTE_CY));
        assert!(!sim.can_player_enter(WATERFALL_X, WATERFALL_BOT_Y - 10.0));
    }

    #[test]
    fn cenote_waterfall_plunge_gully_and_live_foam() {
        let mut sim = WaterSim::new(
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        );

        // The falls stay solid down the cliff face, while the pool now meets the foot
        // across the full cascade width (gully carved at rows 59-60).
        let x = WATERFALL_X as usize;
        assert!(sim.view_solid[52 * VIEW_WIDTH + x]);
        assert!(sim.view_solid[58 * VIEW_WIDTH + x]);
        for gx in (WATERFALL_X as usize - 15)..=(WATERFALL_X as usize + 14) {
            assert_eq!(
                sim.view_kinds[59 * VIEW_WIDTH + gx],
                TileKind::Water,
                "plunge gully closed at row 59, x={gx}"
            );
            assert_eq!(
                sim.view_kinds[60 * VIEW_WIDTH + gx],
                TileKind::Water,
                "plunge gully closed at row 60, x={gx}"
            );
        }

        // Seeding the plunge apron puts live foam at the foot and leaves the open pool calm.
        sim.seed_waterfall_foam();
        let (sx, sy) = sim.view_to_sim(WATERFALL_X, WATERFALL_BOT_Y + 3.5);
        let foot = sim.idx(sx.round() as usize, sy.round() as usize);
        assert!(
            sim.foam[foot] > 0.45,
            "expected churning foam at the foot, got {}",
            sim.foam[foot]
        );
        // The froth apron spreads across the full landing width and a few rows into the pool.
        for (vx, vy, what) in [
            (WATERFALL_X - 11.0, WATERFALL_BOT_Y + 5.5, "west froth apron"),
            (WATERFALL_X + 11.0, WATERFALL_BOT_Y + 5.5, "east froth apron"),
            (WATERFALL_X, WATERFALL_BOT_Y + 5.5, "centre froth apron"),
        ] {
            let (px, py) = sim.view_to_sim(vx, vy);
            let idx = sim.idx(px.floor() as usize, py.floor() as usize);
            assert!(!sim.solid[idx], "{what} probe should be open plunge water");
            assert!(
                sim.foam[idx] > 0.12,
                "{what} should hold churned foam, got {}",
                sim.foam[idx]
            );
        }
        let (fx, fy) = sim.view_to_sim(WATERFALL_X, WATERFALL_BOT_Y + 40.0);
        assert_eq!(sim.foam[sim.idx(fx.round() as usize, fy.round() as usize)], 0.0);
    }

    #[test]
    fn cenote_waterfall_flow_field_is_live_and_packed() {
        let mut sim = test_cenote_sim();
        let cx = WATERFALL_X as usize;
        let y0 = WATERFALL_TOP_Y as usize;
        let y1 = WATERFALL_BOT_Y as usize;

        // One second of fixed ticks fills the fall face with live, moving rivulets.
        let mut peak = 0.0_f32;
        for _ in 0..60 {
            sim.elapsed += 1.0 / 60.0;
            sim.advance_waterfall_flow(1.0 / 60.0);
            for y in y0..=y1 {
                for x in (cx - 14)..=(cx + 14) {
                    peak = peak.max(sim.wf_flow[y * VIEW_WIDTH + x]);
                }
            }
        }
        assert!(
            peak > 0.6,
            "expected live rivulets on the fall face, peak={peak}"
        );
        assert!(
            sim.wf_flow[(y0 + 15) * VIEW_WIDTH + cx] > 0.05,
            "expected water running down the centre column, got {}",
            sim.wf_flow[(y0 + 15) * VIEW_WIDTH + cx]
        );
        // The flow field stays inside the carved fall box.
        assert_eq!(sim.wf_flow[y0 * VIEW_WIDTH + 10], 0.0);
        assert_eq!(sim.wf_flow[(y1 - 3) * VIEW_WIDTH + cx + 40], 0.0);

        // Advection: an isolated pulse on the face moves one row down per fixed tick.
        sim.wf_flow.fill(0.0);
        let probe_y = y0 + 8;
        sim.wf_flow[probe_y * VIEW_WIDTH + cx] = 1.0;
        sim.advance_waterfall_flow(1.0 / 60.0);
        let row = (probe_y + 1) * VIEW_WIDTH;
        let passed = [row + cx - 1, row + cx, row + cx + 1]
            .iter()
            .map(|&i| sim.wf_flow[i])
            .fold(0.0_f32, f32::max);
        assert!(
            passed > 0.5,
            "expected the pulse to advect one row down, got {passed}"
        );
        assert!(
            sim.wf_flow[probe_y * VIEW_WIDTH + cx] < 0.25,
            "the advected row should clear behind the pulse, got {}",
            sim.wf_flow[probe_y * VIEW_WIDTH + cx]
        );

        // Packing: the flow lives in flow_tex R (alpha 255) across the waterfall box only.
        sim.wf_flow.fill(0.0);
        let fx = cx;
        let fy = y0 + 10;
        sim.wf_flow[fy * VIEW_WIDTH + fx] = 0.75;
        let mut packed = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_flow_rgba(&mut packed);
        let i = fy * VIEW_WIDTH + fx;
        assert_eq!(
            packed[i * 4 + 3],
            255,
            "waterfall flow cell should carry alpha 255"
        );
        assert!(
            (i32::from(packed[i * 4]) - 191).abs() <= 1,
            "expected 0.75 flow in R, got {}",
            packed[i * 4]
        );
        let far = fy * VIEW_WIDTH + 20;
        assert_eq!(
            &packed[far * 4..far * 4 + 4],
            &[0, 0, 0, 0],
            "flow_tex should stay clear away from the fall"
        );
        // The particle system reads the same live field through the view helper.
        assert!(
            (sim.waterfall_flow_view(fx as f32 + 0.5, fy as f32 + 0.5) - 0.75).abs() < 1e-6,
            "waterfall_flow_view should expose the live flow at the fall"
        );
        assert_eq!(sim.waterfall_flow_view(10.0, 10.0), 0.0);
    }

    fn test_river_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::River,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn river_walkability_depth_and_venturi_speedup() {
        let sim = test_river_sim();

        // Player starts on the dry sandy south-west gravel bar
        assert!(sim.can_player_stand(RIVER_PLAYER_START_X, RIVER_PLAYER_START_Y));
        assert_eq!(
            sim.wading_depth(RIVER_PLAYER_START_X, RIVER_PLAYER_START_Y),
            0.0
        );

        // Shallow wadeable ramp exists walking north into the bend pool
        let mut found_wadeable = false;
        for wy in 150..220 {
            let d = sim.wading_depth(132.0, wy as f32);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(132.0, wy as f32) {
                found_wadeable = true;
                break;
            }
        }
        assert!(found_wadeable, "expected walkable wading ramp into river bend");

        // Mid-stream hero boulder is solid and non-walkable / non-swimmable
        let (bx, by, _, _) = RIVER_STREAM_BOULDERS[3];
        assert!(!sim.can_player_stand(bx, by));
        assert!(!sim.can_player_enter(bx, by));
        // Deep river channel beside the hero boulder is swimmable
        let deep_y = river_center_y(300.0) - 20.0;
        assert!(sim.can_player_enter(300.0, deep_y));

        // Average channel speed in the tight rapids chute beats the wide calm pool
        let (_, _, pool_spd) = sim.sample_flow_view(132.0, river_center_y(132.0));
        let (_, _, chute_spd) = sim.sample_flow_view(300.0, river_center_y(300.0) - 20.0);
        assert!(
            chute_spd > pool_spd,
            "expected Venturi speedup in rapids chute (pool={pool_spd}, chute={chute_spd})"
        );
    }

    #[test]
    fn river_potential_flow_deflects_and_foams_around_hero_boulder() {
        let sim = test_river_sim();
        let (bx, by, brx, bry) = RIVER_STREAM_BOULDERS[3]; // hero boulder (302, 134)

        // Upstream stagnation nose carries strong directional foam cushion
        let up_x = (bx - brx - 2.0).round() as usize;
        let up_y = by.round() as usize;
        let up_idx = sim.vidx(up_x, up_y);
        assert!(
            sim.view_obstacle_foam[up_idx] > 0.30,
            "expected upstream boulder foam cushion > 0.30, got {}",
            sim.view_obstacle_foam[up_idx]
        );

        // Flow immediately northwest & southwest of the boulder nose deflects around it (opposite vy)
        let (_, vy_north, _) = sim.sample_flow_view(bx - brx * 1.15, by - bry * 0.75);
        let (_, vy_south, _) = sim.sample_flow_view(bx - brx * 1.15, by + bry * 0.75);
        assert!(
            vy_north < vy_south - 0.12,
            "expected flow to split north/south around hero boulder (vy_north={vy_north}, vy_south={vy_south})"
        );

        // Leeward shelter immediately downstream slows down compared to flanking rapids lane
        let (_, _, lee_spd) = sim.sample_flow_view(bx + brx + 8.0, by);
        let (_, _, flank_spd) = sim.sample_flow_view(bx, by - bry - 8.0);
        assert!(
            lee_spd < flank_spd,
            "expected calm eddy behind boulder (lee={lee_spd}, flank={flank_spd})"
        );
    }

    #[test]
    fn river_pde_advects_ripple_downstream() {
        let mut sim = test_river_sim();
        sim.solid.fill(false);
        sim.depth.fill(0.8);
        sim.flow_x.fill(0.85);
        sim.flow_y.fill(0.0);
        sim.flow_speed.fill(0.85);
        sim.reset_waves();

        let cfg = WaterConfig::default();
        sim.inject_disturbance(80.0, 67.0, 2.5, -2.5);
        for _ in 0..24 {
            sim.step_physics_substep(&cfg);
        }

        let up_energy: f32 = (60..76).map(|x| sim.curr[sim.idx(x, 67)].abs()).sum();
        let down_energy: f32 = (84..100).map(|x| sim.curr[sim.idx(x, 67)].abs()).sum();
        assert!(
            down_energy > up_energy * 1.15,
            "expected ripple energy to advect downstream (up={up_energy}, down={down_energy})"
        );
    }

    fn test_beach_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Beach,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn beach_walkability_bathymetry_and_tide_pool() {
        let sim = test_beach_sim();

        // Scene cycling loops cleanly through all three scenes
        assert_eq!(WaterSceneKind::Cenote.toggled(), WaterSceneKind::River);
        assert_eq!(WaterSceneKind::River.toggled(), WaterSceneKind::Beach);
        assert_eq!(WaterSceneKind::Beach.toggled(), WaterSceneKind::Cenote);
        // The Pond and Swamp scenes stay out of the original Tab cycle and return to Cenote.
        assert_eq!(WaterSceneKind::Pond.toggled(), WaterSceneKind::Cenote);
        assert_eq!(WaterSceneKind::Swamp.toggled(), WaterSceneKind::Cenote);
        assert_eq!(WaterSceneKind::Ocean.toggled(), WaterSceneKind::Cenote);

        // Player starts on open dry golden sand
        assert!(sim.can_player_stand(BEACH_PLAYER_START_X, BEACH_PLAYER_START_Y));
        assert_eq!(
            sim.wading_depth(BEACH_PLAYER_START_X, BEACH_PLAYER_START_Y),
            0.0
        );

        // Walking south crosses a WetSand swash apron and enters a wadeable shallow ramp
        let mut found_wet = false;
        let mut found_wadeable = false;
        for wy in 84..160 {
            let idx = sim.vidx(216, wy);
            if sim.view_kinds[idx] == TileKind::WetSand {
                found_wet = true;
            }
            let d = sim.wading_depth(216.0, wy as f32);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(216.0, wy as f32) {
                found_wadeable = true;
            }
        }
        assert!(found_wet, "expected glistening WetSand swash apron on beach");
        assert!(found_wadeable, "expected walkable wading ramp into beach surf");

        // Open deep ocean is deeper and freely swimmable
        let shallow_d = sim.wading_depth(216.0, beach_shore_y(216.0) + 12.0);
        let deep_d = sim.wading_depth(216.0, 240.0);
        assert!(deep_d > MAX_WADE_DEPTH && deep_d > shallow_d + 0.35);
        assert!(sim.can_player_enter(216.0, 240.0));

        // Exposed surf boulder is solid and has strong seaward splash whitewash
        let (bx, by, _, bry) = BEACH_SURF_BOULDERS[0];
        assert!(!sim.can_player_enter(bx, by));
        let sea_y = (by + bry + 2.0).round() as usize;
        let sea_idx = sim.vidx(bx.round() as usize, sea_y);
        assert!(
            sim.view_obstacle_foam[sea_idx] > 0.30,
            "expected seaward whitewash collar > 0.30, got {}",
            sim.view_obstacle_foam[sea_idx]
        );

        // East tide pool is shallow, calm, and sheltered relative to exposed surf
        let tp_d = sim.wading_depth(BEACH_TIDE_POOL_CX, BEACH_TIDE_POOL_CY);
        assert!(
            tp_d > 0.05 && tp_d <= MAX_WADE_DEPTH,
            "expected wadeable shallow tide pool depth, got {tp_d}"
        );
        let (_, _, tp_exp) = sim.sample_flow_view(BEACH_TIDE_POOL_CX, BEACH_TIDE_POOL_CY);
        let (_, open_vy, open_exp) = sim.sample_flow_view(216.0, 220.0);
        assert!(
            tp_exp < 0.30 && open_exp > 0.80,
            "expected sheltered tide pool vs exposed surf (tp={tp_exp}, open={open_exp})"
        );
        assert!(
            open_vy < -0.5,
            "expected shoreward surf vector pointing north (vy={open_vy})"
        );
    }

    fn test_pond_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Pond,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn pond_scene_bathymetry_walkability_and_scene_mode() {
        let sim = test_pond_sim();

        // Pond is its own shader mode so existing scenes never enter the sky-reflection path.
        assert_eq!(WaterSceneKind::Pond.shader_mode(), 3.0);
        assert_eq!(WaterSceneKind::Pond.display_name(), "Stillwater Pond");
        assert_eq!(WaterSceneKind::default(), WaterSceneKind::Beach);
        assert_eq!(
            WaterSceneKind::Pond.player_start(),
            Vec2::new(POND_PLAYER_START_X, POND_PLAYER_START_Y)
        );

        // Player starts dry on the south meadow/beach apron and can walk to the water.
        assert!(
            sim.can_player_stand(POND_PLAYER_START_X, POND_PLAYER_START_Y),
            "expected dry, walkable pond player start"
        );
        assert_eq!(sim.wading_depth(POND_PLAYER_START_X, POND_PLAYER_START_Y), 0.0);

        // A wadeable shallow sandy ramp exists along the south bank below the start.
        let mut found_wadeable = false;
        for wy in 190..POND_PLAYER_START_Y as i32 {
            let d = sim.wading_depth(POND_CX, wy as f32);
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(POND_CX, wy as f32) {
                found_wadeable = true;
                break;
            }
        }
        assert!(found_wadeable, "expected a walkable shallow ramp into the pond");

        // Deep mirror heart is swimmable and deeper than the shallow shoreline shelf.
        let deep = sim.wading_depth(POND_CX, POND_CY);
        assert!(
            deep >= 0.70,
            "expected deep pond heart >= 0.70, got {deep}"
        );
        assert!(!sim.can_player_stand(POND_CX, POND_CY));
        assert!(sim.can_player_enter(POND_CX, POND_CY));
        let shallow = sim.wading_depth(180.0, POND_CY);
        assert!(
            deep > shallow + 0.3,
            "expected depth to drop from shelf to heart (shallow={shallow}, deep={deep})"
        );

        // The pond is enclosed: outer meadow is solid, and the bank right around it is not water.
        assert!(sim.view_solid[sim.vidx(10, 10)]);
        assert!(!sim.view_solid[sim.vidx(POND_CX as usize, (POND_CY - 40.0) as usize)]);
        assert!(sim.view_solid[sim.vidx(20, 120)]);
        // No flow field: still-water pond behaves like the Cenote (no river/beach advection).
        assert_eq!(sim.sample_flow_view(POND_CX, POND_CY), (0.0, 0.0, 0.0));
    }

    #[test]
    fn beach_wave_train_reaches_shore_and_breaks_on_rocks() {
        let mut sim = test_beach_sim();
        let cfg = WaterConfig::default();
        // Nine seconds of surf: wave-train sets keep arriving through the live PDE.
        let mut peak_shore = 0.0_f32;
        let probe_shore = {
            let vx = 230.0_f32;
            let (sx, sy) = sim.view_to_sim(vx, beach_shore_y(vx) + 4.0);
            sim.idx(sx.round() as usize, sy.round() as usize)
        };
        for _ in 0..(60 * 9) {
            sim.advance_beach_surf_clock(1.0 / 60.0);
            for _ in 0..SIM_SUBSTEPS {
                sim.step_physics_substep(&cfg);
            }
            peak_shore = peak_shore.max((sim.curr[probe_shore] / 2.0).abs());
        }
        assert!(
            peak_shore > 0.15,
            "expected live surf to reach the beach, peak phys_h={peak_shore}"
        );

        // A boulder smash disturbs the PDE next to the rock; the collision must foam.
        let (bx, by, _brx, bry) = BEACH_SURF_BOULDERS[0];
        sim.inject_disturbance_view(bx, by + bry + 1.5, 4.6, -2.0);
        let (sx, sy) = sim.view_to_sim(bx, by + bry + 3.0);
        let rock_probe = sim.idx(sx.round() as usize, sy.round() as usize);
        let mut peak_foam = 0.0_f32;
        for _ in 0..90 {
            sim.step_physics_substep(&cfg);
            peak_foam = peak_foam.max(sim.foam[rock_probe]);
        }
        assert!(
            peak_foam > 0.2,
            "expected rock collision whitewater, peak foam={peak_foam}"
        );
    }

    #[test]
    fn beach_swash_soaks_sand_and_keeps_it_wet_after_backwash() {
        let mut sim = test_beach_sim();
        let cfg = WaterConfig::default();
        let x = 230usize;
        let fx = x as f32 + 0.5;
        let shore_y = beach_shore_y(fx);
        let wy = (shore_y - 7.0).floor() as usize;
        let wet_idx = sim.vidx(x, wy);
        assert_eq!(sim.view_kinds[wet_idx], TileKind::WetSand);
        assert_eq!(sim.view_wetness[wet_idx], 0.0, "sand starts dry");

        // Run the real surf clock + PDE: waves wash up the apron and soak this row.
        let mut peak_reach = 0.0_f32;
        let mut peak_wet = 0.0_f32;
        for _ in 0..(60 * 15) {
            sim.advance_beach_surf_clock(1.0 / 60.0);
            for _ in 0..SIM_SUBSTEPS {
                sim.step_physics_substep(&cfg);
            }
            sim.advance_beach_wetness(1.0 / 60.0);
            peak_reach = peak_reach.max(sim.beach_swash_reach_at(fx));
            peak_wet = peak_wet.max(sim.view_wetness[wet_idx]);
        }
        assert!(peak_reach > 7.0, "expected surf run-up past 7px, got {peak_reach}");
        assert!(peak_wet > 0.99, "expected swash to soak the sand, got {peak_wet}");

        // Calm the sea: the instantaneous swash reach collapses back to the waterline, yet the
        // sand the wave covered must stay wet for a while (the old shader dried it immediately).
        sim.reset_waves();
        for _ in 0..4 {
            sim.step_physics_substep(&cfg);
            sim.advance_beach_wetness(1.0 / 60.0);
        }
        let quiet_reach = sim.beach_swash_reach_at(fx);
        assert!(
            quiet_reach < 5.0,
            "expected collapsed swash reach, got {quiet_reach}"
        );
        let held = sim.view_wetness[wet_idx];
        assert!(held > 0.9, "wet sand must persist after backwash, got {held}");

        // Keep ticking: it lingers for a couple of seconds, then dries out completely.
        let mut quiet = 0.0_f32;
        while sim.view_wetness[wet_idx] > 0.0 && quiet < 12.0 {
            sim.step_physics_substep(&cfg);
            sim.advance_beach_wetness(1.0 / 60.0);
            quiet += 1.0 / 60.0;
        }
        assert_eq!(sim.view_wetness[wet_idx], 0.0, "expected the sand to dry out");
        assert!(quiet > 2.0, "wet sand should linger before drying, dried in {quiet}s");

        // The shader reads wetness from flow_tex alpha on solid sand cells.
        sim.view_wetness[wet_idx] = 0.75;
        let mut packed = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_flow_rgba(&mut packed);
        assert_eq!(packed[wet_idx * 4 + 3], 191, "expected 0.75 wetness in flow alpha");
    }

    #[test]
    fn beach_sets_build_a_stronger_shore_break() {
        let mut sim = test_beach_sim();
        let cfg = WaterConfig::default();
        let x = 230usize;
        let fx = x as f32 + 0.5;
        let shore_y = beach_shore_y(fx);
        let probe_idx = {
            let sx = (fx * (SIM_WIDTH as f32 / VIEW_WIDTH as f32)).floor() as usize;
            let sy = ((shore_y + 3.0) * (SIM_HEIGHT as f32 / VIEW_HEIGHT as f32)).floor() as usize;
            sim.idx(sx.min(SIM_WIDTH - 1), sy.min(SIM_HEIGHT - 1))
        };

        let mut peak_reach = 0.0_f32;
        let mut peak_probe_foam = 0.0_f32;
        for _ in 0..(60 * 15) {
            sim.advance_beach_surf_clock(1.0 / 60.0);
            for _ in 0..SIM_SUBSTEPS {
                sim.step_physics_substep(&cfg);
            }
            sim.advance_beach_wetness(1.0 / 60.0);
            peak_reach = peak_reach.max(sim.beach_swash_reach_at(fx));
            peak_probe_foam = peak_probe_foam.max(sim.foam[probe_idx]);
        }
        assert!(
            peak_reach > BEACH_WET_MAX_REACH * 0.65,
            "expected set waves to run well up the apron, peak reach={peak_reach}"
        );
        assert!(
            peak_probe_foam > 0.30,
            "expected breaking crests to churn foam at the waterline, peak={peak_probe_foam}"
        );
        assert!(
            sim.depth[probe_idx] < 0.30,
            "waterline probe should sit on the shallow shelf, depth={}",
            sim.depth[probe_idx]
        );
    }

    #[test]
    fn pond_world_fx_inputs_cover_heights_gloss_kinds_and_puddles() {
        let sim = test_pond_sim();

        // Tall canopy + boulder heights exist (sun-shadow occluders).
        let max_height = sim.world_rgba.iter().map(|p| p[0]).max().unwrap_or(0);
        assert!(
            max_height >= 14,
            "expected tree canopy heights >= 14px for the shadow march, got {max_height}"
        );
        let canopy_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_CANOPY).count();
        let rock_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_ROCK).count();
        let puddle_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_PUDDLE).count();
        let lily_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_LILY).count();
        assert!(canopy_px > 500, "expected tree canopy pixels, got {canopy_px}");
        assert!(rock_px > 200, "expected rock/stone pixels, got {rock_px}");
        assert!(puddle_px > 150, "expected puddle pixels, got {puddle_px}");
        assert!(lily_px > 50, "expected lily pad pixels, got {lily_px}");

        // Wet-sand apron is fully glossy; the pond's deep heart itself is flat water (no height/gloss).
        let mut wet_gloss_px = 0;
        for y in 0..sim.view_h {
            for x in 0..sim.view_w {
                let idx = sim.vidx(x, y);
                if sim.view_kinds[idx] == TileKind::WetSand
                    && sim.world_rgba[idx][1] >= 250
                {
                    wet_gloss_px += 1;
                }
            }
        }
        assert!(wet_gloss_px > 200, "expected glossy WetSand apron, got {wet_gloss_px}");

        let heart = sim.vidx(POND_CX as usize, POND_CY as usize);
        assert_eq!(sim.world_rgba[heart], [0, 0, WORLD_KIND_GROUND, 0]);

        // Puddles sit on dry land and carry full gloss + no height.
        for y in 0..sim.view_h {
            for x in 0..sim.view_w {
                let idx = sim.vidx(x, y);
                let p = sim.world_rgba[idx];
                if p[2] == WORLD_KIND_PUDDLE {
                    assert_eq!(p[0], 0, "puddles must be flat (no shadow height)");
                    assert_eq!(p[1], 255, "puddles must carry full gloss");
                    assert!(matches!(sim.view_kinds[idx], TileKind::Grass | TileKind::DrySand | TileKind::WetSand));
                }
            }
        }

        // Tree canopies carry positive density for leaf gaps; heights line up with the pixels.
        let mut canopy_density_ok = 0;
        let mut canopy_with_height = 0;
        for (idx, p) in sim.world_rgba.iter().enumerate() {
            if p[2] == WORLD_KIND_CANOPY {
                assert_eq!(sim.view_kinds[idx], TileKind::Tree);
                if p[0] > 0 {
                    canopy_with_height += 1;
                }
                if p[3] > 0 {
                    canopy_density_ok += 1;
                }
            }
        }
        assert!(
            canopy_with_height > 300,
            "expected canopy pixels with height, got {canopy_with_height}"
        );
        assert!(canopy_density_ok > 300);

        // Pack helper mirrors world_rgba byte-for-byte.
        let mut out = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_world_rgba(&mut out);
        for (i, p) in sim.world_rgba.iter().enumerate().take(513) {
            assert_eq!(&out[i * 4..i * 4 + 4], p);
        }
    }

    fn test_cenote_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Cenote,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn original_scenes_bake_world_fx_inputs() {
        for (name, sim) in [
            ("cenote", test_cenote_sim()),
            ("river", test_river_sim()),
            ("beach", test_beach_sim()),
        ] {
            let max_height = sim.world_rgba.iter().map(|p| p[0]).max().unwrap_or(0);
            assert!(max_height >= 12, "{name}: expected tall casters, got {max_height}");
            let canopy_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_CANOPY).count();
            let rock_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_ROCK).count();
            let lily_px = sim.world_rgba.iter().filter(|p| p[2] == WORLD_KIND_LILY).count();
            assert!(canopy_px > 100, "{name}: expected tree/palm canopy pixels, got {canopy_px}");
            assert!(rock_px > 200, "{name}: expected rock/cliff pixels, got {rock_px}");
            let mut wet_gloss_px = 0;
            for idx in 0..sim.world_rgba.len() {
                // Gentle wet-sand sheen (baked well below the Pond's mirror gloss so the
                // tuned scene palettes keep their contrast).
                if sim.view_kinds[idx] == TileKind::WetSand && sim.world_rgba[idx][1] >= 24 {
                    wet_gloss_px += 1;
                }
            }
            assert!(wet_gloss_px > 100, "{name}: expected damp WetSand sheen, got {wet_gloss_px}");
            // Water cells stay flat ground (the water shader draws the surface itself).
            let mut water_bad = 0;
            for idx in 0..sim.world_rgba.len() {
                if sim.view_kinds[idx] == TileKind::Water {
                    let p = sim.world_rgba[idx];
                    if p[0] != 0 || p[1] != 0 || p[2] != WORLD_KIND_GROUND || p[3] != 0 {
                        water_bad += 1;
                    }
                }
            }
            assert_eq!(water_bad, 0, "{name}: water cells must stay flat");
            if name == "cenote" || name == "river" {
                assert!(lily_px > 20, "{name}: expected lily pad pixels, got {lily_px}");
            }
        }
    }

    fn test_ocean_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Ocean,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn ocean_scene_is_water_only_and_has_depth_gradient() {
        let sim = test_ocean_sim();
        assert_eq!(WaterSceneKind::Ocean.shader_mode(), 5.0);
        assert_eq!(WaterSceneKind::Ocean.display_name(), "Open Ocean");
        assert_eq!(WaterSceneKind::Ocean.toggled(), WaterSceneKind::Cenote);
        assert_eq!(
            WaterSceneKind::Ocean.player_start(),
            Vec2::new(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y)
        );

        // Whole frame is open water: no land, rocks, props or solid cells anywhere.
        assert!(sim.view_kinds.iter().all(|&k| k == TileKind::Water));
        assert!(sim.view_solid.iter().all(|&s| !s));
        assert!(sim.solid.iter().all(|&s| !s));
        assert!(sim.view_refl_dist.iter().all(|&d| d == 0));

        // Depth field spans mid-ocean blue down to the abyss across the frame.
        let top = sim.view_depth[sim.vidx(240, 6)];
        let bottom = sim.view_depth[sim.vidx(240, 264)];
        let (mut lo, mut hi) = (1.0_f32, 0.0_f32);
        for &d in &sim.view_depth {
            lo = lo.min(d);
            hi = hi.max(d);
        }
        assert!(lo >= 0.37, "ocean depth should stay in deep water, min={lo}");
        assert!(hi <= 0.98, "ocean depth should stay below the clamp cap, max={hi}");
        assert!(
            bottom > top + 0.25,
            "expected top-to-bottom deepening ({top} -> {bottom})"
        );
        assert!(
            lo < 0.56 && hi > 0.77,
            "expected mid, deep and abyss bands (lo={lo}, hi={hi})"
        );

        // The swimmer starts in deep water and can move freely across the view.
        assert!(sim.wading_depth(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y) > MAX_WADE_DEPTH);
        assert!(sim.can_player_enter(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y));
        assert!(!sim.can_player_stand(OCEAN_PLAYER_START_X, OCEAN_PLAYER_START_Y));
        // No currents/exposure: the open ocean is not a flow scene.
        assert_eq!(sim.sample_flow_view(240.0, 140.0), (0.0, 0.0, 0.0));
        // No world-FX props baked (flat water only).
        assert!(sim.world_rgba.iter().all(|p| p == &[0, 0, 0, 0]));
    }

    #[test]
    fn ocean_swell_rolls_upward_across_the_frame() {
        let mut sim = test_ocean_sim();
        let cfg = WaterConfig::default();
        sim.reset_waves();
        sim.inject_ocean_swell(40.0, 40.0, OCEAN_SWELL_AMPLITUDE, 1);
        let peak_row = |sim: &WaterSim, col: usize| -> usize {
            (0..sim.height)
                .max_by(|&a, &b| {
                    sim.curr[sim.idx(col, a)]
                        .abs()
                        .partial_cmp(&sim.curr[sim.idx(col, b)].abs())
                        .unwrap()
                })
                .unwrap()
        };
        let row0 = peak_row(&sim, 60);
        assert!(
            row0 > 100,
            "expected the injected crest near the bottom, got row {row0}"
        );
        for _ in 0..120 {
            sim.step_physics_substep(&cfg);
        }
        let row1 = peak_row(&sim, 60);
        assert!(
            row1 + 12 < row0,
            "expected the open-ocean swell to roll upward (start row {row0}, now {row1})"
        );
    }

    fn test_swamp_sim() -> WaterSim {
        WaterSim::new_with_scene(
            WaterSceneKind::Swamp,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        )
    }

    #[test]
    fn swamp_scene_bathymetry_walkability_and_scene_mode() {
        let sim = test_swamp_sim();

        // The swamp has its own shader mode so the original scenes never enter its water path.
        assert_eq!(WaterSceneKind::Swamp.shader_mode(), 4.0);
        assert_eq!(WaterSceneKind::Swamp.display_name(), "Gloamfen Swamp");
        assert_eq!(WaterSceneKind::Swamp.toggled(), WaterSceneKind::Cenote);
        assert_eq!(WaterSceneKind::default(), WaterSceneKind::Beach);
        assert_eq!(
            WaterSceneKind::Swamp.player_start(),
            Vec2::new(SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y)
        );

        // Player starts dry on the south mud bank and can walk straight into the mire.
        assert!(
            sim.can_player_stand(SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y),
            "expected dry, walkable swamp player start"
        );
        assert_eq!(
            sim.wading_depth(SWAMP_PLAYER_START_X, SWAMP_PLAYER_START_Y),
            0.0
        );

        // A wadeable shallow shelf exists along the south approach.
        let mut found_wadeable = false;
        let mut min_water_depth = f32::MAX;
        for wy in 150..SWAMP_PLAYER_START_Y as i32 {
            let d = sim.wading_depth(SWAMP_CX, wy as f32);
            if d > 0.03 {
                min_water_depth = min_water_depth.min(d);
            }
            if d > 0.04 && d <= MAX_WADE_DEPTH && sim.can_player_stand(SWAMP_CX, wy as f32) {
                found_wadeable = true;
            }
        }
        assert!(
            found_wadeable,
            "expected a walkable shallow wading shelf into the swamp"
        );

        // Deep blackwater hollow at the heart is swimmable and deeper than the shelf.
        let deep_x = SWAMP_CX + 10.0;
        let deep_y = SWAMP_CY + 4.0;
        let deep = sim.wading_depth(deep_x, deep_y);
        assert!(
            deep >= 0.65,
            "expected deep blackwater hollow >= 0.65, got {deep}"
        );
        assert!(!sim.can_player_stand(deep_x, deep_y));
        assert!(sim.can_player_enter(deep_x, deep_y));
        assert!(
            deep > min_water_depth + 0.30,
            "expected depth to drop from shelf to hollow (shelf={min_water_depth}, deep={deep})"
        );

        // The mire is enclosed by solid banks; hummock islets break up the surface.
        assert!(sim.view_solid[sim.vidx(10, 10)]);
        assert!(sim.view_solid[sim.vidx(20, 120)]);
        assert!(!sim.view_solid[sim.vidx(deep_x as usize, deep_y as usize)]);
        assert!(sim.view_solid[sim.vidx(168, 142)]);

        // No flow field: stagnant swamp behaves like the Pond (no river/beach advection).
        assert_eq!(sim.sample_flow_view(deep_x, deep_y), (0.0, 0.0, 0.0));
    }

    #[test]
    fn swamp_world_fx_inputs_cover_heights_gloss_kinds_and_puddles() {
        let sim = test_swamp_sim();

        let max_height = sim.world_rgba.iter().map(|p| p[0]).max().unwrap_or(0);
        assert!(
            max_height >= 14,
            "expected tree canopy heights >= 14px for the shadow march, got {max_height}"
        );
        let canopy_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_CANOPY)
            .count();
        let rock_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_ROCK)
            .count();
        let puddle_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_PUDDLE)
            .count();
        let lily_px = sim
            .world_rgba
            .iter()
            .filter(|p| p[2] == WORLD_KIND_LILY)
            .count();
        assert!(canopy_px > 500, "expected swamp canopy pixels, got {canopy_px}");
        assert!(rock_px > 200, "expected swamp rock pixels, got {rock_px}");
        assert!(puddle_px > 150, "expected bog puddle pixels, got {puddle_px}");
        assert!(lily_px > 50, "expected lily pad pixels, got {lily_px}");

        // The deep blackwater hollow itself is flat water (no height/gloss).
        let heart = sim.vidx((SWAMP_CX + 10.0) as usize, (SWAMP_CY + 4.0) as usize);
        assert_eq!(sim.world_rgba[heart], [0, 0, WORLD_KIND_GROUND, 0]);

        // Puddles sit on bank tiles and carry full gloss + no height.
        let mut puddle_on_bank = 0;
        for y in 0..sim.view_h {
            for x in 0..sim.view_w {
                let idx = sim.vidx(x, y);
                let p = sim.world_rgba[idx];
                if p[2] == WORLD_KIND_PUDDLE {
                    puddle_on_bank += 1;
                    assert_eq!(p[0], 0, "puddles must be flat (no shadow height)");
                    assert_eq!(p[1], 255, "puddles must carry full gloss");
                    assert!(matches!(
                        sim.view_kinds[idx],
                        TileKind::Grass | TileKind::DrySand | TileKind::WetSand
                    ));
                }
            }
        }
        assert!(puddle_on_bank > 100, "expected bank puddle pixels, got {puddle_on_bank}");

        // Tree canopies carry positive density for leaf gaps; heights line up with the pixels.
        let mut canopy_with_height = 0;
        let mut canopy_density_ok = 0;
        for (idx, p) in sim.world_rgba.iter().enumerate() {
            if p[2] == WORLD_KIND_CANOPY {
                assert_eq!(sim.view_kinds[idx], TileKind::Tree);
                if p[0] > 0 {
                    canopy_with_height += 1;
                }
                if p[3] > 0 {
                    canopy_density_ok += 1;
                }
            }
        }
        assert!(
            canopy_with_height > 300,
            "expected swamp canopy pixels with height, got {canopy_with_height}"
        );
        assert!(canopy_density_ok > 300);

        // Pack helper mirrors world_rgba byte-for-byte.
        let mut out = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_world_rgba(&mut out);
        for (i, p) in sim.world_rgba.iter().enumerate().take(513) {
            assert_eq!(&out[i * 4..i * 4 + 4], p);
        }
    }
    #[test]
    fn swamp_surface_art_and_duckweed_map() {
        let sim = test_swamp_sim();

        // The plank boardwalk is walkable from the mud bank out over the mire.
        assert_eq!(sim.view_kinds[sim.vidx(240, 230)], TileKind::FlatShoreStone);
        assert_eq!(sim.view_kinds[sim.vidx(240, 194)], TileKind::FlatShoreStone);
        assert!(sim.can_player_stand(240.0, 230.0));
        assert!(sim.can_player_stand(240.0, 194.0));

        // Painted surface vegetation (lily pads, lotus, reeds/cattails, hanging moss strands)
        // rides the raw pixel path above water while staying passable.
        let lily_px = sim
            .view_kinds
            .iter()
            .filter(|k| **k == TileKind::LilyPad)
            .count();
        assert!(
            lily_px > 250,
            "expected painted lily/reeds/moss pixels, got {lily_px}"
        );

        // Deep blackwater hollow stays clear of duckweed so it mirrors the sky.
        let center = sim.vidx((SWAMP_CX + 10.0) as usize, (SWAMP_CY + 4.0) as usize);
        assert_eq!(sim.view_swamp_veg[center], [0, 0, 0, 0]);

        // Duckweed/algae map is baked into `flow_tex` for the swamp shader.
        let water_px = sim
            .view_kinds
            .iter()
            .filter(|k| **k == TileKind::Water)
            .count();
        let covered = sim
            .view_kinds
            .iter()
            .enumerate()
            .filter(|(i, k)| **k == TileKind::Water && sim.view_swamp_veg[*i][0] > 76)
            .count();
        let frac = covered as f32 / water_px.max(1) as f32;
        assert!(
            (0.12..=0.40).contains(&frac),
            "duckweed coverage should stay restrained (0.12..=0.40), got {frac:.3}"
        );
        let mut packed = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_flow_rgba(&mut packed);
        for (i, p) in sim.view_swamp_veg.iter().enumerate().take(1024) {
            assert_eq!(&packed[i * 4..i * 4 + 4], p);
        }
    }

    #[test]
    fn procedural_flora_varies_by_seed_and_respects_habitat() {
        for (scene, min_lily_px) in [
            (WaterSceneKind::River, 100usize),
            (WaterSceneKind::Pond, 120usize),
            (WaterSceneKind::Cenote, 120usize),
        ] {
            let mut sim = WaterSim::new_with_scene(
                scene,
                VIEW_WIDTH,
                VIEW_HEIGHT,
                SIM_WIDTH,
                SIM_HEIGHT,
                Handle::default(),
                Handle::default(),
                Handle::default(),
                Handle::default(),
                Handle::default(),
            );
            sim.rebuild_with_flora_seed(111);
            let kinds_a = sim.view_kinds.clone();
            let lily_a = kinds_a.iter().filter(|k| **k == TileKind::LilyPad).count();
            assert!(
                lily_a >= min_lily_px,
                "{scene:?}: expected >= {min_lily_px} procedural flora pixels, got {lily_a}"
            );
            // Same seed must be strictly deterministic.
            sim.rebuild_with_flora_seed(111);
            assert_eq!(sim.view_kinds, kinds_a, "{scene:?}: same seed should be deterministic");

            // Different seed produces a genuinely different layout.
            sim.rebuild_with_flora_seed(999);
            assert_ne!(sim.view_kinds, kinds_a, "{scene:?}: different seeds should shift flora");

            // Player start stays walkable after procedural generation.
            let start = scene.player_start();
            assert!(sim.can_player_stand(start.x, start.y), "{scene:?}: player start blocked");
        }

        // Beach procedural sea-oats & tide-pool flora must vary by seed too.
        let mut beach = test_beach_sim();
        beach.rebuild_with_flora_seed(101);
        let rgba_a = beach.terrain_rgba.clone();
        beach.rebuild_with_flora_seed(202);
        assert_ne!(beach.terrain_rgba, rgba_a, "Beach procedural flora should vary by seed");
    }

    #[test]
    fn pond_reflection_map_mirrors_first_land_row_including_deep_water() {
        let sim = test_pond_sim();
        let heart = sim.vidx(POND_CX as usize, POND_CY as usize);
        let d = sim.view_refl_dist[heart];
        assert!(
            d > 28,
            "deep pond heart should mirror the far bank, not stop at the old 28px limit (got {d})"
        );
        assert!(
            (d as usize) <= REFL_DIST_MAX,
            "reflection distance {d} must fit the 96px packing range"
        );

        // Packed meta byte round-trips through the shader's decode to the same distance.
        let mut meta = vec![0u8; VIEW_WIDTH * VIEW_HEIGHT * 4];
        sim.pack_meta_rgba(&mut meta);
        let code = meta[heart * 4 + 2];
        assert!(code > 0, "water reflection code must be non-zero");
        let decoded = ((code as f32 / 255.0) * (255.0 / REFL_DIST_PACK) * REFL_DIST_MAX as f32)
            .round() as usize;
        assert_eq!(decoded, d as usize, "meta.b must decode back to the baked distance");

        // Mirroring across the north shoreline lands on solid bank art (trees/grass), so the
        // shader's reflected source is a real land pixel rather than water.
        let src_y = POND_CY as isize - 2 * d as isize;
        assert!(src_y >= 0, "mirror source above the map: {src_y}");
        let src = sim.vidx(POND_CX as usize, src_y as usize);
        assert!(
            sim.view_solid[src],
            "mirrored bank pixel should be solid land art at y={src_y}"
        );
        assert_ne!(sim.view_kinds[src], TileKind::Water);

        // Every water pixel in the pond has a first-land row north of it (reflection code > 0).
        let mut water_px = 0usize;
        let mut with_refl = 0usize;
        for y in 0..VIEW_HEIGHT {
            for x in 0..VIEW_WIDTH {
                let idx = sim.vidx(x, y);
                if sim.view_kinds[idx] == TileKind::Water {
                    water_px += 1;
                    if sim.view_refl_dist[idx] > 0 {
                        with_refl += 1;
                    }
                }
            }
        }
        assert!(water_px > 1000, "expected a substantial pond, got {water_px}px");
        assert_eq!(
            with_refl, water_px,
            "every pond water pixel should find a shoreline/land row to mirror"
        );
    }

    #[test]
    fn pixel_crawler_rock_library_covers_variety_and_preserves_gully() {
        let mut seen_kinds = std::collections::HashSet::new();
        let mut seen_shapes = std::collections::HashSet::new();
        let all_scenes = [
            WaterSceneKind::Cenote,
            WaterSceneKind::Pond,
            WaterSceneKind::River,
            WaterSceneKind::Beach,
            WaterSceneKind::Swamp,
        ];
        for scene in all_scenes {
            for seed in 0..200 {
                let k = pick_water_rock_kind(scene, seed);
                seen_kinds.insert(format!("{k:?}"));
                for rx in [8.0_f32, 14.0, 22.0] {
                    let s = pick_water_rock_shape(k, rx, seed);
                    seen_shapes.insert(format!("{s:?}"));
                }
            }
        }
        assert_eq!(seen_kinds.len(), 14, "expected all 14 Pixel Crawler rock archetypes reachable");
        assert_eq!(seen_shapes.len(), 7, "expected all 7 Pixel Crawler rock shapes reachable");

        let mut seen_shore = std::collections::HashSet::new();
        for scene in all_scenes {
            for seed in 0..100 {
                seen_shore.insert(format!("{:?}", pick_shore_stone_kind(scene, seed)));
            }
        }
        assert_eq!(seen_shore.len(), 6, "expected all 6 Pixel Crawler shore stone kinds reachable");

        // Ensure painting rocks never alters the open Cenote waterfall plunge gully.
        let sim = WaterSim::new_with_scene(
            WaterSceneKind::Cenote,
            VIEW_WIDTH,
            VIEW_HEIGHT,
            SIM_WIDTH,
            SIM_HEIGHT,
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
            Handle::default(),
        );
        for gx in (WATERFALL_X as usize - 15)..=(WATERFALL_X as usize + 14) {
            assert_eq!(sim.view_kinds[59 * VIEW_WIDTH + gx], TileKind::Water);
            assert_eq!(sim.view_kinds[60 * VIEW_WIDTH + gx], TileKind::Water);
        }
    }
}
