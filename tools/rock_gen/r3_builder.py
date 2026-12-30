"""R3.1 Rock Catalog Builder — maps all 266 catalog entries to crisp-facet R3.1 rocks."""

from __future__ import annotations

import math
from typing import Any, Optional

import numpy as np
from PIL import Image

import r3_engine as E
from r3_engine import (
    MAT_DRESS,
    MAT_GEM,
    MAT_STONE,
    MAT_WOOD,
    RockCanvas,
    apply_barnacles,
    apply_cushion_cap,
    apply_foot_dressing,
    apply_kelp_drapes,
    apply_leaf_clusters,
    apply_tidepool,
    apply_vines,
    build_arch_mask,
    build_basalt_columns,
    dilate4,
    draw_crystal_spear,
    embed_ore_veins,
    erode4,
    finalize_r3,
    paint_faceted_stone,
    poly_boulder,
    poly_mask,
    poly_spire,
)
from r3_palettes import (
    BASALT,
    BIOME_KITS,
    COASTAL_WET,
    CRYSTAL_AMBER,
    CRYSTAL_AMETHYST,
    CRYSTAL_CYAN,
    CRYSTAL_EMERALD,
    CRYSTAL_QUARTZ,
    CRYSTAL_RUBY,
    CRYSTAL_SAPPHIRE,
    HOST_DARK,
    HOST_STONE,
    LAVA_CHAR,
    LAVA_GLOW,
    LEAF_CRIMSON,
    LEAF_GOLD,
    LEAF_ORANGE,
    LICHEN_HIGH,
    METEOR_IRON,
    MOSS_JUNGLE,
    MOSS_MEADOW,
    MOSS_TAIGA,
    ORE_AMBER,
    ORE_COAL,
    ORE_COPPER,
    ORE_GOLD,
    ORE_IRON,
    ORE_SILVER,
    RUNE_GLOW,
    SAND_DRIFT,
    SNOW_CAP,
    WOOD_DRIFT,
    BiomeKitR3,
    StoneRamp,
)


def _pick_ramp(kit: BiomeKitR3, rng: np.random.Generator, prefer: Optional[str] = None) -> StoneRamp:
    if prefer == "alt":
        return kit.alt
    if prefer == "dark":
        return kit.dark
    if prefer == "main":
        return kit.main
    r = rng.random()
    if r < 0.62:
        return kit.main
    if r < 0.86:
        return kit.alt
    return kit.dark


def _canvas_for(target_w: int, target_h: int) -> tuple[RockCanvas, float, float]:
    cw = max(56, target_w + 28)
    ch = max(56, target_h + 28)
    return RockCanvas(cw, ch), cw * 0.5, ch - 12.0


def _inner_dims(entry: dict[str, Any]) -> tuple[float, float]:
    """Subtract 2px for 1px outline each side and bo for shadow rows."""
    tw = float(entry["target_w"])
    th = float(entry["target_h"])
    bo = float(entry["bo"])
    return max(8.0, tw - 4.0), max(8.0, th - bo - 4.0)


