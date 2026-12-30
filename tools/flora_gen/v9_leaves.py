"""V9.2 visible-leaf pixel-art foliage & trunk primitives.

Craft principles (honoring crisp 16-bit Pixel Crawler craft + unmistakably visible leaves):
  * REAL SHINGLED LEAF-TIER CUSHIONS (ZERO bald smooth eggs, ZERO pimple dots, ZERO confetti):
    Every bough mass is constructed from layered arched rows of bold, sculpted, overlapping
    pixel-art leaves (6–11 px long, 2.5–4.5 px wide). Each row shares a clean flat value
    plane (deep shadow -> shade -> mid -> sunlit -> crisp top-left highlight tips), with a
    deliberate 1 px dark tucked seam ONLY beneath the hanging leaf tips of overhanging rows.
    The outer silhouette is dramatically scalloped with real protruding leaf blades!
  * LUSH DROOPING CONIFER FRONDS (ZERO sausage tires, ZERO sharp origami shards):
    Each spruce/fir/alpine bough sweeps outward and gently downward with fuller curved
    shoulders and soft-pointed drooping pine-needle tufts separated by deep cool shadow
    voids. Snow sits in plush, coherent, rounded scalloped pillows on upper bough crests.
  * INTEGRATED TRUNKS, CAVITIES & HEIGHT DISCIPLINE:
    Curved tapered trunks sit naturally behind lower leaf cushions; limbs emerge from a
    deep dark shadowed cavity and tuck cleanly under foliage pads.
  * SINGLE 1 px WARM-UMBER OUTLINE around finished sprite silhouette only; 0/255 alpha art
    + soft contact shadow rows.
"""

from __future__ import annotations

import math
import random
from typing import Sequence

import numpy as np

from palettes_v5 import BarkRamp, FoliageRamp, INK, RGB
from v6_engine import Canvas, TAU, shift_mask


# ---------------------------------------------------------------------------
# Crisp flat cel-band quantization helper (ZERO fuzzy Bayer gradients)
# ---------------------------------------------------------------------------
def _step_bands(
    val: np.ndarray,
    thresholds: Sequence[float],
    *,
    lo: int = 0,
    hi: int = 4,
) -> np.ndarray:
    """Map scalar field `val` into clean, hard-edged integer cel bands [lo..hi]."""
    t = np.zeros(val.shape, dtype=np.int16)
    for thr in thresholds:
        t += (val > thr).astype(np.int16)
    return np.clip(t, lo, hi)


def dither_last_tube(
    cv: Canvas,
    ramp: BarkRamp | FoliageRamp,
    *,
    bands: Sequence[float] | None = None,
    width: float = 0.28,
    tone_floor: int = 0,
    tone_cap: int = 4,
) -> None:
    """No-op kept for compatibility: trunks use crisp hard-edged cel bands from paint_tube."""
    return None


# ---------------------------------------------------------------------------
# Fast local bounding-box & occlusion helpers
# ---------------------------------------------------------------------------
def _bbox(cv: Canvas, x: float, y: float, pad: float) -> tuple[int, int, int, int]:
    b = int(math.ceil(pad)) + 2
    xa = max(0, int(math.floor(x)) - b)
    xb = min(cv.W, int(math.ceil(x)) + b + 1)
    ya = max(0, int(math.floor(y)) - b)
    yb = min(cv.H, int(math.ceil(y)) + b + 1)
    return xa, xb, ya, yb


def _carve_recess_under(cv: Canvas, mask: np.ndarray, *, depth: int = 2, dx: int = 0,
                        ink_lip: bool = False, restrict: np.ndarray | None = None) -> None:
    """Darken already-painted pixels tucked directly under `mask`."""
    if not mask.any():
        return
    if ink_lip:
        lip = shift_mask(mask, dx, 1) & ~mask & cv.op
        if restrict is not None:
            lip &= restrict
        if lip.any():
            cv.rgb[lip] = INK
    for d in range(1, depth + 1):
        if d == 1 and ink_lip:
            continue
        band = shift_mask(mask, dx, d) & ~mask & cv.op
        if restrict is not None:
            band &= restrict
        if band.any():
            cv.darken(band, 1 if d >= 2 else 2)


def _shade_overlap_shadow(cv: Canvas, mask: np.ndarray, *, dx: int = 1, dy: int = 2,
                          steps: int = 1, restrict: np.ndarray | None = None) -> None:
    sh = shift_mask(mask, dx, dy) & ~mask & cv.op
    if restrict is not None:
        sh &= restrict
    if sh.any():
        cv.darken(sh, steps)


# ---------------------------------------------------------------------------
# Crisp sculpted individual pixel-art leaf mask & stamper
# ---------------------------------------------------------------------------
def _leaf_mask_local(X: np.ndarray, Y: np.ndarray, x: float, y: float, ang: float,
                     length: float, width: float, *, curve: float = 0.0,
                     shape: str = "oak") -> np.ndarray:
    """Return boolean mask for one crisp, unmistakable, hand-pixelated leaf silhouette."""
    L = max(3.5, float(length))
    Wd = max(1.2, float(width))
    ca, sa = math.cos(ang), math.sin(ang)
    px = X - x
    py = Y - y
    u = px * ca + py * sa
    v = -px * sa + py * ca
    tn = np.clip(u / L, 0.0, 1.0)
    vc = v - curve * L * (tn * (1.0 - tn)) * 1.85
    if shape == "needle":
        # Lush slightly plump conifer needle-tuft finger (rounded shoulder, crisp tip!)
        hw = Wd * (np.clip(np.sin(math.pi * (tn ** 0.62)), 0.0, 1.0) ** 0.50) * (1.0 - 0.18 * tn)
    elif shape == "narrow":
        # Willow / palm / grass lance blade
        hw = Wd * (np.clip(np.sin(math.pi * (tn ** 0.72)), 0.0, 1.0) ** 0.62)
    elif shape == "maple":
        # Crisp pointed maple leaf lobe
        base = np.clip(np.sin(math.pi * (tn ** 0.66)), 0.0, 1.0) ** 0.54
        hw = Wd * base * (1.0 + 0.24 * np.sin(tn * math.pi * 3.0))
    elif shape == "blossom":
        # Plump rounded blossom cluster
        hw = Wd * (np.clip(np.sin(math.pi * (tn ** 0.82)), 0.0, 1.0) ** 0.50)
    elif shape == "birch":
        # Clean teardrop birch leaf
        hw = Wd * (np.clip(np.sin(math.pi * (tn ** 0.70)), 0.0, 1.0) ** 0.70)
    else:  # "oak" — lush broad scalloped leaf with crisp tip
        base = np.clip(np.sin(math.pi * (tn ** 0.76)), 0.0, 1.0) ** 0.56
        hw = Wd * base * (1.0 + 0.16 * np.sin(tn * math.pi * 4.0))
    return (u >= -0.35) & (u <= L) & (np.abs(vc) <= hw)


