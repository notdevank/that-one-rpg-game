"""V5 project-owned pixel-art colour ramps for the flora overhaul.

Craft rules (studied from classic 16-bit hand-pixeled RPG flora, NOT sampled pixel-for-pixel):
  * every material is a SHORT ramp: 5 stepped flat tones + a single warm-umber ink (#281c0d)
  * highlights are warm and saturated (yellow-green, orange-gold, cream), shadows lean cool
    (teal-green, plum, indigo) so forms turn without needing gradients
  * bark ramps run dark-umber -> warm mid -> pale tan highlight so trunks pop against grass
  * ramps are kept vocabulary-compatible with V3/V4 names (deep, shadow, mid, light, hi) so the
    engine can shift a tone up/down when it casts occlusion shadows
"""

from __future__ import annotations

from dataclasses import dataclass

RGB = tuple[int, int, int]

# The one warm-umber ink used on every outer silhouette and contact seam.
INK: RGB = (40, 28, 13)
# Soft contact shadow colour/alpha steps (RGB fixed by the project contract).
SHADOW_RGB: RGB = (12, 18, 28)
SHADOW_ALPHAS: tuple[int, int, int] = (104, 68, 38)


@dataclass(frozen=True)
class FoliageRamp:
    deep: RGB      # 0 darkest: recesses, underside, cast seams
    shadow: RGB    # 1 shaded mass
    mid: RGB       # 2 body tone
    light: RGB     # 3 sunlit face
    hi: RGB        # 4 warm crest / top-left rim highlight

    @property
    def tones(self) -> tuple[RGB, RGB, RGB, RGB, RGB]:
        return (self.deep, self.shadow, self.mid, self.light, self.hi)


@dataclass(frozen=True)
class BarkRamp:
    deep: RGB
    shadow: RGB
    mid: RGB
    light: RGB
    hi: RGB

    @property
    def tones(self) -> tuple[RGB, RGB, RGB, RGB, RGB]:
        return (self.deep, self.shadow, self.mid, self.light, self.hi)


def _f(d, s, m, l, h) -> FoliageRamp:
    return FoliageRamp(deep=d, shadow=s, mid=m, light=l, hi=h)


def _b(d, s, m, l, h) -> BarkRamp:
    return BarkRamp(deep=d, shadow=s, mid=m, light=l, hi=h)


