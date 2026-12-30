"""V4.2 Bespoke Tree Species Builders — taller fuller oaks, shingled spruces, airy Scots pines, high arching palms, swollen baobabs!"""

from __future__ import annotations

import math
import random

from PIL import Image

from palettes_v3 import ACCENTS, BarkRamp, FoliageRamp, RGB
from v4_engine import (
    INK,
    Layer,
    draw_bark_tube,
    draw_clawed_roots,
    draw_dead_twig,
    draw_leaf_cluster,
    scatter_ground_bits,
)


def v4_broadleaf(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    crown_style: str = "oak",
    lenticels: bool = False,
    moss: FoliageRamp | None = None,
    snow: FoliageRamp | None = None,
    accent: RGB | None = None,
    accent_mode: str = "berries",
    fallen_leaves: bool = True,
) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    is_small = h < 68
    is_giant = h >= 126

    trunk_top_y = by - h * (0.44 if crown_style in ("elm", "birch", "tall") else 0.34)
    base_r = max(2.2, w * (0.072 if crown_style == "oak" else 0.062))
    if crown_style == "birch":
        base_r = max(1.8, w * 0.048)
    top_r = max(1.3, base_r * 0.58)
    lean = rng.uniform(-w * 0.05, w * 0.05)
    if crown_style == "crooked":
        lean = rng.choice([-1, 1]) * w * 0.13

    top_x = bx + lean
    mid_x = bx + lean * 0.45 + rng.uniform(-2.5, 2.5)
    mid_y = (by + trunk_top_y) * 0.5
    leaf_style = "maple" if crown_style == "maple" else ("birch" if crown_style == "birch" else "oak")

    if crown_style == "twin":
        trunks = [
            [(bx - 2.0, by, base_r * 0.90), (bx - w * 0.11, by - h * 0.22, base_r * 0.65), (bx - w * 0.19, trunk_top_y - 2, top_r * 0.85)],
            [(bx + 2.5, by, base_r * 0.95), (bx + w * 0.12, by - h * 0.20, base_r * 0.68), (bx + w * 0.19, trunk_top_y - h * 0.08, top_r * 0.85)],
        ]
        limbs = []
        back_lobes = [
            (bx - w * 0.26, trunk_top_y - h * 0.04, w * 0.21, h * 0.13, "deep"),
            (bx + w * 0.28, trunk_top_y - h * 0.08, w * 0.21, h * 0.13, "deep"),
            (bx + w * 0.02, trunk_top_y - h * 0.20, w * 0.22, h * 0.14, "shadow"),
        ]
        front_lobes = [
            (bx - w * 0.24, trunk_top_y - h * 0.13, w * 0.21, h * 0.13, "light"),
            (bx - w * 0.14, trunk_top_y - h * 0.26, w * 0.18, h * 0.12, "hi"),
            (bx + w * 0.18, trunk_top_y - h * 0.22, w * 0.21, h * 0.13, "mid"),
            (bx + w * 0.26, trunk_top_y - h * 0.07, w * 0.18, h * 0.11, "shadow"),
            (bx - w * 0.06, trunk_top_y - h * 0.05, w * 0.17, h * 0.10, "mid"),
        ]
    else:
        trunks = [[(bx, by, base_r), (mid_x, mid_y, (base_r + top_r) * 0.60), (top_x, trunk_top_y, top_r)]]
        cw = w * (0.45 if crown_style in ("wide", "oak") else 0.36)
        ch = h * (0.37 if crown_style in ("oak", "tall", "wide") else 0.32)
        ccy = trunk_top_y - ch * 0.56

        if crown_style == "elm":
            limbs = [
                [(top_x, trunk_top_y + 4, top_r * 0.9), (top_x - w * 0.18, trunk_top_y - h * 0.14, top_r * 0.62), (top_x - w * 0.28, trunk_top_y - h * 0.24, 1.3)],
                [(top_x, trunk_top_y + 3, top_r * 0.9), (top_x + w * 0.16, trunk_top_y - h * 0.14, top_r * 0.62), (top_x + w * 0.28, trunk_top_y - h * 0.22, 1.3)],
                [(top_x, trunk_top_y + 1, top_r * 0.8), (top_x - w * 0.04, trunk_top_y - h * 0.20, 1.4)],
            ]
            back_lobes = [
                (top_x - w * 0.26, trunk_top_y - h * 0.16, w * 0.22, h * 0.13, "shadow"),
                (top_x + w * 0.26, trunk_top_y - h * 0.16, w * 0.22, h * 0.13, "deep"),
                (top_x, trunk_top_y - h * 0.26, w * 0.24, h * 0.14, "shadow"),
            ]
            front_lobes = [
                (top_x - w * 0.26, trunk_top_y - h * 0.24, w * 0.20, h * 0.12, "light"),
                (top_x - w * 0.10, trunk_top_y - h * 0.32, w * 0.24, h * 0.13, "hi"),
                (top_x + w * 0.18, trunk_top_y - h * 0.26, w * 0.21, h * 0.12, "mid"),
                (top_x + w * 0.26, trunk_top_y - h * 0.16, w * 0.17, h * 0.10, "shadow"),
                (top_x - w * 0.04, trunk_top_y - h * 0.15, w * 0.18, h * 0.10, "light"),
            ]
        elif crown_style == "birch":
            limbs = [
                [(top_x, trunk_top_y + h * 0.10, 1.5), (top_x - w * 0.18, trunk_top_y - h * 0.02, 1.0)],
                [(top_x, trunk_top_y + h * 0.05, 1.5), (top_x + w * 0.18, trunk_top_y - h * 0.04, 1.0)],
                [(top_x, trunk_top_y, 1.3), (top_x - w * 0.05, trunk_top_y - h * 0.26, 0.85)],
            ]
            back_lobes = [
                (top_x - w * 0.16, trunk_top_y + h * 0.04, w * 0.20, h * 0.12, "shadow"),
                (top_x + w * 0.18, trunk_top_y + h * 0.00, w * 0.20, h * 0.12, "deep"),
            ]
            front_lobes = [
                (top_x - w * 0.18, trunk_top_y - h * 0.05, w * 0.19, h * 0.11, "light"),
                (top_x + w * 0.16, trunk_top_y - h * 0.12, w * 0.18, h * 0.11, "mid"),
                (top_x - w * 0.06, trunk_top_y - h * 0.20, w * 0.19, h * 0.12, "light"),
                (top_x + w * 0.02, trunk_top_y - h * 0.30, w * 0.15, h * 0.11, "hi"),
            ]
        else:
            # Grand, tall, full multi-layered oak/maple/blossom with BIG dramatic inner S-boughs!
            limbs = [
                [(top_x - 1, trunk_top_y + 5, top_r * 0.95), (top_x - cw * 0.38, trunk_top_y - ch * 0.28, max(1.5, top_r * 0.72)), (top_x - cw * 0.66, trunk_top_y - ch * 0.44, 1.2)],
                [(top_x + 1, trunk_top_y + 3, top_r * 0.92), (top_x + cw * 0.38, trunk_top_y - ch * 0.24, max(1.5, top_r * 0.68)), (top_x + cw * 0.64, trunk_top_y - ch * 0.42, 1.2)],
                [(top_x, trunk_top_y, top_r * 0.88), (top_x - cw * 0.10, trunk_top_y - ch * 0.62, max(1.2, top_r * 0.56))],
            ]
            if is_giant:
                limbs.append([(top_x + 2, trunk_top_y + 8, top_r * 0.76), (top_x + cw * 0.68, trunk_top_y - ch * 0.02, 1.3)])
            back_lobes = [
                (top_x - cw * 0.62, ccy + ch * 0.34, cw * 0.48, ch * 0.40, "deep"),
                (top_x + cw * 0.62, ccy + ch * 0.32, cw * 0.50, ch * 0.42, "deep"),
                (top_x + cw * 0.28, ccy - ch * 0.20, cw * 0.48, ch * 0.38, "shadow"),
                (top_x - cw * 0.14, ccy + ch * 0.18, cw * 0.46, ch * 0.38, "deep"),
            ]
            front_lobes = [
                (top_x - cw * 0.64, ccy + ch * 0.12, cw * 0.42, ch * 0.36, "mid"),
                (top_x + cw * 0.64, ccy + ch * 0.06, cw * 0.42, ch * 0.34, "shadow"),
                (top_x - cw * 0.44, ccy - ch * 0.26, cw * 0.44, ch * 0.36, "light"),
                (top_x + cw * 0.42, ccy - ch * 0.30, cw * 0.42, ch * 0.34, "mid"),
                (top_x - cw * 0.04, ccy - ch * 0.68 if crown_style != "maple" else ccy - ch * 0.78, cw * 0.52, ch * 0.42, "hi"),
                # Front lower-left/right clusters leave central Y-fork boughs clearly visible!
                (top_x - cw * 0.46, ccy + ch * 0.28, cw * 0.36, ch * 0.32, "mid"),
                (top_x + cw * 0.32, ccy + ch * 0.24, cw * 0.36, ch * 0.30, "shadow"),
            ]
            if is_small:
                back_lobes = back_lobes[:2]
                front_lobes = [
                    (top_x - cw * 0.44, ccy + ch * 0.10, cw * 0.48, ch * 0.40, "mid"),
                    (top_x + cw * 0.42, ccy + ch * 0.06, cw * 0.46, ch * 0.38, "shadow"),
                    (top_x - cw * 0.06, ccy - ch * 0.40, cw * 0.58, ch * 0.48, "hi"),
                ]

    for lx, ly, rx, ry, tone in back_lobes:
        draw_leaf_cluster(
            c, lx, ly, max(5.5, rx), max(4.8, ry), foliage, rng,
            tone=tone, style=leaf_style, snow=snow, accent=accent, accent_mode=accent_mode, cast_shadow_below=1,
        )

    if crown_style != "twin":
        draw_clawed_roots(c, bx, by, base_r, bark, rng, spread=2.3 if not is_small else 1.8, count=3 if is_small else 5, moss=moss, snow=snow)
    for tr in trunks:
        if crown_style == "twin":
            draw_clawed_roots(c, tr[0][0], tr[0][1], tr[0][2], bark, rng, spread=1.7, count=3, moss=moss, snow=snow)
        draw_bark_tube(
            c, tr, bark, rng, fissures=not lenticels, lenticels=lenticels,
            knot_at=(0.45 if base_r >= 3.2 and not lenticels else None),
            moss=moss, snow=snow, canopy_shadow_y=trunk_top_y - 2, shadow_span=14.0,
        )
    for limb in limbs:
        draw_bark_tube(c, limb, bark, rng, fissures=(base_r >= 3.6 and not lenticels), lenticels=lenticels, snow=snow)

    for lx, ly, rx, ry, tone in front_lobes:
        draw_leaf_cluster(
            c, lx, ly, max(5.5, rx), max(4.8, ry), foliage, rng,
            tone=tone, style=leaf_style, snow=snow, accent=accent, accent_mode=accent_mode, cast_shadow_below=2,
        )

    if fallen_leaves:
        fcols = [accent] if (accent and accent_mode == "blossoms") else [foliage.light, foliage.mid, foliage.shadow]
        scatter_ground_bits(c, bx, by + 1, base_r * 2.5 + 4, rng, leaf_colors=fcols, grass=None if snow else foliage, count=3 if is_small else 6)

    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=4 if h > 110 else 3)


