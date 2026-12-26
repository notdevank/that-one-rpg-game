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
    /// Ground ramp from dark (shaded patches) to accent (brightest sunlit clusters).
    pub ground: [Rgb; 4],
    /// Clean ground thresholds `[dark_max, light_min, clean_k]` on the painter's cluster
    /// field `0.5 + 0.54·(0.90·perlin(/160) + 0.10·perlin(/64))` (≈0.5 centre, ±0.15):
    /// below `dark_max` → dark patches (tone 0, e.g. 0.2665 ≈ 7% of the ground), above
    /// `light_min` → light patches (tone 2 with a 1 px tone 3 top rim, e.g. 0.6505 ≈ 17%);
    /// the rest is base tone 1. `clean_k` (px, 7.0) is the morphological clean-up radius:
    /// patches, dots and tendrils thinner than `2·clean_k + 1` px are removed in world
    /// space so only large clean shapes remain.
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
    /// Reserved: the clean painter paints no ground detail stamps (the ground is the
    /// flat cel tone map only); kept for data/API stability and future opt-in passes.
    pub detail_density: f32,
}

const EMERALD_MEADOW: BiomeDef = BiomeDef {
    biome: Biome::EmeraldMeadow,
    name: "Emerald Meadow",
    ground: [[66, 128, 70], [76, 146, 74], [104, 172, 82], [146, 198, 98]],
    tone_thresholds: [0.2665, 0.6505, 7.0],
    cliff: CliffPalette {
        hi: [190, 178, 150],
        mid: [134, 124, 104],
        shadow: [84, 80, 74],
        outline: [38, 36, 40],
        lip_hi: [136, 202, 100],
        lip_mid: [82, 152, 80],
        lip_shadow: [44, 98, 62],
        vine: [64, 122, 66],
        vine_hi: [118, 176, 88],
    },
    ramp: RampPalette {
        tread_hi: [228, 210, 166],
        tread: [180, 158, 116],
        riser: [112, 96, 74],
        outline: [44, 38, 36],
        edge: [88, 72, 54],
        accent: [252, 236, 184],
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
    ground: [[110, 74, 44], [128, 86, 46], [160, 106, 52], [198, 140, 64]],
    tone_thresholds: [0.2665, 0.6445, 7.0],
    cliff: CliffPalette {
        hi: [178, 140, 100],
        mid: [126, 94, 66],
        shadow: [78, 56, 46],
        outline: [40, 28, 28],
        lip_hi: [216, 160, 70],
        lip_mid: [164, 112, 48],
        lip_shadow: [104, 68, 40],
        vine: [96, 66, 44],
        vine_hi: [150, 104, 58],
    },
    ramp: RampPalette {
        tread_hi: [230, 188, 126],
        tread: [178, 132, 82],
        riser: [112, 76, 48],
        outline: [42, 28, 24],
        edge: [78, 52, 36],
        accent: [250, 224, 164],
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
    ground: [[46, 86, 76], [52, 98, 84], [76, 120, 92], [116, 146, 104]],
    tone_thresholds: [0.2665, 0.6505, 7.0],
    cliff: CliffPalette {
        hi: [146, 150, 144],
        mid: [100, 108, 112],
        shadow: [62, 72, 82],
        outline: [26, 32, 42],
        lip_hi: [100, 152, 104],
        lip_mid: [60, 110, 84],
        lip_shadow: [36, 76, 68],
        vine: [72, 60, 48],
        vine_hi: [116, 96, 68],
    },
    ramp: RampPalette {
        tread_hi: [190, 174, 136],
        tread: [138, 124, 96],
        riser: [82, 74, 66],
        outline: [30, 30, 36],
        edge: [62, 54, 46],
        accent: [214, 200, 158],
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
    ground: [[158, 184, 216], [212, 228, 243], [238, 246, 252], [252, 253, 255]],
    tone_thresholds: [0.2556, 0.6338, 7.0],
    cliff: CliffPalette {
        hi: [168, 178, 198],
        mid: [114, 124, 150],
        shadow: [70, 78, 106],
        outline: [28, 34, 52],
        lip_hi: [250, 253, 255],
        lip_mid: [206, 224, 242],
        lip_shadow: [150, 178, 212],
        vine: [150, 196, 232],
        vine_hi: [226, 242, 252],
    },
    ramp: RampPalette {
        tread_hi: [246, 250, 254],
        tread: [190, 206, 226],
        riser: [110, 126, 156],
        outline: [32, 40, 60],
        edge: [62, 74, 98],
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
    ground: [[52, 76, 56], [64, 90, 62], [86, 108, 66], [124, 136, 80]],
    tone_thresholds: [0.2771, 0.6569, 7.0],
    cliff: CliffPalette {
        hi: [134, 112, 82],
        mid: [90, 74, 58],
        shadow: [54, 48, 44],
        outline: [24, 28, 30],
        lip_hi: [118, 146, 92],
        lip_mid: [74, 110, 72],
        lip_shadow: [44, 78, 60],
        vine: [66, 96, 62],
        vine_hi: [124, 150, 96],
    },
    ramp: RampPalette {
        tread_hi: [172, 150, 112],
        tread: [118, 100, 76],
        riser: [68, 58, 50],
        outline: [26, 26, 28],
        edge: [50, 44, 40],
        accent: [170, 186, 124],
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
    ground: [[146, 114, 50], [168, 132, 56], [194, 156, 68], [222, 188, 92]],
    tone_thresholds: [0.2665, 0.6505, 7.0],
    cliff: CliffPalette {
        hi: [216, 176, 120],
        mid: [168, 122, 78],
        shadow: [112, 76, 58],
        outline: [48, 32, 30],
        lip_hi: [234, 194, 88],
        lip_mid: [186, 142, 56],
        lip_shadow: [132, 98, 44],
        vine: [140, 108, 52],
        vine_hi: [196, 158, 70],
    },
    ramp: RampPalette {
        tread_hi: [242, 208, 144],
        tread: [194, 150, 96],
        riser: [124, 88, 62],
        outline: [48, 34, 30],
        edge: [86, 62, 44],
        accent: [255, 232, 176],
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
    ground: [[172, 110, 70], [204, 144, 88], [234, 186, 116], [254, 226, 164]],
    tone_thresholds: [0.2556, 0.6390, 7.0],
    cliff: CliffPalette {
        hi: [240, 192, 126],
        mid: [198, 136, 86],
        shadow: [138, 84, 64],
        outline: [58, 34, 36],
        lip_hi: [252, 224, 162],
        lip_mid: [232, 186, 116],
        lip_shadow: [200, 150, 88],
        vine: [186, 128, 84],
        vine_hi: [242, 190, 124],
    },
    ramp: RampPalette {
        tread_hi: [254, 228, 172],
        tread: [220, 170, 110],
        riser: [152, 98, 70],
        outline: [56, 34, 32],
        edge: [96, 62, 46],
        accent: [255, 244, 204],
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
    ground: [[30, 90, 68], [36, 108, 74], [54, 134, 78], [102, 162, 84]],
    tone_thresholds: [0.2771, 0.6569, 7.0],
    cliff: CliffPalette {
        hi: [130, 152, 86],
        mid: [86, 108, 66],
        shadow: [46, 68, 56],
        outline: [18, 30, 34],
        lip_hi: [112, 192, 96],
        lip_mid: [54, 134, 76],
        lip_shadow: [28, 84, 64],
        vine: [42, 104, 64],
        vine_hi: [104, 166, 80],
    },
    ramp: RampPalette {
        tread_hi: [186, 204, 128],
        tread: [122, 148, 90],
        riser: [64, 86, 60],
        outline: [20, 30, 30],
        edge: [38, 54, 44],
        accent: [228, 240, 172],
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
    ground: [[116, 108, 94], [132, 126, 114], [154, 148, 134], [182, 174, 154]],
    tone_thresholds: [0.2665, 0.6505, 7.0],
    cliff: CliffPalette {
        hi: [178, 176, 172],
        mid: [124, 124, 132],
        shadow: [74, 76, 90],
        outline: [28, 30, 42],
        lip_hi: [140, 160, 106],
        lip_mid: [94, 120, 84],
        lip_shadow: [58, 80, 66],
        vine: [96, 112, 82],
        vine_hi: [150, 170, 110],
    },
    ramp: RampPalette {
        tread_hi: [218, 212, 196],
        tread: [164, 160, 148],
        riser: [100, 98, 100],
        outline: [32, 32, 42],
        edge: [66, 64, 70],
        accent: [244, 240, 224],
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
