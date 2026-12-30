"""V8 visible-leaf pixel-art primitives.

Every canopy is constructed from crisp, readable, individually shaped overlapping leaves
and hand-composed 3–5-leaf rosettes — never blurry noise blobs and never scattered 1 px
confetti. Leaves obey the project's top-left sun, 5-tone hue-shifted biome ramps, and
strict 0/255 alpha contract (one 1 px warm-umber outline around the finished sprite only).
"""

from __future__ import annotations

import math
import random
from typing import Sequence

import numpy as np

from palettes_v5 import BarkRamp, FoliageRamp, RGB
from v6_engine import Canvas, TAU, shift_mask


# ---------------------------------------------------------------------------
# Internal helpers
# ---------------------------------------------------------------------------
def _bbox_slice(cv: Canvas, x: float, y: float, pad: float):
    b = int(math.ceil(pad)) + 2
    xa = max(0, int(math.floor(x)) - b)
    xb = min(cv.W, int(math.ceil(x)) + b + 1)
    ya = max(0, int(math.floor(y)) - b)
    yb = min(cv.H, int(math.ceil(y)) + b + 1)
    return xa, xb, ya, yb


def _shade_under_mask(cv: Canvas, mask: np.ndarray, *, dy: int = 1, dx: int = 0, steps: int = 1,
                      restrict: np.ndarray | None = None) -> None:
    """Darken already-painted foliage directly tucked under `mask` (recessed leaf pocket)."""
    oc = shift_mask(mask, dx, dy) & ~mask & cv.op
    if restrict is not None:
        oc &= restrict
    if oc.any():
        cv.darken(oc, steps)


# ---------------------------------------------------------------------------
# Core visible leaf blade
# ---------------------------------------------------------------------------
def pixel_leaf(cv: Canvas, x: float, y: float, ang: float, length: float, width: float,
               ramp: FoliageRamp, tone: int, *, curve: float = 0.0, midrib: bool = True,
               occl: int = 1, occl_steps: int = 1, tip_boost: bool = True,
               shape: str = "almond", only_inside: np.ndarray | None = None) -> None:
    """Stamp one crisp, readable pointed leaf growing from (x, y) toward `ang`.

    Shapes:
      * "almond"  — classic oak/maple/broadleaf blade (broad mid, sharp pointed tip)
      * "narrow"  — lanceolate willow / eucalyptus blade
      * "needle"  — crisp tapering conifer needle finger
      * "lobed"   — broad slightly scalloped oak-style leaf silhouette
    """
    L = max(3.0, float(length))
    Wd = max(1.0, float(width))
    ca, sa = math.cos(ang), math.sin(ang)
    pad = L + Wd + abs(curve) * L + 2.0
    xa, xb, ya, yb = _bbox_slice(cv, x, y, pad)
    if xa >= xb or ya >= yb:
        return
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    px = X - x
    py = Y - y
    u = px * ca + py * sa
    v = -px * sa + py * ca
    tn = np.clip(u / L, 0.0, 1.0)
    # gentle lateral arch along blade length for organic flow
    vc = v - curve * L * (tn * (1.0 - tn)) * 1.8
    if shape == "needle":
        hw = Wd * np.clip(1.0 - tn ** 1.15, 0.0, 1.0)
    elif shape == "narrow":
        hw = Wd * (np.clip(np.sin(math.pi * (tn ** 0.72)), 0.0, 1.0) ** 0.65)
    elif shape == "lobed":
        base_env = np.clip(np.sin(math.pi * (tn ** 0.76)), 0.0, 1.0) ** 0.58
        lobe = 1.0 + 0.18 * np.sin(tn * math.pi * 5.0)
        hw = Wd * base_env * lobe
    else:  # almond
        hw = Wd * (np.clip(np.sin(math.pi * (tn ** 0.80)), 0.0, 1.0) ** 0.66)
    inside = (u >= -0.25) & (u <= L) & (np.abs(vc) <= hw)
    if only_inside is not None:
        inside &= only_inside[ya:yb, xa:xb]
    if not inside.any():
        return

    tones = np.array(ramp.tones, dtype=np.uint8)
    # Top-left sun direction vector (-0.62, -0.78); project onto +v normal (-sa, ca)
    sun_dot_v = (-0.62) * (-sa) + (-0.78) * ca
    lit_half = (vc * sun_dot_v) > 0.0
    t = np.where(lit_half, tone + 1, tone - 1).astype(np.int16)
    # gently anchor the leaf base slightly darker so tips read bright & forward
    if shape != "needle" and L >= 4.5:
        t = np.where((tn < 0.24) & (t > 0), t - 1, t)
    # crisp pale midrib on hero-sized broadleaf blades
    if midrib and shape in ("almond", "lobed") and L >= 6.2 and Wd >= 2.0:
        rb = (np.abs(vc) <= 0.48) & (tn >= 0.12) & (tn <= 0.84)
        t = np.where(rb, min(4, tone + 1), t)
    # crisp sunlit pointed tip pixel(s)
    if tip_boost and L >= 4.5:
        sun_dot_u = (-0.62) * ca + (-0.78) * sa
        if sun_dot_u > -0.25:
            tp = tn > 0.80
            t = np.where(tp, min(4, tone + (2 if sun_dot_u > 0.35 and tone >= 2 else 1)), t)
    t = np.clip(t, 0, 4)

    # tucked dark occlusion seam directly behind/below the leaf (local slice only)
    if occl > 0:
        sub_op = cv.op[ya:yb, xa:xb]
        oc1 = shift_mask(inside, 0, 1) & ~inside & sub_op
        if occl >= 2:
            oc1 |= shift_mask(inside, 1, 1) & ~inside & sub_op
        if oc1.any():
            oy, ox = np.nonzero(oc1)
            gmask = np.zeros((cv.H, cv.W), bool)
            gmask[oy + ya, ox + xa] = True
            cv.darken(gmask, occl_steps)

    sub_rgb = cv.rgb[ya:yb, xa:xb]
    sub_rgb[inside] = tones[t][inside]
    cv.op[ya:yb, xa:xb] |= inside


