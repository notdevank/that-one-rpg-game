"""R3 Rock Palette System — rich hue-shifted 6-tone stone ramps matched to the game world.

Every biome palette shifts temperature strongly from light to dark:
  - warm sunlit ivory / ochre / golden-sage highlights
  - grounded, muted-midtone primary stone (matching Pixel Crawler & V5.2 flora value range)
  - cool slate-blue / deep-umber / mossy-teal / plum-brown shadows
  - crisp 1px warm-umber-leaning outline (harmonizing with #281c0d flora/prop outlines)

Tones (0..5):
  0 = crevice (occlusion seams, overhangs, clefts)
  1 = deep    (core shadow planes facing away from sun)
  2 = shadow  (transition / shaded lower flank / steep front face)
  3 = mid     (primary stone body)
  4 = lit     (sunlit upper-left & top plateaus)
  5 = hi      (sparse crisp bevel catchlights on sharp sunlit ridges)
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Optional

RGB = tuple[int, int, int]


def _clamp(v: float) -> int:
    return max(0, min(255, int(round(v))))


def mix(a: RGB, b: RGB, t: float) -> RGB:
    return (
        _clamp(a[0] + (b[0] - a[0]) * t),
        _clamp(a[1] + (b[1] - a[1]) * t),
        _clamp(a[2] + (b[2] - a[2]) * t),
    )


def darken(c: RGB, t: float) -> RGB:
    return mix(c, (22, 16, 14), t)


def lighten(c: RGB, t: float) -> RGB:
    return mix(c, (255, 246, 218), t)


@dataclass(frozen=True)
class StoneRamp:
    crevice: RGB
    deep: RGB
    shadow: RGB
    mid: RGB
    lit: RGB
    hi: RGB
    outline: RGB

    @property
    def tones(self) -> tuple[RGB, RGB, RGB, RGB, RGB, RGB]:
        return (self.crevice, self.deep, self.shadow, self.mid, self.lit, self.hi)

    def tone(self, t: int) -> RGB:
        if t <= 0:
            return self.crevice
        if t == 1:
            return self.deep
        if t == 2:
            return self.shadow
        if t == 3:
            return self.mid
        if t == 4:
            return self.lit
        return self.hi


@dataclass(frozen=True)
class DressRamp:
    """4-tone organic dressing ramp (moss, snow, lichen, leaves, barnacles, sand, kelp)."""
    deep: RGB
    shadow: RGB
    mid: RGB
    hi: RGB

    def tone(self, t: int) -> RGB:
        if t <= 0:
            return self.deep
        if t == 1:
            return self.shadow
        if t == 2:
            return self.mid
        return self.hi


@dataclass(frozen=True)
class GemRamp:
    """6-tone translucent crystal / glowing mineral ramp."""
    deep: RGB
    shadow: RGB
    mid: RGB
    lit: RGB
    hi: RGB
    core: RGB
    outline: RGB

    def tone(self, t: int) -> RGB:
        if t <= 0:
            return self.deep
        if t == 1:
            return self.shadow
        if t == 2:
            return self.mid
        if t == 3:
            return self.lit
        if t == 4:
            return self.hi
        return self.core


# ---------------------------------------------------------------------------
# Unified warm-umber world outline anchor (#281c0d in docs/art-direction.md)
# ---------------------------------------------------------------------------
WORLD_UMBER: RGB = (40, 28, 13)


def _ol(base_deep: RGB, *, warm_bias: float = 0.52) -> RGB:
    """Dark hue-matched outline leaning warm-umber so rocks marry the V5.2 world."""
    mixed = mix(darken(base_deep, 0.36), WORLD_UMBER, warm_bias)
    # Keep slightly darker than crevice tone so silhouettes read cleanly at 1x
    return (_clamp(mixed[0] * 0.90), _clamp(mixed[1] * 0.90), _clamp(mixed[2] * 0.90))


def _sr(crevice: RGB, deep: RGB, shadow: RGB, mid: RGB, lit: RGB, hi: RGB,
        outline: Optional[RGB] = None, *, warm_ol: float = 0.52) -> StoneRamp:
    return StoneRamp(
        crevice=crevice,
        deep=deep,
        shadow=shadow,
        mid=mid,
        lit=lit,
        hi=hi,
        outline=outline if outline is not None else _ol(crevice, warm_bias=warm_ol),
    )


# ---------------------------------------------------------------------------
# Biome Stone Ramps — calibrated to sit harmoniously on game ground + V5.2 flora
# Notice: midtones sit lower than R2 (no chalky beige floating on grass!),
#         warm ochre/ivory top planes -> cool slate/umber/indigo deep planes.
# ---------------------------------------------------------------------------

# EmeraldMeadow: warm weathered limestone-granite (matches Pixel Crawler brown/grey warmth)
MEADOW_MAIN = _sr(
    (42, 34, 30), (62, 52, 48), (88, 79, 70), (124, 114, 96), (160, 149, 124), (196, 184, 152),
    outline=(34, 24, 15),
)
MEADOW_WARM = _sr(
    (44, 31, 24), (68, 48, 38), (98, 74, 56), (134, 106, 78), (168, 140, 104), (204, 176, 134),
    outline=(36, 23, 14),
)
MEADOW_SLATE = _sr(
    (36, 36, 40), (54, 56, 62), (78, 82, 86), (108, 112, 110), (144, 146, 138), (182, 182, 168),
    outline=(30, 25, 19),
)

# AutumnWoodland: warm russet-sandstone & rich ochre ironstone
AUTUMN_MAIN = _sr(
    (44, 29, 26), (68, 46, 40), (100, 72, 58), (138, 102, 76), (174, 138, 100), (210, 176, 130),
    outline=(36, 22, 14),
)
AUTUMN_WARM = _sr(
    (46, 28, 22), (74, 46, 36), (112, 72, 52), (150, 104, 70), (186, 138, 94), (218, 176, 126),
    outline=(38, 21, 13),
)
AUTUMN_DARK = _sr(
    (38, 28, 26), (56, 44, 40), (82, 66, 58), (114, 96, 82), (148, 128, 106), (184, 162, 134),
    outline=(30, 21, 15),
)

# BorealTaiga: cool blue-grey glacial granite shifting toward muted moss-slate
TAIGA_MAIN = _sr(
    (30, 36, 48), (48, 56, 72), (72, 84, 98), (104, 116, 126), (140, 150, 154), (178, 186, 182),
    outline=(26, 25, 22),
)
TAIGA_ALT = _sr(
    (36, 40, 48), (58, 64, 76), (86, 94, 104), (120, 128, 132), (156, 162, 158), (192, 196, 186),
    outline=(28, 26, 22),
)
TAIGA_DARK = _sr(
    (24, 30, 42), (40, 48, 62), (62, 72, 86), (90, 100, 110), (124, 134, 138), (160, 168, 168),
    outline=(22, 22, 20),
)

# SnowyAlpine: crisp glacial blue-slate (cool deep indigo shadows, bright sunlit frost tops)
ALPINE_MAIN = _sr(
    (32, 40, 64), (50, 62, 92), (76, 92, 124), (110, 128, 156), (152, 168, 192), (196, 208, 226),
    outline=(26, 27, 36), warm_ol=0.25,
)
ALPINE_ALT = _sr(
    (38, 46, 68), (60, 74, 104), (90, 106, 138), (126, 142, 168), (168, 182, 204), (210, 220, 234),
    outline=(28, 29, 38), warm_ol=0.25,
)
ALPINE_DARK = _sr(
    (26, 32, 54), (42, 52, 78), (64, 78, 108), (94, 110, 138), (132, 148, 174), (174, 188, 210),
    outline=(22, 23, 32), warm_ol=0.25,
)

# GloamfenMarsh: damp earthy bog-granite (olive-brown tops -> deep cool mire-slate)
MARSH_MAIN = _sr(
    (30, 32, 34), (48, 48, 48), (70, 68, 62), (98, 92, 78), (130, 120, 96), (162, 148, 118),
    outline=(24, 21, 15),
)
MARSH_ALT = _sr(
    (26, 30, 34), (42, 48, 48), (64, 68, 64), (90, 92, 82), (120, 120, 104), (152, 150, 128),
    outline=(22, 21, 16),
)
MARSH_DARK = _sr(
    (22, 28, 30), (36, 44, 42), (54, 64, 58), (78, 88, 76), (108, 116, 98), (138, 144, 122),
    outline=(20, 20, 15),
)

# SunlitSavanna: warm sun-baked ochre & terracotta granite (rich plum-umber shadows!)
SAVANNA_MAIN = _sr(
    (52, 34, 34), (82, 54, 48), (120, 82, 64), (158, 118, 84), (194, 154, 108), (226, 188, 138),
    outline=(42, 26, 16),
)
SAVANNA_ALT = _sr(
    (54, 32, 30), (84, 52, 44), (122, 78, 58), (160, 110, 76), (196, 144, 98), (226, 178, 126),
    outline=(42, 25, 16),
)
SAVANNA_DARK = _sr(
    (44, 30, 28), (68, 46, 40), (98, 68, 54), (132, 96, 72), (166, 128, 94), (198, 162, 122),
    outline=(36, 23, 15),
)

# SunbakedDesert: iconic layered canyon sandstone (warm cream-gold lit -> deep rust-violet shadows!)
DESERT_MAIN = _sr(
    (60, 36, 38), (94, 56, 50), (138, 88, 66), (178, 126, 86), (212, 164, 112), (240, 200, 144),
    outline=(48, 28, 18),
)
DESERT_RED = _sr(
    (58, 30, 34), (92, 48, 46), (134, 74, 58), (172, 102, 72), (206, 136, 94), (234, 170, 122),
    outline=(46, 23, 16),
)
DESERT_DARK = _sr(
    (50, 30, 30), (76, 46, 42), (110, 72, 56), (146, 102, 74), (180, 134, 96), (210, 168, 124),
    outline=(40, 24, 16),
)

# Rainforest: rich mossy-emerald & damp basaltic jungle stone
JUNGLE_MAIN = _sr(
    (22, 34, 38), (38, 54, 52), (58, 82, 68), (86, 114, 84), (120, 148, 104), (156, 182, 126),
    outline=(20, 24, 16),
)
JUNGLE_ALT = _sr(
    (26, 34, 38), (44, 54, 54), (66, 78, 70), (96, 106, 88), (130, 138, 112), (164, 170, 138),
    outline=(22, 24, 17),
)
JUNGLE_DARK = _sr(
    (18, 28, 34), (32, 46, 48), (50, 70, 62), (74, 96, 76), (104, 128, 92), (138, 160, 112),
    outline=(16, 22, 16),
)

# HighlandRock: bold crisp mountain granite (cool slate-blue shadows -> warm ivory peaks)
HIGHLAND_MAIN = _sr(
    (36, 38, 52), (56, 60, 76), (84, 88, 102), (118, 122, 130), (156, 158, 158), (194, 194, 186),
    outline=(28, 25, 22), warm_ol=0.35,
)
HIGHLAND_ALT = _sr(
    (32, 38, 54), (50, 58, 78), (76, 86, 106), (108, 118, 134), (146, 154, 164), (184, 190, 194),
    outline=(26, 25, 26), warm_ol=0.30,
)
HIGHLAND_DARK = _sr(
    (28, 32, 46), (44, 50, 66), (66, 74, 90), (94, 102, 114), (128, 134, 140), (164, 168, 168),
    outline=(24, 22, 22), warm_ol=0.30,
)

# Coastal: sun-bleached warm limestone + wet dark blue-slate intertidal band
COASTAL_MAIN = _sr(
    (40, 44, 54), (62, 66, 74), (96, 98, 98), (136, 134, 124), (178, 174, 156), (214, 208, 186),
    outline=(32, 27, 21),
)
COASTAL_GRANITE = _sr(
    (36, 42, 54), (56, 64, 78), (86, 94, 106), (124, 130, 134), (164, 166, 162), (200, 200, 190),
    outline=(28, 26, 24),
)
COASTAL_WET = _sr(
    (24, 30, 40), (38, 48, 60), (58, 70, 82), (82, 94, 104), (114, 124, 130), (148, 158, 158),
    outline=(20, 22, 22),
)
COASTAL_RED = _sr(
    (48, 32, 34), (76, 48, 46), (112, 74, 64), (150, 104, 84), (186, 138, 110), (218, 174, 140),
    outline=(38, 24, 18),
)

# Special geology
HOST_STONE = _sr(
    (34, 32, 42), (52, 50, 62), (76, 74, 84), (106, 102, 106), (140, 134, 130), (174, 166, 156),
    outline=(26, 22, 20),
)
HOST_DARK = _sr(
    (26, 26, 36), (42, 42, 54), (62, 62, 74), (88, 86, 96), (118, 114, 118), (150, 144, 144),
    outline=(20, 18, 20),
)
BASALT = _sr(
    (22, 22, 34), (36, 36, 52), (54, 54, 72), (78, 78, 96), (108, 108, 126), (146, 144, 164),
    outline=(16, 15, 22), warm_ol=0.18,
)
LAVA_CHAR = _sr(
    (18, 14, 22), (32, 26, 36), (48, 40, 52), (68, 58, 70), (96, 84, 92), (126, 112, 114),
    outline=(14, 10, 12), warm_ol=0.35,
)
METEOR_IRON = _sr(
    (26, 24, 38), (44, 42, 60), (68, 64, 86), (96, 92, 114), (132, 126, 148), (172, 166, 188),
    outline=(18, 16, 22), warm_ol=0.22,
)
WOOD_DRIFT = _sr(
    (42, 28, 20), (66, 46, 32), (98, 72, 50), (132, 102, 72), (166, 138, 102), (198, 174, 136),
    outline=(32, 21, 13),
)

# ---------------------------------------------------------------------------
# Dressing ramps (chunky V5.2-matched saturation & warm->cool shift)
# ---------------------------------------------------------------------------
MOSS_MEADOW = DressRamp((32, 58, 38), (50, 92, 48), (82, 132, 58), (128, 172, 78))
MOSS_TAIGA = DressRamp((26, 50, 44), (44, 78, 60), (68, 110, 74), (110, 148, 96))
MOSS_MARSH = DressRamp((28, 48, 38), (46, 76, 48), (74, 108, 62), (116, 144, 82))
MOSS_JUNGLE = DressRamp((18, 48, 34), (34, 84, 46), (62, 128, 56), (112, 172, 76))
MOSS_AUTUMN = DressRamp((36, 48, 30), (58, 76, 40), (88, 112, 52), (128, 148, 70))
LICHEN_HIGH = DressRamp((38, 52, 44), (62, 82, 62), (94, 118, 82), (134, 156, 106))
GRASS_DRY = DressRamp((78, 56, 30), (122, 88, 42), (168, 126, 56), (212, 176, 86))
SNOW_CAP = DressRamp((96, 124, 168), (144, 172, 210), (198, 216, 236), (242, 248, 255))
LEAF_GOLD = DressRamp((74, 44, 24), (122, 74, 30), (176, 116, 42), (226, 172, 66))
LEAF_ORANGE = DressRamp((70, 34, 22), (116, 54, 28), (168, 84, 38), (218, 128, 54))
LEAF_CRIMSON = DressRamp((58, 22, 26), (98, 34, 34), (148, 52, 44), (196, 84, 58))
BARNACLE = DressRamp((82, 76, 66), (128, 118, 100), (176, 166, 144), (222, 214, 192))
KELP = DressRamp((26, 42, 28), (44, 68, 38), (72, 100, 48), (108, 134, 64))
SAND_DRIFT = DressRamp((112, 84, 54), (156, 122, 76), (196, 162, 108), (228, 198, 144))
WATER_POOL = DressRamp((24, 72, 92), (44, 112, 132), (76, 158, 174), (146, 214, 218))
PATINA = DressRamp((24, 58, 56), (42, 92, 84), (68, 136, 116), (110, 180, 154))

# ---------------------------------------------------------------------------
# Ore & Crystal / Glow Ramps
# ---------------------------------------------------------------------------
ORE_IRON = GemRamp((46, 22, 18), (88, 38, 24), (138, 66, 36), (186, 104, 54), (226, 148, 84), (252, 204, 146), (32, 16, 12))
ORE_COPPER = GemRamp((54, 26, 18), (106, 52, 26), (168, 88, 40), (218, 136, 64), (246, 186, 110), (255, 228, 176), (36, 18, 12))
ORE_GOLD = GemRamp((68, 42, 12), (128, 82, 20), (192, 136, 36), (236, 188, 64), (254, 228, 118), (255, 250, 194), (44, 26, 10))
ORE_SILVER = GemRamp((38, 44, 62), (74, 86, 110), (126, 142, 170), (178, 194, 220), (224, 234, 248), (255, 255, 255), (24, 26, 38))
ORE_COAL = GemRamp((10, 10, 16), (22, 24, 34), (40, 44, 60), (72, 80, 104), (122, 136, 166), (196, 210, 236), (8, 8, 12))
ORE_AMBER = GemRamp((64, 30, 14), (124, 62, 22), (188, 108, 36), (236, 160, 62), (254, 208, 114), (255, 244, 190), (42, 20, 10))

CRYSTAL_CYAN = GemRamp((14, 52, 82), (24, 96, 138), (46, 154, 192), (98, 208, 232), (176, 240, 250), (242, 255, 255), (12, 26, 44))
CRYSTAL_AMETHYST = GemRamp((44, 20, 72), (82, 38, 126), (132, 72, 184), (184, 124, 228), (228, 190, 252), (252, 240, 255), (28, 12, 42))
CRYSTAL_EMERALD = GemRamp((12, 56, 40), (22, 104, 68), (46, 160, 98), (96, 214, 138), (174, 244, 196), (238, 255, 242), (10, 32, 24))
CRYSTAL_SAPPHIRE = GemRamp((18, 32, 88), (34, 62, 146), (62, 108, 204), (118, 168, 240), (188, 222, 255), (244, 252, 255), (12, 18, 48))
CRYSTAL_RUBY = GemRamp((68, 14, 30), (122, 22, 46), (186, 44, 66), (234, 98, 110), (255, 178, 180), (255, 238, 236), (42, 8, 18))
CRYSTAL_QUARTZ = GemRamp((76, 82, 104), (122, 130, 156), (168, 178, 204), (212, 222, 240), (240, 246, 255), (255, 255, 255), (36, 38, 56))
CRYSTAL_AMBER = ORE_AMBER

LAVA_GLOW = GemRamp((76, 20, 14), (144, 38, 18), (214, 78, 24), (248, 142, 40), (255, 204, 88), (255, 246, 188), (24, 10, 10))
RUNE_GLOW = GemRamp((24, 68, 66), (48, 118, 104), (86, 182, 152), (148, 230, 196), (214, 252, 234), (246, 255, 250), (16, 28, 30))


# ---------------------------------------------------------------------------
# Biome R3 Kit
# ---------------------------------------------------------------------------
@dataclass(frozen=True)
class BiomeKitR3:
    key: str
    main: StoneRamp
    alt: StoneRamp
    dark: StoneRamp
    cap: DressRamp          # primary top dressing (moss / snow / leaf / lichen)
    cap_alt: Optional[DressRamp]
    foot: str               # "moss" | "sand" | "snow" | "leaf" | "wet" | "bare" | "dry_grass"
    strata_strength: float  # natural horizontal bedding intensity
    ground: RGB             # preview swatch


BIOME_KITS: dict[str, BiomeKitR3] = {
    "EmeraldMeadow": BiomeKitR3(
        "EmeraldMeadow", MEADOW_MAIN, MEADOW_WARM, MEADOW_SLATE,
        MOSS_MEADOW, GRASS_DRY, "moss", 0.22, (74, 114, 70),
    ),
    "AutumnWoodland": BiomeKitR3(
        "AutumnWoodland", AUTUMN_MAIN, AUTUMN_WARM, AUTUMN_DARK,
        LEAF_ORANGE, LEAF_GOLD, "leaf", 0.26, (92, 64, 42),
    ),
    "BorealTaiga": BiomeKitR3(
        "BorealTaiga", TAIGA_MAIN, TAIGA_ALT, TAIGA_DARK,
        MOSS_TAIGA, LICHEN_HIGH, "moss", 0.28, (54, 78, 70),
    ),
    "SnowyAlpine": BiomeKitR3(
        "SnowyAlpine", ALPINE_MAIN, ALPINE_ALT, ALPINE_DARK,
        SNOW_CAP, LICHEN_HIGH, "snow", 0.24, (148, 168, 192),
    ),
    "GloamfenMarsh": BiomeKitR3(
        "GloamfenMarsh", MARSH_MAIN, MARSH_ALT, MARSH_DARK,
        MOSS_MARSH, LICHEN_HIGH, "moss", 0.20, (56, 72, 56),
    ),
    "SunlitSavanna": BiomeKitR3(
        "SunlitSavanna", SAVANNA_MAIN, SAVANNA_ALT, SAVANNA_DARK,
        GRASS_DRY, LICHEN_HIGH, "dry_grass", 0.42, (138, 112, 62),
    ),
    "SunbakedDesert": BiomeKitR3(
        "SunbakedDesert", DESERT_MAIN, DESERT_RED, DESERT_DARK,
        SAND_DRIFT, None, "sand", 0.65, (186, 152, 98),
    ),
    "Rainforest": BiomeKitR3(
        "Rainforest", JUNGLE_MAIN, JUNGLE_ALT, JUNGLE_DARK,
        MOSS_JUNGLE, MOSS_MEADOW, "moss", 0.30, (42, 86, 58),
    ),
    "HighlandRock": BiomeKitR3(
        "HighlandRock", HIGHLAND_MAIN, HIGHLAND_ALT, HIGHLAND_DARK,
        LICHEN_HIGH, MOSS_TAIGA, "bare", 0.34, (108, 112, 116),
    ),
    "Coastal": BiomeKitR3(
        "Coastal", COASTAL_MAIN, COASTAL_GRANITE, COASTAL_RED,
        KELP, BARNACLE, "wet", 0.46, (184, 166, 122),
    ),
    "Special": BiomeKitR3(
        "Special", HOST_STONE, HOST_DARK, BASALT,
        MOSS_MEADOW, LICHEN_HIGH, "bare", 0.28, (58, 60, 74),
    ),
}
