//! Biome identities and their art data.
//!
//! A biome is pure data: ground tone ramp, cliff palette + skin, ramp palette + style,
//! ground detail style, prop palette, prop table and prop density. The painter and the
//! Bevy prop artist read only from [`BiomeDef`], so adding or re-tuning a biome never
//! touches the algorithms.
//!
//! Biomes are chosen from three continuous climate fields (temperature × moisture ×
//! elevation); every field comes from its own noise seed and coordinate offset.

use crate::props::{
    ALPINE_PROPS, AUTUMN_PROPS, DESERT_PROPS, HIGHLAND_PROPS, MARSH_PROPS, MEADOW_PROPS,
    PropWeight, RAINFOREST_PROPS, SAVANNA_PROPS, TAIGA_PROPS,
};

pub type Rgb = [u8; 3];

/// The nine climate-driven biomes.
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

    /// Pick a biome from continuous climate fields (all in `0..=1`).
    ///
    /// The table is deliberately readable:
    /// 1. High ground is a rock/snow elevation overlay (Highland Rock or Snowy Alpine).
    /// 2. Wet climates become rainforest / marsh / boreal bog depending on warmth.
    /// 3. Dry climates become desert / savanna / rocky slopes / snowy alpine.
    /// 4. The remaining mild climates follow a simple warmth ladder.
    pub fn from_climate(temperature: f32, moisture: f32, elevation: f32) -> Biome {
        // 1. Elevation overlay: rock and snow take over the highlands.
        if elevation >= 0.66 {
            return if temperature < 0.46 {
                Biome::SnowyAlpine
            } else {
                Biome::HighlandRock
            };
        }
        // 2. Wet climates.
        if moisture >= 0.64 {
            return if temperature >= 0.60 {
                Biome::Rainforest
            } else if temperature >= 0.40 {
                Biome::GloamfenMarsh
            } else {
                Biome::BorealTaiga
            };
        }
        // 3. Dry climates.
        if moisture <= 0.33 {
            return if temperature >= 0.70 {
                Biome::SunbakedDesert
            } else if temperature >= 0.56 {
                Biome::SunlitSavanna
            } else if temperature >= 0.40 {
                Biome::HighlandRock
            } else {
                Biome::SnowyAlpine
            };
        }
        // 4. Mild climates: a warmth ladder.
        if temperature < 0.28 {
            Biome::BorealTaiga
        } else if temperature < 0.44 {
            Biome::AutumnWoodland
        } else if temperature < 0.58 {
            Biome::EmeraldMeadow
        } else if temperature < 0.72 {
            Biome::SunlitSavanna
        } else if moisture < 0.50 {
            Biome::SunbakedDesert
        } else {
            Biome::SunlitSavanna
        }
    }
}

/// Cliff rock pattern family; the palette still decides the colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliffSkin {
    /// Earth and grey stone with grass sod lips.
    EarthRock,
    /// Warm brown rock with roots and moss.
    RootEarth,
    /// Cool blue-grey slate with pine-moss lips.
    TaigaSlate,
    /// Blue slate with a thick snow cap and icicles.
    SnowSlate,
    /// Dark wavy peat banks with hanging moss.
    PeatBank,
    /// Dry cracked clay.
    DryClay,
    /// Warm horizontal sandstone strata.
    Sandstone,
    /// Mossy root-strangled earth with vines.
    MossRoot,
    /// Angular grey granite blocks with chiselled faces.
    Granite,
}

/// Ramp (stair) construction style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RampStyle {
    EarthStone,
    Wood,
    RootEarth,
    FrozenStone,
    PeatPlank,
    Clay,
    SandstoneBlock,
    MossStone,
    GraniteStone,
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
    /// Rock shadow / cracks.
    pub shadow: Rgb,
    /// 1px dark outline (never pure black).
    pub outline: Rgb,
    /// Upper-material lip: brightest sunlit tone.
    pub lip_hi: Rgb,
    /// Upper-material lip: body tone.
    pub lip_mid: Rgb,
    /// Upper-material lip: shaded underside.
    pub lip_shadow: Rgb,
    /// Hanging vines / roots / icicles: body tone.
    pub vine: Rgb,
    /// Hanging vines / roots / icicles: lit tone.
    pub vine_hi: Rgb,
}

#[derive(Clone, Copy, Debug)]
pub struct RampPalette {
    /// Bright tread top (sunlit step edge).
    pub tread_hi: Rgb,
    /// Tread body.
    pub tread: Rgb,
    /// Vertical riser under the tread.
    pub riser: Rgb,
    /// 1px dark outline under each step and along the sides.
    pub outline: Rgb,
    /// Joints / grain / deep edge tone.
    pub edge: Rgb,
    /// Nails, snow glints, moss or gravel accents.
    pub accent: Rgb,
}