def stamp_leaf(cv: Canvas, x: float, y: float, ang: float, length: float, width: float,
               ramp: FoliageRamp, tone: int, *, curve: float = 0.0, shape: str = "oak",
               lit_edge: bool = True, midrib: bool = False, occl_below: bool = True,
               dark_tuck: bool = False, only_inside: np.ndarray | None = None) -> None:
    """Stamp one clean, flat-shaded pixel-art leaf with crisp sunlit fold & optional tuck."""
    L = max(3.5, float(length))
    Wd = max(1.2, float(width))
    pad = L + Wd + abs(curve) * L + 2.5
    xa, xb, ya, yb = _bbox(cv, x, y, pad)
    if xa >= xb or ya >= yb:
        return
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    inside = _leaf_mask_local(X, Y, x, y, ang, L, Wd, curve=curve, shape=shape)
    if only_inside is not None:
        inside &= only_inside[ya:yb, xa:xb]
    if not inside.any():
        return

    tones = np.array(ramp.tones, dtype=np.uint8)
    ca, sa = math.cos(ang), math.sin(ang)
    px = X - x
    py = Y - y
    u = px * ca + py * sa
    v = -px * sa + py * ca
    tn = np.clip(u / L, 0.0, 1.0)
    vc = v - curve * L * (tn * (1.0 - tn)) * 1.85

    t = np.full(inside.shape, max(0, min(4, tone)), dtype=np.int16)
    if lit_edge and Wd >= 1.85 and L >= 4.5:
        sun_v = (-0.56) * (-sa) + (-0.82) * ca
        sun_u = (-0.56) * ca + (-0.82) * sa
        if abs(sun_v) > 0.25:
            # Crisp hard-edged blade fold: sunlit half vs shaded half (ZERO Bayer fade)
            if tone >= 2:
                t = np.where((vc * sun_v) > 0.22, np.minimum(4, t + 1), t)
            t = np.where((vc * sun_v) < -0.58, np.maximum(0, t - 1), t)
        if sun_u > 0.30 and tone >= 2:
            t = np.where(tn > 0.72, np.minimum(4, t + 1), t)
    if midrib and L >= 6.8 and Wd >= 2.2:
        rb = (np.abs(vc) <= 0.42) & (tn >= 0.14) & (tn <= 0.78)
        t = np.where(rb, np.minimum(4, tone + 1), t)
    t = np.clip(t, 0, 4)

    if occl_below:
        sub_op = cv.op[ya:yb, xa:xb]
        oc = shift_mask(inside, 0, 1) & ~inside & sub_op
        if oc.any():
            if dark_tuck:
                cv.rgb[ya:yb, xa:xb][oc] = tones[max(0, tone - 2)]
            else:
                gm = np.zeros((cv.H, cv.W), bool)
                gm[ya:yb, xa:xb] = oc
                cv.darken(gm, 1)

    cv.rgb[ya:yb, xa:xb][inside] = tones[t][inside]
    cv.op[ya:yb, xa:xb] |= inside


