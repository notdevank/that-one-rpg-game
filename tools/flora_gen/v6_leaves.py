"""V5 visible-leaf + ground-skirt primitives.

Individual pointed leaves with a lit half, a shaded half and a pale midrib, grouped into
small spreads (never scattered single pixels — clusters of 2–4 leaves read as foliage).
Used by trees (silhouette leaves, inner leaf sprays, needle fans, grass skirts at the roots)
and by bushes/flowers in v5_flora.py.
"""

from __future__ import annotations

import math
import random
from typing import Sequence

import numpy as np

from palettes_v5 import FoliageRamp, RGB
from v6_engine import Canvas, TAU, shift_mask


def leaf(cv: Canvas, x: float, y: float, ang: float, length: float, width: float, ramp: FoliageRamp,
         tone: int, *, rib: bool = True, occl: int = 1, stem: bool = False, tip: int | None = None) -> np.ndarray | None:
    """Stamp one pointed leaf growing from (x, y) toward `ang` (radians; -pi/2 = up).

    Lit half (facing top-left) = tone+1, shaded half = tone-1, pale midrib on the lit side.
    Returns the leaf mask (for chaining sprays).
    """
    ca, sa = math.cos(ang), math.sin(ang)
    L = max(2.0, length)
    Wd = max(0.8, width)
    b = int(L + Wd + 3)
    h, w = cv.op.shape
    xa, xb = max(0, int(math.floor(x)) - b), min(w, int(math.ceil(x)) + b + 1)
    ya, yb = max(0, int(math.floor(y)) - b), min(h, int(math.ceil(y)) + b + 1)
    if xa >= xb or ya >= yb:
        return None
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    px = X - x
    py = Y - y
    u = px * ca + py * sa
    v = -px * sa + py * ca
    tn = np.clip(u / L, 0.0, 1.0)
    hw = Wd * np.clip(np.sin(np.pi * (tn ** 0.82)), 0.0, 1.0) ** 0.70
    inside = (u >= 0.0) & (u <= L) & (np.abs(v) <= hw)
    if not inside.any():
        return None
    tones = np.array(ramp.tones, dtype=np.uint8)
    # side facing the top-left light is brighter: world offset of +v is (-sa, ca)
    lit_sign = 0.6 * sa - 0.8 * ca
    lit = (v * lit_sign) > 0.0
    t = np.full(X.shape, int(tone), np.int16)
    t = np.where(lit, tone + 1, tone - 1)
    if rib:
        rb = np.abs(v) <= np.maximum(0.42, hw * 0.16)
        t = np.where(rb, tone + 1 if tip is None else tip, t)
    # point of the leaf: 1px bright tip
    tp = tn > 0.86
    t = np.where(tp & (tip is None), tone + 1, t)
    if tip is not None:
        t = np.where(tp, tip, t)
    t = np.clip(t, 0, 4)
    m = np.zeros((cv.H, cv.W), bool)
    m[ya:yb, xa:xb] = inside
    if occl > 0:
        cv.darken(shift_mask(m, 0, occl) & ~m & cv.op, 1)
    sub = cv.rgb[ya:yb, xa:xb]
    sub[inside] = tones[t][inside]
    cv.op[ya:yb, xa:xb] |= inside
    if stem:
        # short 1px petiole behind the base
        sx, sy = x - ca * 1.5, y - sa * 1.5
        mx, my = int(round((x + sx) * 0.5)), int(round((y + sy) * 0.5))
        if 0 <= mx < w and 0 <= my < h:
            cv.rgb[my, mx] = ramp.tones[max(0, tone - 1)]
            cv.op[my, mx] = True
    return m


def leaf_spray(cv: Canvas, x: float, y: float, ang: float, n: int, length: float, width: float,
               ramp: FoliageRamp, tone: int, rng: random.Random, *, spread: float = 1.15, occl: int = 1,
               stem: bool = False) -> None:
    """A tight fan of 2–4 visible leaves sharing a base point (the readable unit of foliage)."""
    n = max(1, n)
    if n == 1:
        leaf(cv, x, y, ang, length, width, ramp, tone, occl=occl, stem=stem)
        return
    # draw outer (shaded) side leaves first, centre leaf last
    offs = [(i / (n - 1)) * 2.0 - 1.0 for i in range(n)]  # -1..1
    order = sorted(range(n), key=lambda i: -offs[i])
    for i in order:
        f = offs[i]
        a = ang + f * spread * 0.5 + rng.uniform(-0.08, 0.08)
        ln = length * (0.80 + 0.24 * (1.0 - abs(f)) + rng.uniform(-0.06, 0.06))
        t = tone - (1 if f > 0.5 else 0)
        leaf(cv, x, y, a, ln, width, ramp, max(0, min(4, t)), occl=occl, stem=stem and i == 0)