#[derive(Clone, Copy, Debug)]
pub struct PropPalette {
    pub leaf_hi: Rgb,
    pub leaf_mid: Rgb,
    pub leaf_shadow: Rgb,
    pub bark_hi: Rgb,
    pub bark_mid: Rgb,
    pub bark_shadow: Rgb,
    pub outline: Rgb,
    /// Blossoms, flowers, glowing caps, snow highlights.
    pub blossom_a: Rgb,
    /// Secondary blossom / accent (cones, berries, flowers).
    pub blossom_b: Rgb,
    pub rock_hi: Rgb,
    pub rock_mid: Rgb,
    pub rock_shadow: Rgb,
}

/// Complete data-driven description of one biome.
#[derive(Clone, Copy, Debug)]
pub struct BiomeDef {
    pub biome: Biome,
    pub name: &'static str,
    /// Pixel Crawler ground palette: the four exact colours the pack-tile ground paints
    /// most for this biome (the first three are the pack fill colours graded for the
    /// biome, the fourth their mid-tone shade). The painter reads the embedded Pixel
    /// Crawler tiles directly (`crate::pack`): biome -> pack material (grass / clay /
    /// snow / sand) + integer grading, tone patches and blob transitions. Sunbaked
    /// Desert uses these four tones as its dune ramp (`sand::sand_palette()`).
    pub ground: [Rgb; 4],
    /// Reserved (unused by the Pixel Crawler pack-tile painter; kept for data/API
    /// stability). Tone variation now comes from the pack tile set's bright/dark fills
    /// shaded by `pack::tone_level`; biome borders use pack blob transition tiles.
    pub tone_thresholds: [f32; 3],
    pub cliff: CliffPalette,
    pub ramp: RampPalette,
    pub props: &'static [PropWeight],
    /// Probability that a 4×4-cell scatter block places a prop (0..=1).
    pub prop_density: f32,
    pub prop_palette: PropPalette,
    pub skin: CliffSkin,
    pub ramp_style: RampStyle,
    pub detail: DetailStyle,
    /// Reserved (unused by the Pixel Crawler pack-tile painter; ground texture comes
    /// from the embedded pack tiles); kept for data/API stability.
    pub detail_density: f32,
}

const EMERALD_MEADOW: BiomeDef = BiomeDef {
    biome: Biome::EmeraldMeadow,
    name: "Emerald Meadow",
    ground: [[51, 121, 3], [50, 116, 4], [51, 118, 4], [47, 111, 3]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [224, 208, 168],
        mid: [180, 158, 118],
        shadow: [124, 100, 72],
        outline: [54, 34, 22],
        lip_hi: [110, 190, 40],
        lip_mid: [51, 121, 3],
        lip_shadow: [31, 90, 5],
        vine: [36, 106, 20],
        vine_hi: [110, 190, 40],
    },
    ramp: RampPalette {
        tread_hi: [242, 230, 196],
        tread: [202, 184, 138],
        riser: [136, 116, 84],
        outline: [54, 34, 22],
        edge: [92, 74, 50],
        accent: [255, 248, 220],
    },
    props: MEADOW_PROPS,
    prop_density: 0.30,
    prop_palette: PropPalette {
        leaf_hi: [130, 198, 96],
        leaf_mid: [74, 144, 72],
        leaf_shadow: [42, 92, 58],
        bark_hi: [142, 102, 68],
        bark_mid: [98, 68, 46],
        bark_shadow: [62, 42, 32],
        outline: [26, 34, 34],
        blossom_a: [250, 226, 140],
        blossom_b: [244, 150, 170],
        rock_hi: [190, 182, 162],
        rock_mid: [136, 128, 114],
        rock_shadow: [84, 80, 80],
    },
    skin: CliffSkin::EarthRock,
    ramp_style: RampStyle::EarthStone,
    detail: DetailStyle::GrassTufts,
    detail_density: 0.17,
};