# ---------------------------------------------------------------------------
# Signature V9.2 shingled leaf-tier bough cushion (ZERO pimples, REAL leaves!)
# ---------------------------------------------------------------------------
def sculpted_bough(cv: Canvas, cx: float, cy: float, rx: float, ry: float,
                   ramp: FoliageRamp, rng: random.Random, *, body: int = 2,
                   shape: str = "oak", leaf_scale: float = 1.0,
                   flat_bottom: float | None = None,
                   ink_lip: bool = True, hero_leaves: int = -1,
                   highlight_cap: bool = True, recess_depth: int = 2,
                   accent: RGB | None = None, accent_count: int = 0,
                   accent_center: RGB = (242, 211, 95)) -> np.ndarray:
    """Paint one lush, unmistakably LEAFY 3D bough cushion from shingled rows of real leaves!

    How it avoids BOTH "confetti gravel" AND "smooth bald eggs with pimples":
      1) Constructs the bough silhouette from overlapping sub-lobes FRINGED generously with
         bold outward-pointing leaf blades (extending cleanly past the core!).
      2) Paints the ENTIRE cushion as 4–7 shingled horizontal-arched rows of overlapping
         sculpted pixel leaves (bottom -> top!). Each leaf in a row shares a smooth macro
         3D light-field tone (so macro form reads effortlessly like Pixel Crawler!), while
         the crisp 1 px dark seam tucked ONLY under each leaf's lower rim makes every
         single overlapping leaf unmistakable at 1x, 2x, and 4x zoom!
      3) Adds clean sunlit tip highlights strictly on top-left crests — NO isolated pimples!
    """
    rx = max(5.0, float(rx))
    ry = max(4.2, float(ry))
    l_len = max(6.2, min(11.4, 7.6 * leaf_scale * (0.76 + 0.008 * (rx + ry))))
    l_w = max(2.6, min(4.6, l_len * (0.45 if shape in ("oak", "blossom", "maple") else 0.36)))
    if shape == "narrow":
        l_len *= 1.08
        l_w = max(2.0, l_w * 0.78)

    pad = max(rx, ry) * 1.40 + l_len + 4.0
    xa, xb, ya, yb = _bbox(cv, cx, cy, pad)
    if xa >= xb or ya >= yb:
        return np.zeros((cv.H, cv.W), bool)
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]

    # 1) Organic multi-lobe base silhouette fringed boldly with real outward-pointing leaves
    lobes = max(4, min(6, int(round((rx + ry) / 10.0))))
    core = ((X - cx) / max(1.0, rx * 0.78)) ** 2 + ((Y - cy) / max(1.0, ry * 0.76)) ** 2 <= 1.0
    ph0 = rng.uniform(0, TAU)
    for i in range(lobes):
        a = ph0 + i * TAU / lobes + rng.uniform(-0.22, 0.22)
        bx = cx + math.cos(a) * rx * rng.uniform(0.30, 0.48)
        by = cy + math.sin(a) * ry * rng.uniform(0.28, 0.46)
        core |= ((X - bx) / max(1.0, rx * rng.uniform(0.38, 0.54))) ** 2 + ((Y - by) / max(1.0, ry * rng.uniform(0.38, 0.52))) ** 2 <= 1.0

    # Generous protruding leaf blades ringing the silhouette (clearly serrated, NEVER smooth egg!)
    perim = math.pi * (3 * (rx + ry) - math.sqrt(max(0.0, (3 * rx + ry) * (rx + 3 * ry))))
    n_rim = max(9, int(round(perim / max(4.8, l_w * 1.52))))
    a0 = rng.uniform(0, TAU)
    rim_leaves = np.zeros_like(core)
    for i in range(n_rim):
        ta = a0 + (i / n_rim) * TAU + rng.uniform(-0.10, 0.10)
        ca, sa = math.cos(ta), math.sin(ta)
        # root right on the core rim so blades genuinely stick OUT!
        rr = rng.uniform(0.76, 0.90)
        lx = cx + ca * rx * rr
        ly = cy + sa * ry * rr
        if flat_bottom is not None and ly > flat_bottom - 1.5:
            continue
        o_ang = math.atan2(sa * ry * 1.1 + (0.28 * ry if sa > 0.15 else 0.0), ca * rx)
        rim_leaves |= _leaf_mask_local(X, Y, lx, ly, o_ang,
                                       l_len * rng.uniform(0.86, 1.18),
                                       l_w * rng.uniform(0.88, 1.12),
                                       curve=rng.uniform(-0.14, 0.14), shape=shape)

    sub_mask = core | rim_leaves
    if flat_bottom is not None:
        sub_mask &= Y <= flat_bottom
    if not sub_mask.any():
        return np.zeros((cv.H, cv.W), bool)

    full_mask = np.zeros((cv.H, cv.W), bool)
    full_mask[ya:yb, xa:xb] = sub_mask

    # Crisp dark occlusion shadow carved onto rear boughs & limbs beneath this cushion
    _carve_recess_under(cv, full_mask, depth=recess_depth, dx=0, ink_lip=ink_lip)
    _shade_overlap_shadow(cv, full_mask, dx=1, dy=recess_depth + 1, steps=1)

    # 2) Paint solid deep shadow backing (zero pinholes between shingled leaves!)
    tones = np.array(ramp.tones, dtype=np.uint8)
    t_deep = max(0, body - 2)
    t_shd = max(0, body - 1) if body >= 1 else 1
    t_mid = max(0, min(3, body)) if body >= 1 else 1
    t_lit = min(4, body + 1)
    t_hi = min(4, body + 2)

    u_all = (X - cx) / max(1.0, rx)
    v_all = (Y - cy) / max(1.0, ry)
    L_all = -(u_all * 0.56 + v_all * 0.82)
    # Subtle low-frequency organic warp breaks up ruler-straight diagonal band cuts
    # so cel bands read like hand-grouped foliage clusters, NEVER a math-sliced sphere.
    ph = rng.uniform(0.0, TAU)
    warp_all = 0.09 * np.sin(u_all * 4.2 + ph) + 0.07 * np.cos(v_all * 4.8 - ph * 0.7)

    # Crisp flat cel-banded cushion backing (ZERO Bayer checkerboard)
    base_lut = np.array([t_deep, t_shd, t_mid, t_lit if body >= 1 else t_mid], dtype=np.int16)
    base_idx = _step_bands(L_all + warp_all, [-0.52, -0.12, 0.34], lo=0, hi=3)
    buf_t = base_lut[base_idx]

    leaf_hi = t_hi if (highlight_cap and body >= 2) else t_lit
    leaf_lut = np.array([t_deep, t_shd, t_mid, t_lit, leaf_hi], dtype=np.int16)

    # 3) Shingled arched rows of REAL, legible overlapping leaves painted BOTTOM -> TOP!
    #    Every single leaf takes its flat color from the macro 3D dome light field so
    #    big volume stays calm and cohesive — while crisp 1 px dark tucked seams under
    #    the lower blade edge show real individual leaf layering!
    row_step = max(4.2, l_len * 0.56)
    col_step = max(4.8, l_w * 1.56)
    y_bot = min(flat_bottom - 1.5, cy + ry * 0.78) if flat_bottom is not None else (cy + ry * 0.78)
    y_top = cy - ry * 0.84
    if hero_leaves != 0:
        row_y = y_bot
        row_idx = 0
        while row_y >= y_top:
            x_off = (col_step * 0.5) if (row_idx % 2) else 0.0
            row_x = cx - rx * 0.86 + x_off
            while row_x <= cx + rx * 0.86:
                jx = row_x + rng.uniform(-1.3, 1.3)
                jy = row_y + rng.uniform(-1.0, 1.0)
                du = (jx - cx) / max(1.0, rx)
                dv = (jy - cy) / max(1.0, ry)
                # only plant leaves whose root sits inside the cushion core
                if du * du + dv * dv <= 0.96:
                    # outward & slightly drooping leaf orientation (natural umbrella flow!)
                    if shape == "narrow":
                        lang = math.pi * 0.5 + du * 0.42 + rng.uniform(-0.14, 0.14)
                    elif dv < -0.18:
                        # top dome leaves arch slightly up-and-out
                        lang = math.atan2(dv * 0.65 - 0.32, du * 0.95) + rng.uniform(-0.18, 0.18)
                    else:
                        # side & lower leaves shingle downward-and-out
                        lang = math.pi * 0.5 + du * 0.72 + rng.uniform(-0.16, 0.16)

                    ln = l_len * rng.uniform(0.86, 1.12)
                    wd = l_w * rng.uniform(0.90, 1.10)
                    lf = _leaf_mask_local(X, Y, jx, jy, lang, ln, wd,
                                          curve=du * 0.14, shape=shape) & sub_mask
                    if lf.any():
                        lv = -(du * 0.56 + dv * 0.82) + (
                            0.09 * math.sin(du * 4.2 + ph) + 0.07 * math.cos(dv * 4.8 - ph * 0.7)
                        )
                        # Distinct, bold flat cel tone per overlapping pixel leaf!
                        if lv < -0.42:
                            lt = t_deep
                        elif lv < -0.04:
                            lt = t_shd
                        elif lv < 0.34:
                            lt = t_mid
                        elif lv < 0.68 or not highlight_cap or body < 2:
                            lt = t_lit
                        else:
                            lt = t_hi

                        # Crisp 1 px tucked occlusion crescent directly beneath THIS leaf's lower rim!
                        tuck = shift_mask(lf, 0, 1) & ~lf & sub_mask
                        # Also darken 1 px on the shadow-side (right) edge when lit
                        if lt >= t_mid:
                            tuck |= shift_mask(lf, 1, 1) & ~lf & sub_mask & (buf_t >= lt)
                        # Drop 1 tone cleanly (deepest pockets stay dark but not speckled black!)
                        buf_t[tuck] = np.maximum(t_deep, np.minimum(buf_t[tuck], lt - 1))
                        # Solid flat hand-placed cel leaf plane!
                        buf_t[lf] = lt
                        # Clean 1 px upper-left sunlit rim ONLY along the exposed top crest of a
                        # leaf directly beneath the highlight cap (no floating circular dots!)
                        if highlight_cap and body >= 2 and lt == t_lit and lv >= 0.46:
                            top_rim = lf & ~shift_mask(lf, 0, 1) & (
                                ((X - cx) / max(1.0, rx)) * 0.56 + ((Y - cy) / max(1.0, ry)) * 0.82 < -0.22
                            )
                            buf_t[top_rim] = t_hi
                row_x += col_step
            row_y -= row_step
            row_idx += 1

    # Write final crisp cushion colors onto canvas
    cv.rgb[ya:yb, xa:xb][sub_mask] = tones[np.clip(buf_t, 0, 4)][sub_mask]
    cv.op[ya:yb, xa:xb] |= sub_mask

    # Crisp blossoms nestled cleanly on sunlit surface
    if accent is not None and accent_count > 0:
        for _ in range(accent_count):
            ang = rng.uniform(0, TAU)
            rr = rng.uniform(0.14, 0.72)
            bx = int(round(cx + math.cos(ang) * rx * rr))
            by = int(round(cy + math.sin(ang) * ry * rr))
            if 1 <= bx < cv.W - 1 and 1 <= by < cv.H - 1 and full_mask[by, bx]:
                cv.rgb[by - 1 : by + 2, bx] = accent
                cv.rgb[by, bx - 1 : bx + 2] = accent
                if rng.random() < 0.7:
                    cv.rgb[by, bx] = accent_center
    return full_mask