def leaf_fan(cv: Canvas, x: float, y: float, ang: float, rng: random.Random,
             ramp: FoliageRamp, tone: int, *, n: int = 3, length: float = 6.8, width: float = 2.6,
             spread: float = 1.28, shape: str = "almond", occl: int = 1, occl_steps: int = 1,
             midrib: bool = True, only_inside: np.ndarray | None = None,
             pocket: bool = False) -> None:
    """Tightly composed 2–5-leaf radiating cluster — the signature readable unit of V8 trees.

    Draws outer/lower leaves first (darker) and the upper/central leaf last (brighter) with
    1 px tucked seams between blades so each individual leaf stays crisp and legible.
    """
    n = max(1, int(n))
    if pocket:
        xa, xb, ya, yb = _bbox_slice(cv, x, y + 1.5, max(2.5, width * 1.6))
        if xa < xb and ya < yb:
            X = cv.X[ya:yb, xa:xb]
            Y = cv.Y[ya:yb, xa:xb]
            rx = max(1.8, width * 1.25)
            ry = max(1.1, width * 0.65)
            d = ((X - (x + 0.3)) / rx) ** 2 + ((Y - (y + 1.3)) / ry) ** 2 <= 1.0
            d &= cv.op[ya:yb, xa:xb]
            if d.any():
                gm = np.zeros((cv.H, cv.W), bool)
                gm[ya:yb, xa:xb] = d
                cv.darken(gm, 1)

    if n == 1:
        pixel_leaf(cv, x, y, ang, length, width, ramp, tone, midrib=midrib, occl=occl,
                   occl_steps=occl_steps, shape=shape, only_inside=only_inside)
        return

    offs = [(i / (n - 1)) * 2.0 - 1.0 for i in range(n)]
    items = []
    for f in offs:
        a = ang + f * spread * 0.5 + rng.uniform(-0.07, 0.07)
        ln = length * (0.82 + 0.24 * (1.0 - abs(f)) + rng.uniform(-0.06, 0.06))
        wd = width * (0.88 + 0.16 * (1.0 - abs(f)))
        facing = -(0.55 * math.cos(a) + 0.84 * math.sin(a))
        t = tone + (1 if facing > 0.35 and abs(f) < 0.35 else 0) - (1 if facing < -0.35 else 0)
        t = max(0, min(4, t))
        items.append((facing, a, ln, wd, t, f))
    items.sort(key=lambda it: it[0])  # shaded/back leaves first, lit top leaf last
    for _, a, ln, wd, t, f in items:
        pixel_leaf(cv, x, y, a, ln, wd, ramp, t, curve=f * 0.12, midrib=midrib, occl=occl,
                   occl_steps=occl_steps, shape=shape, only_inside=only_inside)