const AUTUMN_WOODLAND: BiomeDef = BiomeDef {
    biome: Biome::AutumnWoodland,
    name: "Autumn Woodland",
    ground: [[171, 121, 26], [168, 116, 32], [171, 118, 32], [156, 111, 24]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [240, 176, 104],
        mid: [196, 116, 60],
        shadow: [128, 68, 38],
        outline: [56, 30, 18],
        lip_hi: [240, 178, 52],
        lip_mid: [196, 122, 30],
        lip_shadow: [122, 60, 16],
        vine: [112, 56, 24],
        vine_hi: [240, 178, 52],
    },
    ramp: RampPalette {
        tread_hi: [246, 188, 112],
        tread: [198, 124, 56],
        riser: [126, 68, 32],
        outline: [56, 30, 18],
        edge: [90, 44, 22],
        accent: [255, 220, 146],
    },
    props: AUTUMN_PROPS,
    prop_density: 0.50,
    prop_palette: PropPalette {
        leaf_hi: [238, 162, 66],
        leaf_mid: [204, 104, 48],
        leaf_shadow: [140, 60, 44],
        bark_hi: [136, 96, 62],
        bark_mid: [96, 64, 44],
        bark_shadow: [58, 38, 30],
        outline: [34, 22, 24],
        blossom_a: [250, 214, 112],
        blossom_b: [232, 86, 62],
        rock_hi: [182, 158, 130],
        rock_mid: [126, 108, 92],
        rock_shadow: [76, 64, 60],
    },
    skin: CliffSkin::RootEarth,
    ramp_style: RampStyle::Wood,
    detail: DetailStyle::LeafLitter,
    detail_density: 0.18,
};

const BOREAL_TAIGA: BiomeDef = BiomeDef {
    biome: Biome::BorealTaiga,
    name: "Boreal Taiga",
    ground: [[40, 118, 70], [39, 113, 82], [40, 115, 82], [37, 108, 64]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [178, 196, 214],
        mid: [124, 144, 166],
        shadow: [74, 92, 112],
        outline: [26, 34, 46],
        lip_hi: [86, 176, 138],
        lip_mid: [36, 104, 74],
        lip_shadow: [18, 60, 44],
        vine: [24, 78, 58],
        vine_hi: [86, 176, 138],
    },
    ramp: RampPalette {
        tread_hi: [216, 228, 240],
        tread: [148, 166, 188],
        riser: [88, 106, 128],
        outline: [26, 34, 46],
        edge: [56, 70, 90],
        accent: [242, 248, 255],
    },
    props: TAIGA_PROPS,
    prop_density: 0.50,
    prop_palette: PropPalette {
        leaf_hi: [104, 156, 110],
        leaf_mid: [56, 108, 86],
        leaf_shadow: [30, 68, 66],
        bark_hi: [126, 98, 72],
        bark_mid: [86, 64, 48],
        bark_shadow: [52, 38, 32],
        outline: [20, 28, 34],
        blossom_a: [230, 236, 214],
        blossom_b: [214, 140, 72],
        rock_hi: [164, 170, 168],
        rock_mid: [112, 120, 124],
        rock_shadow: [66, 74, 86],
    },
    skin: CliffSkin::TaigaSlate,
    ramp_style: RampStyle::RootEarth,
    detail: DetailStyle::PineNeedles,
    detail_density: 0.18,
};

const SNOWY_ALPINE: BiomeDef = BiomeDef {
    biome: Biome::SnowyAlpine,
    name: "Snowy Alpine",
    ground: [[220, 224, 239], [210, 219, 242], [203, 213, 241], [201, 205, 218]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [246, 250, 255],
        mid: [204, 218, 240],
        shadow: [140, 160, 196],
        outline: [34, 44, 66],
        lip_hi: [255, 255, 255],
        lip_mid: [223, 227, 237],
        lip_shadow: [150, 168, 198],
        vine: [164, 184, 214],
        vine_hi: [255, 255, 255],
    },
    ramp: RampPalette {
        tread_hi: [255, 255, 255],
        tread: [223, 227, 237],
        riser: [146, 164, 196],
        outline: [34, 44, 66],
        edge: [90, 112, 150],
        accent: [255, 255, 255],
    },
    props: ALPINE_PROPS,
    prop_density: 0.14,
    prop_palette: PropPalette {
        leaf_hi: [208, 228, 240],
        leaf_mid: [150, 180, 206],
        leaf_shadow: [94, 124, 154],
        bark_hi: [138, 118, 100],
        bark_mid: [94, 78, 70],
        bark_shadow: [56, 48, 52],
        outline: [24, 32, 50],
        blossom_a: [250, 252, 255],
        blossom_b: [130, 180, 228],
        rock_hi: [184, 192, 206],
        rock_mid: [126, 134, 154],
        rock_shadow: [76, 84, 108],
    },
    skin: CliffSkin::SnowSlate,
    ramp_style: RampStyle::FrozenStone,
    detail: DetailStyle::SnowDrifts,
    detail_density: 0.08,
};