# ---------------------------------------------------------------------------
# Lush drooping conifer bough sprays (NO sausages, NO sharp origami shards!)
# ---------------------------------------------------------------------------
def _conifer_bough_spray_mask(cv: Canvas, x0: float, y0: float, ang: float, length: float,
                              droop: float, width: float, fingers: int, rng: random.Random) -> np.ndarray:
    """One lush drooping conifer bough composed of plump, overlapping, soft-pointed
    pine-needle tufts fanning gracefully outward and downward."""
    m = np.zeros((cv.H, cv.W), bool)
    pad = length + abs(droop) * length + width + 6.0
    xa, xb, ya, yb = _bbox(cv, x0 + math.cos(ang) * length * 0.5, y0 + math.sin(ang) * length * 0.5, pad)
    if xa >= xb or ya >= yb:
        return m
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    sub = np.zeros_like(X, dtype=bool)
    ca, sa = math.cos(ang), math.sin(ang)
    side_sign = 1.0 if ca >= 0 else -1.0

    # Continuous lush arched pine bough spine so outer tufts NEVER detach!
    n_spine = max(6, int(math.ceil(length / max(3.0, width * 0.42))))
    for i in range(n_spine + 1):
        s = i / n_spine
        sx = x0 + ca * length * s * 0.86
        sy = y0 + sa * length * s * 0.44 + droop * length * (s * s) * 0.50
        srx = max(2.8, width * (0.76 - 0.14 * s))
        sry = max(2.6, width * (0.62 - 0.10 * s))
        sub |= ((X - sx) / srx) ** 2 + ((Y - sy) / sry) ** 2 <= 1.0

    # Plump drooping needle-tuft fingers hanging cleanly along the continuous bough!
    n_f = max(4, int(round(length / max(5.2, width * 0.72))))
    for i in range(n_f):
        s = i / max(1, n_f - 1) if n_f > 1 else 0.5
        bx = x0 + ca * length * s * 0.84
        by = y0 + sa * length * s * 0.44 + droop * length * (s * s) * 0.50
        if abs(ca) < 0.25:
            sp = ((i / max(1, n_f - 1)) * 2.0 - 1.0) * 0.48
        else:
            sp = side_sign * (0.12 + 0.34 * s)
        f_ang = math.pi * 0.5 + sp + rng.uniform(-0.08, 0.08)
        f_len = max(5.2, width * (1.02 + 0.36 * (1.0 - abs(s - 0.45))) * rng.uniform(0.92, 1.08))
        f_w = max(2.4, width * (0.48 - 0.06 * s))
        sub |= _leaf_mask_local(X, Y, bx, by - width * 0.10, f_ang, f_len, f_w,
                                curve=0.06 * sp, shape="needle")

    # Plump outer tip tuft slightly curled outward
    tx = x0 + ca * length * 0.82
    ty = y0 + sa * length * 0.44 + droop * length * 0.48
    t_ang = math.atan2(0.55 + droop * 0.9, ca * 1.1)
    sub |= _leaf_mask_local(X, Y, tx, ty, t_ang, max(5.0, width * 1.08),
                            max(2.2, width * 0.42), shape="needle")

    m[ya:yb, xa:xb] = sub
    return m


