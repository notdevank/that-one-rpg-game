"""V5 tree species builders — hand-pixeled 16-bit trees.

Every builder returns (PIL RGBA image, meta dict) with the contact row on the design baseline.
Light always comes from the top-left; occlusion seams handle overlap; one ink outline.
"""

from __future__ import annotations

import math
import random
from typing import Sequence

import numpy as np

from palettes_v5 import ACCENTS, BARK, FOLIAGE, FoliageRamp, BarkRamp, RGB
from v6_engine import Canvas, TAU, shift_mask, tube_mesh
from v6_leaves import (fallen_leaves, foliage_sprays, grass_tuft, ground_skirt, leaf, leaf_detail_pass, leaf_puff,
                       leaf_spray, leaf_tuft, needle_detail_pass, needle_fan, needle_sprays, needle_tuft, pebble)

# ---------------------------------------------------------------------------
# tiny colour utilities
# ---------------------------------------------------------------------------
def _clamp8(v: float) -> int:
    return max(0, min(255, int(round(v))))


def tint(c: RGB, dl: float) -> RGB:
    """Lighten (dl>0) or darken (dl<0) an RGB colour, keeping it hue-true."""
    if dl >= 0:
        return (_clamp8(c[0] + (255 - c[0]) * dl), _clamp8(c[1] + (255 - c[1]) * dl), _clamp8(c[2] + (255 - c[2]) * dl))
    f = 1.0 + dl
    return (_clamp8(c[0] * f), _clamp8(c[1] * f), _clamp8(c[2] * f))


def accent_ramp(c: RGB) -> FoliageRamp:
    return FoliageRamp(
        deep=tint(c, -0.62), shadow=tint(c, -0.42), mid=c, light=tint(c, 0.28), hi=tint(c, 0.62)
    )


# ---------------------------------------------------------------------------
# shared tree parts
# ---------------------------------------------------------------------------


def _hero_margin(w: float, h: float, base: int) -> int:
    """V6 hero: canvases scale with the sprite, so give the art room to spill outside the
    design box the same way V5 did (V5 margins were fixed px for ~60-140 px trees)."""
    return int(round(base * max(1.0, max(w, h) / 100.0) ** 0.92 + 7))
def base_flare(cv: Canvas, cx: float, base: float, foot_r: float, flare_h: float, bark: BarkRamp, rng: random.Random,
               *, lobes: int = 2, thick: float = 1.0, spread: float = 1.0, plates: int = 1) -> None:
    """3/4 top-down trunk foot: a wide, low OVAL ground mound (rounded front lip curving up at
    the sides, seen from slightly above) with short buttress lobes rising from its top, painted
    BEFORE the trunk so the flared trunk grows out of the mound. No finger/claw roots."""
    fr = max(2.2, foot_r * thick)
    rx = fr * 1.42 * (0.94 + 0.06 * spread)
    ry = max(1.9, fr * 0.60)
    cy = base - ry * 0.46
    mask, _blobs = cv.cloud_mask(cx, cy, rx, ry, rng=rng, style="round", bubbles=max(3, 2 + lobes), tips=0, flat_bottom=base)
    if mask.any():
        X, Y = cv.X, cv.Y
        u = (X - cx) / rx
        v = (Y - cy) / max(1.0, ry)
        L = -(u * 0.40 + v * 0.92) + 0.15 * np.sin((X * 0.8 + Y * 0.7) * 1.7 + rng.uniform(0.0, TAU))
        rampt = np.array(bark.tones, dtype=np.uint8)
        tone = np.full(mask.shape, 2, np.int16)
        tone = np.where(L > 0.26, 3, tone)
        tone = np.where(L > 0.70, 4, tone)
        tone = np.where(L < -0.14, 1, tone)
        tone = np.where(L < -0.58, 0, tone)
        # short vertical bark fibres running around the oval foot
        xr = np.mod((X - cx) * 0.85 + np.sin(Y * 0.55 + u * 2.2) * 1.3, 4.0)
        fibres = (xr < 0.85) & (tone >= 1) & (tone <= 3) & (np.sin((Y + X * 0.35) * 0.85) > 0.20)
        tone = np.where(fibres, tone - 1, tone)
        cv.write_colors(mask, rampt[np.clip(tone, 0, 4)])
    # buttress swellings rising from the foot's top (short — part of the base, not roots)
    for side in (-1, 1):
        for j in range(max(0, lobes)):
            sc = rng.uniform(0.90, 1.10)
            ln = flare_h * (1.0 - 0.18 * j) * rng.uniform(0.86, 1.10)
            r0 = fr * (0.44 - 0.08 * j) * sc
            x_f = fr * (0.56 + 0.25 * j) * spread
            pts = [
                (cx + side * x_f * 0.62, base - ry * 0.85, r0 * 1.02),
                (cx + side * x_f * 0.98, base - ln * 0.30 - ry * 0.45, r0 * 0.92),
                (cx + side * x_f * 1.00, base - ln * 0.60 - ry * 0.15, r0 * 0.68),
                (cx + side * x_f * 0.74, base - ln * 0.86, r0 * 0.32),
            ]
            cv.paint_tube(pts, bark, steps=10, plates=plates, cracks=0, ridge=False, rng=rng)


def toe_nubs(cv: Canvas, cx: float, base: float, foot_r: float, bark: BarkRamp, rng: random.Random, *,
             count: int = 2, thick: float = 1.0) -> None:
    """One- or two-pixel root toes peeking from the oval foot rim under the grass (painted after
    the trunk). Just a tiny nub — never a long claw root."""
    fr = max(2.0, foot_r * thick)
    for j in range(max(0, count)):
        side = -1 if j % 2 == 0 else 1
        r0 = max(1.05, fr * 0.17 * rng.uniform(0.86, 1.12))
        pts = [(cx + side * fr * 0.86, base - r0 * 1.35, r0 * 1.10),
               (cx + side * fr * 1.30, base - r0 * 0.82, r0 * 0.88),
               (cx + side * fr * 1.50, base + 0.4, r0 * 0.52)]
        cv.paint_tube(pts, bark, steps=8, plates=0, cracks=0, ridge=False, rng=rng)


def dress_base(cv: Canvas, rng: random.Random, cx: float, base: float, w: float, ramp: FoliageRamp, *,
               grass: FoliageRamp | None = None, n: int = 5, height: float = 6.4, half_w: float | None = None,
               fallen: int = 0, pebbles: int = 0, tones: int = 2, avoid_center: float | None = None,
               flanks: bool = True) -> None:
    """The tree's "lower storey": lush grass clumps hugging the wide trunk base, fallen leaves,
    pebbles, with deep green root-crown tufts tucked against the foot."""
    g = grass or ramp
    hw = half_w if half_w is not None else 0.25 * w
    ac = avoid_center if avoid_center is not None else 0.03 * w
    if n > 0:
        ground_skirt(cv, rng, cx, base, hw, g, n=n, height=height, spread=0.58, blades=5, width=1.2,
                     tone=tones, avoid_center=ac)
    if flanks:
        for side in (-1, 1):
            x = cx + side * hw * rng.uniform(0.80, 1.02)
            grass_tuft(cv, x, base, height * rng.uniform(0.95, 1.18), g, rng, blades=5, spread=0.62, width=1.2, tone=tones)
            grass_tuft(cv, x + side * rng.uniform(0.01, 0.03) * w, base, height * rng.uniform(0.62, 0.82), g, rng,
                       blades=4, spread=0.6, width=1.1, tone=max(1, tones - 1))
    if fallen > 0:
        fallen_leaves(cv, rng, cx, base, hw * 0.85, ramp, fallen)
    for _ in range(pebbles):
        px = cx + rng.choice((-1, 1)) * rng.uniform(0.14, 0.24) * w
        r = rng.uniform(1.7, 2.4)
        pebble(cv, px, base - r * 0.9, r, rng)


def trunk_curve(cx: float, base: float, w: float, H: float, top: float, r_base: float, r_top: float, *, lean: float = 0.0,
                bend: float = 1.0, fr: Sequence[float] = (0.0, 0.055, 0.12, 0.21, 0.32, 0.46, 0.64, 0.82, 1.0),
                rprof: Sequence[float] = (1.00, 1.03, 0.94, 0.82, 0.72, 0.63, 0.57, 0.53, -1.0)):
    """Trunk spine with a broad flared foot: widest just above the ground line, then a
    narrow-ish body with a gentle S-curve."""
    pts = []
    rt = r_top / max(r_base, 0.01) if rprof[-1] < 0 else rprof[-1]
    for i, f in enumerate(fr):
        rf = rprof[i] if i < len(rprof) and rprof[i] >= 0 else rt
        r = r_base * rf
        x = cx + lean * w * (f ** 1.45) + bend * 1.7 * (math.sin(f * math.pi * 1.15 + 0.25) - math.sin(0.25))
        y = base + 0.4 - (top * H + 0.4) * f
        pts.append((x, y, r))
    return pts


def broad_limbs(cv: Canvas, xt: float, yt: float, w: float, H: float, k: float, bark: BarkRamp, rng: random.Random,
                *, spread: float = 1.0, dy0: float = 0.062, dx0: float = 0.072, r0: float = 4.4, center_limb: bool = True, plates: int = 3) -> None:
    for side in (-1, 1):
        dx = dx0 * w * spread * rng.uniform(0.92, 1.10)
        dy = dy0 * H * rng.uniform(0.92, 1.10)
        pts = [
            (xt + side * 0.4, yt + 2.2, r0 * k),
            (xt + side * dx * 0.55, yt - dy * 0.85, r0 * 0.86 * k),
            (xt + side * dx * 1.18, yt - dy * 1.95, r0 * 0.66 * k),
            (xt + side * dx * 1.95, yt - dy * 3.15, 1.5),
        ]
        cv.paint_tube(pts, bark, steps=10, plates=plates, cracks=0, ridge=False, rng=rng)
    if center_limb:
        cl = [(xt + 0.4, yt, r0 * 0.9 * k), (xt + 2.3, yt - 0.055 * H, r0 * 0.72 * k), (xt - 0.6, yt - 0.125 * H, 1.7)]
        cv.paint_tube(cl, bark, steps=10, plates=2, cracks=0, ridge=False, rng=rng)