# ---------------------------------------------------------------------------
# FOLIAGE RAMPS
# ---------------------------------------------------------------------------
FOLIAGE: dict[str, FoliageRamp] = {
    # Emerald Meadow — classic 16-bit lime/oak green: warm yellow-green crest, deep pine shade
    "meadow_oak": _f((24, 48, 20), (42, 80, 22), (70, 124, 24), (112, 166, 28), (166, 204, 46)),
    "meadow_deep": _f((20, 44, 26), (32, 72, 30), (54, 108, 32), (90, 148, 36), (140, 190, 58)),
    "meadow_bright": _f((28, 56, 20), (50, 94, 24), (86, 144, 24), (134, 184, 32), (194, 224, 74)),
    "meadow_birch": _f((32, 56, 24), (60, 100, 28), (102, 148, 30), (150, 190, 42), (208, 228, 96)),
    # Blossoms — pink & cream with mauve/plum shade (not rusty brown)
    "blossom_pink": _f((92, 36, 60), (150, 62, 92), (208, 110, 138), (244, 168, 190), (255, 224, 234)),
    "blossom_cream": _f((98, 54, 62), (148, 86, 94), (200, 136, 138), (232, 182, 170), (250, 222, 202)),
    # Autumn Woodland — crimson/amber/copper with plum-umber shade
    "autumn_crimson": _f((66, 22, 26), (118, 36, 28), (178, 58, 30), (226, 104, 40), (250, 170, 74)),
    "autumn_amber": _f((70, 34, 20), (122, 60, 22), (180, 100, 26), (228, 152, 40), (255, 210, 92)),
    "autumn_gold": _f((72, 46, 20), (122, 82, 24), (176, 130, 28), (224, 180, 44), (252, 226, 106)),
    "autumn_copper": _f((62, 28, 22), (108, 46, 26), (156, 74, 30), (202, 118, 44), (240, 174, 80)),
    # Boreal Taiga — blue-spruce shadows, bright sage tips
    "taiga_spruce": _f((16, 38, 46), (22, 62, 64), (36, 96, 82), (58, 134, 100), (104, 176, 122)),
    "taiga_pine": _f((20, 42, 46), (28, 70, 66), (44, 106, 86), (70, 146, 104), (122, 188, 128)),
    "taiga_fir": _f((16, 36, 36), (24, 62, 50), (40, 96, 62), (64, 134, 72), (114, 178, 96)),
    "taiga_larch": _f((38, 38, 20), (68, 66, 24), (108, 104, 32), (152, 144, 44), (204, 190, 78)),
    # Snowy Alpine — icy blue-green pines + snow with blue-lavender shade
    "alpine_pine": _f((18, 36, 52), (26, 58, 74), (40, 88, 94), (62, 122, 116), (102, 160, 140)),
    "alpine_snow": _f((96, 126, 172), (140, 170, 210), (192, 214, 238), (230, 240, 252), (255, 255, 255)),
    "alpine_frost": _f((88, 118, 162), (132, 162, 204), (184, 208, 234), (224, 238, 250), (255, 255, 255)),
    # Gloamfen Marsh — damp teal-olive greens, mossy bright crests
    "marsh_willow": _f((20, 42, 36), (34, 72, 52), (56, 108, 66), (92, 148, 80), (144, 190, 104)),
    "marsh_cypress": _f((18, 38, 36), (28, 66, 52), (46, 100, 64), (76, 138, 78), (126, 180, 98)),
    "marsh_moss": _f((26, 48, 28), (46, 80, 36), (76, 120, 46), (116, 160, 62), (168, 200, 92)),
    "marsh_mangrove": _f((14, 40, 38), (24, 72, 58), (42, 106, 72), (70, 146, 84), (120, 186, 106)),
    # Sunlit Savanna — dry ochre, olive-gold, bleached straw
    "savanna_acacia": _f((39, 47, 16), (74, 82, 17), (120, 125, 13), (165, 158, 22), (213, 188, 47)),
    "savanna_olive": _f((41, 48, 17), (79, 84, 18), (126, 124, 12), (168, 155, 22), (217, 184, 48)),
    "savanna_dry": _f((62, 46, 24), (100, 78, 28), (142, 114, 36), (186, 156, 52), (230, 204, 96)),
    "savanna_baobab": _f((36, 48, 21), (65, 80, 22), (103, 118, 22), (151, 156, 30), (202, 193, 53)),
    "savanna_scrub": _f((44, 48, 24), (76, 82, 32), (112, 120, 46), (154, 160, 62), (204, 204, 100)),
    # Sunbaked Desert — bright cactus green, silvery sage, dusty palm green
    "desert_palm": _f((34, 48, 26), (56, 78, 34), (88, 112, 44), (128, 148, 56), (176, 184, 88)),
    "desert_sage": _f((36, 59, 41), (55, 96, 56), (92, 135, 78), (140, 177, 104), (195, 217, 138)),
    "desert_cactus": _f((18, 46, 34), (30, 76, 46), (52, 112, 60), (86, 152, 76), (138, 192, 102)),
    "desert_joshua": _f((42, 48, 24), (72, 80, 30), (110, 118, 42), (152, 158, 56), (202, 202, 96)),
    # Rainforest — deep saturated emerald / teal / banana greens
    "jungle_kapok": _f((10, 40, 34), (18, 68, 46), (34, 104, 56), (64, 146, 62), (118, 188, 82)),
    "jungle_jade": _f((10, 42, 38), (18, 72, 58), (34, 108, 76), (64, 150, 90), (116, 192, 112)),
    "jungle_teal": _f((10, 42, 40), (18, 72, 62), (36, 108, 82), (64, 150, 100), (118, 194, 126)),
    "jungle_banana": _f((20, 50, 26), (38, 84, 30), (66, 124, 38), (104, 166, 46), (160, 204, 70)),
    # Highland Rock — muted sage, juniper, rowan
    "highland_juniper": _f((26, 44, 40), (42, 68, 56), (66, 100, 70), (100, 138, 86), (150, 180, 112)),
    "highland_pine": _f((22, 42, 44), (34, 66, 60), (54, 98, 76), (84, 136, 92), (134, 176, 116)),
    "highland_rowan": _f((26, 46, 28), (46, 76, 38), (76, 116, 48), (118, 156, 62), (170, 198, 94)),
    # Coastal
    "coastal_palm": _f((22, 46, 34), (36, 76, 44), (60, 112, 52), (98, 148, 64), (154, 188, 92)),
    "coastal_cypress": _f((22, 44, 42), (36, 70, 56), (58, 102, 70), (90, 138, 84), (140, 180, 108)),
    # Special flora
    "glowcap_cyan": _f((14, 56, 84), (24, 96, 126), (44, 152, 170), (92, 212, 220), (190, 250, 246)),
    "glowcap_teal": _f((14, 58, 62), (24, 100, 100), (46, 156, 144), (94, 214, 196), (192, 250, 238)),
    "mushroom_red": _f((86, 22, 24), (140, 34, 30), (200, 56, 40), (240, 104, 70), (255, 190, 156)),
    "mushroom_amber": _f((82, 44, 20), (132, 70, 26), (190, 112, 38), (234, 160, 66), (255, 218, 140)),
    "mushroom_violet": _f((58, 32, 84), (94, 52, 122), (144, 82, 170), (194, 132, 216), (238, 200, 248)),
    "reeds_green": _f((30, 56, 34), (50, 86, 42), (82, 126, 52), (126, 168, 68), (182, 212, 102)),
    "reeds_gold": _f((66, 50, 26), (106, 82, 34), (150, 118, 46), (196, 166, 72), (238, 212, 126)),
    "grass_meadow": _f((28, 58, 26), (48, 92, 28), (82, 134, 30), (126, 170, 38), (180, 208, 66)),
    "grass_dry": _f((66, 52, 28), (104, 84, 32), (146, 120, 42), (190, 162, 62), (232, 208, 106)),
    # Mushroom stems, petals
    "stem_cream": _f((112, 100, 86), (148, 136, 118), (188, 176, 156), (220, 210, 192), (244, 238, 224)),
    "stem_glow": _f((34, 88, 104), (52, 120, 132), (84, 158, 162), (128, 198, 194), (194, 236, 228)),
}

