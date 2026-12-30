"""R1 Rock / Boulder / Giant Formation palette anchors.

Every biome ramp is derived from the live ``CliffPalette`` anchors in
``crates/terrain_smooth/src/biome.rs`` (hi / mid / shadow / deep / outline),
with a slightly darker ``deep`` where needed so pale stone keeps a genuinely
dark side on bright sand / snow.  All colour work is hue-shifted 5-tone
(deep -> shadow -> mid -> hi -> 1px bevel highlight) plus a warm-umber outline.

This module is project-owned art data -- no pixels are sampled from any pack.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Optional

RGB = tuple[int, int, int]


# ---------------------------------------------------------------------------
# helpers
# ---------------------------------------------------------------------------
def _clamp(v: float) -> int:
    return max(0, min(255, int(round(v))))


def mix(a: RGB, b: RGB, t: float) -> RGB:
    return (
        _clamp(a[0] + (b[0] - a[0]) * t),
        _clamp(a[1] + (b[1] - a[1]) * t),
        _clamp(a[2] + (b[2] - a[2]) * t),
    )


def lighten(c: RGB, t: float) -> RGB:
    return mix(c, (255, 248, 230), t)


def darken(c: RGB, t: float) -> RGB:
    return mix(c, (16, 14, 22), t)


@dataclass(frozen=True)
class Ramp:
    """5-tone stone ramp + outline.  ``tones`` = (deep, shadow, mid, hi, bevel)."""

    deep: RGB
    shadow: RGB
    mid: RGB
    hi: RGB
    bevel: RGB
    outline: RGB

    @property
    def tones(self) -> tuple[RGB, RGB, RGB, RGB, RGB]:
        return (self.deep, self.shadow, self.mid, self.hi, self.bevel)

    def tone(self, t: int) -> RGB:
        if t <= 0:
            return self.deep
        if t == 1:
            return self.shadow
        if t == 2:
            return self.mid
        if t == 3:
            return self.hi
        return self.bevel


@dataclass(frozen=True)
class Cap:
    """3-4 tone chunky cap/tuft material (hi, mid, shadow, deep)."""

    hi: RGB
    mid: RGB
    shadow: RGB
    deep: RGB


def stone(
    hi: RGB,
    mid: RGB,
    shadow: RGB,
    deep: RGB,
    outline: RGB,
    *,
    bevel: Optional[RGB] = None,
    bevel_t: float = 0.30,
    deepen: float = 0.0,
) -> Ramp:
    """Build a rock ramp from CliffPalette anchors.

    ``deepen`` optionally pulls the deepest face tone a little darker (keeps a
    genuinely dark side on pale desert / savanna / alpine stone).
    """
    d = darken(deep, deepen) if deepen else deep
    b = bevel if bevel is not None else lighten(hi, bevel_t)
    return Ramp(deep=d, shadow=shadow, mid=mid, hi=hi, bevel=b, outline=outline)


def cap_from(hi: RGB, mid: RGB, shadow: RGB, deep: Optional[RGB] = None) -> Cap:
    return Cap(hi=hi, mid=mid, shadow=shadow, deep=deep if deep is not None else darken(shadow, 0.35))


# ---------------------------------------------------------------------------
# biome ramps (CliffPalette anchors from crates/terrain_smooth/src/biome.rs)
# ---------------------------------------------------------------------------
MEADOW_BASE = stone(
    (214, 198, 170), (156, 142, 116), (102, 94, 88), (56, 52, 62), (38, 28, 28)
)
MEADOW_ALT = stone(
    (194, 192, 180), (140, 138, 128), (88, 88, 92), (48, 48, 60), (32, 28, 32)
)
MEADOW_DARK = stone(
    (160, 162, 168), (112, 116, 124), (70, 74, 88), (38, 42, 58), (26, 26, 34)
)

AUTUMN_BASE = stone(
    (218, 180, 126), (164, 122, 86), (106, 80, 66), (58, 42, 50), (40, 28, 26)
)
AUTUMN_ALT = stone(
    (194, 168, 140), (138, 112, 92), (86, 72, 64), (48, 40, 46), (34, 26, 26)
)
AUTUMN_DARK = stone(
    (160, 142, 122), (110, 94, 84), (70, 62, 60), (40, 36, 44), (28, 24, 26)
)

TAIGA_BASE = stone(
    (178, 186, 190), (122, 134, 146), (76, 90, 108), (42, 52, 72), (26, 30, 42)
)
TAIGA_ALT = stone(
    (204, 206, 202), (146, 154, 160), (92, 102, 118), (52, 62, 82), (28, 34, 46)
)
TAIGA_DARK = stone(
    (140, 150, 160), (92, 104, 120), (56, 68, 88), (32, 42, 60), (22, 28, 40)
)

ALPINE_BASE = stone(
    (180, 196, 224), (112, 130, 166), (66, 82, 122), (36, 48, 86), (28, 34, 54),
    deepen=0.08,
)
ALPINE_ALT = stone(
    (198, 212, 236), (130, 148, 180), (80, 96, 134), (42, 54, 92), (28, 34, 54)
)
ALPINE_DARK = stone(
    (144, 158, 188), (90, 106, 140), (54, 68, 104), (28, 38, 68), (20, 26, 42)
)

MARSH_BASE = stone(
    (164, 138, 102), (108, 90, 74), (66, 58, 58), (36, 34, 44), (24, 26, 30)
)
MARSH_ALT = stone(
    (140, 134, 118), (92, 88, 80), (56, 56, 58), (30, 32, 40), (20, 22, 28)
)
MARSH_DARK = stone(
    (118, 122, 110), (76, 82, 76), (46, 52, 54), (26, 32, 38), (18, 22, 26)
)

SAVANNA_BASE = stone(
    (238, 200, 144), (186, 142, 96), (128, 92, 72), (68, 46, 50), (48, 32, 30),
    deepen=0.12,
)
SAVANNA_ALT = stone(
    (234, 184, 128), (178, 124, 84), (118, 80, 64), (62, 40, 44), (44, 28, 26)
)
SAVANNA_DARK = stone(
    (190, 156, 118), (136, 102, 76), (86, 62, 52), (46, 32, 38), (34, 24, 24)
)

DESERT_BASE = stone(
    (252, 214, 152), (214, 156, 102), (158, 104, 80), (84, 54, 56), (62, 38, 36),
    deepen=0.10,
)
DESERT_RED = stone(
    (238, 164, 104), (192, 112, 76), (132, 76, 62), (74, 42, 46), (56, 30, 30)
)
DESERT_DARK = stone(
    (206, 162, 118), (152, 108, 80), (98, 68, 60), (52, 36, 42), (40, 26, 28)
)

JUNGLE_BASE = stone(
    (152, 180, 108), (98, 124, 82), (56, 78, 70), (26, 42, 50), (16, 26, 30)
)
JUNGLE_ALT = stone(
    (176, 178, 136), (116, 124, 98), (68, 80, 74), (32, 44, 52), (18, 26, 30)
)
JUNGLE_DARK = stone(
    (120, 142, 100), (76, 98, 78), (44, 64, 62), (22, 36, 44), (14, 22, 26)
)

HIGHLAND_BASE = stone(
    (208, 206, 198), (146, 148, 154), (92, 96, 112), (50, 54, 76), (24, 26, 38)
)
HIGHLAND_ALT = stone(
    (184, 194, 206), (124, 136, 154), (76, 88, 110), (40, 50, 74), (22, 26, 40)
)
HIGHLAND_DARK = stone(
    (152, 160, 172), (100, 110, 128), (62, 72, 92), (32, 40, 60), (18, 22, 34)
)

COASTAL_BASE = stone(
    (228, 222, 202), (178, 170, 152), (118, 118, 116), (60, 66, 80), (28, 32, 42),
    deepen=0.08,
)
COASTAL_GRANITE = stone(
    (214, 212, 204), (160, 164, 168), (104, 112, 126), (52, 62, 82), (26, 32, 44)
)
COASTAL_WET = stone(
    (152, 162, 170), (102, 114, 126), (62, 74, 92), (34, 42, 60), (16, 22, 32)
)
COASTAL_RED = stone(
    (226, 176, 132), (176, 118, 90), (116, 76, 70), (62, 42, 50), (36, 26, 30)
)

# ---------------------------------------------------------------------------
# special geology ramps
# ---------------------------------------------------------------------------
HOST_ROCK = stone(
    (176, 168, 160), (120, 114, 116), (74, 72, 84), (42, 44, 58), (22, 22, 32)
)
HOST_DARK = stone(
    (140, 134, 140), (94, 90, 100), (58, 56, 70), (32, 34, 46), (18, 18, 28)
)
BASALT = stone(
    (126, 122, 136), (84, 82, 100), (50, 50, 68), (28, 28, 44), (12, 12, 20),
    bevel=(182, 176, 202),
)
BASALT_LIGHT = stone(
    (152, 148, 164), (104, 102, 122), (64, 64, 84), (36, 36, 54), (14, 14, 24),
    bevel=(196, 190, 214),
)
BARK_DRIFT = Ramp((58, 42, 34), (96, 72, 54), (142, 114, 82), (192, 166, 126), (224, 206, 170), (34, 26, 22))
LAVA_BASALT = stone(
    (96, 88, 100), (62, 56, 70), (38, 34, 48), (20, 18, 28), (8, 8, 14),
    bevel=(138, 128, 148),
)
METERORITE = stone(
    (150, 144, 166), (102, 98, 122), (64, 62, 86), (36, 36, 58), (14, 14, 22),
    bevel=(208, 202, 232),
)

# ---------------------------------------------------------------------------
# caps / foliage / snow / lichen / coastal dressing
# ---------------------------------------------------------------------------
MOSS_MEADOW = cap_from((176, 216, 122), (108, 170, 92), (58, 118, 80), (32, 72, 60))
MOSS_TAIGA = cap_from((140, 186, 128), (80, 136, 100), (46, 94, 82), (26, 60, 58))
MOSS_MARSH = cap_from((140, 172, 108), (86, 126, 82), (50, 86, 70), (30, 56, 52))
MOSS_JUNGLE = cap_from((144, 210, 114), (70, 152, 88), (36, 96, 76), (18, 58, 52))
LICHEN_HIGHLAND = cap_from((162, 182, 124), (108, 132, 98), (64, 86, 76), (40, 58, 54))
LICHEN_TAIGA = cap_from((150, 180, 130), (96, 130, 100), (58, 88, 80), (34, 58, 56))
MOSS_AUTUMN = cap_from((136, 162, 88), (88, 116, 64), (52, 78, 54), (32, 50, 40))
GRASS_DRY = cap_from((252, 224, 112), (200, 160, 68), (136, 102, 54), (86, 64, 40))
GRASS_MEADOW = cap_from((188, 218, 118), (120, 170, 88), (66, 116, 72), (38, 76, 54))
SNOW = cap_from((255, 255, 255), (212, 228, 246), (140, 172, 214), (88, 120, 176))

LEAF_GOLD = cap_from((248, 200, 92), (194, 132, 54), (124, 78, 44), (78, 48, 36))
LEAF_ORANGE = cap_from((242, 150, 62), (178, 98, 44), (112, 60, 40), (70, 38, 30))
LEAF_CRIMSON = cap_from((216, 94, 60), (156, 58, 44), (98, 36, 38), (58, 22, 26))
LEAF_DARK = cap_from((140, 118, 72), (92, 74, 50), (58, 46, 38), (36, 28, 28))

BARNACLE = cap_from((246, 240, 220), (200, 190, 164), (140, 128, 108), (82, 78, 72))
KELP = cap_from((136, 156, 80), (88, 112, 58), (50, 68, 44), (30, 44, 34))
SAND = cap_from((242, 228, 188), (208, 186, 138), (160, 136, 96), (104, 86, 62))
TIDEPOOL_WATER = cap_from((176, 228, 226), (88, 170, 180), (48, 120, 138), (28, 78, 98))
TIDEPOOL_WATER_DEEP = cap_from((96, 186, 196), (52, 128, 146), (30, 86, 108), (20, 58, 80))
FLOWER_WHITE = cap_from((254, 250, 236), (216, 210, 190), (160, 156, 144), (96, 94, 92))
FLOWER_YELLOW = cap_from((255, 230, 120), (238, 186, 66), (176, 126, 46), (110, 74, 36))

# ---------------------------------------------------------------------------
# ores & crystals
# ---------------------------------------------------------------------------
ORE_IRON = Ramp((84, 40, 30), (138, 70, 42), (196, 112, 62), (238, 164, 100), (252, 214, 164), (40, 22, 18))
ORE_COPPER = Ramp((104, 54, 28), (176, 102, 50), (232, 154, 80), (252, 206, 140), (255, 234, 190), (48, 26, 16))
ORE_GOLD = Ramp((132, 86, 24), (206, 152, 44), (248, 206, 84), (255, 232, 128), (255, 248, 200), (56, 36, 12))
ORE_SILVER = Ramp((76, 86, 108), (132, 146, 172), (196, 210, 232), (232, 240, 250), (255, 255, 255), (30, 34, 48))
ORE_COAL = Ramp((12, 12, 18), (30, 32, 42), (60, 66, 84), (116, 128, 154), (206, 218, 240), (6, 6, 10))
ORE_AMBER = Ramp((126, 68, 26), (198, 118, 42), (246, 172, 74), (255, 214, 128), (255, 244, 194), (54, 30, 14))
PATINA = cap_from((128, 190, 162), (78, 144, 124), (44, 98, 92), (28, 66, 66))


@dataclass(frozen=True)
class CrystalRamp:
    deep: RGB
    shadow: RGB
    mid: RGB
    hi: RGB
    bevel: RGB
    outline: RGB
    glint: RGB

    @property
    def tones(self) -> tuple[RGB, RGB, RGB, RGB, RGB]:
        return (self.deep, self.shadow, self.mid, self.hi, self.bevel)

    def tone(self, t: int) -> RGB:
        if t <= 0:
            return self.deep
        if t == 1:
            return self.shadow
        if t == 2:
            return self.mid
        if t == 3:
            return self.hi
        return self.bevel


CRYSTAL_AMETHYST = CrystalRamp((62, 32, 94), (116, 62, 162), (176, 116, 216), (226, 186, 250), (250, 238, 255), (28, 14, 48), (255, 250, 255))
CRYSTAL_CYAN = CrystalRamp((20, 72, 104), (36, 132, 166), (88, 198, 220), (176, 238, 246), (238, 254, 255), (10, 32, 54), (250, 255, 255))
CRYSTAL_EMERALD = CrystalRamp((18, 80, 56), (34, 142, 90), (90, 208, 134), (176, 244, 202), (236, 255, 238), (8, 38, 30), (248, 255, 248))
CRYSTAL_SAPPHIRE = CrystalRamp((26, 48, 114), (48, 90, 178), (110, 158, 232), (184, 220, 252), (240, 250, 255), (12, 22, 58), (252, 254, 255))
CRYSTAL_RUBY = CrystalRamp((92, 20, 40), (162, 34, 60), (232, 84, 102), (255, 176, 180), (255, 238, 234), (48, 8, 22), (255, 250, 248))
CRYSTAL_AMBER = CrystalRamp((126, 68, 26), (198, 118, 42), (246, 172, 74), (255, 214, 128), (255, 244, 194), (54, 30, 14), (255, 250, 224))
CRYSTAL_QUARTZ = CrystalRamp((104, 110, 132), (160, 170, 194), (214, 224, 242), (244, 249, 255), (255, 255, 255), (44, 48, 66), (255, 255, 255))

RUNESTONE_GLOW = Ramp((40, 92, 84), (86, 164, 138), (150, 226, 190), (222, 254, 236), (244, 255, 248), (16, 28, 32))
LAVA_GLOW = Ramp((112, 34, 18), (198, 68, 26), (250, 136, 42), (255, 202, 86), (255, 242, 176), (24, 10, 10))

# ---------------------------------------------------------------------------
# Biome style bundles
# ---------------------------------------------------------------------------
@dataclass(frozen=True)
class BiomeStyle:
    key: str
    short: str
    base: Ramp
    alt: Ramp
    dark: Ramp
    caps: dict[str, Cap]
    ground: RGB            # preview ground swatch (biome ground)
    stripe: RGB            # preview label strip
    water: Optional[Cap] = None
    sand: Optional[Cap] = None
    barnacle: Optional[Cap] = None
    kelp: Optional[Cap] = None
    flowers: tuple[Cap, ...] = ()


STYLES: dict[str, BiomeStyle] = {
    "EmeraldMeadow": BiomeStyle(
        key="EmeraldMeadow", short="meadow", base=MEADOW_BASE, alt=MEADOW_ALT, dark=MEADOW_DARK,
        caps={"moss": MOSS_MEADOW, "grass": GRASS_MEADOW, "leaf": MOSS_AUTUMN},
        ground=(84, 122, 80), stripe=(42, 64, 42),
        flowers=(FLOWER_WHITE, FLOWER_YELLOW),
    ),
    "AutumnWoodland": BiomeStyle(
        key="AutumnWoodland", short="autumn", base=AUTUMN_BASE, alt=AUTUMN_ALT, dark=AUTUMN_DARK,
        caps={"leaf_gold": LEAF_GOLD, "leaf_orange": LEAF_ORANGE, "leaf_crimson": LEAF_CRIMSON,
              "moss": MOSS_AUTUMN, "grass": GRASS_MEADOW, "leaf": LEAF_DARK},
        ground=(112, 82, 58), stripe=(62, 42, 30),
    ),
    "BorealTaiga": BiomeStyle(
        key="BorealTaiga", short="taiga", base=TAIGA_BASE, alt=TAIGA_ALT, dark=TAIGA_DARK,
        caps={"moss": MOSS_TAIGA, "lichen": LICHEN_TAIGA, "grass": MOSS_TAIGA},
        ground=(62, 92, 82), stripe=(32, 48, 44),
    ),
    "SnowyAlpine": BiomeStyle(
        key="SnowyAlpine", short="alpine", base=ALPINE_BASE, alt=ALPINE_ALT, dark=ALPINE_DARK,
        caps={"snow": SNOW, "lichen": LICHEN_HIGHLAND, "grass": LICHEN_TAIGA},
        ground=(178, 198, 222), stripe=(92, 112, 142),
    ),
    "GloamfenMarsh": BiomeStyle(
        key="GloamfenMarsh", short="marsh", base=MARSH_BASE, alt=MARSH_ALT, dark=MARSH_DARK,
        caps={"moss": MOSS_MARSH, "grass": MOSS_MARSH},
        ground=(62, 86, 72), stripe=(32, 46, 40),
    ),
    "SunlitSavanna": BiomeStyle(
        key="SunlitSavanna", short="savanna", base=SAVANNA_BASE, alt=SAVANNA_ALT, dark=SAVANNA_DARK,
        caps={"grass": GRASS_DRY, "moss": MOSS_AUTUMN},
        ground=(170, 136, 66), stripe=(88, 64, 32),
    ),
    "SunbakedDesert": BiomeStyle(
        key="SunbakedDesert", short="desert", base=DESERT_BASE, alt=DESERT_RED, dark=DESERT_DARK,
        caps={"grass": GRASS_DRY, "moss": MOSS_AUTUMN},
        ground=(204, 168, 114), stripe=(108, 78, 50),
    ),
    "Rainforest": BiomeStyle(
        key="Rainforest", short="rainforest", base=JUNGLE_BASE, alt=JUNGLE_ALT, dark=JUNGLE_DARK,
        caps={"moss": MOSS_JUNGLE, "grass": MOSS_JUNGLE},
        ground=(46, 96, 68), stripe=(22, 48, 36),
    ),
    "HighlandRock": BiomeStyle(
        key="HighlandRock", short="highland", base=HIGHLAND_BASE, alt=HIGHLAND_ALT, dark=HIGHLAND_DARK,
        caps={"lichen": LICHEN_HIGHLAND, "moss": LICHEN_HIGHLAND, "grass": LICHEN_TAIGA},
        ground=(122, 126, 130), stripe=(58, 62, 70),
    ),
    "Coastal": BiomeStyle(
        key="Coastal", short="coastal", base=COASTAL_BASE, alt=COASTAL_GRANITE, dark=COASTAL_WET,
        caps={"barnacle": BARNACLE, "kelp": KELP, "sand": SAND, "moss": LICHEN_TAIGA},
        ground=(204, 184, 136), stripe=(84, 76, 56),
        water=TIDEPOOL_WATER, sand=SAND, barnacle=BARNACLE, kelp=KELP,
    ),
    "Special": BiomeStyle(
        key="Special", short="special", base=HOST_ROCK, alt=HOST_DARK, dark=BASALT,
        caps={"moss": MOSS_MEADOW, "grass": GRASS_MEADOW},
        ground=(66, 68, 82), stripe=(32, 34, 44),
    ),
}

# Which rock kind IDs are sectioned into which category folders
CATEGORIES = ("pebbles", "small", "boulders", "outcrops", "spires", "giants", "special")
SIZE_CLASSES = ("pebble", "small", "boulder", "outcrop", "spire", "giant")
CATEGORY_BY_CLASS = {
    "pebble": "pebbles",
    "small": "small",
    "boulder": "boulders",
    "outcrop": "outcrops",
    "spire": "spires",
    "giant": "giants",
}

# approximate sprite dimensions (w, h) windows per size class (incl. 1px outline, excl. shadow rows)
SIZE_WINDOWS = {
    "pebble": ((18, 22), (30, 29), (12, 10), (24, 22)),     # (wmin, wmax, hmin, hmax)
    "small": ((26, 26), (40, 40), (18, 19), (34, 34)),
    "boulder": ((38, 38), (58, 60), (30, 32), (50, 52)),
    "outcrop": ((52, 50), (84, 84), (32, 34), (58, 62)),
    "spire": ((34, 36), (66, 68), (54, 54), (104, 106)),
    "giant": ((72, 72), (128, 130), (60, 58), (124, 128)),
}


RUNE_RAMP = RUNESTONE_GLOW

ORE_RAMPS: dict[str, Ramp] = {
    "iron": ORE_IRON,
    "copper": ORE_COPPER,
    "gold": ORE_GOLD,
    "silver": ORE_SILVER,
    "coal": ORE_COAL,
    "amber_quartz": ORE_AMBER,
}

CRYSTAL_RAMPS: dict[str, "CrystalRamp"] = {
    "amethyst": CRYSTAL_AMETHYST,
    "cyan_arcane": CRYSTAL_CYAN,
    "emerald": CRYSTAL_EMERALD,
    "sapphire_ice": CRYSTAL_SAPPHIRE,
    "ruby": CRYSTAL_RUBY,
    "geode_quartz": CRYSTAL_QUARTZ,
    "amber_quartz": CRYSTAL_AMBER,
}

GLOBAL_CAPS: dict[str, Cap] = {
    "snow": SNOW,
    "barnacle": BARNACLE,
    "kelp": KELP,
    "sand": SAND,
    "water": TIDEPOOL_WATER,
    "water_deep": TIDEPOOL_WATER_DEEP,
    "leaf_gold": LEAF_GOLD,
    "leaf_orange": LEAF_ORANGE,
    "leaf_crimson": LEAF_CRIMSON,
    "leaf_dark": LEAF_DARK,
    "leaf": MOSS_AUTUMN,
    "moss_meadow": MOSS_MEADOW,
    "moss_taiga": MOSS_TAIGA,
    "moss_marsh": MOSS_MARSH,
    "moss_jungle": MOSS_JUNGLE,
    "moss_autumn": MOSS_AUTUMN,
    "lichen_highland": LICHEN_HIGHLAND,
    "lichen_taiga": LICHEN_TAIGA,
    "grass_dry": GRASS_DRY,
    "grass_meadow": GRASS_MEADOW,
    "patina": PATINA,
    "flower_white": FLOWER_WHITE,
    "flower_yellow": FLOWER_YELLOW,
}

RAMPS_BY_NAME: dict[str, Ramp] = {
    "meadow_base": MEADOW_BASE, "meadow_alt": MEADOW_ALT, "meadow_dark": MEADOW_DARK,
    "autumn_base": AUTUMN_BASE, "autumn_alt": AUTUMN_ALT, "autumn_dark": AUTUMN_DARK,
    "taiga_base": TAIGA_BASE, "taiga_alt": TAIGA_ALT, "taiga_dark": TAIGA_DARK,
    "alpine_base": ALPINE_BASE, "alpine_alt": ALPINE_ALT, "alpine_dark": ALPINE_DARK,
    "marsh_base": MARSH_BASE, "marsh_alt": MARSH_ALT, "marsh_dark": MARSH_DARK,
    "savanna_base": SAVANNA_BASE, "savanna_alt": SAVANNA_ALT, "savanna_dark": SAVANNA_DARK,
    "desert_base": DESERT_BASE, "desert_red": DESERT_RED, "desert_dark": DESERT_DARK,
    "jungle_base": JUNGLE_BASE, "jungle_alt": JUNGLE_ALT, "jungle_dark": JUNGLE_DARK,
    "highland_base": HIGHLAND_BASE, "highland_alt": HIGHLAND_ALT, "highland_dark": HIGHLAND_DARK,
    "coastal_base": COASTAL_BASE, "coastal_granite": COASTAL_GRANITE, "coastal_wet": COASTAL_WET, "coastal_red": COASTAL_RED,
    "host": HOST_ROCK, "host_dark": HOST_DARK, "basalt": BASALT, "basalt_light": BASALT_LIGHT,
    "lava": LAVA_BASALT, "meteorite": METERORITE, "bark_drift": BARK_DRIFT,
    "ore_iron": ORE_IRON, "ore_copper": ORE_COPPER, "ore_gold": ORE_GOLD, "ore_silver": ORE_SILVER,
    "ore_coal": ORE_COAL, "ore_amber": ORE_AMBER,
}