def _pillow_mask(cv: Canvas, cx: float, cy: float, rx: float, ry: float, rng: random.Random,
                 *, lobes: int = 5) -> np.ndarray:
    """Organic scalloped bough-pillow mask (never a geometric oval)."""
    m = np.zeros((cv.H, cv.W), bool)
    pad = max(rx, ry) * 1.45 + 3.0
    xa, xb, ya, yb = _bbox_slice(cv, cx, cy, pad)
    if xa >= xb or ya >= yb:
        return m
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    sub = ((X - cx) / max(1.0, rx * 0.82)) ** 2 + ((Y - cy) / max(1.0, ry * 0.80)) ** 2 <= 1.0
    ph0 = rng.uniform(0, TAU)
    for i in range(lobes):
        a = ph0 + i * TAU / lobes + rng.uniform(-0.22, 0.22)
        dist = rng.uniform(0.36, 0.56)
        bx = cx + math.cos(a) * rx * dist
        by = cy + math.sin(a) * ry * dist
        lrx = rx * rng.uniform(0.46, 0.62)
        lry = ry * rng.uniform(0.46, 0.62)
        sub |= ((X - bx) / max(1.0, lrx)) ** 2 + ((Y - by) / max(1.0, lry)) ** 2 <= 1.0
    m[ya:yb, xa:xb] = sub
    return m


