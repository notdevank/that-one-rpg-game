"""V3 pro pixel-art color ramps with aggressive, natural hue shifting & sel-out ink colors.

Calibrated directly from classic 16-bit RPG craft (e.g. World Build / Stardew / Eastward):
- Foliage ramps shift 50–75 deg: warm golden-lime/amber highlights -> vivid mid -> cool deep teal/pine/indigo shadows!
- Every ramp includes a dedicated `sel_out_lit` (sunlit top-left edge) and `sel_out_sh` (shaded bottom-right edge)
  so silhouettes feel lush and volumetric instead of harsh black stickers.
"""

from __future__ import annotations

from dataclasses import dataclass

RGB = tuple[int, int, int]


@dataclass(frozen=True)
class FoliageRamp:
    """6-tone hue-shifted foliage ramp (darkest -> brightest) + sel-out ink tones."""
    outline_sh: RGB   # deep shaded outer edge (bottom-right)
    outline_lit: RGB  # sunlit outer edge (top-left, warmer/lighter than outline_sh)
    deep: RGB         # recessed crevices / deep ambient occlusion
    shadow: RGB       # cool shadow side
    mid: RGB          # primary body color
    light: RGB        # sunlit face
    hi: RGB           # sparse warm crest highlights


@dataclass(frozen=True)
class BarkRamp:
    outline: RGB
    deep: RGB
    shadow: RGB
    mid: RGB
    light: RGB
    hi: RGB