def _dress_common(
    cv: RockCanvas, mask: np.ndarray, kit: BiomeKitR3, rng: np.random.Generator,
    eid: str, *, is_small: bool = False, is_giant: bool = False,
) -> None:
    b = kit.key
    if b == "EmeraldMeadow":
        if "moss" in eid or "tor" in eid or "arch" in eid or "whaleback" in eid or "hero" in eid or "ledges" in eid:
            apply_cushion_cap(cv, mask, kit.cap, rng, coverage=0.58 if "moss" in eid else 0.44)
        elif not is_small and ("smooth" in eid or "eroded" in eid or rng.random() < 0.55):
            apply_cushion_cap(cv, mask, kit.cap, rng, coverage=0.38)
    elif b == "AutumnWoodland":
        if "leaf" in eid or "tor" in eid or "whaleback" in eid or "smooth" in eid or "hero" in eid:
            apply_leaf_clusters(cv, mask, (LEAF_ORANGE, LEAF_GOLD, LEAF_CRIMSON), rng,
                                count=10 if is_giant else (6 if "leaf" in eid else 3))
        elif rng.random() < 0.55:
            apply_leaf_clusters(cv, mask, (LEAF_ORANGE, LEAF_GOLD), rng, count=2 if is_small else 4)
        if "menhir" in eid or "moss" in eid:
            apply_cushion_cap(cv, mask, MOSS_MEADOW, rng, coverage=0.36)
    elif b == "BorealTaiga":
        if "lichen" in eid or "moss" in eid or "tor" in eid or "whaleback" in eid or "hero" in eid or "ridge" in eid:
            apply_cushion_cap(cv, mask, kit.cap, rng, coverage=0.46)
        elif not is_small and rng.random() < 0.55:
            apply_cushion_cap(cv, mask, LICHEN_HIGH, rng, coverage=0.32)
    elif b == "SnowyAlpine":
        cov = 0.66 if "snow" in eid else (0.52 if is_giant else 0.42)
        apply_cushion_cap(cv, mask, SNOW_CAP, rng, coverage=cov, snow_mode=True)
    elif b == "GloamfenMarsh":
        cov = 0.60 if ("moss" in eid or "arch" in eid or "whaleback" in eid or "tor" in eid) else 0.40
        apply_cushion_cap(cv, mask, kit.cap, rng, coverage=cov)
    elif b == "SunlitSavanna":
        if "grass" in eid or "kopje" in eid or "tor" in eid or "whaleback" in eid:
            apply_cushion_cap(cv, mask, kit.cap, rng, coverage=0.34)
    elif b == "SunbakedDesert":
        if "whaleback" in eid or "mesa" in eid:
            apply_cushion_cap(cv, mask, SAND_DRIFT, rng, coverage=0.28)
    elif b == "Rainforest":
        cov = 0.68 if ("moss" in eid or "karst" in eid or "arch" in eid or "whaleback" in eid or "tor" in eid) else 0.48
        apply_cushion_cap(cv, mask, MOSS_JUNGLE, rng, coverage=cov)
        if ("vine" in eid or "karst" in eid or "arch" in eid or "tor" in eid or "whaleback" in eid) and not is_small:
            apply_vines(cv, mask, MOSS_JUNGLE, rng, count=3 if is_giant else 2)
    elif b == "HighlandRock":
        if "lichen" in eid or "tor" in eid or "whaleback" in eid or "crag_bed" in eid:
            apply_cushion_cap(cv, mask, LICHEN_HIGH, rng, coverage=0.38)
        elif not is_small and rng.random() < 0.40:
            apply_cushion_cap(cv, mask, LICHEN_HIGH, rng, coverage=0.26)
    elif b == "Coastal":
        if "barnacle" in eid or "tideworn" in eid or "stack" in eid or "arch" in eid or "whaleback" in eid:
            apply_barnacles(cv, mask, rng, count=12 if is_giant else 7)
        if "kelp" in eid or "stack" in eid or "ledge" in eid or "arch" in eid:
            apply_kelp_drapes(cv, mask, rng, count=3 if is_giant else 2)