# ---------------------------------------------------------------------------
# BARK RAMPS
# ---------------------------------------------------------------------------
BARK: dict[str, BarkRamp] = {
    "oak": _b((56, 34, 22), (88, 55, 34), (124, 81, 48), (160, 110, 64), (196, 144, 92)),
    "dark_oak": _b((44, 28, 20), (70, 45, 31), (100, 65, 43), (132, 89, 58), (168, 120, 80)),
    "pine_red": _b((68, 35, 25), (104, 55, 35), (142, 79, 47), (178, 108, 65), (212, 142, 92)),
    "birch": _b((70, 64, 60), (124, 118, 110), (182, 176, 166), (222, 218, 208), (246, 244, 236)),
    "cypress": _b((52, 40, 34), (82, 66, 54), (112, 92, 74), (144, 122, 98), (174, 150, 122)),
    "palm": _b((70, 44, 26), (108, 72, 42), (146, 102, 60), (182, 136, 84), (214, 168, 110)),
    "baobab": _b((74, 56, 48), (112, 86, 72), (152, 120, 100), (188, 154, 128), (220, 188, 160)),
    "bleached": _b((82, 72, 64), (122, 110, 98), (162, 150, 136), (198, 188, 170), (228, 220, 204)),
    "tamarisk": _b((62, 42, 31), (98, 69, 49), (136, 99, 71), (170, 130, 99), (202, 164, 131)),
    "fever": _b((70, 60, 28), (108, 94, 42), (148, 132, 56), (186, 168, 82), (220, 204, 122)),
    "jungle": _b((46, 34, 26), (74, 54, 40), (106, 80, 58), (140, 108, 80), (170, 138, 104)),
    "mangrove": _b((50, 28, 22), (82, 46, 34), (116, 70, 50), (148, 96, 70), (178, 126, 94)),
    "driftwood": _b((96, 88, 82), (138, 128, 118), (178, 166, 152), (210, 200, 184), (236, 228, 214)),
}