# Foliage ramps (55-75° hue shift from warm highlight to cool shadow!)
FOLIAGE: dict[str, FoliageRamp] = {
    "meadow_oak": FoliageRamp(
        outline_sh=(18, 34, 24), outline_lit=(32, 62, 26),
        deep=(20, 48, 34), shadow=(36, 78, 30), mid=(66, 118, 22),
        light=(112, 162, 26), hi=(174, 206, 62),
    ),
    "meadow_deep": FoliageRamp(
        outline_sh=(14, 30, 26), outline_lit=(26, 56, 28),
        deep=(16, 44, 36), shadow=(28, 72, 38), mid=(52, 110, 34),
        light=(92, 152, 36), hi=(152, 194, 68),
    ),
    "meadow_bright": FoliageRamp(
        outline_sh=(20, 38, 24), outline_lit=(38, 72, 24),
        deep=(24, 56, 32), shadow=(46, 94, 26), mid=(84, 142, 20),
        light=(136, 184, 32), hi=(198, 226, 78),
    ),
    "meadow_birch": FoliageRamp(
        outline_sh=(24, 40, 24), outline_lit=(52, 78, 26),
        deep=(30, 62, 30), shadow=(62, 106, 28), mid=(106, 152, 28),
        light=(158, 194, 46), hi=(216, 232, 102),
    ),
    "blossom_pink": FoliageRamp(
        outline_sh=(62, 22, 42), outline_lit=(118, 48, 72),
        deep=(90, 30, 56), shadow=(146, 56, 86), mid=(206, 104, 134),
        light=(242, 164, 186), hi=(255, 224, 232),
    ),
    "blossom_cream": FoliageRamp(
        outline_sh=(64, 36, 48), outline_lit=(118, 78, 86),
        deep=(94, 52, 68), shadow=(148, 96, 110), mid=(206, 158, 166),
        light=(242, 212, 214), hi=(255, 246, 238),
    ),
    # Autumn — crimson->violet shadows, fiery orange-gold highlights!
    "autumn_crimson": FoliageRamp(
        outline_sh=(44, 14, 24), outline_lit=(88, 24, 22),
        deep=(68, 20, 32), shadow=(122, 32, 28), mid=(182, 56, 28),
        light=(228, 106, 38), hi=(252, 174, 72),
    ),
    "autumn_amber": FoliageRamp(
        outline_sh=(48, 22, 16), outline_lit=(96, 46, 18),
        deep=(74, 34, 22), shadow=(130, 62, 22), mid=(188, 106, 24),
        light=(234, 158, 42), hi=(255, 216, 98),
    ),
    "autumn_gold": FoliageRamp(
        outline_sh=(48, 30, 14), outline_lit=(98, 66, 18),
        deep=(76, 46, 20), shadow=(130, 86, 20), mid=(186, 136, 26),
        light=(230, 188, 48), hi=(255, 232, 116),
    ),
    "autumn_copper": FoliageRamp(
        outline_sh=(42, 18, 18), outline_lit=(84, 34, 20),
        deep=(64, 26, 24), shadow=(114, 46, 26), mid=(162, 76, 30),
        light=(208, 122, 46), hi=(244, 178, 86),
    ),
    # Boreal Taiga — deep indigo-teal shadows, rich blue-spruce & sunlit pine tips
    "taiga_spruce": FoliageRamp(
        outline_sh=(12, 26, 34), outline_lit=(22, 52, 48),
        deep=(16, 40, 46), shadow=(24, 68, 62), mid=(38, 102, 74),
        light=(68, 144, 86), hi=(118, 186, 108),
    ),
    "taiga_pine": FoliageRamp(
        outline_sh=(14, 30, 38), outline_lit=(26, 58, 56),
        deep=(18, 46, 54), shadow=(28, 76, 74), mid=(46, 114, 94),
        light=(78, 156, 112), hi=(128, 198, 136),
    ),
    "taiga_fir": FoliageRamp(
        outline_sh=(12, 28, 28), outline_lit=(22, 54, 40),
        deep=(16, 42, 40), shadow=(24, 68, 52), mid=(42, 102, 60),
        light=(72, 140, 68), hi=(124, 182, 92),
    ),
    "taiga_larch": FoliageRamp(
        outline_sh=(32, 34, 18), outline_lit=(64, 68, 22),
        deep=(46, 52, 26), shadow=(82, 88, 30), mid=(128, 134, 36),
        light=(180, 178, 52), hi=(230, 220, 98),
    ),
    # Snowy Alpine — icy slate-indigo shadows beneath crisp white snow drifts
    "alpine_pine": FoliageRamp(
        outline_sh=(14, 26, 40), outline_lit=(28, 54, 64),
        deep=(18, 40, 56), shadow=(28, 66, 78), mid=(44, 98, 100),
        light=(72, 136, 122), hi=(118, 174, 152),
    ),
    "alpine_snow": FoliageRamp(
        outline_sh=(66, 86, 126), outline_lit=(118, 144, 184),
        deep=(122, 148, 190), shadow=(164, 188, 222), mid=(206, 224, 244),
        light=(236, 246, 254), hi=(255, 255, 255),
    ),
    "alpine_frost": FoliageRamp(
        outline_sh=(58, 78, 118), outline_lit=(106, 134, 176),
        deep=(110, 138, 182), shadow=(152, 178, 214), mid=(194, 216, 238),
        light=(228, 240, 252), hi=(255, 255, 255),
    ),
    # Gloamfen Marsh — dark teal-slate shadows, moody olive-moss mid, pale lime mist
    "marsh_willow": FoliageRamp(
        outline_sh=(14, 30, 28), outline_lit=(32, 62, 42),
        deep=(20, 46, 42), shadow=(34, 76, 56), mid=(58, 114, 66),
        light=(98, 156, 78), hi=(156, 200, 108),
    ),
    "marsh_cypress": FoliageRamp(
        outline_sh=(14, 28, 28), outline_lit=(28, 56, 40),
        deep=(18, 44, 42), shadow=(32, 72, 54), mid=(54, 108, 62),
        light=(92, 146, 72), hi=(146, 190, 98),
    ),
    "marsh_moss": FoliageRamp(
        outline_sh=(16, 32, 24), outline_lit=(36, 66, 32),
        deep=(24, 52, 36), shadow=(42, 84, 42), mid=(70, 124, 48),
        light=(114, 164, 62), hi=(170, 204, 98),
    ),
    "marsh_mangrove": FoliageRamp(
        outline_sh=(12, 28, 30), outline_lit=(26, 56, 46),
        deep=(18, 44, 44), shadow=(30, 76, 58), mid=(50, 112, 68),
        light=(84, 152, 80), hi=(134, 190, 106),
    ),
    # Sunlit Savanna — warm ochre/olive gold lit by scorching sky, deep olive-umber shadow
    "savanna_acacia": FoliageRamp(
        outline_sh=(28, 34, 16), outline_lit=(56, 68, 22),
        deep=(38, 52, 20), shadow=(66, 88, 26), mid=(108, 134, 34),
        light=(162, 178, 48), hi=(218, 218, 86),
    ),
    "savanna_olive": FoliageRamp(
        outline_sh=(30, 34, 18), outline_lit=(58, 64, 24),
        deep=(42, 52, 22), shadow=(72, 84, 28), mid=(114, 128, 38),
        light=(166, 170, 56), hi=(218, 210, 100),
    ),
    "savanna_dry": FoliageRamp(
        outline_sh=(44, 32, 16), outline_lit=(82, 64, 22),
        deep=(62, 50, 22), shadow=(102, 82, 28), mid=(150, 122, 40),
        light=(202, 168, 62), hi=(242, 214, 112),
    ),
    "savanna_baobab": FoliageRamp(
        outline_sh=(24, 34, 18), outline_lit=(52, 70, 26),
        deep=(36, 52, 24), shadow=(64, 92, 34), mid=(104, 136, 42),
        light=(154, 178, 58), hi=(208, 214, 98),
    ),
    # Sunbaked Desert
    "desert_palm": FoliageRamp(
        outline_sh=(14, 34, 24), outline_lit=(30, 68, 32),
        deep=(20, 56, 36), shadow=(36, 94, 42), mid=(62, 136, 48),
        light=(108, 178, 62), hi=(168, 216, 98),
    ),
    "desert_sage": FoliageRamp(
        outline_sh=(28, 42, 34), outline_lit=(52, 74, 54),
        deep=(42, 64, 48), shadow=(66, 98, 70), mid=(102, 138, 96),
        light=(148, 180, 124), hi=(200, 218, 162),
    ),
    "desert_cactus": FoliageRamp(
        outline_sh=(14, 34, 26), outline_lit=(28, 68, 40),
        deep=(20, 54, 38), shadow=(34, 90, 52), mid=(58, 134, 68),
        light=(102, 176, 86), hi=(162, 214, 124),
    ),
    "desert_joshua": FoliageRamp(
        outline_sh=(30, 36, 18), outline_lit=(60, 70, 26),
        deep=(44, 56, 26), shadow=(74, 90, 34), mid=(114, 134, 46),
        light=(160, 176, 68), hi=(212, 216, 114),
    ),
    # Rainforest — jewel emerald & electric jade over deep cyan-teal voids
    "jungle_kapok": FoliageRamp(
        outline_sh=(8, 28, 28), outline_lit=(18, 60, 42),
        deep=(10, 44, 40), shadow=(18, 78, 52), mid=(36, 122, 60),
        light=(78, 172, 68), hi=(152, 218, 90),
    ),
    "jungle_jade": FoliageRamp(
        outline_sh=(8, 30, 32), outline_lit=(18, 62, 52),
        deep=(10, 46, 48), shadow=(20, 84, 68), mid=(38, 128, 84),
        light=(76, 176, 102), hi=(144, 218, 128),
    ),
    "jungle_teal": FoliageRamp(
        outline_sh=(8, 28, 34), outline_lit=(18, 58, 56),
        deep=(12, 44, 50), shadow=(22, 78, 74), mid=(42, 122, 94),
        light=(82, 168, 116), hi=(144, 214, 142),
    ),
    "jungle_banana": FoliageRamp(
        outline_sh=(14, 36, 20), outline_lit=(32, 74, 28),
        deep=(20, 58, 28), shadow=(38, 100, 36), mid=(68, 148, 44),
        light=(122, 196, 56), hi=(188, 232, 94),
    ),
    # Highland Rock — muted sage-pine & heather
    "highland_juniper": FoliageRamp(
        outline_sh=(18, 30, 30), outline_lit=(34, 58, 46),
        deep=(26, 46, 44), shadow=(42, 74, 58), mid=(68, 108, 72),
        light=(108, 148, 88), hi=(160, 190, 120),
    ),
    "highland_pine": FoliageRamp(
        outline_sh=(14, 28, 34), outline_lit=(28, 56, 52),
        deep=(22, 46, 50), shadow=(36, 76, 68), mid=(58, 112, 82),
        light=(96, 152, 96), hi=(148, 190, 124),
    ),
    "highland_rowan": FoliageRamp(
        outline_sh=(18, 34, 24), outline_lit=(38, 66, 32),
        deep=(28, 54, 36), shadow=(50, 88, 44), mid=(82, 130, 50),
        light=(128, 172, 66), hi=(186, 208, 104),
    ),
    # Coastal
    "coastal_palm": FoliageRamp(
        outline_sh=(12, 34, 28), outline_lit=(24, 68, 40),
        deep=(18, 56, 44), shadow=(30, 94, 54), mid=(54, 140, 64),
        light=(102, 184, 80), hi=(168, 222, 114),
    ),
    "coastal_cypress": FoliageRamp(
        outline_sh=(14, 32, 30), outline_lit=(28, 62, 48),
        deep=(20, 50, 46), shadow=(36, 82, 62), mid=(60, 120, 74),
        light=(98, 160, 92), hi=(152, 202, 120),
    ),
    # Special flora
    "glowcap_cyan": FoliageRamp(
        outline_sh=(10, 38, 56), outline_lit=(24, 92, 108),
        deep=(16, 66, 88), shadow=(28, 118, 138), mid=(54, 188, 196),
        light=(122, 238, 238), hi=(216, 255, 252),
    ),
    "glowcap_teal": FoliageRamp(
        outline_sh=(12, 42, 48), outline_lit=(28, 98, 96),
        deep=(20, 72, 78), shadow=(34, 128, 124), mid=(66, 194, 174),
        light=(136, 240, 216), hi=(224, 255, 242),
    ),
    "mushroom_red": FoliageRamp(
        outline_sh=(58, 14, 20), outline_lit=(112, 28, 26),
        deep=(86, 22, 26), shadow=(142, 34, 30), mid=(206, 58, 40),
        light=(242, 108, 72), hi=(255, 196, 162),
    ),
    "mushroom_amber": FoliageRamp(
        outline_sh=(56, 28, 14), outline_lit=(108, 56, 20),
        deep=(84, 42, 20), shadow=(138, 70, 26), mid=(198, 114, 38),
        light=(238, 164, 68), hi=(255, 222, 142),
    ),
    "mushroom_violet": FoliageRamp(
        outline_sh=(36, 18, 54), outline_lit=(76, 40, 98),
        deep=(56, 28, 78), shadow=(96, 48, 124), mid=(148, 82, 176),
        light=(198, 134, 220), hi=(240, 202, 250),
    ),
    "reeds_green": FoliageRamp(
        outline_sh=(20, 34, 22), outline_lit=(42, 70, 30),
        deep=(32, 56, 32), shadow=(54, 92, 42), mid=(88, 134, 52),
        light=(136, 176, 68), hi=(192, 218, 108),
    ),
    "reeds_gold": FoliageRamp(
        outline_sh=(46, 32, 16), outline_lit=(90, 66, 26),
        deep=(72, 52, 26), shadow=(116, 84, 36), mid=(164, 122, 48),
        light=(210, 168, 72), hi=(244, 212, 126),
    ),
}