def v4_tall_pine(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    snow: FoliageRamp | None = None,
) -> tuple[Image.Image, dict[str, int]]:
    """Airy tall forest pine: tall sinuous red-brown trunk, crooked lateral boughs, sky gaps & dead lower stubs!"""
    c = Layer(w, h)
    bx = w * 0.5 + rng.uniform(-2, 2)
    by = h - 7.0
    base_r = max(2.2, w * 0.052)
    top_y = h * 0.14
    span_y = by - top_y
    p1 = (bx + rng.uniform(-3, 3), by - span_y * 0.25, base_r * 0.78)
    p2 = (bx + rng.uniform(-6, 5), by - span_y * 0.50, base_r * 0.62)
    p3 = (bx + rng.uniform(-4, 5), by - span_y * 0.74, base_r * 0.44)
    p4 = (bx + rng.uniform(-2, 2), top_y, max(1.0, base_r * 0.28))

    # Wide staggered flat spiky needle-pads leaving real air gaps!
    tiers = [
        (0.62, -0.22, 0.24, 0.062, "shadow", "back"),
        (0.56,  0.22, 0.26, 0.065, "deep",   "back"),
        (0.42,  0.24, 0.27, 0.068, "mid",    "back"),
        (0.36, -0.22, 0.27, 0.068, "light",  "front"),
        (0.24,  0.20, 0.25, 0.064, "mid",    "back"),
        (0.18, -0.14, 0.26, 0.066, "light",  "front"),
        (0.06,  0.02, 0.24, 0.066, "hi",     "front"),
    ]
    for yf, xf, rxf, ryf, tone, side in tiers:
        if side == "back":
            draw_leaf_cluster(
                c, bx + xf * w, top_y + yf * span_y,
                max(7.0, rxf * w), max(4.6, ryf * h),
                foliage, rng, tone=tone, style="pine_pad", snow=snow, cast_shadow_below=2,
            )

    draw_clawed_roots(c, bx, by, base_r, bark, rng, spread=2.1, count=4, snow=snow)
    draw_bark_tube(c, [(bx, by, base_r), p1, p2, p3, p4], bark, rng, fissures=True, snow=snow)
    # Iconic crooked dead stub twigs hanging low off trunk!
    draw_dead_twig(c, p1[0] + base_r * 0.4, p1[1] - 2, rng.uniform(22, 48), rng.uniform(9, 15), bark, rng, thickness=1.1)
    draw_dead_twig(c, p1[0] - base_r * 0.4, p1[1] - 10, rng.uniform(140, 168), rng.uniform(8, 14), bark, rng, thickness=1.0)
    # Lateral connecting boughs visible beneath every needle pad!
    for yf, xf in [(0.62, -0.20), (0.56, 0.20), (0.42, 0.22), (0.36, -0.20), (0.24, 0.18)]:
        ty = top_y + yf * span_y
        draw_bark_tube(c, [(bx, ty + 4, 1.4), (bx + xf * w, ty + 2, 0.9)], bark, rng, fissures=False)

    for yf, xf, rxf, ryf, tone, side in tiers:
        if side == "front":
            draw_leaf_cluster(
                c, bx + xf * w, top_y + yf * span_y,
                max(7.0, rxf * w), max(4.6, ryf * h),
                foliage, rng, tone=tone, style="pine_pad", snow=snow, cast_shadow_below=2,
            )

    scatter_ground_bits(c, bx, by + 1, base_r * 2.5 + 4, rng, leaf_colors=[bark.mid, foliage.shadow], count=4)
    return c.to_image(shadow_rx_ratio=0.35, shadow_ry=3)