# ---------------------------------------------------------------------------
# canopy layouts: (fx, fy, rxf, ryf, body) in crown-normalised coordinates
# ---------------------------------------------------------------------------
LAYOUTS: dict[str, dict[str, list[tuple[float, float, float, float, int]]]] = {
    # Broad, irregular old oak: asymmetric side boughs at staggered heights, three-hump broken top
    "oak": {
        "back": [(-0.22, -0.12, 0.32, 0.28, 1), (0.34, -0.06, 0.32, 0.28, 1), (-0.58, 0.36, 0.30, 0.26, 1),
                 (0.60, 0.38, 0.30, 0.26, 1), (-0.50, -0.50, 0.28, 0.24, 2), (0.46, -0.52, 0.26, 0.24, 2),
                 (0.08, 0.34, 0.34, 0.26, 1)],
        "lobes": [(-0.36, -0.58, 0.36, 0.30, 3), (0.44, -0.46, 0.32, 0.28, 2), (-0.04, -0.80, 0.26, 0.24, 3),
                  (-0.80, -0.12, 0.32, 0.27, 3), (0.84, 0.04, 0.31, 0.26, 2), (0.66, -0.34, 0.24, 0.22, 2),
                  (-0.58, 0.30, 0.32, 0.26, 2), (0.56, 0.42, 0.32, 0.26, 1), (-0.16, 0.26, 0.34, 0.26, 2),
                  (0.12, -0.28, 0.30, 0.25, 2)],
        "skirt": [(-0.42, 0.62, 0.30, 0.23, 2), (0.40, 0.66, 0.29, 0.22, 1), (-0.72, 0.48, 0.24, 0.22, 2),
                  (0.74, 0.52, 0.22, 0.21, 1), (0.02, 0.78, 0.22, 0.17, 2)],
        "brows": [(-0.50, -0.74, 0.20, 0.15, 4), (-0.94, -0.26, 0.17, 0.14, 4), (-0.14, -0.92, 0.15, 0.12, 4)],
    },
    # Upright flame maple: sharp spire tip, lobed side tiers, narrower than the oak
    "maple": {
        "back": [(-0.20, 0.02, 0.30, 0.26, 1), (0.26, 0.06, 0.30, 0.26, 1), (-0.42, 0.44, 0.28, 0.24, 1),
                 (0.44, 0.46, 0.28, 0.24, 1), (-0.34, -0.40, 0.26, 0.24, 2), (0.32, -0.42, 0.26, 0.24, 2),
                 (0.00, -0.66, 0.26, 0.26, 2)],
        "lobes": [(0.02, -0.82, 0.26, 0.26, 3), (-0.30, -0.52, 0.30, 0.28, 3), (0.34, -0.44, 0.28, 0.26, 2),
                  (-0.56, -0.14, 0.30, 0.27, 3), (0.58, -0.06, 0.29, 0.26, 2), (0.00, -0.18, 0.30, 0.26, 2),
                  (-0.40, 0.26, 0.30, 0.26, 2), (0.42, 0.30, 0.29, 0.25, 1), (0.02, 0.36, 0.28, 0.24, 1)],
        "skirt": [(-0.30, 0.66, 0.24, 0.20, 2), (0.32, 0.68, 0.22, 0.19, 1), (0.00, 0.82, 0.20, 0.15, 2)],
        "brows": [(-0.34, -0.72, 0.17, 0.14, 4), (-0.66, -0.26, 0.15, 0.13, 4), (0.00, -0.96, 0.13, 0.12, 4)],
    },
    # American elm: vase/fan — broad spreading crown up top, narrow bottom with visible fork limbs
    "elm": {
        "back": [(-0.36, -0.18, 0.28, 0.24, 2), (0.38, -0.16, 0.28, 0.24, 2), (0.00, -0.42, 0.30, 0.24, 2),
                 (-0.66, 0.14, 0.24, 0.22, 1), (0.68, 0.16, 0.24, 0.22, 1)],
        "lobes": [(-0.44, -0.56, 0.32, 0.27, 3), (0.46, -0.52, 0.32, 0.26, 2), (0.02, -0.70, 0.32, 0.27, 3),
                  (-0.86, -0.20, 0.26, 0.24, 2), (0.88, -0.14, 0.26, 0.23, 2), (-0.62, 0.22, 0.24, 0.21, 1),
                  (0.60, 0.28, 0.24, 0.21, 1), (0.04, -0.34, 0.28, 0.24, 2), (0.10, 0.16, 0.22, 0.20, 1)],
        "skirt": [(-0.30, 0.58, 0.20, 0.17, 2), (0.32, 0.62, 0.19, 0.17, 1), (-0.56, 0.36, 0.18, 0.17, 1)],
        "brows": [(-0.56, -0.72, 0.17, 0.14, 4), (-0.16, -0.84, 0.15, 0.12, 4), (-0.98, -0.28, 0.14, 0.12, 4)],
    },
    # Beech / marula / fever: broad spreading flat-domed umbrella with hanging outer arms
    "beech": {
        "back": [(-0.30, 0.10, 0.32, 0.24, 1), (0.34, 0.12, 0.32, 0.24, 1), (-0.70, 0.30, 0.26, 0.22, 1),
                 (0.72, 0.30, 0.26, 0.22, 1)],
        "lobes": [(-0.52, -0.34, 0.36, 0.25, 3), (0.50, -0.36, 0.35, 0.24, 2), (0.00, -0.44, 0.34, 0.24, 3),
                  (-0.90, -0.02, 0.32, 0.24, 2), (0.92, 0.00, 0.32, 0.23, 2), (-0.40, 0.16, 0.32, 0.23, 2),
                  (0.42, 0.18, 0.32, 0.23, 2), (-0.14, -0.08, 0.30, 0.24, 2)],
        "skirt": [(-0.56, 0.48, 0.26, 0.20, 2), (0.58, 0.48, 0.26, 0.20, 1), (-0.20, 0.62, 0.22, 0.17, 2),
                  (0.24, 0.64, 0.21, 0.17, 1)],
        "brows": [(-0.64, -0.50, 0.18, 0.13, 4), (-0.08, -0.62, 0.17, 0.12, 4), (-1.02, -0.10, 0.14, 0.12, 4)],
    },
    # Birch / aspen: slender airy upright spire of separate clusters with gaps and a visible trunk
    "airy": {
        "back": [(0.00, -0.10, 0.24, 0.22, 1), (0.16, -0.46, 0.20, 0.18, 1)],
        "lobes": [(-0.32, 0.26, 0.26, 0.22, 1), (0.34, 0.16, 0.25, 0.21, 1), (-0.46, -0.06, 0.26, 0.22, 2),
                  (0.44, -0.22, 0.25, 0.21, 2), (0.04, -0.20, 0.24, 0.21, 2), (-0.26, -0.48, 0.25, 0.22, 3),
                  (0.30, -0.56, 0.22, 0.20, 2), (-0.06, -0.78, 0.22, 0.22, 3), (-0.56, 0.30, 0.18, 0.17, 1)],
        "skirt": [(-0.24, 0.56, 0.20, 0.17, 2), (0.26, 0.50, 0.18, 0.16, 2)],
        "brows": [(-0.36, -0.66, 0.15, 0.12, 4), (-0.14, -0.90, 0.13, 0.11, 4)],
    },
    # Blossom tree: asymmetric billowing cloud — heavy left mass, tall left crest, right lobe + drooping low lobe
    "blossom": {
        "back": [(-0.22, -0.10, 0.30, 0.26, 1), (0.28, -0.14, 0.28, 0.24, 1), (-0.50, 0.36, 0.28, 0.22, 1),
                 (0.48, 0.30, 0.28, 0.22, 1)],
        "lobes": [(-0.30, -0.56, 0.36, 0.30, 3), (-0.68, -0.10, 0.30, 0.26, 3), (0.30, -0.34, 0.30, 0.26, 2),
                  (0.64, -0.10, 0.30, 0.26, 2), (-0.34, 0.20, 0.32, 0.25, 2), (0.14, 0.22, 0.32, 0.25, 2),
                  (-0.08, -0.78, 0.28, 0.25, 3), (0.66, 0.30, 0.26, 0.22, 1), (-0.72, 0.32, 0.24, 0.21, 1)],
        "skirt": [(-0.36, 0.62, 0.26, 0.20, 2), (0.38, 0.64, 0.25, 0.19, 1), (0.02, 0.78, 0.22, 0.16, 2)],
        "brows": [(-0.42, -0.72, 0.20, 0.15, 4), (-0.84, -0.20, 0.16, 0.13, 4), (0.28, -0.50, 0.15, 0.12, 4)],
    },
    # Mahogany: full columnar-oval crown, blunt rounded top, widest in the lower middle
    "dense": {
        "back": [(-0.22, 0.05, 0.28, 0.24, 1), (0.24, 0.08, 0.28, 0.24, 1), (-0.38, 0.42, 0.26, 0.22, 1),
                 (0.40, 0.44, 0.26, 0.22, 1), (-0.32, -0.40, 0.26, 0.23, 2), (0.34, -0.42, 0.26, 0.23, 2)],
        "lobes": [(0.00, -0.70, 0.30, 0.26, 3), (-0.36, -0.46, 0.28, 0.26, 3), (0.38, -0.44, 0.27, 0.25, 2),
                  (-0.56, -0.10, 0.28, 0.25, 2), (0.58, -0.08, 0.28, 0.25, 2), (0.00, -0.22, 0.30, 0.26, 2),
                  (-0.42, 0.30, 0.28, 0.24, 2), (0.44, 0.32, 0.27, 0.23, 1), (0.00, 0.40, 0.29, 0.24, 1)],
        "skirt": [(-0.28, 0.68, 0.22, 0.18, 2), (0.28, 0.70, 0.21, 0.17, 1), (0.00, 0.84, 0.19, 0.15, 2)],
        "brows": [(-0.40, -0.68, 0.16, 0.13, 4), (-0.08, -0.90, 0.14, 0.12, 4), (-0.62, -0.16, 0.14, 0.12, 4)],
    },
    # Scrub / low twisted savanna tree: 3 distinct tufts, squat and uneven
    "scrub": {
        "back": [(-0.36, 0.06, 0.26, 0.22, 1), (0.34, 0.10, 0.26, 0.22, 1)],
        "lobes": [(-0.46, -0.30, 0.30, 0.24, 2), (0.48, -0.22, 0.28, 0.24, 2), (0.02, -0.06, 0.30, 0.24, 2),
                  (-0.18, -0.44, 0.22, 0.20, 3), (0.24, 0.26, 0.22, 0.18, 1), (-0.24, 0.28, 0.21, 0.18, 1)],
        "skirt": [(-0.30, 0.52, 0.18, 0.16, 2), (0.32, 0.54, 0.18, 0.16, 1)],
        "brows": [(-0.54, -0.42, 0.15, 0.12, 4), (0.42, -0.38, 0.14, 0.12, 4)],
    },
    # Kapok: emergent rainforest umbrella — broad layered flat crown with wide reaching arms
    "kapok": {
        "back": [(-0.28, 0.06, 0.32, 0.24, 1), (0.30, 0.08, 0.32, 0.24, 1), (-0.62, 0.26, 0.26, 0.22, 1),
                 (0.66, 0.26, 0.26, 0.22, 1)],
        "lobes": [(-0.56, -0.28, 0.34, 0.25, 3), (0.54, -0.30, 0.34, 0.24, 2), (0.00, -0.42, 0.34, 0.25, 3),
                  (-0.94, 0.04, 0.28, 0.22, 2), (0.96, 0.02, 0.28, 0.22, 2), (-0.34, 0.16, 0.32, 0.23, 2),
                  (0.36, 0.18, 0.32, 0.23, 2), (0.02, -0.10, 0.30, 0.24, 2)],
        "skirt": [(-0.56, 0.50, 0.26, 0.19, 2), (0.60, 0.50, 0.25, 0.18, 1), (-0.16, 0.60, 0.20, 0.16, 1),
                  (0.20, 0.62, 0.19, 0.16, 1)],
        "brows": [(-0.66, -0.46, 0.17, 0.13, 4), (-0.12, -0.60, 0.16, 0.12, 4), (-1.08, -0.04, 0.13, 0.11, 4)],
    },
}
_ALIASES = {"oval": "maple", "wide": "beech", "broom": "maple"}


def _transform_layout(shape: str) -> dict[str, list[tuple[float, float, float, float, int]]]:
    key = shape if shape in LAYOUTS else _ALIASES.get(shape, "oak")
    src = LAYOUTS[key]
    return {k: [tuple(t) for t in v] for k, v in src.items()}


def paint_canopy_parts(cv: Canvas, rng: random.Random, P, crx: float, cry: float, ramp: FoliageRamp, layout: dict,
                       parts: Sequence[str], *, jitter: float = 0.035, tips: int = 2, skip_prob: float = 0.0,
                       spot_list: list | None = None, arcs: int = 3) -> None:
    for part in parts:
        items = layout.get(part, [])
        for (fx, fy, rxf, ryf, body) in items:
            if skip_prob and rng.random() < skip_prob:
                continue
            x = P(fx + rng.uniform(-jitter, jitter), fy + rng.uniform(-jitter, jitter))
            rx = rxf * crx * rng.uniform(0.94, 1.06)
            ry = ryf * cry * rng.uniform(0.94, 1.06)
            style = "round"
            if body >= 4:
                style = "clump"
            cv.paint_cloud(x[0], x[1], rx, ry, ramp, body=body, style=style, rng=rng,
                           occl=1 if body >= 4 else 2, occl_steps=2, arcs=arcs if body < 4 else 2, tips=tips)
            if spot_list is not None:
                spot_list.append((x[0], x[1], rx, ry, body))


def snow_caps(cv: Canvas, rng: random.Random, spots: Sequence[tuple[float, float, float, float, int]], snow: FoliageRamp,
              *, coverage: float = 0.78, single: bool = False, y_frac: float = 0.78) -> None:
    """Plump snow pads resting on the upper contour of boughs (painted after the boughs)."""
    for (x, y, rx, ry, body) in spots:
        if body < 2 and rng.random() < 0.35:
            continue
        if single:
            parts = [(0.0, 0.80)]
        else:
            parts = [(0.0, 0.82)] if rng.random() < 0.55 else [(-0.30, 0.52), (0.32, 0.54)]
        for (off_f, wf) in parts:
            sx = x + off_f * rx * rng.uniform(0.85, 1.05) - rx * 0.04
            sy = y - ry * y_frac * rng.uniform(0.94, 1.06)
            srx = max(2.6, rx * coverage * wf * rng.uniform(0.90, 1.08))
            sry = max(2.0, ry * rng.uniform(0.25, 0.32))
            cv.paint_cloud(sx, sy, srx, sry, snow, body=3, style="wide" if wf > 0.7 else "round", rng=rng,
                           occl=2, occl_steps=1, arcs=1, tips=0, hi_scale=0.42, sh_scale=0.30)


def stamp_berries(cv: Canvas, rng: random.Random, spots, color: RGB, n: int, *, scale: float = 1.0) -> None:
    if not spots or n <= 0:
        return
    ramp = accent_ramp(color)
    for _ in range(n):
        x, y, rx, ry, body = rng.choice(spots)
        bx = x + rng.uniform(-0.62, 0.62) * rx
        by = y + rng.uniform(-0.55, 0.55) * ry
        r = rng.uniform(1.7, 2.4) * scale
        yy, xx = np.mgrid[0:cv.H, 0:cv.W]
        d = (xx - bx) ** 2 + (yy - by) ** 2
        m = d <= r * r
        # skip if not on top of existing foliage
        m &= cv.op
        cv.write(m, ramp.mid)
        hl = (xx - (bx - r * 0.42)) ** 2 + (yy - (by - r * 0.42)) ** 2 <= (r * 0.52) ** 2
        cv.write(m & hl, ramp.hi)
        sh = (xx - (bx + r * 0.42)) ** 2 + (yy - (by + r * 0.42)) ** 2 <= (r * 0.55) ** 2
        cv.write(m & sh & ~hl, ramp.shadow)
        cv.darken(shift_mask(m, 0, 1) & ~m & cv.op, 1)


def stamp_flower(cv: Canvas, rng: random.Random, x: float, y: float, r: float, petal: RGB, center: RGB = ACCENTS["yellow_petal"],
                 *, petals: int = 5, rot: float = 0.0, on_art: bool = False) -> None:
    """Crisp 16-bit blossom: shaded petals painted lower-right -> upper-left, then a plump centre disc."""
    pr = accent_ramp(petal)
    cr = accent_ramp(center)
    yy, xx = np.mgrid[0:cv.H, 0:cv.W]
    # paint order: back (lower-right) petals in shade, then mid, then lit petals
    order = list(range(petals))
    order.sort(key=lambda i: -math.sin(rot + i * TAU / petals))  # sin>0 = lower on screen -> painted first
    for i in order:
        a = rot + i * TAU / petals
        px = x + math.cos(a) * r * 0.56
        py = y + math.sin(a) * r * 0.56
        ca, sa = math.cos(a), math.sin(a)
        dx = xx - px
        dy = yy - py
        lx = dx * ca + dy * sa
        ly = -dx * sa + dy * ca
        m = (lx / (r * 0.56)) ** 2 + (ly / (r * 0.40)) ** 2 <= 1.0
        if on_art:
            m &= cv.op
        s = math.sin(a)
        col = pr.light if s < -0.25 else (pr.shadow if s > 0.45 else pr.mid)
        cv.write(m, col)
    # flower centre
    d = (xx - x) ** 2 + (yy - y) ** 2 <= (r * 0.36) ** 2
    if on_art:
        d &= cv.op
    cv.write(d, cr.mid)
    hl = (xx - (x - r * 0.12)) ** 2 + (yy - (y - r * 0.12)) ** 2 <= (r * 0.15) ** 2
    cv.write(d & hl, cr.hi)
    sh = (xx - (x + r * 0.12)) ** 2 + (yy - (y + r * 0.12)) ** 2 <= (r * 0.2) ** 2
    cv.write(d & sh & ~hl, cr.shadow)


def stamp_blossoms(cv: Canvas, rng: random.Random, spots, petal: RGB, n: int, *, rmin: float = 2.2, rmax: float = 3.4, center: RGB = ACCENTS["yellow_petal"]) -> None:
    if not spots or n <= 0:
        return
    for _ in range(n):
        x, y, rx, ry, body = rng.choice(spots)
        if body < 1:
            continue
        bx = x + rng.uniform(-0.6, 0.6) * rx
        by = y + rng.uniform(-0.58, 0.45) * ry
        ix, iy = int(round(bx)), int(round(by))
        if not (0 <= ix < cv.W and 0 <= iy < cv.H and cv.op[iy, ix]):
            continue
        stamp_flower(cv, rng, bx, by, rng.uniform(rmin, rmax), petal, center, petals=rng.choice((5, 5, 6)), rot=rng.uniform(0, TAU), on_art=True)