def leafy_bough_pillow(cv: Canvas, cx: float, cy: float, rx: float, ry: float,
                       ramp: FoliageRamp, rng: random.Random, body: int = 2,
                       *, leaf_scale: float = 1.0, shape: str = "almond",
                       density: float = 1.0, occl_steps: int = 2,
                       rim_leaves: bool = True, droop_bias: float = 0.0) -> tuple[float, float, float, float, int]:
    """Build one sculpted, unmistakably leafy bough mass from the ground up.

    1) Paint a deep shadow/mid scalloped cushion & cast a clean occlusion seam onto
       whatever foliage or trunk sits behind it.
    2) Shingle its entire interior bottom-to-top with crisp layered `leaf_fan()` rosettes
       so every square inch reads as real overlapping leaves rather than blurry noise.
    3) Ring its outer sunlit & shaded rims with outward-pointing leaf blades so the
       silhouette breaks into crisp readable leaves.
    """
    rx = max(4.0, float(rx))
    ry = max(3.5, float(ry))
    mask = _pillow_mask(cv, cx, cy, rx, ry, rng, lobes=max(4, min(7, int((rx + ry) / 8))))
    if not mask.any():
        return (cx, cy, rx, ry, body)

    _shade_under_mask(cv, mask, dy=1, dx=0, steps=occl_steps)
    _shade_under_mask(cv, mask, dy=2, dx=1, steps=max(1, occl_steps - 1))

    # Flat-shaded dark cushion backing (ensures zero pinholes between leaves)
    X, Y = cv.X, cv.Y
    u = (X - cx) / max(1.0, rx)
    v = (Y - cy) / max(1.0, ry)
    L = -(u * 0.56 + v * 0.82)
    base_tone = np.full(mask.shape, max(0, body - 1), np.int16)
    base_tone = np.where(L > 0.15, min(3, body), base_tone)
    base_tone = np.where(L < -0.35, max(0, body - 2), base_tone)
    tones = np.array(ramp.tones, dtype=np.uint8)
    cv.write_colors(mask, tones[np.clip(base_tone, 0, 4)])

    # Shingled overlapping leaf fans covering the whole pillow, bottom -> top
    lf_len = max(4.6, min(9.8, 6.2 * leaf_scale * (0.76 + 0.009 * (rx + ry))))
    lf_w = max(1.8, min(3.7, lf_len * 0.40))
    step_y = max(3.4, lf_len * 0.60 / max(0.7, density))
    step_x = max(4.0, lf_len * 0.78 / max(0.7, density))

    rows = []
    y_cur = cy + ry * 0.88
    y_min = cy - ry * 0.90
    row_i = 0
    while y_cur >= y_min:
        x_off = (step_x * 0.5) if (row_i % 2) else 0.0
        x_cur = cx - rx * 0.92 + x_off
        while x_cur <= cx + rx * 0.92:
            jx = x_cur + rng.uniform(-1.2, 1.2)
            jy = y_cur + rng.uniform(-0.9, 0.9)
            ix, iy = int(round(jx)), int(round(jy))
            if 0 <= ix < cv.W and 0 <= iy < cv.H and mask[iy, ix]:
                du = (jx - cx) / rx
                dv = (jy - cy) / ry
                lv = -(du * 0.56 + dv * 0.82) + rng.uniform(-0.14, 0.14)
                if lv > 0.28:
                    t = min(3, body + 1)
                elif lv > -0.18:
                    t = min(3, max(1, body))
                elif lv > -0.58:
                    t = max(0, body - 1)
                else:
                    t = max(0, body - 2)
                if droop_bias > 0.0 and dv > 0.10:
                    ang = math.pi * 0.5 + du * 0.55 + rng.uniform(-0.22, 0.22)
                elif dv < -0.25:
                    ang = -math.pi * 0.5 + du * 0.85 + rng.uniform(-0.25, 0.25)
                elif dv > 0.35:
                    ang = math.pi * 0.5 + du * 0.65 + rng.uniform(-0.32, 0.32)
                else:
                    ang = math.atan2(dv * 0.7 - 0.55, du) + rng.uniform(-0.30, 0.30)
                rows.append((jy, jx, ang, t, dv))
            x_cur += step_x
        y_cur -= step_y
        row_i += 1

    # Paint from bottom to top, slightly lighter seams so sunlit leaves stay crisp & luminous
    rows.sort(key=lambda r: -r[0])  # bottom rows first so upper leaves overlap downward
    for jy, jx, ang, t, dv in rows:
        fan_n = 3 if (rx * ry > 90) else 2
        if t >= body + 1:
            fan_n = rng.choice((3, 4))
        leaf_fan(cv, jx, jy, ang, rng, ramp, t, n=fan_n,
                 length=lf_len * rng.uniform(0.86, 1.12),
                 width=lf_w * rng.uniform(0.90, 1.12),
                 spread=rng.uniform(1.12, 1.50), shape=shape,
                 occl=1 if t < 3 else 1, occl_steps=1, midrib=(lf_len >= 6.2),
                 pocket=(t >= 2 and dv < 0.05 and rng.random() < 0.30))

    if rim_leaves:
        perim = max(5, int((rx + ry) * 0.44 * density))
        a0 = rng.uniform(0, TAU)
        for i in range(perim):
            a = a0 + i * TAU / perim + rng.uniform(-0.18, 0.18)
            bx = cx + math.cos(a) * rx * 0.80
            by = cy + math.sin(a) * ry * 0.78
            ix, iy = int(round(bx)), int(round(by))
            if not (0 <= ix < cv.W and 0 <= iy < cv.H and cv.op[iy, ix]):
                continue
            ox = int(round(bx + math.cos(a) * 3.8))
            oy = int(round(by + math.sin(a) * 3.8))
            if 0 <= ox < cv.W and 0 <= oy < cv.H and cv.op[oy, ox]:
                continue
            facing = -(0.56 * math.cos(a) + 0.82 * math.sin(a))
            t = min(3, max(0, body + (1 if facing > 0.25 else (-1 if facing < -0.35 else 0))))
            ang = a + (0.35 * (1 if math.cos(a) >= 0 else -1) * droop_bias) + rng.uniform(-0.20, 0.20)
            leaf_fan(cv, bx - math.cos(a) * 1.4, by - math.sin(a) * 1.4, ang, rng, ramp, t,
                     n=rng.choice((2, 3)),
                     length=lf_len * rng.uniform(0.92, 1.22),
                     width=lf_w * rng.uniform(0.92, 1.10),
                     spread=rng.uniform(0.92, 1.25), shape=shape,
                     occl=1, occl_steps=1, midrib=False)
    return (cx, cy, rx, ry, body)