def v4_conifer(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    style: str = "spruce",
    snow: FoliageRamp | None = None,
) -> tuple[Image.Image, dict[str, int]]:
    if style == "scots":
        return v4_tall_pine(rng, w=w, h=h, foliage=foliage, bark=bark, snow=snow)

    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    base_r = max(2.2, w * 0.064)

    def one_evergreen(cx: float, base_y: float, tw: float, th: float, br: float) -> None:
        draw_clawed_roots(c, cx, base_y, br, bark, rng, spread=1.9, count=3 if tw < 52 else 4, snow=snow)
        draw_bark_tube(c, [(cx, base_y, br), (cx, base_y - th * 0.36, br * 0.58)], bark, rng, fissures=(br >= 2.4), snow=snow)
        if th >= 82:
            draw_dead_twig(c, cx + br * 0.5, base_y - th * 0.14, rng.uniform(16, 40), rng.uniform(6, 10), bark, rng, thickness=0.9)

        # Tightly shingled DROOPING serrated evergreen skirts (triangular spire, NO snowman bubbles!)
        n_tiers = 4 if th < 66 else (5 if th < 98 else (6 if th < 130 else 7))
        top_y = base_y - th * 0.90
        bot_y = base_y - th * (0.20 if style != "krummholz" else 0.14)
        span = max(14.0, bot_y - top_y)
        for i in range(n_tiers):
            t = i / max(1, n_tiers - 1)  # 0=bottom widest, 1=top narrow spire
            ty = bot_y - t * span
            tier_rx = max(4.2, tw * (0.44 * (1.0 - t * 0.80)) * (1.0 if style != "fir" else 1.08))
            tier_ry = max(5.0, span / n_tiers * (0.90 if i < n_tiers - 1 else 1.15))
            lean_x = (w * 0.08 * t) if style == "krummholz" else rng.uniform(-1.0, 1.0)
            tone = "hi" if i == n_tiers - 1 else ("light" if t > 0.55 else ("mid" if t > 0.25 else "shadow"))
            if i == n_tiers - 1:
                # Crisp pointed evergreen spire tip (not a flat box!)
                tip_l = Layer(w, h)
                tx = cx + lean_x
                th_tip = int(tier_ry * 1.4) + 2
                for dy in range(th_tip):
                    hw = int((dy / max(1, th_tip)) * tier_rx * 0.92) + (1 if dy > 2 else 0)
                    for dx in range(-hw, hw + 1):
                        if snow and dy < th_tip * 0.65:
                            col = snow.hi if dx <= 0 else snow.light
                        elif dx < 0:
                            col = foliage.hi if dy < th_tip * 0.5 else foliage.light
                        elif dx == 0:
                            col = foliage.light if dy < th_tip * 0.5 else foliage.mid
                        else:
                            col = foliage.mid if dy < th_tip * 0.6 else foliage.shadow
                        tip_l.set(int(tx + dx), int(ty - tier_ry * 0.6 + dy), col)
                tip_l.outline(INK)
                c.composite(tip_l, cast_shadow_below=1)
            else:
                draw_leaf_cluster(
                    c, cx + lean_x, ty, tier_rx, tier_ry, foliage, rng,
                    tone=tone, style="spruce_skirt", snow=snow, cast_shadow_below=2,
                )

    if style == "twin":
        one_evergreen(bx - w * 0.16, by, w * 0.62, h * 0.80, base_r * 0.78)
        one_evergreen(bx + w * 0.14, by + 1, w * 0.70, h * 0.94, base_r * 0.88)
    else:
        one_evergreen(bx, by, w, h, base_r)

    scatter_ground_bits(c, bx, by + 1, w * 0.28, rng, leaf_colors=[foliage.shadow, bark.shadow], count=3 if h < 70 else 5)
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=4 if h > 115 else 3)


