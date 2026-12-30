//! Procedural pixel-art **water beds** for the RPG: the ground seen through every kind of
//! water body and wet shore.
//!
//! The painter is a pure, deterministic function of `(seed, bed kind, world x, world y,
//! depth)` — world-anchored, std-only, no RNG state, no cell grid. World coordinates are
//! `x` right, `y` **down**; `depth` runs `0.0` (waterline / dry shore) to `1.0` (deep),
//! and mirrors the depth that will drive the game's water shader, so a future terrain or
//! water body can query the same pixel for any world point without ordering rules.
//!
//! Style: Pixel Crawler — bright saturated classic 16-bit, flat cel planes with hard
//! stepped boundaries, top-left sun, warm-umber 1px contours on hard objects, no
//! dithering, no anti-aliasing, no per-pixel static. 16×16 px world cells anchor every
//! plate, stone and detail so beds read the same wherever they are regenerated.

mod details;
mod ground;
mod hash;
mod palettes;
mod pixel;
mod sprites;
mod stones;

#[cfg(test)]
mod tests;

/// Opaque RGB colour in the project's pixel-art style.
pub type Rgb = [u8; 3];

/// The water-bed families covered by the painter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BedKind {
    /// Flowing river channel: current-aligned sand ripples, gravel bars, cobbles, mossy
    /// slabs, waterweed and the odd sunken branch.
    Riverbed,
    /// Shallow clear stream: pebble-and-gravel floor, cress tufts, leaf litter.
    Creekbed,
    /// Still freshwater pond: fine silt/sand rings, lily-root crowns, sunken leaves,
    /// duckweed specks and soft waterweed.
    PondFloor,
    /// Cold clear alpine tarn: pale glacier-flour gravel and sand, boulders, pine needles.
    TarnBed,
    /// Gloamfen blackwater swamp: peat-black silt, root tangles, decaying logs, duckweed
    /// mats and drowned leaves.
    SwampBed,
    /// Reed-marsh mudflat: olive silt, sedge stubble and roots, puddle-sheen mud.
    MarshBed,
    /// Golden sunlit beach shore and swash margin: wet-sheen sand, shore-parallel ripples,
    /// shell hash, driftwood, starfish.
    BeachShore,
    /// Open ocean seabed: aqua-tinged sand ripples, seagrass meadows, reef rock, coral,
    /// shells and starfish.
    OceanSeabed,
    /// Clear rock-rimmed tide pool: pebbles, coral, anemones, starfish and kelp.
    TidePoolBed,
    /// Sunlit tropical cenote / lagoon floor: cream limestone sand, pale slabs, coral
    /// rubble, aquatic ferns, submerged roots.
    CenoteFloor,
    /// Desert oasis spring: warm sand, date-palm root tangles, mud, fallen fronds.
    OasisBed,
    /// Waterfall plunge pool: scoured coarse sand, boulder rubble fan, moss and foam polish.
    PlungePoolBed,
    /// Geothermal hot spring: banded travertine terraces, mineral crusts, ember-bright
    /// rimstone rims.
    HotSpringBed,
    /// Frozen lake bed: muted cold gravel and sand, ice-scoured stones, sunken reeds.
    FrozenLakeBed,
}

impl BedKind {
    /// Number of bed families.
    pub const COUNT: usize = 14;
    /// Every bed family in display order.
    pub const ALL: [BedKind; BedKind::COUNT] = [
        BedKind::Riverbed,
        BedKind::Creekbed,
        BedKind::PondFloor,
        BedKind::TarnBed,
        BedKind::SwampBed,
        BedKind::MarshBed,
        BedKind::BeachShore,
        BedKind::OceanSeabed,
        BedKind::TidePoolBed,
        BedKind::CenoteFloor,
        BedKind::OasisBed,
        BedKind::PlungePoolBed,
        BedKind::HotSpringBed,
        BedKind::FrozenLakeBed,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn from_index(i: usize) -> BedKind {
        BedKind::ALL[if i < BedKind::COUNT { i } else { 0 }]
    }

    /// Display name ("Pond Floor").
    pub const fn name(self) -> &'static str {
        match self {
            BedKind::Riverbed => "Riverbed",
            BedKind::Creekbed => "Creekbed",
            BedKind::PondFloor => "Pond Floor",
            BedKind::TarnBed => "Alpine Tarn",
            BedKind::SwampBed => "Swamp Bed",
            BedKind::MarshBed => "Marsh Bed",
            BedKind::BeachShore => "Beach Shore",
            BedKind::OceanSeabed => "Ocean Seabed",
            BedKind::TidePoolBed => "Tide Pool",
            BedKind::CenoteFloor => "Cenote Floor",
            BedKind::OasisBed => "Oasis Bed",
            BedKind::PlungePoolBed => "Plunge Pool",
            BedKind::HotSpringBed => "Hot Spring",
            BedKind::FrozenLakeBed => "Frozen Lake",
        }
    }