def crown_highlight_sprigs(cv: Canvas, rng: random.Random,
                           spots: Sequence[tuple[float, float, float, float, int]],
                           ramp: FoliageRamp, *, count: int = 10, leaf_scale: float = 1.0,
                           shape: str = "almond") -> None:
    """Stamp crisp sunlit top-left leaf rosettes onto upper bough crests."""
    top_spots = [s for s in spots if s[4] >= 2]
    if not top_spots:
        return
    for _ in range(count):
        sx, sy, srx, sry, body = rng.choice(top_spots)
        bx = sx + rng.uniform(-0.55, 0.18) * srx
        by = sy + rng.uniform(-0.62, 0.05) * sry
        ix, iy = int(round(bx)), int(round(by))
        if not (0 <= ix < cv.W and 0 <= iy < cv.H and cv.op[iy, ix]):
            continue
        ang = -math.pi * 0.55 + rng.uniform(-0.65, 0.55)
        lf_len = max(5.2, min(9.4, 6.8 * leaf_scale))
        leaf_fan(cv, bx, by, ang, rng, ramp, min(3, max(2, body + 1)),
                 n=rng.choice((2, 3)), length=lf_len, width=lf_len * 0.39,
                 spread=1.18, shape=shape, occl=1, occl_steps=1, pocket=True)


# ---------------------------------------------------------------------------
# Conifer needle fans & tiered drooping boughs
# ---------------------------------------------------------------------------
def needle_wedge(cv: Canvas, x: float, y: float, ang: float, length: float, spread: float,
                 ramp: FoliageRamp, tone: int, rng: random.Random, *, n: int = 5,
                 width: float = 1.5, occl: int = 1) -> None:
    """Crisp sculpted fan of overlapping conifer needles radiating from a bough tip."""
    offs = [(i / max(1, n - 1)) * 2.0 - 1.0 for i in range(n)] if n > 1 else [0.0]
    items = []
    for f in offs:
        a = ang + f * spread * 0.5 + rng.uniform(-0.05, 0.05)
        ln = length * (0.78 + 0.28 * (1.0 - abs(f))) * rng.uniform(0.92, 1.08)
        facing = -(0.55 * math.cos(a) + 0.84 * math.sin(a))
        t = max(0, min(4, tone + (1 if (facing > 0.15 and abs(f) < 0.45) else 0) - (1 if f > 0.45 else 0)))
        items.append((facing, a, ln, t))
    items.sort(key=lambda it: it[0])
    for _, a, ln, t in items:
        pixel_leaf(cv, x, y, a, ln, width, ramp, t, midrib=False, occl=occl, occl_steps=1,
                   tip_boost=(t >= 2), shape="needle")