def v4_willow(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    moss: FoliageRamp,
) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = h * 0.34
    base_r = max(3.0, w * 0.072)

    back_v = Layer(w, h)
    for i in range(9):
        vx = bx + (i - 4) * w * 0.088 + rng.uniform(-1.5, 1.5)
        vy0 = top_y + abs(i - 4) * 1.5
        vlen = int(h * rng.uniform(0.36, 0.54) * (1.0 - abs(i - 4) * 0.08))
        for dy in range(vlen):
            sw = int(round(math.sin(dy * 0.14 + i) * 1.2))
            back_v.set(int(vx + sw), int(vy0 + dy), foliage.deep if dy % 4 < 2 else foliage.shadow)
            if dy < vlen * 0.65 and dy % 3 != 0:
                back_v.set(int(vx + sw + 1), int(vy0 + dy), foliage.deep)
    back_v.outline(INK)
    c.composite(back_v)

    draw_clawed_roots(c, bx, by, base_r, bark, rng, spread=2.3, count=5, moss=moss)
    draw_bark_tube(c, [(bx, by, base_r), (bx - 2.5, by - h * 0.22, base_r * 0.78), (bx + 1.0, top_y, base_r * 0.56)], bark, rng, fissures=True, knot_at=0.42, moss=moss)
    draw_bark_tube(c, [(bx, top_y + 4, base_r * 0.52), (bx - w * 0.26, top_y - 4, 1.5)], bark, rng, fissures=False, moss=moss)
    draw_bark_tube(c, [(bx, top_y + 2, base_r * 0.52), (bx + w * 0.28, top_y - 6, 1.5)], bark, rng, fissures=False, moss=moss)

    draw_leaf_cluster(c, bx - w * 0.24, top_y + 0, w * 0.24, h * 0.12, foliage, rng, tone="mid", style="oak")
    draw_leaf_cluster(c, bx + w * 0.24, top_y - 2, w * 0.24, h * 0.12, foliage, rng, tone="shadow", style="oak")
    draw_leaf_cluster(c, bx, top_y - h * 0.08, w * 0.30, h * 0.14, foliage, rng, tone="light", style="oak")
    draw_leaf_cluster(c, bx - w * 0.08, top_y - h * 0.16, w * 0.22, h * 0.10, foliage, rng, tone="hi", style="oak")

    front_v = Layer(w, h)
    for i in range(11):
        vx = bx + (i - 5) * w * 0.075 + rng.uniform(-1.5, 1.5)
        if abs(vx - bx) < base_r * 0.9:
            continue
        vy0 = top_y + h * rng.uniform(-0.02, 0.06)
        vlen = int(h * rng.uniform(0.24, 0.44))
        for dy in range(vlen):
            sw = int(round(math.sin(dy * 0.16 + i * 1.1) * 1.0))
            col = foliage.hi if (vx < bx and dy < vlen * 0.28) else (foliage.light if (vx < bx + 6 and dy < vlen * 0.62) else (foliage.mid if dy < vlen * 0.80 else foliage.shadow))
            front_v.set(int(vx + sw), int(vy0 + dy), col)
            if dy < vlen * 0.55 and (dy + i) % 3 != 0:
                front_v.set(int(vx + sw + 1), int(vy0 + dy), foliage.mid if vx < bx else foliage.shadow)
    front_v.outline(INK)
    c.composite(front_v)

    scatter_ground_bits(c, bx, by + 1, w * 0.34, rng, leaf_colors=[foliage.mid, moss.light], grass=moss, count=5)
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=4 if h > 105 else 3)


