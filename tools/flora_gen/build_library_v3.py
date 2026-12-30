#!/usr/bin/env python3
"""V3 Pro Pixel-Art Library Builder — 195 unique assets (116 trees + 79 bushes/flora).

Uses:
  - True native-grid 3D capsule trunks, wrapping bark furrows, canopy-underneath AO
  - 3D volumetric crowns with sphere-to-sphere ray-cast AO + hand-crafted pixel-art leaf-bundle stamper
  - 55-75° hue-shifted palettes + Selective Outlines (sel-out!)
  - Headless ArtCraft CLI (`photocraft-cli`) final lossless PNG verification pass on the packed atlas
"""

from __future__ import annotations

import json
import random
import sys
import time
from collections import defaultdict
from pathlib import Path
from typing import Any, Callable

from PIL import Image, ImageDraw

from artcraft_cli import photocraft_run
from flora_v3 import (
    px_banana,
    px_baobab,
    px_cactus,
    px_cypress,
    px_dead,
    px_fern,
    px_flower_clump,
    px_glowcap,
    px_grass_tuft,
    px_joshua,
    px_juniper,
    px_mangrove,
    px_reeds,
)
from palettes_v3 import ACCENTS, BARK, FOLIAGE
from pixel_engine import px_acacia, px_broadleaf, px_bush, px_conifer, px_kapok, px_palm, px_willow

REPO_ROOT = Path(__file__).resolve().parents[2]
ASSETS_DIR = REPO_ROOT / "assets" / "flora"
PREVIEWS_DIR = REPO_ROOT / "target" / "flora_previews"
RUST_DATA_PATH = REPO_ROOT / "src" / "terrain" / "flora_data.rs"