def conifer_tier_skirt(cv: Canvas, cx: float, cy: float, half_w: float, tier_h: float,
                       ramp: FoliageRamp, rng: random.Random, *, body: int = 2,
                       style: str = "spruce", scale: float = 1.0) -> tuple[float, float, float, float, int]:
    """One lush, bristling 3/4 top-down conifer bough tier packed with crisp visible
    drooping needle fans (NO smooth sausage ovals, NO box sides, NO sine-wave teeth)."""
    half_w = max(5.5, float(half_w))
    tier_h = max(6.0, float(tier_h))
    if half_w < 12.0:
        arm_defs = [(-0.48, 0.16, 0.56, 0.58, max(0, body - 1)),
                    (0.48, 0.18, 0.54, 0.56, max(0, body - 1)),
                    (0.0, -0.04, 0.72, 0.64, body)]
    elif half_w < 28.0:
        arm_defs = [(-0.72, 0.24, 0.38, 0.52, max(0, body - 1)),
                    (0.72, 0.26, 0.38, 0.50, max(0, body - 1)),
                    (-0.34, 0.10, 0.46, 0.56, body),
                    (0.36, 0.12, 0.44, 0.54, max(0, body - 1)),
                    (0.0, -0.06, 0.52, 0.60, body)]
    else:
        arm_defs = [(-0.82, 0.28, 0.28, 0.46, max(0, body - 1)),
                    (0.80, 0.30, 0.28, 0.44, max(0, body - 1)),
                    (-0.52, 0.16, 0.34, 0.52, body),
                    (0.54, 0.18, 0.34, 0.50, max(0, body - 1)),
                    (-0.22, 0.04, 0.38, 0.56, body),
                    (0.24, 0.06, 0.36, 0.54, max(0, body - 1)),
                    (0.0, -0.08, 0.42, 0.60, min(3, body))]

    if style == "larch" and len(arm_defs) > 4:
        arm_defs = [a for i, a in enumerate(arm_defs) if i != 2 or rng.random() < 0.5]

    n_len = max(6.8, min(11.6, 7.6 * scale + half_w * 0.08))
    n_w = max(1.85, min(2.65, 2.05 * scale))
    tones = np.array(ramp.tones, dtype=np.uint8)

    # First pass: dark backing silhouette + deep cool shadow cast directly under the tier
    tier_mask = np.zeros((cv.H, cv.W), bool)
    resolved = []
    for (fx, fy, rx_f, ry_f, arm_b) in arm_defs:
        ax = cx + (fx + rng.uniform(-0.04, 0.04)) * half_w
        ay = cy + (fy + rng.uniform(-0.04, 0.04)) * tier_h
        arx = max(3.6, half_w * rx_f * rng.uniform(0.92, 1.08))
        ary = max(3.0, tier_h * ry_f * rng.uniform(0.90, 1.08))
        m = _pillow_mask(cv, ax, ay, arx, ary, rng, lobes=4)
        tier_mask |= m
        resolved.append((fx, fy, ax, ay, arx, ary, arm_b, m))
    if not tier_mask.any():
        return (cx, cy, half_w, tier_h, body)

    _shade_under_mask(cv, tier_mask, dy=1, dx=0, steps=2)
    _shade_under_mask(cv, tier_mask, dy=2, dx=0, steps=2)
    _shade_under_mask(cv, tier_mask, dy=3, dx=1, steps=1)

    # Dark base cushion so zero pinholes show between needle sprays
    cv.write_colors(tier_mask, np.full((*tier_mask.shape, 3), tones[max(0, body - 1)], dtype=np.uint8))

    # Dense shingled rows of bold visible drooping needle wedges covering the ENTIRE tier
    for (fx, fy, ax, ay, arx, ary, arm_b, m) in resolved:
        # base row (lower drooping darker rim needles poking cleanly below the bough!)
        nx = max(2, int(round(arx * 2.0 / max(5.2, 6.4 * scale))))
        for j in range(nx):
            uf = (j / max(1, nx - 1)) * 2.0 - 1.0 if nx > 1 else 0.0
            sx = ax + uf * arx * 0.72 + rng.uniform(-0.8, 0.8)
            sy = ay + ary * rng.uniform(0.05, 0.35)
            ang = math.pi * 0.5 + (fx * 0.55 + uf * 0.38) + rng.uniform(-0.10, 0.10)
            t = max(0, arm_b - (1 if fx > 0.25 else 0))
            needle_wedge(cv, sx, sy, ang, n_len * rng.uniform(0.92, 1.15),
                         spread=1.18, ramp=ramp, tone=t, rng=rng,
                         n=5 if style != "larch" else 4, width=n_w, occl=1)
        # upper sunlit needle crest overlapping downward over the base row
        for j in range(max(1, nx)):
            uf = (j / max(1, max(1, nx) - 1)) * 2.0 - 1.0 if nx > 1 else 0.0
            sx = ax + uf * arx * 0.62 - 0.6 + rng.uniform(-0.8, 0.8)
            sy = ay - ary * rng.uniform(0.28, 0.55)
            ang = math.pi * 0.5 + (fx * 0.48 + uf * 0.32) + rng.uniform(-0.10, 0.10)
            t = min(3, arm_b + (2 if (fx < 0.05 and uf < 0.25 and arm_b >= 1) else (1 if fx < 0.28 else 0)))
            needle_wedge(cv, sx, sy, ang, n_len * rng.uniform(0.84, 1.06),
                         spread=1.14, ramp=ramp, tone=t, rng=rng,
                         n=4 if style != "larch" else 3, width=n_w * 0.96, occl=0)

    # Bristling feathered outer left/right tip needles breaking the silhouette!
    for side in (-1, 1):
        tx = cx + side * half_w * rng.uniform(0.76, 0.92)
        ty = cy + tier_h * rng.uniform(0.14, 0.28)
        ang = (0.42 if side > 0 else math.pi - 0.42) + side * 0.18
        needle_wedge(cv, tx, ty, ang, n_len * 1.05, spread=0.92, ramp=ramp,
                     tone=min(3, body + (1 if side < 0 else 0)), rng=rng,
                     n=4, width=n_w, occl=1)
    return (cx, cy, half_w, tier_h, body)


