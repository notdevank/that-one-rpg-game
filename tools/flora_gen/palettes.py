"""Curated 16-bit fantasy RPG palettes matching the game's cliffs, grass, water, and explorer.

Every ramp moves strictly from deep cool-leaning shadow → shadow → mid → lit → highlight/dapple,
with top-left warm sunlight and warm-umber outlines ([47, 28, 16]).
"""

from __future__ import annotations

RGB = tuple[int, int, int]

# Unified outline roles (matching docs/art-direction.md warm-umber 1px line).
OUTLINE_UMBER: RGB = (47, 28, 16)       # #2f1c10 — classic warm umber
OUTLINE_DEEP_PINE: RGB = (28, 36, 30)   # subtle cool-umber for deep boreal/snow silhouettes
OUTLINE_ALPINE: RGB = (34, 38, 54)      # slate-umber for high snow caps
OUTLINE_MARSH: RGB = (28, 34, 24)       # mossy dark ink for swamp silhouettes
SHADOW_RGBA: tuple[int, int, int, int] = (12, 18, 28, 0)  # RGB base; alpha bands applied at composite

# 5-tone foliage ramps: [deep, shadow, mid, light, highlight]
FOLIAGE_RAMPS: dict[str, list[RGB]] = {
    # Emerald Meadow — rich, crisp jewel-emerald & sunlit chartreuse (never muddy khaki)
    "meadow_oak": [(20, 58, 38), (32, 92, 48), (54, 134, 56), (96, 174, 62), (162, 210, 86)],
    "meadow_deep": [(18, 50, 40), (28, 80, 50), (46, 118, 58), (82, 156, 62), (138, 194, 78)],
    "meadow_bright": [(24, 66, 38), (42, 108, 48), (74, 152, 54), (124, 192, 64), (186, 224, 96)],
    "meadow_birch": [(32, 72, 44), (56, 116, 52), (96, 162, 58), (154, 200, 72), (212, 232, 118)],
    "blossom_pink": [(96, 38, 58), (152, 66, 92), (210, 110, 136), (242, 166, 184), (255, 220, 228)],
    "blossom_cream": [(88, 52, 64), (144, 96, 108), (206, 158, 166), (240, 210, 212), (255, 244, 240)],

    # Autumn Woodland — jewel crimson, amber, burnt sienna, sunlit gold
    "autumn_crimson": [(68, 22, 24), (118, 34, 28), (176, 56, 34), (222, 98, 44), (250, 162, 78)],
    "autumn_amber": [(76, 38, 18), (126, 64, 24), (184, 104, 30), (228, 154, 46), (252, 206, 96)],
    "autumn_gold": [(78, 52, 18), (128, 88, 24), (182, 138, 34), (226, 184, 52), (252, 224, 112)],
    "autumn_copper": [(64, 28, 20), (112, 48, 26), (158, 76, 34), (202, 118, 52), (236, 166, 86)],

    # Boreal Taiga — crisp blue-spruce, emerald fir, frost-larch
    "taiga_spruce": [(18, 46, 46), (26, 74, 62), (40, 108, 74), (66, 146, 86), (112, 186, 108)],
    "taiga_pine": [(20, 52, 56), (30, 82, 78), (46, 118, 98), (74, 156, 116), (122, 194, 142)],
    "taiga_fir": [(16, 42, 38), (26, 68, 50), (42, 102, 60), (68, 138, 70), (114, 176, 92)],
    "taiga_larch": [(48, 52, 24), (82, 88, 32), (126, 132, 42), (176, 174, 58), (222, 212, 98)],

    # Snowy Alpine — deep cool alpine pine under crisp snow pillows
    "alpine_pine": [(22, 46, 58), (32, 72, 80), (48, 104, 102), (76, 140, 126), (118, 174, 156)],
    "alpine_snow": [(138, 164, 202), (176, 198, 228), (212, 228, 246), (238, 246, 254), (255, 255, 255)],
    "alpine_frost": [(118, 146, 188), (156, 182, 216), (194, 214, 236), (228, 240, 252), (252, 254, 255)],

    # Gloamfen Marsh — moody sea-teal willow, deep mossy cypress, luminous cyan edge
    "marsh_willow": [(24, 52, 44), (38, 82, 60), (60, 118, 72), (96, 156, 86), (148, 196, 112)],
    "marsh_cypress": [(22, 48, 42), (34, 76, 56), (54, 108, 66), (88, 144, 76), (138, 184, 98)],
    "marsh_moss": [(28, 56, 38), (44, 88, 48), (68, 124, 58), (108, 160, 72), (160, 198, 102)],
    "marsh_mangrove": [(20, 48, 44), (32, 78, 58), (52, 112, 68), (82, 148, 82), (124, 184, 104)],

    # Sunlit Savanna — warm golden-olive & sunlit dry emerald
    "savanna_acacia": [(40, 56, 22), (68, 92, 30), (108, 134, 40), (158, 174, 54), (210, 212, 88)],
    "savanna_olive": [(44, 54, 24), (74, 86, 32), (114, 126, 44), (162, 166, 62), (208, 204, 102)],
    "savanna_dry": [(64, 54, 24), (102, 84, 34), (148, 122, 46), (196, 164, 68), (234, 206, 112)],
    "savanna_baobab": [(38, 56, 26), (66, 94, 38), (104, 136, 48), (150, 176, 64), (198, 210, 102)],

    # Sunbaked Desert — vibrant palm emerald, dusty sage, agave blue-green
    "desert_palm": [(22, 62, 36), (36, 98, 48), (58, 138, 58), (98, 178, 72), (156, 214, 102)],
    "desert_sage": [(44, 66, 50), (68, 100, 72), (102, 138, 98), (146, 178, 126), (194, 214, 162)],
    "desert_cactus": [(20, 56, 40), (34, 92, 56), (56, 134, 72), (96, 174, 90), (154, 212, 126)],
    "desert_joshua": [(46, 58, 28), (74, 92, 38), (112, 132, 52), (156, 172, 74), (204, 210, 118)],

    # Rainforest — lush electric emerald, jade canopy, tropical chartreuse
    "jungle_kapok": [(12, 48, 38), (20, 82, 54), (36, 122, 66), (72, 168, 74), (142, 212, 92)],
    "jungle_jade": [(12, 50, 46), (22, 86, 68), (38, 128, 86), (72, 172, 104), (134, 212, 130)],
    "jungle_banana": [(22, 64, 30), (38, 104, 40), (66, 148, 50), (116, 194, 62), (180, 228, 96)],
    "jungle_teal": [(14, 46, 48), (24, 80, 74), (42, 122, 96), (78, 166, 118), (138, 208, 144)],

    # Highland Rock — wind-hardy heather-pine, crag juniper, golden rowan
    "highland_juniper": [(28, 48, 44), (44, 76, 60), (68, 108, 74), (104, 146, 92), (152, 186, 120)],
    "highland_pine": [(24, 48, 50), (38, 78, 70), (58, 112, 84), (92, 150, 100), (140, 186, 126)],
    "highland_rowan": [(30, 56, 36), (50, 88, 46), (78, 128, 56), (122, 168, 72), (176, 204, 106)],

    # Coastal / Shoreland — sun-washed tropical teal-emerald palms & sea-grape
    "coastal_palm": [(18, 60, 44), (30, 96, 58), (52, 138, 70), (96, 180, 86), (160, 216, 116)],
    "coastal_cypress": [(22, 52, 46), (36, 84, 64), (58, 120, 78), (94, 158, 96), (146, 198, 124)],

    # Special flora accents
    "glowcap_cyan": [(16, 68, 86), (26, 118, 136), (48, 182, 192), (112, 232, 232), (204, 255, 252)],
    "glowcap_teal": [(20, 74, 78), (34, 130, 124), (62, 192, 174), (128, 238, 214), (214, 255, 240)],
    "mushroom_red": [(92, 22, 24), (144, 34, 30), (202, 58, 42), (238, 104, 74), (252, 186, 156)],
    "mushroom_amber": [(88, 44, 20), (138, 72, 28), (194, 112, 42), (234, 160, 72), (252, 214, 138)],
    "mushroom_violet": [(56, 30, 78), (94, 48, 122), (142, 78, 172), (192, 128, 214), (234, 194, 246)],
    "reeds_green": [(34, 58, 32), (54, 92, 44), (84, 130, 56), (128, 170, 72), (182, 210, 108)],
    "reeds_gold": [(76, 54, 28), (118, 86, 40), (164, 122, 54), (206, 162, 78), (238, 204, 124)],
}