# ---------------------------------------------------------------------------
# Special Geology / Landmark Sprites (18 bespoke hand-tuned compositions)
# ---------------------------------------------------------------------------
def _build_special(entry: dict[str, Any], rng: np.random.Generator) -> RockCanvas:
    eid = entry["id"]
    bw, bh = _inner_dims(entry)
    cv, cx, by = _canvas_for(entry["target_w"], entry["target_h"])

    # ---- 6 Ore Outcrops ----
    ore_map = {
        "ore_iron_outcrop": (ORE_IRON, HOST_STONE, False, 3),
        "ore_copper_outcrop": (ORE_COPPER, HOST_STONE, True, 3),
        "ore_gold_outcrop": (ORE_GOLD, HOST_DARK, False, 4),
        "ore_silver_outcrop": (ORE_SILVER, HOST_DARK, False, 3),
        "ore_coal_outcrop": (ORE_COAL, HOST_STONE, False, 4),
        "ore_amber_quartz_outcrop": (ORE_AMBER, HOST_STONE, False, 3),
    }
    if eid in ore_map:
        ore_ramp, host_ramp, patina, pockets = ore_map[eid]
        if eid == "ore_amber_quartz_outcrop":
            m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw * 0.94, bh * 0.68, rng, flat_top=True))
            paint_faceted_stone(cv, m, host_ramp, rng, n_facets=8, bottom_grime=0.16)
            embed_ore_veins(cv, m, ore_ramp, rng, pockets=2)
            for dx, ln, rad, ang in ((-10, bh * 0.50, 4.2, -0.24), (0, bh * 0.64, 5.2, 0.04), (10, bh * 0.44, 3.8, 0.28)):
                draw_crystal_spear(cv, cx + dx, by - bh * 0.40, ln, rad, ang, CRYSTAL_AMBER)
            return cv
        m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw, bh, rng, flat_top=(eid != "ore_coal_outcrop")))
        cleft = None
        if eid == "ore_coal_outcrop":
            cleft = poly_mask(cv.h, cv.w, [(cx - 2, by - bh), (cx + 2, by - bh), (cx + 1, by - bh * 0.22), (cx - 1, by - bh * 0.22)])
        paint_faceted_stone(cv, m, host_ramp, rng, n_facets=8, cleft_mask=cleft, bottom_grime=0.18)
        embed_ore_veins(cv, m, ore_ramp, rng, pockets=pockets, patina=patina)
        return cv

    # ---- 5 Crystal Clusters ----
    crys_map = {
        "crystal_amethyst": (CRYSTAL_AMETHYST, [(-11, 0.58, 3.6, -0.46), (-5, 0.80, 4.4, -0.18),
                                                (3, 0.92, 4.8, 0.10), (11, 0.58, 3.8, 0.42), (-1, 0.52, 3.4, 0.02)]),
        "crystal_ruby": (CRYSTAL_RUBY, [(-10, 0.56, 3.6, -0.42), (-4, 0.76, 4.2, -0.16),
                                        (4, 0.90, 4.8, 0.12), (10, 0.54, 3.5, 0.44)]),
        "crystal_cyan_arcane": (CRYSTAL_CYAN, [(-13, 0.54, 4.6, -0.34), (-6, 0.82, 5.4, -0.12),
                                               (2, 0.96, 6.2, 0.04), (10, 0.74, 5.0, 0.22), (16, 0.46, 4.0, 0.40)]),
        "crystal_sapphire_ice": (CRYSTAL_SAPPHIRE, [(-12, 0.52, 4.4, -0.36), (-5, 0.80, 5.2, -0.14),
                                                    (3, 0.95, 6.0, 0.06), (11, 0.70, 4.8, 0.24)]),
        "crystal_emerald": (CRYSTAL_EMERALD, [(-26, 0.46, 5.2, -0.44), (-16, 0.72, 6.4, -0.22),
                                              (-5, 0.92, 7.6, -0.06), (7, 0.86, 7.2, 0.10),
                                              (18, 0.68, 6.0, 0.26), (27, 0.44, 5.0, 0.46)]),
    }
    if eid in crys_map:
        gramp, spears = crys_map[eid]
        socket_y = by - bh * 0.22
        for dx, hf, rad, ang in spears:
            draw_crystal_spear(cv, cx + dx, socket_y, bh * hf * 0.84, rad, ang, gramp)
        base_h = min(bh * 0.40, 34.0)
        m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw, base_h, rng, flat_top=True))
        paint_faceted_stone(cv, m, HOST_STONE, rng, n_facets=7, bottom_grime=0.20)
        if bh > 60:
            draw_crystal_spear(cv, cx - 4, by - base_h * 0.34, bh * 0.26, 3.2, -0.28, gramp)
            draw_crystal_spear(cv, cx + 6, by - base_h * 0.30, bh * 0.22, 2.8, 0.32, gramp)
        return cv

    # ---- Open Quartz Geode (angular cracked basalt shell + sparkling teeth!) ----
    if eid == "geode_quartz":
        m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw, bh, rng, flat_top=False))
        paint_faceted_stone(cv, m, HOST_STONE, rng, n_facets=7, bottom_grime=0.18)
        yy, xx = np.mgrid[0:cv.h, 0:cv.w].astype(np.float32)
        gcy = by - bh * 0.46
        rx, ry = bw * 0.30, bh * 0.27
        d = ((xx - cx) / max(2.0, rx)) ** 2 + ((yy - gcy) / max(2.0, ry)) ** 2
        inner = m & (d <= 0.84)
        band = m & (d > 0.84) & (d <= 1.16)
        band2 = m & (d > 1.16) & (d <= 1.38)
        for py, px in zip(*np.nonzero(band2)):
            cv.set_px(py, px, CRYSTAL_QUARTZ.tone(1), mat=MAT_GEM, tone=1)
        for py, px in zip(*np.nonzero(band)):
            cv.set_px(py, px, CRYSTAL_QUARTZ.tone(3), mat=MAT_GEM, tone=3)
        for py, px in zip(*np.nonzero(inner)):
            cv.set_px(py, px, CRYSTAL_AMETHYST.outline, mat=MAT_GEM, tone=0)
        for k in range(10):
            ang = k * (math.tau / 10.0) + float(rng.uniform(-0.15, 0.15))
            tx = cx + math.cos(ang) * rx * 0.72
            ty = gcy + math.sin(ang) * ry * 0.72
            inward = math.atan2(-math.sin(ang), -math.cos(ang)) + math.pi * 0.5
            r_use = CRYSTAL_QUARTZ if (k % 2 == 0) else CRYSTAL_AMETHYST
            draw_crystal_spear(cv, tx, ty, min(rx, ry) * 0.58, 2.2, inward, r_use, tip_ratio=0.45)
        return cv

    # ---- Hexagonal Basalt Column Colonnade ----
    if eid == "landmark_basalt_columns":
        build_basalt_columns(cv, cx, by, bw, bh, rng)
        return cv

    # ---- Glowing Lava-Cracked Obsidian Boulder ----
    if eid == "landmark_lava_boulder":
        lw, lh = min(bw, 52.0), min(bh, 42.0)
        m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, lw, lh, rng, flat_top=False))
        paint_faceted_stone(cv, m, LAVA_CHAR, rng, n_facets=8, top_bias=0.45, bottom_grime=0.14)
        er = erode4(m)
        branches = [
            (cx - 2, by - lh * 0.78, 0.22, 1.0, int(lh * 0.68)),
            (cx - 1, by - lh * 0.44, -0.96, 0.40, int(lw * 0.36)),
            (cx + 1, by - lh * 0.50, 0.94, 0.36, int(lw * 0.38)),
            (cx - 5, by - lh * 0.36, -0.52, 0.85, int(lh * 0.28)),
            (cx + 3, by - lh * 0.56, 0.50, -0.78, int(lh * 0.22)),
        ]
        magma = np.zeros((cv.h, cv.w), dtype=bool)
        for sx, sy, vx, vy, ln in branches:
            px, py = sx, sy
            for k in range(ln):
                ix, iy = int(round(px)), int(round(py))
                if 0 <= iy < cv.h and 0 <= ix < cv.w and er[iy, ix]:
                    magma[iy, ix] = True
                    if k < ln * 0.62 and ix + 1 < cv.w and er[iy, ix + 1]:
                        magma[iy, ix + 1] = True
                px += vx + float(rng.uniform(-0.30, 0.30))
                py += vy + float(rng.uniform(-0.22, 0.30))
        halo = dilate4(magma) & ~magma & m
        for py, px in zip(*np.nonzero(halo)):
            cv.set_px(py, px, LAVA_GLOW.tone(1), mat=MAT_GEM, tone=1)
        for py, px in zip(*np.nonzero(magma)):
            dc = math.hypot(px - cx, py - (by - lh * 0.48)) / max(5.0, min(lw, lh) * 0.44)
            tv = 5 if dc < 0.28 else (4 if dc < 0.58 else 3)
            cv.set_px(py, px, LAVA_GLOW.tone(tv), mat=MAT_GEM, tone=tv)
        return cv

    # ---- Mossy Carved Runestone ----
    if eid == "landmark_runestone_mossy":
        m = poly_mask(cv.h, cv.w, poly_spire(cx, by, bw, bh, rng, style="menhir"))
        paint_faceted_stone(cv, m, HOST_STONE, rng, n_facets=7, ledge_count=1, bottom_grime=0.20)
        ry0 = int(by - bh * 0.68)
        rx0 = int(cx)
        glyph = [
            (0, 0), (-1, 1), (1, 1), (-2, 2), (2, 2), (-1, 3), (1, 3), (0, 4),
            (0, 5), (0, 6), (0, 7), (0, 8), (0, 9), (0, 10), (0, 11),
            (-2, 7), (-1, 6), (1, 6), (2, 7),
            (-1, 12), (1, 12), (-2, 13), (2, 13), (0, 14),
            (0, 16), (0, 17), (-1, 18), (1, 18),
        ]
        for gx, gy in glyph:
            py, px = ry0 + gy * 2, rx0 + gx * 2
            if 0 <= py < cv.h and 0 <= px < cv.w and m[py, px]:
                if py - 1 >= 0 and m[py - 1, px]:
                    cv.set_px(py - 1, px, RUNE_GLOW.outline, mat=MAT_STONE, tone=0)
                cv.set_px(py, px, RUNE_GLOW.tone(5 if gy < 6 else 4), mat=MAT_GEM, tone=4)
                if py + 1 < cv.h and m[py + 1, px]:
                    cv.set_px(py + 1, px, RUNE_GLOW.tone(3), mat=MAT_GEM, tone=3)
        apply_cushion_cap(cv, m, MOSS_MEADOW, rng, coverage=0.45)
        apply_foot_dressing(cv, "moss", MOSS_MEADOW, rng, scale=1.0)
        return cv

    # ---- Traveler's Stacked Flat River-Stone Cairn (fits spire height 56-104!) ----
    if eid == "landmark_traveler_cairn":
        tiers = [
            (1.00, 0.24, 0.0),
            (0.80, 0.22, -1.5),
            (0.62, 0.21, 1.5),
            (0.46, 0.19, -1.0),
            (0.30, 0.17, 1.0),
            (0.20, 0.14, 0.0),
        ]
        cur_y = by
        for idx, (wf, hf, dx) in enumerate(tiers):
            sw = bw * wf
            sh = max(10.0, bh * hf)
            m = poly_mask(cv.h, cv.w, poly_boulder(cx + dx, cur_y, sw, sh, rng, smooth=True))
            paint_faceted_stone(cv, m, HOST_STONE if idx % 2 == 0 else HOST_DARK, rng,
                                smooth=True, occlusion_seam=True, bottom_grime=0.10)
            cur_y -= sh * 0.78
        apply_foot_dressing(cv, "moss", LICHEN_HIGH, rng, scale=0.85)
        return cv

    # ---- Ancient Mossy Stone Arch ----
    if eid == "landmark_stone_arch":
        m, vlip = build_arch_mask(cv.h, cv.w, cx, by, bw, bh, rng)
        paint_faceted_stone(cv, m, HOST_STONE, rng, n_facets=10, cleft_mask=vlip, ledge_count=2, bottom_grime=0.20)
        apply_cushion_cap(cv, m, MOSS_MEADOW, rng, coverage=0.52)
        apply_vines(cv, m, MOSS_MEADOW, rng, count=2)
        apply_foot_dressing(cv, "moss", MOSS_MEADOW, rng, scale=1.1)
        return cv

    # ---- Scorched Meteor Impact Crater (fits giant window 72-128 x 62-124!) ----
    cw_m = bw
    ch_m = max(62.0, bh * 0.90)
    outer = poly_mask(cv.h, cv.w, poly_boulder(cx, by, cw_m, ch_m, rng, flat_top=True))
    paint_faceted_stone(cv, outer, METEOR_IRON, rng, n_facets=11, top_bias=0.45, bottom_grime=0.18)
    yy, xx = np.mgrid[0:cv.h, 0:cv.w].astype(np.float32)
    bcy = by - ch_m * 0.48
    brx, bry = cw_m * 0.32, ch_m * 0.28
    ang_m = np.arctan2((yy - bcy) / max(1.0, bry), (xx - cx) / max(1.0, brx))
    jagged = 0.14 * np.sin(ang_m * 7.0 + 0.6) + 0.08 * np.cos(ang_m * 11.0 - 0.3)
    bd = ((xx - cx) / max(3.0, brx)) ** 2 + ((yy - bcy) / max(3.0, bry)) ** 2 + jagged
    rim = outer & (bd > 0.72) & (bd <= 1.24)
    pit = outer & (bd <= 0.72)
    for py, px in zip(*np.nonzero(rim)):
        is_back_lit = (py > bcy + 2) or (px < cx - 8 and py < bcy)
        is_crest = bd[py, px] > 0.90 and bd[py, px] < 1.06
        tv = 5 if (is_crest and is_back_lit) else (4 if is_back_lit else (3 if bd[py, px] > 0.95 else 1))
        cv.set_px(py, px, METEOR_IRON.tone(tv), mat=MAT_STONE, tone=tv)
    for py, px in zip(*np.nonzero(pit)):
        dd = float(bd[py, px])
        tv = 0 if dd < 0.38 else 1
        cv.set_px(py, px, LAVA_CHAR.tone(tv), mat=MAT_STONE, tone=tv)
    # Glowing impact magma cracks + hot ember core!
    for _ in range(18):
        ang = float(rng.uniform(0.0, math.tau))
        rr = float(rng.uniform(0.0, 0.56))
        ex = int(round(cx + math.cos(ang) * brx * rr))
        ey = int(round(bcy + math.sin(ang) * bry * rr))
        if 0 <= ey < cv.h and 0 <= ex < cv.w and pit[ey, ex]:
            cv.set_px(ey, ex, LAVA_GLOW.tone(5 if rr < 0.24 else 4), mat=MAT_GEM, tone=4)
            if ex + 1 < cv.w and pit[ey, ex + 1] and rr < 0.42:
                cv.set_px(ey, ex + 1, LAVA_GLOW.tone(3), mat=MAT_GEM, tone=3)
    return cv


