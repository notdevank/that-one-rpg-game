//! Biome identities, climate classification and their art data for the smooth heightfield.
//!
//! Nine biomes come from three continuous climate fields (temperature × moisture ×
//! elevation overlay), all at region scale (thousands of px wavelengths) so one biome
//! spans a large part of the world. Classification is **soft**: [`biome_weights`]
//! returns a normalised blend weight per biome from smooth threshold bands, and
//! [`Biome::from_climate`] is simply the argmax. Biome borders are therefore wide
//! (roughly 100–220 px) climate bands; the painter domain-warps the climate thresholds
//! with multi-scale noise, then grows coherent 20–60 px lobes of each material and
//! blends the two palettes on the lobe fringes — no hard edge, no per-pixel "salt and
//! pepper" soup. All palettes live here; the painter only reads [`BiomeDef`].

pub type Rgb = [u8; 3];

/// The nine climate-driven biomes (order is stable: it also indexes the prop-art tables).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Biome {
    EmeraldMeadow,
    AutumnWoodland,
    BorealTaiga,
    SnowyAlpine,
    GloamfenMarsh,
    SunlitSavanna,
    SunbakedDesert,
    Rainforest,
    HighlandRock,
}

impl Biome {
    pub const COUNT: usize = 9;
    pub const ALL: [Biome; Biome::COUNT] = [
        Biome::EmeraldMeadow,
        Biome::AutumnWoodland,
        Biome::BorealTaiga,
        Biome::SnowyAlpine,
        Biome::GloamfenMarsh,
        Biome::SunlitSavanna,
        Biome::SunbakedDesert,
        Biome::Rainforest,
        Biome::HighlandRock,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn from_index(i: usize) -> Biome {
        Biome::ALL[if i < Biome::COUNT { i } else { 0 }]
    }

    pub const fn name(self) -> &'static str {
        match self {
            Biome::EmeraldMeadow => "Emerald Meadow",
            Biome::AutumnWoodland => "Autumn Woodland",
            Biome::BorealTaiga => "Boreal Taiga",
            Biome::SnowyAlpine => "Snowy Alpine",
            Biome::GloamfenMarsh => "Gloamfen Marsh",
            Biome::SunlitSavanna => "Sunlit Savanna",
            Biome::SunbakedDesert => "Sunbaked Desert",
            Biome::Rainforest => "Rainforest",
            Biome::HighlandRock => "Highland Rock",
        }
    }

    /// Hard biome pick from continuous climate fields (all `0..=1`) — the argmax of
    /// [`biome_weights`].
    #[inline]
    pub fn from_climate(temperature: f32, moisture: f32, elevation: f32) -> Biome {
        let w = biome_weights(temperature, moisture, elevation);
        let mut best = 0usize;
        for i in 1..Biome::COUNT {
            if w[i] > w[best] {
                best = i;
            }
        }
        Biome::ALL[best]
    }

    /// [`Biome::from_climate`] plus the blend margin (`top weight − second weight`,
    /// `0` exactly on a blend seam).
    pub fn from_climate_margin(temperature: f32, moisture: f32, elevation: f32) -> (Biome, f32) {
        let w = biome_weights(temperature, moisture, elevation);
        let mut best = 0usize;
        let mut second = 0.0f32;
        for i in 1..Biome::COUNT {
            if w[i] > w[best] {
                second = w[best];
                best = i;
            } else if w[i] > second {
                second = w[i];
            }
        }
        (Biome::ALL[best], (w[best] - second).max(0.0))
    }
}

/// Smooth threshold band: `0` below `center − half`, `1` above `center + half`.
#[inline]
pub(crate) fn band(x: f32, center: f32, half: f32) -> f32 {
    let t = (x - center) / (2.0 * half) + 0.5;
    if t <= 0.0 {
        0.0
    } else if t >= 1.0 {
        1.0
    } else {
        t * t * (3.0 - 2.0 * t)
    }
}

/// One overlapping Whittaker climate box of the lowland biome partition.
#[derive(Clone, Copy)]
struct WhittakerBox {
    biome: Biome,
    t_lo: f32,
    t_hi: f32,
    m_lo: f32,
    m_hi: f32,
}