const GLOAMFEN_MARSH: BiomeDef = BiomeDef {
    biome: Biome::GloamfenMarsh,
    name: "Gloamfen Marsh",
    ground: [[42, 87, 60], [41, 83, 74], [42, 85, 74], [38, 80, 55]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [190, 170, 118],
        mid: [134, 116, 76],
        shadow: [82, 72, 46],
        outline: [32, 30, 18],
        lip_hi: [106, 154, 74],
        lip_mid: [42, 87, 60],
        lip_shadow: [20, 48, 34],
        vine: [24, 56, 44],
        vine_hi: [106, 154, 74],
    },
    ramp: RampPalette {
        tread_hi: [222, 200, 140],
        tread: [160, 138, 86],
        riser: [98, 84, 50],
        outline: [32, 30, 18],
        edge: [64, 54, 30],
        accent: [128, 192, 94],
    },
    props: MARSH_PROPS,
    prop_density: 0.30,
    prop_palette: PropPalette {
        leaf_hi: [126, 146, 92],
        leaf_mid: [78, 104, 70],
        leaf_shadow: [44, 68, 56],
        bark_hi: [112, 100, 84],
        bark_mid: [76, 68, 60],
        bark_shadow: [44, 40, 40],
        outline: [22, 28, 30],
        blossom_a: [158, 230, 208],
        blossom_b: [255, 226, 122],
        rock_hi: [150, 150, 132],
        rock_mid: [102, 108, 100],
        rock_shadow: [62, 72, 70],
    },
    skin: CliffSkin::PeatBank,
    ramp_style: RampStyle::PeatPlank,
    detail: DetailStyle::MarshTufts,
    detail_density: 0.16,
};

const SUNLIT_SAVANNA: BiomeDef = BiomeDef {
    biome: Biome::SunlitSavanna,
    name: "Sunlit Savanna",
    ground: [[186, 152, 65], [182, 148, 62], [178, 142, 58], [170, 139, 59]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [242, 208, 142],
        mid: [196, 150, 88],
        shadow: [132, 92, 52],
        outline: [56, 34, 14],
        lip_hi: [232, 192, 80],
        lip_mid: [178, 141, 64],
        lip_shadow: [108, 78, 30],
        vine: [110, 76, 28],
        vine_hi: [232, 192, 80],
    },
    ramp: RampPalette {
        tread_hi: [255, 226, 168],
        tread: [216, 178, 104],
        riser: [140, 104, 56],
        outline: [56, 34, 14],
        edge: [104, 72, 30],
        accent: [255, 242, 196],
    },
    props: SAVANNA_PROPS,
    prop_density: 0.18,
    prop_palette: PropPalette {
        leaf_hi: [186, 198, 98],
        leaf_mid: [136, 152, 68],
        leaf_shadow: [84, 100, 52],
        bark_hi: [152, 114, 74],
        bark_mid: [104, 76, 52],
        bark_shadow: [64, 46, 36],
        outline: [38, 28, 26],
        blossom_a: [244, 214, 110],
        blossom_b: [232, 120, 70],
        rock_hi: [206, 176, 132],
        rock_mid: [150, 120, 88],
        rock_shadow: [96, 76, 62],
    },
    skin: CliffSkin::DryClay,
    ramp_style: RampStyle::Clay,
    detail: DetailStyle::DryGrass,
    detail_density: 0.10,
};

const SUNBAKED_DESERT: BiomeDef = BiomeDef {
    biome: Biome::SunbakedDesert,
    name: "Sunbaked Desert",
    // Deep slip-face shade → base → lit windward → crest highlight. Shared with the
    // procedural dune tone rule in `sand.rs` (see `sand_palette`).
    ground: [[163, 126, 92], [200, 154, 113], [237, 183, 134], [255, 206, 151]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [255, 224, 176],
        mid: [237, 183, 134],
        shadow: [190, 134, 92],
        outline: [74, 42, 20],
        lip_hi: [250, 216, 160],
        lip_mid: [226, 164, 108],
        lip_shadow: [176, 116, 74],
        vine: [124, 74, 34],
        vine_hi: [250, 216, 160],
    },
    ramp: RampPalette {
        tread_hi: [255, 232, 190],
        tread: [237, 193, 143],
        riser: [176, 126, 80],
        outline: [74, 42, 20],
        edge: [126, 84, 48],
        accent: [255, 246, 220],
    },
    props: DESERT_PROPS,
    prop_density: 0.10,
    prop_palette: PropPalette {
        leaf_hi: [140, 190, 102],
        leaf_mid: [86, 142, 82],
        leaf_shadow: [48, 96, 68],
        bark_hi: [186, 142, 96],
        bark_mid: [132, 96, 66],
        bark_shadow: [80, 58, 44],
        outline: [44, 28, 26],
        blossom_a: [248, 138, 154],
        blossom_b: [250, 214, 120],
        rock_hi: [232, 190, 132],
        rock_mid: [176, 126, 86],
        rock_shadow: [114, 78, 64],
    },
    skin: CliffSkin::Sandstone,
    ramp_style: RampStyle::SandstoneBlock,
    detail: DetailStyle::SandRipples,
    detail_density: 0.10,
};