# Bark ramps calibrated from World Build Tree_01 (warm shift + rich umber outline)
BARK: dict[str, BarkRamp] = {
    "oak": BarkRamp(outline=(42, 26, 18), deep=(62, 38, 26), shadow=(96, 58, 36), mid=(134, 86, 50), light=(166, 114, 64), hi=(196, 142, 86)),
    "dark_oak": BarkRamp(outline=(32, 20, 16), deep=(50, 32, 24), shadow=(78, 48, 34), mid=(110, 70, 46), light=(142, 94, 60), hi=(172, 122, 80)),
    "pine_red": BarkRamp(outline=(44, 22, 18), deep=(68, 34, 26), shadow=(106, 54, 36), mid=(146, 78, 48), light=(182, 108, 66), hi=(212, 140, 92)),
    "birch": BarkRamp(outline=(52, 48, 46), deep=(86, 80, 76), shadow=(134, 128, 122), mid=(186, 180, 172), light=(224, 220, 212), hi=(246, 244, 238)),
    "cypress": BarkRamp(outline=(36, 28, 26), deep=(56, 44, 38), shadow=(86, 68, 56), mid=(118, 96, 78), light=(150, 126, 102), hi=(178, 154, 126)),
    "palm": BarkRamp(outline=(48, 32, 20), deep=(74, 48, 30), shadow=(112, 76, 46), mid=(152, 108, 64), light=(188, 142, 88), hi=(216, 172, 114)),
    "baobab": BarkRamp(outline=(52, 38, 34), deep=(78, 58, 48), shadow=(118, 90, 74), mid=(158, 124, 102), light=(194, 158, 130), hi=(222, 188, 158)),
    "bleached": BarkRamp(outline=(56, 48, 44), deep=(86, 76, 68), shadow=(128, 116, 104), mid=(168, 156, 140), light=(204, 194, 176), hi=(230, 222, 204)),
    "fever": BarkRamp(outline=(52, 44, 22), deep=(78, 66, 30), shadow=(122, 106, 44), mid=(168, 150, 62), light=(206, 188, 90), hi=(234, 220, 128)),
    "jungle": BarkRamp(outline=(34, 26, 20), deep=(54, 40, 30), shadow=(84, 62, 46), mid=(118, 90, 64), light=(152, 120, 86), hi=(180, 148, 108)),
}

ACCENTS: dict[str, RGB] = {
    "red_berry": (228, 46, 52),
    "purple_berry": (156, 68, 206),
    "blue_berry": (68, 148, 238),
    "orange_berry": (248, 136, 42),
    "white_petal": (252, 250, 242),
    "yellow_petal": (254, 210, 56),
    "blue_petal": (76, 160, 242),
    "pink_petal": (248, 126, 166),
    "coral_petal": (250, 108, 84),
    "lavender_petal": (182, 134, 240),
    "cattail": (106, 56, 28),
    "cattail_hi": (154, 92, 48),
    "coconut": (122, 72, 34),
    "date_gold": (232, 152, 42),
    "stem_cream": (222, 216, 196),
    "stem_shade": (148, 146, 128),
    "cactus_bloom": (252, 112, 146),
    "cactus_spine": (242, 234, 198),
    "bark_knot": (36, 22, 16),
    "birch_mark": (42, 36, 36),
    "blossom_drop": (246, 178, 196),
}