def conifer_tier_boughs(cv: Canvas, cx: float, cy: float, half_w: float, tier_h: float,
                        ramp: FoliageRamp, rng: random.Random, *, body: int = 2,
                        style: str = "spruce", snow: FoliageRamp | None = None,
                        scale: float = 1.0) -> list[np.ndarray]:
    """Paint one staggered tier of lush, plump, drooping evergreen bough sprays!"""
    half_w = max(7.0, float(half_w))
    tier_h = max(7.5, float(tier_h))
    tones = np.array(ramp.tones, dtype=np.uint8)
    masks: list[np.ndarray] = []

    if style == "cypress":
        arms = [
            (-1, -math.pi * 0.5 - 0.42, half_w * 0.72, tier_h * 0.74, max(0, body - 1), 3),
            (1, -math.pi * 0.5 + 0.44, half_w * 0.70, tier_h * 0.72, max(0, body - 2), 3),
            (0, math.pi * 0.5, tier_h * 0.55, tier_h * 0.68, body, 4),
        ]
    elif half_w < 16.0:
        arms = [
            (-1, math.pi - 0.36, half_w * 0.90, tier_h * 0.56, max(0, body), 3),
            (1, 0.38, half_w * 0.88, tier_h * 0.54, max(0, body - 1), 3),
            (0, math.pi * 0.5 - 0.06, tier_h * 0.62, tier_h * 0.58, min(3, body + 1), 3),
        ]
    elif half_w < 34.0:
        arms = [
            (-1, math.pi - 0.28, half_w * 0.96, tier_h * 0.56, body, 4),
            (1, 0.30, half_w * 0.94, tier_h * 0.54, max(0, body - 1), 4),
            (-1, math.pi - 0.74, half_w * 0.68, tier_h * 0.60, min(3, body + 1), 4),
            (1, 0.76, half_w * 0.66, tier_h * 0.58, max(0, body), 4),
            (0, math.pi * 0.5 + rng.uniform(-0.08, 0.08), tier_h * 0.66, tier_h * 0.60, min(3, body), 4),
        ]
    else:
        arms = [
            (-1, math.pi - 0.24, half_w * 1.00, tier_h * 0.54, body, 5),
            (1, 0.26, half_w * 0.98, tier_h * 0.52, max(0, body - 1), 5),
            (-1, math.pi - 0.62, half_w * 0.76, tier_h * 0.58, min(3, body + 1), 5),
            (1, 0.64, half_w * 0.74, tier_h * 0.56, max(0, body), 5),
            (-1, math.pi - 1.04, half_w * 0.52, tier_h * 0.62, min(3, body + 1), 4),
            (1, 1.06, half_w * 0.50, tier_h * 0.60, body, 4),
            (0, math.pi * 0.5 + rng.uniform(-0.06, 0.06), tier_h * 0.70, tier_h * 0.62, min(3, body), 4),
        ]

    if style == "larch" and len(arms) >= 5:
        arms = [a for i, a in enumerate(arms) if i != 3 or rng.random() < 0.55]

    for side, ang, blen, bwid, arm_b, n_f in arms:
        ox = cx + side * rng.uniform(0.8, max(2.2, half_w * 0.08))
        oy = cy + (0.0 if side != 0 else tier_h * 0.06) + rng.uniform(-1.2, 1.2)
        droop = 0.28 if style == "fir" else (0.16 if style == "cypress" else 0.22)
        bm = _conifer_bough_spray_mask(
            cv, ox, oy, ang + rng.uniform(-0.06, 0.06),
            blen * rng.uniform(0.92, 1.08), droop,
            max(4.8, bwid * 0.70 * scale), n_f, rng,
        )
        if not bm.any():
            continue
        masks.append(bm)
        _carve_recess_under(cv, bm, depth=2, dx=0, ink_lip=True)
        _shade_overlap_shadow(cv, bm, dx=0, dy=3, steps=1)

        ys, xs = np.nonzero(bm)
        ya, yb = int(ys.min()), int(ys.max()) + 1
        xa, xb = int(xs.min()), int(xs.max()) + 1
        sm = bm[ya:yb, xa:xb]
        X = cv.X[ya:yb, xa:xb]
        Y = cv.Y[ya:yb, xa:xb]

        # Smooth plush top-to-bottom spruce shading on this bough
        rel_y = (Y - float(ys.min())) / max(1.0, float(ys.max() - ys.min()))
        rel_x = (X - float(xs.min())) / max(1.0, float(xs.max() - xs.min()))
        # distance down from top surface of THIS spray
        dist_top = np.full(sm.shape, 99, dtype=np.int16)
        dist_top[sm & ~shift_mask(sm, 0, 1)] = 0
        for d in range(1, 14):
            nx_m = sm & shift_mask(dist_top == (d - 1), 0, 1) & (dist_top == 99)
            dist_top[nx_m] = d

        t_deep = max(0, arm_b - 2)
        t_shd = max(0, arm_b - 1)
        t_mid = max(0, min(3, arm_b))
        t_lit = min(4, arm_b + 1)
        t_hi = min(4, arm_b + 2)

        # Clean, crisp, hand-placed cel bands sculpted along each drooping evergreen bough!
        ph_c = rng.uniform(0.0, TAU)
        wob = 1.15 * np.sin(X * 0.32 + ph_c)
        # Distinct stepped shade -> shadow -> mid horizontal-scalloped bough bands
        shade_lut = np.array([t_deep, t_shd, t_mid], dtype=np.int16)
        band_field = -rel_y + 0.06 * np.sin(X * 0.32 + ph_c)
        plane = shade_lut[_step_bands(band_field, [-0.78, -0.52], lo=0, hi=2)]
        if arm_b >= 1:
            # Sculpted sunlit upper shelf that tapers cleanly toward the shaded tip (no vertical cliff!)
            if side <= 0:
                taper = np.clip((0.96 - rel_x) / 0.36, 0.0, 1.0)
            else:
                taper = np.clip((0.82 - rel_x) / 0.42, 0.0, 1.0)
            lit_depth = (3.8 + wob) * (0.30 + 0.70 * taper)
            lit_gate = sm & (taper > 0.05) & (dist_top <= lit_depth)
            plane[lit_gate] = t_lit
        if side <= 0 and arm_b >= 1:
            # Bold compact top-left rim highlight strip (hard-edged, zero speckle!)
            hi_taper = np.clip((0.78 - rel_x) / 0.34, 0.0, 1.0)
            hi_gate = sm & (rel_y < 0.46) & (hi_taper > 0.15) & (dist_top <= (1.6 + 0.4 * wob) * hi_taper)
            plane[hi_gate] = t_hi
        edge_bot = sm & ~shift_mask(sm, 0, -1)
        plane[edge_bot] = t_deep

        # Subtle organic dark pockets tucked between lower drooping needle tufts (no ruler grid!)
        if n_f >= 4:
            for ti in range(1, n_f - 1):
                sx_div = ox + math.cos(ang) * blen * (ti / (n_f - 1)) * 0.84
                div_m = (sm & (rel_y > 0.56) & (rel_y < 0.86)
                         & (np.abs((X - sx_div) - (Y - (oy + tier_h * 0.25)) * (0.22 if side >= 0 else -0.22)) < 0.85))
                plane[div_m] = np.maximum(t_deep, plane[div_m] - 1)

        cv.rgb[ya:yb, xa:xb][sm] = tones[np.clip(plane, 0, 4)][sm]
        cv.op[ya:yb, xa:xb] |= sm

        # Plush, coherent rounded snow pillows hugging the upper crest of individual boughs!
        if snow is not None and arm_b >= 1 and rng.random() < 0.92:
            st = np.array(snow.tones, dtype=np.uint8)
            cap_h = 3.6 + 1.4 * np.sin(X * 0.32 + rng.uniform(0, TAU))
            # keep snow neatly tucked inside bough crest (never thin vertical scratches!)
            snow_m = sm & (dist_top <= cap_h) & (rel_y < 0.50)
            # erode isolated 1px speckles from snow mask
            nbrs = (shift_mask(snow_m, 1, 0).astype(np.int8) + shift_mask(snow_m, -1, 0).astype(np.int8)
                    + shift_mask(snow_m, 0, 1).astype(np.int8) + shift_mask(snow_m, 0, -1).astype(np.int8))
            snow_m &= (nbrs >= 2)
            if snow_m.any():
                # Clean flat 3-band cel snow pillow (ZERO Bayer checkerboard!)
                s_plane = np.full(sm.shape, 3, dtype=np.int16)
                s_plane[dist_top >= (cap_h - 1.8)] = 2
                hi_sn_edge = 0.84 if side <= 0 else 0.62
                s_plane[(dist_top <= 1.5) & (rel_x < hi_sn_edge)] = 4
                lip = snow_m & ~shift_mask(snow_m, 0, -1)
                s_plane[lip] = 1
                under_s = shift_mask(snow_m, 0, 1) & ~snow_m & sm
                cv.rgb[ya:yb, xa:xb][under_s] = tones[max(0, t_deep)]
                cv.rgb[ya:yb, xa:xb][snow_m] = st[s_plane][snow_m]
    return masks