def v4_acacia(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    twin_tier: bool = False,
) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    fork_y = by - h * 0.38
    base_r = max(2.2, w * 0.048)

    draw_clawed_roots(c, bx, by, base_r, bark, rng, spread=2.2, count=4)
    draw_bark_tube(c, [(bx, by, base_r), (bx + rng.uniform(-3, 3), by - h * 0.20, base_r * 0.80), (bx, fork_y, base_r * 0.65)], bark, rng, fissures=True)

    pad_specs = [
        (bx - w * 0.28, h * 0.38, w * 0.22, h * 0.085, "light"),
        (bx + w * 0.28, h * 0.40, w * 0.22, h * 0.085, "mid"),
        (bx, h * 0.30, w * 0.32, h * 0.095, "hi"),
    ]
    if twin_tier:
        pad_specs.append((bx - w * 0.16, h * 0.20, w * 0.22, h * 0.080, "hi"))
        pad_specs.append((bx + w * 0.20, h * 0.23, w * 0.20, h * 0.075, "light"))

    for px, py, prx, pry, _ in pad_specs:
        draw_bark_tube(c, [(bx, fork_y + 2, max(1.2, base_r * 0.5)), ((bx + px) * 0.5, (fork_y + py) * 0.5 + 3, 1.3), (px, py + 2, 0.9)], bark, rng, fissures=False)
    draw_dead_twig(c, bx + base_r * 0.4, fork_y + 10, rng.uniform(12, 34), rng.uniform(6, 11), bark, rng, thickness=0.9)

    for px, py, prx, pry, tone in pad_specs:
        draw_leaf_cluster(c, px, py, max(9.0, prx), max(5.0, pry), foliage, rng, tone=tone, style="acacia", cast_shadow_below=2)

    scatter_ground_bits(c, bx, by + 1, w * 0.28, rng, leaf_colors=[foliage.mid, foliage.shadow], grass=foliage, count=4)
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=3)


def v4_palm(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    lean_dir: int = 1,
    fronds: int = 7,
    twin: bool = False,
    fruit: RGB | None = None,
) -> tuple[Image.Image, dict[str, int]]:
    """Gracefully leaning palm with soft-ringed trunk & HIGH wide-arching feathery fronds!"""
    c = Layer(w, h)
    by = h - 7.0

    def draw_single(bx: float, base_y: float, tx: float, ty: float, r_base: float) -> None:
        mx = (bx + tx) * 0.5 - (tx - bx) * 0.30
        my = (base_y + ty) * 0.5 + 4.0
        draw_bark_tube(c, [(bx, base_y, r_base * 1.15), (mx, my, r_base * 0.85), (tx, ty + 2, r_base * 0.65)], bark, rng, fissures=False, rings=True, canopy_shadow_y=ty, shadow_span=10.0)
        # Fronds launch HIGH UPWARD before sweeping wide outward & gracefully down!
        specs = [
            (-168, 0.48, 0.44, True),
            (-134, 0.52, 0.52, False),
            (-98,  0.38, 0.56, True),
            (-64,  0.42, 0.54, False),
            (-28,  0.52, 0.48, False),
            (6,    0.48, 0.38, False),
            (-150, 0.42, 0.46, False),
            (-14,  0.42, 0.40, True),
        ][:fronds]
        for deg, len_r, lift_r, is_back in specs:
            rad = math.radians(deg + rng.uniform(-4, 4))
            flen = w * len_r
            ex = tx + math.cos(rad) * flen
            ey = ty + math.sin(rad) * flen * 0.16 + flen * 0.10
            # Control point rises WELL ABOVE crownshaft for joyful sweeping tropical arc!
            cfx = tx + math.cos(rad) * flen * 0.44
            cfy = ty - flen * lift_r
            frond_l = Layer(w, h)
            steps = int(flen * 1.6)
            dir_x = 1 if math.cos(rad) >= 0 else -1
            for s in range(steps):
                t = s / max(1, steps)
                u = 1.0 - t
                px = u * u * tx + 2 * u * t * cfx + t * t * ex
                py = u * u * ty + 2 * u * t * cfy + t * t * ey
                spine = foliage.hi if (t < 0.52 and not is_back) else (foliage.light if t < 0.72 else foliage.mid)
                frond_l.set(int(px), int(py), spine)
                frond_l.set(int(px), int(py) + 1, foliage.mid if not is_back else foliage.shadow)
                if s % 3 == 0 and 0.08 < t < 0.96:
                    llen = int((1.0 - abs(t - 0.45)) * flen * 0.26 + 2.5)
                    for k in range(1, llen + 1):
                        lx = int(px + dir_x * k * 0.22)
                        ly = int(py + k)
                        lc = foliage.light if (k <= 2 and not is_back) else (foliage.mid if k < llen * 0.65 else foliage.shadow)
                        frond_l.set(lx, ly, lc)
            frond_l.outline(INK)
            if is_back:
                c.composite_under(frond_l)
            else:
                c.composite(frond_l, cast_shadow_below=1)
        if fruit:
            fr_l = Layer(w, h)
            hi_f = (min(255, fruit[0] + 45), min(255, fruit[1] + 38), min(255, fruit[2] + 30))
            for ox, oy in [(-2.5, 2.5), (1.5, 2.5), (-0.5, 4.5), (2.5, 4.5)]:
                ix, iy = int(tx + ox), int(ty + oy)
                fr_l.set(ix, iy, hi_f)
                fr_l.set(ix + 1, iy, fruit)
                fr_l.set(ix, iy + 1, fruit)
                fr_l.set(ix + 1, iy + 1, (max(0, fruit[0] - 42), max(0, fruit[1] - 42), max(0, fruit[2] - 32)))
            fr_l.outline(INK)
            c.composite(fr_l)

    if twin:
        draw_single(w * 0.44, by, w * 0.28, h * 0.34, max(2.6, w * 0.044))
        draw_single(w * 0.56, by, w * 0.68, h * 0.26, max(2.8, w * 0.048))
    else:
        bx = w * (0.40 if lean_dir > 0 else 0.60)
        tx = w * (0.58 if lean_dir > 0 else 0.42)
        draw_single(bx, by, tx, h * 0.28, max(3.0, w * 0.052))

    return c.to_image(shadow_rx_ratio=0.36, shadow_ry=3)