# ---------------------------------------------------------------------------
# Willow cascading leaf strands (real visible narrow leaves)
# ---------------------------------------------------------------------------
def willow_leaf_strand(cv: Canvas, x0: float, y0: float, length: float, sway: float,
                       ramp: FoliageRamp, tone: int, rng: random.Random, *,
                       phase: float = 0.0, drift: float = 0.0, width: float = 1.75) -> None:
    """One graceful drooping willow vine studded with distinct pointed hanging leaves."""
    steps = max(4, int(length / 5.4))
    prev = (x0, y0)
    vine_bark = BarkRamp(deep=ramp.deep, shadow=ramp.deep, mid=ramp.shadow, light=ramp.mid, hi=ramp.mid)
    for j in range(1, steps + 1):
        f = j / steps
        x = x0 + drift * f * length * 0.20 + math.sin(phase + f * 4.2) * sway
        y = y0 + f * length
        cv.paint_tube([(prev[0], prev[1], 0.95), (x, y, 0.85)], vine_bark,
                      steps=3, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=0, tone_cap=2)
        lf_len = max(4.8, 6.6 - 1.5 * f) * rng.uniform(0.88, 1.12)
        t_node = max(0, min(3, tone - (1 if f > 0.72 else 0)))
        for side in (-1, 1):
            ang = math.pi * 0.5 + side * rng.uniform(0.28, 0.56)
            pixel_leaf(cv, x, y - 0.6, ang, lf_len, width, ramp, t_node,
                       curve=side * 0.10, midrib=False, occl=1, occl_steps=1,
                       tip_boost=(tone >= 2 and f < 0.65), shape="narrow")
        prev = (x, y)
    pixel_leaf(cv, prev[0], prev[1] - 0.5, math.pi * 0.5 + rng.uniform(-0.18, 0.18),
               5.4, width * 0.95, ramp, max(0, tone - 1), midrib=False, occl=1, shape="narrow")


# ---------------------------------------------------------------------------
# Palm arching feather frond with crisp separated leaflets
# ---------------------------------------------------------------------------
def palm_leaflet_frond(cv: Canvas, rng: random.Random, p0: tuple[float, float], ang: float,
                       length: float, width: float, ramp: FoliageRamp, body: int,
                       *, droop: float = 0.44, density: float = 1.0) -> None:
    """Arching palm frond built from clearly separated, bold curved pointed leaflets."""
    tones = ramp.tones
    cx0, cy0 = p0
    ca, sa = math.cos(ang), math.sin(ang)

    def spine_pt(s: float) -> tuple[float, float]:
        up = math.sin(s * math.pi * 0.62) * 0.17 * length
        dn = (s ** 2.15) * droop * length
        return cx0 + ca * length * s, cy0 + sa * length * s * 0.80 - up + dn

    n_s = 28
    sp = [spine_pt(i / n_s) for i in range(n_s + 1)]
    spacing = max(3.2, 4.4 / max(0.6, density))
    n_lf = max(6, int((length * 0.84) / spacing))
    lf_list = []
    for j in range(n_lf):
        s = 0.14 + 0.84 * (j / max(1, n_lf - 1))
        idx = min(n_s - 1, int(round(s * n_s)))
        x0, y0 = sp[idx]
        x1, y1 = sp[idx + 1]
        dx, dy = x1 - x0, y1 - y0
        tl = math.hypot(dx, dy) or 1.0
        tx, ty = dx / tl, dy / tl
        nx, ny = -ty, tx
        if ny > 0:
            nx, ny = -nx, -ny
        prof = math.sin(math.pi * min(1.0, (s - 0.06) / 0.94) ** 0.70)
        ll = max(4.2, width * (0.42 + 0.76 * prof))
        lf_list.append((s, x0, y0, tx, ty, nx, ny, ll))

    for s, bx, by, tx, ty, nx, ny, ll in lf_list:
        ang_dn = math.atan2(-ny * 0.78 + ty * 0.62 + 0.35, -nx * 0.78 + tx * 0.62)
        pixel_leaf(cv, bx, by, ang_dn, ll * 0.96, max(1.4, 1.95 * (ll / 16.0 + 0.65)),
                   ramp, max(0, body - 1), curve=0.14, midrib=False, occl=1,
                   tip_boost=False, shape="narrow")

    r_pts = [(p[0], p[1], max(0.85, 2.0 - 1.15 * (i / n_s))) for i, p in enumerate(sp)]
    cv.paint_tube(r_pts, BarkRamp(deep=tones[0], shadow=tones[1], mid=tones[min(3, body + 1)],
                                  light=tones[min(4, body + 2)], hi=tones[4]),
                  steps=2, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=1, tone_cap=4)

    for s, bx, by, tx, ty, nx, ny, ll in lf_list:
        ang_up = math.atan2(ny * 0.74 + ty * 0.66 - 0.10, nx * 0.74 + tx * 0.66)
        t = min(3, body + (1 if s < 0.72 else 0))
        pixel_leaf(cv, bx, by, ang_up, ll, max(1.45, 2.0 * (ll / 16.0 + 0.65)),
                   ramp, t, curve=-0.10, midrib=False, occl=1,
                   tip_boost=(body >= 2), shape="narrow")
    tx0, ty0 = sp[-2]
    tx1, ty1 = sp[-1]
    pixel_leaf(cv, tx0, ty0, math.atan2(ty1 - ty0, tx1 - tx0), max(5.5, width * 0.55), 1.65,
               ramp, min(3, body + 1), midrib=False, occl=1, shape="narrow")