# ---------------------------------------------------------------------------
# Integrated 3/4 top-down curved trunks, roots & shadowed crown cavities
# ---------------------------------------------------------------------------
def draw_trunk_with_roots(cv: Canvas, pts: Sequence[tuple[float, float, float]],
                          bark: BarkRamp, rng: random.Random, *,
                          roots: int = 4, root_spread: float = 1.0,
                          root_len: float = 1.0, fissures: int = 2,
                          lenticels: int = 0, base_flare: float = 1.32,
                          tone_cap: int = 4, plates: int | None = None) -> np.ndarray:
    """Paint a sturdy tapered tree trunk with a bold flared bottom base and NO splayed roots."""
    trunk_pts = list(pts)
    if len(trunk_pts) >= 2 and base_flare > 1.0:
        x0, y0, r0 = trunk_pts[0]
        x1, y1, r1 = trunk_pts[1]
        # Slightly widen the entire lower column and add a smooth sturdy flare into the ground
        flared_r0 = max(float(r0) * base_flare, float(r0) + 1.8)
        waist_t = 0.28
        wx = x0 + (x1 - x0) * waist_t
        wy = y0 + (y1 - y0) * waist_t
        wr = (r0 + (r1 - r0) * waist_t) * (1.0 + (base_flare - 1.0) * 0.38)
        trunk_pts[0] = (x0, y0, flared_r0)
        trunk_pts[1] = (x1, y1, r1 * (1.0 + (base_flare - 1.0) * 0.14))
        if math.hypot(x1 - x0, y1 - y0) > 10.0:
            trunk_pts.insert(1, (wx, wy, wr))

    cv.paint_tube(trunk_pts, bark, steps=12,
                  plates=plates if plates is not None else max(4, int(fissures * 6)),
                  cracks=max(0, fissures), ridge=True, rng=rng, tone_cap=tone_cap)
    bx, by, br = trunk_pts[0]

    if lenticels > 0:
        y_lo = int(min(p[1] for p in trunk_pts))
        y_hi = int(max(p[1] for p in trunk_pts))
        for _ in range(lenticels):
            ly = rng.randint(y_lo + 4, max(y_lo + 5, y_hi - 5))
            t_f = max(0.0, min(1.0, (by - ly) / max(1.0, by - trunk_pts[-1][1])))
            lx_c = bx + (trunk_pts[-1][0] - bx) * t_f
            lr = max(2, int(round(br * (1.0 - 0.38 * t_f))))
            x0 = int(round(lx_c + rng.uniform(-lr * 0.65, lr * 0.15)))
            ln = rng.randint(3, max(4, lr + 1))
            for dx in range(ln):
                px = x0 + dx
                if 0 <= px < cv.W and 0 <= ly < cv.H and cv.op[ly, px]:
                    cv.rgb[ly, px] = bark.deep if dx % 5 != 4 else bark.shadow
    return np.zeros((cv.H, cv.W), bool)


def paint_crown_cavity(cv: Canvas, cx: float, cy: float, rx: float, ry: float,
                       ramp: FoliageRamp, rng: random.Random) -> np.ndarray:
    m, _ = cv.cloud_mask(cx, cy, rx, ry, rng=rng, style="round", bubbles=5, tips=0)
    if not m.any():
        return m
    dist2 = ((cv.X - cx) / max(1.0, rx)) ** 2 + ((cv.Y - cy) / max(1.0, ry)) ** 2
    cv.write(m & (dist2 <= 1.0), ramp.deep)
    cv.write(m & (dist2 <= 0.32), INK)
    return m