def foliage_sprays(cv: Canvas, rng: random.Random, spots: Sequence[tuple[float, float, float, float, int]],
                   ramp: FoliageRamp, n: int, *, length: float = 4.2, width: float = 1.15, rim_frac: float = 0.72,
                   big_only: bool = True, inner: bool = True) -> None:
    """Add visible leaf sprays to a canopy: at the silhouette rim (poking outward, lit by facing)
    and a few bright sprays sitting on the lit face of boughs. `spots` are (x, y, rx, ry, body)."""
    pool = [s for s in spots if (s[2] * s[3]) >= 36.0] if big_only else list(spots)
    if not pool:
        pool = list(spots)
    if not pool:
        return
    for i in range(n):
        x, y, rx, ry, body = rng.choice(pool)
        is_rim = rng.random() < rim_frac
        if is_rim:
            # ~60% of rim leaves on the lit upper arc, the rest along the flanks / under-rim
            if rng.random() < 0.60:
                ang = rng.uniform(-math.pi * 1.02, 0.10)
            else:
                ang = rng.uniform(0.10, math.pi * 1.05)
            f = rng.uniform(0.86, 1.00)
            bx = x + math.cos(ang) * rx * f
            by = y + math.sin(ang) * ry * f
            facing = -(math.cos(ang) * 0.62 + math.sin(ang) * 0.80)
            # leaves on the lit side are one tone brighter than their bough; shaded-side leaves stay dark
            t = body + (1 if facing > -0.15 else 0) - (1 if facing < -0.72 else 0)
            t = max(0, min(3, t))
            leaf_spray(cv, bx, by, ang + rng.uniform(-0.16, 0.16), rng.choice((1, 2, 2)), length * rng.uniform(0.84, 1.14),
                       width, ramp, t, rng, spread=rng.uniform(0.9, 1.25), occl=1, stem=False)
        elif inner:
            # small bright sprig sitting on the lit face (visible leaves catching sun)
            if rng.random() > 0.55:
                continue
            ang = rng.uniform(-math.pi * 1.12, 0.05)
            bx = x + rng.uniform(-0.48, 0.34) * rx
            by = y + rng.uniform(-0.54, 0.22) * ry
            ix, iy = int(round(bx)), int(round(by))
            if not (0 <= ix < cv.W and 0 <= iy < cv.H and cv.op[iy, ix]):
                continue
            # only on bright/mid green, never on bark (check the pixel colour against the ramp)
            if tuple(int(v) for v in cv.rgb[iy, ix]) not in ramp.tones[2:]:
                continue
            t = min(3, body + 2 if body <= 1 else body + 1)
            leaf_spray(cv, bx, by, ang, rng.choice((2, 2, 3)), length * rng.uniform(0.62, 0.84), width, ramp, t, rng,
                       spread=rng.uniform(0.75, 1.05), occl=1, stem=False)


def needle_fan(cv: Canvas, x: float, y: float, ang: float, n: int, length: float, ramp: FoliageRamp, tone: int,
               rng: random.Random, *, spread: float = 1.5, width: float = 0.95, occl: int = 0) -> None:
    """Fan of crisp conifer needles (used at tier edges and pad tips)."""
    for i in range(n):
        f = (i / max(1, n - 1)) * 2.0 - 1.0 if n > 1 else 0.0
        a = ang + f * spread * 0.5 + rng.uniform(-0.05, 0.05)
        ln = length * (0.80 + 0.26 * (1.0 - abs(f)))
        # needles are thin: paint as a tapered blade in a single tone with a bright tip
        t = tone + (1 if f < -0.1 else 0) - (1 if f > 0.55 else 0)
        leaf(cv, x, y, a, ln, width, ramp, max(0, min(4, t)), occl=occl, rib=False, stem=False)


def needle_sprays(cv: Canvas, rng: random.Random, spots: Sequence[tuple[float, float, float, float, int]],
                  ramp: FoliageRamp, n: int, *, length: float = 5.0, rim_only: bool = True) -> None:
    """Add needle fans poking out of conifer boughs (top + sides + drooping tips)."""
    if not spots:
        return
    pool = [s for s in spots if s[2] * s[3] >= 25.0] or list(spots)
    for _ in range(n):
        x, y, rx, ry, body = rng.choice(pool)
        r = rng.random()
        if r < 0.42:
            ang = rng.uniform(-math.pi * 1.0, -0.1)  # top/up
            bx, by = x + math.cos(ang) * rx * 0.72, y - ry * rng.uniform(0.35, 0.72)
        elif r < 0.82:
            side = -1 if rng.random() < 0.5 else 1
            ang = (math.pi * 0.82 * side) + rng.uniform(-0.35, 0.35) if side > 0 else -math.pi * 0.18 + rng.uniform(-0.35, 0.35)
            ang = 0.6 * side + (0.15 * side if side > 0 else -0.1) + rng.uniform(-0.35, 0.35)
            bx, by = x + side * rx * rng.uniform(0.80, 0.98), y + rng.uniform(-0.1, 0.3) * ry
        else:
            ang = rng.uniform(0.5, math.pi - 0.5)  # drooping down
            bx, by = x + rng.uniform(-0.55, 0.55) * rx, y + ry * rng.uniform(0.5, 0.9)
        facing = -(math.cos(ang) * 0.5 + math.sin(ang) * 0.85)
        t = body + (1 if facing > -0.1 else 0) - (1 if facing < -0.6 else 0)
        needle_fan(cv, bx, by, ang, rng.choice((3, 4)), length * rng.uniform(0.82, 1.18), ramp, max(0, min(4, t)), rng,
                   spread=rng.uniform(1.1, 1.6))