/// The six lowland climate boxes in `(temperature, moisture)` space, meeting cleanly at
/// exact Whittaker boundaries. The Gaussian softmax falloff (`WHITTAKER_SIGMA`) keeps
/// every border a wide, smooth hand-over while letting every biome reach >95% purity
/// in its inland core.
const LOWLAND_BOXES: [WhittakerBox; 6] = [
    WhittakerBox {
        biome: Biome::BorealTaiga,
        t_lo: f32::NEG_INFINITY,
        t_hi: 0.38,
        m_lo: f32::NEG_INFINITY,
        m_hi: f32::INFINITY,
    },
    WhittakerBox {
        biome: Biome::AutumnWoodland,
        t_lo: 0.38,
        t_hi: 0.60,
        m_lo: f32::NEG_INFINITY,
        m_hi: 0.36,
    },
    WhittakerBox {
        biome: Biome::EmeraldMeadow,
        t_lo: 0.38,
        t_hi: 0.60,
        m_lo: 0.36,
        m_hi: f32::INFINITY,
    },
    WhittakerBox {
        biome: Biome::SunlitSavanna,
        t_lo: 0.60,
        t_hi: f32::INFINITY,
        m_lo: 0.34,
        m_hi: 0.64,
    },
    WhittakerBox {
        biome: Biome::SunbakedDesert,
        t_lo: 0.60,
        t_hi: f32::INFINITY,
        m_lo: f32::NEG_INFINITY,
        m_hi: 0.34,
    },
    WhittakerBox {
        biome: Biome::Rainforest,
        t_lo: 0.60,
        t_hi: f32::INFINITY,
        m_lo: 0.64,
        m_hi: f32::INFINITY,
    },
];

/// Width (climate units) of the Gaussian softmax falloff over the box SDFs. A wide
/// value keeps every lowland border a gradual multi-hundred-px hand-over while
/// preserving pure inland cores inside each box.
pub const WHITTAKER_SIGMA: f32 = 0.045;

/// Lowland Whittaker weights: softmax over the signed distance to each climate box.
/// Weights are normalised to sum to 1.
#[inline]
fn lowland_weights(t: f32, m: f32) -> [f32; Biome::COUNT] {
    let mut w = [0.0f32; Biome::COUNT];
    let mut sum = 0.0f32;
    for bx in &LOWLAND_BOXES {
        let dt = (bx.t_lo - t).max(t - bx.t_hi).max(0.0);
        let dm = (bx.m_lo - m).max(m - bx.m_hi).max(0.0);
        let d = (dt * dt + dm * dm).sqrt();
        let u = (-(d / WHITTAKER_SIGMA) * (d / WHITTAKER_SIGMA)).exp();
        w[bx.biome.index()] = u;
        sum += u;
    }
    if sum > 1e-12 {
        for v in &mut w {
            *v /= sum;
        }
    } else {
        w[Biome::EmeraldMeadow.index()] = 1.0;
    }
    w
}

/// Blend weight of each biome at `(temperature, moisture, elevation)` without
/// hydrology — a compatibility wrapper over [`biome_weights_coupled`] for callers that
/// only have climate (props, hard classification helpers, tests).
///
/// `slope` defaults to `0.35` (so high ground still picks up rock/snow) and the water
/// table is approximated from wet lowlands: legacy callers have no hydrology water
/// table, and with a literal `0.0` default [`Biome::GloamfenMarsh`] would be unreachable
/// for every caller of this function (losing all marsh props and classifications). The
/// coupled API takes the real hydrology water table instead.
#[inline]
pub fn biome_weights(temperature: f32, moisture: f32, elevation: f32) -> [f32; Biome::COUNT] {
    let wt = 0.62
        * band(moisture, 0.80, 0.08)
        * (1.0 - band(elevation, 0.30, 0.12))
        * band(temperature, 0.36, 0.12);
    biome_weights_coupled(temperature, moisture, elevation, 0.55, wt)
}