# ---------------------------------------------------------------------------
# Integrated canopy overhang shadow onto trunk/branches
# ---------------------------------------------------------------------------
def cast_canopy_shadow(cv: Canvas, mask_before_trunk: np.ndarray, bark: BarkRamp, *, depth: int = 8) -> None:
    """Darken upper trunk pixels directly beneath overhanging canopy lobes so the trunk
    reads as sitting *under* the foliage instead of pasted on top like a V-sticker."""
    if not mask_before_trunk.any():
        return
    bark_cols = {tuple(int(v) for v in c) for c in bark.tones}
    shadow = np.zeros_like(mask_before_trunk)
    cur = mask_before_trunk
    for d in range(1, depth + 1):
        shifted = shift_mask(cur, 0, d)
        shadow |= shifted & ~cur & cv.op
    if not shadow.any():
        return
    ys, xs = np.nonzero(shadow)
    hits = np.zeros_like(shadow)
    for y, x in zip(ys, xs):
        if (int(cv.rgb[y, x, 0]), int(cv.rgb[y, x, 1]), int(cv.rgb[y, x, 2])) in bark_cols:
            hits[y, x] = True
    if hits.any():
        cv.darken(hits, 1)
    tight = (shift_mask(mask_before_trunk, 0, 1) | shift_mask(mask_before_trunk, 0, 2) | shift_mask(mask_before_trunk, 0, 3)) & hits
    if tight.any():
        cv.darken(tight, 1)


# ---------------------------------------------------------------------------
# Sculpted 3/4 top-down trunk root base (smooth flared buttresses, no saucer disc)
# ---------------------------------------------------------------------------
def sculpted_root_base(cv: Canvas, cx: float, base: float, foot_r: float, flare_h: float,
                       bark: BarkRamp, rng: random.Random, *, roots: int = 4) -> None:
    """Smooth flared 3/4 top-down trunk base with integrated curved root buttresses."""
    fr = max(2.6, foot_r)
    rx = fr * 1.48
    ry = max(2.2, fr * 0.56)
    cy = base - ry * 0.38
    m, _ = cv.cloud_mask(cx, cy, rx, ry, rng=rng, style="round", bubbles=4, tips=0, flat_bottom=base)
    if m.any():
        X, Y = cv.X, cv.Y
        u = (X - cx) / max(1.0, rx)
        v = (Y - cy) / max(1.0, ry)
        L = -(u * 0.48 + v * 0.88)
        rampt = np.array(bark.tones, dtype=np.uint8)
        tone = np.full(m.shape, 2, np.int16)
        tone = np.where(L > 0.24, 3, tone)
        tone = np.where(L < -0.18, 1, tone)
        tone = np.where(L < -0.58, 0, tone)
        cv.write_colors(m, rampt[np.clip(tone, 0, 4)])
    for side in (-1, 1):
        for j in range(max(1, roots // 2)):
            spread = 0.85 + 0.56 * j
            ln = flare_h * (1.0 - 0.16 * j)
            r0 = fr * (0.46 - 0.08 * j)
            pts = [
                (cx + side * fr * 0.32, base - ln, r0 * 0.48),
                (cx + side * fr * (0.64 + 0.18 * j), base - ln * 0.50, r0 * 0.82),
                (cx + side * fr * spread, base - 0.8, r0 * 0.72),
                (cx + side * fr * (spread + 0.26), base + 0.2, max(1.2, r0 * 0.40)),
            ]
            cv.paint_tube(pts, bark, steps=8, plates=2, cracks=0, ridge=True, rng=rng)