# ---------------------------------------------------------------------------
# Ground skirt: grass tufts + moss hugging the tree base and roots
# ---------------------------------------------------------------------------
def grass_tuft(cv: Canvas, x: float, y: float, height: float, ramp: FoliageRamp, rng: random.Random, *,
               blades: int = 5, spread: float = 0.78, width: float = 1.2, tone: int = 2) -> None:
    """Lush low grass clump rooted at (x, y): irregular dark base pad + fan of lit blades."""
    tones = ramp.tones
    w = max(2.6, height * rng.uniform(0.50, 0.66))
    yy, xx = np.mgrid[0:cv.H, 0:cv.W]
    # dark base pad with a ragged, gappy bottom edge (it must not read as a smooth pillow)
    m = ((xx - x) / w) ** 2 + ((yy - (y - 0.4)) / max(1.2, height * 0.34)) ** 2 <= 1.0
    m &= yy <= y
    for _ in range(max(1, int(w * 1.2))):
        gx = int(round(x + rng.uniform(-w, w)))
        if 0 <= gx < cv.W:
            m[int(round(y)), gx] = False
            if rng.random() < 0.5 and int(round(y)) - 1 >= 0:
                m[int(round(y)) - 1, gx] = False
    if m.any():
        cv.write(m, tones[0])
        # lit top rim of the pad in two short broken runs
        top = m & ~shift_mask(m, 0, -1)
        ys, xs = np.nonzero(top)
        for qx, qy in zip(xs, ys):
            if (qx + y) % 3 != 0:
                cv.rgb[qy, qx] = tones[1]
    # back blades (shorter, darker) then front blades (taller, brighter)
    for layer in (0, 1):
        k = max(2, blades // 2) if layer == 0 else max(2, blades - blades // 2)
        offs = sorted([(i / max(1, k - 1)) * 2 - 1 for i in range(k)], key=lambda f: -abs(f))
        for i, f in enumerate(offs):
            a = -math.pi / 2 + f * spread * (0.75 if layer == 0 else 1.0) + rng.uniform(-0.10, 0.10)
            ln = height * (0.62 + 0.46 * (1 - abs(f) * 0.45)) * rng.uniform(0.82, 1.12) * (0.78 if layer == 0 else 1.0)
            bx = x + f * w * 0.52 + (rng.uniform(-0.6, 0.6) if layer else 0.0)
            t = tone + (1 if f < -0.1 else 0) - (1 if (f > 0.5 or layer == 0) else 0)
            leaf(cv, bx, y - 0.4, a, ln, width, ramp, max(0, min(3, t)), occl=1 if layer else 0, rib=False, stem=False)


def ground_skirt(cv: Canvas, rng: random.Random, cx: float, base: float, half_w: float, ramp: FoliageRamp, *,
                 n: int = 6, height: float = 6.0, spread: float = 0.52, blades: int = 5, width: float = 1.2,
                 avoid_center: float = 0.0, tone: int = 2, y_jitter: float = 0.8) -> None:
    """Ring of grass clumps around a tree foot (painted in front of the roots). Leaves the central
    root fingers visible: `avoid_center` is a half-width in pixels kept clear of tall clumps."""
    centres = []
    for i in range(n):
        f = (i + rng.uniform(0.10, 0.90)) / n
        x = cx + (f * 2 - 1) * half_w
        edge = abs(f * 2 - 1)
        if abs(x - cx) < avoid_center:
            continue
        centres.append((x, edge))
    for (x, edge) in centres:
        h = height * (0.58 + 0.55 * edge) * rng.uniform(0.86, 1.16)
        ty = min(base, base - rng.uniform(0.0, y_jitter) * (1.0 - edge * 0.5))
        grass_tuft(cv, x, ty, h, ramp, rng, blades=blades, spread=spread, width=width, tone=tone)
        # companion clump peeking out beside it (overlap = lush, gaps = texture)
        if rng.random() < 0.75:
            grass_tuft(cv, x + rng.uniform(-0.8, 0.8) * half_w * 0.20, base, h * rng.uniform(0.54, 0.74), ramp, rng,
                       blades=max(3, blades - 1), spread=spread * 1.05, width=width * 0.92, tone=max(1, tone - 1))


def pebble(cv: Canvas, x: float, y: float, r: float, rng: random.Random, base: RGB = (128, 124, 112), light: RGB = (176, 170, 154), dark: RGB = (76, 74, 68)) -> None:
    """Tiny 2–4px pebble at the base (flat tones, lit top-left)."""
    yy, xx = np.mgrid[0:cv.H, 0:cv.W]
    m = ((xx - x) / (r * 1.25)) ** 2 + ((yy - y) / (r * 0.82)) ** 2 <= 1.0
    if not m.any():
        return
    cv.write(m, base)
    hl = m & (((xx - (x - r * 0.3)) / (r * 0.72)) ** 2 + ((yy - (y - r * 0.3)) / (r * 0.5)) ** 2 <= 1.0)
    cv.write(hl, light)
    cv.write(m & ((xx - (x + r * 0.45)) ** 2 + (yy - (y + r * 0.35)) ** 2 <= (r * 0.55) ** 2), dark)
    cv.darken(shift_mask(m, 0, 1) & ~m & cv.op, 1)


def fallen_leaves(cv: Canvas, rng: random.Random, cx: float, base: float, half_w: float, ramp: FoliageRamp, n: int = 4) -> None:
    """A few crisp fallen leaves lying on the ground line next to the roots."""
    for _ in range(n):
        x = cx + rng.uniform(-half_w, half_w)
        y = base - rng.uniform(0.6, 1.4)
        ang = rng.choice((0.0, math.pi)) + rng.uniform(-0.30, 0.30)
        leaf(cv, x, y, ang, rng.uniform(2.8, 3.8), 1.15, ramp, rng.choice((1, 2)), occl=0, rib=False)


def ribbon_leaf(cv: Canvas, pts: Sequence[tuple[float, float]], widths: Sequence[float], ramp: FoliageRamp, tone: int,
                *, rib: bool = True, occl: int = 1, flat_shade: bool = False) -> np.ndarray | None:
    """Curved leaf/blade along a centreline (base -> tip). Lit half = tone+1, shaded half = tone-1,
    pale midrib; a single flat colour when flat_shade=True (used for fern pinnae)."""
    P = np.asarray(pts, dtype=np.float32)
    W = np.asarray(widths, dtype=np.float32)
    n = len(P)
    if n < 2:
        return None
    pad = float(W.max()) + 3.0
    h, w = cv.op.shape
    xa, xb = max(0, int(np.floor(P[:, 0].min() - pad))), min(w, int(np.ceil(P[:, 0].max() + pad)) + 1)
    ya, yb = max(0, int(np.floor(P[:, 1].min() - pad))), min(h, int(np.ceil(P[:, 1].max() + pad)) + 1)
    if xa >= xb or ya >= yb:
        return None
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    best_d = np.full(X.shape, 1e9, np.float32)
    best_t = np.zeros(X.shape, np.float32)
    best_s = np.zeros(X.shape, np.float32)
    for i in range(n - 1):
        x0, y0 = P[i]
        x1, y1 = P[i + 1]
        dx, dy = x1 - x0, y1 - y0
        L2 = max(1e-6, dx * dx + dy * dy)
        t = np.clip(((X - x0) * dx + (Y - y0) * dy) / L2, 0.0, 1.0)
        qx, qy = x0 + t * dx, y0 + t * dy
        d = (X - qx) ** 2 + (Y - qy) ** 2
        hw = W[i] + (W[i + 1] - W[i]) * t
        # normalised distance (so width changes along the leaf are respected)
        dn = np.sqrt(d) / np.maximum(hw, 0.35)
        better = dn < best_d
        best_d = np.where(better, dn, best_d)
        best_t = np.where(better, (i + t) / (n - 1), best_t)
        best_s = np.where(better, (X - qx) * dy - (Y - qy) * dx, best_s)
    inside = best_d <= 1.0
    if not inside.any():
        return None
    tones = np.array(ramp.tones, dtype=np.uint8)
    if flat_shade:
        cols = np.full(X.shape + (3,), tones[max(0, min(4, tone))], dtype=np.uint8)
    else:
        # world-space light test relative to the local centreline is approximated by the cross product sign
        # (which side of the leaf the pixel lies on) combined with the leaf's direction
        side = best_s
        t_ = np.clip(best_t, 0.0, 1.0)
        # local tangent from the nearest sample pair
        idx = np.clip((t_ * (n - 1)).astype(np.int32), 0, n - 2)
        tx = P[idx + 1, 0] - P[idx, 0]
        ty = P[idx + 1, 1] - P[idx, 1]
        lit_sign = (0.6 * ty - 0.8 * tx)  # sign convention correlates with top-left light
        lit = (side * lit_sign) > 0
        t = np.full(X.shape, int(tone), np.int16)
        t = np.where(lit, tone + 1, tone - 1)
        if rib:
            rb = best_d <= 0.16
            t = np.where(rb, tone + 1, t)
        t = np.where(t_ > 0.92, np.minimum(4, t + 1), t)
        t = np.clip(t, 0, 4)
        cols = tones[t]
    m = np.zeros((cv.H, cv.W), bool)
    m[ya:yb, xa:xb] = inside
    if occl > 0:
        cv.darken(shift_mask(m, 0, occl) & ~m & cv.op, 1)
    sub = cv.rgb[ya:yb, xa:xb]
    sub[inside] = cols[inside]
    cv.op[ya:yb, xa:xb] |= inside
    return m


# ===========================================================================
# V5.1 LEAF-CLUSTER DETAIL PASS
# Layered shingle puffs + pointed leaf tufts + tucked shadow pockets over every
# canopy / bush surface, plus dense nibs around the outer silhouette. All marks
# are 2-5px clusters derived from the underlying ramp tone (never 1px confetti).
# ===========================================================================
def _tone_lookup(ramp: FoliageRamp) -> dict[RGB, int]:
    return {tuple(c): i for i, c in enumerate(ramp.tones)}


def _tone_under(cv: Canvas, x: float, y: float, tidx: dict[RGB, int]) -> int:
    ix, iy = int(round(x)), int(round(y))
    if not (0 <= ix < cv.W and 0 <= iy < cv.H and cv.op[iy, ix]):
        return -1
    return tidx.get(tuple(int(v) for v in cv.rgb[iy, ix]), -1)


def _darken_ellipse_local(cv: Canvas, x: float, y: float, rx: float, ry: float, steps: int, exclude: np.ndarray | None = None) -> None:
    xa, xb = max(0, int(x - rx - 1.5)), min(cv.W, int(x + rx + 2.5))
    ya, yb = max(0, int(y - ry - 1.5)), min(cv.H, int(y + ry + 2.5))
    if xa >= xb or ya >= yb:
        return
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    m = ((X - x) / max(rx, 0.5)) ** 2 + ((Y - y) / max(ry, 0.5)) ** 2 <= 1.0
    m &= cv.op[ya:yb, xa:xb]
    if exclude is not None:
        m &= ~exclude[ya:yb, xa:xb]
    if not m.any():
        return
    full = np.zeros_like(cv.op)
    full[ya:yb, xa:xb] = m
    cv.darken(full, steps)


def leaf_tuft(cv: Canvas, x: float, y: float, ang: float, size: float, ramp: FoliageRamp, tone: int, rng,
              *, leaves: int = 2, spread: float = 0.85, width: float = 1.32, pocket: bool = True,
              pocket_steps: int = 1, base_pocket: bool = True) -> np.ndarray | None:
    """Tiny fan of 2–3 pointed leaves (lit half / shaded half) with a tucked dark pocket below."""
    offs = [0.0] if leaves <= 1 else ([-0.5, 0.5] if leaves == 2 else [-0.56, 0.0, 0.56])
    order = sorted(range(len(offs)), key=lambda i: -abs(offs[i]))  # outer leaves first, centre last
    ms = []
    for i in order:
        f = offs[i]
        a = ang + f * spread + rng.uniform(-0.07, 0.07)
        ln = size * (1.0 - 0.15 * abs(f)) * rng.uniform(0.90, 1.10)
        t = tone - (1 if (f > 0.30 and len(offs) >= 3) else 0)
        m = leaf(cv, x, y, a, ln, width, ramp, max(0, min(4, t)), rib=False, occl=0, stem=False)
        if m is not None:
            ms.append(m)
    if not ms:
        return None
    m_all = ms[0].copy()
    for m in ms[1:]:
        m_all |= m
    if pocket:
        # dark seam directly underneath + a deeper crescent under the base (reads as a recessed leaf pocket)
        b1 = (shift_mask(m_all, 0, 1) | shift_mask(m_all, 1, 1)) & ~m_all & cv.op
        b2 = (shift_mask(m_all, 0, 2) | shift_mask(m_all, 1, 2)) & ~m_all & ~b1 & cv.op
        cv.darken(b1, pocket_steps)
        cv.darken(b2, 1)
        if base_pocket:
            _darken_ellipse_local(cv, x + size * 0.20, y + 0.85, max(1.2, size * 0.60), 0.95, 2, exclude=m_all)
    return m_all


def cluster_puff(cv: Canvas, x: float, y: float, rx: float, ry: float, ramp: FoliageRamp, rng, body: int, *,
                 hi_thr: float = 0.30, lo_thr: float = -0.26, deep_thr: float = -0.72, occl: int = 2,
                 occl_steps: int = 1, arcs: int = 1, bubbles: int = 3) -> np.ndarray | None:
    """Chunky scalloped leaf-cluster shingle: flat body anchored to the underlying tone, a lit
    top-left crescent, a shaded bottom-right crescent and a 1px recessed seam underneath.
    (A mini version of the big-cloud shading so small puffs never flood whole regions with contrast.)"""
    mask, blobs = cv.cloud_mask(x, y, rx, ry, rng=rng, style="clump", bubbles=bubbles, tips=0)
    if not mask.any():
        return None
    cv.occlude(mask, depth=occl, steps=occl_steps)
    X, Y = cv.X, cv.Y
    u = (X - x) / max(rx, 0.8)
    v = (Y - y) / max(ry, 0.8)
    L = -(u * 0.60 + v * 0.80) + 0.11 * np.sin((X * 0.82 + Y * 0.66) * 1.9 + rng.uniform(0.0, TAU))
    tone = np.full(mask.shape, body, np.int16)
    tone = np.where(L > hi_thr, body + 1, tone)
    tone = np.where(L > 0.76, body + 2, tone)
    tone = np.where(L < lo_thr, body - 1, tone)
    tone = np.where(L < deep_thr, body - 2, tone)
    tone = np.clip(tone, 0, 4)
    tones = np.array(ramp.tones, dtype=np.uint8)
    cv.write_colors(mask, tones[tone])
    # one or two sub-clump seam arcs on the shaded lip of the bubble cluster
    for _ in range(arcs if (rx * ry > 7.5 and len(blobs) > 1) else 0):
        bx, by, ax, ay = rng.choice(blobs[1:])
        ang = np.arctan2(Y - by, X - bx)
        a0 = rng.uniform(0.15, 0.60)
        a1 = a0 + rng.uniform(0.65, 1.15)
        rel = (ang - a0) % TAU
        rad = ((X - bx) / ax) ** 2 + ((Y - by) / ay) ** 2
        arc = mask & (rel <= (a1 - a0)) & (rad >= 0.52) & (rad <= 0.98) & (L < 0.12)
        if arc.sum() >= 2:
            cv.darken(arc, 1)
    return mask


def leaf_puff(cv: Canvas, x: float, y: float, r: float, ramp: FoliageRamp, tone: int, rng, *,
              leaves: int = 2, wobble: float = 0.8, teeth: float = 0.7, arcs: int = 1, ry_ratio: float = 0.82,
              hi_thr: float = 0.27, lo_thr: float = -0.24, bubbles: int = 3, seam_steps: int = 1) -> None:
    """One chunky scalloped leaf-cluster shingle with a few leaves sprouting from its crown."""
    body = max(0, min(3, tone))
    cluster_puff(cv, x, y, r, r * ry_ratio, ramp, rng, body, arcs=arcs, bubbles=bubbles, hi_thr=hi_thr, lo_thr=lo_thr, occl_steps=seam_steps)
    if leaves > 0:
        ang = -math.pi / 2 + rng.uniform(-0.80, 0.55)
        leaf_tuft(cv, x - r * 0.25, y - r * 0.42, ang, r * rng.uniform(0.86, 1.12) + 0.5, ramp, min(3, max(1, tone)), rng,
                  leaves=leaves, spread=0.88, width=1.5, pocket=False)


def _pick_spot(rng, spots, weights, rad_max: float = 0.92):
    sp = rng.choices(spots, weights=weights, k=1)[0]
    a = rng.uniform(0, TAU)
    rad = math.sqrt(rng.uniform(0.0, 1.0)) * rad_max
    return sp[0] + math.cos(a) * sp[2] * rad, sp[1] + math.sin(a) * sp[3] * rad, sp


def leaf_detail_pass(cv: Canvas, rng, spots: Sequence[tuple[float, float, float, float, int]], ramp: FoliageRamp, *,
                     px_per_item: float = 148.0, min_dist: float = 8.8, puff_ratio: float = 0.84, size: float = 6.0,
                     rim: bool = True, rim_px: float = 152.0, rim_len: float = 6.2, max_items: int | None = None,
                     rim_min_dist: float = 4.6, puff_min_r: float = 4.8, puff_max_r: float = 6.9,
                     rim_tone_boost: int = 0, max_rim: int | None = None, leaves_ratio: float = 0.55,
                     puff_leaf_p: float = 0.28) -> None:
    """Cover the canopy/bush surface with overlapping leaf-cluster shingles, pointed leaf tufts,
    recessed dark pockets and dense leafy nibs along the real silhouette."""
    if not spots:
        return
    tidx = _tone_lookup(ramp)
    area = sum(math.pi * s[2] * s[3] for s in spots) * 0.60
    weights = [max(1.0, s[2] * s[3]) for s in spots]
    n = max(4, int(area / max(5.0, px_per_item)))
    if max_items is not None:
        n = min(n, max_items)
    placed: list[tuple[float, float]] = []

    def far(x: float, y: float, md: float) -> bool:
        md2 = md * md
        for (px, py) in placed:
            if (px - x) ** 2 + (py - y) ** 2 < md2:
                return False
        return True

    made = 0
    tries = 0
    while made < n and tries < n * 7:
        tries += 1
        x, y, _sp = _pick_spot(rng, spots, weights, 0.93)
        ti = _tone_under(cv, x, y, tidx)
        if ti < 0:
            continue
        if ti == 0 and rng.random() < 0.58:
            continue  # keep the deepest pockets dark and calm
        md = min_dist * (0.95 if ti >= 2 else 1.08)
        if not far(x, y, md):
            continue
        placed.append((x, y))
        made += 1
        if ti >= 1 and rng.random() < puff_ratio:
            r = min(puff_max_r, max(puff_min_r, size * rng.uniform(0.82, 1.16)))
            nl = 0 if rng.random() > puff_leaf_p else rng.choice((1, 2, 2))
            leaf_puff(cv, x, y - 0.2, r, ramp, ti, rng, leaves=nl, bubbles=3, arcs=2 if r > 4.2 else 1,
                      seam_steps=1)
        elif rng.random() < max(leaves_ratio, 1e-6):
            ang = -math.pi / 2 + rng.uniform(-0.92, 0.78)
            # V6 finer foliage: one- or two-leaf sprigs a touch smaller than the cluster puffs
            leaf_tuft(cv, x, y, ang, size * rng.uniform(0.86, 1.14), ramp, min(3, max(0, ti)), rng,
                      leaves=1 if rng.random() < 0.45 else 2, spread=0.92, width=1.10, pocket=True)

    if rim:
        nr = max(4, int(area / max(12.0, rim_px)))
        if max_rim is not None:
            nr = min(nr, max_rim)
        rplaced: list[tuple[float, float]] = []
        rmade = 0
        rtries = 0
        while rmade < nr and rtries < nr * 10:
            rtries += 1
            sp = rng.choices(spots, weights=weights, k=1)[0]
            a = rng.uniform(0, TAU)
            # 3/4 of rim leaves on the lit/top arc, the rest on the flanks / underside
            if rng.random() < 0.70:
                a = rng.uniform(-math.pi * 1.05, 0.18)
            rad = rng.uniform(0.93, 1.01)
            x = sp[0] + math.cos(a) * sp[2] * rad
            y = sp[1] + math.sin(a) * sp[3] * rad
            ox, oy = x + math.cos(a) * 2.6, y + math.sin(a) * 2.6
            iox, ioy = int(round(ox)), int(round(oy))
            if 0 <= iox < cv.W and 0 <= ioy < cv.H and cv.op[ioy, iox]:
                continue  # not a real silhouette point
            ti = _tone_under(cv, x, y, tidx)
            if ti < 0:
                continue
            if any((px - x) ** 2 + (py - y) ** 2 < rim_min_dist ** 2 for (px, py) in rplaced):
                continue
            rplaced.append((x, y))
            rmade += 1
            facing = -(math.cos(a) * 0.62 + math.sin(a) * 0.80)
            t = min(3, max(0, ti + (1 if facing > 0.05 else 0) + rim_tone_boost))
            ln = rim_len * rng.uniform(0.80, 1.12) * (1.0 - 0.18 * (t == 0))
            # nib leaves: slightly inside the silhouette, pointing outward, so the rim gets crisp leaf lobes
            leaf_tuft(cv, x - math.cos(a) * 1.0, y - math.sin(a) * 1.0, a + rng.uniform(-0.16, 0.16), ln, ramp, min(3, t), rng,
                      leaves=rng.choice((1, 2, 2)), spread=0.90, width=rng.uniform(1.10, 1.38), pocket=True,
                      pocket_steps=1, base_pocket=True)


def needle_tuft(cv: Canvas, rng, x: float, y: float, ang: float, length: float, ramp: FoliageRamp, tone: int, *,
                n: int | None = None, spread: float = 1.34, width: float = 1.04, pocket: bool = True,
                pocket_steps: int = 1) -> np.ndarray | None:
    """Bristling fan of 3–5 pointed needles with a dark tucked under-pocket."""
    n = n or rng.choice((3, 3, 4))
    ms = []
    for i in range(n):
        f = (i / max(1, n - 1)) * 2.0 - 1.0
        a = ang + f * spread * 0.5 + rng.uniform(-0.05, 0.05)
        ln = length * (0.82 + 0.24 * (1.0 - abs(f))) * rng.uniform(0.90, 1.08)
        t = tone + (1 if f < -0.15 else 0) - (1 if f > 0.50 else 0)
        m = leaf(cv, x, y, a, ln, width, ramp, max(0, min(4, t)), rib=False, occl=0, stem=False)
        if m is not None:
            ms.append(m)
    if not ms:
        return None
    m_all = ms[0].copy()
    for m in ms[1:]:
        m_all |= m
    if pocket:
        b1 = (shift_mask(m_all, 0, 1) | shift_mask(m_all, 1, 1)) & ~m_all & cv.op
        b2 = (shift_mask(m_all, 0, 2) | shift_mask(m_all, 1, 2)) & ~m_all & ~b1 & cv.op
        cv.darken(b1, pocket_steps)
        cv.darken(b2, 1)
        _darken_ellipse_local(cv, x + 0.4, y + 1.0, 2.2, 1.25, 2, exclude=m_all)
    return m_all


def needle_detail_pass(cv: Canvas, rng, spots: Sequence[tuple[float, float, float, float, int]], ramp: FoliageRamp, *,
                       px_per_item: float = 92.0, min_dist: float = 8.2, length: float = 6.6,
                       edge_per_spot: int = 2, max_items: int | None = None, shingles: float = 0.74) -> None:
    """Conifer leaf detail: shingled needle shelves, sprouting needle fans on the surface, and
    bristling needle fingers drooping from every bough tip with dark pockets underneath."""
    if not spots:
        return
    tidx = _tone_lookup(ramp)
    area = sum(math.pi * s[2] * s[3] for s in spots) * 0.60
    weights = [max(1.0, s[2] * s[3]) for s in spots]
    n = max(5, int(area / max(6.0, px_per_item)))
    if max_items is not None:
        n = min(n, max_items)
    placed: list[tuple[float, float]] = []
    made = 0
    tries = 0
    while made < n and tries < n * 7:
        tries += 1
        x, y, sp = _pick_spot(rng, spots, weights, 0.90)
        ti = _tone_under(cv, x, y, tidx)
        if ti < 0:
            continue
        if any((px - x) ** 2 + (py - y) ** 2 < min_dist ** 2 for (px, py) in placed):
            continue
        placed.append((x, y))
        made += 1
        dyf = (y - sp[1]) / max(1.0, sp[3])
        if rng.random() < shingles and ti >= 1:
            # small overlapping needle shelf (shingle) sitting on the bough
            r = rng.uniform(4.3, 6.2)
            cv.paint_cloud(x, y, r, r * 0.54, ramp, body=min(3, ti), style="droop", bubbles=3, rng=rng, occl=2,
                           occl_steps=1, arcs=1, tips=0, hi_scale=0.36, sh_scale=0.32, wobble=0.7, teeth=0.8)
            needle_tuft(cv, rng, x - 0.8, y - 1.0, -math.pi / 2 + rng.uniform(-0.8, 0.7), length * 0.94, ramp,
                        min(3, max(1, ti)), n=3, spread=1.24, width=1.02, pocket=False)
        else:
            if dyf > 0.18:
                ang = math.pi / 2 + rng.uniform(-0.85, 0.85)   # drooping lower needles
            else:
                ang = -math.pi / 2 + rng.uniform(-1.0, 0.95)
            needle_tuft(cv, rng, x, y, ang, length * rng.uniform(1.02, 1.32), ramp, min(3, max(0, ti)), n=rng.choice((3, 3, 4)),
                        spread=1.30, width=1.02, pocket=True)
    # guaranteed drooping needle fingers at the bough rims
    for sp in spots:
        sx, sy, srx, sry = sp[0], sp[1], sp[2], sp[3]
        for k in range(edge_per_spot):
            a = rng.choice((rng.uniform(0.25, 0.88) * math.pi, rng.uniform(0.05, 0.42) * math.pi, rng.uniform(0.58, 0.95) * math.pi,
                            rng.uniform(-0.30, 0.30) * math.pi, rng.uniform(0.70, 1.30) * math.pi))
            rad = rng.uniform(0.80, 0.99)
            x = sx + math.cos(a) * srx * rad
            y = sy + math.sin(a) * sry * rad
            ti = _tone_under(cv, x, y, tidx)
            if ti < 0:
                continue
            # only on real edges (outward 2px must be transparent)
            ox, oy = x + math.cos(a) * 2.4, y + math.sin(a) * 2.4
            iox, ioy = int(round(ox)), int(round(oy))
            if 0 <= iox < cv.W and 0 <= ioy < cv.H and cv.op[ioy, iox]:
                continue
            ang = a + rng.uniform(-0.25, 0.25)
            facing = -(math.cos(ang) * 0.55 + math.sin(ang) * 0.8)
            t = min(3, max(0, ti + (1 if facing > 0.05 else 0)))
            needle_tuft(cv, rng, x - math.cos(a) * 1.2, y - math.sin(a) * 1.2, ang, length * rng.uniform(1.06, 1.38), ramp, t,
                        n=rng.choice((3, 3, 4)), spread=1.24, width=1.02, pocket=True, pocket_steps=1)
