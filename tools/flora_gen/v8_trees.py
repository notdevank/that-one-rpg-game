"""V8 hero tree builders — 3/4 top-down pixel-art trees with clearly visible leaves.

Drop-in replacement for all 13 archetypes in v6_trees.py. Every canopy is built from
sculpted, overlapping individual leaves and 3–5-leaf rosettes (v8_leaves.py) over clean,
integrated trunks/roots — zero blurry 3D noise blobs, zero floating Y-sticker forks, and
strict 1 px warm-umber silhouette outlines via v6_engine.Canvas.
"""

from __future__ import annotations

import math
import random
from typing import Sequence

import numpy as np

from palettes_v5 import ACCENTS, BarkRamp, FoliageRamp, RGB
from v6_engine import Canvas, TAU, shift_mask
import v6_trees as v6t
from v8_leaves import (
    cast_canopy_shadow,
    conifer_tier_skirt,
    crown_highlight_sprigs,
    leaf_fan,
    leafy_bough_pillow,
    needle_wedge,
    palm_leaflet_frond,
    pixel_leaf,
    sculpted_root_base,
    willow_leaf_strand,
)

# Reuse shared layout tables, accent/moss/snow stamps, ground dressing & banana paddle leaf
_transform_layout = v6t._transform_layout
_hero_margin = v6t._hero_margin
trunk_curve = v6t.trunk_curve
snow_caps = v6t.snow_caps
stamp_berries = v6t.stamp_berries
stamp_blossoms = v6t.stamp_blossoms
moss_patch = v6t.moss_patch
dress_base = v6t.dress_base
toe_nubs = v6t.toe_nubs
_stamp_fruit = v6t._stamp_fruit
_paddle_leaf = v6t._paddle_leaf
_fan_blade = v6t._fan_blade
_stamp_blade = v6t._stamp_blade


def _leaf_shape_for(shape: str) -> str:
    if shape in ("oak", "whiteoak", "scrub"):
        return "lobed"
    if shape in ("willow", "birch", "aspen"):
        return "narrow"
    return "almond"


def _integrated_limbs(cv: Canvas, xt: float, yt: float, w: float, H: float, k: float,
                      bark: BarkRamp, rng: random.Random, *, spread: float = 1.0,
                      r0: float = 4.0, center_limb: bool = True) -> None:
    """Organic curving boughs that fork out of the trunk and taper smoothly to fine tips
    inside the crown (no stiff straight sticks or flat diagonal cut ends)."""
    for side in (-1, 1):
        dx = 0.072 * w * spread * rng.uniform(0.90, 1.12)
        dy = 0.064 * H * rng.uniform(0.90, 1.12)
        pts = [
            (xt + side * 0.4, yt + 3.2, r0 * 0.85 * k),
            (xt + side * dx * 0.46, yt - dy * 0.56, r0 * 0.62 * k),
            (xt + side * dx * 1.08, yt - dy * 1.18, r0 * 0.36 * k),
            (xt + side * dx * 1.48, yt - dy * 1.85, 0.75),
        ]
        cv.paint_tube(pts, bark, steps=10, plates=3, cracks=0, ridge=True, rng=rng)
    if center_limb:
        cl = [
            (xt + 0.2, yt + 2.4, r0 * 0.66 * k),
            (xt + rng.uniform(-1.8, 2.2), yt - 0.055 * H, r0 * 0.42 * k),
            (xt + rng.uniform(-2.6, 2.6), yt - 0.120 * H, 0.7),
        ]
        cv.paint_tube(cl, bark, steps=9, plates=2, cracks=0, ridge=False, rng=rng)


# ---------------------------------------------------------------------------
# BROADLEAF (oak, maple, birch, elm, blossom, beech, aspen, mahogany, ...)
# ---------------------------------------------------------------------------
def _paint_broadleaf(cv: Canvas, rng: random.Random, *, w: float, H: float, base_x: float, base_y: float,
                     crown_cx: float, crown_cy: float, crown_rx: float, crown_ry: float,
                     ramp: FoliageRamp, bark: BarkRamp, layout: dict, k: float, shape: str = "oak",
                     top: float = 0.50, r_base: float = 8.6, r_top: float = 3.2, lean: float = 0.0, bend: float = 1.0,
                     plates: int = 20, cracks: int = 2, lenticels: int = 0, moss: FoliageRamp | None = None,
                     snow: FoliageRamp | None = None, accent: RGB | None = None, accent_mode: str | None = None,
                     accent_count: int = 0, skip_prob: float = 0.0, root_scale: float = 1.0,
                     trunk_scale: float = 1.0, limb_scale: float = 1.0, no_limbs: bool = False,
                     brows: bool = True, leaf_scale: float = 1.0, detail: float = 1.0) -> list:
    spots: list[tuple[float, float, float, float, int]] = []
    lshape = _leaf_shape_for(shape)

    def P(fx: float, fy: float):
        return crown_cx + fx * crown_rx, crown_cy + fy * crown_ry

    # 1) Back & main boughs painted from leafy pillows BEFORE the trunk so branches emerge naturally
    for part, occl_s, body_d in (("back", 1, 0), ("lobes", 2, 0)):
        for (fx, fy, rxf, ryf, body) in layout[part]:
            if skip_prob and rng.random() < skip_prob:
                continue
            x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
            pz = max(-1.0, min(1.0, fy))
            rx = rxf * crown_rx * rng.uniform(0.96, 1.06) * (1.0 + 0.10 * pz)
            ry = ryf * crown_ry * rng.uniform(0.96, 1.06) * (1.0 + 0.04 * pz)
            sp = leafy_bough_pillow(cv, x, y, rx, ry, ramp, rng, body=max(0, min(3, body + body_d)),
                                    leaf_scale=leaf_scale, shape=lshape,
                                    density=0.95 + 0.12 * detail, occl_steps=occl_s, rim_leaves=True)
            spots.append(sp)

    canopy_back_mask = cv.op.copy()

    # 2) Sculpted flared root base + tapered S-curved trunk + organic tucked boughs
    foot = max(2.6, r_base * trunk_scale * k)
    flare_h = max(4.5, foot * rng.uniform(1.85, 2.25))
    sculpted_root_base(cv, base_x, base_y, foot, flare_h, bark, rng, roots=4 if foot > 4.0 else 2)
    tpts = trunk_curve(base_x, base_y, w, H, top, foot, r_top * trunk_scale * k, lean=lean, bend=bend)
    cv.paint_tube(tpts, bark, steps=12, plates=plates, cracks=cracks, ridge=True, rng=rng, lenticels=lenticels)
    if not no_limbs:
        xt, yt, _ = tpts[-1]
        _integrated_limbs(cv, xt, yt, w * limb_scale, H, k, bark, rng,
                          spread=1.0, r0=max(3.0, 4.0 * max(0.8, trunk_scale)))
    if moss is not None:
        for side in (-1, 1):
            moss_patch(cv, rng, base_x + side * w * 0.07, base_y - w * 0.042, w * 0.07, max(2.6, w * 0.028), moss, body=2)

    # 3) Front skirt & brow leaf pillows OVERLAPPING the upper fork so trunk sits inside the crown
    before_front = cv.op.copy()
    for (fx, fy, rxf, ryf, body) in layout.get("skirt", []):
        if skip_prob and rng.random() < skip_prob:
            continue
        x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
        rx = rxf * crown_rx * rng.uniform(0.95, 1.06)
        ry = ryf * crown_ry * rng.uniform(0.95, 1.06)
        sp = leafy_bough_pillow(cv, x, y, rx, ry, ramp, rng, body=max(1, min(3, body)),
                                leaf_scale=leaf_scale * 1.04, shape=lshape,
                                density=1.05, occl_steps=2, rim_leaves=True, droop_bias=0.18)
        spots.append(sp)

    front_added = cv.op & ~before_front
    cast_canopy_shadow(cv, front_added | canopy_back_mask, bark, depth=9)

    if brows:
        for (fx, fy, rxf, ryf, body) in layout.get("brows", []):
            x, y = P(fx + rng.uniform(-0.02, 0.02), fy + rng.uniform(-0.02, 0.02))
            rx = rxf * crown_rx * rng.uniform(0.95, 1.06)
            ry = ryf * crown_ry * rng.uniform(0.95, 1.06)
            sp = leafy_bough_pillow(cv, x, y, rx, ry, ramp, rng, body=min(3, max(2, body - 1)),
                                    leaf_scale=leaf_scale * 1.02, shape=lshape,
                                    density=1.0, occl_steps=1, rim_leaves=True)
            spots.append(sp)

    # 4) Sunlit top-left hero leaf rosettes crowning the upper boughs
    crown_highlight_sprigs(cv, rng, spots, ramp, count=max(6, int(w / 14)), leaf_scale=leaf_scale * 1.05, shape=lshape)

    # 5) Optional snow / blossoms / berries
    if snow is not None:
        snow_caps(cv, rng, spots, snow, coverage=0.68)
    if accent is not None and accent_count > 0:
        if accent_mode == "blossoms":
            stamp_blossoms(cv, rng, spots, accent, accent_count)
        elif accent_mode == "berries":
            stamp_berries(cv, rng, spots, accent, accent_count)
    return spots