# Extras (fruit, blossoms, reeds, cactus spines, stems, etc.) — 3-tone mini ramps built on demand.
ACCENTS: dict[str, RGB] = {
    "red_berry": (226, 50, 54),
    "purple_berry": (150, 74, 200),
    "blue_berry": (72, 138, 232),
    "orange_berry": (246, 140, 44),
    "white_petal": (252, 250, 242),
    "yellow_petal": (254, 212, 56),
    "blue_petal": (78, 152, 242),
    "pink_petal": (248, 130, 170),
    "coral_petal": (250, 112, 86),
    "lavender_petal": (184, 138, 240),
    "violet_petal": (150, 92, 208),
    "cattail": (112, 62, 32),
    "cattail_hi": (160, 100, 54),
    "coconut": (128, 78, 38),
    "date_gold": (230, 150, 44),
    "stem_cream": (224, 218, 198),
    "stem_shade": (150, 148, 130),
    "cactus_bloom": (250, 116, 148),
    "cactus_spine": (242, 234, 200),
    "bark_knot": (36, 22, 16),
    "birch_mark": (46, 40, 38),
    "blossom_drop": (246, 180, 198),
}


# ---------------------------------------------------------------------------
# V5.2 "game vibe" grade
# The graded terrain grass sits around saturation 0.42-0.50 and the cliffs/rocks/explorer are
# similarly muted; the raw hue-shifted ramps above were tuned too vivid (sprites averaged 0.64-0.72).
# Pull every ramp's chroma toward its luma (keeping hue and tone separation) so flora reads as
# part of the same world instead of neon. Emissive glowcaps and snow keep a little more chroma.
# ---------------------------------------------------------------------------
def _clamp8(v: float) -> int:
    return max(0, min(255, int(round(v))))


def _luma(c: RGB) -> float:
    return 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]


def vibe(c: RGB, k: float = 0.66, vmul: float = 1.0) -> RGB:
    """Scale chroma around luma: k=1 keeps raw saturation, k=0.66 matches the terrain vibe."""
    l = _luma(c)
    return tuple(_clamp8((l + (ch - l) * k) * vmul) for ch in c)  # type: ignore[return-value]


_FOLIAGE_VIBE = {
    # emissive / wintry ramps keep a little extra chroma so they still glow / sparkle
    "glowcap_cyan": 0.86, "glowcap_teal": 0.86,
    "alpine_snow": 0.84, "alpine_frost": 0.84,
    "mushroom_red": 0.74, "mushroom_amber": 0.74, "mushroom_violet": 0.76,
    "blossom_pink": 0.68, "blossom_cream": 0.70,
    "autumn_crimson": 0.68, "autumn_amber": 0.68, "autumn_gold": 0.66, "autumn_copper": 0.66,
    "desert_sage": 0.70, "savanna_dry": 0.68, "grass_dry": 0.68, "reeds_gold": 0.68,
    "savanna_acacia": 0.60, "savanna_olive": 0.58, "savanna_baobab": 0.60, "savanna_scrub": 0.60,
    "taiga_larch": 0.60, "desert_joshua": 0.58, "highland_juniper": 0.62,
    "meadow_oak": 0.62, "meadow_bright": 0.60, "meadow_deep": 0.64, "meadow_birch": 0.62,
}
FOLIAGE = {name: FoliageRamp(*(vibe(c, _FOLIAGE_VIBE.get(name, 0.66)) for c in r.tones)) for name, r in FOLIAGE.items()}
_BARK_VIBE = {"birch": 0.60, "bleached": 0.58, "driftwood": 0.60, "baobab": 0.62, "palm": 0.66}
BARK = {name: BarkRamp(*(vibe(c, _BARK_VIBE.get(name, 0.68)) for c in r.tones)) for name, r in BARK.items()}
ACCENTS = {name: vibe(c, 0.80 if "petal" not in name and "berry" not in name else 0.74) for name, c in ACCENTS.items()}


def all_tones() -> dict[tuple[int, int, int], tuple[int, int, int]]:
    """Map every palette tone -> the next darker tone in its own ramp (for occlusion shadows)."""
    darker: dict[RGB, RGB] = {}
    for ramp in list(FOLIAGE.values()) + list(BARK.values()):
        ts = ramp.tones
        for i in range(1, len(ts)):
            darker[ts[i]] = ts[i - 1]
    return darker


DARKER = all_tones()