def v4_baobab(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
) -> tuple[Image.Image, dict[str, int]]:
    """Swollen curved bottle-belly baobab with deep fibrous ridges & wild high arms."""
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = by - h * 0.46
    r_bot = max(6.2, w * 0.135)
    r_mid = r_bot * 1.12  # true swollen curved belly!
    r_top = r_bot * 0.62

    draw_clawed_roots(c, bx, by, r_bot * 0.92, bark, rng, spread=1.65, count=5)
    draw_bark_tube(c, [(bx, by, r_bot), (bx - 1, by - h * 0.18, r_mid), (bx, by - h * 0.34, r_bot * 0.88), (bx, top_y, r_top)], bark, rng, fissures=True, knot_at=0.48, canopy_shadow_y=top_y - 4, shadow_span=12.0)

    arms = [
        [(bx - r_top * 0.55, top_y + 3, 2.8), (bx - w * 0.22, top_y - h * 0.08, 1.9), (bx - w * 0.32, top_y - h * 0.16, 1.1)],
        [(bx - r_top * 0.15, top_y + 1, 2.5), (bx - w * 0.10, top_y - h * 0.16, 1.6), (bx - w * 0.14, top_y - h * 0.26, 1.0)],
        [(bx + r_top * 0.20, top_y + 1, 2.5), (bx + w * 0.14, top_y - h * 0.15, 1.6), (bx + w * 0.18, top_y - h * 0.24, 1.0)],
        [(bx + r_top * 0.55, top_y + 3, 2.8), (bx + w * 0.24, top_y - h * 0.07, 1.8), (bx + w * 0.34, top_y - h * 0.14, 1.0)],
    ]
    for arm in arms:
        draw_bark_tube(c, arm, bark, rng, fissures=False)
        ex, ey, _ = arm[-1]
        draw_leaf_cluster(c, ex, ey - 2, w * 0.18, h * 0.075, foliage, rng, tone="light" if ex < bx else "mid", style="acacia", cast_shadow_below=1)
    draw_leaf_cluster(c, bx, top_y - h * 0.25, w * 0.24, h * 0.085, foliage, rng, tone="hi", style="acacia", cast_shadow_below=2)
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=4 if h > 110 else 3)


def v4_cypress(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp, moss: FoliageRamp) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = h * 0.26
    base_r = max(3.6, w * 0.092)
    draw_clawed_roots(c, bx, by, base_r, bark, rng, spread=2.1, count=5, moss=moss)
    draw_bark_tube(c, [(bx, by, base_r * 1.1), (bx + rng.uniform(-2, 2), by - h * 0.22, base_r * 0.65), (bx, top_y, max(1.6, base_r * 0.36))], bark, rng, fissures=True, moss=moss, canopy_shadow_y=top_y, shadow_span=18.0)

    moss_l = Layer(w, h)
    for i in range(6):
        mx = bx + (i - 2.5) * w * 0.11 + rng.uniform(-1.5, 1.5)
        my = int(top_y + h * rng.uniform(0.06, 0.16))
        mlen = int(h * rng.uniform(0.14, 0.26))
        for dy in range(mlen):
            moss_l.set(int(mx + math.sin(dy * 0.28 + i) * 0.8), my + dy, moss.shadow if dy % 2 else moss.mid)
    moss_l.outline(INK)
    c.composite(moss_l)

    draw_leaf_cluster(c, bx - w * 0.24, top_y + h * 0.10, w * 0.22, h * 0.09, foliage, rng, tone="mid", style="pine_pad")
    draw_leaf_cluster(c, bx + w * 0.24, top_y + h * 0.08, w * 0.22, h * 0.09, foliage, rng, tone="shadow", style="pine_pad")
    draw_leaf_cluster(c, bx, top_y - h * 0.02, w * 0.28, h * 0.11, foliage, rng, tone="light", style="pine_pad")
    draw_leaf_cluster(c, bx, top_y - h * 0.14, w * 0.20, h * 0.09, foliage, rng, tone="hi", style="pine_pad")
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=3)