/// Blend weight of each biome at `(temperature, moisture, elevation)` plus the coupled
/// terrain fields `steep` (macro slope, `0..1`) and `water_table` (`0..1`) — the full
/// azonal-aware partition used by the painter.
///
/// Lowland weights are a softmax over six overlapping Whittaker boxes. Three azonal
/// overlays are applied after the lowland partition: cold high-altitude snow, steep /
/// cold-highland rock, and wet-ground marsh. The returned weights are normalised.
#[inline]
pub fn biome_weights_coupled(
    temperature: f32,
    moisture: f32,
    elevation: f32,
    steep: f32,
    water_table: f32,
) -> [f32; Biome::COUNT] {
    let t = temperature.clamp(0.0, 1.0);
    let m = moisture.clamp(0.0, 1.0);
    let e = elevation.clamp(0.0, 1.0);
    let lowland = lowland_weights(t, m);

    // Azonal overlay 1: cold, high snow.
    let w_snow = band(e, 0.58, 0.14) * (1.0 - band(t, 0.44, 0.09));
    // Azonal overlay 2: exposed rock on steep high ground, plus a modest cold-highland
    // rock fallback even on gentle summits so rock and snow both appear naturally.
    let steep_gate = band(steep, 0.32, 0.18);
    let mut w_rock = band(e, 0.48, 0.14) * steep_gate * (1.0 - w_snow);
    let cold_high = band(e, 0.50, 0.16) * (1.0 - band(t, 0.38, 0.12));
    w_rock = (w_rock + 0.55 * cold_high * (1.0 - w_snow) * (1.0 - w_rock)).clamp(0.0, 1.0);
    // Azonal overlay 3: wet-ground marsh (not on hot deserts or high ground).
    let w_marsh = band(water_table, 0.46, 0.14)
        * band(m, 0.34, 0.12)
        * (1.0 - band(t, 0.82, 0.09))
        * (1.0 - band(e, 0.32, 0.12));
    let azonal = (w_snow + w_rock + w_marsh).clamp(0.0, 1.0);
    let low = 1.0 - azonal;

    let mut out = [0.0f32; Biome::COUNT];
    for i in 0..Biome::COUNT {
        out[i] = lowland[i] * low;
    }
    out[Biome::SnowyAlpine.index()] += w_snow;
    out[Biome::HighlandRock.index()] += w_rock;
    out[Biome::GloamfenMarsh.index()] += w_marsh;
    let sum: f32 = out.iter().sum();
    if sum > 1e-12 {
        for v in &mut out {
            *v /= sum;
        }
    } else {
        out[Biome::EmeraldMeadow.index()] = 1.0;
    }
    out
}

/// Half-width (climate units) of the lowland temperature/moisture classification bands.
/// 0.028 is twice the old 0.014 fringe: the full hand-over band is ≈ 0.056 climate units
/// wide — roughly 100–250 px of country per border, a long gradual gradient instead of
/// a seam or a thin fringe. (The colour mix is quantised into 12 fine steps in `paint.rs`.)
pub const CLIMATE_BAND: f32 = 0.028;

/// Half-width (elevation units) of the mountain rock/snow overlay. This is deliberately
/// much wider than [`CLIMATE_BAND`]: high ground blends the highland/alpine biome in
/// over ≈ 0.22 elevation units (often several hundred pixels of slope), so climbing a
/// ridge or terrace never flips the biome on a single contour.
pub const ELEV_BAND: f32 = 0.110;

/// Pick the biome for one world pixel from blend weights by walking their cumulative
/// share at threshold `u` (`0..1`). Callers pass a world-anchored procedural noise or
/// clump threshold (with optional subtle dither) so biome borders form organic clusters
/// that stay seamless across tile edges.
#[inline]
pub fn dither_biome(weights: &[f32; Biome::COUNT], u: f32) -> Biome {
    let mut acc = 0.0f32;
    for i in 0..Biome::COUNT {
        acc += weights[i];
        if u < acc {
            return Biome::ALL[i];
        }
    }
    let mut best = 0usize;
    for i in 1..Biome::COUNT {
        if weights[i] > weights[best] {
            best = i;
        }
    }
    Biome::ALL[best]
}

/// Ground detail stamp family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailStyle {
    GrassTufts,
    LeafLitter,
    PineNeedles,
    SnowDrifts,
    MarshTufts,
    DryGrass,
    SandRipples,
    JungleTufts,
    RockLichen,
}

