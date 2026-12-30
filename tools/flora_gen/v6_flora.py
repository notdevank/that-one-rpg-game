"""V5 undergrowth: bushes, flowers, grasses, ferns, reeds, fungi/glowcaps, cacti.

Built from the same clean primitives as the trees: flat 5-tone ramps, a single ink silhouette,
leaf-clump clouds shaded by rim-distance bands, visible individual leaves, grass skirts and
soft contact shadows.
"""

from __future__ import annotations

import math
import random
from typing import Sequence

import numpy as np

from palettes_v5 import ACCENTS, BARK, FOLIAGE, FoliageRamp, RGB
from v6_engine import Canvas, TAU, shift_mask
from v6_leaves import (fallen_leaves, foliage_sprays, grass_tuft, leaf, leaf_detail_pass, leaf_puff, leaf_spray, pebble, ribbon_leaf)
from v6_trees import accent_ramp, stamp_berries, stamp_blossoms, stamp_flower, snow_caps, tint, _paddle_leaf


# ---------------------------------------------------------------------------
# little curve helpers
# ---------------------------------------------------------------------------
def qb(p0: tuple[float, float], pc: tuple[float, float], p1: tuple[float, float], n: int = 6) -> list[tuple[float, float]]:
    out = []
    for i in range(n):
        t = i / (n - 1)
        out.append((
            (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * pc[0] + t * t * p1[0],
            (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * pc[1] + t * t * p1[1],
        ))
    return out


def x_at_y(pts: Sequence[tuple[float, float]], y: float) -> float:
    best = pts[-1][0]
    best_d = 1e9
    for i in range(len(pts) - 1):
        x0, y0 = pts[i]
        x1, y1 = pts[i + 1]
        dy = y1 - y0
        if abs(dy) < 1e-6:
            continue
        t = (y - y0) / dy
        if 0.0 <= t <= 1.0:
            d = abs(y - (y0 + t * dy))
            if d < best_d:
                best_d = d
                best = x0 + (x1 - x0) * t
    return best


def disc_mask(cv: Canvas, x: float, y: float, rx: float, ry: float) -> np.ndarray:
    return ((cv.X - x) / max(rx, 0.4)) ** 2 + ((cv.Y - y) / max(ry, 0.4)) ** 2 <= 1.0


# ---------------------------------------------------------------------------
# BUSHES
# ---------------------------------------------------------------------------
def bush(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, shape: str = "round", accent: RGB | None = None,
         accent_mode: str | None = None, accent_count: int = 0, snow: FoliageRamp | None = None,
         leaves: int | None = None, grass: FoliageRamp | None = None, moss: FoliageRamp | None = None) -> tuple:
    cv = Canvas(w, h, 0, margin=13, bottom=8, top_extra=7, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 3)
    rx = 0.455 * w
    ry = 0.62 * H
    if shape == "wide":
        rx, ry = 0.46 * w, 0.54 * H
    elif shape == "tall":
        rx, ry = 0.41 * w, 0.64 * H
    elif shape == "scrub":
        rx, ry = 0.455 * w, 0.50 * H
    ccy = base - 0.55 * ry - 0.6
    ccx = cx
    back = [(-0.52, 0.14, 0.34, 0.42, 1), (0.00, 0.22, 0.38, 0.40, 1), (0.52, 0.14, 0.34, 0.42, 1),
            (-0.72, -0.10, 0.26, 0.36, 1), (0.72, -0.08, 0.26, 0.36, 1)]
    front = [(-0.36, -0.26, 0.36, 0.42, 2), (0.28, -0.30, 0.36, 0.42, 2), (0.58, -0.02, 0.30, 0.36, 2),
             (-0.60, 0.02, 0.30, 0.36, 2), (0.02, 0.06, 0.38, 0.42, 2), (0.04, -0.46, 0.34, 0.38, 2)]
    brows = [(-0.34, -0.48, 0.26, 0.24, 3), (0.06, -0.62, 0.24, 0.20, 4), (0.34, -0.42, 0.20, 0.18, 4)]
    if shape == "scrub":
        back = back[:3]
        front = front[:4] + [front[5]]
        brows = brows[:2]
    elif shape == "tall":
        front = front + [(0.0, -0.64, 0.28, 0.30, 2), (-0.08, -0.84, 0.22, 0.22, 3)]
        brows = brows[:2]
    elif shape == "wide":
        back = back + [(-0.86, 0.06, 0.22, 0.32, 1), (0.86, 0.06, 0.22, 0.32, 1)]
    spots: list[tuple[float, float, float, float, int]] = []
    for part_idx, items in enumerate((back, front, brows)):
        for (fx, fy, rxf, ryf, body) in items:
            x = ccx + (fx + rng.uniform(-0.025, 0.025)) * rx
            y = ccy + (fy + rng.uniform(-0.025, 0.025)) * ry
            rxi = rxf * rx * rng.uniform(0.94, 1.06)
            ryi = ryf * ry * rng.uniform(0.94, 1.06)
            is_brow = body >= 4
            cv.paint_cloud(x, y, rxi, ryi, ramp, body=body, style="clump" if is_brow else "round", rng=rng,
                           occl=1 if is_brow else 2, occl_steps=1 if part_idx == 0 else 2,
                           arcs=2 if (part_idx == 0 or is_brow) else 3, tips=1 if part_idx != 1 else 2)
            spots.append((x, y, rxi, ryi, body))
    # visible leaves
    # V6: same bush footprint, finer leaf clusters (smaller shingles, more of them, smaller rim nibs)
    leaf_detail_pass(cv, rng, spots, ramp, px_per_item=78.0, min_dist=5.2, puff_ratio=0.82, size=4.2,
                     rim=True, rim_px=74.0, rim_len=4.2, rim_min_dist=3.0, puff_min_r=2.7, puff_max_r=4.2)
    if snow is not None:
        snow_caps(cv, rng, spots, snow, coverage=0.74)
    if accent is not None and accent_count > 0:
        if accent_mode == "blossoms":
            stamp_blossoms(cv, rng, spots, accent, accent_count, rmin=1.9, rmax=2.9)
        else:
            stamp_berries(cv, rng, spots, accent, accent_count, scale=0.95)
    # base dressing: low grass & leafy sprigs around the root line
    g = grass or ramp
    for side in (-1, 1):
        grass_tuft(cv, cx + side * rx * rng.uniform(0.62, 0.80), base, max(3.0, h * 0.16), g, rng, blades=4, spread=0.68, width=1.05, tone=2)
    grass_tuft(cv, cx + rng.uniform(-0.1, 0.1) * rx, base, max(2.6, h * 0.11), g, rng, blades=4, spread=0.8, width=1.0, tone=1)
    if moss is not None:
        cv.paint_cloud(cx + rng.uniform(-0.2, 0.2) * rx, base - 1.6, rx * 0.34, 2.4, moss, body=2, style="clump", rng=rng, occl=1, occl_steps=1, arcs=1, tips=0, bubbles=3)
    return cv.finish()


# ---------------------------------------------------------------------------
# FLOWERS (daisy clumps, tall lupine spikes, hanging bells)
# ---------------------------------------------------------------------------
def flower_clump(rng: random.Random, w: int, h: int, stem_ramp: FoliageRamp, petal_a: RGB, petal_b: RGB, *,
                 kind: str = "daisy", count: int = 3, petals: int = 6, leaf_count: int = 4) -> tuple:
    cv = Canvas(w, h, 0, margin=11, bottom=8, top_extra=8, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 4)
    # basal rosette of pointed leaves
    for i in range(leaf_count):
        side = -1 if i % 2 == 0 else 1
        a = -math.pi / 2 + side * rng.uniform(0.40, 1.22)
        ln = H * rng.uniform(0.15, 0.27) * (0.8 + 0.25 * (w / 28.0))
        leaf(cv, cx + side * rng.uniform(0.0, 1.6), base, a, ln, 1.55, stem_ramp, 2 if side < 0 else 1, occl=1, stem=True)
    if kind == "daisy":
        n = max(1, count)
        # bigger blooms in front / lower, smaller higher
        order = list(range(n))
        rng.shuffle(order)
        for i in order:
            fx = (-0.5 + (i + 0.5) / n) * 0.62 + rng.uniform(-0.07, 0.07)
            bx = cx + fx * w
            top = H * (rng.uniform(0.54, 0.74) if i % 2 == 0 else rng.uniform(0.40, 0.56))
            by = base - top
            sx = cx + fx * w * 0.18
            pts = qb((sx, base - 1), (bx + (sx - bx) * 0.34, (base + by) * 0.5 - 1.6), (bx, by), 5)
            ribbon_leaf(cv, pts, [1.3] * 5, stem_ramp, 2, rib=False, occl=1)
            r = rng.uniform(3.3, 4.1) * min(1.08, w / 27.0)
            stamp_flower(cv, rng, bx, by, r, petal_a, petal_b, petals=petals if petals else 6, rot=rng.uniform(0, TAU))
            # tiny calyx leaves under the bloom
            leaf(cv, bx - 1.0, by + r * 0.50, 0.55, 2.7, 1.1, stem_ramp, 1, rib=False, occl=0)
            leaf(cv, bx + 1.0, by + r * 0.50, math.pi - 0.55, 2.7, 1.1, stem_ramp, 2, rib=False, occl=0)
    elif kind == "spike":
        n_sp = 1 if count <= 4 else rng.choice((2, 2, 3))
        for i in range(n_sp):
            fx = (-0.3 + 0.6 * (i + 0.5) / n_sp) + rng.uniform(-0.07, 0.07)
            bx = cx + fx * w * 0.52
            top = base - H * rng.uniform(0.84, 0.94)
            pts = qb((cx + fx * w * 0.30, base - 1), (bx + (cx - bx) * 0.15, (base + top) * 0.5), (bx, top), 7)
            ribbon_leaf(cv, pts, [1.6] * 7, stem_ramp, 2, rib=False, occl=1)
            # blossoms alternating up the top half of the spike (lit from upper-left)
            base_p = accent_ramp(petal_a)
            top_l = accent_ramp(tint(petal_a, 0.22))
            yy, xx = np.mgrid[0:cv.H, 0:cv.W]
            bl = max(7, int((base - top) * 0.56 / 2.7))
            for j in range(bl):
                f = j / max(1, bl - 1)
                y_i = base - (base - top) * (0.42 + 0.54 * f)
                x_i = x_at_y(pts, y_i) + (2.5 if j % 2 == 0 else -2.5) * (1.05 - 0.50 * f)
                r = 2.35 + 1.15 * (1.0 - 0.40 * f)
                rp = top_l if f > 0.55 else base_p
                m = ((xx - x_i) / (r * 1.28)) ** 2 + ((yy - y_i) / (r * 0.92)) ** 2 <= 1.0
                cv.occlude(m, depth=1, steps=1)
                cv.write(m, rp.mid)
                hi = m & (((xx - (x_i - 0.8)) / (r * 0.66)) ** 2 + ((yy - (y_i - 0.8)) / (r * 0.55)) ** 2 <= 1.0)
                cv.write(hi, rp.hi)
                lo = m & (((xx - (x_i + 1.0)) / (r * 0.66)) ** 2 + ((yy - (y_i + 1.0)) / (r * 0.56)) ** 2 <= 1.0)
                cv.write(lo & ~hi, rp.shadow)
            # tip bud
            leaf(cv, bx, top, -math.pi / 2, 3.4, 1.35, top_l, 3, rib=False, occl=0)
    elif kind == "bell":
        n = max(2, count)
        brow = accent_ramp(petal_a)
        yy, xx = np.mgrid[0:cv.H, 0:cv.W]
        for i in range(n):
            fx = (-0.42 + 0.84 * (i + 0.5) / n) + rng.uniform(-0.05, 0.05)
            bx = cx + fx * w * 0.58
            top = base - H * rng.uniform(0.76, 0.92)
            pts = qb((cx + fx * w * 0.22, base - 1), (bx + (cx - bx) * 0.2, (base + top) * 0.5 - 2), (bx, top), 6)
            ribbon_leaf(cv, pts, [1.35] * 6, stem_ramp, 2, rib=False, occl=1)
            for j in range(rng.choice((2, 2, 3))):
                t = 0.46 + 0.15 * j
                y_i = base - (base - top) * min(1.0, t) + 1.5
                x_i = x_at_y(pts, base - (base - top) * min(1.0, t)) + (3.8 if j % 2 == 0 else -3.8) * (0.80 + 0.15 * j)
                leaf(cv, x_i, y_i, 0.42 if j % 2 == 0 else math.pi - 0.42, 2.7, 1.0, stem_ramp, 1, rib=False, occl=0)
                # hanging bell: plump body + flared lip
                m = ((xx - x_i) / 2.75) ** 2 + ((yy - (y_i + 2.9)) / 3.0) ** 2 <= 1.0
                m |= ((xx - x_i) / 3.35) ** 2 + ((yy - (y_i + 4.7)) / 1.3) ** 2 <= 1.0
                cv.occlude(m, depth=1, steps=1)
                cv.write(m, brow.mid)
                cv.write(m & (((xx - (x_i - 0.9)) / 1.2) ** 2 + ((yy - (y_i + 2.1)) / 1.6) ** 2 <= 1.0), brow.hi)
                cv.write(m & (((xx - (x_i + 1.4)) / 1.2) ** 2 + ((yy - (y_i + 3.9)) / 1.8) ** 2 <= 1.0), brow.shadow)
    # grounding grass
    grass_tuft(cv, cx, base, max(3.0, h * 0.14), stem_ramp, rng, blades=4, spread=0.72, width=1.0, tone=1)
    return cv.finish()


# ---------------------------------------------------------------------------
# GRASS TUFTS
# ---------------------------------------------------------------------------
def grass(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, blades: int = 7, heads: int = 0,
          seed_ramp: RGB | None = None) -> tuple:
    cv = Canvas(w, h, 0, margin=11, bottom=8, top_extra=7, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 4)
    # base mound
    grass_tuft(cv, cx - 0.16 * w, base, H * 0.26, ramp, rng, blades=4, spread=0.85, width=1.15, tone=1)
    grass_tuft(cv, cx + 0.17 * w, base, H * 0.22, ramp, rng, blades=4, spread=0.85, width=1.1, tone=1)
    # tall back blades, mid blades, bright front blades
    layers = [
        (max(2, blades // 3), 1, 0.94, 0.34),
        (max(2, blades // 3), 2, 0.74, 0.62),
        (max(1, blades - 2 * (blades // 3)), 2, 0.48, 0.86),
    ]
    tip_bank = []
    for li, (cnt, tone, hfrac, fan) in enumerate(layers):
        for i in range(cnt):
            f = (-1 + 2 * (i + 0.5) / cnt) * fan + rng.uniform(-0.08, 0.08)
            ang = -math.pi / 2 + f * 0.95
            ln = H * hfrac * (1.0 - 0.22 * abs(f) / max(0.5, fan)) * rng.uniform(0.86, 1.06)
            bx = cx + f * w * 0.14
            tipx = bx + f * w * 0.44
            tipx = max(cx - 0.47 * w, min(cx + 0.47 * w, tipx))
            tipy = base - ln
            ctrl = (bx + f * w * 0.18, base - ln * 0.66)
            pts = qb((bx, base - 0.5), ctrl, (tipx, tipy), 6)
            widths = [1.55, 1.5, 1.36, 1.18, 0.95, 0.58]
            t = tone + (1 if f < -0.05 else 0) - (1 if (li == 0 and f > 0.1) else 0)
            ribbon_leaf(cv, pts, widths, ramp, max(0, min(3, t)), rib=False, occl=1)
            tip_bank.append((tipx, tipy, ln, abs(f)))
    if heads > 0 and seed_ramp is not None:
        sr = accent_ramp(seed_ramp)
        yy, xx = np.mgrid[0:cv.H, 0:cv.W]
        picks = sorted(tip_bank, key=lambda t: -t[2])[:heads]
        for (tx, ty, ln, af) in picks:
            # seed head: two staggered grains + awn
            for j in range(2):
                gx = tx + (0.8 if j == 0 else -0.9)
                gy = ty + 0.6 + j * 2.4
                m = ((xx - gx) / 1.45) ** 2 + ((yy - gy) / 2.1) ** 2 <= 1.0
                cv.write(m, sr.mid)
                cv.write(m & (((xx - (gx - 0.55)) / 0.8) ** 2 + ((yy - (gy - 0.7)) / 1.1) ** 2 <= 1.0), sr.hi)
                cv.write(m & (((xx - (gx + 0.7)) / 0.7) ** 2 + ((yy - (gy + 0.8)) / 1.1) ** 2 <= 1.0), sr.shadow)
            leaf(cv, tx, ty - 2.0, -math.pi / 2 + (0.25 if tx > cx else -0.25), 3.2, 0.62, ramp, 2, rib=False, occl=0)
    return cv.finish()


# ---------------------------------------------------------------------------
# FERNS
# ---------------------------------------------------------------------------
def fern(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, fronds: int = 6) -> tuple:
    cv = Canvas(w, h, 0, margin=11, bottom=8, top_extra=7, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 4)
    specs = []
    for i in range(fronds):
        f = ((i + 0.5) / fronds) * 2.0 - 1.0
        side = -1 if f < 0 else 1
        af = abs(f)
        reach = w * (0.14 + 0.32 * af) * rng.uniform(0.86, 1.10)
        height = H * (0.96 - 0.28 * af) * rng.uniform(0.92, 1.08)
        specs.append((af, side, reach, height, f))
    specs.sort(key=lambda t: -t[0])  # outer low fronds first (darker), inner upright ones last (lit)
    for k, (af, side, reach, height, f) in enumerate(specs):
        body = 1 if k < max(1, fronds // 2) else 2
        tip = (cx + side * reach, base - height * 0.42)
        tipx = max(cx - 0.46 * w, min(cx + 0.46 * w, tip[0]))
        tip = (tipx, tip[1])
        ctrl = (cx + side * reach * 0.46, base - height * 1.22)
        pts = qb((cx + side * 0.02 * w, base - 1), ctrl, tip, 10)
        # rachis (spine)
        r_w = [1.25 - 0.05 * i for i in range(10)]
        ribbon_leaf(cv, pts, r_w, ramp, min(3, body + 1), rib=False, occl=1)
        # pinnae along the rachis, length peaking at 35% then tapering to the tip
        n_pin = max(5, int((sum(math.dist(pts[i], pts[i + 1]) for i in range(9))) / 2.4))
        for j in range(n_pin):
            s = 0.12 + 0.86 * j / max(1, n_pin - 1)
            fi = s * 9
            idx = min(8, int(fi))
            frac = fi - idx
            px = pts[idx][0] + (pts[idx + 1][0] - pts[idx][0]) * frac
            py = pts[idx][1] + (pts[idx + 1][1] - pts[idx][1]) * frac
            tx, ty = pts[idx + 1][0] - pts[idx][0], pts[idx + 1][1] - pts[idx][1]
            tl = math.hypot(tx, ty) or 1.0
            tx, ty = tx / tl, ty / tl
            nx, ny = -ty, tx
            prof = 0.34 + 0.66 * math.sin(math.pi * min(1.0, s * 1.04) ** 0.85)
            pl = max(2.2, H * 0.36 * prof * (0.9 + 0.15 * (1 - af)))
            for sside, tone in ((-1, min(3, body + 1)), (1, max(0, body - 0))):
                ex = px + (nx * sside * 0.88 + tx * 0.30) * pl
                ey = py + (ny * sside * 0.88 + ty * 0.30) * pl + 0.7
                leaf(cv, px, py, math.atan2(ey - py, ex - px), pl, 1.5, ramp, tone, rib=False, occl=1)
    grass_tuft(cv, cx, base, H * 0.18, ramp, rng, blades=4, spread=0.75, width=1.0, tone=1)
    return cv.finish()


# ---------------------------------------------------------------------------
# REEDS / CATTAILS
# ---------------------------------------------------------------------------
def reeds(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, heads: int = 2, cattail: bool = True,
          head_color: RGB = ACCENTS["cattail"], leaves: int = 5) -> tuple:
    cv = Canvas(w, h, 0, margin=11, bottom=8, top_extra=8, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 4)
    # arching blade leaves
    for i in range(leaves):
        side = -1 if i % 2 == 0 else 1
        f = rng.uniform(0.35, 1.0)
        ln = H * rng.uniform(0.56, 0.84)
        x0 = cx + side * rng.uniform(0.5, 2.6)
        tipx = max(cx - 0.46 * w, min(cx + 0.46 * w, x0 + side * w * (0.30 + 0.14 * f)))
        pts = qb((x0, base - 0.5), (x0 + side * w * 0.16 * (0.6 + 0.4 * f), base - ln * 1.14), (tipx, base - ln * 0.46), 7)
        widths = [1.95, 1.9, 1.75, 1.55, 1.3, 1.02, 0.6]
        ribbon_leaf(cv, pts, widths, ramp, 2 if i % 3 else 1, rib=False, occl=1)
    # stems + cattail heads
    for i in range(max(1, heads)):
        fx = (-0.3 + 0.6 * (i + 0.5) / max(1, heads)) + rng.uniform(-0.07, 0.07)
        x = cx + fx * w * 0.46
        top = base - H * rng.uniform(0.80, 0.94)
        pts = qb((cx + fx * w * 0.22, base - 0.5), (x + (cx - x) * 0.2, (base + top) * 0.5), (x, top), 6)
        ribbon_leaf(cv, pts, [1.3] * 6, ramp, 2, rib=False, occl=1)
        if cattail:
            hy = top + H * 0.095
            hr = accent_ramp(head_color)
            hl = H * 0.085
            yy, xx = np.mgrid[0:cv.H, 0:cv.W]
            m = ((xx - x) / 2.15) ** 2 + ((yy - hy) / hl) ** 2 <= 1.0
            cv.occlude(m, depth=1, steps=1)
            cv.write(m, hr.mid)
            cv.write(m & ~shift_mask(m, -1, 0), hr.shadow)
            cv.write(m & ~shift_mask(m, 1, 0), hr.hi)
            cv.write(m & (yy <= hy - hl * 0.55), hr.light)
            # spike above the head
            ribbon_leaf(cv, [(x, hy - hl * 1.05), (x + 0.4, hy - hl * 1.75)], [1.0, 0.55], ramp, 2, rib=False, occl=0)
    grass_tuft(cv, cx, base, H * 0.16, ramp, rng, blades=5, spread=0.7, width=1.1, tone=1)
    return cv.finish()


# ---------------------------------------------------------------------------
# GLOWCAPS & TOADSTOOLS
# ---------------------------------------------------------------------------
def glowcap(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, count: int = 2, spotted: bool = True,
            glow: bool = False, stem_ramp: FoliageRamp | None = None) -> tuple:
    cv = Canvas(w, h, 0, margin=11, bottom=8, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 4)
    stem_ramp = stem_ramp or FOLIAGE["stem_cream"]
    if count <= 1:
        specs = [(0.0, 1.0, 0)]
    elif count == 2:
        specs = [(-0.26, 0.66, 1), (0.14, 1.0, 0)]
    else:
        specs = [(-0.40, 0.58, 1), (0.40, 0.64, 1), (0.02, 1.0, 0), (0.18, 0.44, 1)]
    yy, xx = np.mgrid[0:cv.H, 0:cv.W]
    for (fx, sc, back) in specs:
        x = cx + fx * w * 0.72
        cap_w = min(w * 0.42, h * 0.50) * sc
        cap_h = cap_w * 0.62
        stem_h = H * (0.50 if count == 1 else 0.44) * (0.86 + 0.14 * sc) * (1.0 if sc > 0.8 else 0.74)
        stem_top = base - stem_h
        sx = x - (1.4 if fx > 0.04 else -1.4 if fx < -0.04 else 0.4) * sc
        pts = [(x, base + 0.4, 2.6 * sc + 0.7), (x + (sx - x) * 0.4, base - stem_h * 0.5, 2.1 * sc + 0.55), (sx, stem_top + 1.5, 1.9 * sc + 0.5)]
        cv.paint_tube(pts, stem_ramp, steps=8, plates=0, cracks=0, ridge=False, rng=rng, bands=[-0.55, -0.1, 0.35, 0.75],
                      tone_floor=0, tone_cap=4, occl=2 if back else 0)
        # little skirt ring on the stem
        if sc > 0.8:
            yy_r = stem_top + stem_h * 0.28
            ring = ((xx - (x + (sx - x) * 0.45)) / (2.9 * sc + 0.6)) ** 2 + ((yy - yy_r) / 1.6) ** 2 <= 1.0
            cv.darken(ring & cv.op, 1)
            cv.write(ring & ~shift_mask(ring, 0, -1) & cv.op, stem_ramp.tones[3])
        # cap: flat-bottomed dome
        cap_cy = stem_top - cap_h * 0.30
        cv.paint_cloud(sx, cap_cy, cap_w, cap_h, ramp, body=2, style="wide", rng=rng, occl=2, occl_steps=2, arcs=2,
                       tips=0, flat_bottom=stem_top + 1.2, hi_scale=0.40, sh_scale=0.26)
        # gills under the cap (1–2px dark lip + radial ticks)
        lip = ((xx - sx) / (cap_w * 0.74)) ** 2 + ((yy - (stem_top + 1.1)) / 1.9) ** 2 <= 1.0
        lip &= yy >= stem_top
        cv.write(lip, ramp.deep)
        # bright underside ticks
        for gx in (-0.42, -0.18, 0.08, 0.32):
            px = sx + gx * cap_w
            if abs(px - sx) > 2.2:
                cv.write(lip & (np.abs(xx - px) < 0.6), ramp.shadow)
        # cap spots (grouped, never scattered)
        if spotted:
            n_sp = 3 if sc > 0.8 else 2
            for j in range(n_sp):
                ang = -math.pi * 0.5 + (-0.85 + 1.55 * (j + 0.5) / n_sp) + rng.uniform(-0.1, 0.1)
                rr = rng.uniform(0.34, 0.66)
                px = sx + math.cos(ang) * cap_w * rr
                py = cap_cy + math.sin(ang) * cap_h * rr * 0.86
                r = max(1.15, 2.15 * sc * rng.uniform(0.82, 1.12))
                m = ((xx - px) ** 2 + (yy - py) ** 2 <= r * r) & (yy <= stem_top - 0.8)
                cv.write(m, ramp.hi)
                m2 = m & (((xx - (px - 0.7)) / (r * 0.6)) ** 2 + ((yy - (py - 0.7)) / (r * 0.55)) ** 2 <= 1.0)
                cv.write(m2, ramp.light)
        if glow:
            for j in range(2 if sc > 0.8 else 1):
                px = int(round(sx + rng.uniform(-cap_w * 1.0, cap_w * 1.0)))
                py = int(round(cap_cy - cap_h * rng.uniform(0.85, 1.25)))
                if 2 <= px < cv.W - 3 and 2 <= py < cv.H - 3:
                    m = np.zeros((cv.H, cv.W), bool)
                    m[py : py + 2, px : px + 2] = True
                    cv.write(m, ramp.hi)
                    m2 = np.zeros((cv.H, cv.W), bool)
                    m2[py + 2, px - 1 : px + 1] = True
                    cv.write(m2, ramp.light)
    grass_tuft(cv, cx, base, max(2.8, H * 0.15), FOLIAGE["grass_meadow"] if not glow else ramp, rng, blades=4, spread=0.78, width=1.0, tone=1)
    return cv.finish()


# ---------------------------------------------------------------------------
# CACTI & SUCCULENTS
# ---------------------------------------------------------------------------
def rib_tube(cv: Canvas, pts: Sequence[tuple[float, float, float]], ramp: FoliageRamp, rng: random.Random, *,
             rib_fracs: Sequence[float] = (-0.48, 0.02, 0.50), occl: int = 0, spines: bool = True,
             spine_color: RGB = ACCENTS["cactus_spine"]) -> None:
    """Cactus column: tube band-shading + continuous vertical ribs and crisp edge spines."""
    mesh = cv.paint_tube(pts, ramp, steps=12, plates=0, cracks=0, ridge=False, rng=rng, occl=occl, return_mesh=True)
    if mesh is None:
        return
    ys, xs = mesh.ys, mesh.xs
    if len(xs) == 0:
        return
    u = mesh.u[ys, xs]
    s = mesh.s[ys, xs]
    L = max(1.0, mesh.length)
    cols = np.array(ramp.tones, np.uint8)
    rgb = cv.rgb
    for rf in rib_fracs:
        groove = np.abs(u - rf) < 0.055
        rgb[ys[groove], xs[groove]] = cols[0]
        sh = (u - rf > 0.055) & (u - rf < 0.24) & (u < 0.30)
        rgb[ys[sh], xs[sh]] = cols[3]
    if spines:
        # spine ticks along the silhouette every ~2.4px of length
        slot = np.floor(s * L / 2.4 + 0.0001).astype(np.int32)
        edge = (np.abs(u) > 0.86) & ((slot % 2) == 0)
        # tiny 1px spine poking outward? keep inside the silhouette: bright cream ticks
        rgb[ys[edge], xs[edge]] = np.array(spine_color, np.uint8)
    # areole dots down the ribs (2px clusters every ~7px)
    slot2 = np.floor(s * L / 7.0).astype(np.int32)
    for rf in rib_fracs:
        sel = (np.abs(u - rf + 0.12) < 0.045) & ((slot2 % 2) == 0)
        rgb[ys[sel], xs[sel]] = cols[min(4, 3)]


def saguaro(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, arms: int = 1, bloom: bool = False) -> tuple:
    cv = Canvas(w, h, 0, margin=13, bottom=8, top_extra=9, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 4)
    tr = max(3.3, 0.112 * w)
    tx = cx + rng.uniform(-0.03, 0.03) * w
    top_y = base - H * rng.uniform(0.80, 0.86)
    arm_specs = []
    if arms >= 1:
        arm_specs.append((-1, 0.40, 0.27, 0.62, 1.0))
    if arms >= 2:
        arm_specs.append((1, 0.50, 0.29, 0.71, 1.0))
    if arms >= 3:
        arm_specs.append((1, 0.30, 0.20, 0.50, 0.86))
    arm_tips = []
    for side, att, reachf, topf, sc in arm_specs:
        ay = base - H * att
        ax0 = tx + side * tr * 0.45
        ex = cx + side * (0.30 * w + 0.06 * w)
        ey = base - H * topf
        at = max(2.1, tr * 0.68 * sc)
        pts = [(ax0, ay, at), (ax0 + side * w * 0.11, ay + 1.0, at * 0.96), (ex, ay - H * 0.035, at * 0.94), (ex, ey, at * 0.92)]
        rib_tube(cv, pts, ramp, rng, rib_fracs=(-0.42, 0.08, 0.54))
        arm_tips.append((ex, ey, sc))
    trunk_pts = [(tx, base + 0.5, tr), (tx + 0.01 * w, base - H * 0.16, tr * 0.97), (tx - 0.012 * w, base - H * 0.36, tr * 0.95),
                 (tx + 0.006 * w, base - H * 0.56, tr * 0.94), (tx, base - H * 0.70, tr * 0.93), (tx, top_y, tr * 0.80)]
    rib_tube(cv, trunk_pts, ramp, rng, rib_fracs=(-0.48, 0.0, 0.48), occl=2)
    if bloom:
        stamp_flower(cv, rng, tx + 0.4, top_y - 1.2, 2.9, ACCENTS["cactus_bloom"], ACCENTS["yellow_petal"], petals=5, rot=0.3)
        for (ex, ey, sc) in arm_tips[:1]:
            stamp_flower(cv, rng, ex + 0.3, ey - 0.8, 2.2, ACCENTS["cactus_bloom"], ACCENTS["yellow_petal"], petals=5, rot=0.5)
    grass_tuft(cv, tx, base, max(3.0, H * 0.09), ramp, rng, blades=4, spread=0.7, width=1.0, tone=1)
    return cv.finish()


def prickly(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, bloom: bool = False, pads: int = 4) -> tuple:
    cv = Canvas(w, h, 0, margin=13, bottom=8, top_extra=8, rng=rng)
    cx, base = cv.cx, cv.base_y
    # pads laid out bottom -> top: (fx, height fraction above base, rxf of w, ryf of h, body)
    spec_all = [
        (0.02, 0.24, 0.30, 0.30, 2),
        (-0.25, 0.47, 0.24, 0.24, 2),
        (0.25, 0.46, 0.23, 0.23, 1),
        (-0.08, 0.68, 0.25, 0.24, 2),
        (0.17, 0.72, 0.21, 0.20, 1),
    ][: max(2, pads)]
    spots = []
    for (fx, hf, rxf, ryf, body) in spec_all:
        x = cx + fx * w
        y = base - hf * h
        rx = rxf * w
        ry = ryf * h
        cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="clump", bubbles=2, rng=rng, occl=2, occl_steps=2, arcs=2, tips=1,
                       hi_scale=0.36, sh_scale=0.28)
        spots.append((x, y, rx, ry, body))
        # spine clusters: short pale spurs grouped along the lit rim and face
        for _ in range(5 if body >= 2 else 3):
            ang = rng.uniform(-math.pi * 0.95, 0.20)
            rr = rng.uniform(0.55, 0.92)
            sx_ = x + math.cos(ang) * rx * rr
            sy_ = y + math.sin(ang) * ry * rr
            leaf(cv, sx_, sy_, ang + rng.uniform(-0.5, 0.5), 2.1, 0.62, ramp, 3, rib=False, occl=0)
        # tiny areole dots
        for _ in range(3):
            px = int(round(x + rng.uniform(-0.5, 0.4) * rx))
            py = int(round(y + rng.uniform(-0.45, 0.4) * ry))
            if 0 <= px < cv.W and 0 <= py < cv.H and cv.op[py, px]:
                cv.rgb[py, px] = ACCENTS["cactus_spine"]
    if bloom:
        tx, ty, trx, try_, _ = spots[-1]
        stamp_flower(cv, rng, tx + 0.2, ty - try_ * 0.42, 3.1, ACCENTS["cactus_bloom"], ACCENTS["yellow_petal"], petals=6, rot=0.2)
    grass_tuft(cv, cx, base, max(2.6, h * 0.12), ramp, rng, blades=4, spread=0.75, width=1.0, tone=1)
    return cv.finish()


def barrel(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, bloom: bool = False) -> tuple:
    cv = Canvas(w, h, 0, margin=13, bottom=8, top_extra=9, rng=rng)
    cx, base = cv.cx, cv.base_y
    rx = 0.43 * w
    ry = 0.42 * h
    cy = base - ry * 0.96
    mask = cv.paint_cloud(cx, cy, rx, ry, ramp, body=2, style="round", rng=rng, occl=0, arcs=3, tips=0, flat_bottom=base,
                          hi_scale=0.34, sh_scale=0.30)
    yy, xx = np.mgrid[0:cv.H, 0:cv.W]
    # vertical ribs: dark groove with a lit shoulder on the sunlit side
    for f in (-0.74, -0.46, -0.18, 0.12, 0.42, 0.70):
        groove = np.zeros_like(mask)
        for y in range(int(cy - ry) - 1, int(base) + 1):
            if 0 <= y < cv.H:
                dy = (y - cy) / ry
                if abs(dy) <= 1.02:
                    xg = cx + f * rx * (1.0 - 0.08 * dy * dy)
                    for x in (int(round(xg)), int(round(xg)) + 1):
                        if 0 <= x < cv.W and mask[y, x]:
                            groove[y, x] = True
        cv.darken(groove & mask, 1)
        sh = shift_mask(groove, -1, 0) & mask & ~groove & (xx < cx + rx * 0.25)
        cv.write(sh, ramp.tones[3])
    # spines: tiny pale spurs along the ribs
    for _ in range(int(10 + w * 0.30)):
        f = rng.choice((-0.74, -0.46, -0.18, 0.12, 0.42, 0.70))
        y_ = rng.uniform(cy - ry * 0.82, base - 1.5)
        dy = (y_ - cy) / ry
        x_ = cx + f * rx * (1.0 - 0.08 * dy * dy) + 0.5
        ix, iy = int(round(x_)), int(round(y_))
        if 0 <= ix < cv.W and 0 <= iy < cv.H and mask[iy, ix]:
            leaf(cv, x_, y_, -math.pi / 2 + rng.uniform(-0.8, 0.8), 2.3, 0.62, ramp, 3, rib=False, occl=0)
    if bloom:
        stamp_flower(cv, rng, cx - 0.03 * w, cy - ry * 0.78, 3.2, ACCENTS["cactus_bloom"], ACCENTS["yellow_petal"], petals=6, rot=0.15)
    grass_tuft(cv, cx, base, max(2.6, h * 0.12), ramp, rng, blades=4, spread=0.72, width=1.0, tone=1)
    return cv.finish()


def agave(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, leaves: int = 9, bloom_spike: bool = False) -> tuple:
    cv = Canvas(w, h, 0, margin=12, bottom=8, top_extra=13, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 4)
    specs = []
    for i in range(leaves + 2):
        f = ((i + 0.5) / (leaves + 2)) * 2.0 - 1.0
        specs.append((abs(f), f))
    specs.sort(reverse=True)  # outer low leaves first, inner upright leaves last
    for k, (af, f) in enumerate(specs):
        ang = -math.pi / 2 + f * 1.16 + rng.uniform(-0.04, 0.04)
        ln = H * (1.02 - 0.34 * af) * rng.uniform(0.92, 1.08)
        bx = cx + f * w * 0.14
        tipx = max(cx - 0.47 * w, min(cx + 0.47 * w, bx + math.cos(ang) * ln * 1.10))
        tip = (tipx, base - 1.0 + math.sin(ang) * ln * 1.08)
        ctrl = (bx + math.cos(ang) * ln * 0.46, base - 1.0 + math.sin(ang) * ln * 0.60 - 1.0)
        pts = qb((bx, base - 0.5), ctrl, tip, 6)
        widths = [2.8, 2.7, 2.4, 2.0, 1.5, 0.62]
        tone = 1 if k < (leaves + 2) // 2 else 2
        ribbon_leaf(cv, pts, widths, ramp, tone, rib=True, occl=1)
    if bloom_spike:
        ribbon_leaf(cv, [(cx, base - 2.0), (cx + 1.0, base - H * 0.72), (cx + 0.2, base - H * 1.06)], [1.9, 1.3, 0.62], ramp, 2, rib=True, occl=1)
        sr = accent_ramp(ACCENTS["yellow_petal"])
        yy, xx = np.mgrid[0:cv.H, 0:cv.W]
        for j in range(5):
            gx = cx + 1.0 + (1.8 if j % 2 == 0 else -1.8) * (1.0 - 0.1 * j)
            gy = base - H * (0.74 + 0.05 * j)
            m = ((xx - gx) / 1.5) ** 2 + ((yy - gy) / 1.9) ** 2 <= 1.0
            cv.write(m, sr.mid)
            cv.write(m & (((xx - (gx - 0.5)) / 0.8) ** 2 + ((yy - (gy - 0.6)) / 1.0) ** 2 <= 1.0), sr.hi)
    grass_tuft(cv, cx, base, max(2.4, H * 0.12), ramp, rng, blades=4, spread=0.82, width=1.0, tone=1)
    return cv.finish()