def v4_mangrove(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    fork_y = by - h * 0.34
    for i in (-3, -2, -1, 0, 1, 2, 3):
        tx = bx + i * w * 0.095
        mx = bx + i * w * 0.068
        my = fork_y + h * 0.04
        draw_bark_tube(c, [(bx + i * 1.1, fork_y, 1.5), (mx, my, 1.4), (tx, by, 1.0)], bark, rng, fissures=False)
    draw_bark_tube(c, [(bx, fork_y + 2, max(2.6, w * 0.056)), (bx + rng.uniform(-2, 2), h * 0.38, 2.0)], bark, rng, fissures=True)
    draw_leaf_cluster(c, bx - w * 0.26, h * 0.42, w * 0.24, h * 0.13, foliage, rng, tone="mid", style="oak")
    draw_leaf_cluster(c, bx + w * 0.26, h * 0.40, w * 0.24, h * 0.13, foliage, rng, tone="shadow", style="oak")
    draw_leaf_cluster(c, bx, h * 0.28, w * 0.30, h * 0.15, foliage, rng, tone="hi", style="oak")
    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=3)


def v4_kapok(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp, moss: FoliageRamp, aerial_roots: bool = False) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = h * 0.36
    base_r = max(4.0, w * 0.066)
    if aerial_roots:
        ar = Layer(w, h)
        for i in range(6):
            rx = bx + (i - 2.5) * w * 0.12 + rng.uniform(-1.5, 1.5)
            rlen = int(h * rng.uniform(0.24, 0.42))
            for dy in range(rlen):
                ar.set(int(rx + math.sin(dy * 0.14 + i) * 1.1), int(top_y + dy), bark.shadow if dy % 2 else bark.mid)
        ar.outline(INK)
        c.composite(ar)
    draw_clawed_roots(c, bx, by, base_r, bark, rng, spread=2.3, count=5, moss=moss)
    draw_bark_tube(c, [(bx, by, base_r), (bx + rng.uniform(-2, 2), by - h * 0.24, base_r * 0.72), (bx, top_y, base_r * 0.54)], bark, rng, fissures=True, knot_at=0.55, moss=moss, canopy_shadow_y=top_y, shadow_span=16.0)
    draw_bark_tube(c, [(bx, top_y + 8, base_r * 0.48), (bx - w * 0.28, top_y - 4, 1.5)], bark, rng, fissures=False, moss=moss)
    draw_bark_tube(c, [(bx, top_y + 6, base_r * 0.48), (bx + w * 0.28, top_y - 6, 1.5)], bark, rng, fissures=False, moss=moss)
    draw_leaf_cluster(c, bx - w * 0.30, top_y + 0, w * 0.23, h * 0.11, foliage, rng, tone="mid", style="oak")
    draw_leaf_cluster(c, bx + w * 0.30, top_y - 2, w * 0.23, h * 0.11, foliage, rng, tone="shadow", style="oak")
    draw_leaf_cluster(c, bx - w * 0.12, top_y - h * 0.08, w * 0.25, h * 0.12, foliage, rng, tone="light", style="oak")
    draw_leaf_cluster(c, bx + w * 0.16, top_y - h * 0.09, w * 0.24, h * 0.11, foliage, rng, tone="mid", style="oak")
    draw_leaf_cluster(c, bx, top_y - h * 0.20, w * 0.28, h * 0.12, foliage, rng, tone="hi", style="oak")
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=4)


def v4_banana(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = by - h * 0.46
    stem = BarkRamp(outline=INK, deep=foliage.deep, shadow=foliage.shadow, mid=foliage.mid, light=foliage.light, hi=foliage.hi)
    draw_bark_tube(c, [(bx, by, max(2.2, w * 0.058)), (bx + rng.uniform(-1, 1), top_y, max(1.6, w * 0.038))], stem, rng, fissures=False, rings=True)
    for deg in (-168, -134, -100, -68, -36, -6):
        rad = math.radians(deg + rng.uniform(-5, 5))
        llen = w * rng.uniform(0.36, 0.46)
        ex = bx + math.cos(rad) * llen
        ey = top_y + math.sin(rad) * llen * 0.44 + llen * 0.38
        cfx = (bx + ex) * 0.5
        cfy = min(top_y, ey) - llen * 0.28
        ll = Layer(w, h)
        steps = int(llen * 1.5)
        for s in range(steps):
            t = s / max(1, steps)
            u = 1.0 - t
            px = u * u * bx + 2 * u * t * cfx + t * t * ex
            py = u * u * top_y + 2 * u * t * cfy + t * t * ey
            hw = int(math.sin(t * math.pi) * (w * 0.105) + 1.0)
            if s in (int(steps * 0.45), int(steps * 0.72)):
                hw = max(1, hw - 2)
            for k in range(-hw, hw + 1):
                if k == 0:
                    col = foliage.hi if deg < -75 else foliage.light
                elif k < 0:
                    col = foliage.light if deg < -80 else foliage.mid
                else:
                    col = foliage.mid if k < hw - 1 else foliage.shadow
                ll.set(int(px), int(py + k), col)
        ll.outline(INK)
        c.composite(ll)
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=3)