def moss_patch(cv: Canvas, rng: random.Random, x: float, y: float, rx: float, ry: float, ramp: FoliageRamp, *, body: int = 1) -> None:
    cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="clump", rng=rng, occl=1, occl_steps=1, arcs=1, tips=1, bubbles=3)


# ---------------------------------------------------------------------------
# BROADLEAF (oak, maple, birch, elm, blossom, beech, aspen, mahogany, kapok, fig, ...)
# ---------------------------------------------------------------------------
def _paint_broadleaf(cv: Canvas, rng: random.Random, *, w: float, H: float, base_x: float, base_y: float,
                     crown_cx: float, crown_cy: float, crown_rx: float, crown_ry: float,
                     ramp: FoliageRamp, bark: BarkRamp, layout: dict, k: float,
                     top: float = 0.50, r_base: float = 11.4, r_top: float = 4.9, lean: float = 0.0, bend: float = 1.0,
                     plates: int = 24, cracks: int = 2, lenticels: int = 0, moss: FoliageRamp | None = None,
                     snow: FoliageRamp | None = None, accent: RGB | None = None, accent_mode: str | None = None,
                     accent_count: int = 0, tips: int = 2, root_scale: float = 1.0, root_spread: float = 1.0,
                     root_thick: float = 1.0, paint_trunk: bool = True, trunk_scale: float = 1.0,
                     limb_scale: float = 1.0, skip_prob: float = 0.0, no_limbs: bool = False,
                     brows: bool = True, extra_spots: list | None = None, plates_overflow: bool = True,
                     trunk_top: float | None = None, crown_parts: Sequence[str] = ("back", "lobes", "skirt", "brows"),
                     twin_phase: int = 0, leaves: int = 0, leaf_len: float = 5.2, leaf_w: float = 1.6,
                     front_root_n: int = 2, front_root_thick: float = 1.0, leaf_rim: float = 0.62, detail: float = 1.0) -> list:
        """Paint a complete broadleaf tree into cv. Returns the list of foliage spots."""
        spots: list[tuple[float, float, float, float, int]] = []

        def P(fx: float, fy: float):
            return crown_cx + fx * crown_rx, crown_cy + fy * crown_ry

        # 1. back fillers + big lobes
        for part, body_delta in (("back", 0), ("lobes", 0)):
            for (fx, fy, rxf, ryf, body) in layout[part]:
                if skip_prob and rng.random() < skip_prob:
                    continue
                x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
                pz = max(-1.0, min(1.0, fy))
                rx = rxf * crown_rx * rng.uniform(0.95, 1.05) * (1.0 + 0.11 * pz)
                ry = ryf * crown_ry * rng.uniform(0.95, 1.05) * (1.0 + 0.04 * pz)
                cv.paint_cloud(x, y, rx, ry, ramp, body=body + body_delta, style="round", rng=rng,
                               occl=2, occl_steps=1 if part == "back" else 2, arcs=2 if part == "back" else 4, tips=tips if part == "lobes" else 1)
                spots.append((x, y, rx, ry, body))

        # 2. roots + trunk + limbs
        if paint_trunk:
            foot = r_base * trunk_scale * k
            flare_h = max(4.0, foot * rng.uniform(1.85, 2.30))
            base_flare(cv, base_x, base_y, foot, flare_h, bark, rng, lobes=2 if foot > 2.6 else 1,
                       thick=root_thick * (0.72 + 0.28 * root_scale))
            top_f = top if trunk_top is None else trunk_top
            tpts = trunk_curve(base_x, base_y, w, H, top_f, foot, r_top * trunk_scale * k, lean=lean, bend=bend)
            cv.paint_tube(tpts, bark, steps=12, plates=plates, cracks=cracks, ridge=True, rng=rng, lenticels=lenticels)
            if not no_limbs:
                xt, yt, rt = tpts[-1]
                broad_limbs(cv, xt, yt, w * limb_scale, H, k, bark, rng, spread=0.98 + 0.02 * limb_scale, r0=4.4 * max(0.8, trunk_scale))
            if front_root_n > 0:
                toe_nubs(cv, base_x, base_y, foot, bark, rng, count=min(2, front_root_n), thick=root_thick * front_root_thick)
            if moss is not None:
                # damp moss creeping up the roots and base
                for side in (-1, 1):
                    moss_patch(cv, rng, base_x + side * w * 0.07 * root_spread, base_y - w * 0.045, w * 0.075, max(2.6, w * 0.03), moss, body=2)
                moss_patch(cv, rng, base_x + rng.uniform(-2, 2), base_y - w * 0.10, w * 0.06, max(2.4, w * 0.026), moss, body=1)

        # 3. front skirt tufts wrapping the trunk flanks
        if "skirt" in crown_parts:
            for (fx, fy, rxf, ryf, body) in layout["skirt"]:
                if skip_prob and rng.random() < skip_prob:
                    continue
                x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
                pz = max(-1.0, min(1.0, fy))
                rx = rxf * crown_rx * rng.uniform(0.94, 1.06) * (1.0 + 0.11 * pz)
                ry = ryf * crown_ry * rng.uniform(0.94, 1.06) * (1.0 + 0.04 * pz)
                cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="round", rng=rng, occl=2, occl_steps=2, arcs=3, tips=tips)
                spots.append((x, y, rx, ry, body))

        # 4. sunlit brows on the top-left shoulders
        if brows and "brows" in crown_parts:
            for (fx, fy, rxf, ryf, body) in layout["brows"]:
                if skip_prob and rng.random() < skip_prob:
                    continue
                x, y = P(fx + rng.uniform(-0.025, 0.025), fy + rng.uniform(-0.025, 0.025))
                pz = max(-1.0, min(1.0, fy))
                rx = rxf * crown_rx * rng.uniform(0.92, 1.06) * (1.0 + 0.11 * pz)
                ry = ryf * crown_ry * rng.uniform(0.92, 1.06) * (1.0 + 0.04 * pz)
                cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="clump", rng=rng, occl=1, occl_steps=2, arcs=2, tips=1)
                spots.append((x, y, rx, ry, body))

        # 5. visible leaf sprays, then snow, then berries / blossoms
        if leaves > 0 and spots:
            px_item = 68.0 / max(0.3, detail)
            leaf_detail_pass(cv, rng, spots, ramp, px_per_item=px_item, min_dist=5.5, puff_ratio=0.80,
                             size=max(3.6, leaf_w * 2.95), rim=True, rim_px=76.0, rim_len=leaf_len * 0.80 + 0.95,
                             rim_min_dist=3.0, puff_min_r=2.8, puff_max_r=4.4)
        if snow is not None:
            snow_caps(cv, rng, spots, snow, coverage=0.70)
        if accent is not None and accent_count > 0:
            if accent_mode == "blossoms":
                stamp_blossoms(cv, rng, spots, accent, accent_count)
            elif accent_mode == "berries":
                stamp_berries(cv, rng, spots, accent, accent_count)
        if extra_spots is not None:
            extra_spots.extend(spots)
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
    # 3/4 top-down proportions: the crown is seen from above, so trees are squatter than side view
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
    # V6 hero proportions: trunk radius grows linearly with width (V5 was quadratic, which
    # would turn a hero oak into a barrel); slimmer so limbs and leaf masses read clearly.
    if r_base is None:
        r_base = 8.6
    if r_top is None:
        r_top = 3.0
    leaf_len = leaf_len * (0.62 + 0.38 * wsc)
    grass_h = grass_h * (0.58 + 0.42 * wsc)
    grass_n = max(2, int(round(grass_n * (0.65 + 0.35 * wsc))))

    if not twin:
        crx = 0.5 * crown_w * w
        cry = 0.5 * crown_h * H
        ccx = cx + lean * crown_w * w * 0.30 + crown_shift_x
        ccy = top_y + 2.0 + cry + crown_shift_y + 0.025 * H
        _paint_broadleaf(cv, rng, w=w, H=H, base_x=cx, base_y=base, crown_cx=ccx, crown_cy=ccy, crown_rx=crx, crown_ry=cry,
                         ramp=ramp, bark=bark, layout=layout, k=k, top=top, r_base=r_base, r_top=r_top, lean=lean, bend=bend,
                         plates=plates, cracks=cracks, lenticels=lenticels, moss=moss, snow=snow, accent=accent,
                         accent_mode=accent_mode, accent_count=accent_count, root_scale=root_scale, root_spread=root_spread,
                         root_thick=root_thick, trunk_scale=trunk_scale, limb_scale=limb_scale, skip_prob=skip_prob,
                         no_limbs=no_limbs, brows=brows, leaves=(leaves if leaves is not None else max(7, int(w / 8.5))),
                         leaf_len=leaf_len, leaf_w=leaf_w, front_root_n=front_root_n, detail=detail)
    else:
        # two trunks leaning apart from one root mass; back (left) tree first, then front (right)
        crx = 0.36 * crown_w * w
        cry = 0.40 * crown_h * H
        for phase, side in ((0, -1), (1, 1)):
            bx = cx + side * 2.0
            ccx = cx + side * (0.165 * w)
            ccy = top_y + cry + (0.05 * H if phase == 0 else 0.10 * H)
            lay = _transform_layout(shape)
            _paint_broadleaf(cv, rng, w=w, H=H, base_x=bx, base_y=base, crown_cx=ccx, crown_cy=ccy, crown_rx=crx, crown_ry=cry,
                             ramp=ramp, bark=bark, layout=lay, k=k * 0.82, top=0.46, r_base=r_base, r_top=r_top * 0.9,
                             lean=side * 0.17, bend=0.5, plates=max(10, plates - 8), cracks=1, lenticels=lenticels, moss=moss if phase else None,
                             snow=snow, accent=accent if phase == 1 else None, accent_mode=accent_mode,
                             accent_count=accent_count if phase == 1 else 0, skip_prob=skip_prob, root_scale=0.62 * root_scale,
                             root_spread=0.8, root_thick=0.82, trunk_scale=0.72 * trunk_scale, limb_scale=0.72, no_limbs=True, brows=brows,
                             leaves=0 if phase == 0 else (leaves if leaves is not None else max(7, int(w / 9.5))), leaf_len=leaf_len,
                             leaf_w=leaf_w, front_root_n=0 if phase == 0 else front_root_n, detail=detail if phase == 1 else 0.0)
        # one shared grass skirt & ground dressing for the pair
        dress_base(cv, rng, cx, base, w, ramp, grass=grass_ramp, n=grass_n, height=grass_h, half_w=0.30 * w, fallen=fallen, pebbles=pebbles)
    if not twin:
        dress_base(cv, rng, cx, base, w, ramp, grass=grass_ramp, n=grass_n, height=grass_h, fallen=fallen, pebbles=pebbles)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# CONIFERS (spruce / fir / larch / cypress): stacked drooping needle tiers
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

    def one_tree(bx: float, top_extra_shift: float, scale: float, body_delta: int, seed_shift: int) -> None:
        rr = random.Random(rng.randint(0, 10**9))
        crown_bottom = base - base_vis * H - top_extra_shift
        top_f = {"fir": 0.936, "larch": 0.946, "cypress": 0.958}.get(style, 0.962)
        crown_top = base - H * (top_f - crown_top_pad) - top_extra_shift + 2
        n = tiers if tiers is not None else max(5, min(10, int((crown_bottom - crown_top) / (13.0 * k2 * scale))))
        spacing = (crown_bottom - crown_top) / max(1, n - 1)
        # big flared base + trunk (no finger roots)
        foot = max(2.8, 4.5 * k2 * scale)
        base_flare(cv, bx, base, foot, max(3.8, foot * 1.80), bark, rr, lobes=1, thick=0.85)
        tpts = [(bx, base + 0.4, foot), (bx + 0.25, base - 0.030 * H, foot * 0.88), (bx + 0.6, base - 0.07 * H, 3.1 * k2 * scale),
                (bx - 0.4, base - 0.18 * H, 2.4 * k2 * scale), (bx + 0.4, base - 0.40 * H, 1.65 * k2 * scale),
                (bx - 0.3, base - 0.70 * H, 1.05 * k2 * scale), (bx, base - 0.94 * H, 0.7)]
        cv.paint_tube(tpts, bark, steps=12, plates=4, cracks=1, ridge=False, rng=rr)
        toe_nubs(cv, bx, base, foot, bark, rr, count=2, thick=0.8)
        lead = rr.uniform(-0.03, 0.03) * w
        tier_spots: list[tuple[float, float, float, float, int]] = []
        # paint tiers bottom -> top so upper boughs overlap and cast seams on lower ones
        for i in range(n):
            f = i / max(1, n - 1)  # 0 bottom, 1 top
            y = crown_bottom - f * (crown_bottom - crown_top)
            # species profiles: spruce = pointed spire + wide drooping low skirt; fir = full
            # columnar-parabolic with blunt dome; larch = airy sparse cone; cypress = slim flame
            if style == "fir":
                prof, arm_p, slim = (1.0 - f ** 2.05) * 0.93 + 0.07, 0.94, 1.06
            elif style == "larch":
                prof, arm_p, slim = (1.0 - f ** 1.42) * 0.95 + 0.05, 0.52, 0.90
            elif style == "cypress":
                prof, arm_p, slim = (1.0 - f ** 1.16) * 0.96 + 0.04, 0.80, 0.92
            else:
                prof, arm_p, slim = (1.0 - f ** 1.50) * 0.94 + 0.06, 0.88, 1.0
            half = max(4.2, 0.515 * w * scale * prof * slender * slim * rr.uniform(0.90, 1.06))
            xc = bx + lead * (1.0 - f) + rr.uniform(-0.018, 0.018) * w
            ry = max(4.6, spacing * rr.uniform(0.80, 0.94))
            body = 2 if f > 0.30 + body_delta * 0.12 else 1
            # conifer needle-cloud tiers: main bough + alternating drooping arms
            arms = [(0.0, 0.0, 1.0, 1.0)]
            left = rr.random() < arm_p
            right = rr.random() < arm_p
            if left and f < 0.97:
                arms.append((-0.54, 0.13, 0.56, 0.70))
            if right and f < 0.97:
                arms.append((0.54, 0.17, 0.56, 0.70))
            if style == "larch" or gap > 0.0:
                arms = arms[:1] if rr.random() < 0.55 else arms[:2]
            # paint side arms first (darker), then the top bough
            for ai, (ax, ay, arx, ary) in enumerate(arms[1:] + [arms[0]]):
                is_main = ax == 0.0 and ai == len(arms) - 1
                x = xc + ax * half
                yy = y + ay * ry + rr.uniform(-0.8, 0.8)
                rx = half * arx * rr.uniform(0.92, 1.04)
                ry2 = ry * ary * rr.uniform(0.92, 1.04)
                body_t = body if is_main else max(0, body - 1)
                cv.paint_cloud(x, yy, rx, ry2, ramp, body=body_t, style="droop", rng=rr, occl=2, occl_steps=2, arcs=2, tips=1)
                tier_spots.append((x, yy, rx, ry2, body_t))
        # apex tuft
        ax, ay = bx + lead * 0.2, crown_top + 1.2
        if style == "fir":
            arx, ary = max(5.2, 0.075 * w * scale), max(4.0, spacing * 0.60)
        elif style == "cypress":
            arx, ary = max(3.6, 0.044 * w * scale), max(3.2, spacing * 0.44)
        elif style == "larch":
            arx, ary = max(3.8, 0.048 * w * scale), max(3.2, spacing * 0.46)
        else:
            arx, ary = max(4.4, 0.060 * w * scale), max(3.3, spacing * 0.48)
        # 3/4 top-down apex: a small oval seen from above (not a side-view spike)
        cv.paint_cloud(ax, ay + 0.8, arx * 1.18, ary, ramp, body=3, style="round", rng=rr, occl=1, occl_steps=1, arcs=1, tips=1)
        tier_spots.append((ax, ay, arx * 1.18, ary, 3))
        # visible needle fans poking out of the boughs
        needle_detail_pass(cv, rr, tier_spots, ramp, px_per_item=48.0 if style != "larch" else 62.0, min_dist=5.0,
                           length=max(3.9, 4.7 * scale), edge_per_spot=3, shingles=0.66 if style != "larch" else 0.44)
        if snow is not None:
            # snow lies only on the upper boughs (body >= 2), as plump pads
            snow_caps(cv, rr, [s_ for s_ in tier_spots if s_[4] >= 2], snow, coverage=0.78)
        if moss is not None:
            moss_patch(cv, rr, bx, base - 0.02 * H, w * 0.06 * scale, max(2.6, w * 0.022), moss, body=2)
        dress_base(cv, rr, bx, base, w * scale, ramp, grass=moss or ramp, n=4, height=max(4.2, 5.6 * scale),
                   half_w=0.24 * w * scale, tones=2)

    if trunks == 1:
        one_tree(cx, 0.0, 1.0, 0, 0)
    else:
        one_tree(cx - w * 0.16, 0.10 * H, 0.74, -1, 1)
        one_tree(cx + w * 0.14, 0.0, 0.86, 0, 2)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# SCOTS PINE / PAD PINE: tall bare trunk, airy cloud pads on visible limbs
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
    crx = 0.5 * crown_w * w * 1.05
    ccx = cx + wind * 0.06 * w

    def P(fx: float, fy: float):
        return ccx + fx * crx, ccy + fy * cry

    if pads is None:
        pads = [
            (-0.54, -0.28, 0.36, 0.36, 2), (0.50, -0.42, 0.34, 0.34, 2), (0.05, -0.68, 0.34, 0.34, 3),
            (-0.68, 0.30, 0.34, 0.36, 2), (0.62, 0.18, 0.32, 0.34, 1),
            (-0.16, 0.02, 0.32, 0.32, 2), (0.26, 0.60, 0.30, 0.32, 1),
        ]
    # ---- big base + trunk (tall, bare, slight S-curve) ----
    foot = max(2.8, 4.5 * k2)
    base_flare(cv, cx, base, foot, max(3.6, foot * 1.75), bark, rng, lobes=1, thick=0.85)
    trunk = [(cx, base + 0.4, foot), (cx + 0.2, base - 0.028 * H, foot * 0.86), (cx + 0.6, base - 0.07 * H, 3.4 * k2),
             (cx + 2.0 + lean * 4, base - 0.20 * H, 2.9 * k2),
             (cx + 1.2 + lean * 8, base - 0.36 * H, 2.4 * k2), (cx - 0.8 + lean * 12, base - 0.52 * H, 1.95 * k2),
             (cx - 2.2 + wind * w * 0.04, base - 0.70 * H, 1.45 * k2), (cx - 1.0 + wind * w * 0.07, base - 0.86 * H, 1.0 * k2)]
    cv.paint_tube(trunk, bark, steps=12, plates=bark_plates, cracks=2, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=2, thick=0.8)

    # ---- visible limbs reaching to the outer pads ----
    limb_pads = sorted(pads, key=lambda t: -abs(t[0]))[: max(0, visible_limbs)]
    for (fx, fy, rxf, ryf, body) in limb_pads:
        px, py = P(fx, fy)
        # attach on the trunk at the height of the pad
        f_tr = max(0.0, min(1.0, 1.0 - (base - py) / H))
        ty = min(base - 0.30 * H, py + ryf * cry * 0.55)
        tx = cx + lean * 10 * (ty / base) + rng.uniform(-1.5, 1.5)
        mx = 0.5 * (tx + px)
        my = min(ty, py) + abs(px - tx) * 0.16 - 3.0
        ex = px - (px - tx) * 0.22
        ey = py + ryf * cry * 0.10
        r0 = 2.2 * k2 if abs(fx) > 0.3 else 1.8 * k2
        cv.paint_tube([(tx, ty, r0), (mx, my, r0 * 0.72), (ex, ey, 0.85)], bark, steps=10, plates=1, cracks=0, ridge=False, rng=rng)

    # ---- pads: dark/back first, then lit/top; snow on top ----
    order = sorted(enumerate(pads), key=lambda it: (it[1][4], -it[1][1], -it[1][0]))
    spots: list[tuple[float, float, float, float, int]] = []
    for _, (fx, fy, rxf, ryf, body) in order:
        x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
        rx = rxf * crx * rng.uniform(0.94, 1.06)
        ry = ryf * cry * rng.uniform(0.94, 1.06)
        cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="pad" if abs(fx) < 0.3 else "wide", rng=rng, occl=2, occl_steps=2, arcs=3, tips=1)
        spots.append((x, y, rx, ry, body))
    needle_detail_pass(cv, rng, spots, ramp, px_per_item=48.0, min_dist=5.0, length=max(4.0, 3.7 * min(1.3, k2 + 0.35)),
                       edge_per_spot=3, shingles=0.62)
    if snow is not None:
        snow_caps(cv, rng, spots, snow, coverage=0.80)
    dress_base(cv, rng, cx, base, w, ramp, grass=ramp, n=4, height=5.4, half_w=0.22 * w, fallen=1, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# WIND-SWEPT EVERGREEN (juniper, tamarisk, monterey cypress, krummholz)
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
    # trunk bends away from the wind (wind blows from the leeward... crown streams to wind_dir side)
    wd = wind_dir
    top_y = base - trunk_h * H
    top_x = cx + wd * 0.14 * w
    foot = max(2.8, trunk_r * k2 * 1.02)
    base_flare(cv, cx, base, foot, max(3.2, foot * 1.70), bark, rng, lobes=1, thick=0.85)
    trunk = [(cx, base + 0.4, foot), (cx - wd * 0.006 * w, base - 0.035 * H, foot * 0.86),
             (cx - wd * 0.02 * w, base - 0.10 * H, trunk_r * 0.86 * k2),
             (cx + wd * 0.02 * w, base - 0.24 * H, trunk_r * 0.72 * k2), (cx + wd * 0.075 * w, base - 0.40 * H, trunk_r * 0.58 * k2),
             (top_x, top_y, trunk_r * 0.44 * k2)]
    cv.paint_tube(trunk, bark, steps=12, plates=max(8, int(10 * k2)), cracks=1, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=1, thick=0.85)

    # crown clouds: a broad windward tuft plus streaming leeward tiers
    crx = 0.52 * crown_frac * w
    cry = 0.5 * crown_frac * H
    ccy = top_y - cry * 0.62
    ccx = cx + wd * 0.05 * w

    def P(fx: float, fy: float):
        return ccx + fx * crx, ccy + fy * cry

    # main clouds: index 0/1 = back/leeward tails; later = top/lit
    items = [
        (0.62, 0.42, 0.42, 0.36, 1), (0.20, 0.56, 0.40, 0.38, 1), (-0.36, 0.42, 0.32, 0.36, 1),
        (0.78, -0.02, 0.40, 0.36, 2), (0.26, -0.22, 0.42, 0.42, 2), (-0.18, -0.34, 0.34, 0.40, 2),
        (-0.46, 0.02, 0.34, 0.38, 2), (0.52, 0.22, 0.34, 0.34, 2),
    ]
    if tiers >= 4:
        items += [(0.86, 0.28, 0.34, 0.30, 1), (-0.60, -0.22, 0.28, 0.30, 3 if wd > 0 else 2)]
    spots = []
    for (fx, fy, rxf, ryf, body) in items[: 5 + tiers * 2]:
        fxx = fx * wd  # mirror layout for wind_dir=-1
        x, y = P(fxx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
        rx = rxf * crx * rng.uniform(0.92, 1.08)
        ry = ryf * cry * rng.uniform(0.92, 1.08)
        style = pad_style if abs(fxx) > 0.15 else "round"
        cv.paint_cloud(x, y, rx, ry, ramp, body=body, style=style, rng=rng, occl=2, occl_steps=2, arcs=3, tips=1)
        spots.append((x, y, rx, ry, body))
    leaf_detail_pass(cv, rng, spots, ramp, px_per_item=66.0, min_dist=5.2, size=4.0, rim_px=70.0, rim_len=4.4, rim_min_dist=3.0, puff_min_r=2.8, puff_max_r=4.4)
    if snow is not None:
        snow_caps(cv, rng, spots, snow, coverage=0.76)
    if accent is not None:
        stamp_blossoms(cv, rng, spots, accent, accent_count, rmin=2.0, rmax=3.0)
    dress_base(cv, rng, cx, base, w, ramp, n=4, height=max(4.6, 5.4 * min(1.2, k2 + 0.25)), half_w=0.24 * w, fallen=1, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# WILLOW: stout leaning trunk, rounded crown, long cascading leaf curtains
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
    top_y = base - H
    crown_bot = base - 0.34 * H
    ccy = top_y + 0.33 * H
    crx = 0.475 * w
    cry = 0.26 * H
    ccx = cx + lean * 6

    def P(fx: float, fy: float):
        return ccx + fx * crx, ccy + fy * cry

    strand_spots: list[tuple[float, float, float, float, int]] = []

    def strand(x0: float, y0: float, length: float, rx0: float, body0: int, phase: float, drift: float, rng2: random.Random) -> None:
        n = max(3, int(length / max(5.2, rx0 * 1.24)))
        for j in range(n):
            f = j / max(1, n - 1)
            x = x0 + drift * f * length * 0.16 + math.sin(phase + f * 5.2) * rx0 * 0.55
            y = y0 + f * length
            r = rx0 * (1.0 - 0.34 * f) * rng2.uniform(0.85, 1.12)
            ry = r * rng2.uniform(1.05, 1.35)
            body = max(0, body0 - (1 if f > 0.72 else 0) + rng2.choice((0, 0, 1)) if body0 >= 1 else 0)
            cv.paint_cloud(x, y, r, ry, ramp, body=body, style="clump", rng=rng2, occl=2, occl_steps=1, arcs=1, tips=1, bubbles=2)
            strand_spots.append((x, y, r, ry, body))

    # --- back curtain (behind trunk) ---
    back_strands = []
    for i in range(strands // 2):
        fx = rng.uniform(-0.86, 0.86)
        x0, y0 = P(fx, rng.uniform(0.15, 0.55))
        ln = rng.uniform(0.22, 0.40) * H
        back_strands.append((x0, y0, ln, rng.uniform(5.6, 7.4), 1, rng.uniform(0, TAU), fx, rng))
    for st in sorted(back_strands, key=lambda s: -s[0][0] if False else s[5]):
        strand(*st)

    # --- big flared base + trunk (leaning, forked limbs) ---
    foot = max(4.0, 8.2 * k2)
    base_flare(cv, cx, base, foot, max(5.0, foot * 1.90), bark, rng, lobes=2, thick=0.95)
    tpts = [(cx, base + 0.4, foot), (cx - 0.3, base - 0.030 * H, foot * 0.90), (cx - 0.8, base - 0.075 * H, 6.3 * k2),
            (cx - 2.2 + lean, base - 0.135 * H, 5.5 * k2),
            (cx - 2.0 + lean * 2, base - 0.21 * H, 4.7 * k2), (cx + 0.8 + lean * 3, base - 0.31 * H, 4.0 * k2),
            (cx + 1.2 + lean * 4, base - 0.40 * H, 3.2 * k2)]
    cv.paint_tube(tpts, bark, steps=12, plates=20, cracks=2, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=2, thick=0.9)
    xt, yt, rt = tpts[-1]
    for side, dxm, dym in ((-1, 0.20 * w, 0.17 * H), (1, 0.21 * w, 0.18 * H), (0, 0.02 * w, 0.22 * H)):
        if side == 0:
            pts = [(xt + 0.4, yt, rt * 0.9), (xt + 3.5, yt - dym * 0.45, rt * 0.72), (xt + 0.5, yt - dym, 1.5)]
        else:
            pts = [(xt + side * 0.6, yt + 1.0, rt * 0.86), (xt + side * dxm * 0.5, yt - dym * 0.42, rt * 0.68),
                   (xt + side * dxm * 0.95, yt - dym * 0.95, 1.6)]
        cv.paint_tube(pts, bark, steps=10, plates=2, cracks=0, ridge=False, rng=rng)
    if moss is not None:
        moss_patch(cv, rng, cx - 0.05 * w, base - 0.035 * H, 0.075 * w, max(2.6, 0.024 * H), moss, body=2)
        moss_patch(cv, rng, cx + 0.08 * w, base - 0.025 * H, 0.06 * w, max(2.2, 0.02 * H), moss, body=1)

    # --- crown top clouds ---
    items = [
        (-0.66, 0.30, 0.38, 0.44, 2), (0.62, 0.26, 0.34, 0.42, 1), (-0.32, 0.42, 0.34, 0.42, 2), (0.32, 0.44, 0.32, 0.40, 1),
        (-0.80, -0.08, 0.32, 0.42, 2), (0.76, -0.14, 0.30, 0.38, 1), (-0.34, -0.36, 0.38, 0.44, 3), (0.22, -0.46, 0.34, 0.40, 3),
        (0.02, 0.06, 0.40, 0.48, 2), (-0.08, -0.12, 0.28, 0.34, 3),
    ]
    crown_spots = []
    for (fx, fy, rxf, ryf, body) in items:
        x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
        rx = rxf * crx * rng.uniform(0.94, 1.06)
        ry = ryf * cry * rng.uniform(0.94, 1.06)
        cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="round", rng=rng, occl=2, occl_steps=2, arcs=3, tips=2)
        crown_spots.append((x, y, rx, ry, body))

    # --- front curtains cascading from the crown rim ---
    front = []
    cs = strands - strands // 2
    for i in range(cs):
        fx = (-0.92 + 1.84 * (i + rng.uniform(0.15, 0.85)) / max(1, cs))
        x0, _ = P(fx, 0.15)
        _, y0 = P(fx, rng.uniform(0.30, 0.62))
        # longer at the flanks, shorter in the middle so the trunk stays visible
        centre = 1.0 - abs(fx) * 0.70
        ln = H * (0.18 + 0.26 * centre) * rng.uniform(0.82, 1.12)
        ln = min(ln, (base - 0.10 * H) - y0)
        front.append((x0, y0, max(8.0, ln), rng.uniform(5.6, 7.6), 2 if fx < 0.25 else 1, rng.uniform(0, TAU), fx * 0.7, rng))
    for j, st in enumerate(sorted(front, key=lambda s: (s[0] > ccx, abs(s[0] - ccx)))):
        strand(*st)
    # a few trailing wisps on top-left for light
    for _ in range(3):
        x, y, rx, ry, body = rng.choice(crown_spots[:5])
        strand(x - rx * 0.3, y + ry * 0.3, H * rng.uniform(0.10, 0.18), rng.uniform(4.9, 6.2), 2, rng.uniform(0, TAU), -0.6, rng)
    leaf_detail_pass(cv, rng, crown_spots + strand_spots, ramp, px_per_item=68.0, min_dist=5.0, size=3.8, rim_px=74.0, rim_len=4.2, rim_min_dist=2.9, puff_min_r=2.7, puff_max_r=4.3)
    dress_base(cv, rng, cx, base, w, ramp, grass=moss or ramp, n=5, height=5.8, half_w=0.26 * w, fallen=2, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# ACACIA: umbrella canopy of flat clouds over gnarled forks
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
    top_y = base - H
    crx = 0.5 * canopy_w * w
    low_y = base - 0.50 * H
    high_y = top_y + 0.17 * H
    lean = rng.uniform(-0.5, 0.5)

    # big flared base + short crooked trunk forking low
    foot = max(3.6, 8.8 * k2)
    base_flare(cv, cx, base, foot, max(4.2, foot * 1.85), bark, rng, lobes=2, thick=0.9)
    tp = [(cx, base + 0.4, foot), (cx - 0.5, base - 0.028 * H, foot * 0.88), (cx - 1.6, base - 0.070 * H, 6.6 * k2),
          (cx + 1.2 + lean * 4, base - 0.14 * H, 5.6 * k2),
          (cx + 0.6 + lean * 7, base - trunk_h * H * 0.72, 4.7 * k2), (cx - 0.4 + lean * 9, base - trunk_h * H, 4.0 * k2)]
    cv.paint_tube(tp, bark, steps=12, plates=14, cracks=2, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=2, thick=0.9)
    xt, yt, rt = tp[-1]

    # fork limbs
    limbs = [
        ([(xt + 0.5, yt, rt * 0.9), (xt - 0.11 * w, yt - 0.065 * H, rt * 0.78), (xt - 0.26 * w, yt - 0.12 * H, 2.4), (xt - 0.36 * w, yt - 0.155 * H, 1.4)]),
        ([(xt + 0.5, yt, rt * 0.9), (xt + 0.10 * w, yt - 0.07 * H, rt * 0.78), (xt + 0.24 * w, yt - 0.125 * H, 2.4), (xt + 0.35 * w, yt - 0.165 * H, 1.4)]),
        ([(xt, yt, rt * 0.86), (xt + 0.02 * w, yt - 0.075 * H, rt * 0.72), (xt + 0.04 * w, yt - 0.15 * H, 2.0), (xt + 0.01 * w, yt - 0.215 * H, 1.3)]),
    ]
    for l in limbs:
        cv.paint_tube(l, bark, steps=10, plates=3, cracks=0, ridge=False, rng=rng)

    def canopy(y: float, fx_list, rxf: float, ryf: float, base_body: int, tag: str) -> list:
        spots = []
        for i, fx in enumerate(fx_list):
            x = cx + fx * crx * rng.uniform(0.95, 1.05)
            yy = y + rng.uniform(-0.03, 0.03) * H
            rx = rxf * crx * rng.uniform(0.92, 1.06)
            ry = ryf * H * rng.uniform(0.92, 1.06)
            body = base_body if fx < 0.25 else max(1, base_body - 1)
            cv.paint_cloud(x, yy, rx, ry, ramp, body=body, style="wide", rng=rng, occl=2, occl_steps=2, arcs=3, tips=1)
            spots.append((x, yy, rx, ry, body))
        return spots

    # lower tier (behind), then upper tiers
    y_low = base - 0.40 * H
    flat_spots = []
    flat_spots += canopy(y_low + 0.015 * H, [-0.70, -0.26, 0.22, 0.68], 0.27, 0.102, 1, "low")
    y_mid = base - 0.515 * H
    flat_spots += canopy(y_mid, [-0.40, 0.08, 0.52], 0.26, 0.094, 2, "mid")
    y_top = base - 0.625 * H
    flat_spots += canopy(y_top, [-0.18, 0.28], 0.24, 0.086, 2, "top")
    flat_spots += canopy(base - 0.705 * H, [-0.02], 0.21, 0.070, 3, "crown")
    if twin_tier:
        flat_spots += canopy(base - 0.605 * H, [-0.64, -0.28], 0.22, 0.080, 3, "side_hi")
        flat_spots += canopy(base - 0.485 * H, [0.52, 0.84], 0.22, 0.082, 1, "side_lo")
    leaf_detail_pass(cv, rng, flat_spots, ramp, px_per_item=52.0, min_dist=5.2, size=3.9, rim_px=58.0, rim_len=4.4, rim_min_dist=3.0, puff_min_r=2.8, puff_max_r=4.4)
    dress_base(cv, rng, cx, base, w, ramp, n=5, height=5.4, half_w=0.25 * w, fallen=2, pebbles=2)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# BAOBAB: massive bottle trunk, stubby limbs, sparse pads
# ---------------------------------------------------------------------------
def baobab(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, k: float = 1.0,
           shadow_ry: float | None = None, sparse: float = 1.0) -> tuple:
    h = int(round(h * 0.95))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 18), bottom=9, top_extra=9, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    top_y = base - H

    # broad pedestal base + bottle trunk: fat belly around 0.22H
    foot = 0.102 * w
    base_flare(cv, cx, base, foot, 0.090 * H, bark, rng, lobes=2, thick=0.82)
    belly = 0.135 * w
    tp = [(cx, base + 0.4, foot), (cx - 0.003 * w, base - 0.030 * H, 0.108 * w), (cx - 0.008 * w, base - 0.075 * H, 0.120 * w),
          (cx - 0.012 * w, base - 0.12 * H, belly),
          (cx - 0.008 * w, base - 0.19 * H, belly * 0.98), (cx + 0.004 * w, base - 0.27 * H, 0.112 * w),
          (cx + 0.012 * w, base - 0.35 * H, 0.088 * w), (cx + 0.006 * w, base - 0.43 * H, 0.066 * w),
          (cx - 0.006 * w, base - 0.50 * H, 0.052 * w)]
    cv.paint_tube(tp, bark, steps=12, plates=16, cracks=3, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=2, thick=0.8)
    xt, yt, rt = tp[-1]
    # stubby twig limbs
    for side, dx, dy in ((-1, 0.14 * w, 0.10 * H), (1, 0.16 * w, 0.11 * H), (0.2, 0.03 * w, 0.14 * H), (-0.4, -0.09 * w, 0.12 * H), (1, 0.07 * w, 0.12 * H)):
        r0 = 2.6 * k2 if abs(dx) > 0.05 * w else 2.2 * k2
        pts = [(xt + side * 0.3 + (xt - cx) * 0.0, yt + 1.5, r0), (xt + dx * 0.55, yt - dy * 0.55, r0 * 0.72), (xt + dx, yt - dy, 0.95)]
        cv.paint_tube(pts, bark, steps=8, plates=1, cracks=0, ridge=False, rng=rng)
    # sparse foliage pads on top
    spots: list[tuple[float, float, float, float, int]] = []
    pad_list = [(-0.24, 0.71, 0.17, 0.055, 2), (0.10, 0.78, 0.19, 0.060, 2), (0.33, 0.70, 0.15, 0.052, 1),
                (-0.05, 0.63, 0.14, 0.050, 1), (0.02, 0.86, 0.12, 0.040, 3)]
    if sparse > 0.8:
        pad_list.append((0.46, 0.62, 0.11, 0.045, 1))
    for i, (fx, fy, rxf, ryf, body) in enumerate(pad_list):
        x = cx + fx * w * rng.uniform(0.95, 1.05)
        y = base - fy * H + rng.uniform(-1.5, 1.5)
        rx = rxf * w * rng.uniform(0.94, 1.06)
        ry = ryf * H * rng.uniform(0.94, 1.06)
        cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="wide", rng=rng, occl=2, occl_steps=2, arcs=2, tips=1)
        spots.append((x, y, rx, ry, body))
    leaf_detail_pass(cv, rng, spots, ramp, px_per_item=44.0, min_dist=5.0, size=3.9, rim_px=54.0, rim_len=4.2, rim_min_dist=2.9, puff_min_r=2.8, puff_max_r=4.4)
    dress_base(cv, rng, cx, base, w, ramp, n=4, height=5.0, half_w=0.22 * w, fallen=2, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# PALM: curved ringed trunk, arching feather fronds (or fan blades), fruit
# ---------------------------------------------------------------------------
def _stamp_blade(cv: Canvas, x0: float, y0: float, x1: float, y1: float, w0: float, w1: float, col: RGB) -> None:
    """Fast tapered capsule in one flat colour (local bbox only)."""
    h, w = cv.op.shape
    pad = max(w0, w1) + 2
    xa = max(0, int(math.floor(min(x0, x1) - pad)))
    xb = min(w, int(math.ceil(max(x0, x1) + pad)))
    ya = max(0, int(math.floor(min(y0, y1) - pad)))
    yb = min(h, int(math.ceil(max(y0, y1) + pad)))
    if xa >= xb or ya >= yb:
        return
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    dx, dy = x1 - x0, y1 - y0
    L2 = max(1e-6, dx * dx + dy * dy)
    t = np.clip(((X - x0) * dx + (Y - y0) * dy) / L2, 0.0, 1.0)
    qx = x0 + t * dx
    qy = y0 + t * dy
    d2 = (X - qx) ** 2 + (Y - qy) ** 2
    rad = w0 + (w1 - w0) * t
    m = d2 <= rad * rad
    cv.rgb[ya:yb, xa:xb][m] = col
    cv.op[ya:yb, xa:xb] |= m


def _frond(cv: Canvas, rng: random.Random, p0: tuple[float, float], ang: float, length: float, width: float,
           ramp: FoliageRamp, body: int, *, droop: float = 0.42, leaflets: float = 1.0, curl: float = 0.0,
           lean_dir: int = 1) -> None:
    """Arching palm frond: two rows of tapered leaflets around a curved spine."""
    tones = ramp.tones
    c_up = tones[min(4, body + 1)]
    c_up_hi = tones[min(4, body + 2)]
    c_lo = tones[max(0, body - 0)]
    c_lo_sh = tones[max(0, body - 1)]
    c_spine = tones[min(4, body + 1)]
    cx0, cy0 = p0
    ca, sa = math.cos(ang), math.sin(ang)
    # spine control points: out along ang, arcs up slightly then droops at the tip
    def pt(s: float) -> tuple[float, float]:
        # s in 0..1 along frond
        up = math.sin(s * math.pi * 0.58) * 0.13 * length
        dn = (s ** 2.35) * droop * length
        x = cx0 + ca * length * s
        y = cy0 + sa * length * s * 0.80 - up + dn
        return x, y

    n_s = 34
    spine = [pt(i / n_s) for i in range(n_s + 1)]
    # accumulate sample normals
    def tangent(i: int) -> tuple[float, float]:
        a = spine[max(0, i - 1)]
        b = spine[min(n_s, i + 1)]
        dx, dy = b[0] - a[0], b[1] - a[1]
        l = math.hypot(dx, dy) or 1.0
        return dx / l, dy / l

    # leaflet list: (index, side, length)
    # V6 hero: denser, finer leaflet rows so a large frond reads as a feather, not a comb
    spacing = max(1.45, 2.35 / max(0.6, leaflets))
    n_lf = int((length * 0.86) / spacing)
    lfs = []
    for j in range(n_lf):
        s = 0.10 + 0.86 * (j / max(1, n_lf - 1))
        i = min(n_s, int(round(s * n_s)))
        tx, ty = tangent(i)
        nx, ny = -ty, tx
        # make sure n points "up" (negative y) for upper side
        if ny > 0:
            nx, ny = -nx, -ny
        prof = math.sin(math.pi * min(1.0, (s - 0.04) / 0.96) ** 0.72)  # 0 at base/tip, 1 mid
        ll = width * (0.34 + 0.78 * prof)
        lfs.append((i, s, nx, ny, tx, ty, ll))
    # draw lower-side leaflets first (shadow), then spine, then upper leaflets (lit)
    for side in (1, -1):
        for (i, s, nx, ny, tx, ty, ll) in lfs:
            # side=+1 means "down" (shadow) side; flip normal accordingly
            bx, by = spine[i]
            # leaflet direction: mostly sideways, angled toward the tip and slightly drooping
            dx = -nx * side * 0.86 + tx * 0.50
            dy = -ny * side * 0.86 + ty * 0.50 + 0.20
            dl = math.hypot(dx, dy) or 1.0
            dx, dy = dx / dl, dy / dl
            ex, ey = bx + dx * ll, by + dy * ll
            w0 = 1.30 if side > 0 else 1.42
            w1 = 0.52
            if side > 0:  # lower / shadow side
                col = c_lo_sh if (i % 3 == 0) else c_lo
                _stamp_blade(cv, bx, by, ex, ey, w0, w1, col)
                # crisp lit edge on top
                _stamp_blade(cv, bx, by - 0.6, ex, ey - 0.6, 0.56, 0.38, c_lo)
            else:
                col = c_up_hi if (i % 4 == 1) else c_up
                _stamp_blade(cv, bx, by, ex, ey, w0, w1, col)
        if side == 1:
            # spine between the rows
            for i in range(n_s):
                _stamp_blade(cv, spine[i][0], spine[i][1], spine[i + 1][0], spine[i + 1][1], max(0.9, 2.3 * (1 - 0.7 * i / n_s)), max(0.8, 2.0 * (1 - 0.7 * (i + 1) / n_s)), c_spine)
    # a dark base collar so the frond sits in the crown
    _stamp_blade(cv, p0[0], p0[1], p0[0] + ca * 4.0, p0[1] + sa * 4.0 + 1.2, 2.4, 1.6, tones[max(0, body - 1)])


def _fan_blade(cv: Canvas, rng: random.Random, hub: tuple[float, float], ang: float, radius: float, ramp: FoliageRamp,
               body: int, *, spread_deg: float = 150.0, n: int = 9, stem: float = 0.0) -> None:
    tones = ramp.tones
    hx, hy = hub
    # fan of pleated segments
    for k in range(n):
        f = (k / max(1, n - 1)) * 2.0 - 1.0
        a = ang + math.radians(spread_deg * 0.5) * f
        rr = radius * (0.80 + 0.20 * math.cos(f * 1.4)) * rng.uniform(0.94, 1.04)
        ex, ey = hx + math.cos(a) * rr, hy + math.sin(a) * rr * 0.86 + (abs(f) ** 1.5) * rr * 0.20
        col = tones[min(4, body + 1)] if k % 3 == 1 else (tones[body] if k % 3 == 2 else tones[max(0, body - 1)] if f > 0.1 else tones[min(4, body + 1)])
        if k % 2 == 0:
            col = tones[min(4, body + 1 if k % 4 == 0 else body)]
        _stamp_blade(cv, hx, hy, ex, ey, 1.15, 1.85, col)
        # pleat shadow line between segments
        if k < n - 1:
            a2 = ang + math.radians(spread_deg * 0.5) * ((k + 0.5) / max(1, n - 1) * 2.0 - 1.0)
            _stamp_blade(cv, hx + math.cos(a2) * radius * 0.25, hy + math.sin(a2) * radius * 0.22,
                         hx + math.cos(a2) * rr * 0.88, hy + math.sin(a2) * rr * 0.80, 0.55, 0.5, tones[max(0, body - 1)])


def _stamp_fruit(cv: Canvas, rng: random.Random, x: float, y: float, r: float, color: RGB) -> None:
    ramp = accent_ramp(color)
    yy, xx = np.mgrid[0:cv.H, 0:cv.W]
    d = (xx - x) ** 2 + (yy - y) ** 2 <= r * r
    cv.write(d, ramp.mid)
    hl = (xx - (x - r * 0.36)) ** 2 + (yy - (y - r * 0.36)) ** 2 <= (r * 0.5) ** 2
    cv.write(d & hl, ramp.hi)
    sh = (xx - (x + r * 0.36)) ** 2 + (yy - (y + r * 0.36)) ** 2 <= (r * 0.56) ** 2
    cv.write(d & sh & ~hl, ramp.shadow)
    cv.darken(shift_mask(d, 0, 1) & ~d & cv.op, 1)


def palm(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, lean_dir: int = 1,
         fronds: int = 8, fruit: RGB | None = None, twin: bool = False, fan: bool = False,
         trunk_frac: float = 0.60, frond_len: float = 0.50, k: float = 1.0, droop: float = 0.46,
         shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.92))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=14, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry

    def one_palm(bx: float, top_x_shift: float, top_y: float, scale: float, bd: int, is_front: bool = True) -> None:
        rr = random.Random(rng.randint(0, 10**9))
        top_x = cx + top_x_shift
        th = base - top_y
        # curved trunk: base x -> S-curve -> crown x
        b0 = bx
        pts = [(b0, base + 0.3, 0.050 * w * scale * 1.0), (b0 + (top_x - b0) * 0.08, base - th * 0.10, 0.046 * w * scale), (b0 + (top_x - b0) * 0.14 - lean_dir * 0.030 * w, base - th * 0.18, 0.045 * w * scale),
               (b0 + (top_x - b0) * 0.32 + lean_dir * 0.02 * w, base - th * 0.40, 0.040 * w * scale),
               (b0 + (top_x - b0) * 0.62 - lean_dir * 0.025 * w, base - th * 0.66, 0.036 * w * scale),
               (b0 + (top_x - b0) * 0.86 + lean_dir * 0.015 * w, base - th * 0.88, 0.034 * w * scale),
               (top_x, top_y, 0.040 * w * scale)]
        # big rounded base bulb (ringed, no finger roots) then the trunk
        foot = max(2.6, 0.062 * w * scale)
        cv.paint_tube([(b0, base + 0.4, foot * 1.04), (b0, base - th * 0.035, foot * 0.96), (b0, base - th * 0.085, 0.047 * w * scale)],
                      bark, steps=9, plates=0, cracks=0, ridge=False, ring_period=4.6, rng=rr)
        cv.paint_tube(pts, bark, steps=12, plates=0, cracks=0, ridge=False, ring_period=5.4, rng=rr)
        toe_nubs(cv, b0, base, foot, bark, rr, count=2, thick=0.8)

        # crown fronds
        if fan:
            # fan-palm (3/4 top-down): fans radiate around the crown hub; the front fan faces the viewer
            n_fan = 6
            hubs = []
            for i in range(n_fan):
                ang = -math.pi / 2 + (i / n_fan) * TAU + rr.uniform(-0.10, 0.10)
                side_f = math.cos(ang)
                front = math.sin(ang)  # +1 toward viewer, -1 away (behind)
                pet = (0.125 + 0.06 * (0.5 + 0.5 * front) + 0.02 * abs(side_f)) * min(w * 0.9, H * 1.05) * scale
                pet *= 1.10 if side_f * lean_dir > 0 else 0.92
                hx = top_x + math.cos(ang) * pet
                hy = top_y - 1.0 + math.sin(ang) * pet * 0.80
                hubs.append((front, side_f, ang, hx, hy))
            hubs.sort(key=lambda h: h[0])  # back (up/away) fans first, front fans last
            for front, side_f, ang, hx, hy in hubs:
                body = (1 if front < -0.35 else 2) + bd
                cv.paint_tube([(top_x, top_y, 2.2 * k2 * scale + 0.4), ((top_x + hx) * 0.5, (top_y + hy) * 0.5 - 1.2, 1.7), (hx, hy, 1.4)],
                              ramp, steps=6, plates=0, cracks=0, ridge=False, rng=rr, bands=[-0.45, 0.05, 0.45, 0.8], tone_floor=1, tone_cap=3)
                rad = (0.195 + 0.075 * (0.5 + 0.5 * front) + 0.02 * abs(side_f)) * w * scale
                rad *= 1.10 if side_f * lean_dir > 0 else 0.90
                _fan_blade(cv, rr, (hx, hy), ang, rad, ramp, body, n=15, spread_deg=158.0)
        else:
            # feather palm (3/4 top-down): radial rosette — fronds pointing away (up) are foreshortened
            # & shorter; side fronds long; front fronds arch down toward the viewer over the trunk
            n = max(7, fronds + 1)
            specs = []
            for i in range(n):
                ang = -math.pi / 2 + (i / n) * TAU + rr.uniform(-0.10, 0.10)
                side_f = math.cos(ang)
                front = math.sin(ang)  # +1 toward viewer (down), -1 away (up)
                fscale = 0.68 + 0.26 * (0.5 + 0.5 * front) + 0.08 * abs(side_f)
                ln = frond_len * w * scale * fscale * rr.uniform(0.92, 1.08)
                if side_f * lean_dir > 0:
                    ln *= 1.13
                else:
                    ln *= 0.90
                if side_f * lean_dir < -0.55 and rr.random() < 0.30:
                    continue  # windward gap so the rosette is not a perfect disc
                specs.append((front, side_f, ang, ln, rr.uniform(0.80, 1.20)))
            specs.sort(key=lambda sp: sp[0])  # back/away fronds first, front/toward-viewer fronds last
            for front, side_f, ang, ln, dr in specs:
                back = front < -0.30
                body = (1 if back else 2) + bd
                _frond(cv, rr, (top_x + lean_dir * 0.006 * w, top_y - 1.5), ang, ln, 0.118 * w * scale + 4.0, ramp, body,
                       droop=droop * (1.24 - 0.30 * front) * dr, leaflets=1.55, lean_dir=lean_dir)
            # crown heart / bud sitting in the middle of the rosette
            cv.paint_cloud(top_x, top_y - 2.0, 0.050 * w * scale + 2, 0.036 * w * scale + 2, ramp, body=1 + bd, style="clump", rng=rr, occl=1, occl_steps=1, arcs=1, tips=0)
        if fruit is not None and not fan:
            for j in range(4 if fruit == ACCENTS["coconut"] else 5):
                fx = top_x + (-1 if j % 2 else 1) * rr.uniform(2.4, 5.6) * scale
                fy = top_y + rr.uniform(2.2, 5.4) * scale + (0 if j < 2 else 4.2)
                _stamp_fruit(cv, rr, fx, fy, rr.uniform(3.0, 4.0) * scale, fruit)
        # grass skirt at the foot
        dress_base(cv, rr, b0, base, w * scale, ramp, n=3, height=4.8 * scale + 0.8, half_w=0.20 * w * scale, tones=2, flanks=True)

    if not twin:
        crown_top = base - trunk_frac * H
        base_x = cx - lean_dir * 0.11 * w
        one_palm(base_x, lean_dir * 0.10 * w, crown_top, 1.0, 0)
    else:
        # back palm (left, shorter), front palm (right, taller)
        one_palm(cx - 0.08 * w, -0.165 * w, base - 0.50 * H, 0.82, -1, is_front=False)
        one_palm(cx + 0.02 * w, 0.165 * w, base - 0.66 * H, 0.92, 0, is_front=True)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# BANANA: pseudo-stem with big paddle leaves
# ---------------------------------------------------------------------------
def _paddle_leaf(cv: Canvas, rng: random.Random, x0: float, y0: float, ang: float, length: float, width: float,
                 ramp: FoliageRamp, body: int, *, droop: float = 0.35, tears: int = 2) -> None:
    """Big banana/monstera-style paddle leaf with midrib, shaded halves and a torn edge."""
    tones = ramp.tones
    ca, sa = math.cos(ang), math.sin(ang)

    def spine(s: float) -> tuple[float, float]:
        x = x0 + ca * length * s
        y = y0 + sa * length * s - math.sin(s * math.pi * 0.7) * 0.10 * length + (s ** 2.0) * droop * length
        return x, y

    n_s = 22
    pts = [spine(i / n_s) for i in range(n_s + 1)]
    # tangent & normal per sample
    def half_width(s: float) -> float:
        # sheath base -> broad lamina -> pointed tip
        if s < 0.07:
            return width * (0.36 + 0.26 * s / 0.07)
        return width * (0.60 + 0.42 * math.sin(math.pi * min(1.0, (s - 0.07) / 0.93) ** 0.80))

    # tear notches
    tear_s = sorted(rng.uniform(0.38, 0.82) for _ in range(tears))
    h, w = cv.op.shape
    pad = width + 4
    xa = max(0, int(min(p[0] for p in pts) - pad)); xb = min(w, int(max(p[0] for p in pts) + pad + 1))
    ya = max(0, int(min(p[1] for p in pts) - pad)); yb = min(h, int(max(p[1] for p in pts) + pad + 1))
    if xa >= xb or ya >= yb:
        return
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    best_d = np.full(X.shape, 1e9, np.float32)
    best_i = np.zeros(X.shape, np.int32)
    P = np.stack([X.ravel(), Y.ravel()], axis=1)
    S = np.array(pts, np.float32)
    for i in range(n_s + 1):
        d = (P[:, 0] - S[i, 0]) ** 2 + (P[:, 1] - S[i, 1]) ** 2
        sel = d < best_d.ravel()
        best_d.ravel()[sel] = d[sel]
        best_i.ravel()[sel] = i
    i = best_i
    ss = i / n_s
    tx = np.zeros_like(ss, np.float32); ty = np.zeros_like(ss, np.float32)
    for k in range(n_s + 1):
        sel = i == k
        if not sel.any():
            continue
        a = pts[max(0, k - 1)]; b = pts[min(n_s, k + 1)]
        dx, dy = b[0] - a[0], b[1] - a[1]
        l = math.hypot(dx, dy) or 1.0
        tx[sel] = dx / l; ty[sel] = dy / l
    nx, ny = -ty, tx
    # orient normal "down" (positive y) for the lower half
    sgn = np.where(ny >= 0, 1.0, -1.0)
    nx *= sgn; ny *= sgn
    lat = (X - S[i, 0]) * nx + (Y - S[i, 1]) * ny  # + = lower half
    hw = np.array([half_width(k / n_s) for k in range(n_s + 1)], np.float32)[i]
    # taper to a sharp tip in the final 8%
    tipcut = np.clip((1.0 - ss) / 0.10, 0.0, 1.0)
    hw = hw * (0.14 + 0.86 * tipcut)
    inside = (np.abs(lat) <= hw) & (hw > 0.8)
    # tears: triangular wedge cut from the lower edge toward the rib
    for ts in tear_s:
        near = np.abs(ss - ts) < 0.030
        depth = hw * np.clip(1.0 - np.abs(ss - ts) / 0.030, 0.0, 1.0) * 0.72
        inside &= ~(near & (lat > (hw - depth)) & (lat > 0.6))
    # tone map
    tone = np.full(X.shape, body, np.int16)
    tone = np.where(lat > hw * 0.18, body - 1, tone)             # shaded lower lamina
    tone = np.where(lat > hw * 0.66, body - 2, tone)             # deep edge band
    tone = np.where(lat < -hw * 0.15, body + 1 - 1, tone)       # upper lamina slightly lit
    tone = np.where(lat < -hw * 0.55, body + 1, tone)            # upper edge crest
    rib = np.abs(lat) <= np.maximum(0.9, hw * 0.12)
    tone = np.where(rib, body + 1, tone)                         # pale midrib
    # side veins: diagonal fine lines on both halves every ~14%
    for vs in (0.30, 0.46, 0.62, 0.78):
        d = np.abs(ss - vs - np.abs(lat) / max(1.0, width) * 0.10)
        tone = np.where((d < 0.012) & ~rib & (np.abs(lat) > hw * 0.22), tone - 1, tone)
    tone = np.clip(tone, 0, 4)
    cols = np.array(tones, np.uint8)[tone]
    sub = cv.rgb[ya:yb, xa:xb]
    sub[inside] = cols[inside]
    cv.op[ya:yb, xa:xb] |= inside
    # occlusion seam where the leaf overlaps what is behind
    m = np.zeros((cv.H, cv.W), bool)
    m[ya:yb, xa:xb] = inside
    cv.occlude(m, depth=2, steps=1)


def banana(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, k: float = 1.0, leaves: int | None = None,
           fan: bool = False, trunk_h: float = 0.34, leaf_len: float = 0.60, shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.96))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 20), bottom=9, top_extra=12, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    top_y = base - trunk_h * H
    # pseudo-stem: pale green sheath with rings
    base_flare(cv, cx, base, max(2.2, 0.072 * w), max(3.0, 0.055 * H), ramp, rng, lobes=1, thick=0.9)
    stem = [(cx, base + 0.3, 0.064 * w), (cx - 1.0, base - 0.10 * H, 0.054 * w), (cx + 1.0, base - 0.22 * H, 0.049 * w), (cx + 0.5, top_y, 0.052 * w)]
    cv.paint_tube(stem, ramp, steps=10, plates=0, cracks=0, ridge=False, ring_period=4.6, rng=rng, tone_floor=1, tone_cap=3)
    n = leaves if leaves is not None else 5
    # 3/4 top-down radial crown: upright back leaves first, then side leaves, then front leaves
    # sweeping down toward the viewer over the pseudo-stem
    specs = []
    for i in range(n):
        f = (i / max(1, n - 1)) * 2.0 - 1.0
        ang = -math.pi / 2 + f * 1.98 + rng.uniform(-0.06, 0.06)
        af = abs(f)
        frontness = math.sin(ang)  # -1 = away/up, +1 = toward viewer/down
        length = leaf_len * w * (1.0 - 0.30 * max(0.0, af - 0.35) / 0.65) * rng.uniform(0.92, 1.08)
        width = 0.118 * w * rng.uniform(0.88, 1.06)
        specs.append((0 if af < 0.40 else 1, af, ang, length, width, frontness))
    specs.sort(key=lambda s_: (s_[0], s_[1]))
    for _, af, ang, length, width, frontness in specs:
        back = af < 0.40
        _paddle_leaf(cv, rng, cx + 0.006 * w, top_y + 2.5, ang, length * (0.92 if back else 0.82), width, ramp, 1 if back else 2,
                     droop=0.24 + 0.32 * max(0.0, frontness), tears=rng.choice((1, 2, 2)))
    # central rolled bud spike
    cv.paint_tube([(cx, top_y + 3.0, 2.4), (cx + 1.5, top_y - 0.07 * H, 1.6), (cx, top_y - 0.12 * H, 0.7)], ramp, steps=8, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=2, tone_cap=4)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# JOSHUA TREE: shaggy yucca trunks with spiky leaf rosettes at the arm tips