const RAINFOREST: BiomeDef = BiomeDef {
    biome: Biome::Rainforest,
    name: "Rainforest",
    ground: [[33, 137, 30], [32, 131, 38], [33, 133, 38], [30, 125, 27]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [190, 208, 152],
        mid: [126, 150, 98],
        shadow: [66, 88, 56],
        outline: [24, 36, 20],
        lip_hi: [92, 208, 44],
        lip_mid: [33, 137, 30],
        lip_shadow: [14, 84, 18],
        vine: [20, 96, 24],
        vine_hi: [92, 208, 44],
    },
    ramp: RampPalette {
        tread_hi: [208, 232, 160],
        tread: [124, 172, 90],
        riser: [60, 106, 52],
        outline: [24, 36, 20],
        edge: [40, 74, 34],
        accent: [232, 248, 192],
    },
    props: RAINFOREST_PROPS,
    prop_density: 0.42,
    prop_palette: PropPalette {
        leaf_hi: [112, 188, 92],
        leaf_mid: [48, 132, 78],
        leaf_shadow: [24, 80, 66],
        bark_hi: [122, 98, 70],
        bark_mid: [82, 64, 48],
        bark_shadow: [48, 36, 32],
        outline: [16, 28, 30],
        blossom_a: [246, 132, 164],
        blossom_b: [250, 216, 118],
        rock_hi: [150, 160, 126],
        rock_mid: [100, 114, 94],
        rock_shadow: [58, 76, 66],
    },
    skin: CliffSkin::MossRoot,
    ramp_style: RampStyle::MossStone,
    detail: DetailStyle::JungleTufts,
    detail_density: 0.16,
};

const HIGHLAND_ROCK: BiomeDef = BiomeDef {
    biome: Biome::HighlandRock,
    name: "Highland Rock",
    ground: [[106, 137, 65], [104, 131, 74], [106, 134, 74], [97, 125, 59]],
    tone_thresholds: [-0.3405, 0.2124, 5.0],
    cliff: CliffPalette {
        hi: [208, 204, 190],
        mid: [156, 152, 140],
        shadow: [100, 98, 92],
        outline: [34, 30, 28],
        lip_hi: [196, 206, 130],
        lip_mid: [98, 112, 80],
        lip_shadow: [60, 72, 46],
        vine: [74, 88, 56],
        vine_hi: [196, 206, 130],
    },
    ramp: RampPalette {
        tread_hi: [232, 228, 216],
        tread: [178, 174, 164],
        riser: [116, 112, 106],
        outline: [34, 30, 28],
        edge: [76, 72, 68],
        accent: [248, 244, 234],
    },
    props: HIGHLAND_PROPS,
    prop_density: 0.18,
    prop_palette: PropPalette {
        leaf_hi: [134, 154, 110],
        leaf_mid: [88, 112, 86],
        leaf_shadow: [52, 72, 66],
        bark_hi: [130, 110, 92],
        bark_mid: [90, 74, 62],
        bark_shadow: [54, 44, 42],
        outline: [24, 28, 36],
        blossom_a: [222, 210, 132],
        blossom_b: [244, 244, 232],
        rock_hi: [190, 188, 180],
        rock_mid: [132, 132, 136],
        rock_shadow: [80, 82, 96],
    },
    skin: CliffSkin::Granite,
    ramp_style: RampStyle::GraniteStone,
    detail: DetailStyle::RockLichen,
    detail_density: 0.14,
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

/// Art and generation data for a biome.
#[inline]
pub fn biome_def(biome: Biome) -> &'static BiomeDef {
    &DEFS[biome.index()]
}

/// Art and generation data for a biome index byte (used by the painter's packed cells).
#[inline]
pub(crate) fn def_by_index(i: u8) -> &'static BiomeDef {
    &DEFS[(i as usize) % Biome::COUNT]
}