    /// File / CLI slug ("pond_floor").
    pub const fn slug(self) -> &'static str {
        match self {
            BedKind::Riverbed => "riverbed",
            BedKind::Creekbed => "creekbed",
            BedKind::PondFloor => "pond_floor",
            BedKind::TarnBed => "tarn_bed",
            BedKind::SwampBed => "swamp_bed",
            BedKind::MarshBed => "marsh_bed",
            BedKind::BeachShore => "beach_shore",
            BedKind::OceanSeabed => "ocean_seabed",
            BedKind::TidePoolBed => "tide_pool",
            BedKind::CenoteFloor => "cenote_floor",
            BedKind::OasisBed => "oasis_bed",
            BedKind::PlungePoolBed => "plunge_pool",
            BedKind::HotSpringBed => "hot_spring",
            BedKind::FrozenLakeBed => "frozen_lake",
        }
    }

    /// Water body / environment that owns this bed.
    pub const fn water_body(self) -> &'static str {
        match self {
            BedKind::Riverbed => "Flowing river",
            BedKind::Creekbed => "Clear creek",
            BedKind::PondFloor => "Still pond",
            BedKind::TarnBed => "Alpine tarn",
            BedKind::SwampBed => "Blackwater swamp",
            BedKind::MarshBed => "Reed marsh",
            BedKind::BeachShore => "Beach shore",
            BedKind::OceanSeabed => "Coastal ocean",
            BedKind::TidePoolBed => "Tide pool",
            BedKind::CenoteFloor => "Cenote / lagoon",
            BedKind::OasisBed => "Desert oasis",
            BedKind::PlungePoolBed => "Waterfall plunge pool",
            BedKind::HotSpringBed => "Geothermal spring",
            BedKind::FrozenLakeBed => "Frozen lake",
        }
    }
}

/// All colours one bed family may use. Tones run dark → light so depth, shading and
/// highlight steps read consistently across every bed; the painter never invents a
/// colour outside this table (unit-tested).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedPalette {
    /// Bed ground tones `[deep, dark, mid, light]` (sand, silt, gravel, mud).
    pub ground: [Rgb; 4],
    /// Large stone tones `[deep, dark, mid, light]` (slabs, boulders).
    pub stone: [Rgb; 4],
    /// Three pebble / cobble colourways, each `[dark, mid, light]`.
    pub pebble: [[Rgb; 3]; 3],
    /// Moss / lichen on stones `[dark, mid, light]`.
    pub moss: [Rgb; 3],
    /// Fresh water plants `[dark, mid, light]` (waterweed, seagrass, duckweed).
    pub plant: [Rgb; 3],
    /// Second plant material `[dark, mid, light]` (stubble, needles, fronds).
    pub plant_alt: [Rgb; 3],
    /// Sunken leaves `[dark, mid, light]`.
    pub leaf: [Rgb; 3],
    /// Waterlogged wood, roots and reeds `[dark, mid, light]`.
    pub wood: [Rgb; 3],
    /// Signature accent `[deep, dark, mid, light]` (shells, coral, starfish, travertine).
    pub accent: [Rgb; 4],
    /// Warm-umber contour used on stones, wood and hard creatures.
    pub outline: Rgb,
    /// Tiny wet glint / mineral sparkle highlight.
    pub glint: Rgb,
}

impl BedPalette {
    /// Every colour declared by this palette (duplicates kept; used by QA/tests).
    pub fn colors(&self) -> Vec<Rgb> {
        let mut v = Vec::with_capacity(38);
        v.extend_from_slice(&self.ground);
        v.extend_from_slice(&self.stone);
        for p in &self.pebble {
            v.extend_from_slice(p);
        }
        v.extend_from_slice(&self.moss);
        v.extend_from_slice(&self.plant);
        v.extend_from_slice(&self.plant_alt);
        v.extend_from_slice(&self.leaf);
        v.extend_from_slice(&self.wood);
        v.extend_from_slice(&self.accent);
        v.push(self.outline);
        v.push(self.glint);
        v
    }
}

/// Palette for a bed family.
#[inline]
pub fn palette(kind: BedKind) -> &'static BedPalette {
    palettes::palette_for(kind)
}

/// Paint one world-anchored bed pixel.
///
/// * `seed` — world seed; every bed family uses it for its own cluster/feature streams.
/// * `kind` — bed family (see [`BedKind`]).
/// * `x`, `y` — world pixel coordinates (`y` down); fractional values are allowed.
/// * `depth` — water depth at the point, `0.0` = waterline / dry shore, `1.0` = deep.
///
/// Pure function of all arguments. Returns opaque RGBA.
#[inline]
pub fn pixel(seed: u64, kind: BedKind, x: f32, y: f32, depth: f32) -> [u8; 4] {
    let c = pixel::paint(seed, kind, x, y, depth);
    [c[0], c[1], c[2], 255]
}

/// Paint a `w × h` RGBA rect (row-major, opaque) whose top-left world pixel is
/// `(x0, y0)`; `depth_at(x, y)` supplies the water depth for each pixel.
pub fn paint_rect<F: Fn(f32, f32) -> f32>(
    seed: u64,
    kind: BedKind,
    x0: f32,
    y0: f32,
    w: usize,
    h: usize,
    depth_at: F,
) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for row in 0..h {
        for col in 0..w {
            let x = x0 + col as f32;
            let y = y0 + row as f32;
            let px = pixel(seed, kind, x, y, depth_at(x, y));
            let off = (row * w + col) * 4;
            out[off..off + 4].copy_from_slice(&px);
        }
    }
    out
}