def v4_joshua(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp, multi_arm: bool = True) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    fork_y = by - h * 0.40
    r = max(2.4, w * 0.056)
    draw_clawed_roots(c, bx, by, r, bark, rng, spread=1.6, count=3)
    draw_bark_tube(c, [(bx, by, r), (bx + rng.uniform(-1.5, 1.5), fork_y, r * 0.78), (bx, h * 0.25, r * 0.62)], bark, rng, fissures=False, rings=True)
    tips = [(bx, h * 0.23)]
    if multi_arm:
        for side, ey in ((-1, h * 0.34), (1, h * 0.38)):
            ex = bx + side * w * 0.26
            draw_bark_tube(c, [(bx, fork_y + 2, r * 0.62), (bx + side * w * 0.16, fork_y - 2, r * 0.56), (ex, ey, r * 0.48)], bark, rng, fissures=False, rings=True)
            tips.append((ex, ey - 2))
    for tx, ty in tips:
        ros = Layer(w, h)
        for k in range(14):
            ang = (k / 14.0) * math.tau + rng.uniform(-0.08, 0.08)
            rl = w * rng.uniform(0.14, 0.21)
            col = foliage.hi if math.sin(ang) < -0.4 else (foliage.light if math.sin(ang) < 0.1 else foliage.mid)
            for s in range(int(rl)):
                ros.set(int(tx + math.cos(ang) * s), int(ty + math.sin(ang) * s * 0.85), col if s > rl * 0.3 else foliage.shadow)
        ros.outline(INK)
        c.composite(ros)
    return c.to_image(shadow_rx_ratio=0.35, shadow_ry=3)


def v4_juniper(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp, wind_dir: int = 1) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * (0.36 if wind_dir > 0 else 0.64)
    by = h - 7.0
    r = max(2.6, w * 0.056)
    p1 = (bx - wind_dir * w * 0.08, by - h * 0.20, r * 0.90)
    p2 = (bx + wind_dir * w * 0.14, by - h * 0.36, r * 0.70)
    p3 = (bx + wind_dir * w * 0.22, h * 0.34, r * 0.50)
    draw_clawed_roots(c, bx, by, r, bark, rng, spread=2.0, count=4)
    draw_bark_tube(c, [(bx, by, r), p1, p2, p3], bark, rng, fissures=True)
    draw_dead_twig(c, p1[0] - wind_dir * 2, p1[1], 180 if wind_dir > 0 else 0, rng.uniform(7, 11), bark, rng, thickness=1.0)
    draw_leaf_cluster(c, bx - wind_dir * w * 0.10, h * 0.52, w * 0.22, h * 0.095, foliage, rng, tone="mid", style="pine_pad")
    draw_leaf_cluster(c, p2[0] + wind_dir * w * 0.10, h * 0.42, w * 0.24, h * 0.10, foliage, rng, tone="light", style="pine_pad")
    draw_leaf_cluster(c, p3[0], h * 0.28, w * 0.26, h * 0.105, foliage, rng, tone="hi", style="pine_pad")
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=3)


def v4_dead(rng: random.Random, *, w: int, h: int, bark: BarkRamp, moss: FoliageRamp | None = None, snow: FoliageRamp | None = None) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = h * 0.28
    base_r = max(2.6, w * 0.070)
    lean = rng.uniform(-w * 0.08, w * 0.08)
    draw_clawed_roots(c, bx, by, base_r, bark, rng, spread=2.2, count=5, moss=moss, snow=snow)
    mid_x = bx + lean * 0.4 + rng.uniform(-3, 3)
    mid_y = (by + top_y) * 0.52
    draw_bark_tube(c, [(bx, by, base_r), (mid_x, mid_y, base_r * 0.72), (bx + lean, top_y, max(1.4, base_r * 0.36))], bark, rng, fissures=True, knot_at=0.38, moss=moss, snow=snow)

    def gnarled_limb(x0: float, y0: float, ang_deg: float, length: float, r: float, depth: int) -> None:
        rad = math.radians(ang_deg)
        mx = x0 + math.cos(rad) * length * 0.52 + rng.uniform(-2.5, 2.5)
        my = y0 + math.sin(rad) * length * 0.52 + rng.uniform(-2.0, 2.0)
        x1 = x0 + math.cos(rad) * length + rng.uniform(-2.0, 2.0)
        y1 = y0 + math.sin(rad) * length + rng.uniform(-1.5, 1.5)
        draw_bark_tube(c, [(x0, y0, r), (mx, my, max(0.8, r * 0.74)), (x1, y1, max(0.55, r * 0.48))], bark, rng, fissures=(r >= 2.0), snow=snow)
        if depth > 0:
            gnarled_limb(x1, y1, ang_deg - rng.uniform(22, 38), length * 0.68, r * 0.62, depth - 1)
            gnarled_limb(mx, my, ang_deg + rng.uniform(28, 48), length * 0.56, r * 0.56, depth - 1)

    gnarled_limb(mid_x - base_r * 0.3, mid_y - 2, -148, w * 0.28, max(1.8, base_r * 0.56), 2)
    gnarled_limb(mid_x + base_r * 0.3, mid_y - 8, -32, w * 0.27, max(1.7, base_r * 0.52), 2)
    gnarled_limb(bx + lean * 0.85, top_y + 8, -118, w * 0.22, max(1.4, base_r * 0.44), 1)
    gnarled_limb(bx + lean * 0.9, top_y + 4, -62, w * 0.22, max(1.4, base_r * 0.42), 1)
    gnarled_limb(bx + lean, top_y, -92, h * 0.14, max(1.2, base_r * 0.36), 1)
    scatter_ground_bits(c, bx, by + 1, base_r * 2.5 + 4, rng, leaf_colors=[bark.shadow, bark.mid], grass=moss, count=4)
    return c.to_image(shadow_rx_ratio=0.35, shadow_ry=3)