# ---------------------------------------------------------------------------
# Willow cascading leaf curtains (graceful flaring leafy swags!)
# ---------------------------------------------------------------------------
def willow_curtain(cv: Canvas, x0: float, y0: float, length: float, sway: float,
                   ramp: FoliageRamp, tone: int, rng: random.Random, *,
                   width: float = 4.6, drift: float = 0.0, front: bool = True) -> None:
    """Graceful curved weeping-willow foliage swag built from shingled overlapping
    narrow willow leaves tapering softly to fluttering pointed tips."""
    n_seg = max(6, int(length / 4.8))
    tones = np.array(ramp.tones, dtype=np.uint8)
    pts: list[tuple[float, float]] = []
    phase = rng.uniform(0, TAU)
    for i in range(n_seg + 1):
        f = i / n_seg
        # Graceful outward flare at shoulder, then gentle weeping curve downward
        flare = math.sin(f * math.pi * 0.7) * drift * 12.0
        x = x0 + flare + drift * f * length * 0.16 + math.sin(phase + f * 2.6) * sway * (0.35 + 0.65 * f)
        y = y0 + f * length
        pts.append((x, y))

    # Paint overlapping shingled willow leaf fans downward from shoulder -> tip
    x_min = int(max(0, math.floor(min(p[0] for p in pts) - width - 6)))
    x_max = int(min(cv.W, math.ceil(max(p[0] for p in pts) + width + 6)))
    y_min = int(max(0, math.floor(y0 - 4)))
    y_max = int(min(cv.H, math.ceil(y0 + length + 9)))
    if x_min >= x_max or y_min >= y_max:
        return
    X = cv.X[y_min:y_max, x_min:x_max]
    Y = cv.Y[y_min:y_max, x_min:x_max]
    sub = np.zeros_like(X, dtype=bool)
    buf_t = np.full(sub.shape, max(0, tone - 1), dtype=np.int16)

    # Crisp dark recess for the center leaf heart only at start
    for i in range(n_seg):
        f = i / n_seg
        px, py = pts[i]
        hw = max(1.4, width * (1.0 - 0.56 * (f ** 1.15)))
        for off_s in (-0.55, 0.0, 0.55) if hw > 2.6 else (-0.42, 0.42):
            ang = math.pi * 0.5 + off_s * 0.24 + rng.uniform(-0.08, 0.08)
            ln = max(6.0, 8.8 - 2.0 * f) * rng.uniform(0.90, 1.10)
            wd = max(1.45, hw * 0.60)
            # taper slightly at i==0 so curtain shoulders tuck softly into dome!
            if i == 0:
                ln *= 1.18
            lf = _leaf_mask_local(X, Y, px + off_s * hw * 0.75, py - 2.0, ang, ln, wd,
                                  curve=off_s * 0.14, shape="narrow")
            if lf.any():
                tuck = shift_mask(lf, 0, 1) & ~lf & sub
                buf_t[tuck] = np.maximum(0, buf_t[tuck] - 1)
                # Crisp flat cel bands down each willow swag (lit shoulder -> mid body -> shaded tip)
                if f < 0.28 and front and off_s <= 0.1:
                    lt = min(4, tone + 1)
                elif f > 0.70:
                    lt = max(0, tone - 1)
                elif off_s > 0.3:
                    lt = max(0, tone - 1)
                else:
                    lt = max(0, min(4, tone))
                buf_t[lf] = lt
                sub |= lf

    if not sub.any():
        return
    gm = np.zeros((cv.H, cv.W), bool)
    gm[y_min:y_max, x_min:x_max] = sub
    if front:
        _carve_recess_under(cv, gm, depth=1, dx=1, ink_lip=False)
    cv.rgb[y_min:y_max, x_min:x_max][sub] = tones[np.clip(buf_t, 0, 4)][sub]
    cv.op[y_min:y_max, x_min:x_max] |= sub


# ---------------------------------------------------------------------------
# Lush arched palm fronds with crisp separated leaflets
# ---------------------------------------------------------------------------
def palm_frond(cv: Canvas, rng: random.Random, p0: tuple[float, float], ang: float,
               length: float, width: float, ramp: FoliageRamp, body: int,
               *, droop: float = 0.44, density: float = 1.0) -> None:
    tones = ramp.tones
    cx0, cy0 = p0
    ca, sa = math.cos(ang), math.sin(ang)

    def spine_pt(s: float) -> tuple[float, float]:
        arch_up = math.sin(s * math.pi * 0.65) * 0.18 * length
        drop_dn = (s * s) * droop * length
        return cx0 + ca * length * s, cy0 + sa * length * s * 0.72 - arch_up + drop_dn

    n_s = 14
    sp = [spine_pt(i / n_s) for i in range(n_s + 1)]
    n_lf = max(7, int(round(length / max(3.6, 4.4 / max(0.7, density)))))
    lf_list = []
    for i in range(1, n_lf):
        s = i / n_lf
        x0, y0 = spine_pt(s)
        x1, y1 = spine_pt(min(1.0, s + 0.05))
        tx, ty = x1 - x0, y1 - y0
        tl = math.hypot(tx, ty) or 1.0
        tx, ty = tx / tl, ty / tl
        nx, ny = -ty, tx
        if ny > 0:
            nx, ny = -nx, -ny
        prof = math.sin(math.pi * (s ** 0.72)) ** 0.68
        ll = max(4.8, width * (0.44 + 0.78 * prof))
        lf_list.append((s, x0, y0, tx, ty, nx, ny, ll))

    for s, bx, by, tx, ty, nx, ny, ll in lf_list:
        ang_dn = math.atan2(-ny * 0.76 + ty * 0.64 + 0.38, -nx * 0.76 + tx * 0.64)
        stamp_leaf(cv, bx, by, ang_dn, ll * 0.96, max(1.6, 2.25 * (ll / 18.0 + 0.65)),
                   ramp, max(0, body - 1), curve=0.14, shape="narrow",
                   lit_edge=False, occl_below=True)

    r_pts = [(p[0], p[1], max(0.85, 2.1 - 1.2 * (i / n_s))) for i, p in enumerate(sp)]
    cv.paint_tube(r_pts, BarkRamp(deep=tones[0], shadow=tones[1], mid=tones[min(3, body + 1)],
                                  light=tones[min(4, body + 2)], hi=tones[4]),
                  steps=2, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=1, tone_cap=4)

    for s, bx, by, tx, ty, nx, ny, ll in lf_list:
        ang_up = math.atan2(ny * 0.70 + ty * 0.70 - 0.12, nx * 0.70 + tx * 0.70)
        t = min(4, body + (2 if (s < 0.48 and body >= 2) else (1 if s < 0.78 else 0)))
        stamp_leaf(cv, bx, by, ang_up, ll, max(1.65, 2.30 * (ll / 18.0 + 0.65)),
                   ramp, t, curve=-0.10, shape="narrow", lit_edge=True, occl_below=True)
    tx0, ty0 = sp[-2]
    tx1, ty1 = sp[-1]
    stamp_leaf(cv, tx0, ty0, math.atan2(ty1 - ty0, tx1 - tx0), max(6.0, width * 0.56), 1.85,
               ramp, min(3, body + 1), shape="narrow", occl_below=True)