#[derive(Clone, Copy, Debug)]
pub struct CliffPalette {
    /// Lit rock highlight.
    pub hi: Rgb,
    /// Rock body.
    pub mid: Rgb,
    /// Rock shadow.
    pub shadow: Rgb,
    /// Deep shadow / seam tone.
    pub deep: Rgb,
    /// 1px warm-umber outline (never pure black).
    pub outline: Rgb,
    /// Upper-material lip: brightest sunlit tone.
    pub lip_hi: Rgb,
    /// Upper-material lip: body tone.
    pub lip_mid: Rgb,
    /// Upper-material lip: shaded underside.
    pub lip_shadow: Rgb,
    /// Bright strata accent / frost / gravel glint.
    pub accent: Rgb,
}

#[derive(Clone, Copy, Debug)]
pub struct RampPalette {
    /// Sunlit path highlight.
    pub hi: Rgb,
    /// Path body.
    pub mid: Rgb,
    /// Shaded path / bank.
    pub shadow: Rgb,
    /// Path edge / pebble tone.
    pub edge: Rgb,
}

/// Decorative prop kinds (same 14 identities as the classic set) painted by the shared
/// `crate::terrain::art::prop_sprite` sprites.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum PropKind {
    Oak,
    AutumnOak,
    Pine,
    SnowPine,
    Acacia,
    JungleTree,
    DeadTree,
    Cactus,
    Rock,
    Bush,
    FlowerClump,
    GrassTuft,
    Reeds,
    Glowcap,
}

impl PropKind {
    pub const ALL: [PropKind; 14] = [
        PropKind::Oak,
        PropKind::AutumnOak,
        PropKind::Pine,
        PropKind::SnowPine,
        PropKind::Acacia,
        PropKind::JungleTree,
        PropKind::DeadTree,
        PropKind::Cactus,
        PropKind::Rock,
        PropKind::Bush,
        PropKind::FlowerClump,
        PropKind::GrassTuft,
        PropKind::Reeds,
        PropKind::Glowcap,
    ];