# ---------------------------------------------------------------------------
def _rosette(cv: Canvas, rng: random.Random, x: float, y: float, r: float, ramp: FoliageRamp, *, n: int = 18, body: int = 2, droop: float = 0.35) -> None:
    tones = ramp.tones
    # back half (darker, upward/back leaves) then front half (lit)
    angs = []
    for i in range(n):
        a = -math.pi * 1.08 + (i / max(1, n - 1)) * math.pi * 1.16 + rng.uniform(-0.05, 0.05)  # upper fan
        angs.append((a, 1 if i % 2 else 0))
    for a, back in angs:
        ln = r * rng.uniform(0.86, 1.12)
        ex, ey = x + math.cos(a) * ln, y + math.sin(a) * ln * 0.94 + droop * ln * 0.35
        col = tones[max(0, body - 1)] if a > -0.9 else tones[body]
        _stamp_blade(cv, x, y + 1.0, ex, ey, 2.1, 0.55, col)
    for i in range(n // 2 + 2):
        a = -math.pi * 0.2 - (i / max(1, n // 2 + 1)) * math.pi * 0.95 + rng.uniform(-0.12, 0.12)
        ln = r * rng.uniform(0.80, 1.05)
        ex, ey = x + math.cos(a) * ln, y + math.sin(a) * ln * 0.92 + droop * ln * 0.3
        _stamp_blade(cv, x + 0.5, y + 1.5, ex, ey, 2.3, 0.6, tones[min(4, body + 1)] if i % 2 else tones[body + 0])
        _stamp_blade(cv, x + 0.2, y + 0.6, ex - 0.6, ey - 0.8, 0.9, 0.4, tones[min(4, body + 2)])
    # heart
    d = (cv.X - x) ** 2 + (cv.Y - y) ** 2 <= (r * 0.20) ** 2
    cv.write(d, tones[max(0, body - 1)])


def joshua(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *, arms: int = 2, k: float = 1.0,
           height: float = 0.90, arm_span: float = 0.36, bloom: bool = False, shadow_ry: float | None = None) -> tuple:
    h = int(round(h * 0.95))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 18), bottom=9, top_extra=12, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    fork_y = base - height * H * 0.40
    top_lim = base - 0.955 * H
    # big flared base + thick shaggy trunk
    foot = 0.080 * w
    base_flare(cv, cx, base, foot, 0.075 * H, bark, rng, lobes=2, thick=0.9)
    tp = [(cx, base + 0.4, foot), (cx - 0.004 * w, base - 0.030 * H, 0.078 * w), (cx - 0.008 * w, base - 0.07 * H, 0.066 * w),
          (cx + 0.010 * w, base - 0.15 * H, 0.058 * w),
          (cx - 0.006 * w, base - 0.27 * H, 0.053 * w), (cx + 0.004 * w, fork_y + 0.055 * H, 0.050 * w), (cx + 0.002 * w, fork_y, 0.048 * w)]
    cv.paint_tube(tp, bark, steps=12, plates=16, cracks=2, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=2, thick=0.9)

    tips: list[tuple[float, float, float]] = []

    def arm(x0: float, y0: float, side: int, reach: float, rise: float, r0: float, sub: bool = False) -> None:
        reach = max(0.05 * w, min(reach, (0.455 * w - abs(x0 - cx))))
        rise = max(0.06 * H, min(rise, y0 - (base - 0.90 * H)))
        ex, ey = x0 + side * reach, y0 - rise
        pts = [(x0 + side * 0.2, y0 + 2.0, r0), (x0 + side * reach * 0.34, y0 - rise * 0.24, r0 * 0.92),
               (x0 + side * reach * 0.72, y0 - rise * 0.62, r0 * 0.84), (x0 + side * reach * 0.95, y0 - rise * 0.92, r0 * 0.74),
               (ex, ey, r0 * 0.68)]
        cv.paint_tube(pts, bark, steps=10, plates=4, cracks=0, ridge=True, rng=rng)
        tips.append((ex, ey, r0 * 2.55))
        if sub:
            sx0, sy0 = x0 + side * reach * 0.56, y0 - rise * 0.44
            sreach = max(0.05 * w, min(0.30 * w, 0.42 * w - abs(sx0 - cx)))
            arm(sx0, sy0, side, sreach, max(0.05 * H, min(0.26 * H, sy0 - top_lim)), r0 * 0.74, sub=False)

    # main arms: (side, reach, rise, radius)
    main = [(-1, arm_span * 0.94 * w, height * H * 0.46, 0.047 * w),
            (1, arm_span * 1.00 * w, height * H * 0.52, 0.049 * w)]
    if arms >= 3:
        main.append((-1, arm_span * 0.44 * w, height * H * 0.64, 0.042 * w))
    if arms >= 4:
        main.append((1, arm_span * 0.42 * w, height * H * 0.60, 0.041 * w))
    xf, yf = cx + 0.002 * w, fork_y
    for i, (side, reach, rise, r0) in enumerate(main[: max(1, arms)]):
        arm(xf, yf, side, reach, rise, r0, sub=arms >= 2 and i < 2)
    # crown sprout on the trunk top
    cv.paint_tube([(xf, yf + 2.0, 0.042 * w), (xf + 1.5, yf - 0.06 * H, 0.034 * w), (xf - 0.3, yf - 0.115 * H, 0.028 * w)],
                  bark, steps=8, plates=2, cracks=0, ridge=False, rng=rng)
    tips.append((xf - 0.3, yf - 0.115 * H, 0.062 * w))

    # shaggy hanging dry leaves along the trunk and the underside of the arms
    tones = ramp.tones

    def trunk_at(yy: float) -> tuple[float, float]:
        for ii in range(len(tp) - 1):
            if tp[ii + 1][1] <= yy <= tp[ii][1]:
                f = (tp[ii][1] - yy) / max(1e-6, tp[ii][1] - tp[ii + 1][1])
                return tp[ii][0] + (tp[ii + 1][0] - tp[ii][0]) * f, tp[ii][2] + (tp[ii + 1][2] - tp[ii][2]) * f
        return tp[-1][0], tp[-1][2]

    n_shag = int(22 + 14 * min(1.3, k2 + 0.25))
    for _ in range(n_shag):
        yy = rng.uniform(fork_y + 2.0, base - 0.055 * H)
        xw, rw = trunk_at(yy)
        side = rng.choice((-1, 1))
        px = xw + side * rng.uniform(0.30, 1.00) * rw
        py = yy
        ix, iy = int(round(px)), int(round(py))
        if not (0 <= ix < cv.W and 0 <= iy < cv.H and cv.op[iy, ix]):
            continue
        ln = rng.uniform(3.4, 6.2) * (0.72 + 0.30 * min(1.0, k2 + 0.2))
        _stamp_blade(cv, px, py, px + side * rng.uniform(0.4, 2.4), py + ln, 1.5, 0.5, tones[rng.choice((0, 1, 1, 2))])
        if rng.random() < 0.45:
            _stamp_blade(cv, px + side * 0.4, py, px + side * 0.9, py + ln * 0.55, 0.8, 0.5, tones[2])
    # hanging tufts under the outer arm tips (small rosettes)
    for (tx, ty, rr) in tips:
        r = max(8.0, min(0.135 * w, rr * 2.75))
        _rosette(cv, rng, tx, ty - 2.0, r, ramp, n=19 if r > 9 else 15, body=2, droop=0.42)
        _rosette(cv, rng, tx + rng.uniform(-2.2, 2.2), ty + 3.6, max(4.2, r * 0.62), ramp, n=10, body=1, droop=0.55)
    if bloom:
        for (tx, ty, rr) in tips[:2]:
            stamp_flower(cv, rng, tx - 2.0, ty + 2.0, 3.1, ACCENTS["stem_cream"], ACCENTS["yellow_petal"], petals=5, on_art=True)
    dress_base(cv, rng, cx, base, w, ramp, grass=ramp, n=4, height=4.8, half_w=0.20 * w, fallen=1, pebbles=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# DEAD SNAG: graceful tapering forks, roots, optional rime / moss
# ---------------------------------------------------------------------------
def _limb(cv: Canvas, rng: random.Random, bark: BarkRamp, x0: float, y0: float, ang: float, length: float, r0: float,
          depth: int, segs: list, xmin: float, xmax: float, ymin: float, *, up: float = -math.pi / 2,
          keep_vertical: float = 1.0) -> None:
    """Graceful curved branch: bends toward vertical, forks at the middle and the tip."""
    pts = [(x0, y0, r0)]
    x, y, a = x0, y0, ang
    n = 3
    seg = length / n
    for i in range(n):
        target = up + (a - up) * (0.60 * keep_vertical)
        a = a + (target - a) * 0.62 + rng.uniform(-0.09, 0.09)
        nx = x + math.cos(a) * seg
        ny = y + math.sin(a) * seg
        nx = min(xmax, max(xmin, nx))
        ny = max(ymin, min(cv.base_y - 2.0, ny))
        rr = r0 * (1.0 - 0.15 * (i + 1))
        pts.append((nx, ny, max(0.72, rr)))
        segs.append((x, y, nx, ny, rr))
        x, y = nx, ny
    cv.paint_tube(pts, bark, steps=8, plates=1 if r0 > 2.5 else 0, cracks=0, ridge=False, rng=rng, tone_floor=0, tone_cap=4)
    r_end = pts[-1][2]
    if depth > 0:
        side = rng.choice((-1, 1))
        _limb(cv, rng, bark, x, y, a + side * rng.uniform(0.46, 0.86), length * 0.60, max(0.9, r_end * 0.95), depth - 1,
              segs, xmin, xmax, ymin, up=up)
        if rng.random() < 0.80:
            mx, my, mr = pts[1]
            _limb(cv, rng, bark, mx, my, a - side * rng.uniform(0.58, 0.98), length * 0.50, max(0.82, r0 * 0.55), depth - 1,
                  segs, xmin, xmax, ymin, up=up)


def dead_tree(rng: random.Random, w: int, h: int, bark: BarkRamp, *, style: str = "snag", snow: FoliageRamp | None = None,
              moss: FoliageRamp | None = None, k: float = 1.0, lean: float = 0.0, branches: int = 4, top_frac: float = 0.92,
              trunk_r: float = 5.6, width_use: float = 0.40, shadow_ry: float | None = None,
              grass: FoliageRamp | None = None, bare_ground: bool = False) -> tuple:
    h = int(round(h * 0.96))
    cv = Canvas(w, h, 0, margin=_hero_margin(w, h, 18), bottom=9, top_extra=10, rng=rng)
    cx, base = cv.cx, cv.base_y
    H = float(h - 6)
    k2 = k * (w / 100.0)
    if shadow_ry is not None:
        cv.shadow_ry = shadow_ry
    xmin, xmax = cx - width_use * w, cx + width_use * w
    ymin = base - 0.962 * H
    drift = style == "driftwood"
    # big flared base + trunk (no finger roots)
    r_b = 0.082 * w * (0.85 if drift else 1.0)
    r_t = 0.036 * w
    foot = r_b * 1.06
    base_flare(cv, cx, base, foot, (0.075 if not drift else 0.050) * H, bark, rng, lobes=2 if not drift else 1, thick=0.9)
    tp = [(cx, base + 0.4, foot), (cx - 0.006 * w + lean * 0.5, base - 0.028 * H, foot * 0.92), (cx - 0.020 * w + lean * 2.0, base - 0.09 * H, r_b * 0.86),
          (cx + 0.022 * w + lean * 4.0, base - 0.21 * H, r_b * 0.72), (cx - 0.018 * w + lean * 7.0, base - 0.34 * H, r_b * 0.60),
          (cx + 0.020 * w + lean * 10.0, base - 0.46 * H, r_b * 0.50), (cx + 0.002 * w + lean * 12.0, base - 0.555 * H, r_t * 1.12)]
    cv.paint_tube(tp, bark, steps=12, plates=13 if not drift else 7, cracks=2 if not drift else 1, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=1 if drift else 2, thick=0.85)
    segs: list = []
    xt, yt, rt = tp[-1]

    def trunk_at(yy: float) -> tuple[float, float]:
        for ii in range(len(tp) - 1):
            if tp[ii + 1][1] <= yy <= tp[ii][1]:
                f = (tp[ii][1] - yy) / max(1e-6, tp[ii][1] - tp[ii + 1][1])
                return tp[ii][0] + (tp[ii + 1][0] - tp[ii][0]) * f, tp[ii][2] + (tp[ii + 1][2] - tp[ii][2]) * f
        return tp[-1][0], tp[-1][2]

    # side limbs: (height fraction, side, angle offset from horizontal-ish, length fraction of w, radius factor)
    limb_specs = [
        (0.34, -1, 2.30, 0.36, 0.48), (0.42, 1, 0.80, 0.36, 0.46),
        (0.25, 1, 1.02, 0.30, 0.40), (0.49, -1, 2.05, 0.28, 0.40),
    ][: max(2, branches)]
    if drift:
        limb_specs = [(0.42, -1, 2.45, 0.34, 0.46), (0.48, 1, 0.72, 0.34, 0.44)]
    for (hf, side, aoff, lf, rf) in limb_specs:
        y = base - hf * H
        x, r = trunk_at(y)
        ang = -math.pi / 2 + side * aoff
        _limb(cv, rng, bark, x + side * r * 0.25, y, ang, lf * w, max(1.6, r * rf * 2.0), 2, segs, xmin, xmax, ymin)
    # top fork
    top_limbs = [(xt, yt + 1.0, -math.pi / 2 - 0.72, 0.27 * w, rt * 1.05, 2),
                 (xt, yt + 1.0, -math.pi / 2 + 0.70, 0.29 * w, rt * 1.05, 2),
                 (xt - 0.6, yt + 2.0, -math.pi / 2 + 0.05 + rng.uniform(-0.15, 0.15), 0.22 * w, rt * 0.9, 2)]
    if drift:
        top_limbs = top_limbs[:2]
    for (lx, ly, la, ll, lr, ld) in top_limbs:
        # keep the top fork inside the art box: shorten if it would poke above ymin
        _limb(cv, rng, bark, lx, ly, la, min(ll, (ly - ymin - 3.0) / max(0.2, abs(math.sin(la))) * 0.62), lr, ld, segs, xmin, xmax, ymin)
    # a broken stub for character
    if style == "snag":
        yy = base - 0.30 * H
        xx, rr = trunk_at(yy)
        side = rng.choice((-1, 1))
        _stamp_blade(cv, xx + side * rr * 0.4, yy, xx + side * (rr * 0.4 + 6.0), yy - 2.5, max(1.8, rr * 0.46), 1.5, bark.mid)
    # snow / rime pads resting on near-horizontal branch tops
    if snow is not None and segs:
        horiz = [(x0, y0, x1, y1, r) for (x0, y0, x1, y1, r) in segs if abs(y1 - y0) < abs(x1 - x0) * 1.1 and r > 1.0]
        for i, (x0, y0, x1, y1, r) in enumerate(horiz):
            if i % 2 == 0 or rng.random() < 0.45:
                cv.paint_cloud(0.5 * (x0 + x1) + 0.5, 0.5 * (y0 + y1) - r * 0.7 - 0.4, max(2.0, abs(x1 - x0) * 0.28 + 1.2),
                               max(1.5, r * 0.62 + 0.7), snow, body=3, style="clump", rng=rng, occl=1, occl_steps=1, arcs=0, tips=0, bubbles=2)
        cv.paint_cloud(xt, yt - 1.0, 3.8 * max(1.0, k2 + 0.2), 2.4, snow, body=3, style="clump", rng=rng, occl=1, occl_steps=1, arcs=0, tips=0, bubbles=2)
    if moss is not None:
        moss_patch(cv, rng, cx - 0.05 * w, base - 0.035 * H, 0.07 * w, max(2.4, 0.022 * H), moss, body=2)
        moss_patch(cv, rng, cx + 0.07 * w, base - 0.055 * H, 0.05 * w, max(2.0, 0.02 * H), moss, body=1)
        if segs:
            sx0, sy0, sx1, sy1, rr = segs[0]
            moss_patch(cv, rng, 0.5 * (sx0 + sx1), 0.5 * (sy0 + sy1) - 1.5, max(2.4, abs(sx1 - sx0) * 0.3 + 2.0), 2.2, moss, body=2)
    if not bare_ground:
        dress_base(cv, rng, cx, base, w, moss or grass or FoliageRamp(deep=bark.deep, shadow=bark.shadow, mid=bark.mid, light=bark.light, hi=bark.hi),
                   n=4, height=4.8, half_w=0.22 * w, tones=1)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# MANGROVE: arching stilt roots, compact crown, dangling aerial roots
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
    trunk_h = 0.34
    forked_y = base - trunk_h * H
    ccx = cx + 0.02 * w
    ccy = top_y + 0.31 * H
    crx = 0.475 * w
    cry = 0.28 * H

    def P(fx: float, fy: float):
        return ccx + fx * crx, ccy + fy * cry

    # back fillers & lobes
    layout = _transform_layout("beech")
    spots = []
    for part, body_d in (("back", 0), ("lobes", 0)):
        for (fx, fy, rxf, ryf, body) in layout[part]:
            x, y = P(fx + rng.uniform(-0.03, 0.03), fy * 0.86 + rng.uniform(-0.03, 0.03))
            rx = rxf * crx * rng.uniform(0.95, 1.05)
            ry = ryf * cry * rng.uniform(0.95, 1.05)
            cv.paint_cloud(x, y, rx, ry, ramp, body=body + body_d, style="round", rng=rng, occl=2, occl_steps=2, arcs=3, tips=2)
            spots.append((x, y, rx, ry, body))

    # big squat knobby base (no stilt/finger roots)
    foot = 0.104 * w
    base_flare(cv, cx, base, foot, 0.085 * H, bark, rng, lobes=2, thick=1.0)
    # trunk: short, leaning, slightly forking
    tpts = [(cx, base + 0.4, foot), (cx, base - 0.035 * H, foot * 0.86), (cx - 1.0, base - 0.14 * H, 5.4 * k2),
            (cx + 0.8, base - 0.25 * H, 4.8 * k2), (cx + 0.2, forked_y, 4.0 * k2)]
    cv.paint_tube(tpts, bark, steps=10, plates=8, cracks=1, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=2, thick=0.85)
    xt, yt, rt = tpts[-1]
    for side, dx, dy in ((-1, 0.16 * w, 0.10 * H), (1, 0.17 * w, 0.10 * H), (0, 0.02 * w, 0.14 * H)):
        pts = [(xt + side * 0.3, yt + 1.5, rt * 0.9), (xt + side * dx * 0.55, yt - dy * 0.45, rt * 0.7), (xt + side * dx, yt - dy, 1.5)]
        cv.paint_tube(pts, bark, steps=9, plates=2, cracks=0, ridge=False, rng=rng)

    # front skirt tufts
    for (fx, fy, rxf, ryf, body) in layout["skirt"]:
        x, y = P(fx + rng.uniform(-0.03, 0.03), fy * 0.9 + 0.06 + rng.uniform(-0.03, 0.03))
        rx = rxf * crx * 0.94
        ry = ryf * cry * 0.94
        cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="round", rng=rng, occl=2, occl_steps=2, arcs=3, tips=2)
        spots.append((x, y, rx, ry, body))
    for (fx, fy, rxf, ryf, body) in layout["brows"]:
        x, y = P(fx + rng.uniform(-0.02, 0.02), fy * 0.92 + rng.uniform(-0.02, 0.02))
        cv.paint_cloud(x, y, rxf * crx, std_ry := ryf * cry, ramp, body=body, style="clump", rng=rng, occl=1, occl_steps=2, arcs=2, tips=1)
        spots.append((x, y, rxf * crx, std_ry, body))
    leaf_detail_pass(cv, rng, spots, ramp, px_per_item=58.0, min_dist=5.2, size=3.9, rim_px=62.0, rim_len=4.3, rim_min_dist=3.0, puff_min_r=2.8, puff_max_r=4.5)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# KAPOK / FIG: rainforest giants with buttress roots, high canopy, lianas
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
    crx = 0.485 * w
    cry = 0.285 * H
    ccy = top_y + cry + 4
    ccx = cx + 0.2
    layout = _transform_layout("kapok" if style == "kapok" else "beech")

    def P(fx: float, fy: float):
        return ccx + fx * crx, ccy + fy * cry

    spots = []
    # back & lobes
    for part in ("back", "lobes"):
        for (fx, fy, rxf, ryf, body) in layout[part]:
            x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
            rx = rxf * crx * rng.uniform(0.95, 1.05)
            ry = ryf * cry * rng.uniform(0.95, 1.05)
            cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="round", rng=rng, occl=2, occl_steps=1 if part == "back" else 2,
                           arcs=2 if part == "back" else 4, tips=2)
            spots.append((x, y, rx, ry, body))

    # trunk: tall, straight-ish with a flare; fig gets a fluted multi-stem feel
    top_f = 0.60
    foot = 0.100 * w * (0.92 + 0.14 * buttress)
    base_flare(cv, cx, base, foot, 0.105 * H, bark, rng, lobes=2, thick=1.0)
    if style == "fig":
        for side, dx in ((-1, 0.035 * w), (1, 0.04 * w)):
            tpts = [(cx + side * 0.026 * w, base + 0.4, foot * 0.70), (cx + side * 0.030 * w, base - 0.03 * H, foot * 0.62), (cx + dx * 0.4, base - 0.16 * H, 5.2 * k2), (cx + dx * 0.8, base - 0.34 * H, 4.6 * k2),
                    (cx + dx * 0.45, base - 0.50 * H, 3.6 * k2), (cx + dx * 0.1, base - top_f * H, 2.4 * k2)]
            cv.paint_tube(tpts, bark, steps=12, plates=10, cracks=1, ridge=True, rng=rng)
        tpts = [(cx, base + 0.4, foot * 0.92), (cx, base - 0.03 * H, foot * 0.80), (cx, base - 0.14 * H, 6.0 * k2), (cx - 0.6, base - 0.30 * H, 5.2 * k2),
                (cx + 0.8, base - 0.46 * H, 4.4 * k2), (cx, base - top_f * H, 3.4 * k2)]
        cv.paint_tube(tpts, bark, steps=12, plates=14, cracks=2, ridge=True, rng=rng)
    else:
        tpts = [(cx, base + 0.4, foot), (cx - 0.3, base - 0.030 * H, foot * 0.88), (cx - 0.8, base - 0.075 * H, 8.0 * k2),
                (cx - 1.8, base - 0.17 * H, 6.6 * k2),
                (cx + 0.2, base - 0.30 * H, 5.8 * k2), (cx + 1.4, base - 0.43 * H, 5.0 * k2), (cx + 0.5, base - 0.54 * H, 4.2 * k2),
                (cx - 0.2, base - top_f * H, 3.4 * k2)]
        cv.paint_tube(tpts, bark, steps=12, plates=22, cracks=2, ridge=True, rng=rng)
    toe_nubs(cv, cx, base, foot, bark, rng, count=2, thick=0.85)
    xt, yt, rt = tpts[-1]
    # big limbs fanning high into the crown
    for side, dx, dy in ((-1, 0.19 * w, 0.12 * H), (1, 0.20 * w, 0.13 * H), (0, 0.01 * w, 0.17 * H), (-0.5, -0.07 * w, 0.15 * H)):
        pts = [(xt + side * 0.5, yt + 2.0, rt * 0.95), (xt + side * dx * 0.5, yt - dy * 0.45, rt * 0.78), (xt + side * dx * 0.95, yt - dy * 0.95, 1.6)]
        cv.paint_tube(pts, bark, steps=10, plates=3, cracks=0, ridge=False, rng=rng)

    # lianas / aerial roots hanging from the canopy underside
    for i in range(vines):
        vx = cx + rng.uniform(-0.36, 0.36) * w
        vy0 = base - H * rng.uniform(0.56, 0.68)
        ln = H * rng.uniform(0.16, 0.34)
        ph = rng.uniform(0, TAU)
        npt = 5
        pts = [(vx + math.sin(ph + t * 2.4) * (1.5 + 0.8 * t), vy0 + ln * t, 1.6 - 0.5 * t) for t in (0.0, 0.25, 0.5, 0.75, 1.0)]
        cv.paint_tube(pts, bark, steps=8, plates=0, cracks=0, ridge=False, rng=rng, tone_floor=0, tone_cap=3)

    # front skirt & brows
    for part in ("skirt", "brows"):
        for (fx, fy, rxf, ryf, body) in layout[part]:
            x, y = P(fx + rng.uniform(-0.03, 0.03), fy + rng.uniform(-0.03, 0.03))
            rx = rxf * crx * rng.uniform(0.94, 1.06)
            ry = ryf * cry * rng.uniform(0.94, 1.06)
            cv.paint_cloud(x, y, rx, ry, ramp, body=body, style="clump" if body >= 4 else "round", rng=rng, occl=1 if body >= 4 else 2,
                           occl_steps=2, arcs=2 if body >= 4 else 3, tips=2)
            spots.append((x, y, rx, ry, body))
    leaf_detail_pass(cv, rng, spots, ramp, px_per_item=62.0, min_dist=5.4, size=4.1, rim_px=68.0, rim_len=4.5, rim_min_dist=3.1, puff_min_r=2.9, puff_max_r=4.6)
    if moss is not None:
        moss_patch(cv, rng, cx - 0.07 * w, base - 0.03 * H, 0.08 * w, max(3.0, 0.024 * H), moss, body=2)
        moss_patch(cv, rng, cx + 0.07 * w, base - 0.06 * H, 0.06 * w, max(2.6, 0.022 * H), moss, body=2)
        moss_patch(cv, rng, cx + rng.uniform(-2, 2), base - 0.16 * H, 0.045 * w, max(2.4, 0.03 * H), moss, body=1)
        # hanging moss on a couple of spots
        for _ in range(2):
            fx, fy, rxf, ryf, body = rng.choice(spots[:4])
            x, y = P(fx, fy + ryf * 0.5)
            cv.paint_cloud(x, y + 2.0, rxf * crx * 0.3, 3.0, moss, body=1, style="clump", rng=rng, occl=1, occl_steps=1, arcs=1, tips=1)
    dress_base(cv, rng, cx, base, w, ramp, grass=moss or ramp, n=5, height=5.8, half_w=0.27 * w, fallen=3, pebbles=2)
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# generic leaf sprays at a tree foot (ground-cover tufts, optional)
# ---------------------------------------------------------------------------
def foot_tuft(cv: Canvas, rng: random.Random, x: float, y: float, r: float, ramp: FoliageRamp, body: int = 2) -> None:
    cv.paint_cloud(x, y, r, r * 0.62, ramp, body=body, style="clump", rng=rng, occl=1, occl_steps=1, arcs=1, tips=1, bubbles=2)