# ---------------------------------------------------------------------------
# Clean glossy banana paddle leaf (fixed clean stem + zero noise!)
# ---------------------------------------------------------------------------
def banana_leaf_blade(cv: Canvas, rng: random.Random, x0: float, y0: float, ang: float,
                      length: float, width: float, ramp: FoliageRamp, body: int,
                      *, droop: float = 0.28, splits: int = 3) -> None:
    tones = np.array(ramp.tones, dtype=np.uint8)
    n_s = 30
    ca, sa = math.cos(ang), math.sin(ang)
    sp = []
    for i in range(n_s + 1):
        s = i / n_s
        arch = math.sin(s * math.pi * 0.78) * 0.12 * length
        drop = (s * s) * droop * length
        sp.append((x0 + ca * length * s, y0 + sa * length * s * 0.72 - arch + drop))

    pad = width + 8
    x_min = max(0, int(math.floor(min(p[0] for p in sp) - pad)))
    x_max = min(cv.W, int(math.ceil(max(p[0] for p in sp) + pad)))
    y_min = max(0, int(math.floor(min(p[1] for p in sp) - pad)))
    y_max = min(cv.H, int(math.ceil(max(p[1] for p in sp) + pad)))
    if x_min >= x_max or y_min >= y_max:
        return
    X = cv.X[y_min:y_max, x_min:x_max]
    Y = cv.Y[y_min:y_max, x_min:x_max]

    best_d2 = np.full(X.shape, 1e12, np.float32)
    best_s = np.zeros(X.shape, np.float32)
    best_lat = np.zeros(X.shape, np.float32)
    for i in range(n_s):
        ax, ay = sp[i]
        bx, by = sp[i + 1]
        dx, dy = bx - ax, by - ay
        l2 = dx * dx + dy * dy + 1e-6
        t = np.clip(((X - ax) * dx + (Y - ay) * dy) / l2, 0.0, 1.0)
        qx = ax + t * dx
        qy = ay + t * dy
        d2 = (X - qx) ** 2 + (Y - qy) ** 2
        tl = math.sqrt(l2)
        nx, ny = -dy / tl, dx / tl
        if ny > 0:
            nx, ny = -nx, -ny
        lat = (X - qx) * nx + (Y - qy) * ny
        better = d2 < best_d2
        best_d2 = np.where(better, d2, best_d2)
        best_s = np.where(better, (i + t) / n_s, best_s)
        best_lat = np.where(better, lat, best_lat)

    s = best_s
    prof = np.sin(math.pi * (np.clip(s, 0.0, 1.0) ** 0.72))
    hw = width * (0.14 + 0.88 * prof) * (np.clip((1.0 - s) / 0.14, 0.0, 1.0) ** 0.66)
    inside = (best_d2 < 1e10) & (s >= 0.0) & (s <= 0.995) & (np.abs(best_lat) <= hw) & (hw > 0.5)

    # Close isolated 1 px convex seam pinholes
    nbrs = (shift_mask(inside, 1, 0).astype(np.int8) + shift_mask(inside, -1, 0).astype(np.int8)
            + shift_mask(inside, 0, 1).astype(np.int8) + shift_mask(inside, 0, -1).astype(np.int8))
    inside |= (~inside) & (nbrs >= 3) & (s >= 0.02) & (s <= 0.96)

    # Clean asymmetric V-shaped wind splits cutting cleanly inward ONLY past s=0.30
    for _ in range(splits):
        ts = rng.uniform(0.32, 0.78)
        side_s = rng.choice((-1.0, 1.0))
        depth_w = hw * rng.uniform(0.36, 0.62)
        cut = (np.abs(s - ts) < 0.020) & (best_lat * side_s > (hw - depth_w))
        inside &= ~cut

    if not inside.any():
        return
    gm = np.zeros((cv.H, cv.W), bool)
    gm[y_min:y_max, x_min:x_max] = inside
    _carve_recess_under(cv, gm, depth=2, dx=0, ink_lip=False)

    t_mid = max(1, min(3, body))
    hw_safe = np.maximum(hw, 1.0)
    lat_n = best_lat / hw_safe
    # Crisp flat cel planes divided cleanly along the banana paddle midrib!
    blade_val = lat_n - 0.26 * np.maximum(0.0, s - 0.55) / 0.45
    b_lut = np.array([max(0, t_mid - 1), t_mid, min(4, t_mid + 1), min(4, t_mid + 2)], dtype=np.int16)
    plane = b_lut[_step_bands(blade_val, [-0.22, 0.0, 0.58], lo=0, hi=3)]
    if body < 2:
        plane = np.minimum(plane, min(4, t_mid + 1))
    # Clean parallel diagonal lateral vein ticks (botanical rhythm, zero random dots!)
    vein_phase = (s * length * 0.24 - np.abs(best_lat) * 0.06) % 1.0
    vein_hit = (vein_phase < 0.14) & (np.abs(best_lat) > 2.0) & (np.abs(best_lat) < hw * 0.88)
    plane[vein_hit & (best_lat > 0)] = t_mid
    plane[vein_hit & (best_lat < 0)] = max(0, t_mid - 2)
    # Bold pale curved central midrib tapering smoothly stem -> tip
    rib_w = np.clip(1.45 - 0.85 * s, 0.55, 1.45)
    plane[np.abs(best_lat) <= rib_w] = min(4, t_mid + 2)
    plane[(best_lat < -rib_w * 0.6) & (best_lat >= -rib_w * 1.65)] = max(0, t_mid - 1)

    cv.rgb[y_min:y_max, x_min:x_max][inside] = tones[np.clip(plane, 0, 4)][inside]
    cv.op[y_min:y_max, x_min:x_max] |= inside