def broadleaf(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, shape: str = "oak",
              crown_w: float = 0.88, crown_h: float = 0.76, top: float = 0.50, r_base: float | None = None, r_top: float | None = None,
              k: float = 1.0, lean: float = 0.0, bend: float = 1.0, lenticels: int = 0, accent: RGB | None = None,
              accent_mode: str | None = None, accent_count: int = 0, snow: FoliageRamp | None = None,
              moss: FoliageRamp | None = None, skip_prob: float = 0.0, root_scale: float = 1.0, root_spread: float = 1.0,
              root_thick: float = 1.0, trunk_scale: float = 1.0, limb_scale: float = 1.0, plates: int = 24,
              cracks: int = 2, no_limbs: bool = False, crown_shift_x: float = 0.0, crown_shift_y: float = 0.0,
              top_extra: int = 9, margin: int = 18, twin: bool = False, brows: bool = True,
              layout_override: dict | None = None, shadow_ry: float | None = None, blossom_center: RGB = ACCENTS["yellow_petal"],
              leaves: int | None = None, front_root_n: int = 2, grass_n: int = 6, grass_h: float = 6.2, grass_ramp: FoliageRamp | None = None,
              fallen: int = 0, pebbles: int = 0, leaf_len: float = 4.2, leaf_w: float = 1.15, knuckles: bool = False,
              grass: FoliageRamp | None = None, detail: float = 1.0) -> tuple:
    h = int(round(h * 0.86))
    margin = _hero_margin(w, h, margin)
    cv = Canvas(w, h, 0, margin=margin, bottom=9, top_extra=top_extra + 2, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    top_y = base - H
    layout = layout_override if layout_override is not None else _transform_layout(shape)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    if grass is not None and grass_ramp is None:
        grass_ramp = grass
    wsc = w / 100.0
    k = k * wsc
    if r_base is None:
        r_base = 8.4
    if r_top is None:
        r_top = 3.0
    lf_scale = max(0.72, min(1.22, 0.72 + 0.34 * wsc))
    grass_h = grass_h * (0.58 + 0.42 * wsc)
    grass_n = max(2, int(round(grass_n * (0.65 + 0.35 * wsc))))

    if not twin:
        crx = 0.5 * crown_w * w
        cry = 0.5 * crown_h * H
        ccx = cx + lean * crown_w * w * 0.30 + crown_shift_x
        ccy = top_y + 2.0 + cry + crown_shift_y + 0.025 * H
        _paint_broadleaf(cv, rng, w=w, H=H, base_x=cx, base_y=base, crown_cx=ccx, crown_cy=ccy, crown_rx=crx, crown_ry=cry,
                         ramp=ramp, bark=bark, layout=layout, k=k, shape=shape, top=top, r_base=r_base, r_top=r_top,
                         lean=lean, bend=bend, plates=plates, cracks=cracks, lenticels=lenticels, moss=moss, snow=snow,
                         accent=accent, accent_mode=accent_mode, accent_count=accent_count, skip_prob=skip_prob,
                         root_scale=root_scale, trunk_scale=trunk_scale, limb_scale=limb_scale, no_limbs=no_limbs,
                         brows=brows, leaf_scale=lf_scale, detail=detail)
    else:
        crx = 0.36 * crown_w * w
        cry = 0.40 * crown_h * H
        for phase, side in ((0, -1), (1, 1)):
            bx = cx + side * 0.055 * w
            ccx = cx + side * (0.165 * w)
            ccy = top_y + cry + (0.05 * H if phase == 0 else 0.10 * H)
            _paint_broadleaf(cv, rng, w=w, H=H, base_x=bx, base_y=base, crown_cx=ccx, crown_cy=ccy, crown_rx=crx, crown_ry=cry,
                             ramp=ramp, bark=bark, layout=_transform_layout(shape), k=k * 0.82, shape=shape, top=0.46,
                             r_base=r_base, r_top=r_top * 0.9, lean=side * 0.17, bend=0.5, plates=max(10, plates - 8),
                             cracks=1, lenticels=lenticels, moss=moss if phase else None, snow=snow,
                             accent=accent if phase == 1 else None, accent_mode=accent_mode,
                             accent_count=accent_count if phase == 1 else 0, skip_prob=skip_prob,
                             root_scale=0.62 * root_scale, trunk_scale=0.72 * trunk_scale, limb_scale=0.72,
                             no_limbs=True, brows=brows, leaf_scale=lf_scale * 0.90, detail=detail)
    dress_base(cv, rng, cx, base, w, ramp, grass=grass_ramp, n=grass_n, height=grass_h,
               half_w=0.30 * w if twin else 0.28 * w, fallen=fallen, pebbles=pebbles)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# CONIFERS (spruce / fir / larch / cypress): bold sculpted drooping needle tiers
# ---------------------------------------------------------------------------
def conifer(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, style: str = "spruce",
            snow: FoliageRamp | None = None, trunks: int = 1, tiers: int | None = None, moss: FoliageRamp | None = None,
            slender: float = 1.0, gap: float = 0.0, k: float = 1.0, base_vis: float = 0.16, crown_top_pad: float = 0.03,
            shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.87))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 16), bottom=9, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry

    def one_tree(bx: float, top_extra_shift: float, scale: float, body_delta: int) -> None:
        rr = random.Random(rng.randint(0, 10**9))
        crown_bottom = base - base_vis * H - top_extra_shift
        top_f = {"fir": 0.936, "larch": 0.946, "cypress": 0.958}.get(style, 0.962)
        crown_top = base - H * (top_f - crown_top_pad) - top_extra_shift + 2
        n = tiers if tiers is not None else max(5, min(9, int((crown_bottom - crown_top) / (15.0 * max(0.75, k2 * scale)))))
        spacing = (crown_bottom - crown_top) / max(1, n - 1)
        foot = max(3.0, 4.8 * k2 * scale)
        sculpted_root_base(cv, bx, base, foot, max(4.2, foot * 1.9), bark, rr, roots=2)
        tpts = [
            (bx, base + 0.4, foot),
            (bx + 0.3, base - 0.06 * H, 3.2 * k2 * scale),
            (bx - 0.3, base - 0.22 * H, 2.4 * k2 * scale),
            (bx + 0.2, base - 0.50 * H, 1.6 * k2 * scale),
            (bx, base - 0.90 * H, 0.8),
        ]
        cv.paint_tube(tpts, bark, steps=10, plates=4, cracks=1, ridge=True, rng=rr)
        lead = rr.uniform(-0.025, 0.025) * w
        tier_spots: list[tuple[float, float, float, float, int]] = []
        nsc = max(0.68, min(1.20, 0.72 + 0.30 * k2 * scale))
        for i in range(n):
            f = i / max(1, n - 1)
            y = crown_bottom - f * (crown_bottom - crown_top)
            if style == "fir":
                prof, slim = (1.0 - f ** 2.0) * 0.90 + 0.10, 1.05
            elif style == "larch":
                prof, slim = (1.0 - f ** 1.38) * 0.92 + 0.08, 0.90
            elif style == "cypress":
                prof, slim = (1.0 - f ** 1.15) * 0.94 + 0.06, 0.84
            else:
                prof, slim = (1.0 - f ** 1.48) * 0.92 + 0.08, 1.00
            half = max(5.8, 0.50 * w * scale * prof * slender * slim * rr.uniform(0.93, 1.06))
            xc = bx + lead * (1.0 - f) + rr.uniform(-0.015, 0.015) * w
            tier_h = max(7.0, spacing * rr.uniform(0.88, 1.04))
            body = 2 if f > 0.32 + body_delta * 0.12 else 1
            sp = conifer_tier_skirt(cv, xc, y, half, tier_h, ramp, rr, body=body, style=style, scale=nsc)
            tier_spots.append(sp)
        # crisp radiating needle apex at the top
        ax, ay = bx + lead * 0.2, crown_top + 1.0
        needle_wedge(cv, ax, ay + 1.5, -math.pi * 0.5, max(7.0, 9.5 * nsc), 1.35, ramp, 3, rr, n=5, width=1.6 * nsc, occl=1)
        needle_wedge(cv, ax, ay + 4.5, math.pi * 0.5, max(6.5, 8.2 * nsc), 1.55, ramp, 2, rr, n=5, width=1.55 * nsc, occl=1)
        if snow is not None:
            snow_caps(cv, rr, [s_ for s_ in tier_spots if s_[4] >= 2], snow, coverage=0.68, y_frac=0.58)
        if moss is not None:
            moss_patch(cv, rr, bx, base - 0.02 * H, w * 0.06 * scale, max(2.6, w * 0.022), moss, body=2)
        dress_base(cv, rr, bx, base, w * scale, ramp, grass=moss or ramp, n=4,
                   height=max(4.2, 5.6 * scale), half_w=0.24 * w * scale, tones=2)

    if trunks == 1:
        one_tree(cx, 0.0, 1.0, 0)
    else:
        one_tree(cx - w * 0.16, 0.10 * H, 0.74, -1)
        one_tree(cx + w * 0.14, 0.0, 0.86, 0)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# SCOTS PINE / PAD PINE
