"""Complete 195-asset flora catalog: 116 unique trees + 79 unique bushes & flora.

Covers all 9 terrain biomes + coastal/shoreland landmass, with 5 distinct height tiers:
  - sapling  (~38-54 px)
  - small    (~58-78 px)
  - medium   (~80-104 px)
  - tall     (~106-132 px)
  - giant    (~134-164 px)
Every entry maps deterministically onto the game's existing `PropKind` enum so zero
world-gen determinism breaks while giving huge visual variety across biomes & heights.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Callable
import random

from botany_svg import (
    build_acacia_tree,
    build_banana_tree,
    build_baobab_tree,
    build_broadleaf_tree,
    build_bush,
    build_cactus,
    build_conifer_tree,
    build_cypress_tree,
    build_dead_tree,
    build_fern,
    build_flower_clump,
    build_glowcap,
    build_grass_tuft,
    build_joshua_tree,
    build_juniper_tree,
    build_kapok_tree,
    build_mangrove_tree,
    build_mushroom_cluster,
    build_palm_tree,
    build_reeds,
    build_willow_tree,
)
from palettes import ACCENTS, BARK_RAMPS, FOLIAGE_RAMPS, RGB


@dataclass(frozen=True)
class AssetSpec:
    id: str
    category: str          # trees | bushes | flowers | foliage | fungi | succulents
    biome: str             # EmeraldMeadow | ... | Coastal
    prop_kind: str         # Oak | AutumnOak | Pine | SnowPine | Acacia | JungleTree | DeadTree | Cactus | Bush | FlowerClump | GrassTuft | Reeds | Glowcap
    species: str
    height_class: str      # sapling | small | medium | tall | giant | ground
    w: int
    h: int
    seed: int
    palette: list[RGB]
    builder: Callable[[random.Random], str]
    shadow_rx_ratio: float = 0.36
    shadow_ry: int = 3
    tags: tuple[str, ...] = ()


def _pal(*groups: list[RGB] | RGB) -> list[RGB]:
    out: list[RGB] = []
    for g in groups:
        if isinstance(g, tuple):
            out.append(g)
        else:
            out.extend(g)
    return list(dict.fromkeys(out))


def _pad_svg(svg: str, pad_x: int = 10, pad_top: int = 10, pad_bot: int = 8) -> str:
    """Expand SVG viewBox slightly so wide roots/fronds never clip against viewport edges."""
    import re
    m = re.search(r'width="(\d+)" height="(\d+)" viewBox="0 0 (\d+) (\d+)"', svg)
    if not m:
        return svg
    w, h = int(m.group(1)), int(m.group(2))
    nw, nh = w + pad_x * 2, h + pad_top + pad_bot
    svg = svg.replace(
        f'width="{w}" height="{h}" viewBox="0 0 {w} {h}"',
        f'width="{nw}" height="{nh}" viewBox="{-pad_x} {-pad_top} {nw} {nh}"',
        1,
    )
    return svg


def _wrap(fn: Callable[[random.Random], str], pad_x: int = 10, pad_top: int = 10, pad_bot: int = 8) -> Callable[[random.Random], str]:
    return lambda r: _pad_svg(fn(r), pad_x=pad_x, pad_top=pad_top, pad_bot=pad_bot)


def build_catalog() -> list[AssetSpec]:
    items: list[AssetSpec] = []
    seq = 100

    def next_seed() -> int:
        nonlocal seq
        seq += 37
        return seq

    def add_tree(
        asset_id: str,
        biome: str,
        prop_kind: str,
        species: str,
        height_class: str,
        w: int,
        h: int,
        pal: list[RGB],
        builder: Callable[[random.Random], str],
        shadow_rx: float = 0.36,
        tags: tuple[str, ...] = (),
    ) -> None:
        items.append(AssetSpec(
            id=asset_id,
            category="trees",
            biome=biome,
            prop_kind=prop_kind,
            species=species,
            height_class=height_class,
            w=w + 16,
            h=h + 16,
            seed=next_seed(),
            palette=pal,
            builder=_wrap(builder, pad_x=8, pad_top=10, pad_bot=6),
            shadow_rx_ratio=shadow_rx,
            shadow_ry=3 if h < 120 else 4,
            tags=tags,
        ))

    def add_flora(
        asset_id: str,
        category: str,
        biome: str,
        prop_kind: str,
        species: str,
        w: int,
        h: int,
        pal: list[RGB],
        builder: Callable[[random.Random], str],
        shadow_rx: float = 0.40,
        tags: tuple[str, ...] = (),
    ) -> None:
        items.append(AssetSpec(
            id=asset_id,
            category=category,
            biome=biome,
            prop_kind=prop_kind,
            species=species,
            height_class="ground",
            w=w + 8,
            h=h + 8,
            seed=next_seed(),
            palette=pal,
            builder=_wrap(builder, pad_x=4, pad_top=4, pad_bot=4),
            shadow_rx_ratio=shadow_rx,
            shadow_ry=2,
            tags=tags,
        ))

    # =========================================================================
    # 1. EMERALD MEADOW — 12 unique trees
    # =========================================================================
    bm = "EmeraldMeadow"
    m_oak = _pal(FOLIAGE_RAMPS["meadow_oak"], BARK_RAMPS["oak"])
    m_deep = _pal(FOLIAGE_RAMPS["meadow_deep"], BARK_RAMPS["dark_oak"])
    m_brt = _pal(FOLIAGE_RAMPS["meadow_bright"], BARK_RAMPS["oak"])
    m_birch = _pal(FOLIAGE_RAMPS["meadow_birch"], BARK_RAMPS["birch"], (42, 36, 34))
    m_blos_p = _pal(FOLIAGE_RAMPS["blossom_pink"], BARK_RAMPS["dark_oak"], ACCENTS["white_petal"], ACCENTS["pink_petal"])
    m_blos_c = _pal(FOLIAGE_RAMPS["blossom_cream"], BARK_RAMPS["dark_oak"], ACCENTS["white_petal"], ACCENTS["pink_petal"])
    add_tree("meadow_oak_sapling", bm, "Oak", "oak", "sapling", 38, 48, m_oak, lambda r: build_broadleaf_tree(r, w=38, h=48, foliage=FOLIAGE_RAMPS["meadow_bright"], bark=BARK_RAMPS["oak"], crown_style="round"))
    add_tree("meadow_oak_small", bm, "Oak", "oak", "small", 52, 68, m_oak, lambda r: build_broadleaf_tree(r, w=52, h=68, foliage=FOLIAGE_RAMPS["meadow_oak"], bark=BARK_RAMPS["oak"], crown_style="round"))
    add_tree("meadow_oak_medium", bm, "Oak", "oak", "medium", 68, 92, m_oak, lambda r: build_broadleaf_tree(r, w=68, h=92, foliage=FOLIAGE_RAMPS["meadow_oak"], bark=BARK_RAMPS["oak"], crown_style="round"))
    add_tree("meadow_oak_tall", bm, "Oak", "oak", "tall", 82, 118, m_deep, lambda r: build_broadleaf_tree(r, w=82, h=118, foliage=FOLIAGE_RAMPS["meadow_deep"], bark=BARK_RAMPS["dark_oak"], crown_style="wide"))
    add_tree("meadow_oak_giant", bm, "Oak", "oak", "giant", 102, 140, m_oak, lambda r: build_broadleaf_tree(r, w=102, h=140, foliage=FOLIAGE_RAMPS["meadow_oak"], bark=BARK_RAMPS["oak"], crown_style="wide", moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("meadow_oak_twin", bm, "Oak", "oak", "tall", 84, 110, m_brt, lambda r: build_broadleaf_tree(r, w=84, h=110, foliage=FOLIAGE_RAMPS["meadow_bright"], bark=BARK_RAMPS["oak"], crown_style="twin"))
    add_tree("meadow_birch_small", bm, "Oak", "birch", "small", 44, 68, m_birch, lambda r: build_broadleaf_tree(r, w=44, h=68, foliage=FOLIAGE_RAMPS["meadow_birch"], bark=BARK_RAMPS["birch"], crown_style="tiered", lenticels=True))
    add_tree("meadow_birch_tall", bm, "Oak", "birch", "tall", 54, 108, m_birch, lambda r: build_broadleaf_tree(r, w=54, h=108, foliage=FOLIAGE_RAMPS["meadow_birch"], bark=BARK_RAMPS["birch"], crown_style="pointed", lenticels=True))
    add_tree("meadow_birch_twin", bm, "Oak", "birch", "medium", 62, 92, m_birch, lambda r: build_broadleaf_tree(r, w=62, h=92, foliage=FOLIAGE_RAMPS["meadow_birch"], bark=BARK_RAMPS["birch"], crown_style="twin", lenticels=True))
    add_tree("meadow_elm_tall", bm, "Oak", "elm", "tall", 76, 122, m_deep, lambda r: build_broadleaf_tree(r, w=76, h=122, foliage=FOLIAGE_RAMPS["meadow_deep"], bark=BARK_RAMPS["dark_oak"], crown_style="vase"))
    add_tree("meadow_blossom_pink", bm, "Oak", "blossom", "small", 54, 72, m_blos_p, lambda r: build_broadleaf_tree(r, w=54, h=72, foliage=FOLIAGE_RAMPS["blossom_pink"], bark=BARK_RAMPS["dark_oak"], crown_style="round", accent=ACCENTS["white_petal"]))
    add_tree("meadow_blossom_cream", bm, "Oak", "blossom", "medium", 66, 88, m_blos_c, lambda r: build_broadleaf_tree(r, w=66, h=88, foliage=FOLIAGE_RAMPS["blossom_cream"], bark=BARK_RAMPS["dark_oak"], crown_style="wide", accent=ACCENTS["white_petal"]))

    # =========================================================================
    # 2. AUTUMN WOODLAND — 12 unique trees
    # =========================================================================
    bm = "AutumnWoodland"
    a_cri = _pal(FOLIAGE_RAMPS["autumn_crimson"], BARK_RAMPS["dark_oak"])
    a_amb = _pal(FOLIAGE_RAMPS["autumn_amber"], BARK_RAMPS["oak"])
    a_gld = _pal(FOLIAGE_RAMPS["autumn_gold"], BARK_RAMPS["birch"], (42, 36, 34))
    a_cop = _pal(FOLIAGE_RAMPS["autumn_copper"], BARK_RAMPS["dark_oak"])
    a_ded = _pal(BARK_RAMPS["dark_oak"])
    add_tree("autumn_maple_sapling", bm, "AutumnOak", "maple", "sapling", 38, 50, a_cri, lambda r: build_broadleaf_tree(r, w=38, h=50, foliage=FOLIAGE_RAMPS["autumn_crimson"], bark=BARK_RAMPS["dark_oak"], crown_style="pointed"))
    add_tree("autumn_maple_mid", bm, "AutumnOak", "maple", "medium", 68, 96, a_cri, lambda r: build_broadleaf_tree(r, w=68, h=96, foliage=FOLIAGE_RAMPS["autumn_crimson"], bark=BARK_RAMPS["dark_oak"], crown_style="pointed"))
    add_tree("autumn_maple_giant", bm, "AutumnOak", "maple", "giant", 96, 138, a_cri, lambda r: build_broadleaf_tree(r, w=96, h=138, foliage=FOLIAGE_RAMPS["autumn_crimson"], bark=BARK_RAMPS["dark_oak"], crown_style="wide"))
    add_tree("autumn_oak_small", bm, "AutumnOak", "oak", "small", 54, 70, a_amb, lambda r: build_broadleaf_tree(r, w=54, h=70, foliage=FOLIAGE_RAMPS["autumn_amber"], bark=BARK_RAMPS["oak"], crown_style="round"))
    add_tree("autumn_oak_mid", bm, "AutumnOak", "oak", "medium", 70, 94, a_amb, lambda r: build_broadleaf_tree(r, w=70, h=94, foliage=FOLIAGE_RAMPS["autumn_amber"], bark=BARK_RAMPS["oak"], crown_style="round"))
    add_tree("autumn_oak_tall", bm, "AutumnOak", "oak", "tall", 88, 122, a_amb, lambda r: build_broadleaf_tree(r, w=88, h=122, foliage=FOLIAGE_RAMPS["autumn_amber"], bark=BARK_RAMPS["oak"], crown_style="wide"))
    add_tree("autumn_beech_tall", bm, "AutumnOak", "beech", "tall", 66, 126, a_cop, lambda r: build_broadleaf_tree(r, w=66, h=126, foliage=FOLIAGE_RAMPS["autumn_copper"], bark=BARK_RAMPS["dark_oak"], crown_style="tiered"))
    add_tree("autumn_beech_crooked", bm, "AutumnOak", "beech", "medium", 64, 88, a_cop, lambda r: build_broadleaf_tree(r, w=64, h=88, foliage=FOLIAGE_RAMPS["autumn_copper"], bark=BARK_RAMPS["dark_oak"], crown_style="crooked"))
    add_tree("autumn_birch_small", bm, "AutumnOak", "birch", "small", 44, 72, a_gld, lambda r: build_broadleaf_tree(r, w=44, h=72, foliage=FOLIAGE_RAMPS["autumn_gold"], bark=BARK_RAMPS["birch"], crown_style="tiered", lenticels=True))
    add_tree("autumn_birch_tall", bm, "AutumnOak", "birch", "tall", 56, 114, a_gld, lambda r: build_broadleaf_tree(r, w=56, h=114, foliage=FOLIAGE_RAMPS["autumn_gold"], bark=BARK_RAMPS["birch"], crown_style="pointed", lenticels=True))
    add_tree("autumn_aspen_twin", bm, "AutumnOak", "aspen", "medium", 68, 96, a_gld, lambda r: build_broadleaf_tree(r, w=68, h=96, foliage=FOLIAGE_RAMPS["autumn_gold"], bark=BARK_RAMPS["birch"], crown_style="twin", lenticels=True))
    add_tree("autumn_dead_snag", bm, "DeadTree", "dead", "tall", 64, 102, a_ded, lambda r: build_dead_tree(r, w=64, h=102, bark=BARK_RAMPS["dark_oak"]))

    # =========================================================================
    # 3. BOREAL TAIGA — 12 unique trees
    # =========================================================================
    bm = "BorealTaiga"
    t_spr = _pal(FOLIAGE_RAMPS["taiga_spruce"], BARK_RAMPS["dark_oak"])
    t_pin = _pal(FOLIAGE_RAMPS["taiga_pine"], BARK_RAMPS["pine_red"])
    t_fir = _pal(FOLIAGE_RAMPS["taiga_fir"], BARK_RAMPS["dark_oak"])
    t_lar = _pal(FOLIAGE_RAMPS["taiga_larch"], BARK_RAMPS["cypress"])
    t_ded = _pal(BARK_RAMPS["cypress"])
    add_tree("taiga_spruce_sapling", bm, "Pine", "spruce", "sapling", 34, 52, t_spr, lambda r: build_conifer_tree(r, w=34, h=52, foliage=FOLIAGE_RAMPS["taiga_spruce"], bark=BARK_RAMPS["dark_oak"], style="spruce"))
    add_tree("taiga_spruce_small", bm, "Pine", "spruce", "small", 46, 74, t_spr, lambda r: build_conifer_tree(r, w=46, h=74, foliage=FOLIAGE_RAMPS["taiga_spruce"], bark=BARK_RAMPS["dark_oak"], style="spruce"))
    add_tree("taiga_spruce_medium", bm, "Pine", "spruce", "medium", 58, 102, t_spr, lambda r: build_conifer_tree(r, w=58, h=102, foliage=FOLIAGE_RAMPS["taiga_spruce"], bark=BARK_RAMPS["dark_oak"], style="spruce"))
    add_tree("taiga_spruce_tall", bm, "Pine", "spruce", "tall", 70, 128, t_spr, lambda r: build_conifer_tree(r, w=70, h=128, foliage=FOLIAGE_RAMPS["taiga_spruce"], bark=BARK_RAMPS["dark_oak"], style="spruce"))
    add_tree("taiga_spruce_giant", bm, "Pine", "spruce", "giant", 84, 152, t_spr, lambda r: build_conifer_tree(r, w=84, h=152, foliage=FOLIAGE_RAMPS["taiga_spruce"], bark=BARK_RAMPS["dark_oak"], style="spruce"))
    add_tree("taiga_fir_medium", bm, "Pine", "fir", "medium", 64, 96, t_fir, lambda r: build_conifer_tree(r, w=64, h=96, foliage=FOLIAGE_RAMPS["taiga_fir"], bark=BARK_RAMPS["dark_oak"], style="fir"))
    add_tree("taiga_fir_giant", bm, "Pine", "fir", "giant", 86, 138, t_fir, lambda r: build_conifer_tree(r, w=86, h=138, foliage=FOLIAGE_RAMPS["taiga_fir"], bark=BARK_RAMPS["dark_oak"], style="fir"))
    add_tree("taiga_fir_twin", bm, "Pine", "fir", "tall", 74, 118, t_fir, lambda r: build_conifer_tree(r, w=74, h=118, foliage=FOLIAGE_RAMPS["taiga_fir"], bark=BARK_RAMPS["dark_oak"], style="twin"))
    add_tree("taiga_scots_tall", bm, "Pine", "scots_pine", "tall", 70, 122, t_pin, lambda r: build_conifer_tree(r, w=70, h=122, foliage=FOLIAGE_RAMPS["taiga_pine"], bark=BARK_RAMPS["pine_red"], style="scots"))
    add_tree("taiga_scots_mid", bm, "Pine", "scots_pine", "medium", 62, 92, t_pin, lambda r: build_conifer_tree(r, w=62, h=92, foliage=FOLIAGE_RAMPS["taiga_pine"], bark=BARK_RAMPS["pine_red"], style="scots"))
    add_tree("taiga_larch_tall", bm, "Pine", "larch", "tall", 58, 116, t_lar, lambda r: build_conifer_tree(r, w=58, h=116, foliage=FOLIAGE_RAMPS["taiga_larch"], bark=BARK_RAMPS["cypress"], style="spruce"))
    add_tree("taiga_dead_snag", bm, "DeadTree", "dead", "tall", 56, 110, t_ded, lambda r: build_dead_tree(r, w=56, h=110, bark=BARK_RAMPS["cypress"]))

    # =========================================================================
    # 4. SNOWY ALPINE — 12 unique trees
    # =========================================================================
    bm = "SnowyAlpine"
    al_pin = _pal(FOLIAGE_RAMPS["alpine_pine"], FOLIAGE_RAMPS["alpine_snow"], BARK_RAMPS["dark_oak"])
    al_frst = _pal(FOLIAGE_RAMPS["alpine_pine"], FOLIAGE_RAMPS["alpine_frost"], BARK_RAMPS["cypress"])
    al_birch = _pal(FOLIAGE_RAMPS["alpine_frost"], BARK_RAMPS["birch"], (42, 36, 34))
    al_ded = _pal(BARK_RAMPS["bleached"], FOLIAGE_RAMPS["alpine_snow"])
    add_tree("alpine_spruce_sapling", bm, "SnowPine", "snow_spruce", "sapling", 36, 52, al_pin, lambda r: build_conifer_tree(r, w=36, h=52, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="spruce", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))
    add_tree("alpine_spruce_small", bm, "SnowPine", "snow_spruce", "small", 48, 76, al_pin, lambda r: build_conifer_tree(r, w=48, h=76, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="spruce", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))
    add_tree("alpine_spruce_medium", bm, "SnowPine", "snow_spruce", "medium", 62, 104, al_pin, lambda r: build_conifer_tree(r, w=62, h=104, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="spruce", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))
    add_tree("alpine_spruce_tall", bm, "SnowPine", "snow_spruce", "tall", 72, 130, al_pin, lambda r: build_conifer_tree(r, w=72, h=130, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="spruce", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))
    add_tree("alpine_spruce_giant", bm, "SnowPine", "snow_spruce", "giant", 86, 152, al_pin, lambda r: build_conifer_tree(r, w=86, h=152, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="fir", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))
    add_tree("alpine_fir_mid", bm, "SnowPine", "snow_fir", "medium", 64, 96, al_frst, lambda r: build_conifer_tree(r, w=64, h=96, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["cypress"], style="fir", snow_ramp=FOLIAGE_RAMPS["alpine_frost"]))
    add_tree("alpine_fir_twin", bm, "SnowPine", "snow_fir", "tall", 76, 118, al_pin, lambda r: build_conifer_tree(r, w=76, h=118, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="twin", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))
    add_tree("alpine_krummholz_low", bm, "SnowPine", "krummholz", "small", 56, 62, al_pin, lambda r: build_conifer_tree(r, w=56, h=62, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="krummholz", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))
    add_tree("alpine_scots_wind", bm, "SnowPine", "alpine_pine", "medium", 64, 92, al_frst, lambda r: build_conifer_tree(r, w=64, h=92, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["cypress"], style="scots", snow_ramp=FOLIAGE_RAMPS["alpine_frost"]))
    add_tree("alpine_juniper_rime", bm, "SnowPine", "juniper", "small", 58, 60, al_pin, lambda r: build_juniper_tree(r, w=58, h=60, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["cypress"], wind_dir=-1))
    add_tree("alpine_frost_birch", bm, "SnowPine", "frost_birch", "medium", 48, 86, al_birch, lambda r: build_broadleaf_tree(r, w=48, h=86, foliage=FOLIAGE_RAMPS["alpine_frost"], bark=BARK_RAMPS["birch"], crown_style="tiered", lenticels=True))
    add_tree("alpine_dead_rime", bm, "DeadTree", "dead", "tall", 60, 98, al_ded, lambda r: build_dead_tree(r, w=60, h=98, bark=BARK_RAMPS["bleached"], snow_ramp=FOLIAGE_RAMPS["alpine_snow"]))

    # =========================================================================
    # 5. GLOAMFEN MARSH — 12 unique trees
    # =========================================================================
    bm = "GloamfenMarsh"
    g_wil = _pal(FOLIAGE_RAMPS["marsh_willow"], FOLIAGE_RAMPS["marsh_moss"], BARK_RAMPS["cypress"])
    g_cyp = _pal(FOLIAGE_RAMPS["marsh_cypress"], FOLIAGE_RAMPS["marsh_moss"], BARK_RAMPS["cypress"])
    g_man = _pal(FOLIAGE_RAMPS["marsh_mangrove"], BARK_RAMPS["jungle"])
    g_ded = _pal(BARK_RAMPS["cypress"], FOLIAGE_RAMPS["marsh_moss"])
    add_tree("marsh_willow_small", bm, "DeadTree", "willow", "small", 64, 72, g_wil, lambda r: build_willow_tree(r, w=64, h=72, foliage=FOLIAGE_RAMPS["marsh_willow"], bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_willow_medium", bm, "DeadTree", "willow", "medium", 84, 96, g_wil, lambda r: build_willow_tree(r, w=84, h=96, foliage=FOLIAGE_RAMPS["marsh_willow"], bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_willow_giant", bm, "DeadTree", "willow", "giant", 108, 126, g_wil, lambda r: build_willow_tree(r, w=108, h=126, foliage=FOLIAGE_RAMPS["marsh_willow"], bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_cypress_small", bm, "DeadTree", "cypress", "small", 52, 76, g_cyp, lambda r: build_cypress_tree(r, w=52, h=76, foliage=FOLIAGE_RAMPS["marsh_cypress"], bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_cypress_mid", bm, "DeadTree", "cypress", "medium", 66, 104, g_cyp, lambda r: build_cypress_tree(r, w=66, h=104, foliage=FOLIAGE_RAMPS["marsh_cypress"], bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_cypress_tall", bm, "DeadTree", "cypress", "tall", 76, 134, g_cyp, lambda r: build_cypress_tree(r, w=76, h=134, foliage=FOLIAGE_RAMPS["marsh_cypress"], bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_mangrove_low", bm, "DeadTree", "mangrove", "small", 66, 72, g_man, lambda r: build_mangrove_tree(r, w=66, h=72, foliage=FOLIAGE_RAMPS["marsh_mangrove"], bark=BARK_RAMPS["jungle"]))
    add_tree("marsh_mangrove_mid", bm, "DeadTree", "mangrove", "medium", 82, 92, g_man, lambda r: build_mangrove_tree(r, w=82, h=92, foliage=FOLIAGE_RAMPS["marsh_mangrove"], bark=BARK_RAMPS["jungle"]))
    add_tree("marsh_alder_crooked", bm, "DeadTree", "alder", "medium", 62, 86, g_cyp, lambda r: build_broadleaf_tree(r, w=62, h=86, foliage=FOLIAGE_RAMPS["marsh_moss"], bark=BARK_RAMPS["cypress"], crown_style="crooked", moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_dead_small", bm, "DeadTree", "dead", "small", 46, 66, g_ded, lambda r: build_dead_tree(r, w=46, h=66, bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_dead_tall", bm, "DeadTree", "dead", "tall", 66, 110, g_ded, lambda r: build_dead_tree(r, w=66, h=110, bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))
    add_tree("marsh_dead_giant", bm, "DeadTree", "dead", "giant", 84, 134, g_ded, lambda r: build_dead_tree(r, w=84, h=134, bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]))

    # =========================================================================
    # 6. SUNLIT SAVANNA — 12 unique trees
    # =========================================================================
    bm = "SunlitSavanna"
    s_aca = _pal(FOLIAGE_RAMPS["savanna_acacia"], BARK_RAMPS["oak"])
    s_olv = _pal(FOLIAGE_RAMPS["savanna_olive"], BARK_RAMPS["oak"])
    s_bao = _pal(FOLIAGE_RAMPS["savanna_baobab"], BARK_RAMPS["baobab"])
    s_fev = _pal(FOLIAGE_RAMPS["savanna_dry"], BARK_RAMPS["fever"])
    s_ded = _pal(BARK_RAMPS["bleached"])
    add_tree("savanna_acacia_sapling", bm, "Acacia", "acacia", "sapling", 54, 52, s_aca, lambda r: build_acacia_tree(r, w=54, h=52, foliage=FOLIAGE_RAMPS["savanna_acacia"], bark=BARK_RAMPS["oak"]))
    add_tree("savanna_acacia_small", bm, "Acacia", "acacia", "small", 76, 72, s_aca, lambda r: build_acacia_tree(r, w=76, h=72, foliage=FOLIAGE_RAMPS["savanna_acacia"], bark=BARK_RAMPS["oak"]))
    add_tree("savanna_acacia_medium", bm, "Acacia", "acacia", "medium", 96, 90, s_aca, lambda r: build_acacia_tree(r, w=96, h=90, foliage=FOLIAGE_RAMPS["savanna_acacia"], bark=BARK_RAMPS["oak"]))
    add_tree("savanna_acacia_tall", bm, "Acacia", "acacia", "tall", 108, 112, s_aca, lambda r: build_acacia_tree(r, w=108, h=112, foliage=FOLIAGE_RAMPS["savanna_acacia"], bark=BARK_RAMPS["oak"], twin_tier=True))
    add_tree("savanna_acacia_giant", bm, "Acacia", "acacia", "giant", 104, 130, s_olv, lambda r: build_acacia_tree(r, w=104, h=130, foliage=FOLIAGE_RAMPS["savanna_olive"], bark=BARK_RAMPS["dark_oak"], twin_tier=True))
    add_tree("savanna_baobab_small", bm, "Acacia", "baobab", "small", 64, 76, s_bao, lambda r: build_baobab_tree(r, w=64, h=76, foliage=FOLIAGE_RAMPS["savanna_baobab"], bark=BARK_RAMPS["baobab"]))
    add_tree("savanna_baobab_mid", bm, "Acacia", "baobab", "medium", 82, 102, s_bao, lambda r: build_baobab_tree(r, w=82, h=102, foliage=FOLIAGE_RAMPS["savanna_baobab"], bark=BARK_RAMPS["baobab"]))
    add_tree("savanna_baobab_giant", bm, "Acacia", "baobab", "giant", 104, 136, s_bao, lambda r: build_baobab_tree(r, w=104, h=136, foliage=FOLIAGE_RAMPS["savanna_baobab"], bark=BARK_RAMPS["baobab"]))
    add_tree("savanna_fever_mid", bm, "Acacia", "fever_tree", "medium", 68, 96, s_fev, lambda r: build_broadleaf_tree(r, w=68, h=96, foliage=FOLIAGE_RAMPS["savanna_dry"], bark=BARK_RAMPS["fever"], crown_style="vase"))
    add_tree("savanna_marula_mid", bm, "Acacia", "marula", "medium", 72, 88, s_olv, lambda r: build_broadleaf_tree(r, w=72, h=88, foliage=FOLIAGE_RAMPS["savanna_olive"], bark=BARK_RAMPS["oak"], crown_style="wide"))
    add_tree("savanna_scrub_low", bm, "Acacia", "scrub", "small", 52, 58, s_fev, lambda r: build_broadleaf_tree(r, w=52, h=58, foliage=FOLIAGE_RAMPS["savanna_dry"], bark=BARK_RAMPS["baobab"], crown_style="crooked"))
    add_tree("savanna_dead_bleached", bm, "DeadTree", "dead", "tall", 62, 100, s_ded, lambda r: build_dead_tree(r, w=62, h=100, bark=BARK_RAMPS["bleached"]))

    # =========================================================================
    # 7. SUNBAKED DESERT — 12 unique trees
    # =========================================================================
    bm = "SunbakedDesert"
    d_plm = _pal(FOLIAGE_RAMPS["desert_palm"], BARK_RAMPS["palm"], ACCENTS["date_gold"])
    d_jsh = _pal(FOLIAGE_RAMPS["desert_joshua"], BARK_RAMPS["baobab"])
    d_sag = _pal(FOLIAGE_RAMPS["desert_sage"], BARK_RAMPS["bleached"])
    d_ded = _pal(BARK_RAMPS["bleached"])
    add_tree("desert_palm_small", bm, "DeadTree", "date_palm", "small", 56, 78, d_plm, lambda r: build_palm_tree(r, w=56, h=78, foliage=FOLIAGE_RAMPS["desert_palm"], bark=BARK_RAMPS["palm"], lean_dir=1, fronds=6, fruit=ACCENTS["date_gold"]))
    add_tree("desert_palm_mid_l", bm, "DeadTree", "date_palm", "medium", 70, 102, d_plm, lambda r: build_palm_tree(r, w=70, h=102, foliage=FOLIAGE_RAMPS["desert_palm"], bark=BARK_RAMPS["palm"], lean_dir=-1, fronds=7, fruit=ACCENTS["date_gold"]))
    add_tree("desert_palm_mid_r", bm, "DeadTree", "date_palm", "medium", 72, 106, d_plm, lambda r: build_palm_tree(r, w=72, h=106, foliage=FOLIAGE_RAMPS["desert_palm"], bark=BARK_RAMPS["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["date_gold"]))
    add_tree("desert_palm_tall", bm, "DeadTree", "date_palm", "tall", 82, 132, d_plm, lambda r: build_palm_tree(r, w=82, h=132, foliage=FOLIAGE_RAMPS["desert_palm"], bark=BARK_RAMPS["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["date_gold"]))
    add_tree("desert_palm_twin", bm, "DeadTree", "date_palm", "tall", 90, 122, d_plm, lambda r: build_palm_tree(r, w=90, h=122, foliage=FOLIAGE_RAMPS["desert_palm"], bark=BARK_RAMPS["palm"], twin=True, fronds=7, fruit=ACCENTS["date_gold"]))
    add_tree("desert_fanpalm_low", bm, "DeadTree", "fan_palm", "small", 58, 68, d_plm, lambda r: build_palm_tree(r, w=58, h=68, foliage=FOLIAGE_RAMPS["desert_palm"], bark=BARK_RAMPS["palm"], lean_dir=-1, fronds=8))
    add_tree("desert_joshua_small", bm, "DeadTree", "joshua", "small", 46, 62, d_jsh, lambda r: build_joshua_tree(r, w=46, h=62, foliage=FOLIAGE_RAMPS["desert_joshua"], bark=BARK_RAMPS["baobab"], multi_arm=False))
    add_tree("desert_joshua_mid", bm, "DeadTree", "joshua", "medium", 58, 86, d_jsh, lambda r: build_joshua_tree(r, w=58, h=86, foliage=FOLIAGE_RAMPS["desert_joshua"], bark=BARK_RAMPS["baobab"], multi_arm=True))
    add_tree("desert_joshua_tall", bm, "DeadTree", "joshua", "tall", 72, 108, d_jsh, lambda r: build_joshua_tree(r, w=72, h=108, foliage=FOLIAGE_RAMPS["desert_joshua"], bark=BARK_RAMPS["baobab"], multi_arm=True))
    add_tree("desert_tamarisk_low", bm, "DeadTree", "tamarisk", "small", 54, 62, d_sag, lambda r: build_juniper_tree(r, w=54, h=62, foliage=FOLIAGE_RAMPS["desert_sage"], bark=BARK_RAMPS["bleached"], wind_dir=1))
    add_tree("desert_dead_small", bm, "DeadTree", "dead", "small", 46, 62, d_ded, lambda r: build_dead_tree(r, w=46, h=62, bark=BARK_RAMPS["bleached"]))
    add_tree("desert_dead_snag", bm, "DeadTree", "dead", "tall", 58, 98, d_ded, lambda r: build_dead_tree(r, w=58, h=98, bark=BARK_RAMPS["bleached"]))

    # =========================================================================
    # 8. RAINFOREST — 12 unique trees
    # =========================================================================
    bm = "Rainforest"
    r_kap = _pal(FOLIAGE_RAMPS["jungle_kapok"], FOLIAGE_RAMPS["marsh_moss"], BARK_RAMPS["jungle"])
    r_jad = _pal(FOLIAGE_RAMPS["jungle_jade"], BARK_RAMPS["jungle"])
    r_tel = _pal(FOLIAGE_RAMPS["jungle_teal"], FOLIAGE_RAMPS["marsh_moss"], BARK_RAMPS["jungle"])
    r_ban = _pal(FOLIAGE_RAMPS["jungle_banana"])
    r_plm = _pal(FOLIAGE_RAMPS["coastal_palm"], BARK_RAMPS["palm"], ACCENTS["coconut"])
    add_tree("jungle_kapok_medium", bm, "JungleTree", "kapok", "medium", 88, 108, r_kap, lambda r: build_kapok_tree(r, w=88, h=108, foliage=FOLIAGE_RAMPS["jungle_kapok"], bark=BARK_RAMPS["jungle"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"], aerial_roots=False))
    add_tree("jungle_kapok_tall", bm, "JungleTree", "kapok", "tall", 104, 134, r_kap, lambda r: build_kapok_tree(r, w=104, h=134, foliage=FOLIAGE_RAMPS["jungle_kapok"], bark=BARK_RAMPS["jungle"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"], aerial_roots=True))
    add_tree("jungle_kapok_giant", bm, "JungleTree", "kapok", "giant", 102, 150, r_kap, lambda r: build_kapok_tree(r, w=102, h=150, foliage=FOLIAGE_RAMPS["jungle_kapok"], bark=BARK_RAMPS["jungle"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"], aerial_roots=True))
    add_tree("jungle_fig_mid", bm, "JungleTree", "strangler_fig", "medium", 84, 102, r_tel, lambda r: build_kapok_tree(r, w=84, h=102, foliage=FOLIAGE_RAMPS["jungle_teal"], bark=BARK_RAMPS["jungle"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"], aerial_roots=True))
    add_tree("jungle_fig_giant", bm, "JungleTree", "strangler_fig", "giant", 100, 138, r_tel, lambda r: build_kapok_tree(r, w=100, h=138, foliage=FOLIAGE_RAMPS["jungle_teal"], bark=BARK_RAMPS["jungle"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"], aerial_roots=True))
    add_tree("jungle_mahogany_tall", bm, "JungleTree", "mahogany", "tall", 82, 124, r_jad, lambda r: build_broadleaf_tree(r, w=82, h=124, foliage=FOLIAGE_RAMPS["jungle_jade"], bark=BARK_RAMPS["jungle"], crown_style="wide"))
    add_tree("jungle_mahogany_mid", bm, "JungleTree", "mahogany", "medium", 68, 96, r_jad, lambda r: build_broadleaf_tree(r, w=68, h=96, foliage=FOLIAGE_RAMPS["jungle_jade"], bark=BARK_RAMPS["jungle"], crown_style="tiered"))
    add_tree("jungle_palm_mid", bm, "JungleTree", "tropical_palm", "medium", 68, 98, r_plm, lambda r: build_palm_tree(r, w=68, h=98, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["coconut"]))
    add_tree("jungle_palm_tall", bm, "JungleTree", "tropical_palm", "tall", 80, 128, r_plm, lambda r: build_palm_tree(r, w=80, h=128, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], lean_dir=-1, fronds=8, fruit=ACCENTS["coconut"]))
    add_tree("jungle_palm_twin", bm, "JungleTree", "tropical_palm", "tall", 88, 118, r_plm, lambda r: build_palm_tree(r, w=88, h=118, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], twin=True, fronds=7, fruit=ACCENTS["coconut"]))
    add_tree("jungle_banana_small", bm, "JungleTree", "banana", "small", 52, 62, r_ban, lambda r: build_banana_tree(r, w=52, h=62, foliage=FOLIAGE_RAMPS["jungle_banana"], bark=BARK_RAMPS["oak"]))
    add_tree("jungle_banana_mid", bm, "JungleTree", "banana", "medium", 66, 82, r_ban, lambda r: build_banana_tree(r, w=66, h=82, foliage=FOLIAGE_RAMPS["jungle_banana"], bark=BARK_RAMPS["oak"]))

    # =========================================================================
    # 9. HIGHLAND ROCK — 12 unique trees
    # =========================================================================
    bm = "HighlandRock"
    h_jun = _pal(FOLIAGE_RAMPS["highland_juniper"], BARK_RAMPS["cypress"])
    h_pin = _pal(FOLIAGE_RAMPS["highland_pine"], BARK_RAMPS["pine_red"])
    h_row = _pal(FOLIAGE_RAMPS["highland_rowan"], BARK_RAMPS["dark_oak"], ACCENTS["red_berry"])
    h_bir = _pal(FOLIAGE_RAMPS["highland_juniper"], BARK_RAMPS["birch"], (42, 36, 34))
    h_ded = _pal(BARK_RAMPS["bleached"])
    add_tree("highland_juniper_low_l", bm, "Pine", "juniper", "small", 58, 56, h_jun, lambda r: build_juniper_tree(r, w=58, h=56, foliage=FOLIAGE_RAMPS["highland_juniper"], bark=BARK_RAMPS["cypress"], wind_dir=-1))
    add_tree("highland_juniper_low_r", bm, "Pine", "juniper", "small", 62, 62, h_jun, lambda r: build_juniper_tree(r, w=62, h=62, foliage=FOLIAGE_RAMPS["highland_juniper"], bark=BARK_RAMPS["cypress"], wind_dir=1))
    add_tree("highland_juniper_mid", bm, "Pine", "juniper", "medium", 76, 82, h_jun, lambda r: build_juniper_tree(r, w=76, h=82, foliage=FOLIAGE_RAMPS["highland_juniper"], bark=BARK_RAMPS["cypress"], wind_dir=1))
    add_tree("highland_pine_small", bm, "Pine", "scots_pine", "small", 48, 72, h_pin, lambda r: build_conifer_tree(r, w=48, h=72, foliage=FOLIAGE_RAMPS["highland_pine"], bark=BARK_RAMPS["pine_red"], style="scots"))
    add_tree("highland_pine_mid", bm, "Pine", "scots_pine", "medium", 62, 98, h_pin, lambda r: build_conifer_tree(r, w=62, h=98, foliage=FOLIAGE_RAMPS["highland_pine"], bark=BARK_RAMPS["pine_red"], style="scots"))
    add_tree("highland_pine_tall", bm, "Pine", "scots_pine", "tall", 72, 126, h_pin, lambda r: build_conifer_tree(r, w=72, h=126, foliage=FOLIAGE_RAMPS["highland_pine"], bark=BARK_RAMPS["pine_red"], style="scots"))
    add_tree("highland_fir_mid", bm, "Pine", "crag_fir", "medium", 56, 94, h_pin, lambda r: build_conifer_tree(r, w=56, h=94, foliage=FOLIAGE_RAMPS["highland_pine"], bark=BARK_RAMPS["dark_oak"], style="fir"))
    add_tree("highland_fir_tall", bm, "Pine", "crag_fir", "tall", 66, 120, h_pin, lambda r: build_conifer_tree(r, w=66, h=120, foliage=FOLIAGE_RAMPS["highland_pine"], bark=BARK_RAMPS["dark_oak"], style="spruce"))
    add_tree("highland_rowan_small", bm, "Pine", "rowan", "small", 50, 68, h_row, lambda r: build_broadleaf_tree(r, w=50, h=68, foliage=FOLIAGE_RAMPS["highland_rowan"], bark=BARK_RAMPS["dark_oak"], crown_style="round", accent=ACCENTS["red_berry"]))
    add_tree("highland_rowan_mid", bm, "Pine", "rowan", "medium", 62, 88, h_row, lambda r: build_broadleaf_tree(r, w=62, h=88, foliage=FOLIAGE_RAMPS["highland_rowan"], bark=BARK_RAMPS["dark_oak"], crown_style="crooked", accent=ACCENTS["red_berry"]))
    add_tree("highland_birch_dwarf", bm, "Pine", "stone_birch", "sapling", 40, 56, h_bir, lambda r: build_broadleaf_tree(r, w=40, h=56, foliage=FOLIAGE_RAMPS["highland_juniper"], bark=BARK_RAMPS["birch"], crown_style="crooked", lenticels=True))
    add_tree("highland_dead_lightning", bm, "DeadTree", "dead", "tall", 62, 108, h_ded, lambda r: build_dead_tree(r, w=62, h=108, bark=BARK_RAMPS["bleached"]))

    # =========================================================================
    # 10. COASTAL / SHORELAND / LANDMASS EXTRAS — 8 unique trees (total = 116 trees!)
    # =========================================================================
    bm = "Coastal"
    c_plm = _pal(FOLIAGE_RAMPS["coastal_palm"], BARK_RAMPS["palm"], ACCENTS["coconut"])
    c_cyp = _pal(FOLIAGE_RAMPS["coastal_cypress"], BARK_RAMPS["bleached"])
    c_drf = _pal(BARK_RAMPS["bleached"])
    add_tree("coastal_palm_bent_l", bm, "JungleTree", "coconut_palm", "medium", 70, 98, c_plm, lambda r: build_palm_tree(r, w=70, h=98, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], lean_dir=-1, fronds=7, fruit=ACCENTS["coconut"]))
    add_tree("coastal_palm_bent_r", bm, "JungleTree", "coconut_palm", "medium", 72, 102, c_plm, lambda r: build_palm_tree(r, w=72, h=102, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["coconut"]))
    add_tree("coastal_palm_tall", bm, "JungleTree", "coconut_palm", "tall", 82, 134, c_plm, lambda r: build_palm_tree(r, w=82, h=134, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["coconut"]))
    add_tree("coastal_palm_twin", bm, "JungleTree", "coconut_palm", "tall", 90, 122, c_plm, lambda r: build_palm_tree(r, w=90, h=122, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], twin=True, fronds=7, fruit=ACCENTS["coconut"]))
    add_tree("coastal_palm_squat", bm, "JungleTree", "coconut_palm", "small", 56, 70, c_plm, lambda r: build_palm_tree(r, w=56, h=70, foliage=FOLIAGE_RAMPS["coastal_palm"], bark=BARK_RAMPS["palm"], lean_dir=-1, fronds=6, fruit=ACCENTS["coconut"]))
    add_tree("coastal_cypress_wind_l", bm, "Pine", "monterey_cypress", "medium", 72, 84, c_cyp, lambda r: build_juniper_tree(r, w=72, h=84, foliage=FOLIAGE_RAMPS["coastal_cypress"], bark=BARK_RAMPS["bleached"], wind_dir=-1))
    add_tree("coastal_cypress_wind_r", bm, "Pine", "monterey_cypress", "medium", 76, 92, c_cyp, lambda r: build_juniper_tree(r, w=76, h=92, foliage=FOLIAGE_RAMPS["coastal_cypress"], bark=BARK_RAMPS["bleached"], wind_dir=1))
    add_tree("coastal_driftwood_dead", bm, "DeadTree", "driftwood", "small", 54, 68, c_drf, lambda r: build_dead_tree(r, w=54, h=68, bark=BARK_RAMPS["bleached"]))

    # =========================================================================
    # BUSHES & SHRUBS — 24 unique sprites
    # =========================================================================
    bush_defs = [
        ("bush_meadow_round", "EmeraldMeadow", "meadow_oak", "round", None, 0, None, 38, 30),
        ("bush_meadow_wide", "EmeraldMeadow", "meadow_bright", "wide", None, 0, None, 48, 30),
        ("bush_meadow_red_berry", "EmeraldMeadow", "meadow_oak", "wide", ACCENTS["red_berry"], 8, None, 46, 32),
        ("bush_meadow_blue_berry", "EmeraldMeadow", "meadow_deep", "round", ACCENTS["blue_berry"], 7, None, 40, 30),
        ("bush_meadow_blossom", "EmeraldMeadow", "meadow_bright", "round", ACCENTS["pink_petal"], 8, None, 42, 32),
        ("bush_autumn_crimson", "AutumnWoodland", "autumn_crimson", "wide", None, 0, None, 46, 30),
        ("bush_autumn_amber", "AutumnWoodland", "autumn_amber", "round", ACCENTS["orange_berry"], 6, None, 40, 30),
        ("bush_autumn_gold", "AutumnWoodland", "autumn_gold", "tall", None, 0, None, 36, 36),
        ("bush_taiga_spruce", "BorealTaiga", "taiga_spruce", "round", None, 0, None, 38, 30),
        ("bush_taiga_heather", "BorealTaiga", "taiga_pine", "wide", ACCENTS["purple_berry"], 7, None, 44, 30),
        ("bush_taiga_larch", "BorealTaiga", "taiga_larch", "round", None, 0, None, 36, 28),
        ("bush_alpine_snow_low", "SnowyAlpine", "alpine_pine", "wide", None, 0, FOLIAGE_RAMPS["alpine_snow"], 44, 30),
        ("bush_alpine_snow_tall", "SnowyAlpine", "alpine_pine", "tall", None, 0, FOLIAGE_RAMPS["alpine_frost"], 34, 34),
        ("bush_marsh_moss", "GloamfenMarsh", "marsh_moss", "wide", None, 0, None, 46, 30),
        ("bush_marsh_bramble", "GloamfenMarsh", "marsh_willow", "round", ACCENTS["purple_berry"], 6, None, 40, 32),
        ("bush_savanna_scrub", "SunlitSavanna", "savanna_dry", "scrub", None, 0, None, 44, 30),
        ("bush_savanna_olive", "SunlitSavanna", "savanna_olive", "wide", None, 0, None, 46, 28),
        ("bush_desert_sage", "SunbakedDesert", "desert_sage", "scrub", None, 0, None, 40, 28),
        ("bush_desert_bloom", "SunbakedDesert", "desert_sage", "scrub", ACCENTS["cactus_bloom"], 5, None, 42, 30),
        ("bush_jungle_hibiscus", "Rainforest", "jungle_kapok", "wide", ACCENTS["coral_petal"], 8, None, 48, 34),
        ("bush_jungle_jade", "Rainforest", "jungle_jade", "tall", None, 0, None, 40, 38),
        ("bush_jungle_berry", "Rainforest", "jungle_teal", "round", ACCENTS["yellow_petal"], 7, None, 42, 32),
        ("bush_highland_heather", "HighlandRock", "highland_juniper", "wide", ACCENTS["lavender_petal"], 8, None, 44, 28),
        ("bush_coastal_seagrape", "Coastal", "coastal_palm", "wide", ACCENTS["purple_berry"], 5, None, 44, 30),
    ]
    for bid, bm_b, ramp_k, shape, acc, acc_n, snw, bw, bh in bush_defs:
        p = _pal(
            FOLIAGE_RAMPS[ramp_k],
            *([] if acc is None else [acc]),
            *([] if snw is None else [snw]),
            *(BARK_RAMPS["bleached"] if shape == "scrub" else []),
        )
        add_flora(
            bid, "bushes", bm_b, "Bush", f"bush_{shape}", bw, bh, p,
            (lambda rk, sh, ac, an, sw, ww, hh: (lambda r: build_bush(r, w=ww, h=hh, foliage=FOLIAGE_RAMPS[rk], accent=ac, accent_count=an, snow_ramp=sw, wild_shape=sh)))(ramp_k, shape, acc, acc_n, snw, bw, bh),
        )

    # =========================================================================
    # FLOWERS — 16 unique flower clumps
    # =========================================================================
    flower_defs = [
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
    for fid, bm_f, rk, pa, pb, cnt in flower_defs:
        p = _pal(FOLIAGE_RAMPS[rk], pa, pb, ACCENTS["yellow_petal"])
        add_flora(
            fid, "flowers", bm_f, "FlowerClump", "wildflower", 30, 26, p,
            (lambda rk2, a, b, c: (lambda r: build_flower_clump(r, w=30, h=26, stem_ramp=FOLIAGE_RAMPS[rk2], petal_a=a, petal_b=b, count=c)))(rk, pa, pb, cnt),
        )

    # =========================================================================
    # GRASS TUFTS, FERNS, REEDS & JUNGLE FRONDS — 18 unique sprites
    # =========================================================================
    grass_defs = [
        ("grass_meadow_short", "EmeraldMeadow", "meadow_bright", 6, 26, 20),
        ("grass_meadow_tall", "EmeraldMeadow", "meadow_oak", 8, 30, 26),
        ("grass_autumn_dry", "AutumnWoodland", "autumn_gold", 7, 28, 22),
        ("grass_taiga_pine", "BorealTaiga", "taiga_spruce", 7, 28, 22),
        ("grass_savanna_short", "SunlitSavanna", "savanna_dry", 6, 28, 22),
        ("grass_savanna_tall", "SunlitSavanna", "savanna_dry", 9, 34, 30),
        ("grass_desert_dune", "SunbakedDesert", "reeds_gold", 5, 26, 22),
        ("grass_highland_tussock", "HighlandRock", "highland_juniper", 7, 28, 22),
        ("grass_coastal_sea", "Coastal", "coastal_palm", 8, 32, 26),
    ]
    for gid, bm_g, rk, bl, gw, gh in grass_defs:
        add_flora(
            gid, "foliage", bm_g, "GrassTuft", "grass", gw, gh, _pal(FOLIAGE_RAMPS[rk]),
            (lambda rk2, b, ww, hh: (lambda r: build_grass_tuft(r, w=ww, h=hh, ramp=FOLIAGE_RAMPS[rk2], blades=b)))(rk, bl, gw, gh),
        )

    fern_defs = [
        ("fern_meadow", "EmeraldMeadow", "meadow_oak", 34, 24),
        ("fern_taiga", "BorealTaiga", "taiga_fir", 34, 24),
        ("fern_marsh", "GloamfenMarsh", "marsh_moss", 36, 26),
        ("fern_jungle_wide", "Rainforest", "jungle_banana", 44, 30),
        ("fern_jungle_jade", "Rainforest", "jungle_jade", 40, 28),
    ]
    for fnid, bm_fn, rk, fw, fh in fern_defs:
        add_flora(
            fnid, "foliage", bm_fn, "GrassTuft", "fern", fw, fh, _pal(FOLIAGE_RAMPS[rk]),
            (lambda rk2, ww, hh: (lambda r: build_fern(r, w=ww, h=hh, ramp=FOLIAGE_RAMPS[rk2])))(rk, fw, fh),
        )

    reed_defs = [
        ("reeds_marsh_twin", "GloamfenMarsh", "reeds_green", 2, 28, 38),
        ("reeds_marsh_dense", "GloamfenMarsh", "reeds_green", 3, 34, 44),
        ("reeds_jungle_tall", "Rainforest", "jungle_kapok", 2, 30, 44),
        ("reeds_coastal_gold", "Coastal", "reeds_gold", 2, 28, 36),
    ]
    for rid, bm_r, rk, ct, rw, rh in reed_defs:
        add_flora(
            rid, "foliage", bm_r, "Reeds", "cattail_reeds", rw, rh, _pal(FOLIAGE_RAMPS[rk], ACCENTS["cattail"], ACCENTS["cattail_hi"]),
            (lambda rk2, c, ww, hh: (lambda r: build_reeds(r, w=ww, h=hh, ramp=FOLIAGE_RAMPS[rk2], cattails=c)))(rk, ct, rw, rh),
        )

    # =========================================================================
    # FUNGI & BIOLUMINESCENT GLOWCAPS — 12 unique sprites
    # =========================================================================
    fungi_defs = [
        ("glowcap_cyan_single", "GloamfenMarsh", "Glowcap", "glowcap_cyan", 1, 24, 28),
        ("glowcap_cyan_pair", "GloamfenMarsh", "Glowcap", "glowcap_cyan", 2, 30, 30),
        ("glowcap_cyan_cluster", "GloamfenMarsh", "Glowcap", "glowcap_cyan", 3, 36, 30),
        ("glowcap_teal_single", "Rainforest", "Glowcap", "glowcap_teal", 1, 24, 26),
        ("glowcap_teal_pair", "Rainforest", "Glowcap", "glowcap_teal", 2, 30, 28),
        ("glowcap_teal_cluster", "Rainforest", "Glowcap", "glowcap_teal", 3, 36, 30),
        ("mushroom_red_pair", "EmeraldMeadow", "Glowcap", "mushroom_red", 2, 26, 22),
        ("mushroom_red_cluster", "AutumnWoodland", "Glowcap", "mushroom_red", 3, 32, 26),
        ("mushroom_amber_pair", "AutumnWoodland", "Glowcap", "mushroom_amber", 2, 28, 24),
        ("mushroom_amber_cluster", "BorealTaiga", "Glowcap", "mushroom_amber", 3, 34, 26),
        ("mushroom_violet_pair", "GloamfenMarsh", "Glowcap", "mushroom_violet", 2, 28, 26),
        ("mushroom_violet_cluster", "Rainforest", "Glowcap", "mushroom_violet", 3, 34, 28),
    ]
    for muid, bm_m, pk, rk, cnt, mw, mh in fungi_defs:
        add_flora(
            muid, "fungi", bm_m, pk, rk, mw, mh, _pal(FOLIAGE_RAMPS[rk], ACCENTS["stem_cream"]),
            (lambda rk2, c, ww, hh: (lambda r: build_glowcap(r, w=ww, h=hh, cap_ramp=FOLIAGE_RAMPS[rk2], count=c)))(rk, cnt, mw, mh),
            tags=("emissive",) if "glowcap" in muid else (),
        )

    # =========================================================================
    # CACTI & SUCCULENTS — 9 unique sprites
    # =========================================================================
    cactus_defs = [
        ("cactus_saguaro_short", "SunbakedDesert", "saguaro", False, 30, 38),
        ("cactus_saguaro_mid", "SunbakedDesert", "saguaro", False, 34, 52),
        ("cactus_saguaro_tall", "SunbakedDesert", "saguaro", True, 38, 66),
        ("cactus_prickly_low", "SunbakedDesert", "prickly", False, 30, 30),
        ("cactus_prickly_bloom", "SunbakedDesert", "prickly", True, 32, 32),
        ("cactus_barrel_plain", "SunbakedDesert", "barrel", False, 26, 26),
        ("cactus_barrel_bloom", "SunbakedDesert", "barrel", True, 26, 28),
        ("cactus_agave_desert", "SunbakedDesert", "agave", False, 34, 26),
        ("cactus_agave_savanna", "SunlitSavanna", "agave", False, 38, 30),
    ]
    for cid, bm_c, st, blm, cw, ch in cactus_defs:
        rk = (
            "desert_cactus"
            if ("saguaro" in cid or "barrel" in cid)
            else ("savanna_olive" if "savanna" in cid else "desert_sage")
        )
        p = _pal(FOLIAGE_RAMPS[rk], *([ACCENTS["cactus_bloom"]] if blm else []))
        add_flora(
            cid, "succulents", bm_c, "Cactus", st, cw, ch, p,
            (lambda rk2, s, b, ww, hh: (lambda r: build_cactus(r, w=ww, h=hh, ramp=FOLIAGE_RAMPS[rk2], style=s, bloom=b)))(rk, st, blm, cw, ch),
        )

    return items


if __name__ == "__main__":
    cat = build_catalog()
    trees = [c for c in cat if c.category == "trees"]
    flora = [c for c in cat if c.category != "trees"]
    print(f"Total assets: {len(cat)} | Trees: {len(trees)} | Bushes & Flora: {len(flora)}")
    from collections import Counter
    print("Trees by biome:", dict(Counter(t.biome for t in trees)))
    print("Trees by height:", dict(Counter(t.height_class for t in trees)))
    print("Flora by category:", dict(Counter(f.category for f in flora)))