    pub const fn variant_count(self) -> u8 {
        match self {
            PropKind::Oak
            | PropKind::AutumnOak
            | PropKind::Pine
            | PropKind::SnowPine
            | PropKind::Acacia
            | PropKind::JungleTree
            | PropKind::DeadTree => 12,
            PropKind::Cactus => 8,
            PropKind::Bush => 6,
            PropKind::FlowerClump => 4,
            PropKind::GrassTuft => 6,
            PropKind::Reeds => 3,
            PropKind::Glowcap => 4,
            PropKind::Rock => 20,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            PropKind::Oak => "Oak",
            PropKind::AutumnOak => "Autumn Oak",
            PropKind::Pine => "Pine",
            PropKind::SnowPine => "Snow Pine",
            PropKind::Acacia => "Acacia",
            PropKind::JungleTree => "Jungle Tree",
            PropKind::DeadTree => "Dead Tree",
            PropKind::Cactus => "Cactus",
            PropKind::Rock => "Rock",
            PropKind::Bush => "Bush",
            PropKind::FlowerClump => "Flower Clump",
            PropKind::GrassTuft => "Grass Tuft",
            PropKind::Reeds => "Reeds",
            PropKind::Glowcap => "Glowcap",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PropWeight {
    pub kind: PropKind,
    pub weight: u32,
}

const fn w(kind: PropKind, weight: u32) -> PropWeight {
    PropWeight { kind, weight }
}

const MEADOW_PROPS: &[PropWeight] = &[
    w(PropKind::Oak, 3),
    w(PropKind::Bush, 3),
    w(PropKind::FlowerClump, 3),
    w(PropKind::GrassTuft, 2),
    w(PropKind::Rock, 1),
];
const AUTUMN_PROPS: &[PropWeight] = &[
    w(PropKind::AutumnOak, 6),
    w(PropKind::Bush, 3),
    w(PropKind::Rock, 1),
    w(PropKind::FlowerClump, 1),
];
const TAIGA_PROPS: &[PropWeight] = &[
    w(PropKind::Pine, 6),
    w(PropKind::Bush, 2),
    w(PropKind::Rock, 2),
    w(PropKind::DeadTree, 1),
];
const ALPINE_PROPS: &[PropWeight] = &[
    w(PropKind::SnowPine, 4),
    w(PropKind::Rock, 4),
    w(PropKind::DeadTree, 1),
];
const MARSH_PROPS: &[PropWeight] = &[
    w(PropKind::DeadTree, 3),
    w(PropKind::Reeds, 5),
    w(PropKind::Glowcap, 3),
    w(PropKind::Bush, 2),
];
const SAVANNA_PROPS: &[PropWeight] = &[
    w(PropKind::Acacia, 4),
    w(PropKind::GrassTuft, 4),
    w(PropKind::Bush, 2),
    w(PropKind::Rock, 1),
];
const DESERT_PROPS: &[PropWeight] = &[
    w(PropKind::Cactus, 5),
    w(PropKind::Rock, 4),
    w(PropKind::DeadTree, 1),
    w(PropKind::GrassTuft, 1),
];
const RAINFOREST_PROPS: &[PropWeight] = &[
    w(PropKind::JungleTree, 4),
    w(PropKind::Bush, 3),
    w(PropKind::Reeds, 2),
    w(PropKind::FlowerClump, 2),
    w(PropKind::Glowcap, 1),
];
const HIGHLAND_PROPS: &[PropWeight] = &[
    w(PropKind::Rock, 5),
    w(PropKind::Pine, 2),
    w(PropKind::GrassTuft, 2),
    w(PropKind::Bush, 1),
];

/// Complete visual description of one biome.
#[derive(Clone, Copy, Debug)]
pub struct BiomeDef {
    pub biome: Biome,
    pub name: &'static str,
    /// Ground tones, darkest → brightest: `[0]` lowland deep shade, `[1]` lowland
    /// base, `[2]` lowland light patch, `[3]` upland/plateau base, `[4]` upland light
    /// patch, `[5]` sunlit highlight / peak. Luminance strictly increases.
    pub ground: [Rgb; 6],
    /// Chunky stone wall palette (lit stone, body, shade, crevice, outline, sod/snow
    /// lip tones, glint accent).
    pub cliff: CliffPalette,
    /// Trail / path material palette.
    pub ramp: RampPalette,
    pub detail: DetailStyle,
    /// Blossom / bright accent used by detail stamps.
    pub detail_a: Rgb,
    /// Secondary accent used by detail stamps.
    pub detail_b: Rgb,
    pub props: &'static [PropWeight],
    /// Probability that one prop scatter cell (24×24 px) places a prop.
    pub prop_chance: f32,
    /// Min / max hanging lip thickness in wall rows.
    pub lip_depth: [u8; 2],
    /// Probability that a 64 px wall cell carries a dark cave-arch recess at its
    /// foot (tall walls only).
    pub cave_chance: f32,
}

const EMERALD_MEADOW: BiomeDef = BiomeDef {
    biome: Biome::EmeraldMeadow,
    name: "Emerald Meadow",
    ground: [
        [50, 98, 74],
        [70, 130, 82],
        [94, 158, 88],
        [118, 180, 92],
        [146, 202, 102],
        [184, 228, 128],
    ],
    cliff: CliffPalette {
        hi: [214, 198, 170],
        mid: [156, 142, 116],
        shadow: [102, 94, 88],
        deep: [60, 56, 64],
        outline: [38, 28, 28],
        lip_hi: [176, 226, 118],
        lip_mid: [108, 176, 90],
        lip_shadow: [56, 118, 78],
        accent: [236, 214, 158],
    },
    ramp: RampPalette {
        hi: [208, 188, 150],
        mid: [166, 140, 104],
        shadow: [112, 90, 70],
        edge: [78, 60, 46],
    },
    detail: DetailStyle::GrassTufts,
    detail_a: [252, 230, 142],
    detail_b: [246, 160, 182],
    props: MEADOW_PROPS,
    prop_chance: 0.042,
    lip_depth: [2, 3],
    cave_chance: 0.05,
};

const AUTUMN_WOODLAND: BiomeDef = BiomeDef {
    biome: Biome::AutumnWoodland,
    name: "Autumn Woodland",
    ground: [
        [88, 56, 44],
        [118, 76, 46],
        [150, 98, 50],
        [178, 120, 54],
        [206, 142, 64],
        [236, 180, 90],
    ],
    cliff: CliffPalette {
        hi: [218, 180, 126],
        mid: [164, 122, 86],
        shadow: [106, 80, 66],
        deep: [64, 46, 52],
        outline: [40, 28, 26],
        lip_hi: [238, 182, 82],
        lip_mid: [180, 120, 54],
        lip_shadow: [112, 72, 44],
        accent: [246, 200, 122],
    },
    ramp: RampPalette {
        hi: [222, 182, 128],
        mid: [174, 134, 88],
        shadow: [118, 86, 58],
        edge: [80, 56, 40],
    },
    detail: DetailStyle::LeafLitter,
    detail_a: [246, 162, 74],
    detail_b: [222, 96, 62],
    props: AUTUMN_PROPS,
    prop_chance: 0.088,
    lip_depth: [2, 3],
    cave_chance: 0.08,
};

const BOREAL_TAIGA: BiomeDef = BiomeDef {
    biome: Biome::BorealTaiga,
    name: "Boreal Taiga",
    ground: [
        [38, 74, 70],
        [52, 94, 80],
        [70, 116, 88],
        [92, 140, 96],
        [118, 166, 106],
        [154, 196, 130],
    ],
    cliff: CliffPalette {
        hi: [178, 186, 190],
        mid: [122, 134, 146],
        shadow: [76, 90, 108],
        deep: [48, 58, 78],
        outline: [44, 34, 28],
        lip_hi: [132, 186, 124],
        lip_mid: [74, 134, 98],
        lip_shadow: [42, 92, 80],
        accent: [206, 212, 198],
    },
    ramp: RampPalette {
        hi: [200, 184, 148],
        mid: [152, 136, 108],
        shadow: [96, 86, 78],
        edge: [60, 56, 54],
    },
    detail: DetailStyle::PineNeedles,
    detail_a: [132, 160, 118],
    detail_b: [150, 96, 62],
    props: TAIGA_PROPS,
    prop_chance: 0.092,
    lip_depth: [2, 4],
    cave_chance: 0.2,
};

const SNOWY_ALPINE: BiomeDef = BiomeDef {
    biome: Biome::SnowyAlpine,
    name: "Snowy Alpine",
    ground: [
        [124, 154, 194],
        [162, 188, 220],
        [194, 214, 236],
        [220, 232, 246],
        [240, 246, 252],
        [255, 255, 255],
    ],
    cliff: CliffPalette {
        hi: [196, 210, 234],
        mid: [128, 146, 178],
        shadow: [78, 94, 132],
        deep: [48, 60, 98],
        outline: [42, 34, 32],
        lip_hi: [255, 255, 255],
        lip_mid: [216, 232, 248],
        lip_shadow: [156, 186, 222],
        accent: [214, 236, 254],
    },
    ramp: RampPalette {
        hi: [228, 232, 238],
        mid: [180, 188, 198],
        shadow: [122, 132, 148],
        edge: [82, 92, 110],
    },
    detail: DetailStyle::SnowDrifts,
    detail_a: [186, 214, 248],
    detail_b: [255, 255, 255],
    props: ALPINE_PROPS,
    prop_chance: 0.035,
    lip_depth: [3, 5],
    cave_chance: 0.3,
};

const GLOAMFEN_MARSH: BiomeDef = BiomeDef {
    biome: Biome::GloamfenMarsh,
    name: "Gloamfen Marsh",
    ground: [
        [42, 66, 58],
        [58, 86, 64],
        [78, 106, 68],
        [98, 126, 74],
        [122, 148, 84],
        [156, 178, 108],
    ],
    cliff: CliffPalette {
        hi: [164, 138, 102],
        mid: [108, 90, 74],
        shadow: [66, 58, 58],
        deep: [40, 38, 46],
        outline: [40, 32, 24],
        lip_hi: [140, 176, 108],
        lip_mid: [88, 128, 80],
        lip_shadow: [50, 88, 68],
        accent: [150, 180, 118],
    },
    ramp: RampPalette {
        hi: [160, 140, 106],
        mid: [114, 96, 74],
        shadow: [72, 62, 52],
        edge: [46, 42, 40],
    },
    detail: DetailStyle::MarshTufts,
    detail_a: [184, 214, 152],
    detail_b: [120, 220, 190],
    props: MARSH_PROPS,
    prop_chance: 0.06,
    lip_depth: [2, 4],
    cave_chance: 0.12,
};

const SUNLIT_SAVANNA: BiomeDef = BiomeDef {
    biome: Biome::SunlitSavanna,
    name: "Sunlit Savanna",
    ground: [
        [116, 84, 44],
        [150, 112, 50],
        [180, 136, 56],
        [206, 162, 66],
        [232, 190, 84],
        [252, 222, 124],
    ],
    cliff: CliffPalette {
        hi: [238, 200, 144],
        mid: [186, 142, 96],
        shadow: [128, 92, 72],
        deep: [80, 56, 56],
        outline: [48, 32, 30],
        lip_hi: [250, 220, 108],
        lip_mid: [198, 156, 66],
        lip_shadow: [134, 100, 52],
        accent: [252, 226, 156],
    },
    ramp: RampPalette {
        hi: [232, 200, 144],
        mid: [188, 148, 98],
        shadow: [132, 98, 68],
        edge: [86, 62, 46],
    },
    detail: DetailStyle::DryGrass,
    detail_a: [252, 226, 140],
    detail_b: [238, 152, 74],
    props: SAVANNA_PROPS,
    prop_chance: 0.040,
    lip_depth: [2, 3],
    cave_chance: 0.12,
};

const SUNBAKED_DESERT: BiomeDef = BiomeDef {
    biome: Biome::SunbakedDesert,
    name: "Sunbaked Desert",
    ground: [
        [176, 118, 72],
        [206, 146, 86],
        [228, 170, 102],
        [244, 194, 122],
        [255, 218, 150],
        [255, 240, 190],
    ],
    cliff: CliffPalette {
        hi: [252, 214, 152],
        mid: [214, 156, 102],
        shadow: [158, 104, 80],
        deep: [104, 68, 64],
        outline: [62, 38, 36],
        lip_hi: [255, 240, 190],
        lip_mid: [242, 202, 134],
        lip_shadow: [210, 162, 100],
        accent: [255, 240, 192],
    },
    ramp: RampPalette {
        hi: [250, 224, 174],
        mid: [214, 178, 124],
        shadow: [158, 118, 86],
        edge: [102, 72, 56],
    },
    detail: DetailStyle::SandRipples,
    detail_a: [255, 236, 176],
    detail_b: [232, 158, 86],
    props: DESERT_PROPS,
    prop_chance: 0.026,
    lip_depth: [1, 2],
    cave_chance: 0.25,
};

const RAINFOREST: BiomeDef = BiomeDef {
    biome: Biome::Rainforest,
    name: "Rainforest",
    ground: [
        [22, 62, 56],
        [30, 84, 66],
        [42, 110, 74],
        [58, 136, 80],
        [82, 164, 90],
        [122, 194, 108],
    ],
    cliff: CliffPalette {
        hi: [152, 180, 108],
        mid: [98, 124, 82],
        shadow: [56, 78, 70],
        deep: [30, 46, 52],
        outline: [40, 30, 22],
        lip_hi: [140, 216, 112],
        lip_mid: [68, 156, 88],
        lip_shadow: [34, 96, 74],
        accent: [214, 234, 154],
    },
    ramp: RampPalette {
        hi: [182, 192, 134],
        mid: [132, 146, 98],
        shadow: [84, 96, 72],
        edge: [50, 58, 50],
    },
    detail: DetailStyle::JungleTufts,
    detail_a: [204, 244, 136],
    detail_b: [252, 140, 174],
    props: RAINFOREST_PROPS,
    prop_chance: 0.105,
    lip_depth: [3, 5],
    cave_chance: 0.25,
};

const HIGHLAND_ROCK: BiomeDef = BiomeDef {
    biome: Biome::HighlandRock,
    name: "Highland Rock",
    ground: [
        [82, 86, 94],
        [106, 108, 110],
        [130, 130, 128],
        [154, 152, 144],
        [182, 178, 164],
        [214, 208, 190],
    ],
    cliff: CliffPalette {
        hi: [208, 206, 198],
        mid: [146, 148, 154],
        shadow: [92, 96, 112],
        deep: [56, 60, 80],
        outline: [46, 36, 30],
        lip_hi: [162, 186, 118],
        lip_mid: [108, 138, 92],
        lip_shadow: [64, 90, 74],
        accent: [234, 228, 206],
    },
    ramp: RampPalette {
        hi: [218, 210, 194],
        mid: [170, 164, 154],
        shadow: [112, 110, 116],
        edge: [68, 66, 74],
    },
    detail: DetailStyle::RockLichen,
    detail_a: [200, 192, 136],
    detail_b: [138, 162, 116],
    props: HIGHLAND_PROPS,
    prop_chance: 0.045,
    lip_depth: [1, 3],
    cave_chance: 0.32,
};

static DEFS: [BiomeDef; Biome::COUNT] = [
    EMERALD_MEADOW,
    AUTUMN_WOODLAND,
    BOREAL_TAIGA,
    SNOWY_ALPINE,
    GLOAMFEN_MARSH,
    SUNLIT_SAVANNA,
    SUNBAKED_DESERT,
    RAINFOREST,
    HIGHLAND_ROCK,
];

/// Art data for a biome.
#[inline]
pub fn biome_def(biome: Biome) -> &'static BiomeDef {
    &DEFS[biome.index()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_biome_is_reachable_from_some_climate() {
        let mut seen = [false; Biome::COUNT];
        for ti in 0..=40 {
            for mi in 0..=40 {
                for ei in 0..=40 {
                    let t = ti as f32 / 40.0;
                    let m = mi as f32 / 40.0;
                    let e = ei as f32 / 40.0;
                    let b = Biome::from_climate(t, m, e);
                    seen[b.index()] = true;
                    for &wt in &[0.0f32, 0.5, 1.0] {
                        for &steep in &[0.0f32, 1.0] {
                            let w = biome_weights_coupled(t, m, e, steep, wt);
                            let mut best = 0usize;
                            for i in 1..Biome::COUNT {
                                if w[i] > w[best] {
                                    best = i;
                                }
                            }
                            seen[best] = true;
                        }
                    }
                }
            }
        }
        for (i, s) in seen.iter().enumerate() {
            assert!(*s, "biome {} unreachable from climate", Biome::ALL[i].name());
        }
    }

    #[test]
    fn biome_names_and_defs_match() {
        for b in Biome::ALL {
            assert_eq!(biome_def(b).biome, b);
            assert_eq!(biome_def(b).name, b.name());
            assert!(biome_def(b).props.iter().map(|p| p.weight).sum::<u32>() > 0);
        }
    }

    #[test]
    fn weights_are_normalised_smooth_and_match_from_climate() {
        for ti in 0..=40 {
            for mi in 0..=40 {
                for ei in 0..=40 {
                    let t = ti as f32 / 40.0;
                    let m = mi as f32 / 40.0;
                    let e = ei as f32 / 40.0;
                    let w = biome_weights(t, m, e);
                    let sum: f32 = w.iter().sum();
                    assert!((sum - 1.0).abs() < 1e-4, "weights sum {sum} at {t},{m},{e}");
                    assert!(w.iter().all(|&x| x >= 0.0));
                    let a = Biome::from_climate(t, m, e);
                    let (b, margin) = Biome::from_climate_margin(t, m, e);
                    assert_eq!(a, b);
                    assert!(margin >= 0.0 && margin.is_finite());
                    assert!(w[a.index()] > 0.0);
                    // Continuity: the soft bands are 2·CLIMATE_BAND wide, so a tiny
                    // shift (0.002 climate units, far below a band) must not move any
                    // weight by more than a soft fraction (no hard jumps).
                    let w2 = biome_weights(t + 0.002, m, e);
                    // The softmax box falloff and band overlays are all smooth; a
                    // 0.002-unit shift moves any weight by at most a few percent.
                    let lim = 0.10;
                    for i in 0..Biome::COUNT {
                        assert!((w[i] - w2[i]).abs() < lim, "weight jump at {t},{m},{e}");
                    }
                }
            }
        }
    }

    #[test]
    fn ground_ramps_get_lighter() {
        fn lum(c: Rgb) -> f32 {
            0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
        }
        for b in Biome::ALL {
            let g = biome_def(b).ground;
            for i in 0..5 {
                assert!(
                    lum(g[i + 1]) > lum(g[i]) + 8.0,
                    "{} tones {i}->{} not lighter enough: {:?}",
                    b.name(),
                    i + 1,
                    (lum(g[i]), lum(g[i + 1]))
                );
            }
        }
    }
}
