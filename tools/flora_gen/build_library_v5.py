#!/usr/bin/env python3
"""V5 flora library builder — 195 original, project-owned, hand-pixeled 16-bit sprites.

Reads the frozen V4 ID registry (tools/flora_gen/v5_registry.json) so every asset keeps the
exact same id / category / biome / prop_kind / species / height_class / tags, synthesizes the
new V5 art, packs the atlas, verifies through headless photocraft-cli, runs the QA gate and
writes manifest.json + src/terrain/flora_data.rs + preview sheets.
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

sys.path.insert(0, str(Path(__file__).resolve().parent))

from artcraft_cli import photocraft_run
from palettes_v5 import ACCENTS, BARK, FOLIAGE
from v5_flora import agave, barrel, bush, fern, flower_clump, glowcap, grass, prickly, reeds, saguaro
from v5_trees import (
    acacia,
    baobab,
    banana,
    broadleaf,
    conifer,
    dead_tree,
    joshua,
    mangrove,
    pad_pine,
    palm,
    rainforest_giant,
    willow,
    wind_tree,
)

REPO_ROOT = Path(__file__).resolve().parents[2]
ASSETS_DIR = REPO_ROOT / "assets" / "flora"
PREVIEWS_DIR = REPO_ROOT / "target" / "flora_previews"
RUST_DATA_PATH = REPO_ROOT / "src" / "terrain" / "flora_data.rs"
REGISTRY_PATH = Path(__file__).resolve().parent / "v5_registry.json"

TS = {"sapling": (48, 62), "small": (62, 84), "medium": (80, 106), "tall": (96, 130), "giant": (114, 156)}


def sz(hc: str, fw: float = 1.0, fh: float = 1.0) -> tuple[int, int]:
    w, h = TS[hc]
    return int(round(w * fw)), int(round(h * fh))


def build_v5_specs() -> list[dict[str, Any]]:
    reg = {r["id"]: r for r in json.loads(REGISTRY_PATH.read_text(encoding="utf-8"))}
    out: list[dict[str, Any]] = []
    seq = 7000

    def add(aid: str, fn: Callable, *args: Any, **params: Any) -> None:
        nonlocal seq
        if aid not in reg:
            raise KeyError(f"spec {aid} not in registry")
        seq += 83
        row = reg.pop(aid)
        out.append({**row, "seed": seq, "fn": fn, "args": args, "params": params})

    # =====================================================================
    # 1. EMERALD MEADOW (12)
    # =====================================================================
    w, h = sz("sapling", 1.0, 1.06)
    add("meadow_oak_sapling", broadleaf, w=w, h=h, ramp=FOLIAGE["meadow_bright"], bark=BARK["oak"], crown_h=0.72, top=0.40,
        leaves=7, grass_n=3, grass_h=4.4, fallen=1)
    add("meadow_oak_small", broadleaf, *sz("small"), ramp=FOLIAGE["meadow_oak"], bark=BARK["oak"], leaves=11, grass_n=4,
        grass_h=5.0, fallen=1)
    add("meadow_oak_medium", broadleaf, *sz("medium"), ramp=FOLIAGE["meadow_oak"], bark=BARK["oak"], leaves=15, fallen=2, pebbles=1)
    add("meadow_oak_tall", broadleaf, *sz("tall"), ramp=FOLIAGE["meadow_deep"], bark=BARK["dark_oak"], leaves=17, fallen=2, pebbles=1)
    add("meadow_oak_giant", broadleaf, 112, 156, ramp=FOLIAGE["meadow_oak"], bark=BARK["oak"], leaves=22, fallen=3, pebbles=2, grass_h=6.8)
    add("meadow_oak_twin", broadleaf, *sz("tall", 1.0, 0.92), ramp=FOLIAGE["meadow_bright"], bark=BARK["oak"], twin=True, leaves=14, fallen=2)
    add("meadow_birch_small", broadleaf, *sz("small", 1.06, 0.95), ramp=FOLIAGE["meadow_birch"], bark=BARK["birch"], shape="airy",
        crown_w=0.84, crown_h=0.74, top=0.52, lenticels=10, trunk_scale=0.80, root_thick=0.85, plates=4, cracks=0,
        limb_scale=0.5, leaves=8, grass_n=3, grass_h=4.6, fallen=1, grass_ramp=FOLIAGE["grass_meadow"])
    add("meadow_birch_tall", broadleaf, *sz("tall", 0.84, 0.94), ramp=FOLIAGE["meadow_birch"], bark=BARK["birch"], shape="airy",
        crown_w=0.84, crown_h=0.74, top=0.52, lenticels=12, trunk_scale=0.80, root_thick=0.85, plates=4, cracks=0,
        limb_scale=0.5, leaves=9, grass_n=3, grass_h=5.0, fallen=1, grass_ramp=FOLIAGE["grass_meadow"])
    add("meadow_birch_twin", broadleaf, *sz("medium", 0.94, 0.86), ramp=FOLIAGE["meadow_birch"], bark=BARK["birch"], twin=True, shape="airy",
        lenticels=9, crown_w=0.84, leaves=10, grass_n=3, grass_h=4.8, fallen=1)
    add("meadow_elm_tall", broadleaf, *sz("tall", 0.92, 1.0), ramp=FOLIAGE["meadow_deep"], bark=BARK["dark_oak"], shape="elm",
        leaves=16, fallen=2, pebbles=1)
    add("meadow_blossom_pink", broadleaf, *sz("small", 0.92, 0.96), ramp=FOLIAGE["blossom_pink"], bark=BARK["dark_oak"], shape="blossom",
        accent=ACCENTS["white_petal"], accent_mode="blossoms", accent_count=10, leaves=10, grass_n=3, grass_h=4.8, fallen=2)
    add("meadow_blossom_cream", broadleaf, *sz("medium", 0.92, 0.94), ramp=FOLIAGE["blossom_cream"], bark=BARK["dark_oak"], shape="blossom",
        accent=ACCENTS["pink_petal"], accent_mode="blossoms", accent_count=11, leaves=13, grass_n=4, grass_h=5.2, fallen=2)

    # =====================================================================
    # 2. AUTUMN WOODLAND (12)
    # =====================================================================
    add("autumn_maple_sapling", broadleaf, 48, 66, ramp=FOLIAGE["autumn_crimson"], bark=BARK["dark_oak"], shape="maple",
        top=0.40, leaves=8, grass_n=3, grass_h=4.4, fallen=2)
    add("autumn_maple_mid", broadleaf, *sz("medium", 0.94, 0.96), ramp=FOLIAGE["autumn_crimson"], bark=BARK["dark_oak"], shape="maple",
        leaves=15, fallen=2, pebbles=1)
    add("autumn_maple_giant", broadleaf, *sz("giant", 0.96, 0.94), ramp=FOLIAGE["autumn_crimson"], bark=BARK["dark_oak"], shape="maple",
        leaves=21, fallen=4, pebbles=1)
    add("autumn_oak_small", broadleaf, *sz("small"), ramp=FOLIAGE["autumn_amber"], bark=BARK["oak"], leaves=11, grass_n=4, grass_h=5.0, fallen=2)
    add("autumn_oak_mid", broadleaf, *sz("medium"), ramp=FOLIAGE["autumn_amber"], bark=BARK["oak"], leaves=15, fallen=3, pebbles=1)
    add("autumn_oak_tall", broadleaf, *sz("tall"), ramp=FOLIAGE["autumn_amber"], bark=BARK["oak"], leaves=17, fallen=3, pebbles=1)
    add("autumn_beech_tall", broadleaf, *sz("tall", 0.92, 1.0), ramp=FOLIAGE["autumn_copper"], bark=BARK["dark_oak"], shape="beech",
        leaves=16, fallen=3)
    add("autumn_beech_crooked", broadleaf, *sz("medium", 0.96, 0.92), ramp=FOLIAGE["autumn_copper"], bark=BARK["dark_oak"],
        shape="beech", lean=0.20, bend=1.5, leaves=13, fallen=3, pebbles=1)
    add("autumn_birch_small", broadleaf, *sz("small", 1.06, 0.95), ramp=FOLIAGE["autumn_gold"], bark=BARK["birch"], shape="airy",
        crown_w=0.84, crown_h=0.74, top=0.52, lenticels=9, trunk_scale=0.80, root_thick=0.85, plates=4, cracks=0,
        limb_scale=0.5, leaves=8, grass_n=3, grass_h=4.6, fallen=2, grass_ramp=FOLIAGE["grass_dry"])
    add("autumn_birch_tall", broadleaf, *sz("tall", 0.84, 0.94), ramp=FOLIAGE["autumn_gold"], bark=BARK["birch"], shape="airy",
        crown_w=0.84, crown_h=0.74, top=0.52, lenticels=11, trunk_scale=0.80, root_thick=0.85, plates=4, cracks=0,
        limb_scale=0.5, leaves=9, grass_n=3, grass_h=5.0, fallen=2, grass_ramp=FOLIAGE["grass_dry"])
    add("autumn_aspen_twin", broadleaf, *sz("medium", 0.94, 0.86), ramp=FOLIAGE["autumn_gold"], bark=BARK["birch"], twin=True,
        shape="airy", lenticels=8, crown_w=0.84, leaves=10, grass_n=3, grass_h=4.8, fallen=2)
    add("autumn_dead_snag", dead_tree, *sz("tall", 0.80, 0.86), bark=BARK["dark_oak"], grass=FOLIAGE["grass_dry"])

    # =====================================================================
    # 3. BOREAL TAIGA (12)
    # =====================================================================
    add("taiga_spruce_sapling", conifer, 48, 62, ramp=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"])
    add("taiga_spruce_small", conifer, 60, 86, ramp=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"])
    add("taiga_spruce_medium", conifer, 74, 112, ramp=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"])
    add("taiga_spruce_tall", conifer, 86, 138, ramp=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"])
    add("taiga_spruce_giant", conifer, 98, 162, ramp=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"])
    add("taiga_fir_medium", conifer, 78, 110, ramp=FOLIAGE["taiga_fir"], bark=BARK["dark_oak"], style="fir")
    add("taiga_fir_giant", conifer, 100, 150, ramp=FOLIAGE["taiga_fir"], bark=BARK["dark_oak"], style="fir")
    add("taiga_fir_twin", conifer, 90, 128, ramp=FOLIAGE["taiga_fir"], bark=BARK["dark_oak"], style="fir", trunks=2)
    add("taiga_scots_tall", pad_pine, 92, 136, ramp=FOLIAGE["taiga_pine"], bark=BARK["pine_red"], crown_w=0.98)
    add("taiga_scots_mid", pad_pine, 78, 108, ramp=FOLIAGE["taiga_pine"], bark=BARK["pine_red"], crown_w=0.96)
    add("taiga_larch_tall", conifer, 74, 132, ramp=FOLIAGE["taiga_larch"], bark=BARK["cypress"], style="larch", gap=0.6)
    add("taiga_dead_snag", dead_tree, 74, 118, bark=BARK["cypress"], grass=FOLIAGE["highland_pine"])

    # =====================================================================
    # 4. SNOWY ALPINE (12)
    # =====================================================================
    add("alpine_spruce_sapling", conifer, 48, 62, ramp=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], snow=FOLIAGE["alpine_snow"])
    add("alpine_spruce_small", conifer, 60, 86, ramp=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], snow=FOLIAGE["alpine_snow"])
    add("alpine_spruce_medium", conifer, 74, 112, ramp=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], snow=FOLIAGE["alpine_snow"])
    add("alpine_spruce_tall", conifer, 88, 138, ramp=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], snow=FOLIAGE["alpine_snow"])
    add("alpine_spruce_giant", conifer, 100, 162, ramp=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="fir", snow=FOLIAGE["alpine_snow"])
    add("alpine_fir_mid", conifer, 78, 110, ramp=FOLIAGE["alpine_pine"], bark=BARK["cypress"], style="fir", snow=FOLIAGE["alpine_frost"])
    add("alpine_fir_twin", conifer, 92, 128, ramp=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="fir", trunks=2, snow=FOLIAGE["alpine_snow"])
    add("alpine_krummholz_low", wind_tree, 68, 62, ramp=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], wind_dir=-1, snow=FOLIAGE["alpine_snow"],
        crown_frac=0.95, trunk_h=0.36, trunk_r=4.2, pad_style="wide", tiers=2, low=True)
    add("alpine_scots_wind", pad_pine, 86, 108, ramp=FOLIAGE["alpine_pine"], bark=BARK["cypress"], snow=FOLIAGE["alpine_frost"],
        crown_w=0.96, wind=-1)
    add("alpine_juniper_rime", wind_tree, 68, 64, ramp=FOLIAGE["alpine_pine"], bark=BARK["cypress"], wind_dir=-1, snow=FOLIAGE["alpine_snow"],
        crown_frac=0.88, trunk_h=0.46, trunk_r=5.0)
    add("alpine_frost_birch", broadleaf, 68, 86, ramp=FOLIAGE["alpine_frost"], bark=BARK["birch"], shape="airy",
        crown_w=0.84, crown_h=0.74, top=0.52, lenticels=8, trunk_scale=0.80, root_thick=0.85, plates=4, cracks=0,
        limb_scale=0.5, leaves=8, grass_n=3, grass_h=4.4, fallen=1)
    add("alpine_dead_rime", dead_tree, 76, 108, bark=BARK["bleached"], snow=FOLIAGE["alpine_snow"], grass=FOLIAGE["alpine_pine"])

    # =====================================================================
    # 5. GLOAMFEN MARSH (12)
    # =====================================================================
    add("marsh_willow_small", willow, 80, 86, ramp=FOLIAGE["marsh_willow"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"], strands=11)
    add("marsh_willow_medium", willow, 96, 108, ramp=FOLIAGE["marsh_willow"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"], strands=14)
    add("marsh_willow_giant", willow, 107, 132, ramp=FOLIAGE["marsh_willow"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"], strands=17)
    add("marsh_cypress_small", conifer, 62, 86, ramp=FOLIAGE["marsh_cypress"], bark=BARK["cypress"], slender=0.72, gap=0.5, moss=FOLIAGE["marsh_moss"])
    add("marsh_cypress_mid", conifer, 76, 116, ramp=FOLIAGE["marsh_cypress"], bark=BARK["cypress"], slender=0.74, gap=0.4, moss=FOLIAGE["marsh_moss"])
    add("marsh_cypress_tall", conifer, 88, 142, ramp=FOLIAGE["marsh_cypress"], bark=BARK["cypress"], slender=0.74, gap=0.35, moss=FOLIAGE["marsh_moss"])
    add("marsh_mangrove_low", mangrove, 84, 74, ramp=FOLIAGE["marsh_mangrove"], bark=BARK["mangrove"], stilt=4, aerial=2)
    add("marsh_mangrove_mid", mangrove, 96, 88, ramp=FOLIAGE["marsh_mangrove"], bark=BARK["mangrove"], stilt=6, aerial=3)
    add("marsh_alder_crooked", broadleaf, 76, 100, ramp=FOLIAGE["marsh_moss"], bark=BARK["cypress"], shape="maple", lean=0.22, bend=1.5,
        moss=FOLIAGE["marsh_moss"], leaves=14, grass=FOLIAGE["marsh_moss"])
    add("marsh_dead_small", dead_tree, 58, 76, bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"], grass=FOLIAGE["marsh_moss"])
    add("marsh_dead_tall", dead_tree, 78, 116, bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"], grass=FOLIAGE["marsh_moss"])
    add("marsh_dead_giant", dead_tree, 94, 138, bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"], grass=FOLIAGE["marsh_moss"])

    # =====================================================================
    # 6. SUNLIT SAVANNA (12)
    # =====================================================================
    add("savanna_acacia_sapling", acacia, 68, 72, ramp=FOLIAGE["savanna_acacia"], bark=BARK["oak"], trunk_h=0.28, canopy_w=0.90)
    add("savanna_acacia_small", acacia, 86, 68, ramp=FOLIAGE["savanna_acacia"], bark=BARK["oak"])
    add("savanna_acacia_medium", acacia, 102, 84, ramp=FOLIAGE["savanna_acacia"], bark=BARK["oak"])
    add("savanna_acacia_tall", acacia, 114, 102, ramp=FOLIAGE["savanna_acacia"], bark=BARK["oak"], twin_tier=True)
    add("savanna_acacia_giant", acacia, 122, 118, ramp=FOLIAGE["savanna_olive"], bark=BARK["dark_oak"], twin_tier=True)
    add("savanna_baobab_small", baobab, 78, 82, ramp=FOLIAGE["savanna_baobab"], bark=BARK["baobab"], sparse=0.6)
    add("savanna_baobab_mid", baobab, 96, 102, ramp=FOLIAGE["savanna_baobab"], bark=BARK["baobab"])
    add("savanna_baobab_giant", baobab, 116, 126, ramp=FOLIAGE["savanna_baobab"], bark=BARK["baobab"])
    add("savanna_fever_mid", broadleaf, 78, 104, ramp=FOLIAGE["savanna_dry"], bark=BARK["fever"], shape="beech", leaves=14,
        grass=FOLIAGE["grass_dry"], fallen=2)
    add("savanna_marula_mid", broadleaf, 88, 98, ramp=FOLIAGE["savanna_olive"], bark=BARK["oak"], shape="beech", leaves=15,
        grass=FOLIAGE["grass_dry"], fallen=2)
    add("savanna_scrub_low", broadleaf, 62, 76, ramp=FOLIAGE["savanna_dry"], bark=BARK["baobab"], shape="scrub", crown_w=0.94,
        crown_h=0.74, top=0.34, trunk_scale=0.8, leaves=9, grass_n=3, grass_h=4.6, fallen=2, grass=FOLIAGE["grass_dry"])
    add("savanna_dead_bleached", dead_tree, 74, 108, bark=BARK["bleached"], grass=FOLIAGE["grass_dry"])

    # =====================================================================
    # 7. SUNBAKED DESERT (12)
    # =====================================================================
    add("desert_palm_small", palm, 70, 90, ramp=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["date_gold"], trunk_frac=0.62)
    add("desert_palm_mid_l", palm, 86, 112, ramp=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=-1, fronds=8, fruit=ACCENTS["date_gold"], trunk_frac=0.64)
    add("desert_palm_mid_r", palm, 88, 116, ramp=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["date_gold"], trunk_frac=0.64)
    add("desert_palm_tall", palm, 98, 138, ramp=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=1, fronds=9, fruit=ACCENTS["date_gold"], trunk_frac=0.68)
    add("desert_palm_twin", palm, 94, 126, ramp=FOLIAGE["desert_palm"], bark=BARK["palm"], twin=True, fronds=7, fruit=ACCENTS["date_gold"], frond_len=0.40)
    add("desert_fanpalm_low", palm, 74, 82, ramp=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=-1, fan=True, trunk_frac=0.46)
    add("desert_joshua_small", joshua, 62, 68, ramp=FOLIAGE["desert_joshua"], bark=BARK["baobab"], arms=1, height=0.88)
    add("desert_joshua_mid", joshua, 72, 90, ramp=FOLIAGE["desert_joshua"], bark=BARK["baobab"], arms=2, height=0.90)
    add("desert_joshua_tall", joshua, 84, 102, ramp=FOLIAGE["desert_joshua"], bark=BARK["baobab"], arms=3, height=0.90)
    add("desert_tamarisk_low", wind_tree, 68, 66, ramp=FOLIAGE["desert_sage"], bark=BARK["bleached"], wind_dir=1, crown_frac=0.92,
        trunk_h=0.44, trunk_r=4.6, tiers=3, low=True)
    add("desert_dead_small", dead_tree, 58, 72, bark=BARK["bleached"], grass=FOLIAGE["grass_dry"])
    add("desert_dead_snag", dead_tree, 72, 106, bark=BARK["bleached"], grass=FOLIAGE["grass_dry"])

    # =====================================================================
    # 8. RAINFOREST (12)
    # =====================================================================
    add("jungle_kapok_medium", rainforest_giant, 94, 118, ramp=FOLIAGE["jungle_kapok"], bark=BARK["jungle"], style="kapok",
        moss=FOLIAGE["marsh_moss"], vines=2, buttress=1.15)
    add("jungle_kapok_tall", rainforest_giant, 96, 140, ramp=FOLIAGE["jungle_kapok"], bark=BARK["jungle"], style="kapok",
        moss=FOLIAGE["marsh_moss"], vines=3, buttress=1.2)
    add("jungle_kapok_giant", rainforest_giant, 96, 156, ramp=FOLIAGE["jungle_kapok"], bark=BARK["jungle"], style="kapok",
        moss=FOLIAGE["marsh_moss"], vines=4, buttress=1.20)
    add("jungle_fig_mid", rainforest_giant, 96, 112, ramp=FOLIAGE["jungle_teal"], bark=BARK["jungle"], style="fig",
        moss=FOLIAGE["marsh_moss"], vines=3)
    add("jungle_fig_giant", rainforest_giant, 102, 146, ramp=FOLIAGE["jungle_teal"], bark=BARK["jungle"], style="fig",
        moss=FOLIAGE["marsh_moss"], vines=4)
    add("jungle_mahogany_tall", broadleaf, 96, 134, ramp=FOLIAGE["jungle_jade"], bark=BARK["jungle"], shape="dense",
        moss=FOLIAGE["marsh_moss"], leaves=19, grass=FOLIAGE["jungle_banana"], fallen=2)
    add("jungle_mahogany_mid", broadleaf, 82, 106, ramp=FOLIAGE["jungle_jade"], bark=BARK["jungle"], shape="dense",
        moss=FOLIAGE["marsh_moss"], leaves=15, grass=FOLIAGE["jungle_banana"], fallen=2)
    add("jungle_palm_mid", palm, 86, 106, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["coconut"], trunk_frac=0.62)
    add("jungle_palm_tall", palm, 96, 136, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=-1, fronds=9, fruit=ACCENTS["coconut"], trunk_frac=0.66)
    add("jungle_palm_twin", palm, 94, 126, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], twin=True, fronds=7, fruit=ACCENTS["coconut"], frond_len=0.40)
    add("jungle_banana_small", banana, 62, 80, ramp=FOLIAGE["jungle_banana"], leaves=5, trunk_h=0.36)
    add("jungle_banana_mid", banana, 78, 94, ramp=FOLIAGE["jungle_banana"], leaves=6, trunk_h=0.36)

    # =====================================================================
    # 9. HIGHLAND ROCK (12)
    # =====================================================================
    add("highland_juniper_low_l", wind_tree, 70, 64, ramp=FOLIAGE["highland_juniper"], bark=BARK["cypress"], wind_dir=-1, crown_frac=0.94,
        trunk_h=0.46, trunk_r=5.0, low=True)
    add("highland_juniper_low_r", wind_tree, 70, 68, ramp=FOLIAGE["highland_juniper"], bark=BARK["cypress"], wind_dir=1, crown_frac=0.94,
        trunk_h=0.46, trunk_r=5.0, low=True)
    add("highland_juniper_mid", wind_tree, 84, 84, ramp=FOLIAGE["highland_juniper"], bark=BARK["cypress"], wind_dir=1, crown_frac=0.92,
        trunk_h=0.5, trunk_r=5.4)
    add("highland_pine_small", pad_pine, 64, 82, ramp=FOLIAGE["highland_pine"], bark=BARK["pine_red"], crown_w=0.95)
    add("highland_pine_mid", pad_pine, 80, 104, ramp=FOLIAGE["highland_pine"], bark=BARK["pine_red"], crown_w=0.96)
    add("highland_pine_tall", pad_pine, 92, 130, ramp=FOLIAGE["highland_pine"], bark=BARK["pine_red"], crown_w=0.97)
    add("highland_fir_mid", conifer, 70, 104, ramp=FOLIAGE["highland_pine"], bark=BARK["dark_oak"], style="fir")
    add("highland_fir_tall", conifer, 80, 130, ramp=FOLIAGE["highland_pine"], bark=BARK["dark_oak"], style="spruce")
    add("highland_rowan_small", broadleaf, 64, 78, ramp=FOLIAGE["highland_rowan"], bark=BARK["dark_oak"], shape="maple", accent=ACCENTS["red_berry"],
        accent_mode="berries", accent_count=9, leaves=10, grass=FOLIAGE["highland_juniper"], grass_n=3, grass_h=4.8, fallen=1)
    add("highland_rowan_mid", broadleaf, 78, 96, ramp=FOLIAGE["highland_rowan"], bark=BARK["dark_oak"], shape="maple", lean=0.10, bend=1.3,
        accent=ACCENTS["red_berry"], accent_mode="berries", accent_count=12, leaves=13, grass=FOLIAGE["highland_juniper"], fallen=2)
    add("highland_birch_dwarf", broadleaf, 68, 64, ramp=FOLIAGE["highland_juniper"], bark=BARK["birch"], shape="airy",
        crown_w=0.86, crown_h=0.74, top=0.42, lenticels=6, trunk_scale=0.80, root_thick=0.85, plates=4, cracks=0,
        limb_scale=0.5, leaves=8, grass_n=3, grass_h=4.2, fallen=1, grass=FOLIAGE["highland_juniper"])
    add("highland_dead_lightning", dead_tree, 76, 114, bark=BARK["bleached"], snow=None, grass=FOLIAGE["highland_juniper"])

    # =====================================================================
    # 10. COASTAL (8)
    # =====================================================================
    add("coastal_palm_bent_l", palm, 86, 102, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=-1, fronds=8, fruit=ACCENTS["coconut"], trunk_frac=0.62)
    add("coastal_palm_bent_r", palm, 88, 106, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["coconut"], trunk_frac=0.62)
    add("coastal_palm_tall", palm, 98, 128, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=1, fronds=9, fruit=ACCENTS["coconut"], trunk_frac=0.66)
    add("coastal_palm_twin", palm, 94, 122, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], twin=True, fronds=7, fruit=ACCENTS["coconut"], frond_len=0.40)
    add("coastal_palm_squat", palm, 74, 78, ramp=FOLIAGE["coastal_palm"], bark=BARK["palm"], lean_dir=-1, fronds=6, fruit=ACCENTS["coconut"], trunk_frac=0.52)
    add("coastal_cypress_wind_l", wind_tree, 86, 84, ramp=FOLIAGE["coastal_cypress"], bark=BARK["bleached"], wind_dir=-1, crown_frac=0.96,
        trunk_h=0.46, trunk_r=6.0, pad_style="wide", tiers=4)
    add("coastal_cypress_wind_r", wind_tree, 88, 90, ramp=FOLIAGE["coastal_cypress"], bark=BARK["bleached"], wind_dir=1, crown_frac=0.96,
        trunk_h=0.46, trunk_r=6.0, pad_style="wide", tiers=4)
    add("coastal_driftwood_dead", dead_tree, 68, 76, bark=BARK["driftwood"], style="driftwood", grass=FOLIAGE["grass_dry"])

    # =====================================================================
    # BUSHES (24)
    # =====================================================================
    bush_defs = [
        ("bush_meadow_round", "round", 32, 30, "meadow_oak", None, None),
        ("bush_meadow_wide", "wide", 44, 30, "meadow_bright", None, None),
        ("bush_meadow_red_berry", "wide", 42, 30, "meadow_oak", "red_berry", 6),
        ("bush_meadow_blue_berry", "round", 32, 30, "meadow_deep", "blue_berry", 5),
        ("bush_meadow_blossom", "round", 34, 30, "meadow_bright", "pink_petal", 5),
        ("bush_autumn_crimson", "wide", 42, 28, "autumn_crimson", None, None),
        ("bush_autumn_amber", "round", 32, 30, "autumn_amber", "orange_berry", 5),
        ("bush_autumn_gold", "tall", 32, 36, "autumn_amber", None, None),
        ("bush_taiga_spruce", "round", 32, 30, "taiga_spruce", None, None),
        ("bush_taiga_heather", "wide", 42, 28, "taiga_pine", "purple_berry", 6),
        ("bush_taiga_larch", "round", 30, 28, "taiga_larch", None, None),
        ("bush_alpine_snow_low", "wide", 42, 28, "alpine_pine", None, None),
        ("bush_alpine_snow_tall", "tall", 32, 34, "alpine_pine", None, None),
        ("bush_marsh_moss", "wide", 44, 28, "marsh_moss", None, None),
        ("bush_marsh_bramble", "round", 32, 30, "marsh_willow", "purple_berry", 5),
        ("bush_savanna_scrub", "scrub", 34, 28, "savanna_dry", None, None),
        ("bush_savanna_olive", "wide", 42, 28, "savanna_olive", None, None),
        ("bush_desert_sage", "scrub", 34, 28, "desert_sage", None, None),
        ("bush_desert_bloom", "scrub", 34, 30, "desert_sage", "cactus_bloom", 4),
        ("bush_jungle_hibiscus", "wide", 44, 30, "jungle_kapok", "coral_petal", 4),
        ("bush_jungle_jade", "tall", 32, 34, "jungle_jade", None, None),
        ("bush_jungle_berry", "round", 32, 30, "jungle_teal", "yellow_petal", 5),
        ("bush_highland_heather", "wide", 42, 28, "highland_juniper", "lavender_petal", 4),
        ("bush_coastal_seagrape", "wide", 42, 28, "coastal_palm", "purple_berry", 6),
    ]
    for bid, sh, bw, bh, rk, acc, cnt in bush_defs:
        mode = "blossoms" if acc and ("petal" in acc or acc == "cactus_bloom") else "berries"
        kw: dict[str, Any] = {}
        if acc:
            kw.update(accent=ACCENTS[acc], accent_mode=mode, accent_count=cnt)
        if bid == "bush_alpine_snow_low":
            kw.update(snow=FOLIAGE["alpine_snow"])
        if bid == "bush_alpine_snow_tall":
            kw.update(snow=FOLIAGE["alpine_frost"])
        if bid == "bush_marsh_moss":
            kw.update(moss=FOLIAGE["marsh_moss"])
        add(bid, bush, w=bw, h=bh, ramp=FOLIAGE[rk], shape=sh, **kw)

    # =====================================================================
    # FLOWERS (16)
    # =====================================================================
    flower_defs = [
        ("flower_meadow_daisy", "daisy", 27, 26, "meadow_deep", "white_petal", "yellow_petal", 3, 7),
        ("flower_meadow_poppy", "daisy", 27, 26, "meadow_oak", "red_berry", "yellow_petal", 3, 6),
        ("flower_meadow_lavender", "spike", 24, 28, "meadow_deep", "lavender_petal", "white_petal", 5, 6),
        ("flower_meadow_gold", "daisy", 27, 26, "meadow_bright", "yellow_petal", "coral_petal", 3, 6),
        ("flower_autumn_aster", "daisy", 27, 26, "autumn_amber", "lavender_petal", "orange_berry", 3, 7),
        ("flower_autumn_marigold", "daisy", 27, 26, "autumn_gold", "orange_berry", "yellow_petal", 3, 6),
        ("flower_taiga_bell", "bell", 25, 28, "taiga_spruce", "blue_petal", "white_petal", 3, 6),
        ("flower_alpine_edelweiss", "daisy", 25, 26, "alpine_pine", "white_petal", "yellow_petal", 2, 7),
        ("flower_marsh_iris", "spike", 24, 28, "marsh_moss", "purple_berry", "blue_petal", 5, 6),
        ("flower_marsh_lotus", "daisy", 28, 24, "marsh_moss", "pink_petal", "white_petal", 2, 7),
        ("flower_savanna_sun", "daisy", 27, 26, "savanna_dry", "yellow_petal", "orange_berry", 3, 6),
        ("flower_desert_bloom", "daisy", 27, 26, "desert_sage", "cactus_bloom", "yellow_petal", 3, 5),
        ("flower_jungle_orchid", "spike", 24, 28, "jungle_kapok", "pink_petal", "purple_berry", 5, 6),
        ("flower_jungle_coral", "daisy", 27, 26, "jungle_jade", "coral_petal", "yellow_petal", 3, 6),
        ("flower_highland_heather", "spike", 24, 28, "highland_juniper", "lavender_petal", "pink_petal", 5, 6),
        ("flower_coastal_lily", "daisy", 28, 25, "coastal_palm", "white_petal", "yellow_petal", 2, 7),
    ]
    for fid, kind, fw, fh, rk, pa, pb, cnt, petals in flower_defs:
        add(fid, flower_clump, w=fw, h=fh, stem_ramp=FOLIAGE[rk], petal_a=ACCENTS[pa], petal_b=ACCENTS[pb], kind=kind, count=cnt,
            petals=petals)

    # =====================================================================
    # GRASSES, FERNS, REEDS (18)
    # =====================================================================
    grass_defs = [
        ("grass_meadow_short", 30, 24, "grass_meadow", 7, 0, None),
        ("grass_meadow_tall", 34, 30, "grass_meadow", 8, 2, (216, 190, 104)),
        ("grass_autumn_dry", 32, 28, "grass_dry", 7, 2, (228, 200, 116)),
        ("grass_taiga_pine", 32, 26, "taiga_fir", 7, 0, None),
        ("grass_savanna_short", 32, 24, "grass_dry", 6, 0, None),
        ("grass_savanna_tall", 36, 32, "grass_dry", 8, 3, (232, 206, 122)),
        ("grass_desert_dune", 30, 28, "grass_dry", 6, 1, (230, 202, 120)),
        ("grass_highland_tussock", 32, 26, "highland_juniper", 7, 0, None),
        ("grass_coastal_sea", 36, 30, "grass_meadow", 8, 1, (218, 196, 112)),
    ]
    for gid, gw, gh, rk, bl, hd, sd in grass_defs:
        kw = {"blades": bl, "heads": hd}
        if sd is not None:
            kw["seed_ramp"] = sd
        add(gid, grass, w=gw, h=gh, ramp=FOLIAGE[rk], **kw)
    fern_defs = [
        ("fern_meadow", 38, 26, "meadow_oak", 6),
        ("fern_taiga", 38, 26, "taiga_fir", 6),
        ("fern_marsh", 40, 28, "marsh_moss", 6),
        ("fern_jungle_wide", 46, 30, "jungle_banana", 7),
        ("fern_jungle_jade", 42, 28, "jungle_jade", 6),
    ]
    for fid, fw, fh, rk, fr in fern_defs:
        add(fid, fern, w=fw, h=fh, ramp=FOLIAGE[rk], fronds=fr)
    reed_defs = [
        ("reeds_marsh_twin", 30, 42, "reeds_green", 2, 4),
        ("reeds_marsh_dense", 36, 50, "reeds_green", 3, 6),
        ("reeds_jungle_tall", 32, 50, "jungle_banana", 2, 6),
        ("reeds_coastal_gold", 30, 42, "reeds_gold", 2, 4),
    ]
    for rid, rw, rh, rk, hd, lv in reed_defs:
        add(rid, reeds, w=rw, h=rh, ramp=FOLIAGE[rk], heads=hd, leaves=lv)

    # =====================================================================
    # FUNGI & GLOWCAPS (12)
    # =====================================================================
    for gid, gw, gh, rk, cnt, glow in [
        ("glowcap_cyan_single", 20, 30, "glowcap_cyan", 1, True),
        ("glowcap_cyan_pair", 30, 34, "glowcap_cyan", 2, True),
        ("glowcap_cyan_cluster", 38, 34, "glowcap_cyan", 3, True),
        ("glowcap_teal_single", 20, 29, "glowcap_teal", 1, True),
        ("glowcap_teal_pair", 30, 32, "glowcap_teal", 2, True),
        ("glowcap_teal_cluster", 38, 34, "glowcap_teal", 3, True),
        ("mushroom_red_pair", 30, 28, "mushroom_red", 2, False),
        ("mushroom_red_cluster", 36, 30, "mushroom_red", 3, False),
        ("mushroom_amber_pair", 30, 28, "mushroom_amber", 2, False),
        ("mushroom_amber_cluster", 36, 30, "mushroom_amber", 3, False),
        ("mushroom_violet_pair", 30, 28, "mushroom_violet", 2, False),
        ("mushroom_violet_cluster", 36, 30, "mushroom_violet", 3, False),
    ]:
        kw: dict[str, Any] = {"count": cnt, "spotted": True, "glow": glow}
        if glow:
            kw["stem_ramp"] = FOLIAGE["stem_glow"]
        add(gid, glowcap, w=gw, h=gh, ramp=FOLIAGE[rk], **kw)

    # =====================================================================
    # CACTI & SUCCULENTS (9)
    # =====================================================================
    add("cactus_saguaro_short", saguaro, 30, 44, ramp=FOLIAGE["desert_cactus"], arms=1)
    add("cactus_saguaro_mid", saguaro, 36, 56, ramp=FOLIAGE["desert_cactus"], arms=2)
    add("cactus_saguaro_tall", saguaro, 40, 70, ramp=FOLIAGE["desert_cactus"], arms=3)
    add("cactus_prickly_low", prickly, 28, 30, ramp=FOLIAGE["desert_cactus"], pads=4)
    add("cactus_prickly_bloom", prickly, 30, 32, ramp=FOLIAGE["desert_cactus"], pads=5, bloom=True)
    add("cactus_barrel_plain", barrel, 24, 24, ramp=FOLIAGE["desert_cactus"])
    add("cactus_barrel_bloom", barrel, 26, 26, ramp=FOLIAGE["desert_cactus"], bloom=True)
    add("cactus_agave_desert", agave, 34, 26, ramp=FOLIAGE["desert_cactus"])
    add("cactus_agave_savanna", agave, 36, 28, ramp=FOLIAGE["savanna_olive"], bloom_spike=True)

    if reg:
        raise KeyError(f"registry entries without V5 specs: {sorted(reg)[:10]} ... ({len(reg)})")
    assert len(out) == 195, len(out)
    return out


# ---------------------------------------------------------------------------
# QA
# ---------------------------------------------------------------------------
def qa_sprite(im: Image.Image, meta: dict[str, Any], category: str) -> list[str]:
    errs: list[str] = []
    w, h = im.size
    if category == "trees":
        if not (44 <= w <= 130 and 54 <= h <= 172):
            errs.append(f"tree size {w}x{h} out of range")
    else:
        if not (18 <= w <= 56 and 16 <= h <= 80):
            errs.append(f"flora size {w}x{h} out of range")
    arr = im.convert("RGBA").tobytes()
    opaque = soft = bad = 0
    n = len(arr) // 4
    for i in range(0, len(arr), 4):
        a = arr[i + 3]
        if a == 255:
            opaque += 1
        elif a > 0:
            soft += 1
            if (arr[i], arr[i + 1], arr[i + 2]) != (12, 18, 28):
                bad += 1
    if opaque < 60:
        errs.append(f"too few opaque pixels ({opaque})")
    if soft == 0:
        errs.append("missing soft shadow")
    if bad > 0:
        errs.append(f"{bad} halo pixels")
    bo = meta["base_offset_y"]
    if bo < 2:
        errs.append(f"base_offset_y {bo} < 2")
    # contact row non-empty; nothing opaque below the contact row
    if not any(arr[(h - bo - 1) * w * 4 + x * 4 + 3] == 255 for x in range(w)):
        errs.append("empty contact row")
    for y in range(h - bo, h):
        for x in range(w):
            a = arr[(y * w + x) * 4 + 3]
            if a == 255:
                errs.append("opaque art below base line")
                break
    return errs


def main() -> int:
    t0 = time.time()
    specs = build_v5_specs()
    trees_n = sum(1 for s in specs if s["category"] == "trees")
    flora_n = len(specs) - trees_n
    print(f"Building V5 pixel-art library: {len(specs)} assets ({trees_n} trees, {flora_n} flora)")

    entries: list[dict[str, Any]] = []
    errors: list[str] = []
    seen_buffers: dict[bytes, str] = {}
    for idx, s in enumerate(specs, 1):
        rng = random.Random(s["seed"])
        im, meta = s["fn"](rng, *s["args"], **s["params"])
        aid, cat, bm = s["id"], s["category"], s["biome"]
        sub = ASSETS_DIR / "trees" / bm.lower() if cat == "trees" else ASSETS_DIR / cat
        sub.mkdir(parents=True, exist_ok=True)
        dst = sub / f"{aid}.png"
        im.save(dst, format="PNG")
        im2 = Image.open(dst).convert("RGBA")
        errs = qa_sprite(im2, meta, cat)
        raw = im2.tobytes()
        if raw in seen_buffers:
            errs.append(f"duplicate buffer of {seen_buffers[raw]}")
        seen_buffers[raw] = aid
        for e in errs:
            errors.append(f"{aid}: {e}")
        entries.append({
            "id": aid,
            "path": dst.relative_to(REPO_ROOT).as_posix(),
            "category": cat,
            "biome": bm,
            "prop_kind": s["prop_kind"],
            "species": s["species"],
            "height_class": s["height_class"],
            "tags": list(s["tags"]),
            "width": meta["width"],
            "height": meta["height"],
            "base_offset_y": meta["base_offset_y"],
            "colors": meta["colors"],
            "source": {
                "kind": "project_owned_v5_pixel_engine",
                "tools": ["v5_engine.py", "v5_trees.py", "v5_flora.py", "v5_leaves.py", "photocraft-cli 0.24.6"],
                "license": "project-owned",
            },
            "technical_checks_passed": not errs,
        })
        if idx % 25 == 0 or idx == len(specs):
            print(f"  synthesized {idx}/{len(specs)} ({time.time() - t0:.1f}s)")

    # ---- shelf-pack atlas (2px pad, 2048 max width, dims multiple of 4) ----
    pad = 2
    sorted_e = sorted(entries, key=lambda e: (-e["height"], e["id"]))
    max_w = 2048
    x, y, row_h, used_w = pad, pad, 0, 0
    placements: dict[str, tuple[int, int]] = {}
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
        atlas.alpha_composite(Image.open(REPO_ROOT / e["path"]).convert("RGBA"), (px, py))

    atlas_tmp = ASSETS_DIR / "flora_atlas_raw_v5.png"
    atlas_path = ASSETS_DIR / "flora_atlas.png"
    atlas.save(atlas_tmp, format="PNG")
    # lossless verification through the project's headless PhotoCraft CLI (no-op grade keeps pixels identical)
    photocraft_run(atlas_tmp, atlas_path, [("image.adjustments.hueSaturation", {"saturation": 0})], fs_root=ASSETS_DIR)
    atlas_tmp.unlink(missing_ok=True)
    png_back = Image.open(atlas_path).convert("RGBA")
    if png_back.size != (aw, ah):
        errors.append(f"atlas size drift {png_back.size} vs {(aw, ah)}")
    # atlas pixels must equal the sum of the individual sprites
    ref_atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    for e in entries:
        ref_atlas.alpha_composite(Image.open(REPO_ROOT / e["path"]).convert("RGBA"), (e["atlas_x"], e["atlas_y"]))
    if png_back.tobytes() != ref_atlas.tobytes():
        errors.append("atlas pixels differ from individual sprites after photocraft pass")
    if aw % 4 or ah % 4:
        errors.append(f"atlas dims not multiple of 4: {aw}x{ah}")
    print(f"Packed atlas: {aw}x{ah}, {atlas_path.stat().st_size // 1024} KB")

    # ---- QA summary ----
    if errors:
        print(f"QA ERRORS ({len(errors)}):")
        for er in errors[:60]:
            print("  -", er)
    else:
        print(f"QA PASSED: {len(entries)}/{len(entries)} V5 sprites clean (zero halos, valid anchors & contact rows, unique buffers, "
              f"size bounds, atlas parity)")

    manifest = {
        "schema_version": 5,
        "generated_by": "tools/flora_gen/build_library_v5.py",
        "artcraft_tools": ["v5_engine.py", "v5_trees.py", "v5_flora.py", "v5_leaves.py", "photocraft-cli 0.24.6"],
        "atlas": {"path": "assets/flora/flora_atlas.png", "width": aw, "height": ah},
        "counts": {"total": len(entries), "trees": trees_n, "flora_and_bushes": flora_n},
        "assets": sorted(entries, key=lambda x: x["id"]),
    }
    (ASSETS_DIR / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")

    lines = [
        "// @generated by tools/flora_gen/build_library_v5.py — do not edit by hand.",
        "// V5 original project-owned 16-bit pixel-art flora (rim-banded leaf clouds + visible leaves,",
        "// flared roots with grass skirts, visible leaf & needle sprays) + photocraft-cli lossless pass.",
        "",
        'pub const FLORA_ATLAS_PNG: &[u8] = include_bytes!("../../assets/flora/flora_atlas.png");',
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

    write_previews(entries, specs)
    print(f"Done in {time.time() - t0:.1f}s.")
    return 1 if errors else 0


# ---------------------------------------------------------------------------
# preview sheets (V5.2)
# ---------------------------------------------------------------------------
BG_MAP = {
    "EmeraldMeadow": (72, 112, 74, 255),
    "AutumnWoodland": (118, 84, 58, 255),
    "BorealTaiga": (54, 92, 80, 255),
    "SnowyAlpine": (190, 208, 230, 255),
    "GloamfenMarsh": (58, 84, 70, 255),
    "SunlitSavanna": (176, 140, 66, 255),
    "SunbakedDesert": (208, 172, 116, 255),
    "Rainforest": (40, 92, 66, 255),
    "HighlandRock": (128, 130, 132, 255),
    "Coastal": (212, 190, 138, 255),
}
SNAP_DIR = PREVIEWS_DIR / "v51_snapshot"


def _label(dr: ImageDraw.ImageDraw, xy: tuple[int, int], text: str, fill=(250, 250, 242, 255)) -> None:
    x, y = xy
    dr.text((x + 1, y + 1), text, fill=(20, 22, 20, 255))
    dr.text((x, y), text, fill=fill)


def _load_v51_snapshot(entry: dict[str, Any]) -> Image.Image | None:
    """Old V5.1 sprite from the pre-V5.2 snapshot (before/after comparison sheet only)."""
    if entry["category"] == "trees":
        p = SNAP_DIR / "trees" / entry["biome"].lower() / f"{entry['id']}.png"
    else:
        p = SNAP_DIR / entry["category"] / f"{entry['id']}.png"
    if p.exists():
        return Image.open(p).convert("RGBA")
    return None


def _write_zoom_vs_v51(entries: list[dict[str, Any]]) -> None:
    """4x zoom: Pixel Crawler ref | V5.1 (fine/busy) | V5.2 (chunky clusters)."""
    by_id = {e["id"]: e for e in entries}
    pc = REPO_ROOT / "assets/Pixel Crawler - Free Pack/Environment/Props/Static"
    pc_oak = Image.open(pc / "Trees/Model_01/Size_05.png").convert("RGBA").crop((0, 0, 108, 161))
    pc_pine = Image.open(pc / "Trees/Model_03/Size_05.png").convert("RGBA").crop((0, 0, 130, 256))
    veg = Image.open(pc / "Vegetation.png").convert("RGBA")
    pc_bush = veg.crop((3, 32, 45, 96))
    SCALE = 4
    bg = (70, 110, 76, 255)
    tree_rows = [
        ("meadow_oak_giant", pc_oak, "PC ref oak"),
        ("autumn_maple_mid", None, ""),
        ("taiga_spruce_tall", pc_pine, "PC ref tall pine"),
        ("marsh_willow_medium", None, ""),
        ("savanna_acacia_tall", None, ""),
    ]
    bush_rows = [
        ("bush_meadow_round", pc_bush, "PC ref bush"),
        ("bush_meadow_wide", None, ""),
        ("bush_marsh_moss", None, ""),
    ]
    tcell_w, tcell_h = 560, 660
    bcell_w, bcell_h = 560, 190
    W = tcell_w * 3
    H = len(tree_rows) * tcell_h + len(bush_rows) * bcell_h
    sheet = Image.new("RGBA", (W, H), bg)
    dr = ImageDraw.Draw(sheet)
    scale_img = lambda im: im.resize((im.width * SCALE, im.height * SCALE), Image.Resampling.NEAREST)
    for r, (aid, ref, ref_label) in enumerate(tree_rows):
        e = by_id[aid]
        y0 = r * tcell_h
        if ref is not None:
            ri = scale_img(ref)
            if ri.height > tcell_h - 34:
                k = (tcell_h - 34) / ri.height
                ri = ri.resize((max(1, int(ri.width * k)), max(1, int(ri.height * k))), Image.Resampling.NEAREST)
            sheet.alpha_composite(ri, ((tcell_w - ri.width) // 2, y0 + tcell_h - 28 - ri.height))
            _label(dr, (6, y0 + tcell_h - 20), ref_label + " (study only)", (252, 250, 236, 255))
        old = _load_v51_snapshot(e)
        if old is not None:
            oi = scale_img(old)
            sheet.alpha_composite(oi, (tcell_w + (tcell_w - oi.width) // 2, y0 + tcell_h - 28 - oi.height))
            _label(dr, (tcell_w + 6, y0 + tcell_h - 20), f"V5.1 (fine): {aid}", (232, 228, 214, 255))
        ni = scale_img(Image.open(REPO_ROOT / e["path"]).convert("RGBA"))
        sheet.alpha_composite(ni, (2 * tcell_w + (tcell_w - ni.width) // 2, y0 + tcell_h - 28 - ni.height))
        _label(dr, (2 * tcell_w + 6, y0 + tcell_h - 20), f"V5.2 (chunky): {aid}", (252, 250, 236, 255))
    yb = len(tree_rows) * tcell_h
    for r, (aid, ref, ref_label) in enumerate(bush_rows):
        e = by_id[aid]
        y0 = yb + r * bcell_h
        if ref is not None:
            ri = scale_img(ref)
            sheet.alpha_composite(ri, ((tcell_w - ri.width) // 2, y0 + bcell_h - 24 - ri.height))
            _label(dr, (6, y0 + bcell_h - 18), ref_label + " (study only)", (252, 250, 236, 255))
        old = _load_v51_snapshot(e)
        if old is not None:
            oi = scale_img(old)
            sheet.alpha_composite(oi, (tcell_w + (tcell_w - oi.width) // 2, y0 + bcell_h - 24 - oi.height))
            _label(dr, (tcell_w + 6, y0 + bcell_h - 18), f"V5.1 (fine): {aid}", (232, 228, 214, 255))
        ni = scale_img(Image.open(REPO_ROOT / e["path"]).convert("RGBA"))
        sheet.alpha_composite(ni, (2 * tcell_w + (tcell_w - ni.width) // 2, y0 + bcell_h - 24 - ni.height))
        _label(dr, (2 * tcell_w + 6, y0 + bcell_h - 18), f"V5.2 (chunky): {aid}", (252, 250, 236, 255))
    sheet.save(PREVIEWS_DIR / "v52_vs_v51_zoom_4x.png")


def write_previews(entries: list[dict[str, Any]], specs: list[dict[str, Any]]) -> None:
    PREVIEWS_DIR.mkdir(parents=True, exist_ok=True)
    by_id = {e["id"]: e for e in entries}

    # ---------- all 116 trees, 1x, 10 biome rows ----------
    order = ["EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh", "SunlitSavanna",
             "SunbakedDesert", "Rainforest", "HighlandRock", "Coastal"]
    cw, ch, cols = 142, 186, 12
    sheet = Image.new("RGBA", (cols * cw, len(order) * ch), (33, 40, 36, 255))
    dr = ImageDraw.Draw(sheet)
    for r, bm in enumerate(order):
        dr.rectangle([0, r * ch, cols * cw, (r + 1) * ch - 1], fill=BG_MAP[bm])
        row_items = sorted([e for e in entries if e["category"] == "trees" and e["biome"] == bm], key=lambda e: (e["height"], e["id"]))
        _label(dr, (8, r * ch + 4), f"{bm} ({len(row_items)} trees, V5.2 chunky leaf clusters)", (250, 250, 244, 255))
        for c, e in enumerate(row_items[:cols]):
            im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
            sheet.alpha_composite(im, (c * cw + (cw - im.width) // 2, r * ch + ch - 20 - im.height))
            _label(dr, (c * cw + 4, r * ch + ch - 15), f"{e['species'][:11]} {e['width']}x{e['height']}", (246, 246, 238, 255))
    sheet.save(PREVIEWS_DIR / "v52_all_trees_116_1x.png")

    # ---------- all 79 flora & bushes, 2x ----------
    flora = sorted([e for e in entries if e["category"] != "trees"], key=lambda e: (e["category"], e["biome"], e["id"]))
    fcols, fcw, fch = 8, 92, 62
    frows = (len(flora) + fcols - 1) // fcols
    fsheet = Image.new("RGBA", (fcols * fcw, frows * fch), (58, 98, 66, 255))
    fdr = ImageDraw.Draw(fsheet)
    for i, e in enumerate(flora):
        r, c = divmod(i, fcols)
        fdr.rectangle([c * fcw, r * fch, (c + 1) * fcw - 1, (r + 1) * fch - 1], fill=BG_MAP[e["biome"]])
        im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
        fsheet.alpha_composite(im, (c * fcw + (fcw - im.width) // 2, r * fch + fch - 12 - im.height))
        _label(fdr, (c * fcw + 3, r * fch + fch - 11), e["id"].split("_", 1)[1].replace("_", " ")[:15], (248, 248, 240, 255))
    fsheet.resize((fsheet.width * 2, fsheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v52_all_flora_79_2x.png")

    # ---------- pilot trees vs Pixel Crawler references, 2x (labels matched to true crops) ----------
    PC_TREES = REPO_ROOT / "assets/Pixel Crawler - Free Pack/Environment/Props/Static/Trees"
    refs = {
        "oak": Image.open(PC_TREES / "Model_01/Size_05.png").convert("RGBA").crop((0, 0, 108, 161)),
        "round": Image.open(PC_TREES / "Model_02/Size_05.png").convert("RGBA").crop((0, 3, 93, 160)),
        "pine": Image.open(PC_TREES / "Model_03/Size_05.png").convert("RGBA").crop((0, 0, 130, 256)),
        "dead": Image.open(PC_TREES / "Model_03/Size_04.png").convert("RGBA").crop((202, 14, 267, 208)),
    }
    pilot_pairs = [
        ("PC ref: oak", refs["oak"], None), ("meadow_oak_giant", None, "meadow_oak_giant"),
        ("autumn_maple_mid", None, "autumn_maple_mid"), ("meadow_blossom_pink", None, "meadow_blossom_pink"),
        ("meadow_birch_tall", None, "meadow_birch_tall"),
        ("PC ref: tall pine", refs["pine"], None), ("taiga_scots_tall", None, "taiga_scots_tall"),
        ("taiga_spruce_tall", None, "taiga_spruce_tall"), ("alpine_spruce_tall", None, "alpine_spruce_tall"),
        ("marsh_willow_medium", None, "marsh_willow_medium"),
        ("PC ref: round tree", refs["round"], None), ("savanna_acacia_tall", None, "savanna_acacia_tall"),
        ("desert_palm_tall", None, "desert_palm_tall"), ("savanna_baobab_giant", None, "savanna_baobab_giant"),
        ("desert_joshua_tall", None, "desert_joshua_tall"),
        ("PC ref: dead tree", refs["dead"], None), ("autumn_dead_snag", None, "autumn_dead_snag"),
        ("marsh_mangrove_mid", None, "marsh_mangrove_mid"), ("jungle_banana_mid", None, "jungle_banana_mid"),
        ("marsh_cypress_tall", None, "marsh_cypress_tall"),
        ("coastal_palm_tall", None, "coastal_palm_tall"), ("coastal_cypress_wind_r", None, "coastal_cypress_wind_r"),
        ("desert_fanpalm_low", None, "desert_fanpalm_low"), ("jungle_kapok_giant", None, "jungle_kapok_giant"),
    ]
    cw2, ch2, ncol = 156, 290, 8
    rows = (len(pilot_pairs) + ncol - 1) // ncol
    psheet = Image.new("RGBA", (ncol * cw2, rows * ch2), BG_MAP["EmeraldMeadow"])
    pdr = ImageDraw.Draw(psheet)
    for i, (label, ref, aid) in enumerate(pilot_pairs):
        r, c = divmod(i, ncol)
        if i >= ncol:
            pdr.line([(0, r * ch2), (ncol * cw2, r * ch2)], fill=(40, 52, 42, 255))
        if ref is not None:
            im = ref
            if im.height > ch2 - 40:
                im = im.resize((max(1, int(im.width * (ch2 - 40) / im.height)), ch2 - 40), Image.Resampling.NEAREST)
        else:
            im = Image.open(REPO_ROOT / by_id[aid]["path"]).convert("RGBA")
            if im.height > ch2 - 40:
                im = im.resize((max(1, int(im.width * (ch2 - 40) / im.height)), ch2 - 40), Image.Resampling.NEAREST)
        psheet.alpha_composite(im, (c * cw2 + (cw2 - im.width) // 2, r * ch2 + ch2 - 26 - im.height))
        _label(pdr, (c * cw2 + 4, r * ch2 + ch2 - 18), label[:23], (252, 250, 236, 255))
    psheet.resize((psheet.width * 2, psheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v52_pilot_trees_2x.png")

    # ---------- pilot flora vs Pixel Crawler vegetation, 3x (matched crops) ----------
    veg = Image.open(REPO_ROOT / "assets/Pixel Crawler - Free Pack/Environment/Props/Static/Vegetation.png").convert("RGBA")
    veg_refs = {
        "bush": veg.crop((3, 32, 45, 96)),
        "small": veg.crop((2, 124, 46, 142)),
        "reeds": veg.crop((122, 152, 164, 232)),
        "flower": veg.crop((0, 350, 60, 400)),
        "mushroom": veg.crop((60, 238, 125, 275)),
    }
    flora_pairs = [
        ("PC Veg: bush", veg_refs["bush"]), ("bush_meadow_round", by_id_sprite("bush_meadow_round")),
        ("bush_meadow_wide", by_id_sprite("bush_meadow_wide")), ("bush_alpine_snow_low", by_id_sprite("bush_alpine_snow_low")),
        ("PC Veg: small", veg_refs["small"]), ("bush_jungle_hibiscus", by_id_sprite("bush_jungle_hibiscus")),
        ("bush_marsh_moss", by_id_sprite("bush_marsh_moss")), ("bush_savanna_olive", by_id_sprite("bush_savanna_olive")),
        ("PC Veg: reeds", veg_refs["reeds"]), ("reeds_marsh_dense", by_id_sprite("reeds_marsh_dense")),
        ("flower_meadow_daisy", by_id_sprite("flower_meadow_daisy")), ("flower_meadow_lavender", by_id_sprite("flower_meadow_lavender")),
        ("PC Veg: flower", veg_refs["flower"]), ("grass_meadow_tall", by_id_sprite("grass_meadow_tall")),
        ("fern_meadow", by_id_sprite("fern_meadow")), ("flower_savanna_sun", by_id_sprite("flower_savanna_sun")),
        ("PC Veg: mushroom", veg_refs["mushroom"]), ("glowcap_cyan_cluster", by_id_sprite("glowcap_cyan_cluster")),
        ("mushroom_red_cluster", by_id_sprite("mushroom_red_cluster")), ("cactus_saguaro_mid", by_id_sprite("cactus_saguaro_mid")),
        ("cactus_barrel_bloom", by_id_sprite("cactus_barrel_bloom")), ("cactus_prickly_bloom", by_id_sprite("cactus_prickly_bloom")),
        ("cactus_agave_desert", by_id_sprite("cactus_agave_desert")), ("bush_autumn_crimson", by_id_sprite("bush_autumn_crimson")),
    ]
    fcw2, fch2, fncol = 122, 92, 4
    frows2 = (len(flora_pairs) + fncol - 1) // fncol
    f2 = Image.new("RGBA", (fncol * fcw2, frows2 * fch2), BG_MAP["EmeraldMeadow"])
    f2dr = ImageDraw.Draw(f2)
    for i, (label, im) in enumerate(flora_pairs):
        r, c = divmod(i, fncol)
        if i >= fncol:
            f2dr.line([(0, r * fch2), (fncol * fcw2, r * fch2)], fill=(40, 52, 42, 255))
        if im.height > fch2 - 22 or im.width > fcw2 - 8:
            k = min((fcw2 - 8) / im.width, (fch2 - 22) / im.height)
            im = im.resize((max(1, int(im.width * k)), max(1, int(im.height * k))), Image.Resampling.NEAREST)
        f2.alpha_composite(im, (c * fcw2 + (fcw2 - im.width) // 2, r * fch2 + fch2 - 15 - im.height))
        _label(f2dr, (c * fcw2 + 3, r * fch2 + fch2 - 12), label[:20], (252, 250, 236, 255))
    f2.resize((f2.width * 3, f2.height * 3), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "v52_pilot_flora_3x.png")

    # ---------- 4x zoom: PC refs vs V5.1 (fine) vs V5.2 (chunky) ----------
    _write_zoom_vs_v51(entries)


_SPRITE_CACHE: dict[str, Image.Image] = {}


def by_id_sprite(aid: str) -> Image.Image:
    if aid not in _SPRITE_CACHE:
        _SPRITE_CACHE[aid] = Image.open(REPO_ROOT / sprite_relpath(aid)).convert("RGBA")
    return _SPRITE_CACHE[aid]


def sprite_relpath(aid: str) -> str:
    m = json.loads((ASSETS_DIR / "manifest.json").read_text())
    for e in m["assets"]:
        if e["id"] == aid:
            return e["path"]
    raise KeyError(aid)


if __name__ == "__main__":
    sys.exit(main())