# 4-tone bark ramps: [deep, shadow, mid, light]
BARK_RAMPS: dict[str, list[RGB]] = {
    "oak": [(52, 34, 22), (82, 54, 34), (118, 82, 52), (156, 114, 74)],
    "dark_oak": [(42, 28, 20), (66, 44, 30), (96, 66, 44), (132, 94, 62)],
    "pine_red": [(58, 30, 22), (92, 48, 32), (134, 72, 46), (174, 104, 66)],
    "birch": [(96, 92, 86), (148, 144, 136), (198, 194, 184), (236, 234, 226)],
    "cypress": [(48, 38, 32), (76, 62, 52), (108, 90, 74), (142, 122, 100)],
    "palm": [(68, 46, 30), (104, 74, 46), (144, 106, 68), (184, 142, 96)],
    "baobab": [(76, 58, 48), (116, 90, 74), (158, 126, 104), (196, 164, 136)],
    "bleached": [(86, 78, 70), (128, 118, 106), (170, 158, 144), (208, 198, 182)],
    "fever": [(78, 66, 30), (122, 106, 44), (168, 150, 64), (208, 192, 96)],
    "jungle": [(50, 38, 28), (78, 60, 44), (112, 88, 64), (148, 120, 90)],
}

# Accent flowers / berries
ACCENTS: dict[str, RGB] = {
    "red_berry": (222, 48, 56),
    "purple_berry": (148, 68, 196),
    "blue_berry": (68, 148, 232),
    "orange_berry": (244, 134, 44),
    "white_petal": (248, 246, 238),
    "yellow_petal": (250, 206, 58),
    "blue_petal": (72, 156, 238),
    "pink_petal": (244, 128, 164),
    "coral_petal": (246, 108, 86),
    "lavender_petal": (176, 130, 234),
    "cattail": (106, 58, 30),
    "cattail_hi": (146, 86, 46),
    "coconut": (122, 74, 38),
    "date_gold": (226, 146, 42),
    "glow_core": (214, 255, 252),
    "stem_cream": (216, 212, 192),
    "stem_shade": (148, 148, 132),
    "cactus_bloom": (248, 114, 144),
    "cactus_spine": (238, 230, 192),
}


def hex_rgb(c: RGB) -> str:
    return f"#{c[0]:02x}{c[1]:02x}{c[2]:02x}"
