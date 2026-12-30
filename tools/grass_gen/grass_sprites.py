"""G1 curated grass sprites: six archetypes per biome.

Every sprite is drawn from a small hand-composed blade recipe (not a random scatter):
  * back blades darker, taller, slightly behind
  * mid blades carry the main lit faces
  * short front blades overlap the base pad to seat the clump on the ground
  * outer blades splay low to make an asymmetric skirt
  * seeds / clover / tiny blooms add species character without confetti

Canvases are sized to the archetype rather than a uniform box so no sprite carries
large empty margins. The blade recipes are in pixels relative to the clump centre.
"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass

import numpy as np
from PIL import Image

from grass_engine import (
    Canvas,
    SpriteInfo,
    draw_blade,
    draw_clover_leaf,
    draw_flower_stem,
    draw_grain,
    draw_pad,
    draw_seed_stalk,
    draw_tiny_flower,
    tone,
)
from grass_palettes import ARCHETYPES, INK, GrassPalette, GrassRamp, RGB


@dataclass(frozen=True)
class BladeSpec:
    x: float          # base x offset from clump centre (px)
    height: float     # blade height (px)
    lean: float       # tip displacement (px)
    curve: float      # extra quadratic sweep (px)
    half_w: float     # mid half-width (px)
    tone: int         # base ramp index (0..4)


# Design boxes (w, h) and blade recipes per archetype. `art_h` is the usable art
# height inside the box; the box adds a little headroom and the shadow rows below.
ARCH: dict[str, dict] = {
    "short": {
        "box": (22, 19),
        "art_h": 13,
        "pad_half": 3.9,
        "blades": [
            BladeSpec(-1.9, 10.2, -2.7, -1.0, 1.10, 1),
            BladeSpec(1.8, 9.4, 2.6, 1.0, 1.05, 1),
            BladeSpec(-0.9, 12.7, -1.0, -0.8, 1.25, 2),
            BladeSpec(0.7, 11.4, 1.8, 1.0, 1.20, 3),
            BladeSpec(-2.4, 6.7, -3.4, -0.6, 1.05, 2),
            BladeSpec(2.4, 6.2, 3.2, 0.7, 1.05, 2),
        ],
    },
    "lush": {
        "box": (28, 25),
        "art_h": 19,
        "pad_half": 4.7,
        "blades": [
            BladeSpec(-2.4, 14.8, -3.5, -1.2, 1.15, 1),
            BladeSpec(2.2, 13.8, 3.2, 1.1, 1.10, 1),
            BladeSpec(-1.4, 18.0, -1.6, -1.0, 1.30, 2),
            BladeSpec(1.2, 17.0, 1.9, 1.0, 1.30, 2),
            BladeSpec(0.0, 15.2, 0.8, 0.8, 1.25, 3),
            BladeSpec(-3.2, 9.8, -4.4, -1.0, 1.10, 2),
            BladeSpec(3.4, 9.2, 4.2, 1.0, 1.10, 2),
        ],
    },
    "tall": {
        "box": (28, 31),
        "art_h": 26,
        "pad_half": 4.5,
        "blades": [
            BladeSpec(-2.0, 21.2, -3.8, -1.4, 1.15, 1),
            BladeSpec(2.2, 19.8, 3.4, 1.3, 1.10, 1),
            BladeSpec(-1.0, 24.6, -1.6, -1.0, 1.30, 2),
            BladeSpec(0.8, 23.6, 2.2, 1.0, 1.25, 2),
            BladeSpec(-0.4, 21.4, 0.6, 0.8, 1.25, 3),
            BladeSpec(-3.0, 13.8, -4.6, -1.2, 1.05, 2),
            BladeSpec(3.0, 12.2, 4.2, 1.1, 1.05, 2),
        ],
    },
    "seed": {
        "box": (28, 31),
        "art_h": 26,
        "pad_half": 4.7,
        "blades": [
            BladeSpec(-2.6, 15.2, -3.7, -1.2, 1.10, 1),
            BladeSpec(2.4, 14.2, 3.3, 1.1, 1.05, 1),
            BladeSpec(-1.2, 19.2, -1.8, -0.9, 1.25, 2),
            BladeSpec(1.0, 18.2, 2.0, 0.9, 1.25, 2),
            BladeSpec(0.0, 15.6, 0.8, 0.8, 1.20, 3),
            BladeSpec(-3.0, 9.6, -4.3, -1.0, 1.05, 2),
            BladeSpec(3.0, 8.8, 4.1, 1.0, 1.00, 2),
        ],
        "stalks": [
            (-3.6, 22.8, -2.4, -1.2, 2, -1, 2),
            (2.4, 24.8, 2.8, 1.2, 2, 1, 3),
            (0.0, 19.8, 0.6, 0.7, 1, 1, 2),
        ],
    },
    "clover": {
        "box": (28, 17),
        "art_h": 12,
        "pad_half": 6.6,
        "blades": [
            BladeSpec(-8.4, 5.4, -3.0, -0.8, 1.00, 2),
            BladeSpec(8.2, 5.0, 3.0, 0.8, 1.00, 2),
            BladeSpec(-4.8, 6.5, -2.0, -0.6, 1.05, 2),
            BladeSpec(4.2, 6.0, 1.8, 0.6, 1.05, 2),
        ],
        "clovers": [
            (-5.5, 7.0, 1.05, 2),
            (-0.5, 8.4, 1.12, 2),
            (4.8, 7.4, 1.05, 2),
            (8.2, 4.6, 0.95, 2),
            (-8.4, 4.2, 0.95, 2),
            (2.0, 4.6, 0.85, 3),
        ],
        "flowers": [
            (-2.8, 10.4, "white", 1),
            (6.2, 9.8, "accent", 1),
            (-7.6, 9.0, "white", 0),
        ],
    },
    "wide": {
        "box": (34, 24),
        "art_h": 18,
        "pad_half": 6.0,
        "blades": [
            BladeSpec(-5.2, 12.4, -5.6, -1.8, 1.10, 1),
            BladeSpec(5.0, 11.6, 5.2, 1.7, 1.05, 1),
            BladeSpec(-3.0, 16.0, -3.0, -1.2, 1.25, 2),
            BladeSpec(2.8, 15.4, 3.0, 1.2, 1.25, 2),
            BladeSpec(-1.2, 14.8, -1.0, -0.8, 1.25, 3),
            BladeSpec(1.0, 13.6, 1.8, 0.9, 1.20, 3),
            BladeSpec(-7.2, 8.6, -4.6, -1.4, 1.05, 2),
            BladeSpec(7.0, 8.2, 4.4, 1.3, 1.05, 2),
        ],
    },
}


def variant_seed(biome: str, archetype: str) -> int:
    s = 17
    for ch in biome + ":" + archetype:
        s = (s * 131 + ord(ch)) & 0x7FFFFFFF
    return s


def build_tuft(pal: GrassPalette, archetype: str, biome_key: str) -> tuple[Image.Image, SpriteInfo]:
    spec = ARCH[archetype]
    bw, bh = spec["box"]
    rng = random.Random(variant_seed(biome_key, archetype))
    cv = Canvas(bw, bh, margin=10, bottom=5, top_extra=4)
    cx = cv.cx
    base = float(cv.base_y)
    art_h = float(spec["art_h"])
    ramp = pal.ramp

    # subtle per-biome silhouette jitter (keeps the hand-composed recipe intact)
    def jitter(v: float, amt: float) -> float:
        return v + rng.uniform(-amt, amt)

    draw_pad(cv, cx, cv.base_y, spec["pad_half"] + rng.uniform(-0.4, 0.4), ramp, rng)

    # clover floor first so grass blades can overlap its edges
    for (x, y, sc, bt) in spec.get("clovers", []):
        draw_clover_leaf(
            cv,
            cx + jitter(x, 0.5),
            base - y + rng.uniform(-0.3, 0.3),
            ramp,
            scale=sc,
            base_tone=bt,
            stems=True,
            stem_tone=1,
        )

    # tall seed stalks sit behind the grass fan
    for (x, h, lean, curve, grains, gdir, _) in spec.get("stalks", []):
        draw_seed_stalk(
            cv,
            cx + x + rng.uniform(-0.3, 0.3),
            base,
            h * rng.uniform(0.96, 1.04),
            lean + rng.uniform(-0.3, 0.3),
            curve,
            ramp,
            pal,
            grains=grains,
            grain_dir=gdir,
        )

    # blades, in recipe order (back -> front); hover seed stalks above the fan
    top_lim = art_h - 1.0
    for b in spec["blades"]:
        h = min(b.height * rng.uniform(0.95, 1.05), top_lim)
        # keep short/skirt blades from poking above their intended tier
        if b.tone <= 1 and h > top_lim:
            h = top_lim
        draw_blade(
            cv,
            cx + b.x + rng.uniform(-0.35, 0.35),
            base,
            h,
            b.lean + rng.uniform(-0.35, 0.35),
            b.curve * 1.9 + rng.uniform(-0.3, 0.3),
            b.half_w * 1.22 + rng.uniform(-0.06, 0.07),
            ramp,
            b.tone,
            tip_boost=2,
            base_shade=1,
        )

    # tiny flowers on their own short stems, in front of the clover floor
    for (x, y, petals, style) in spec.get("flowers", []):
        fx = int(round(cx + jitter(x, 0.5)))
        fy = int(round(base - y))
        draw_flower_stem(cv, fx, cv.base_y, fx + (1 if x > 0 else -1), fy + 1, ramp, 1)
        draw_tiny_flower(cv, fx + (1 if x > 0 else -1), fy, pal, ramp, petals=petals, style=style)

    # per-biome frost cap on alpine tips (only if provided)
    if pal.snow_tip is not None:
        _snow_dust(cv, pal.snow_tip, ramp, cx, base, art_h, spec)

    im, info = cv.finish(ink=INK, outline=True, shadow=True)
    return im, info


def _snow_dust(cv: Canvas, snow: RGB, ramp: GrassRamp, cx: float, base: float, art_h: float, spec: dict) -> None:
    """A few crisp snow caps on the highest tips of alpine grass (no soft blending)."""
    # top-most art pixels within the middle band
    ys, xs = np.nonzero(cv.op[: int(base) - 1, :])
    if len(ys) == 0:
        return
    top_y = int(ys.min())
    for x in range(cv.W):
        col = np.nonzero(cv.op[: int(base) - 1, x])[0]
        if len(col) == 0:
            continue
        y = int(col.min())
        # cap only tips near the top band, and only where the pixel is a light/hi grass tone
        if y <= top_y + 3 and abs(x - cx) <= spec["pad_half"] + 4:
            c = tuple(int(v) for v in cv.rgb[y, x])
            if c in (ramp.light, ramp.hi):
                cv.rgb[y, x] = snow
                if y + 1 < cv.base_y and tuple(int(v) for v in cv.rgb[y + 1, x]) in (ramp.mid, ramp.light):
                    cv.rgb[y + 1, x] = mix(snow, ramp.mid, 0.40)


def mix(a: RGB, b: RGB, t: float) -> RGB:
    t = max(0.0, min(1.0, t))
    return (
        int(round(a[0] + (b[0] - a[0]) * t)),
        int(round(a[1] + (b[1] - a[1]) * t)),
        int(round(a[2] + (b[2] - a[2]) * t)),
    )