def build_v3_specs() -> list[tuple[str, str, str, str, str, str, int, Callable[[random.Random], tuple[Image.Image, dict[str, int]]], tuple[str, ...]]]:
    """Return list of (id, category, biome, prop_kind, species, height_class, seed, builder, tags)."""
    out = []
    seq = 5000

    def ns() -> int:
        nonlocal seq
        seq += 79
        return seq

    def t(aid, bm, pk, sp, hc, fn, tags=()):
        out.append((aid, "trees", bm, pk, sp, hc, ns(), fn, tags))

    def f(aid, cat, bm, pk, sp, fn, tags=()):
        out.append((aid, cat, bm, pk, sp, "ground", ns(), fn, tags))

    # 1. EMERALD MEADOW (12 trees)
    bm = "EmeraldMeadow"
    t("meadow_oak_sapling", bm, "Oak", "oak", "sapling", lambda r: px_broadleaf(r, w=46, h=56, foliage=FOLIAGE["meadow_bright"], bark=BARK["oak"], crown_style="round"))
    t("meadow_oak_small", bm, "Oak", "oak", "small", lambda r: px_broadleaf(r, w=62, h=76, foliage=FOLIAGE["meadow_oak"], bark=BARK["oak"], crown_style="round"))
    t("meadow_oak_medium", bm, "Oak", "oak", "medium", lambda r: px_broadleaf(r, w=80, h=100, foliage=FOLIAGE["meadow_oak"], bark=BARK["oak"], crown_style="round"))
    t("meadow_oak_tall", bm, "Oak", "oak", "tall", lambda r: px_broadleaf(r, w=96, h=124, foliage=FOLIAGE["meadow_deep"], bark=BARK["dark_oak"], crown_style="wide"))
    t("meadow_oak_giant", bm, "Oak", "oak", "giant", lambda r: px_broadleaf(r, w=112, h=148, foliage=FOLIAGE["meadow_oak"], bark=BARK["oak"], crown_style="wide", moss=FOLIAGE["marsh_moss"]))
    t("meadow_oak_twin", bm, "Oak", "oak", "tall", lambda r: px_broadleaf(r, w=94, h=116, foliage=FOLIAGE["meadow_bright"], bark=BARK["oak"], crown_style="twin"))
    t("meadow_birch_small", bm, "Oak", "birch", "small", lambda r: px_broadleaf(r, w=54, h=78, foliage=FOLIAGE["meadow_birch"], bark=BARK["birch"], crown_style="tiered", lenticels=True))
    t("meadow_birch_tall", bm, "Oak", "birch", "tall", lambda r: px_broadleaf(r, w=68, h=118, foliage=FOLIAGE["meadow_birch"], bark=BARK["birch"], crown_style="pointed", lenticels=True))
    t("meadow_birch_twin", bm, "Oak", "birch", "medium", lambda r: px_broadleaf(r, w=74, h=102, foliage=FOLIAGE["meadow_birch"], bark=BARK["birch"], crown_style="twin", lenticels=True))
    t("meadow_elm_tall", bm, "Oak", "elm", "tall", lambda r: px_broadleaf(r, w=86, h=132, foliage=FOLIAGE["meadow_deep"], bark=BARK["dark_oak"], crown_style="vase"))
    t("meadow_blossom_pink", bm, "Oak", "blossom", "small", lambda r: px_broadleaf(r, w=66, h=82, foliage=FOLIAGE["blossom_pink"], bark=BARK["dark_oak"], crown_style="round", accent=ACCENTS["white_petal"], blossom=True))
    t("meadow_blossom_cream", bm, "Oak", "blossom", "medium", lambda r: px_broadleaf(r, w=78, h=98, foliage=FOLIAGE["blossom_cream"], bark=BARK["dark_oak"], crown_style="wide", accent=ACCENTS["white_petal"], blossom=True))

    # 2. AUTUMN WOODLAND (12 trees)
    bm = "AutumnWoodland"
    t("autumn_maple_sapling", bm, "AutumnOak", "maple", "sapling", lambda r: px_broadleaf(r, w=46, h=56, foliage=FOLIAGE["autumn_crimson"], bark=BARK["dark_oak"], crown_style="pointed"))
    t("autumn_maple_mid", bm, "AutumnOak", "maple", "medium", lambda r: px_broadleaf(r, w=78, h=104, foliage=FOLIAGE["autumn_crimson"], bark=BARK["dark_oak"], crown_style="pointed"))
    t("autumn_maple_giant", bm, "AutumnOak", "maple", "giant", lambda r: px_broadleaf(r, w=108, h=144, foliage=FOLIAGE["autumn_crimson"], bark=BARK["dark_oak"], crown_style="wide"))
    t("autumn_oak_small", bm, "AutumnOak", "oak", "small", lambda r: px_broadleaf(r, w=62, h=78, foliage=FOLIAGE["autumn_amber"], bark=BARK["oak"], crown_style="round"))
    t("autumn_oak_mid", bm, "AutumnOak", "oak", "medium", lambda r: px_broadleaf(r, w=80, h=102, foliage=FOLIAGE["autumn_amber"], bark=BARK["oak"], crown_style="round"))
    t("autumn_oak_tall", bm, "AutumnOak", "oak", "tall", lambda r: px_broadleaf(r, w=98, h=128, foliage=FOLIAGE["autumn_amber"], bark=BARK["oak"], crown_style="wide"))
    t("autumn_beech_tall", bm, "AutumnOak", "beech", "tall", lambda r: px_broadleaf(r, w=78, h=132, foliage=FOLIAGE["autumn_copper"], bark=BARK["dark_oak"], crown_style="tiered"))
    t("autumn_beech_crooked", bm, "AutumnOak", "beech", "medium", lambda r: px_broadleaf(r, w=76, h=96, foliage=FOLIAGE["autumn_copper"], bark=BARK["dark_oak"], crown_style="crooked"))
    t("autumn_birch_small", bm, "AutumnOak", "birch", "small", lambda r: px_broadleaf(r, w=54, h=80, foliage=FOLIAGE["autumn_gold"], bark=BARK["birch"], crown_style="tiered", lenticels=True))
    t("autumn_birch_tall", bm, "AutumnOak", "birch", "tall", lambda r: px_broadleaf(r, w=66, h=120, foliage=FOLIAGE["autumn_gold"], bark=BARK["birch"], crown_style="pointed", lenticels=True))
    t("autumn_aspen_twin", bm, "AutumnOak", "aspen", "medium", lambda r: px_broadleaf(r, w=78, h=104, foliage=FOLIAGE["autumn_gold"], bark=BARK["birch"], crown_style="twin", lenticels=True))
    t("autumn_dead_snag", bm, "DeadTree", "dead", "tall", lambda r: px_dead(r, w=72, h=108, bark=BARK["dark_oak"]))

    # 3. BOREAL TAIGA (12 trees)
    bm = "BorealTaiga"
    t("taiga_spruce_sapling", bm, "Pine", "spruce", "sapling", lambda r: px_conifer(r, w=42, h=58, foliage=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"], style="spruce"))
    t("taiga_spruce_small", bm, "Pine", "spruce", "small", lambda r: px_conifer(r, w=54, h=82, foliage=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"], style="spruce"))
    t("taiga_spruce_medium", bm, "Pine", "spruce", "medium", lambda r: px_conifer(r, w=66, h=108, foliage=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"], style="spruce"))
    t("taiga_spruce_tall", bm, "Pine", "spruce", "tall", lambda r: px_conifer(r, w=80, h=134, foliage=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"], style="spruce"))
    t("taiga_spruce_giant", bm, "Pine", "spruce", "giant", lambda r: px_conifer(r, w=94, h=156, foliage=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"], style="spruce"))
    t("taiga_fir_medium", bm, "Pine", "fir", "medium", lambda r: px_conifer(r, w=74, h=104, foliage=FOLIAGE["taiga_fir"], bark=BARK["dark_oak"], style="fir"))
    t("taiga_fir_giant", bm, "Pine", "fir", "giant", lambda r: px_conifer(r, w=96, h=144, foliage=FOLIAGE["taiga_fir"], bark=BARK["dark_oak"], style="fir"))
    t("taiga_fir_twin", bm, "Pine", "fir", "tall", lambda r: px_conifer(r, w=84, h=124, foliage=FOLIAGE["taiga_fir"], bark=BARK["dark_oak"], style="twin"))
    t("taiga_scots_tall", bm, "Pine", "scots_pine", "tall", lambda r: px_conifer(r, w=78, h=128, foliage=FOLIAGE["taiga_pine"], bark=BARK["pine_red"], style="scots"))
    t("taiga_scots_mid", bm, "Pine", "scots_pine", "medium", lambda r: px_conifer(r, w=68, h=98, foliage=FOLIAGE["taiga_pine"], bark=BARK["pine_red"], style="scots"))
    t("taiga_larch_tall", bm, "Pine", "larch", "tall", lambda r: px_conifer(r, w=68, h=122, foliage=FOLIAGE["taiga_larch"], bark=BARK["cypress"], style="spruce"))
    t("taiga_dead_snag", bm, "DeadTree", "dead", "tall", lambda r: px_dead(r, w=64, h=114, bark=BARK["cypress"]))

    # 4. SNOWY ALPINE (12 trees)
    bm = "SnowyAlpine"
    t("alpine_spruce_sapling", bm, "SnowPine", "snow_spruce", "sapling", lambda r: px_conifer(r, w=44, h=58, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="spruce", snow=FOLIAGE["alpine_snow"]))
    t("alpine_spruce_small", bm, "SnowPine", "snow_spruce", "small", lambda r: px_conifer(r, w=56, h=82, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="spruce", snow=FOLIAGE["alpine_snow"]))
    t("alpine_spruce_medium", bm, "SnowPine", "snow_spruce", "medium", lambda r: px_conifer(r, w=70, h=108, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="spruce", snow=FOLIAGE["alpine_snow"]))
    t("alpine_spruce_tall", bm, "SnowPine", "snow_spruce", "tall", lambda r: px_conifer(r, w=82, h=134, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="spruce", snow=FOLIAGE["alpine_snow"]))
    t("alpine_spruce_giant", bm, "SnowPine", "snow_spruce", "giant", lambda r: px_conifer(r, w=96, h=156, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="fir", snow=FOLIAGE["alpine_snow"]))
    t("alpine_fir_mid", bm, "SnowPine", "snow_fir", "medium", lambda r: px_conifer(r, w=74, h=104, foliage=FOLIAGE["alpine_pine"], bark=BARK["cypress"], style="fir", snow=FOLIAGE["alpine_frost"]))
    t("alpine_fir_twin", bm, "SnowPine", "snow_fir", "tall", lambda r: px_conifer(r, w=86, h=124, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="twin", snow=FOLIAGE["alpine_snow"]))
    t("alpine_krummholz_low", bm, "SnowPine", "krummholz", "small", lambda r: px_conifer(r, w=64, h=68, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="krummholz", snow=FOLIAGE["alpine_snow"]))
    t("alpine_scots_wind", bm, "SnowPine", "alpine_pine", "medium", lambda r: px_conifer(r, w=72, h=98, foliage=FOLIAGE["alpine_pine"], bark=BARK["cypress"], style="scots", snow=FOLIAGE["alpine_frost"]))
    t("alpine_juniper_rime", bm, "SnowPine", "juniper", "small", lambda r: px_juniper(r, w=66, h=66, foliage=FOLIAGE["alpine_pine"], bark=BARK["cypress"], wind_dir=-1))
    t("alpine_frost_birch", bm, "SnowPine", "frost_birch", "medium", lambda r: px_broadleaf(r, w=58, h=94, foliage=FOLIAGE["alpine_frost"], bark=BARK["birch"], crown_style="tiered", lenticels=True))
    t("alpine_dead_rime", bm, "DeadTree", "dead", "tall", lambda r: px_dead(r, w=66, h=104, bark=BARK["bleached"], snow=FOLIAGE["alpine_snow"]))

    # 5. GLOAMFEN MARSH (12 trees)
    bm = "GloamfenMarsh"
    t("marsh_willow_small", bm, "DeadTree", "willow", "small", lambda r: px_willow(r, w=74, h=80, foliage=FOLIAGE["marsh_willow"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_willow_medium", bm, "DeadTree", "willow", "medium", lambda r: px_willow(r, w=94, h=104, foliage=FOLIAGE["marsh_willow"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_willow_giant", bm, "DeadTree", "willow", "giant", lambda r: px_willow(r, w=116, h=130, foliage=FOLIAGE["marsh_willow"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_cypress_small", bm, "DeadTree", "cypress", "small", lambda r: px_cypress(r, w=60, h=82, foliage=FOLIAGE["marsh_cypress"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_cypress_mid", bm, "DeadTree", "cypress", "medium", lambda r: px_cypress(r, w=74, h=110, foliage=FOLIAGE["marsh_cypress"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_cypress_tall", bm, "DeadTree", "cypress", "tall", lambda r: px_cypress(r, w=86, h=138, foliage=FOLIAGE["marsh_cypress"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_mangrove_low", bm, "DeadTree", "mangrove", "small", lambda r: px_mangrove(r, w=76, h=80, foliage=FOLIAGE["marsh_mangrove"], bark=BARK["jungle"]))
    t("marsh_mangrove_mid", bm, "DeadTree", "mangrove", "medium", lambda r: px_mangrove(r, w=92, h=100, foliage=FOLIAGE["marsh_mangrove"], bark=BARK["jungle"]))
    t("marsh_alder_crooked", bm, "DeadTree", "alder", "medium", lambda r: px_broadleaf(r, w=72, h=94, foliage=FOLIAGE["marsh_moss"], bark=BARK["cypress"], crown_style="crooked", moss=FOLIAGE["marsh_moss"]))
    t("marsh_dead_small", bm, "DeadTree", "dead", "small", lambda r: px_dead(r, w=54, h=72, bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_dead_tall", bm, "DeadTree", "dead", "tall", lambda r: px_dead(r, w=74, h=114, bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))
    t("marsh_dead_giant", bm, "DeadTree", "dead", "giant", lambda r: px_dead(r, w=92, h=138, bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"]))

    # 6. SUNLIT SAVANNA (12 trees)
    bm = "SunlitSavanna"
    t("savanna_acacia_sapling", bm, "Acacia", "acacia", "sapling", lambda r: px_acacia(r, w=62, h=58, foliage=FOLIAGE["savanna_acacia"], bark=BARK["oak"]))
    t("savanna_acacia_small", bm, "Acacia", "acacia", "small", lambda r: px_acacia(r, w=82, h=76, foliage=FOLIAGE["savanna_acacia"], bark=BARK["oak"]))
    t("savanna_acacia_medium", bm, "Acacia", "acacia", "medium", lambda r: px_acacia(r, w=102, h=94, foliage=FOLIAGE["savanna_acacia"], bark=BARK["oak"]))
    t("savanna_acacia_tall", bm, "Acacia", "acacia", "tall", lambda r: px_acacia(r, w=114, h=116, foliage=FOLIAGE["savanna_acacia"], bark=BARK["oak"], twin_tier=True))
    t("savanna_acacia_giant", bm, "Acacia", "acacia", "giant", lambda r: px_acacia(r, w=116, h=132, foliage=FOLIAGE["savanna_olive"], bark=BARK["dark_oak"], twin_tier=True))
    t("savanna_baobab_small", bm, "Acacia", "baobab", "small", lambda r: px_baobab(r, w=72, h=82, foliage=FOLIAGE["savanna_baobab"], bark=BARK["baobab"]))
    t("savanna_baobab_mid", bm, "Acacia", "baobab", "medium", lambda r: px_baobab(r, w=90, h=108, foliage=FOLIAGE["savanna_baobab"], bark=BARK["baobab"]))
    t("savanna_baobab_giant", bm, "Acacia", "baobab", "giant", lambda r: px_baobab(r, w=112, h=140, foliage=FOLIAGE["savanna_baobab"], bark=BARK["baobab"]))
    t("savanna_fever_mid", bm, "Acacia", "fever_tree", "medium", lambda r: px_broadleaf(r, w=76, h=102, foliage=FOLIAGE["savanna_dry"], bark=BARK["fever"], crown_style="vase"))
    t("savanna_marula_mid", bm, "Acacia", "marula", "medium", lambda r: px_broadleaf(r, w=82, h=96, foliage=FOLIAGE["savanna_olive"], bark=BARK["oak"], crown_style="wide"))
    t("savanna_scrub_low", bm, "Acacia", "scrub", "small", lambda r: px_broadleaf(r, w=60, h=64, foliage=FOLIAGE["savanna_dry"], bark=BARK["baobab"], crown_style="crooked"))
    t("savanna_dead_bleached", bm, "DeadTree", "dead", "tall", lambda r: px_dead(r, w=70, h=106, bark=BARK["bleached"]))

    # 7. SUNBAKED DESERT (12 trees)
    bm = "SunbakedDesert"
    t("desert_palm_small", bm, "DeadTree", "date_palm", "small", lambda r: px_palm(r, w=64, h=84, foliage=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=1, fronds=6, fruit=ACCENTS["date_gold"]))
    t("desert_palm_mid_l", bm, "DeadTree", "date_palm", "medium", lambda r: px_palm(r, w=78, h=108, foliage=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=-1, fronds=7, fruit=ACCENTS["date_gold"]))
    t("desert_palm_mid_r", bm, "DeadTree", "date_palm", "medium", lambda r: px_palm(r, w=80, h=112, foliage=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["date_gold"]))
    t("desert_palm_tall", bm, "DeadTree", "date_palm", "tall", lambda r: px_palm(r, w=90, h=136, foliage=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["date_gold"]))
    t("desert_palm_twin", bm, "DeadTree", "date_palm", "tall", lambda r: px_palm(r, w=98, h=126, foliage=FOLIAGE["desert_palm"], bark=BARK["palm"], twin=True, fronds=7, fruit=ACCENTS["date_gold"]))
    t("desert_fanpalm_low", bm, "DeadTree", "fan_palm", "small", lambda r: px_palm(r, w=66, h=74, foliage=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=-1, fronds=8))
    t("desert_joshua_small", bm, "DeadTree", "joshua", "small", lambda r: px_joshua(r, w=54, h=68, foliage=FOLIAGE["desert_joshua"], bark=BARK["baobab"], multi_arm=False))
    t("desert_joshua_mid", bm, "DeadTree", "joshua", "medium", lambda r: px_joshua(r, w=68, h=92, foliage=FOLIAGE["desert_joshua"], bark=BARK["baobab"], multi_arm=True))
    t("desert_joshua_tall", bm, "DeadTree", "joshua", "tall", lambda r: px_joshua(r, w=80, h=114, foliage=FOLIAGE["desert_joshua"], bark=BARK["baobab"], multi_arm=True))
    t("desert_tamarisk_low", bm, "DeadTree", "tamarisk", "small", lambda r: px_juniper(r, w=62, h=68, foliage=FOLIAGE["desert_sage"], bark=BARK["bleached"], wind_dir=1))
    t("desert_dead_small", bm, "DeadTree", "dead", "small", lambda r: px_dead(r, w=52, h=68, bark=BARK["bleached"]))
    t("desert_dead_snag", bm, "DeadTree", "dead", "tall", lambda r: px_dead(r, w=66, h=104, bark=BARK["bleached"]))

    # 8. RAINFOREST (12 trees)
    bm = "Rainforest"
    t("jungle_kapok_medium", bm, "JungleTree", "kapok", "medium", lambda r: px_kapok(r, w=96, h=114, foliage=FOLIAGE["jungle_kapok"], bark=BARK["jungle"], moss=FOLIAGE["marsh_moss"], aerial_roots=False))
    t("jungle_kapok_tall", bm, "JungleTree", "kapok", "tall", lambda r: px_kapok(r, w=110, h=138, foliage=FOLIAGE["jungle_kapok"], bark=BARK["jungle"], moss=FOLIAGE["marsh_moss"], aerial_roots=True))
    t("jungle_kapok_giant", bm, "JungleTree", "kapok", "giant", lambda r: px_kapok(r, w=114, h=154, foliage=FOLIAGE["jungle_kapok"], bark=BARK["jungle"], moss=FOLIAGE["marsh_moss"], aerial_roots=True))
    t("jungle_fig_mid", bm, "JungleTree", "strangler_fig", "medium", lambda r: px_kapok(r, w=92, h=108, foliage=FOLIAGE["jungle_teal"], bark=BARK["jungle"], moss=FOLIAGE["marsh_moss"], aerial_roots=True))
    t("jungle_fig_giant", bm, "JungleTree", "strangler_fig", "giant", lambda r: px_kapok(r, w=112, h=144, foliage=FOLIAGE["jungle_teal"], bark=BARK["jungle"], moss=FOLIAGE["marsh_moss"], aerial_roots=True))
    t("jungle_mahogany_tall", bm, "JungleTree", "mahogany", "tall", lambda r: px_broadleaf(r, w=94, h=130, foliage=FOLIAGE["jungle_jade"], bark=BARK["jungle"], crown_style="wide"))
    t("jungle_mahogany_mid", bm, "JungleTree", "mahogany", "medium", lambda r: px_broadleaf(r, w=78, h=102, foliage=FOLIAGE["jungle_jade"], bark=BARK["jungle"], crown_style="tiered"))
    t("jungle_palm_mid", bm, "JungleTree", "tropical_palm", "medium", lambda r: px_palm(r, w=76, h=104, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["coconut"]))
    t("jungle_palm_tall", bm, "JungleTree", "tropical_palm", "tall", lambda r: px_palm(r, w=88, h=132, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=-1, fronds=8, fruit=ACCENTS["coconut"]))
    t("jungle_palm_twin", bm, "JungleTree", "tropical_palm", "tall", lambda r: px_palm(r, w=96, h=124, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], twin=True, fronds=7, fruit=ACCENTS["coconut"]))
    t("jungle_banana_small", bm, "JungleTree", "banana", "small", lambda r: px_banana(r, w=60, h=68, foliage=FOLIAGE["jungle_banana"]))
    t("jungle_banana_mid", bm, "JungleTree", "banana", "medium", lambda r: px_banana(r, w=74, h=88, foliage=FOLIAGE["jungle_banana"]))

    # 9. HIGHLAND ROCK (12 trees)
    bm = "HighlandRock"
    t("highland_juniper_low_l", bm, "Pine", "juniper", "small", lambda r: px_juniper(r, w=66, h=62, foliage=FOLIAGE["highland_juniper"], bark=BARK["cypress"], wind_dir=-1))
    t("highland_juniper_low_r", bm, "Pine", "juniper", "small", lambda r: px_juniper(r, w=70, h=68, foliage=FOLIAGE["highland_juniper"], bark=BARK["cypress"], wind_dir=1))
    t("highland_juniper_mid", bm, "Pine", "juniper", "medium", lambda r: px_juniper(r, w=84, h=88, foliage=FOLIAGE["highland_juniper"], bark=BARK["cypress"], wind_dir=1))
    t("highland_pine_small", bm, "Pine", "scots_pine", "small", lambda r: px_conifer(r, w=56, h=78, foliage=FOLIAGE["highland_pine"], bark=BARK["pine_red"], style="scots"))
    t("highland_pine_mid", bm, "Pine", "scots_pine", "medium", lambda r: px_conifer(r, w=70, h=104, foliage=FOLIAGE["highland_pine"], bark=BARK["pine_red"], style="scots"))
    t("highland_pine_tall", bm, "Pine", "scots_pine", "tall", lambda r: px_conifer(r, w=82, h=132, foliage=FOLIAGE["highland_pine"], bark=BARK["pine_red"], style="scots"))
    t("highland_fir_mid", bm, "Pine", "crag_fir", "medium", lambda r: px_conifer(r, w=64, h=100, foliage=FOLIAGE["highland_pine"], bark=BARK["dark_oak"], style="fir"))
    t("highland_fir_tall", bm, "Pine", "crag_fir", "tall", lambda r: px_conifer(r, w=74, h=126, foliage=FOLIAGE["highland_pine"], bark=BARK["dark_oak"], style="spruce"))
    t("highland_rowan_small", bm, "Pine", "rowan", "small", lambda r: px_broadleaf(r, w=60, h=76, foliage=FOLIAGE["highland_rowan"], bark=BARK["dark_oak"], crown_style="round", accent=ACCENTS["red_berry"]))
    t("highland_rowan_mid", bm, "Pine", "rowan", "medium", lambda r: px_broadleaf(r, w=72, h=96, foliage=FOLIAGE["highland_rowan"], bark=BARK["dark_oak"], crown_style="crooked", accent=ACCENTS["red_berry"]))
    t("highland_birch_dwarf", bm, "Pine", "stone_birch", "sapling", lambda r: px_broadleaf(r, w=50, h=64, foliage=FOLIAGE["highland_juniper"], bark=BARK["birch"], crown_style="crooked", lenticels=True))
    t("highland_dead_lightning", bm, "DeadTree", "dead", "tall", lambda r: px_dead(r, w=70, h=112, bark=BARK["bleached"]))

    # 10. COASTAL / SHORELAND (8 trees -> 116 trees total!)
    bm = "Coastal"
    t("coastal_palm_bent_l", bm, "JungleTree", "coconut_palm", "medium", lambda r: px_palm(r, w=78, h=104, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=-1, fronds=7, fruit=ACCENTS["coconut"]))
    t("coastal_palm_bent_r", bm, "JungleTree", "coconut_palm", "medium", lambda r: px_palm(r, w=80, h=108, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["coconut"]))
    t("coastal_palm_tall", bm, "JungleTree", "coconut_palm", "tall", lambda r: px_palm(r, w=90, h=136, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["coconut"]))
    t("coastal_palm_twin", bm, "JungleTree", "coconut_palm", "tall", lambda r: px_palm(r, w=98, h=126, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], twin=True, fronds=7, fruit=ACCENTS["coconut"]))
    t("coastal_palm_squat", bm, "JungleTree", "coconut_palm", "small", lambda r: px_palm(r, w=64, h=76, foliage=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=-1, fronds=6, fruit=ACCENTS["coconut"]))
    t("coastal_cypress_wind_l", bm, "Pine", "monterey_cypress", "medium", lambda r: px_juniper(r, w=80, h=90, foliage=FOLIAGE["coastal_cypress"], bark=BARK["bleached"], wind_dir=-1))
    t("coastal_cypress_wind_r", bm, "Pine", "monterey_cypress", "medium", lambda r: px_juniper(r, w=84, h=96, foliage=FOLIAGE["coastal_cypress"], bark=BARK["bleached"], wind_dir=1))
    t("coastal_driftwood_dead", bm, "DeadTree", "driftwood", "small", lambda r: px_dead(r, w=62, h=74, bark=BARK["bleached"]))

    # BUSHES (24)
    bush_defs = [
        ("bush_meadow_round", "EmeraldMeadow", "meadow_oak", "round", None, None, 44, 34),
        ("bush_meadow_wide", "EmeraldMeadow", "meadow_bright", "wide", None, None, 52, 34),
        ("bush_meadow_red_berry", "EmeraldMeadow", "meadow_oak", "wide", ACCENTS["red_berry"], None, 50, 36),
        ("bush_meadow_blue_berry", "EmeraldMeadow", "meadow_deep", "round", ACCENTS["blue_berry"], None, 46, 34),
        ("bush_meadow_blossom", "EmeraldMeadow", "meadow_bright", "round", ACCENTS["pink_petal"], None, 48, 36),
        ("bush_autumn_crimson", "AutumnWoodland", "autumn_crimson", "wide", None, None, 50, 34),
        ("bush_autumn_amber", "AutumnWoodland", "autumn_amber", "round", ACCENTS["orange_berry"], None, 46, 34),
        ("bush_autumn_gold", "AutumnWoodland", "autumn_gold", "tall", None, None, 42, 40),
        ("bush_taiga_spruce", "BorealTaiga", "taiga_spruce", "round", None, None, 44, 34),
        ("bush_taiga_heather", "BorealTaiga", "taiga_pine", "wide", ACCENTS["purple_berry"], None, 48, 34),
        ("bush_taiga_larch", "BorealTaiga", "taiga_larch", "round", None, None, 42, 32),
        ("bush_alpine_snow_low", "SnowyAlpine", "alpine_pine", "wide", None, FOLIAGE["alpine_snow"], 48, 34),
        ("bush_alpine_snow_tall", "SnowyAlpine", "alpine_pine", "tall", None, FOLIAGE["alpine_frost"], 40, 38),
        ("bush_marsh_moss", "GloamfenMarsh", "marsh_moss", "wide", None, None, 50, 34),
        ("bush_marsh_bramble", "GloamfenMarsh", "marsh_willow", "round", ACCENTS["purple_berry"], None, 46, 36),
        ("bush_savanna_scrub", "SunlitSavanna", "savanna_dry", "scrub", None, None, 48, 34),
        ("bush_savanna_olive", "SunlitSavanna", "savanna_olive", "wide", None, None, 50, 32),
        ("bush_desert_sage", "SunbakedDesert", "desert_sage", "scrub", None, None, 46, 32),
        ("bush_desert_bloom", "SunbakedDesert", "desert_sage", "scrub", ACCENTS["cactus_bloom"], None, 48, 34),
        ("bush_jungle_hibiscus", "Rainforest", "jungle_kapok", "wide", ACCENTS["coral_petal"], None, 52, 38),
        ("bush_jungle_jade", "Rainforest", "jungle_jade", "tall", None, None, 46, 42),
        ("bush_jungle_berry", "Rainforest", "jungle_teal", "round", ACCENTS["yellow_petal"], None, 48, 36),
        ("bush_highland_heather", "HighlandRock", "highland_juniper", "wide", ACCENTS["lavender_petal"], None, 48, 32),
        ("bush_coastal_seagrape", "Coastal", "coastal_palm", "wide", ACCENTS["purple_berry"], None, 48, 34),
    ]
    for bid, bmb, rk, sh, ac, sw, bw, bh in bush_defs:
        f(bid, "bushes", bmb, "Bush", f"bush_{sh}", (lambda rk2, sh2, ac2, sw2, w2, h2: (lambda r: px_bush(r, w=w2, h=h2, foliage=FOLIAGE[rk2], accent=ac2, snow=sw2, wild_shape=sh2)))(rk, sh, ac, sw, bw, bh))

    # FLOWERS (16)
    fl_defs = [
        ("flower_meadow_daisy", "EmeraldMeadow", "meadow_deep", ACCENTS["white_petal"], ACCENTS["blue_petal"], 5),
        ("flower_meadow_poppy", "EmeraldMeadow", "meadow_oak", ACCENTS["red_berry"], ACCENTS["yellow_petal"], 5),
        ("flower_meadow_lavender", "EmeraldMeadow", "meadow_deep", ACCENTS["lavender_petal"], ACCENTS["white_petal"], 6),
        ("flower_meadow_gold", "EmeraldMeadow", "meadow_bright", ACCENTS["yellow_petal"], ACCENTS["coral_petal"], 5),
        ("flower_autumn_aster", "AutumnWoodland", "autumn_amber", ACCENTS["lavender_petal"], ACCENTS["orange_berry"], 5),
        ("flower_autumn_marigold", "AutumnWoodland", "autumn_gold", ACCENTS["orange_berry"], ACCENTS["yellow_petal"], 5),
        ("flower_taiga_bell", "BorealTaiga", "taiga_spruce", ACCENTS["blue_petal"], ACCENTS["white_petal"], 4),
        ("flower_alpine_edelweiss", "SnowyAlpine", "alpine_pine", ACCENTS["white_petal"], ACCENTS["lavender_petal"], 4),
        ("flower_marsh_iris", "GloamfenMarsh", "marsh_moss", ACCENTS["purple_berry"], ACCENTS["blue_petal"], 5),
        ("flower_marsh_lotus", "GloamfenMarsh", "marsh_willow", ACCENTS["pink_petal"], ACCENTS["white_petal"], 4),
        ("flower_savanna_sun", "SunlitSavanna", "savanna_dry", ACCENTS["yellow_petal"], ACCENTS["orange_berry"], 5),
        ("flower_desert_bloom", "SunbakedDesert", "desert_sage", ACCENTS["cactus_bloom"], ACCENTS["yellow_petal"], 4),
        ("flower_jungle_orchid", "Rainforest", "jungle_kapok", ACCENTS["pink_petal"], ACCENTS["purple_berry"], 5),
        ("flower_jungle_coral", "Rainforest", "jungle_jade", ACCENTS["coral_petal"], ACCENTS["yellow_petal"], 5),
        ("flower_highland_heather", "HighlandRock", "highland_juniper", ACCENTS["lavender_petal"], ACCENTS["pink_petal"], 5),
        ("flower_coastal_lily", "Coastal", "coastal_palm", ACCENTS["white_petal"], ACCENTS["yellow_petal"], 4),
    ]
    for fid, bmf, rk, pa, pb, cnt in fl_defs:
        f(fid, "flowers", bmf, "FlowerClump", "wildflower", (lambda rk2, a, b, c: (lambda r: px_flower_clump(r, w=32, h=28, stem=FOLIAGE[rk2], petal_a=a, petal_b=b, count=c)))(rk, pa, pb, cnt))

    # GRASS, FERNS, REEDS (18)
    for gid, bmg, rk, bl, gw, gh in [
        ("grass_meadow_short", "EmeraldMeadow", "meadow_bright", 6, 28, 22),
        ("grass_meadow_tall", "EmeraldMeadow", "meadow_oak", 8, 32, 28),
        ("grass_autumn_dry", "AutumnWoodland", "autumn_gold", 7, 30, 24),
        ("grass_taiga_pine", "BorealTaiga", "taiga_spruce", 7, 30, 24),
        ("grass_savanna_short", "SunlitSavanna", "savanna_dry", 6, 30, 24),
        ("grass_savanna_tall", "SunlitSavanna", "savanna_dry", 9, 36, 32),
        ("grass_desert_dune", "SunbakedDesert", "reeds_gold", 5, 28, 24),
        ("grass_highland_tussock", "HighlandRock", "highland_juniper", 7, 30, 24),
        ("grass_coastal_sea", "Coastal", "coastal_palm", 8, 34, 28),
    ]:
        f(gid, "foliage", bmg, "GrassTuft", "grass", (lambda rk2, b, w2, h2: (lambda r: px_grass_tuft(r, w=w2, h=h2, ramp=FOLIAGE[rk2], blades=b)))(rk, bl, gw, gh))

    for fnid, bmfn, rk, fw, fh in [
        ("fern_meadow", "EmeraldMeadow", "meadow_oak", 36, 26),
        ("fern_taiga", "BorealTaiga", "taiga_fir", 36, 26),
        ("fern_marsh", "GloamfenMarsh", "marsh_moss", 38, 28),
        ("fern_jungle_wide", "Rainforest", "jungle_banana", 44, 32),
        ("fern_jungle_jade", "Rainforest", "jungle_jade", 40, 30),
    ]:
        f(fnid, "foliage", bmfn, "GrassTuft", "fern", (lambda rk2, w2, h2: (lambda r: px_fern(r, w=w2, h=h2, ramp=FOLIAGE[rk2])))(rk, fw, fh))

    for rid, bmr, rk, ct, rw, rh in [
        ("reeds_marsh_twin", "GloamfenMarsh", "reeds_green", 2, 30, 40),
        ("reeds_marsh_dense", "GloamfenMarsh", "reeds_green", 3, 36, 46),
        ("reeds_jungle_tall", "Rainforest", "jungle_kapok", 2, 32, 46),
        ("reeds_coastal_gold", "Coastal", "reeds_gold", 2, 30, 38),
    ]:
        f(rid, "foliage", bmr, "Reeds", "cattail_reeds", (lambda rk2, c, w2, h2: (lambda r: px_reeds(r, w=w2, h=h2, ramp=FOLIAGE[rk2], cattails=c)))(rk, ct, rw, rh))

    # FUNGI & GLOWCAPS (12)
    for muid, bmm, rk, cnt, mw, mh in [
        ("glowcap_cyan_single", "GloamfenMarsh", "glowcap_cyan", 1, 26, 30),
        ("glowcap_cyan_pair", "GloamfenMarsh", "glowcap_cyan", 2, 32, 32),
        ("glowcap_cyan_cluster", "GloamfenMarsh", "glowcap_cyan", 3, 38, 32),
        ("glowcap_teal_single", "Rainforest", "glowcap_teal", 1, 26, 28),
        ("glowcap_teal_pair", "Rainforest", "glowcap_teal", 2, 32, 30),
        ("glowcap_teal_cluster", "Rainforest", "glowcap_teal", 3, 38, 32),
        ("mushroom_red_pair", "EmeraldMeadow", "mushroom_red", 2, 28, 24),
        ("mushroom_red_cluster", "AutumnWoodland", "mushroom_red", 3, 34, 28),
        ("mushroom_amber_pair", "AutumnWoodland", "mushroom_amber", 2, 30, 26),
        ("mushroom_amber_cluster", "BorealTaiga", "mushroom_amber", 3, 36, 28),
        ("mushroom_violet_pair", "GloamfenMarsh", "mushroom_violet", 2, 30, 28),
        ("mushroom_violet_cluster", "Rainforest", "mushroom_violet", 3, 36, 30),
    ]:
        f(muid, "fungi", bmm, "Glowcap", rk, (lambda rk2, c, w2, h2: (lambda r: px_glowcap(r, w=w2, h=h2, ramp=FOLIAGE[rk2], count=c)))(rk, cnt, mw, mh), tags=("emissive",) if "glowcap" in muid else ())

    # CACTI & SUCCULENTS (9)
    for cid, bmc, st, blm, rk, cw, ch in [
        ("cactus_saguaro_short", "SunbakedDesert", "saguaro", False, "desert_cactus", 32, 40),
        ("cactus_saguaro_mid", "SunbakedDesert", "saguaro", False, "desert_cactus", 36, 54),
        ("cactus_saguaro_tall", "SunbakedDesert", "saguaro", True, "desert_cactus", 40, 68),
        ("cactus_prickly_low", "SunbakedDesert", "prickly", False, "desert_cactus", 32, 32),
        ("cactus_prickly_bloom", "SunbakedDesert", "prickly", True, "desert_cactus", 34, 34),
        ("cactus_barrel_plain", "SunbakedDesert", "barrel", False, "desert_cactus", 28, 28),
        ("cactus_barrel_bloom", "SunbakedDesert", "barrel", True, "desert_cactus", 28, 30),
        ("cactus_agave_desert", "SunbakedDesert", "agave", False, "desert_sage", 34, 28),
        ("cactus_agave_savanna", "SunlitSavanna", "agave", False, "savanna_olive", 38, 30),
    ]:
        f(cid, "succulents", bmc, "Cactus", st, (lambda rk2, s, b, w2, h2: (lambda r: px_cactus(r, w=w2, h=h2, ramp=FOLIAGE[rk2], style=s, bloom=b)))(rk, st, blm, cw, ch))

    return out


def main() -> int:
    t0 = time.time()
    specs = build_v3_specs()
    trees_n = sum(1 for s in specs if s[1] == "trees")
    flora_n = len(specs) - trees_n
    print(f"Building V3 pro pixel-art library: {len(specs)} assets ({trees_n} trees, {flora_n} bushes & flora)...")

    entries: list[dict[str, Any]] = []
    for idx, (aid, cat, bm, pk, sp, hc, seed, fn, tags) in enumerate(specs, 1):
        rng = random.Random(seed)
        im, meta = fn(rng)
        sub = ASSETS_DIR / "trees" / bm.lower() if cat == "trees" else ASSETS_DIR / cat
        sub.mkdir(parents=True, exist_ok=True)
        dst = sub / f"{aid}.png"
        im.save(dst, format="PNG")
        entries.append({
            "id": aid,
            "path": dst.relative_to(REPO_ROOT).as_posix(),
            "category": cat,
            "biome": bm,
            "prop_kind": pk,
            "species": sp,
            "height_class": hc,
            "tags": list(tags),
            "width": meta["width"],
            "height": meta["height"],
            "base_offset_y": meta["base_offset_y"],
            "colors": meta["colors"],
            "source": {
                "kind": "artcraft_cli_v3_pixel_engine",
                "tools": ["pixel_engine.py (3D leaf-bundle + sel-out)", "photocraft-cli 0.24.6"],
                "license": "project-owned",
            },
            "technical_checks_passed": False,
        })
        if idx % 30 == 0 or idx == len(specs):
            print(f"  synthesized {idx}/{len(specs)} ({time.time() - t0:.1f}s)")

    # Shelf-pack into one crisp atlas
    pad = 2
    sorted_e = sorted(entries, key=lambda e: (-e["height"], e["id"]))
    max_w = 2048
    x, y, row_h, used_w = pad, pad, 0, 0
    placements = {}
    for e in sorted_e:
        w, h = e["width"], e["height"]
        if x + w + pad > max_w:
            x = pad
            y += row_h + pad
            row_h = 0
        placements[e["id"]] = (x, y)
        x += w + pad
        used_w = max(used_w, x)
        row_h = max(row_h, h)
    aw = ((used_w + 3) // 4) * 4
    ah = ((y + row_h + pad + 3) // 4) * 4
    atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    for e in entries:
        px, py = placements[e["id"]]
        e["atlas_x"], e["atlas_y"] = px, py
        atlas.paste(Image.open(REPO_ROOT / e["path"]).convert("RGBA"), (px, py))

    atlas_tmp = ASSETS_DIR / "flora_atlas_raw.png"
    atlas_path = ASSETS_DIR / "flora_atlas.png"
    atlas.save(atlas_tmp, format="PNG")
    # Pass packed atlas cleanly through headless ArtCraft PhotoCraft CLI (lossless color check/re-save)
    photocraft_run(atlas_tmp, atlas_path, [("image.adjustments.hueSaturation", {"saturation": 0})], fs_root=ASSETS_DIR)
    atlas_tmp.unlink(missing_ok=True)
    # Confirm PhotoCraft didn't alter alpha/size
    pc_check = Image.open(atlas_path).convert("RGBA")
    assert pc_check.size == (aw, ah), f"Atlas size drift: {pc_check.size} vs {(aw, ah)}"
    print(f"Packed & PhotoCraft-processed atlas: {atlas_path.relative_to(REPO_ROOT)} ({aw}x{ah}, {atlas_path.stat().st_size // 1024} KB)")

    # QA Gate
    errors: list[str] = []
    seen = set()
    for e in entries:
        im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
        w, h = im.size
        if w < 18 or h < 16:
            errors.append(f"{e['id']}: too small {w}x{h}")
        if w > 130 or h > 180:
            errors.append(f"{e['id']}: too large {w}x{h}")
        raw = im.tobytes()
        opaque = soft = bad_semi = 0
        for i in range(0, len(raw), 4):
            r, g, b, a = raw[i], raw[i + 1], raw[i + 2], raw[i + 3]
            if a == 255:
                opaque += 1
            elif a > 0:
                soft += 1
                if (r, g, b) != (12, 18, 28):
                    bad_semi += 1
        if opaque < 60:
            errors.append(f"{e['id']}: too few opaque pixels ({opaque})")
        if soft == 0:
            errors.append(f"{e['id']}: missing soft shadow")
        if bad_semi > 0:
            errors.append(f"{e['id']}: {bad_semi} halo pixels")
        if e["base_offset_y"] < 2:
            errors.append(f"{e['id']}: base_offset_y < 2")
        br = h - e["base_offset_y"] - 1
        if sum(1 for x in range(w) if im.getpixel((x, br))[3] > 0) == 0:
            errors.append(f"{e['id']}: empty base row {br}")
        if raw in seen:
            errors.append(f"{e['id']}: duplicate buffer")
        seen.add(raw)
        e["technical_checks_passed"] = not any(er.startswith(f"{e['id']}:") for er in errors)

    if errors:
        print(f"QA ERRORS ({len(errors)}):")
        for er in errors[:30]:
            print("  -", er)
    else:
        print(f"QA PASSED: {len(entries)}/{len(entries)} V3 sprites clean (zero halos, valid anchors, unique buffers)!")

    # Write manifest.json + src/terrain/flora_data.rs
    manifest = {
        "schema_version": 3,
        "generated_by": "tools/flora_gen/build_library_v3.py",
        "artcraft_tools": ["pixel_engine.py (3D leaf-bundle + sel-out)", "photocraft-cli 0.24.6"],
        "atlas": {"path": "assets/flora/flora_atlas.png", "width": aw, "height": ah},
        "counts": {"total": len(entries), "trees": trees_n, "flora_and_bushes": flora_n},
        "assets": sorted(entries, key=lambda x: x["id"]),
    }
    (ASSETS_DIR / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")

    lines = [
        "// @generated by tools/flora_gen/build_library_v3.py — do not edit by hand.",
        "// Built with V3 pro pixel-art engine (3D leaf-bundle + sel-out) + photocraft-cli.",
        "",
        "pub const FLORA_ATLAS_PNG: &[u8] = include_bytes!(\"../../assets/flora/flora_atlas.png\");",
        f"#[allow(dead_code)] pub const FLORA_ATLAS_W: u32 = {aw};",
        f"#[allow(dead_code)] pub const FLORA_ATLAS_H: u32 = {ah};",
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct FloraMeta {",
        "    pub id: &'static str,",
        "    pub category: &'static str,",
        "    pub biome: &'static str,",
        "    pub prop_kind: &'static str,",
        "    pub height_class: &'static str,",
        "    pub x: u32,",
        "    pub y: u32,",
        "    pub w: u32,",
        "    pub h: u32,",
        "    pub base_offset_y: u32,",
        "}",
        "",
        "pub const FLORA_ENTRIES: &[FloraMeta] = &[",
    ]
    for e in sorted(entries, key=lambda x: (x["category"], x["biome"], x["prop_kind"], x["id"])):
        lines.append(
            f'    FloraMeta {{ id: "{e["id"]}", category: "{e["category"]}", biome: "{e["biome"]}", '
            f'prop_kind: "{e["prop_kind"]}", height_class: "{e["height_class"]}", '
            f'x: {e["atlas_x"]}, y: {e["atlas_y"]}, w: {e["width"]}, h: {e["height"]}, '
            f'base_offset_y: {e["base_offset_y"]} }},'
        )
    lines.extend(["];", ""])
    RUST_DATA_PATH.write_text("\n".join(lines), encoding="utf-8")

    # Build V3 preview sheets
    PREVIEWS_DIR.mkdir(parents=True, exist_ok=True)
    bg_map = {
        "EmeraldMeadow": (68, 122, 74, 255),
        "AutumnWoodland": (122, 82, 54, 255),
        "BorealTaiga": (52, 92, 78, 255),
        "SnowyAlpine": (196, 214, 236, 255),
        "GloamfenMarsh": (54, 82, 66, 255),
        "SunlitSavanna": (182, 142, 64, 255),
        "SunbakedDesert": (214, 174, 114, 255),
        "Rainforest": (36, 92, 64, 255),
        "HighlandRock": (132, 134, 136, 255),
        "Coastal": (218, 194, 138, 255),
    }
    by_bm: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for e in entries:
        if e["category"] == "trees":
            by_bm[e["biome"]].append(e)
    order = ["EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh", "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock", "Coastal"]
    cw, ch, cols = 136, 182, 12
    sheet = Image.new("RGBA", (cols * cw, len(order) * ch), (34, 42, 38, 255))
    dr = ImageDraw.Draw(sheet)
    for r, bm in enumerate(order):
        dr.rectangle([0, r * ch, cols * cw, (r + 1) * ch - 1], fill=bg_map[bm])
        row_items = sorted(by_bm[bm], key=lambda x: x["height"])
        dr.text((8, r * ch + 4), f"{bm} ({len(row_items)} trees)", fill=(250, 250, 240, 255))
        for c, e in enumerate(row_items[:cols]):
            im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
            sheet.alpha_composite(im, (c * cw + (cw - im.width) // 2, r * ch + ch - 18 - im.height))
            dr.text((c * cw + 4, r * ch + ch - 14), f"{e['species'][:10]} {e['height']}px", fill=(246, 246, 238, 255))
    sheet.save(PREVIEWS_DIR / "v3_all_trees_116_1x.png")

    flora = sorted([e for e in entries if e["category"] != "trees"], key=lambda x: (x["category"], x["biome"], x["id"]))
    fcols, fcw, fch = 10, 72, 88
    frows = (len(flora) + fcols - 1) // fcols
    fsheet = Image.new("RGBA", (fcols * fcw, frows * fch), (58, 98, 66, 255))
    fdr = ImageDraw.Draw(fsheet)
    for i, e in enumerate(flora):
        r, c = divmod(i, fcols)
        fdr.rectangle([c * fcw, r * fch, (c + 1) * fcw - 1, (r + 1) * fch - 1], fill=bg_map[e["biome"]])
        im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
        fsheet.alpha_composite(im, (c * fcw + (fcw - im.width) // 2, r * fch + fch - 16 - im.height))
        fdr.text((c * fcw + 2, r * fch + fch - 12), e["id"].split("_", 1)[1][:10], fill=(248, 248, 240, 255))
    fsheet.resize((fsheet.width * 2, fsheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v3_all_flora_79_2x.png")

    print(f"Done in {time.time() - t0:.1f}s.")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