# ---------------------------------------------------------------------------
def pad_pine(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, snow: FoliageRamp | None = None,
             pads: Sequence[tuple[float, float, float, float, int]] | None = None, lean: float = 0.0,
             crown_top: float = 0.97, crown_bottom: float = 0.44, crown_w: float = 0.92, k: float = 1.0,
             visible_limbs: int = 4, top_extra: int = 9, bark_plates: int = 14, wind: float = 0.0,
             shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.92))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 18), bottom=9, top_extra=top_extra + 1, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    top_px = base - H * min(0.95, crown_top) + 4
    bot_px = base - H * min(crown_bottom, 0.36)
    ccy = 0.5 * (top_px + bot_px)
    cry = 0.5 * (bot_px - top_px)
    crx = 0.5 * crown_w * w * 1.02
    ccx = cx + wind * 0.06 * w

    if pads is None:
        pads = [
            (-0.54, 0.28, 0.38, 0.32, 2), (0.50, 0.42, 0.36, 0.30, 2), (0.05, 0.68, 0.36, 0.30, 3),
            (-0.68, -0.30, 0.36, 0.32, 2), (0.62, -0.18, 0.34, 0.30, 1), (-0.16, -0.02, 0.34, 0.28, 2),
            (0.26, -0.60, 0.32, 0.28, 1),
        ]
    foot = max(3.0, 5.2 * k2)
    sculpted_root_base(cv, cx, base, foot, max(4.2, foot * 1.85), bark, rng, roots=2)
    tp = [
        (cx, base + 0.4, foot),
        (cx + 0.04 * w, base - 0.16 * H, foot * 0.80),
        (cx + (0.20 + wind * 0.18) * w * 0.5, base - 0.38 * H, foot * 0.64),
        (cx + (0.04 + wind * 0.25) * w, base - 0.62 * H, foot * 0.48),
        (cx + wind * 0.30 * w, base - 0.82 * H, foot * 0.30),
    ]
    cv.paint_tube(tp, bark, steps=12, plates=bark_plates, cracks=2, ridge=True, rng=rng)

    # paint visible limbs reaching into outer pads BEFORE the pads sit on top
    resolved = []
    for (fx, fy, rxf, ryf, body) in pads:
        x = ccx + (fx + rng.uniform(-0.02, 0.02)) * crx
        y = ccy - (fy + rng.uniform(-0.02, 0.02)) * cry
        rx = rxf * crx * rng.uniform(0.95, 1.06)
        ry = ryf * cry * rng.uniform(0.95, 1.06)
        resolved.append((x, y, rx, ry, body))
    for (x, y, rx, ry, _) in sorted(resolved, key=lambda q: -abs(q[0] - cx))[:visible_limbs]:
        ty = min(base - 0.30 * H, y + ry * 1.25)
        tx = cx + wind * 0.14 * w
        cv.paint_tube([(tx, ty, max(2.2, foot * 0.40)), ((tx + x) * 0.5, (ty + y) * 0.5 - 3, max(1.6, foot * 0.28)),
                       (x, y + ry * 0.15, 1.2)], bark, steps=9, plates=2, cracks=0, ridge=False, rng=rng)

    lf_scale = max(0.75, min(1.18, 0.72 + 0.30 * k2))
    spots = []
    for (x, y, rx, ry, body) in sorted(resolved, key=lambda q: (q[4], -q[1])):
        sp = leafy_bough_pillow(cv, x, y, rx, ry, ramp, rng, body=max(1, min(3, body)),
                                leaf_scale=lf_scale, shape="needle", density=1.08, occl_steps=2, rim_leaves=True)
        spots.append(sp)
    crown_highlight_sprigs(cv, rng, spots, ramp, count=8, leaf_scale=lf_scale, shape="needle")
    if snow is not None:
        snow_caps(cv, rng, spots, snow, coverage=0.76)
    dress_base(cv, rng, cx, base, w, ramp, n=4, height=5.0, half_w=0.22 * w, fallen=1, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# WIND-SWEPT EVERGREEN
# ---------------------------------------------------------------------------
def wind_tree(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, wind_dir: int = 1,
              snow: FoliageRamp | None = None, accent: RGB | None = None, accent_count: int = 0,
              crown_frac: float = 0.72, k: float = 1.0, pad_style: str = "round", low: bool = False,
              trunk_r: float = 5.6, tiers: int = 3, trunk_h: float = 0.52, shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.94))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 18), bottom=9, top_extra=9, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    wd = wind_dir
    top_y = base - trunk_h * H
    top_x = cx + wd * 0.14 * w
    foot = max(2.8, trunk_r * k2 * 1.02)
    sculpted_root_base(cv, cx, base, foot, max(3.6, foot * 1.8), bark, rng, roots=2)
    trunk = [
        (cx, base + 0.4, foot),
        (cx - wd * 0.015 * w, base - 0.10 * H, trunk_r * 0.84 * k2),
        (cx + wd * 0.03 * w, base - 0.28 * H, trunk_r * 0.68 * k2),
        (top_x, top_y, trunk_r * 0.42 * k2),
    ]
    cv.paint_tube(trunk, bark, steps=12, plates=max(8, int(10 * k2)), cracks=1, ridge=True, rng=rng)
    crx = 0.52 * crown_frac * w
    cry = 0.5 * crown_frac * H
    ccy = top_y - cry * 0.62
    ccx = cx + wd * 0.05 * w

    items = [
        (0.62, 0.42, 0.42, 0.36, 1), (0.20, 0.56, 0.40, 0.38, 1), (-0.36, 0.42, 0.32, 0.36, 1),
        (0.78, -0.02, 0.40, 0.36, 2), (0.26, -0.22, 0.42, 0.42, 2), (-0.18, -0.34, 0.34, 0.40, 2),
        (-0.46, 0.02, 0.34, 0.38, 2), (0.52, 0.22, 0.34, 0.34, 2),
    ]
    if tiers >= 4:
        items += [(0.86, 0.28, 0.34, 0.30, 1), (-0.60, -0.22, 0.28, 0.30, 3 if wd > 0 else 2)]
    lf_scale = max(0.72, min(1.14, 0.70 + 0.30 * k2))
    spots = []
    for (fx, fy, rxf, ryf, body) in items[: 5 + tiers * 2]:
        x = ccx + (fx * wd + rng.uniform(-0.03, 0.03)) * crx
        y = ccy + (fy + rng.uniform(-0.03, 0.03)) * cry
        rx = rxf * crx * rng.uniform(0.92, 1.08)
        ry = ryf * cry * rng.uniform(0.92, 1.08)
        sp = leafy_bough_pillow(cv, x, y, rx, ry, ramp, rng, body=max(1, min(3, body)),
                                leaf_scale=lf_scale, shape="almond", density=1.02, occl_steps=2, rim_leaves=True)
        spots.append(sp)
    crown_highlight_sprigs(cv, rng, spots, ramp, count=7, leaf_scale=lf_scale)
    if snow is not None:
        snow_caps(cv, rng, spots, snow, coverage=0.76)
    if accent is not None:
        stamp_blossoms(cv, rng, spots, accent, accent_count, rmin=2.0, rmax=3.0)
    dress_base(cv, rng, cx, base, w, ramp, n=4, height=max(4.6, 5.4 * min(1.2, k2 + 0.25)), half_w=0.24 * w, fallen=1, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# WILLOW: stout leaning trunk, leafy crown + real cascading willow leaf vines
# ---------------------------------------------------------------------------
def willow(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, moss: FoliageRamp | None = None,
           strands: int = 14, k: float = 1.0, lean: float = 0.0, shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.92))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    crx = 0.44 * w
    cry = 0.27 * H
    ccx = cx + lean * 0.14 * w
    ccy = base - 0.67 * H
    lf_scale = max(0.76, min(1.18, 0.72 + 0.30 * k2))

    # 1) Back curtain of shaded drooping willow vines
    for i in range(max(5, strands // 2)):
        fx = -0.84 + 1.68 * (i + rng.uniform(0.15, 0.85)) / max(1, strands // 2)
        x0 = ccx + fx * crx
        y0 = ccy + rng.uniform(-0.1, 0.35) * cry
        ln = H * rng.uniform(0.28, 0.46)
        ln = min(ln, (base - 0.08 * H) - y0)
        willow_leaf_strand(cv, x0, y0, max(16.0, ln), sway=rng.uniform(2.0, 4.0),
                           ramp=ramp, tone=1, rng=rng, phase=rng.uniform(0, TAU), drift=fx * 0.5, width=1.65)

    # 2) Stout smooth leaning trunk (NO pinched waist!)
    foot = max(4.2, 8.2 * k2)
    sculpted_root_base(cv, cx, base, foot, max(4.8, foot * 1.9), bark, rng, roots=4)
    tp = [
        (cx, base + 0.4, foot),
        (cx + lean * 6.0 * k2, base - 0.16 * H, foot * 0.78),
        (cx + lean * 14.0 * k2, base - 0.34 * H, foot * 0.62),
        (cx + lean * 22.0 * k2, base - 0.49 * H, foot * 0.48),
    ]
    cv.paint_tube(tp, bark, steps=12, plates=14, cracks=2, ridge=True, rng=rng)
    xt, yt, rt = tp[-1]
    _integrated_limbs(cv, xt, yt, w * 0.9, H, k2, bark, rng, spread=1.05, r0=max(3.0, rt * 0.85))

    # 3) Lush leafy dome crown built from narrow-leaf pillows
    crown_items = [
        (-0.66, 0.28, 0.40, 0.42, 2), (0.64, 0.26, 0.38, 0.40, 1), (-0.30, 0.42, 0.36, 0.40, 2),
        (0.32, 0.44, 0.34, 0.38, 1), (-0.78, -0.10, 0.34, 0.40, 2), (0.76, -0.14, 0.32, 0.38, 1),
        (-0.32, -0.36, 0.40, 0.42, 3), (0.24, -0.44, 0.36, 0.38, 3), (0.02, 0.04, 0.42, 0.46, 2),
    ]
    before_crown = cv.op.copy()
    spots = []
    for (fx, fy, rxf, ryf, body) in crown_items:
        x = ccx + (fx + rng.uniform(-0.03, 0.03)) * crx
        y = ccy + (fy + rng.uniform(-0.03, 0.03)) * cry
        sp = leafy_bough_pillow(cv, x, y, rxf * crx, ryf * cry, ramp, rng, body=max(1, min(3, body)),
                                leaf_scale=lf_scale, shape="narrow", density=1.05, occl_steps=2,
                                rim_leaves=True, droop_bias=0.65)
        spots.append(sp)
    cast_canopy_shadow(cv, cv.op & ~before_crown, bark, depth=10)

    # 4) Front sunlit cascading curtains of visible narrow willow leaves
    front_n = max(6, strands - strands // 2)
    for i in range(front_n):
        fx = -0.90 + 1.80 * (i + rng.uniform(0.15, 0.85)) / max(1, front_n)
        # keep a small window near center so the trunk reads clearly
        if abs(fx) < 0.16 and rng.random() < 0.65:
            continue
        x0 = ccx + fx * crx
        y0 = ccy + rng.uniform(0.05, 0.42) * cry
        centre = 1.0 - abs(fx) * 0.55
        ln = H * (0.22 + 0.24 * centre) * rng.uniform(0.84, 1.12)
        ln = min(ln, (base - 0.08 * H) - y0)
        t = 3 if fx < 0.05 else 2
        willow_leaf_strand(cv, x0, y0, max(14.0, ln), sway=rng.uniform(2.2, 4.4),
                           ramp=ramp, tone=t, rng=rng, phase=rng.uniform(0, TAU), drift=fx * 0.65, width=1.85)
    crown_highlight_sprigs(cv, rng, spots, ramp, count=8, leaf_scale=lf_scale, shape="narrow")
    dress_base(cv, rng, cx, base, w, ramp, grass=moss or ramp, n=5, height=5.8, half_w=0.26 * w, fallen=2, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# ACACIA: smooth sweeping forks under crisp flat terraced leafy umbrella pads
# ---------------------------------------------------------------------------
def acacia(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, twin_tier: bool = False,
           k: float = 1.0, tiers: int = 2, canopy_w: float = 0.96, shadow_ry: float | None = None, trunk_h: float = 0.30) -> tuple:
    h = int(round(h * 0.95))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    crx = 0.5 * canopy_w * w
    lean = rng.uniform(-0.35, 0.35)

    foot = max(4.2, 8.2 * k2)
    sculpted_root_base(cv, cx, base, foot, max(4.8, foot * 1.9), bark, rng, roots=4)
    top_y = base - trunk_h * H
    tp = [
        (cx, base + 0.4, foot),
        (cx + lean * 2.5, base - 0.10 * H, foot * 0.78),
        (cx + lean * 5.0, base - 0.21 * H, foot * 0.62),
        (cx + lean * 7.0, top_y, foot * 0.48),
    ]
    cv.paint_tube(tp, bark, steps=12, plates=14, cracks=2, ridge=True, rng=rng)
    xt, yt, rt = tp[-1]
    limb_targets = [
        (cx - 0.36 * w, base - 0.44 * H, rt * 0.74),
        (cx + 0.35 * w, base - 0.45 * H, rt * 0.72),
        (cx + 0.02 * w, base - 0.54 * H, rt * 0.68),
        (cx - 0.14 * w, base - 0.52 * H, rt * 0.58),
    ]
    for lx, ly, lr in limb_targets:
        cv.paint_tube([(xt, yt + 2.0, lr), ((xt + lx) * 0.5, (yt + ly) * 0.5 + 4, lr * 0.72),
                       (lx, ly, max(1.2, lr * 0.30))], bark, steps=10, plates=3, cracks=0, ridge=True, rng=rng)

    # flat distinct terraced umbrella pads with airy limb gaps underneath
    pad_rows = [
        (base - 0.39 * H, [-0.72, -0.26, 0.24, 0.70], 0.26, 0.068, 2),
        (base - 0.52 * H, [-0.46, 0.04, 0.52], 0.25, 0.064, 2),
        (base - 0.64 * H, [-0.20, 0.26], 0.23, 0.060, 3),
        (base - 0.73 * H, [-0.02], 0.20, 0.052, 3),
    ]
    if twin_tier:
        pad_rows += [(base - 0.60 * H, [-0.66, -0.30], 0.21, 0.056, 3),
                     (base - 0.48 * H, [0.54, 0.86], 0.21, 0.056, 2)]
    lf_scale = max(0.70, min(1.04, 0.64 + 0.24 * k2))
    before_pads = cv.op.copy()
    spots = []
    for (yy, fxs, rxf, ryf, base_b) in pad_rows:
        for fx in fxs:
            x = cx + fx * crx * rng.uniform(0.96, 1.04)
            y = yy + rng.uniform(-0.014, 0.014) * H
            rx = rxf * crx * rng.uniform(0.94, 1.06)
            ry = ryf * H * rng.uniform(0.94, 1.06)
            b = base_b if fx < 0.20 else max(1, base_b - 1)
            sp = leafy_bough_pillow(cv, x, y, rx, ry, ramp, rng, body=b,
                                    leaf_scale=lf_scale, shape="narrow", density=1.06, occl_steps=2, rim_leaves=True)
            spots.append(sp)
    cast_canopy_shadow(cv, cv.op & ~before_pads, bark, depth=7)
    crown_highlight_sprigs(cv, rng, spots, ramp, count=8, leaf_scale=lf_scale, shape="narrow")
    dress_base(cv, rng, cx, base, w, ramp, n=4, height=5.0, half_w=0.22 * w, fallen=1, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# BAOBAB: massive bottle trunk + gnarled upper arms + crisp leafy pads
# ---------------------------------------------------------------------------
def baobab(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, k: float = 1.0,
           sparse: float = 1.0, shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.94))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    foot = max(6.0, 0.11 * w)
    sculpted_root_base(cv, cx, base, foot, max(5.5, foot * 1.4), bark, rng, roots=4)
    tp = [
        (cx, base + 0.4, foot),
        (cx - 0.01 * w, base - 0.14 * H, foot * 1.24),
        (cx + 0.01 * w, base - 0.30 * H, foot * 1.05),
        (cx, base - 0.45 * H, foot * 0.68),
        (cx - 0.006 * w, base - 0.56 * H, foot * 0.50),
    ]
    cv.paint_tube(tp, bark, steps=14, plates=18, cracks=3, ridge=True, rng=rng)
    xt, yt, rt = tp[-1]
    for dx, dy, lr in ((-0.26, 0.18, rt * 0.62), (0.28, 0.19, rt * 0.64), (0.04, 0.25, rt * 0.52), (-0.12, 0.23, rt * 0.46)):
        cv.paint_tube([(xt, yt + 2.0, lr), (xt + dx * w * 0.55, yt - dy * H * 0.55, lr * 0.65),
                       (xt + dx * w, yt - dy * H, max(1.2, lr * 0.28))], bark, steps=9, plates=3, cracks=0, ridge=True, rng=rng)
    pads = [
        (-0.28, 0.72, 0.22, 0.09, 2), (0.12, 0.79, 0.24, 0.095, 2), (0.34, 0.71, 0.19, 0.085, 1),
        (-0.04, 0.66, 0.18, 0.08, 1), (0.02, 0.87, 0.15, 0.068, 3),
    ]
    lf_scale = max(0.74, min(1.12, 0.70 + 0.26 * k2))
    spots = []
    for (fx, fy, rxf, ryf, body) in pads:
        x = cx + (fx + rng.uniform(-0.02, 0.02)) * w
        y = base - (fy + rng.uniform(-0.015, 0.015)) * H
        sp = leafy_bough_pillow(cv, x, y, rxf * w, ryf * H, ramp, rng, body=body,
                                leaf_scale=lf_scale, shape="almond", density=1.08, occl_steps=2, rim_leaves=True)
        spots.append(sp)
    crown_highlight_sprigs(cv, rng, spots, ramp, count=7, leaf_scale=lf_scale)
    dress_base(cv, rng, cx, base, w, ramp, n=4, height=5.0, half_w=0.22 * w, fallen=2, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# PALM: curved ringed trunk + bold radiating fronds with crisp separated leaflets
# ---------------------------------------------------------------------------
def palm(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, lean_dir: int = 1,
         fronds: int = 8, fruit: RGB | None = None, twin: bool = False, fan: bool = False,
         trunk_frac: float = 0.60, frond_len: float = 0.50, k: float = 1.0, droop: float = 0.46,
         shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.93))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=12, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry

    def one_palm(b0: float, lean_px: float, crown_y: float, scale: float, bd: int) -> None:
        rr = random.Random(rng.randint(0, 10**9))
        foot = max(3.6, 7.6 * k2 * scale)
        sculpted_root_base(cv, b0, base, foot * 0.85, max(3.5, foot * 1.25), bark, rr, roots=2)
        top_x = b0 + lean_px
        tpts = [
            (b0, base + 0.4, foot),
            (b0 + lean_px * 0.14, base - (base - crown_y) * 0.30, foot * 0.80),
            (b0 + lean_px * 0.48, base - (base - crown_y) * 0.66, foot * 0.66),
            (top_x, crown_y, foot * 0.56),
        ]
        cv.paint_tube(tpts, bark, steps=12, plates=0, cracks=0, ridge=True, ring_period=max(4.0, 5.2 * scale), rng=rr)

        if fan:
            n_fan = 6
            hubs = []
            for i in range(n_fan):
                ang = -math.pi / 2 + (i / n_fan) * TAU + rr.uniform(-0.10, 0.10)
                side_f = math.cos(ang)
                front = math.sin(ang)
                pet = (0.12 + 0.05 * (0.5 + 0.5 * front)) * min(w * 0.9, H * 1.05) * scale
                hubs.append((front, ang, top_x + math.cos(ang) * pet, crown_y - 1.0 + math.sin(ang) * pet * 0.80))
            hubs.sort(key=lambda hh: hh[0])
            for front, ang, hx, hy in hubs:
                _fan_blade(cv, rr, (hx, hy), ang, 0.34 * w * scale, ramp, max(1, min(3, (1 if front < -0.3 else 2) + bd)), n=9)
        else:
            n_f = max(6, fronds)
            specs = []
            for i in range(n_f):
                ang = i * TAU / n_f + rr.uniform(-0.18, 0.18) + (0.25 if lean_dir > 0 else -0.25)
                front = math.sin(ang)
                fscale = 0.82 if front < -0.35 else (1.06 if front > 0.25 else 0.98)
                ln = frond_len * w * scale * fscale * rr.uniform(0.92, 1.08)
                specs.append((front, ang, ln, rr.uniform(0.86, 1.14)))
            specs.sort(key=lambda sp: sp[0])
            for front, ang, ln, dr in specs:
                body = max(1, min(3, (1 if front < -0.25 else 2) + bd))
                palm_leaflet_frond(cv, rr, (top_x, crown_y - 1.5), ang, ln, 0.130 * w * scale + 4.5,
                                   ramp, body, droop=droop * (1.20 - 0.28 * front) * dr, density=1.02)
        if fruit is not None and not fan:
            for j in range(4 if fruit == ACCENTS["coconut"] else 5):
                fx = top_x + (-1 if j % 2 else 1) * rr.uniform(2.5, 5.8) * scale
                fy = crown_y + rr.uniform(2.0, 5.2) * scale + (0 if j < 2 else 4.0)
                _stamp_fruit(cv, rr, fx, fy, rr.uniform(3.0, 4.0) * scale, fruit)
        dress_base(cv, rr, b0, base, w * scale, ramp, n=3, height=4.8 * scale + 0.8, half_w=0.20 * w * scale, tones=2, flanks=True)

    if not twin:
        one_palm(cx - lean_dir * 0.10 * w, lean_dir * 0.11 * w, base - trunk_frac * H, 1.0, 0)
    else:
        one_palm(cx - 0.08 * w, -0.165 * w, base - 0.50 * H, 0.82, -1)
        one_palm(cx + 0.02 * w, 0.165 * w, base - 0.66 * H, 0.92, 0)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# BANANA: ringed pseudostem + clean split paddle leaves (no tip whisker bug!)
# ---------------------------------------------------------------------------
def _clean_paddle_leaf(cv: Canvas, rng: random.Random, x0: float, y0: float, ang: float, length: float,
                       width: float, ramp: FoliageRamp, body: int, *, droop: float = 0.35, tears: int = 2) -> None:
    tones = ramp.tones
    ca, sa = math.cos(ang), math.sin(ang)

    def spine(s: float) -> tuple[float, float]:
        x = x0 + ca * length * s
        y = y0 + sa * length * s - math.sin(s * math.pi * 0.72) * 0.12 * length + (s ** 2.0) * droop * length
        return x, y

    n_s = 28
    pts = np.array([spine(i / n_s) for i in range(n_s + 1)], dtype=np.float32)
    tear_s = sorted(rng.uniform(0.32, 0.78) for _ in range(tears))
    pad = width + 5.0
    xa = max(0, int(pts[:, 0].min() - pad)); xb = min(cv.W, int(pts[:, 0].max() + pad + 1))
    ya = max(0, int(pts[:, 1].min() - pad)); yb = min(cv.H, int(pts[:, 1].max() + pad + 1))
    if xa >= xb or ya >= yb:
        return
    X = cv.X[ya:yb, xa:xb]; Y = cv.Y[ya:yb, xa:xb]
    best_d2 = np.full(X.shape, 1e12, np.float32)
    best_s = np.zeros(X.shape, np.float32)
    best_lat = np.zeros(X.shape, np.float32)
    for k in range(n_s):
        ax, ay = pts[k]; bx, by = pts[k + 1]
        dx, dy = bx - ax, by - ay
        L2 = max(1e-6, dx * dx + dy * dy)
        t = ((X - ax) * dx + (Y - ay) * dy) / L2
        tc = np.clip(t, 0.0, 1.0)
        qx = ax + tc * dx; qy = ay + tc * dy
        d2 = (X - qx) ** 2 + (Y - qy) ** 2
        sel = (d2 < best_d2) & (t >= -0.05) & (t <= 1.05)
        if sel.any():
            L = math.sqrt(L2)
            nx, ny = -dy / L, dx / L
            if ny < 0:
                nx, ny = -nx, -ny
            best_d2[sel] = d2[sel]
            best_s[sel] = (k + tc[sel]) / n_s
            best_lat[sel] = (X[sel] - qx[sel]) * nx + (Y[sel] - qy[sel]) * ny
    # strict bounds along spine + 1-pass hole close (zero whiskers, zero pinholes!)
    s = best_s
    valid = best_d2 < 1e10
    prof = np.sin(math.pi * np.clip(s, 0.0, 1.0) ** 0.72)
    hw = width * (0.18 + 0.88 * prof) * np.clip((1.0 - s) / 0.14, 0.0, 1.0) ** 0.72
    inside = valid & (s >= 0.0) & (s <= 0.995) & (np.abs(best_lat) <= hw) & (hw > 0.45)
    # close isolated 1 px convex-corner gaps between adjacent spine segments
    nbrs = (shift_mask(inside, 1, 0).astype(np.int8) + shift_mask(inside, -1, 0).astype(np.int8)
            + shift_mask(inside, 0, 1).astype(np.int8) + shift_mask(inside, 0, -1).astype(np.int8))
    inside |= (~inside) & (nbrs >= 3) & (s >= 0.02) & (s <= 0.96)
    for ts in tear_s:
        near = np.abs(s - ts) < 0.032
        depth = hw * np.clip(1.0 - np.abs(s - ts) / 0.032, 0.0, 1.0) * 0.68
        inside &= ~(near & (best_lat > (hw - depth)) & (best_lat > 0.6))
    if not inside.any():
        return
    tone = np.full(X.shape, body, np.int16)
    tone = np.where(best_lat > hw * 0.18, body - 1, tone)
    tone = np.where(best_lat > hw * 0.64, body - 2, tone)
    tone = np.where(best_lat < -hw * 0.45, body + 1, tone)
    rib = np.abs(best_lat) <= np.maximum(0.85, hw * 0.11)
    tone = np.where(rib, body + 1, tone)
    for vs in (0.28, 0.46, 0.64, 0.80):
        dv = np.abs(s - vs - np.abs(best_lat) / max(1.0, width) * 0.10)
        tone = np.where((dv < 0.012) & ~rib & (np.abs(best_lat) > hw * 0.20), tone - 1, tone)
    cols = np.array(tones, np.uint8)[np.clip(tone, 0, 4)]
    cv.rgb[ya:yb, xa:xb][inside] = cols[inside]
    cv.op[ya:yb, xa:xb] |= inside
    m = np.zeros((cv.H, cv.W), bool)
    m[ya:yb, xa:xb] = inside
    cv.occlude(m, depth=2, steps=1)


def banana(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, k: float = 1.0, leaves: int | None = None,
           fan: bool = False, trunk_h: float = 0.34, leaf_len: float = 0.60, shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.96))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=12, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    top_y = base - trunk_h * H
    sculpted_root_base(cv, cx, base, max(2.6, 0.072 * w), max(3.6, 0.060 * H),
                       BarkRamp(deep=ramp.deep, shadow=ramp.shadow, mid=ramp.mid, light=ramp.light, hi=ramp.hi), rng, roots=2)
    stem = [(cx, base + 0.3, 0.064 * w), (cx - 1.0, base - 0.12 * H, 0.052 * w),
            (cx + 1.0, base - 0.24 * H, 0.048 * w), (cx + 0.4, top_y, 0.050 * w)]
    cv.paint_tube(stem, ramp, steps=10, plates=0, cracks=0, ridge=False, ring_period=4.6, rng=rng, tone_floor=1, tone_cap=3)
    n = leaves if leaves is not None else 6
    specs = []
    for i in range(n):
        f = (i / max(1, n - 1)) * 2.0 - 1.0
        ang = -math.pi / 2 + f * 1.98 + rng.uniform(-0.06, 0.06)
        af = abs(f)
        frontness = math.sin(ang)
        length = leaf_len * w * (1.0 - 0.28 * max(0.0, af - 0.35) / 0.65) * rng.uniform(0.92, 1.08)
        width = 0.118 * w * rng.uniform(0.90, 1.06)
        specs.append((0 if af < 0.40 else 1, af, ang, length, width, frontness))
    specs.sort(key=lambda s_: (s_[0], s_[1]))
    for _, af, ang, length, width, frontness in specs:
        back = af < 0.40
        _clean_paddle_leaf(cv, rng, cx + 0.006 * w, top_y + 2.5, ang, length * (0.92 if back else 0.84),
                           width, ramp, 1 if back else 2, droop=0.22 + 0.30 * max(0.0, frontness), tears=rng.choice((1, 2, 2)))
    cv.paint_tube([(cx, top_y + 3.0, 2.4), (cx + 1.2, top_y - 0.07 * H, 1.6), (cx, top_y - 0.12 * H, 0.7)],
                  ramp, steps=8, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=2, tone_cap=4)
    dress_base(cv, rng, cx, base, w, ramp, n=3, height=4.8, half_w=0.18 * w, tones=2)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# JOSHUA: shaggy yucca trunk + sharp radiating dagger-leaf rosettes
# ---------------------------------------------------------------------------
joshua = v6t.joshua


# ---------------------------------------------------------------------------
# DEAD TREE: sculptural gnarled twisting branches (sharp tips, no grids!)
# ---------------------------------------------------------------------------
def _gnarled_branch(cv: Canvas, rng: random.Random, bark: BarkRamp, x: float, y: float,
                    ang: float, length: float, width: float, depth: int, segs: list) -> None:
    if length < 6.5 or width < 0.9 or depth < 0:
        return
    ca, sa = math.cos(ang), math.sin(ang)
    nx, ny = -sa, ca
    w1 = rng.uniform(-0.18, 0.18) * length
    w2 = rng.uniform(-0.16, 0.16) * length
    p0 = (x, y, max(0.8, width * 0.5))
    p1 = (x + ca * length * 0.36 + nx * w1, y + sa * length * 0.36 + ny * w1, max(0.7, width * 0.38))
    p2 = (x + ca * length * 0.72 + nx * w2, y + sa * length * 0.72 + ny * w2, max(0.6, width * 0.22))
    p3 = (x + ca * length, y + sa * length, 0.55)
    cv.paint_tube([p0, p1, p2, p3], bark, steps=8, plates=2 if width > 2.4 else 0, cracks=0, ridge=True, rng=rng)
    segs.append((p0[0], p0[1], p3[0], p3[1], width * 0.5))
    if depth > 0:
        for side in (-1, 1):
            if depth == 1 and rng.random() < 0.28:
                continue
            fork_t = 0.56 if side < 0 else 0.78
            fx = x + ca * length * fork_t + nx * (w1 * 0.5 + w2 * 0.5)
            fy = y + sa * length * fork_t + ny * (w1 * 0.5 + w2 * 0.5)
            _gnarled_branch(cv, rng, bark, fx, fy, ang + side * rng.uniform(0.45, 0.88),
                            length * rng.uniform(0.48, 0.66), width * 0.60, depth - 1, segs)


def dead_tree(rng: random.Random, w: int, h: int, bark: BarkRamp, *, style: str = "snag", snow: FoliageRamp | None = None,
              moss: FoliageRamp | None = None, lean: float = 0.0, branches: int = 4, k: float = 1.0,
              grass: FoliageRamp | None = None, width_use: float = 0.44, bare_ground: bool = False,
              shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.96))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 18), bottom=9, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    drift = style == "driftwood"
    r_b = 0.082 * w * (0.85 if drift else 1.0)
    r_t = 0.032 * w
    sculpted_root_base(cv, cx, base, r_b * 1.05, (0.085 if not drift else 0.055) * H, bark, rng, roots=4 if not drift else 2)
    tp = [
        (cx, base + 0.4, r_b),
        (cx - 0.025 * w + lean * 2.0, base - 0.14 * H, r_b * 0.82),
        (cx + 0.025 * w + lean * 5.0, base - 0.30 * H, r_b * 0.66),
        (cx - 0.015 * w + lean * 8.0, base - 0.46 * H, r_b * 0.50),
        (cx + lean * 11.0, base - 0.58 * H, r_t),
    ]
    cv.paint_tube(tp, bark, steps=12, plates=12 if not drift else 7, cracks=2, ridge=True, rng=rng)
    segs: list = []
    xt, yt, rt = tp[-1]
    limb_specs = [(0.34, -1, 2.15, 0.36, 0.48), (0.42, 1, 0.86, 0.36, 0.46),
                  (0.27, 1, 1.08, 0.30, 0.42), (0.49, -1, 1.98, 0.28, 0.40)][: max(2, branches)]
    if drift:
        limb_specs = [(0.40, -1, 2.38, 0.36, 0.48), (0.46, 1, 0.78, 0.36, 0.46)]
    for (hf, side, aoff, lf, rf) in limb_specs:
        y = base - hf * H
        x = cx + lean * hf * 18.0
        _gnarled_branch(cv, rng, bark, x, y, -math.pi / 2 + side * aoff, lf * w, max(2.2, r_b * rf * 1.9), 2, segs)
    # organic curved crown forks (never a flat broomstick!)
    for da, lf in ((-0.68, 0.30 * w), (0.64, 0.30 * w), (0.06, 0.24 * w)):
        if drift and abs(da) < 0.2:
            continue
        _gnarled_branch(cv, rng, bark, xt, yt + 1.0, -math.pi / 2 + da + rng.uniform(-0.1, 0.1), lf, max(2.0, rt * 2.0), 2, segs)
    if snow is not None and segs:
        for i, (x0, y0, x1, y1, r) in enumerate(segs):
            if abs(y1 - y0) < abs(x1 - x0) * 1.15 and r > 1.0 and i % 2 == 0:
                cv.paint_cloud(0.5 * (x0 + x1), 0.5 * (y0 + y1) - r * 0.7, max(2.8, abs(x1 - x0) * 0.34 + 1.6),
                               max(1.8, r * 0.75 + 0.8), snow, body=3, style="clump", rng=rng, occl=1, occl_steps=1, arcs=0, tips=0, bubbles=2)
    if moss is not None:
        moss_patch(cv, rng, cx - 0.05 * w, base - 0.035 * H, 0.07 * w, max(2.4, 0.022 * H), moss, body=2)
    if not bare_ground:
        dress_base(cv, rng, cx, base, w, moss or grass or FoliageRamp(deep=bark.deep, shadow=bark.shadow, mid=bark.mid, light=bark.light, hi=bark.hi),
                   n=4, height=4.8, half_w=0.22 * w, tones=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# MANGROVE: PROPER arched spreading stilt/prop roots + wide lush leafy crown!
# ---------------------------------------------------------------------------
def mangrove(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, k: float = 1.0,
             stilt: int = 5, aerial: int = 3, shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.95))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 18), bottom=9, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    top_y = base - H
    fork_y = base - 0.44 * H
    ccx = cx + 0.01 * w
    ccy = top_y + 0.32 * H
    crx = 0.47 * w
    cry = 0.27 * H
    layout = _transform_layout("beech")
    lf_scale = max(0.76, min(1.14, 0.72 + 0.28 * k2))

    # 1) Back crown leafy pillows
    spots = []
    for part in ("back", "lobes"):
        for (fx, fy, rxf, ryf, body) in layout[part]:
            x = ccx + (fx + rng.uniform(-0.02, 0.02)) * crx
            y = ccy + (fy * 0.85 + rng.uniform(-0.02, 0.02)) * cry
            sp = leafy_bough_pillow(cv, x, y, rxf * crx, ryf * cry, ramp, rng, body=max(0, min(3, body)),
                                    leaf_scale=lf_scale, shape="almond", density=1.02, occl_steps=2, rim_leaves=True)
            spots.append(sp)

    # 2) REAL arched mangrove stilt/prop roots fanning gracefully out into the mud/water
    root_n = max(4, stilt)
    for i in range(root_n):
        f = (i / max(1, root_n - 1)) * 2.0 - 1.0  # -1..1
        if abs(f) < 0.14:
            continue
        anchor_y = base - H * (0.31 - 0.07 * abs(f))
        foot_x = cx + f * w * rng.uniform(0.14, 0.21)
        knee_x = cx + f * w * rng.uniform(0.085, 0.13)
        knee_y = anchor_y + H * 0.075
        r0 = max(1.9, 3.0 * k2 * (1.0 - 0.14 * abs(f)))
        cv.paint_tube([(cx + f * 2.4 * k2, anchor_y, r0 * 0.92),
                       (knee_x, knee_y, r0 * 0.86),
                       (foot_x, base - 0.5, max(1.4, r0 * 0.66)),
                       (foot_x + (0.8 if f > 0 else -0.8), base + 0.2, max(1.2, r0 * 0.52))],
                      bark, steps=10, plates=2, cracks=0, ridge=True, rng=rng)

    # central stout trunk emerging smoothly from the stilt-root arch
    trunk_r = max(3.8, 6.6 * k2)
    tpts = [
        (cx, base + 0.3, trunk_r * 0.72),
        (cx - 1.0, base - 0.16 * H, trunk_r * 0.90),
        (cx + 1.0, base - 0.32 * H, trunk_r * 0.76),
        (cx + 0.2, fork_y, trunk_r * 0.60),
    ]
    cv.paint_tube(tpts, bark, steps=11, plates=8, cracks=1, ridge=True, rng=rng)
    xt, yt, rt = tpts[-1]
    _integrated_limbs(cv, xt, yt, w * 0.95, H, k2, bark, rng, spread=1.18, r0=max(2.8, rt * 0.85))

    # subtle slender aerial roots dropping from outer boughs (never thick logs!)
    for i in range(max(2, aerial)):
        ax = ccx + rng.choice((-1, 1)) * rng.uniform(0.20, 0.34) * w
        ay0 = ccy + cry * 0.35
        ay1 = min(base - 2.0, ay0 + H * rng.uniform(0.20, 0.34))
        cv.paint_tube([(ax, ay0, 1.0), (ax + rng.uniform(-2, 2), (ay0 + ay1) * 0.5, 0.85), (ax, ay1, 0.7)],
                      bark, steps=6, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=0, tone_cap=2)

    # 3) Front skirt & brow leaf pillows OVERLAPPING the fork
    before_front = cv.op.copy()
    for part in ("skirt", "brows"):
        for (fx, fy, rxf, ryf, body) in layout.get(part, []):
            x = ccx + (fx + rng.uniform(-0.02, 0.02)) * crx
            y = ccy + (fy * 0.90 + 0.05) * cry
            sp = leafy_bough_pillow(cv, x, y, rxf * crx * 0.96, ryf * cry * 0.96, ramp, rng,
                                    body=max(1, min(3, body)), leaf_scale=lf_scale,
                                    shape="almond", density=1.08, occl_steps=2, rim_leaves=True)
            spots.append(sp)
    cast_canopy_shadow(cv, cv.op & ~before_front, bark, depth=9)
    crown_highlight_sprigs(cv, rng, spots, ramp, count=8, leaf_scale=lf_scale)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# KAPOK / FIG: soaring rainforest giant with layered leafy crowns & lianas
# ---------------------------------------------------------------------------
def rainforest_giant(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, moss: FoliageRamp | None = None,
                     style: str = "kapok", k: float = 1.0, vines: int = 3, buttress: float = 1.25,
                     shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.93))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=11, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    top_y = base - H
    crx = 0.49 * w
    cry = 0.29 * H
    ccy = top_y + cry + 4
    ccx = cx + 0.2
    layout = _transform_layout("kapok" if style == "kapok" else "beech")
    lf_scale = max(0.78, min(1.20, 0.74 + 0.30 * k2))

    # 1) Back crown leafy pillows
    spots = []
    for part in ("back", "lobes"):
        for (fx, fy, rxf, ryf, body) in layout[part]:
            x = ccx + (fx + rng.uniform(-0.02, 0.02)) * crx
            y = ccy + (fy + rng.uniform(-0.02, 0.02)) * cry
            sp = leafy_bough_pillow(cv, x, y, rxf * crx, ryf * cry, ramp, rng, body=max(0, min(3, body)),
                                    leaf_scale=lf_scale, shape="almond", density=1.04, occl_steps=2, rim_leaves=True)
            spots.append(sp)

    # 2) Towering buttressed trunk + spreading high limbs
    top_f = 0.58
    foot = 0.095 * w * (0.90 + 0.14 * buttress)
    sculpted_root_base(cv, cx, base, foot, 0.125 * H, bark, rng, roots=4)
    if style == "fig":
        for side, dx in ((-1, 0.032 * w), (1, 0.038 * w)):
            tpts = [(cx + side * 0.025 * w, base + 0.4, foot * 0.65),
                    (cx + dx * 0.5, base - 0.24 * H, 4.6 * k2),
                    (cx + dx * 0.2, base - top_f * H, 2.4 * k2)]
            cv.paint_tube(tpts, bark, steps=11, plates=10, cracks=1, ridge=True, rng=rng)
    tpts = [
        (cx, base + 0.4, foot * 0.92),
        (cx - 1.5, base - 0.18 * H, 6.4 * k2),
        (cx + 1.2, base - 0.39 * H, 5.2 * k2),
        (cx - 0.2, base - top_f * H, 3.6 * k2),
    ]
    cv.paint_tube(tpts, bark, steps=12, plates=20, cracks=2, ridge=True, rng=rng)
    xt, yt, rt = tpts[-1]
    _integrated_limbs(cv, xt, yt, w, H, k2, bark, rng, spread=1.18, r0=max(3.2, rt * 0.95))

    # slender hanging lianas
    for _ in range(vines):
        vx = cx + rng.uniform(-0.34, 0.34) * w
        vy0 = base - H * rng.uniform(0.56, 0.68)
        ln = H * rng.uniform(0.18, 0.34)
        ph = rng.uniform(0, TAU)
        pts = [(vx + math.sin(ph + t * 2.5) * 1.6, vy0 + ln * t, 1.3 - 0.45 * t) for t in (0.0, 0.25, 0.5, 0.75, 1.0)]
        cv.paint_tube(pts, bark, steps=7, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=0, tone_cap=2)

    # 3) Front skirt & brow leaf pillows OVERLAPPING the fork
    before_front = cv.op.copy()
    for part in ("skirt", "brows"):
        for (fx, fy, rxf, ryf, body) in layout.get(part, []):
            x = ccx + (fx + rng.uniform(-0.02, 0.02)) * crx
            y = ccy + (fy + rng.uniform(-0.02, 0.02)) * cry
            sp = leafy_bough_pillow(cv, x, y, rxf * crx, ryf * cry, ramp, rng, body=max(1, min(3, body)),
                                    leaf_scale=lf_scale, shape="almond", density=1.08, occl_steps=2, rim_leaves=True)
            spots.append(sp)
    cast_canopy_shadow(cv, cv.op & ~before_front, bark, depth=10)
    crown_highlight_sprigs(cv, rng, spots, ramp, count=10, leaf_scale=lf_scale)
    if moss is not None:
        moss_patch(cv, rng, cx - 0.06 * w, base - 0.03 * H, 0.08 * w, max(3.0, 0.024 * H), moss, body=2)
    dress_base(cv, rng, cx, base, w, ramp, grass=moss or ramp, n=5, height=5.8, half_w=0.27 * w, fallen=3, pebbles=2)
    return cv.finish(drop_specks=True)
