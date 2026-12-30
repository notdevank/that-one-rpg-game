"""V4.2 Hand-Crafted Bushes & Botanical Ground Flora (Grounded shrubs, fanning grass, ribbed cacti!)."""

from __future__ import annotations

import math
import random

from PIL import Image

from palettes_v3 import ACCENTS, BARK, BarkRamp, FoliageRamp, RGB
from v4_engine import INK, Layer, draw_bark_tube, draw_leaf_cluster


def v4_bush(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    accent: RGB | None = None,
    snow: FoliageRamp | None = None,
    wild_shape: str = "round",
) -> tuple[Image.Image, dict[str, int]]:
    """Grounded lush overlapping scalloped shrub (NO awkward walking stick legs!)."""
    c = Layer(w, h)
    cx = w * 0.5
    by = h - 5.0
    cy = by - h * 0.26
    rx = w * 0.36
    ry = h * 0.32

    accent_mode = "blossoms" if (accent and accent in (ACCENTS["pink_petal"], ACCENTS["yellow_petal"], ACCENTS["coral_petal"], ACCENTS["lavender_petal"], ACCENTS["cactus_bloom"], ACCENTS["white_petal"])) else "berries"
    style = "oak" if wild_shape != "scrub" else "birch"

    if wild_shape == "wide":
        # Grounded base skirt sitting flush on soil!
        draw_leaf_cluster(c, cx, by - ry * 0.36, rx * 0.62, ry * 0.48, foliage, rng, tone="deep", style=style, snow=None, accent=None)
        draw_leaf_cluster(c, cx - rx * 0.44, by - ry * 0.38, rx * 0.56, ry * 0.52, foliage, rng, tone="shadow", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
        draw_leaf_cluster(c, cx + rx * 0.44, by - ry * 0.36, rx * 0.56, ry * 0.52, foliage, rng, tone="deep", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
        draw_leaf_cluster(c, cx - rx * 0.22, cy - ry * 0.22, rx * 0.56, ry * 0.58, foliage, rng, tone="light", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
        draw_leaf_cluster(c, cx + rx * 0.24, cy - ry * 0.14, rx * 0.48, ry * 0.50, foliage, rng, tone="mid", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
    elif wild_shape == "tall":
        draw_leaf_cluster(c, cx + rx * 0.16, by - ry * 0.42, rx * 0.58, ry * 0.56, foliage, rng, tone="shadow", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
        draw_leaf_cluster(c, cx - rx * 0.18, by - ry * 0.44, rx * 0.56, ry * 0.56, foliage, rng, tone="mid", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
        draw_leaf_cluster(c, cx - rx * 0.04, cy - ry * 0.56, rx * 0.50, ry * 0.58, foliage, rng, tone="hi", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
    else:
        draw_leaf_cluster(c, cx + rx * 0.26, by - ry * 0.40, rx * 0.58, ry * 0.56, foliage, rng, tone="shadow", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
        draw_leaf_cluster(c, cx - rx * 0.26, by - ry * 0.40, rx * 0.58, ry * 0.56, foliage, rng, tone="mid", style=style, snow=snow, accent=accent, accent_mode=accent_mode)
        draw_leaf_cluster(c, cx - rx * 0.06, cy - ry * 0.34, rx * 0.58, ry * 0.60, foliage, rng, tone="light", style=style, snow=snow, accent=accent, accent_mode=accent_mode)

    return c.to_image(shadow_rx_ratio=0.44, shadow_ry=2)


def v4_flower_clump(
    rng: random.Random,
    *,
    w: int,
    h: int,
    stem: FoliageRamp,
    petal_a: RGB,
    petal_b: RGB,
    count: int = 5,
    kind: str = "daisy",
) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 5.0

    leaves = Layer(w, h)
    for deg, llen in ((-158, 9), (-132, 8), (-50, 8), (-22, 9)):
        rad = math.radians(deg)
        for s in range(llen):
            t = s / llen
            lx = int(bx + math.cos(rad) * s)
            ly = int(by + math.sin(rad) * s * 0.65 - 1)
            leaves.set(lx, ly, stem.light if t > 0.5 and deg < -90 else stem.mid)
            if t < 0.7:
                leaves.set(lx, ly + 1, stem.shadow)
    leaves.outline(INK)
    c.composite(leaves)

    if kind == "lupine":
        hi_a = (min(255, petal_a[0] + 44), min(255, petal_a[1] + 44), min(255, petal_a[2] + 44))
        sh_a = (max(0, petal_a[0] - 58), max(0, petal_a[1] - 58), max(0, petal_a[2] - 48))
        for ox, sh in [(-6, 12), (0, 17), (6, 11)]:
            st = Layer(w, h)
            fx = int(bx + ox)
            for dy in range(sh):
                st.set(fx, int(by - dy), stem.mid if ox <= 0 else stem.shadow)
            for dy in range(int(sh * 0.35), sh + 1):
                rad_w = 2 if dy < sh * 0.8 else 1
                for dx in range(-rad_w, rad_w + 1):
                    if (dy + dx) % 2 == 0 or abs(dx) < rad_w:
                        col = hi_a if (dx < 0 and dy > sh * 0.65) else (petal_a if dx <= 0 else (petal_b if dy % 3 == 0 else sh_a))
                        st.set(fx + dx, int(by - dy), col)
            st.outline(INK)
            c.composite(st)
    else:
        st = Layer(w, h)
        heads: list[tuple[int, int, RGB]] = []
        n = min(4, max(3, count - 1))
        for i in range(n):
            f = (i / max(1, n - 1)) * 2.0 - 1.0
            fx = int(bx + f * (w * 0.24) + rng.uniform(-1, 1))
            fy = int(by - h * rng.uniform(0.36, 0.56) + abs(f) * 3)
            for s in range(12):
                t = s / 12.0
                sx = int(bx + (fx - bx) * (t * t))
                sy = int(by + (fy - by) * t)
                st.set(sx, sy, stem.mid if i < 2 else stem.shadow)
            heads.append((fx, fy, petal_a if i % 2 == 0 else petal_b))
        st.outline(INK)
        c.composite(st)

        for fx, fy, pc in heads:
            bl = Layer(w, h)
            sh_p = (max(0, pc[0] - 54), max(0, pc[1] - 54), max(0, pc[2] - 42))
            hi_p = (min(255, pc[0] + 42), min(255, pc[1] + 40), min(255, pc[2] + 34))
            for dx, dy, col in [
                (-1, -2, hi_p), (0, -2, hi_p), (1, -2, pc),
                (-2, -1, hi_p), (-1, -1, hi_p), (0, -1, pc), (1, -1, pc), (2, -1, sh_p),
                (-2, 0, pc), (-1, 0, pc), (1, 0, sh_p), (2, 0, sh_p),
                (-1, 1, sh_p), (0, 1, sh_p), (1, 1, sh_p),
            ]:
                bl.set(fx + dx, fy + dy, col)
            bl.set(fx, fy, ACCENTS["yellow_petal"] if pc != ACCENTS["yellow_petal"] else ACCENTS["coral_petal"])
            bl.outline(INK)
            c.composite(bl)

    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=2)


def v4_grass_tuft(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, blades: int = 7) -> tuple[Image.Image, dict[str, int]]:
    """Airy fanning grass blades with staggered curved arcs (NO solid square block!)."""
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 4.0
    n = min(6, max(4, blades - 1))
    # Draw each blade cleanly on its own layer so overlapping blades keep crisp separation!
    for i in range(n):
        f = (i / max(1, n - 1)) * 2.0 - 1.0
        x0 = bx + f * w * 0.24
        tx = bx + f * w * 0.44 + rng.uniform(-1, 1)
        ty = by - h * rng.uniform(0.46, 0.80) * (1.0 - abs(f) * 0.25)
        bl = Layer(w, h)
        steps = 14
        for s in range(steps):
            t = s / steps
            px = int(x0 + (tx - x0) * (t * t))
            py = int(by + (ty - by) * t)
            col = ramp.hi if (f < 0 and t > 0.72) else (ramp.light if t > 0.42 and f < 0.3 else (ramp.mid if t > 0.18 else ramp.shadow))
            bl.set(px, py, col)
        bl.outline(INK)
        c.composite(bl)
    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=2)


def v4_fern(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 4.0
    for deg in (-162, -126, -90, -54, -18):
        fl_l = Layer(w, h)
        rad = math.radians(deg + rng.uniform(-4, 4))
        fl = w * (0.42 if abs(deg + 90) > 25 else 0.36)
        ex = bx + math.cos(rad) * fl
        ey = by + math.sin(rad) * fl * 0.78
        cfx = (bx + ex) * 0.5
        cfy = (by + ey) * 0.5 - 3.5
        steps = int(fl * 1.4)
        for s in range(steps):
            t = s / max(1, steps)
            u = 1.0 - t
            px = u * u * bx + 2 * u * t * cfx + t * t * ex
            py = u * u * by + 2 * u * t * cfy + t * t * ey
            fl_l.set(int(px), int(py), ramp.shadow if t < 0.35 else ramp.mid)
            if s % 3 == 0 and 0.14 < t < 0.92:
                llen = max(2, int((1.0 - t * 0.52) * 4.5))
                nx, ny = -math.sin(rad), math.cos(rad)
                for k in range(1, llen + 1):
                    fl_l.set(int(px + nx * k), int(py + ny * k), ramp.light if deg < -80 else ramp.mid)
                    fl_l.set(int(px - nx * k), int(py - ny * k), ramp.mid if k == 1 else ramp.shadow)
        fl_l.outline(INK)
        c.composite(fl_l)
    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=2)


def v4_reeds(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, cattails: int = 2) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 4.0
    for i in range(5):
        f = (i / 4.0) * 2.0 - 1.0
        x0 = bx + f * w * 0.24
        tx = bx + f * w * 0.36 + rng.uniform(-1, 1)
        ty = by - h * rng.uniform(0.46, 0.78)
        bl = Layer(w, h)
        for s in range(18):
            t = s / 18.0
            bl.set(int(x0 + (tx - x0) * t * t), int(by + (ty - by) * t), ramp.light if i < 2 and t > 0.4 else (ramp.mid if i < 4 else ramp.shadow))
        bl.outline(INK)
        c.composite(bl)
    for k in range(cattails):
        cat = Layer(w, h)
        cx = int(bx + (k - (cattails - 1) * 0.5) * 6.5)
        top_y = int(by - h * rng.uniform(0.68, 0.84))
        for y in range(top_y - 3, int(by)):
            cat.set(cx, y, ramp.shadow)
        for y in range(top_y + 2, top_y + 10):
            for dx in (-1, 0, 1):
                cat.set(cx + dx, y, ACCENTS["cattail_hi"] if dx == -1 and y < top_y + 7 else ACCENTS["cattail"])
        cat.outline(INK)
        c.composite(cat)
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=2)


def v4_glowcap(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, count: int = 3, spotted: bool = False) -> tuple[Image.Image, dict[str, int]]:
    c = Layer(w, h)
    by = h - 5.0
    if count == 1:
        caps = [(w * 0.5, by, h * 0.52, w * 0.28)]
    elif count == 2:
        caps = [(w * 0.34, by, h * 0.40, w * 0.19), (w * 0.64, by, h * 0.54, w * 0.24)]
    else:
        caps = [(w * 0.25, by, h * 0.32, w * 0.15), (w * 0.52, by, h * 0.56, w * 0.23), (w * 0.77, by, h * 0.38, w * 0.16)]
    stem_bark = BarkRamp(outline=INK, deep=(120, 114, 100), shadow=(158, 152, 134), mid=(198, 192, 174), light=(228, 224, 206), hi=(246, 244, 232))

    for cx, base_y, ch, cr in caps:
        cap_y = base_y - ch
        draw_bark_tube(c, [(cx, base_y, max(1.5, cr * 0.28)), (cx + rng.uniform(-1.5, 1.5), base_y - ch * 0.5, max(1.2, cr * 0.22)), (cx, cap_y + 2, max(1.1, cr * 0.20))], stem_bark, rng, fissures=False)
        cap_l = Layer(w, h)
        ix0, ix1 = int(cx - cr - 1), int(cx + cr + 1)
        iy0, iy1 = int(cap_y - cr * 0.85), int(cap_y + cr * 0.40)
        for y in range(iy0, iy1 + 1):
            for x in range(ix0, ix1 + 1):
                dx = (x - cx) / max(1.0, cr)
                dy = (y - cap_y) / max(1.0, cr * 0.76)
                if dx * dx + dy * dy <= 1.0 and dy <= 0.36:
                    if dy > 0.14:
                        col = ramp.hi if (x % 2 == 0) else ramp.deep
                    elif dy < -0.35 and dx < 0.2:
                        col = ramp.hi
                    elif dy < 0.0 and dx < 0.35:
                        col = ramp.light
                    elif dx > 0.42:
                        col = ramp.shadow
                    else:
                        col = ramp.mid
                    cap_l.set(x, y, col)
        if spotted or cr >= 5.0:
            for ox, oy in [(-cr * 0.38, -cr * 0.28), (cr * 0.25, -cr * 0.42), (0, -cr * 0.10)]:
                sx, sy = int(cx + ox), int(cap_y + oy)
                if cap_l.filled(sx, sy):
                    cap_l.set(sx, sy, (248, 244, 228))
                    if cr >= 6.0 and cap_l.filled(sx + 1, sy):
                        cap_l.set(sx + 1, sy, (248, 244, 228))
        cap_l.outline(INK)
        c.composite(cap_l)
    return c.to_image(shadow_rx_ratio=0.44, shadow_ry=2)


def v4_cactus(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, style: str = "saguaro", bloom: bool = False) -> tuple[Image.Image, dict[str, int]]:
    """Ribbed cacti with clean continuous vertical grooves (zero diagonal/dotted stripe artifacts!)."""
    c = Layer(w, h)
    bx = w * 0.5
    by = h - 5.0
    stem = BarkRamp(outline=INK, deep=ramp.deep, shadow=ramp.shadow, mid=ramp.mid, light=ramp.light, hi=ramp.hi)

    def draw_bloom(tx: int, ty: int) -> None:
        blm = Layer(w, h)
        ac = ACCENTS["cactus_bloom"]
        for dx, dy in [(-1, 0), (1, 0), (0, -1), (0, 0), (-1, -1), (1, -1)]:
            blm.set(tx + dx, ty + dy, ac if (dx, dy) != (0, 0) else ACCENTS["yellow_petal"])
        blm.outline(INK)
        c.composite(blm)

    if style == "barrel":
        rx, ry = w * 0.30, h * 0.28
        cy = by - ry
        bl = Layer(w, h)
        for y in range(int(cy - ry - 1), int(cy + ry + 1)):
            for x in range(int(bx - rx - 1), int(bx + rx + 1)):
                dx = (x - bx) / max(1.0, rx)
                dy = (y - cy) / max(1.0, ry)
                if dx * dx + dy * dy <= 1.0:
                    # Meridian ribs curve naturally around barrel equator!
                    cur_w = max(0.2, math.sqrt(max(0.0, 1.0 - dy * dy)))
                    mer = dx / cur_w
                    rib = math.sin(mer * 9.2)
                    if rib < -0.62:
                        col = ramp.deep
                    elif dx < -0.22 and dy < 0.2:
                        col = ramp.hi if rib > 0.45 else ramp.light
                    elif dx < 0.32:
                        col = ramp.mid
                    else:
                        col = ramp.shadow
                    bl.set(x, y, col)
                    if abs(rib) > 0.94 and y % 4 == 0 and abs(mer) < 0.85:
                        bl.set(x, y, ACCENTS["cactus_spine"])
        bl.outline(INK)
        c.composite(bl)
        if bloom:
            draw_bloom(int(bx), int(cy - ry - 1))
    elif style == "prickly":
        pads = [(bx, by - 6, 6.2, 5.8), (bx - 6.5, by - 13, 5.0, 4.8), (bx + 6.0, by - 12, 4.8, 4.6), (bx + 1.0, by - 19, 4.2, 4.2)]
        for px, py, prx, pry in pads:
            pl = Layer(w, h)
            for y in range(int(py - pry - 1), int(py + pry + 1)):
                for x in range(int(px - prx - 1), int(px + prx + 1)):
                    dx = (x - px) / prx
                    dy = (y - py) / pry
                    if dx * dx + dy * dy <= 1.0:
                        col = ramp.hi if (dx < -0.35 and dy < -0.2) else (ramp.light if dx < 0.05 else (ramp.mid if dx < 0.45 else ramp.shadow))
                        pl.set(x, y, col)
            # Scattered organic spine specks (NOT diagonal stripes!)
            for _ in range(3):
                sx = int(px + rng.uniform(-prx * 0.55, prx * 0.55))
                sy = int(py + rng.uniform(-pry * 0.50, pry * 0.50))
                if pl.filled(sx, sy):
                    pl.set(sx, sy, ACCENTS["cactus_spine"])
            pl.outline(INK)
            c.composite(pl)
        if bloom:
            draw_bloom(int(bx + 1), int(by - 24))
    elif style == "agave":
        for i in range(-4, 5):
            al = Layer(w, h)
            rad = math.radians(-90 + i * 19)
            llen = w * (0.42 - abs(i) * 0.03)
            for s in range(int(llen * 1.4)):
                t = s / (llen * 1.4)
                px = int(bx + math.cos(rad) * llen * t)
                py = int(by + math.sin(rad) * llen * t)
                al.set(px, py, ramp.hi if i < -1 and t > 0.65 else (ramp.light if i < 0 else (ramp.mid if i < 2 else ramp.shadow)))
                if t < 0.58:
                    al.set(px + 1, py, ramp.shadow)
            al.outline(INK)
            c.composite(al)
    else:  # saguaro with clean continuous vertical ribs & edge spine ticks!
        br = max(3.0, w * 0.105)
        top_y = h * 0.16
        draw_bark_tube(c, [(bx, by, br), (bx, top_y, br * 0.92)], stem, rng, fissures=False, rib_mode=True)
        draw_bark_tube(c, [(bx - br * 0.5, by - h * 0.36, br * 0.66), (bx - w * 0.28, by - h * 0.38, br * 0.60), (bx - w * 0.28, by - h * 0.62, br * 0.54)], stem, rng, fissures=False, rib_mode=True)
        draw_bark_tube(c, [(bx + br * 0.5, by - h * 0.44, br * 0.64), (bx + w * 0.28, by - h * 0.46, br * 0.58), (bx + w * 0.28, by - h * 0.72, br * 0.52)], stem, rng, fissures=False, rib_mode=True)
        if bloom:
            draw_bloom(int(bx), int(top_y - br))

    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=2)