# ---------------------------------------------------------------------------
# Main R3.1 Sprite Synthesis Dispatcher (All 266 sprites)
# ---------------------------------------------------------------------------
def build_r3_sprite(entry: dict[str, Any]) -> tuple[Image.Image, dict[str, Any]]:
    eid = entry["id"]
    bkey = entry["biome"]
    sc = entry["size_class"]
    kit = BIOME_KITS[bkey]
    rng = np.random.default_rng(entry["seed"])
    bw, bh = _inner_dims(entry)
    cv, cx, by = _canvas_for(entry["target_w"], entry["target_h"])

    is_smooth = any(eid.endswith(s) for s in ("_smooth", "_eroded", "_tideworn", "_whaleback"))
    wet_frac = 0.28 if bkey == "Coastal" else 0.0
    wet_ramp = COASTAL_WET if bkey == "Coastal" else None
    sed_ledges = 2 if bkey in ("SunbakedDesert", "SunlitSavanna") else (1 if bkey == "Coastal" else 0)

    if bkey == "Special":
        cv = _build_special(entry, rng)
        ol = BASALT.outline if ("lava" in eid or "basalt" in eid) else (METEOR_IRON.outline if "meteor" in eid else HOST_STONE.outline)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ol)

    ramp = _pick_ramp(kit, rng, "alt" if ("red" in eid or "granite" in eid) else None)
    if bkey == "SunbakedDesert" and ("red" in eid or "hoodoo" in eid):
        ramp = kit.alt
    if bkey == "Coastal":
        ramp = COASTAL_WET if ("wet" in eid or "kelp" in eid) else (kit.main if rng.random() < 0.65 else kit.alt)

    full_mask = np.zeros((cv.h, cv.w), dtype=bool)

    # ======================== ARCHES (ALL sizes: desert outcrop arch + giant arches!) ========================
    if "arch" in eid:
        m, vlip = build_arch_mask(cv.h, cv.w, cx, by, bw, bh, rng)
        paint_faceted_stone(cv, m, ramp, rng, n_facets=10, cleft_mask=vlip,
                            ledge_count=max(1, sed_ledges), wet_frac=wet_frac * 0.7,
                            wet_ramp=wet_ramp, bottom_grime=0.18)
        _dress_common(cv, m, kit, rng, eid, is_giant=(sc == "giant"))
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.05 if sc == "giant" else 0.85)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    # ======================== PEBBLES (49) ========================
    if sc == "pebble":
        if "cluster" in eid or "heap" in eid or "gravel" in eid:
            for dx, wf, hf, dy in ((-0.24, 0.56, 0.62, -2.0), (0.20, 0.50, 0.56, -1.0),
                                   (-0.02, 0.54, 0.68, 0.0), (0.28, 0.36, 0.42, 0.0)):
                m = poly_mask(cv.h, cv.w, poly_boulder(cx + dx * bw, by + dy, bw * wf, bh * hf, rng, smooth=is_smooth))
                paint_faceted_stone(cv, m, _pick_ramp(kit, rng), rng, smooth=is_smooth, n_facets=5,
                                    chisel_marks=False, wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.10)
                full_mask |= m
        elif "_02" in eid:
            for dx, wf, hf in ((-0.26, 0.46, 0.72), (0.04, 0.52, 0.90), (0.30, 0.38, 0.58)):
                m = poly_mask(cv.h, cv.w, poly_boulder(cx + dx * bw, by, bw * wf, bh * hf, rng, smooth=False))
                paint_faceted_stone(cv, m, ramp, rng, n_facets=5, chisel_marks=False,
                                    wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.10)
                full_mask |= m
        else:
            m1 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.16, by, bw * 0.66, bh * 0.92, rng, smooth=is_smooth))
            paint_faceted_stone(cv, m1, ramp, rng, smooth=is_smooth, n_facets=5, chisel_marks=False,
                                wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.10)
            m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.24, by, bw * 0.46, bh * 0.66, rng, smooth=is_smooth))
            paint_faceted_stone(cv, m2, _pick_ramp(kit, rng), rng, smooth=is_smooth, n_facets=5,
                                chisel_marks=False, wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.10)
            full_mask = m1 | m2
        _dress_common(cv, full_mask, kit, rng, eid, is_small=True)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    # ======================== SMALL ROCKS (49) ========================
    if sc == "small":
        if "stepping" in eid:
            m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw, bh * 0.80, rng, smooth=True))
            paint_faceted_stone(cv, m, ramp, rng, smooth=True, wet_frac=wet_frac * 0.5,
                                wet_ramp=wet_ramp, bottom_grime=0.12)
        else:
            m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw * 0.96, bh * 0.96, rng, smooth=is_smooth))
            cleft = None
            if "cracked" in eid:
                cleft = poly_mask(cv.h, cv.w, [(cx - 1, by - bh * 0.9), (cx + 1, by - bh * 0.9),
                                               (cx + 0.5, by - bh * 0.35), (cx - 0.5, by - bh * 0.35)])
            paint_faceted_stone(cv, m, ramp, rng, smooth=is_smooth, n_facets=6, cleft_mask=cleft,
                                wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.14)
        full_mask = m
        _dress_common(cv, full_mask, kit, rng, eid, is_small=True)
        if bkey in ("EmeraldMeadow", "GloamfenMarsh", "Rainforest") and not is_smooth:
            apply_foot_dressing(cv, "moss", kit.cap, rng, scale=0.72)
        elif kit.foot in ("sand", "snow", "leaf"):
            apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=0.72)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    # ======================== BOULDERS (64) ========================
    if sc == "boulder":
        if "split" in eid:
            m1 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.22, by, bw * 0.58, bh * 0.94, rng, lean=-0.2))
            m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.22, by, bw * 0.54, bh * 0.86, rng, lean=0.2))
            paint_faceted_stone(cv, m1, ramp, rng, n_facets=7, bottom_grime=0.16)
            paint_faceted_stone(cv, m2, ramp, rng, n_facets=7, bottom_grime=0.16, occlusion_seam=True)
            full_mask = m1 | m2
        elif "twin" in eid or "eroded" in eid or "tideworn" in eid:
            m1 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.14, by, bw * 0.72, bh * 0.96, rng, smooth=is_smooth))
            paint_faceted_stone(cv, m1, ramp, rng, smooth=is_smooth, n_facets=7,
                                wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.16)
            m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.27, by, bw * 0.44, bh * 0.62, rng, smooth=is_smooth))
            paint_faceted_stone(cv, m2, _pick_ramp(kit, rng), rng, smooth=is_smooth, n_facets=6,
                                wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.16)
            full_mask = m1 | m2
        else:
            m = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw * 0.96, bh * 0.96, rng, smooth=is_smooth,
                                                   flat_top=("moss" in eid or "tidepool" in eid or "leaf" in eid)))
            paint_faceted_stone(cv, m, ramp, rng, smooth=is_smooth, n_facets=8, ledge_count=1 if sed_ledges else 0,
                                wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.16)
            full_mask = m
            if "tidepool" in eid:
                apply_tidepool(cv, m, cx - bw * 0.02, by - bh * 0.56, bw * 0.22, bh * 0.14, rng)
            if "driftwood" in eid:
                for k in range(int(bw * 0.68)):
                    dx = k - bw * 0.34
                    wx = int(round(cx + dx))
                    wy = int(round(by - bh * 0.44 + math.sin(k * 0.14) * 2.0 + dx * 0.14))
                    for dy, tv in ((-1, 4), (0, 3), (1, 1)):
                        if 0 <= wy + dy < cv.h and 0 <= wx < cv.w and m[wy + dy, wx]:
                            cv.set_px(wy + dy, wx, WOOD_DRIFT.tone(tv), mat=MAT_WOOD, tone=tv)
        _dress_common(cv, full_mask, kit, rng, eid)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=0.95)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    # ======================== OUTCROPS (36) ========================
    if sc == "outcrop":
        flat = ("shelf" in eid or "bed" in eid or "slab" in eid)
        m1 = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw, bh * (0.78 if flat else 0.62), rng, flat_top=True))
        paint_faceted_stone(cv, m1, ramp, rng, n_facets=8, ledge_count=1,
                            wet_frac=wet_frac * 0.7, wet_ramp=wet_ramp, bottom_grime=0.16)
        full_mask = m1
        if not flat:
            m2 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.10, by - bh * 0.30, bw * 0.68, bh * 0.64, rng, flat_top=True))
            paint_faceted_stone(cv, m2, ramp, rng, n_facets=7, occlusion_seam=True, bottom_grime=0.08)
            full_mask |= m2
        if "tide_bed" in eid or "tidepool" in eid:
            apply_tidepool(cv, full_mask, cx - bw * 0.14, by - bh * 0.42, bw * 0.18, bh * 0.13, rng)
            apply_tidepool(cv, full_mask, cx + bw * 0.20, by - bh * 0.32, bw * 0.12, bh * 0.09, rng)
        _dress_common(cv, full_mask, kit, rng, eid)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.0)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    # ======================== SPIRES (25) ========================
    if sc == "spire":
        if "hoodoo" in eid:
            style = "hoodoo"
        elif "menhir" in eid or "monolith" in eid:
            style = "menhir"
        elif "karst" in eid:
            style = "karst"
        elif "sea_stack" in eid:
            style = "sea_stack"
        elif "leaning" in eid:
            style = "leaning"
        elif "notched" in eid or "twin" in eid or "double" in eid:
            style = "notched"
        else:
            style = "crag"
        sw = min(bw, 56.0)
        m = poly_mask(cv.h, cv.w, poly_spire(cx, by, sw, bh, rng, style=style))
        paint_faceted_stone(cv, m, ramp, rng, n_facets=8, ledge_count=max(1, sed_ledges),
                            wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.18)
        full_mask = m
        if style in ("sea_stack", "karst") and bw >= 48:
            side = 1.0 if rng.random() < 0.5 else -1.0
            m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + side * sw * 0.28, by, sw * 0.46, bh * 0.26, rng))
            paint_faceted_stone(cv, m2, _pick_ramp(kit, rng), rng, n_facets=6,
                                wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.18)
            full_mask |= m2
        _dress_common(cv, full_mask, kit, rng, eid)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.0)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    # ======================== GIANTS (43) ========================
    if "whaleback" in eid:
        m1 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.04, by, bw * 0.90, bh * 0.92, rng, smooth=True))
        paint_faceted_stone(cv, m1, ramp, rng, smooth=True, wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.18)
        m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.34, by, bw * 0.38, bh * 0.46, rng, smooth=True))
        paint_faceted_stone(cv, m2, _pick_ramp(kit, rng), rng, smooth=True, wet_frac=wet_frac,
                            wet_ramp=wet_ramp, bottom_grime=0.18, occlusion_seam=True)
        full_mask = m1 | m2
        _dress_common(cv, full_mask, kit, rng, eid, is_giant=True)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.2)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    if "stack_giant" in eid or "karst" in eid or "butte_giant" in eid:
        st = "sea_stack" if "stack" in eid else ("hoodoo" if "butte" in eid else "karst")
        m1 = poly_mask(cv.h, cv.w, poly_spire(cx - bw * 0.04, by, bw * 0.84, bh, rng, style=st))
        paint_faceted_stone(cv, m1, ramp, rng, n_facets=10, ledge_count=max(2, sed_ledges),
                            wet_frac=wet_frac * 0.7, wet_ramp=wet_ramp, bottom_grime=0.18)
        m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.30, by, bw * 0.42, bh * 0.32, rng))
        paint_faceted_stone(cv, m2, _pick_ramp(kit, rng), rng, n_facets=6,
                            wet_frac=wet_frac, wet_ramp=wet_ramp, bottom_grime=0.18)
        full_mask = m1 | m2
        _dress_common(cv, full_mask, kit, rng, eid, is_giant=True)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.15)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    if "mesa" in eid or "ridge" in eid:
        m1 = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw, bh * 0.56, rng, flat_top=True))
        paint_faceted_stone(cv, m1, ramp, rng, n_facets=9, ledge_count=2, bottom_grime=0.18)
        m2 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.08, by - bh * 0.32, bw * 0.74, bh * 0.52, rng, flat_top=True))
        paint_faceted_stone(cv, m2, ramp, rng, n_facets=8, ledge_count=1, occlusion_seam=True, bottom_grime=0.06)
        m3 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.14, by - bh * 0.58, bw * 0.48, bh * 0.36, rng, flat_top=True))
        paint_faceted_stone(cv, m3, ramp, rng, n_facets=6, occlusion_seam=True, bottom_grime=0.0)
        full_mask = m1 | m2 | m3
        _dress_common(cv, full_mask, kit, rng, eid, is_giant=True)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.2)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    if "split" in eid:
        m1 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.22, by, bw * 0.58, bh * 0.96, rng, lean=-0.16))
        m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.22, by, bw * 0.54, bh * 0.88, rng, lean=0.18))
        paint_faceted_stone(cv, m1, ramp, rng, n_facets=8, ledge_count=1 if sed_ledges else 0, bottom_grime=0.18)
        paint_faceted_stone(cv, m2, ramp, rng, n_facets=8, ledge_count=1 if sed_ledges else 0, bottom_grime=0.18, occlusion_seam=True)
        full_mask = m1 | m2
        _dress_common(cv, full_mask, kit, rng, eid, is_giant=True)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.2)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    if "tor" in eid or "kopje" in eid or "crag" in eid:
        m1 = poly_mask(cv.h, cv.w, poly_boulder(cx, by, bw, bh * 0.58, rng, flat_top=True))
        paint_faceted_stone(cv, m1, ramp, rng, n_facets=9, ledge_count=1 if sed_ledges else 0, bottom_grime=0.18)
        m2 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.08, by - bh * 0.24, bw * 0.68, bh * 0.72, rng, flat_top=False))
        paint_faceted_stone(cv, m2, ramp, rng, n_facets=8, occlusion_seam=True, bottom_grime=0.06)
        m3 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.28, by - bh * 0.06, bw * 0.44, bh * 0.48, rng, flat_top=False))
        paint_faceted_stone(cv, m3, _pick_ramp(kit, rng), rng, n_facets=6, occlusion_seam=True, bottom_grime=0.08)
        full_mask = m1 | m2 | m3
        _dress_common(cv, full_mask, kit, rng, eid, is_giant=True)
        apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.2)
        return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)

    # Hero giant boulder
    m1 = poly_mask(cv.h, cv.w, poly_boulder(cx - bw * 0.04, by, bw * 0.90, bh * 0.96, rng, flat_top=False))
    paint_faceted_stone(cv, m1, ramp, rng, n_facets=10, ledge_count=1 if sed_ledges else 0, bottom_grime=0.18)
    m2 = poly_mask(cv.h, cv.w, poly_boulder(cx + bw * 0.34, by, bw * 0.34, bh * 0.44, rng, flat_top=False))
    paint_faceted_stone(cv, m2, _pick_ramp(kit, rng), rng, n_facets=6, bottom_grime=0.18, occlusion_seam=True)
    full_mask = m1 | m2
    _dress_common(cv, full_mask, kit, rng, eid, is_giant=True)
    apply_foot_dressing(cv, kit.foot, kit.cap, rng, scale=1.2)
    return finalize_r3(cv, bo=entry["bo"], outline_rgb=ramp.outline)
