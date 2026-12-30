"""V9 handcrafted-quality visible-leaf hero tree generators.

Implements all 13 tree archetypes matching the exact V6/V8 spec signatures:
  broadleaf, conifer, pad_pine, wind_tree, willow, acacia, baobab,
  palm, banana, joshua, dead_tree, mangrove, rainforest_giant.

Every tree follows the V9 craft contract:
  * Strong macro volume hierarchy (clean sunlit faces, deep dark recesses between boughs).
  * Genuinely visible sculpted pixel-art leaves (rim blades, band-edge leaf lips, sparse
    deliberate overlapping leaf rosettes — ZERO confetti noise, ZERO blurry blobs).
  * Organic curved trunks & boughs emerging from a deep shadowed canopy cavity and tucking
    BEHIND/UNDER front foliage cushions (ZERO flat Y-fork stickers!).
  * Staggered, sweeping, downward-curving serrated conifer fronds (ZERO horizontal sausages!).
  * Single 1 px warm-umber outline around the finished silhouette only, 0/255 alpha art +
    soft contact shadow rows (RGB 12,18,28).
"""

from __future__ import annotations

import math
import random
import sys
from pathlib import Path
from typing import Sequence

import numpy as np
from PIL import Image

from palettes_v5 import ACCENTS, BARK, BarkRamp, FOLIAGE, FoliageRamp, INK, RGB
from v6_engine import Canvas, TAU, catmull, shift_mask
from v6_leaves import ground_skirt as _v6_ground_skirt, pebble as _v6_pebble
from v6_trees import (
    accent_ramp as _accent_ramp,
    stamp_berries as _stamp_berries,
    stamp_blossoms as _stamp_blossoms,
    stamp_flower as _stamp_flower,
    _stamp_fruit as _v6_stamp_fruit,
)
from v9_leaves import (
    banana_leaf_blade,
    conifer_tier_boughs,
    draw_trunk_with_roots,
    paint_crown_cavity,
    palm_frond,
    sculpted_bough,
    stamp_leaf,
    willow_curtain,
)

# World truth for tree-base ground details: the G1 grass ramps and tiny flower colours
# are what the biome floor actually uses in-game. Keeping tree litter/grass in those
# ramps makes every tree foot sit in its world palette instead of generic green.
_GRASS_GEN_DIR = Path(__file__).resolve().parents[1] / "grass_gen"
if str(_GRASS_GEN_DIR) not in sys.path:
    sys.path.insert(0, str(_GRASS_GEN_DIR))
from grass_palettes import PALETTES as _G1_PALETTES  # noqa: E402

_G1_BY_BIOME = {p.biome_key: p for p in _G1_PALETTES.values()}
BIOME_GROUND: dict[str, FoliageRamp] = {
    key: FoliageRamp(*p.ramp.tones) for key, p in _G1_BY_BIOME.items()
}
BIOME_FLOWER: dict[str, tuple[RGB, RGB, RGB]] = {
    key: (p.flower_petal, p.flower_center, p.accent_petal)
    for key, p in _G1_BY_BIOME.items()
}

_BIOME_FLOWERS_AUTO = {
    "EmeraldMeadow": 1,
    "AutumnWoodland": 1,
    "BorealTaiga": 0,
    "SnowyAlpine": 0,
    "GloamfenMarsh": 0,
    "SunlitSavanna": 1,
    "SunbakedDesert": 0,
    "Rainforest": 1,
    "HighlandRock": 1,
    "Coastal": 1,
}

_BIOME_LITTER_AUTO = {
    "EmeraldMeadow": 2,
    "AutumnWoodland": 4,
    "BorealTaiga": 2,
    "SnowyAlpine": 1,
    "GloamfenMarsh": 2,
    "SunlitSavanna": 2,
    "SunbakedDesert": 1,
    "Rainforest": 3,
    "HighlandRock": 1,
    "Coastal": 2,
}

_PEBBLE_TONES: dict[str, tuple[RGB, RGB, RGB]] = {
    "EmeraldMeadow": ((128, 128, 112), (168, 168, 144), (76, 82, 68)),
    "AutumnWoodland": ((132, 112, 84), (176, 158, 122), (82, 66, 48)),
    "BorealTaiga": ((110, 120, 116), (156, 166, 158), (66, 74, 72)),
    "SnowyAlpine": ((144, 158, 168), (214, 226, 232), (88, 102, 112)),
    "GloamfenMarsh": ((102, 112, 96), (142, 152, 128), (58, 66, 54)),
    "SunlitSavanna": ((158, 134, 94), (206, 184, 134), (102, 84, 54)),
    "SunbakedDesert": ((172, 146, 108), (218, 192, 150), (112, 92, 64)),
    "Rainforest": ((112, 120, 100), (152, 160, 132), (64, 72, 58)),
    "HighlandRock": ((136, 136, 130), (180, 180, 170), (82, 84, 82)),
    "Coastal": ((176, 166, 136), (220, 212, 184), (116, 108, 86)),
}


# ---------------------------------------------------------------------------
# Shared tiny helpers
# ---------------------------------------------------------------------------
def _leaf_shape(shape: str) -> str:
    return {
        "oak": "oak",
        "elm": "oak",
        "maple": "maple",
        "flame": "maple",
        "airy": "birch",
        "birch": "birch",
        "blossom": "blossom",
        "umbrella": "oak",
        "oval": "oak",
    }.get(shape, "oak")


def _put_px(cv: Canvas, x: int, y: int, color: RGB) -> None:
    if 0 <= x < cv.W and 0 <= y < cv.H:
        cv.rgb[y, x] = color
        cv.op[y, x] = True


def _stamp_ground_flower(cv: Canvas, x: float, top_y: float, base_y: float, rng: random.Random,
                         grass: FoliageRamp, petal: RGB, center: RGB) -> None:
    """Tiny world-palette wildflower on a 1 px stem, rooted at the tree foot."""
    xf = int(round(x))
    for yy in range(int(round(top_y)) + 1, int(round(base_y - 0.5)) + 1):
        _put_px(cv, xf, yy, grass.shadow)
    _stamp_flower(cv, rng, x, top_y, rng.uniform(2.60, 2.95), petal, center,
                  petals=5, rot=rng.uniform(0, TAU), on_art=False)


def _stamp_cattail_cluster(cv: Canvas, cx: float, base_y: float, spread: float,
                           rng: random.Random, grass: FoliageRamp, n: int = 1) -> None:
    cat = _accent_ramp(ACCENTS["cattail"])
    for _ in range(max(0, n)):
        side = -1 if rng.random() < 0.5 else 1
        x = cx + side * rng.uniform(spread * 0.48, spread * 0.98)
        h = rng.uniform(8.5, 12.0)
        for off, ln, ang_off in ((-1.3, h * 0.80, -0.24), (1.2, h * 0.68, 0.22)):
            stamp_leaf(cv, x + off, base_y - 0.5, -math.pi * 0.5 + ang_off, ln, 1.1,
                       grass, 2, shape="narrow", lit_edge=False, occl_below=False)
        sx = int(round(x))
        top = int(round(base_y - h))
        for yy in range(max(0, top), min(cv.H, int(round(base_y - 0.5)) + 1)):
            _put_px(cv, sx, yy, grass.shadow if yy > top + 2 else grass.mid)
        for k in range(3):
            yy = top - 2 + k
            _put_px(cv, sx - 1, yy, cat.shadow if k == 2 else cat.mid)
            _put_px(cv, sx, yy, cat.light if k == 0 else cat.mid)


def _stamp_mushroom(cv: Canvas, x: float, base_y: float, rng: random.Random,
                    kind: str = "amber") -> None:
    cap = FOLIAGE["mushroom_red" if kind == "red" else "mushroom_amber"]
    stem = _accent_ramp(ACCENTS["stem_cream"])
    xi, ground = int(round(x)), int(round(base_y)) - 1
    _put_px(cv, xi, ground, stem.shadow)
    _put_px(cv, xi, ground - 1, stem.mid)
    for dx, col in ((-1, cap.mid), (0, cap.hi), (1, cap.mid)):
        _put_px(cv, xi + dx, ground - 3, col)
    for dx, col in ((-1, cap.shadow), (0, cap.mid), (1, cap.deep)):
        _put_px(cv, xi + dx, ground - 2, col)


def _stamp_banana_bunch(cv: Canvas, rng: random.Random, x: float, y: float,
                        ramp: FoliageRamp) -> None:
    """A small hand of 2px banana fingers hanging below the crown lip, with dark gaps."""
    pr = _accent_ramp(ACCENTS["date_gold"])
    fingers = [(-3.0, 1.0, 4), (0.0, 0.0, 5), (3.0, 1.0, 4)]
    for i, (dx, dy, hgt) in enumerate(fingers):
        top = int(round(y + dy))
        x0 = int(round(x + dx))
        for rr in range(hgt):
            for c in (0, 1):
                if rr == 0:
                    col = pr.hi if c == 0 else pr.light
                elif rr == hgt - 1:
                    col = pr.shadow
                else:
                    col = pr.light if c == 0 else pr.mid
                _put_px(cv, x0 + c, top + rr, col)
        if i < len(fingers) - 1:
            for rr in range(1, hgt - 1):
                _put_px(cv, x0 + 2, top + rr, INK)
    # short dark-green stalk tucked up into the crown heart
    for yy in range(int(round(y)) - 5, int(round(y)) + 1):
        _put_px(cv, int(round(x)) - 1, yy, ramp.deep)
        _put_px(cv, int(round(x)), yy, ramp.shadow)


def _stamp_snow_drift(cv: Canvas, x: float, base_y: float, rng: random.Random,
                      snow: FoliageRamp, width: float = 7.0) -> None:
    w = max(4.0, width * rng.uniform(0.86, 1.14))
    h = rng.uniform(1.1, 1.7)
    yy, xx = cv.Y, cv.X
    m = ((xx - x) / (w * 0.5)) ** 2 + ((yy - (base_y - 0.6)) / h) ** 2 <= 1.0
    m &= yy <= base_y
    if not m.any():
        return
    cv.write(m, snow.tones[2])
    cv.write(m & (yy <= base_y - h * 0.65), snow.tones[3])
    cv.write(m & (xx < x - w * 0.10) & (yy <= base_y - h * 0.65), snow.tones[3])
    cv.write(m & (yy > base_y - 0.2), snow.tones[1])


def _scatter_petals(cv: Canvas, cx: float, base_y: float, spread: float,
                    rng: random.Random, colors: Sequence[RGB], n: int) -> None:
    for i in range(max(0, n)):
        col = colors[i % len(colors)]
        pr = _accent_ramp(col)
        px = cx + rng.uniform(-spread * 1.3, spread * 1.3)
        py = base_y - rng.uniform(0.4, 1.6)
        stamp_leaf(cv, px, py, rng.uniform(-0.6, 0.6) + (math.pi if rng.random() < 0.5 else 0.0),
                   rng.uniform(2.6, 3.4), 1.45, pr, 2, shape="blossom",
                   lit_edge=False, occl_below=False)


def _ground_tufts(cv: Canvas, cx: float, base_y: float, spread: float, rng: random.Random,
                  ramp: FoliageRamp | None = None, *, n: int = 5, fallen: int = 0,
                  pebbles: int = 0, biome: str | None = None,
                  litter_ramp: FoliageRamp | None = None, litter_shape: str = "oak",
                  flowers: int | None = None, petal_colors: Sequence[RGB] | None = None,
                  petals: int = 0, snow_clumps: int | None = None,
                  cattails: int | None = None, mushrooms: int | None = None,
                  grass_h: float = 5.4) -> None:
    """Biome-matched base dressing: lush grass clumps, world-flower sprigs, leaf/petal
    litter, tinted pebbles, cattails, snow drift and the odd mushroom."""
    grass = BIOME_GROUND.get(biome) if biome else None
    grass = grass or ramp
    litter = litter_ramp or ramp
    if biome:
        if flowers is None:
            flowers = 0 if n <= 0 else _BIOME_FLOWERS_AUTO.get(biome, 0)
        if cattails is None:
            cattails = 1 if (n > 0 and biome == "GloamfenMarsh") else 0
        if snow_clumps is None:
            snow_clumps = 1 if (n > 0 and biome == "SnowyAlpine") else 0
        if mushrooms is None:
            mushrooms = 0
            if n > 0 and biome in ("AutumnWoodland", "GloamfenMarsh", "Rainforest") and rng.random() < 0.42:
                mushrooms = 1
        if pebbles == 0:
            pebbles = 1
    else:
        flowers = 0 if flowers is None else flowers
        cattails = 0 if cattails is None else cattails
        snow_clumps = 0 if snow_clumps is None else snow_clumps
        mushrooms = 0 if mushrooms is None else mushrooms

    # 1) Alpine snow drift first, so the grass skirt breaks through its edges instead
    #    of sitting under a white slab. Kept narrow and away from the trunk.
    if snow_clumps and grass is not None:
        snow = FOLIAGE["alpine_snow"]
        for i in range(snow_clumps):
            side = -1 if i % 2 == 0 else 1
            sx = cx + side * rng.uniform(spread * 0.62, spread * 0.98)
            _stamp_snow_drift(cv, sx, base_y, rng, snow,
                              width=spread * rng.uniform(0.30, 0.46))

    # 2) World-palette grass skirt hugging the foot
    if grass is not None and n > 0:
        _v6_ground_skirt(
            cv, rng, cx, base_y, max(4.0, spread * 1.08), grass,
            n=n, height=grass_h, spread=0.58, blades=5, width=1.15,
            avoid_center=max(1.8, spread * 0.16), tone=2,
        )

    # 3) Fallen leaves / needles in the tree's own ramp (never the grass colour)
    if litter is not None and fallen > 0:
        for _ in range(fallen):
            lx = cx + rng.uniform(-spread * 1.35, spread * 1.35)
            ly = base_y - rng.uniform(0.5, 2.0)
            if litter_shape == "narrow":
                stamp_leaf(cv, lx, ly, rng.uniform(-0.5, 0.5), rng.uniform(4.2, 6.2), 1.0,
                           litter, rng.choice((1, 2)), shape="narrow",
                           lit_edge=False, occl_below=False)
            else:
                stamp_leaf(cv, lx, ly, rng.uniform(-0.45, 0.45), rng.uniform(3.0, 4.2), 1.5,
                           litter, rng.choice((1, 2, 3)), shape=litter_shape,
                           lit_edge=False, occl_below=False)

    # 4) Petal / berry litter dropped by flowering or fruiting trees
    if petal_colors and petals > 0:
        _scatter_petals(cv, cx, base_y, spread, rng, petal_colors, petals)

    # 5) Biome-tinted pebbles (deliberately darker than the old pale highlight stones)
    if pebbles > 0:
        pb, pl, pd = _PEBBLE_TONES.get(
            biome or "", ((138, 134, 122), (176, 170, 154), (76, 74, 68))
        )
        pb = tuple(int(c * 0.72) for c in pb)
        pl = tuple(int(c * 0.78) for c in pl)
        pd = tuple(int(c * 0.68) for c in pd)
        for _ in range(pebbles):
            side = rng.choice((-1, 1))
            px = cx + side * rng.uniform(spread * 0.35, spread * 1.12)
            pr = rng.uniform(1.5, 2.25)
            _v6_pebble(cv, px, base_y - pr * 0.92, pr, rng, pb, pl, pd)

    # 6) One colored world-palette wildflower sprig per tree (never near-white)
    if flowers > 0 and grass is not None:
        _f_petal, f_center, f_accent = BIOME_FLOWER.get(
            biome or "", ((250, 246, 232), (250, 198, 72), (250, 222, 104))
        )
        for i in range(min(1, flowers)):
            side = -1 if i % 2 == 0 else 1
            fx = cx + side * rng.uniform(spread * 0.42, spread * 1.12)
            fh = rng.uniform(4.4, 6.4)
            _stamp_ground_flower(cv, fx, base_y - fh, base_y, rng, grass, f_accent, f_center)

    # 7) Marsh cattail sprig
    if cattails and grass is not None:
        _stamp_cattail_cluster(cv, cx, base_y, spread, rng, grass, n=cattails)

    # 8) Tiny forest mushroom
    if mushrooms:
        side = rng.choice((-1, 1))
        mx = cx + side * rng.uniform(spread * 0.55, spread * 1.15)
        _stamp_mushroom(cv, mx, base_y, rng, kind="red" if biome == "AutumnWoodland" else "amber")

def _ramp_mask(cv: Canvas, ramp: FoliageRamp | BarkRamp) -> np.ndarray:
    tones = np.array(ramp.tones, dtype=np.uint32)
    codes = (tones[:, 0] << 16) | (tones[:, 1] << 8) | tones[:, 2]
    packed = (
        (cv.rgb[..., 0].astype(np.uint32) << 16)
        | (cv.rgb[..., 1].astype(np.uint32) << 8)
        | cv.rgb[..., 2].astype(np.uint32)
    )
    return cv.op & np.isin(packed, codes)


def _decorate_bark(cv: Canvas, bark: BarkRamp, rng: random.Random, *, base_y: float,
                   top_y: float, knots: int = 0, moss: FoliageRamp | None = None,
                   moss_patches: int = 0, snow: FoliageRamp | None = None,
                   snow_patches: int = 0) -> None:
    """Small bark character that works on any painted trunk: moss cushions, snow on
    upward-facing bark, and 1-2 dark knots with a lit rim (never extra outlines)."""
    y0 = max(0, int(round(top_y)))
    y1 = min(cv.H - 1, int(round(base_y)) - 1)
    if y1 <= y0 + 3:
        return
    bark_set = set(bark.tones)
    used = np.zeros((cv.H, cv.W), bool)

    def _in_band(bm: np.ndarray) -> np.ndarray:
        b = np.zeros_like(bm)
        b[y0 : y1 + 1] = True
        return bm & b

    # --- moss cushions on the damp side of the trunk -------------------------
    if moss is not None and moss_patches > 0:
        bm = _in_band(_ramp_mask(cv, bark))
        ys, xs = np.nonzero(bm)
        if len(xs):
            placed = 0
            for _ in range(moss_patches * 26):
                i = rng.randrange(len(xs))
                sx, sy = int(xs[i]), int(ys[i])
                rx, ry = rng.uniform(1.5, 2.5), rng.uniform(1.2, 2.0)
                pts = []
                for yy in range(max(y0, sy - 3), min(y1, sy + 3) + 1):
                    for xx in range(max(0, sx - 4), min(cv.W - 1, sx + 4) + 1):
                        if not bm[yy, xx] or used[yy, xx]:
                            continue
                        if ((xx - sx) / rx) ** 2 + ((yy - sy) / ry) ** 2 <= 1.0:
                            pts.append((xx, yy, xx - sx, yy - sy))
                if len(pts) < 5:
                    continue
                for xx, yy, dx, dy in pts:
                    if dy < -0.18 * ry and dx < 0.35 * rx:
                        col = moss.light
                    elif dy > 0.55 * ry:
                        col = moss.deep
                    elif dy > 0.26 * ry:
                        col = moss.shadow
                    else:
                        col = moss.mid
                    cv.rgb[yy, xx] = col
                    used[yy, xx] = True
                # one tiny trailing moss fleck under the cushion
                drip = rng.randint(1, 2)
                for d in range(1, drip + 1):
                    yy = min(y1, sy + int(round(ry)) + d)
                    if bm[yy, sx] and not used[yy, sx]:
                        cv.rgb[yy, sx] = moss.shadow
                        used[yy, sx] = True
                placed += 1
                if placed >= moss_patches:
                    break

    # --- snow settled on upward-facing bark surfaces --------------------------
    if snow is not None and snow_patches > 0:
        op = cv.op
        bm = _in_band(_ramp_mask(cv, bark))
        top_bark = bm & ~shift_mask(op, 0, 1)
        ys, xs = np.nonzero(top_bark)
        if len(xs):
            placed = 0
            for _ in range(snow_patches * 20):
                i = rng.randrange(len(xs))
                sx, sy = int(xs[i]), int(ys[i])
                run = rng.randint(1, 3)
                cols = []
                for dx in range(-run, run + 1):
                    xx = sx + dx
                    if 0 <= xx < cv.W and bm[sy, xx] and not used[sy, xx]:
                        cols.append((xx, sy))
                if len(cols) < 2:
                    continue
                for xx, yy in cols:
                    cv.rgb[yy, xx] = snow.light if xx < sx else snow.hi
                    used[yy, xx] = True
                    if yy + 1 <= y1 and bm[yy + 1, xx] and not used[yy + 1, xx]:
                        cv.rgb[yy + 1, xx] = snow.mid if xx < sx else snow.shadow
                        used[yy + 1, xx] = True
                placed += 1
                if placed >= snow_patches:
                    break

    # --- 2x3 knots / hollows with a lit rim ----------------------------------
    if knots > 0:
        bm = _in_band(_ramp_mask(cv, bark))
        ys, xs = np.nonzero(bm)
        if len(xs):
            placed = 0
            centres: list[tuple[int, int]] = []
            for _ in range(knots * 60):
                i = rng.randrange(len(xs))
                sx, sy = int(xs[i]), int(ys[i])
                if not (2 <= sx < cv.W - 2 and y0 + 1 <= sy < y1):
                    continue
                if not bm[sy - 1 : sy + 2, sx : sx + 2].all():
                    continue
                if any(abs(sx - ux) < 5 and abs(sy - uy) < 6 for ux, uy in centres):
                    continue
                pattern = (
                    ((sx, sy - 1), bark.light), ((sx + 1, sy - 1), bark.deep),
                    ((sx, sy), INK), ((sx + 1, sy), bark.deep),
                    ((sx, sy + 1), INK), ((sx + 1, sy + 1), bark.shadow),
                )
                if not all(bm[yy, xx] for (xx, yy), _ in pattern):
                    continue
                for (xx, yy), col in pattern:
                    cv.rgb[yy, xx] = col
                centres.append((sx, sy))
                placed += 1
                if placed >= knots:
                    break


def _finish_bark(cv: Canvas, bark: BarkRamp, rng: random.Random, *, biome: str | None,
                 base_y: float, top_y: float, knots: int = 0,
                 moss: FoliageRamp | None = None, snow: FoliageRamp | None = None,
                 moss_patches: int | None = None, snow_patches: int | None = None) -> None:
    """Biome-aware wrapper around `_decorate_bark` used by every trunked generator."""
    if moss is None and biome in ("GloamfenMarsh", "Rainforest"):
        moss = FOLIAGE["marsh_moss"]
    if snow is None and biome == "SnowyAlpine":
        snow = FOLIAGE["alpine_snow"]
    if moss is not None and moss_patches is None:
        moss_patches = 2
    if snow is not None and snow_patches is None:
        snow_patches = 2
    _decorate_bark(
        cv, bark, rng, base_y=base_y, top_y=top_y, knots=knots,
        moss=moss, moss_patches=moss_patches or 0,
        snow=snow, snow_patches=snow_patches or 0,
    )


def _rime_top_edges(cv: Canvas, bark: BarkRamp, snow: FoliageRamp, rng: random.Random) -> None:
    """A 1-2 px rime strip along upward-facing bark surfaces (alpine deadwood)."""
    bm = _ramp_mask(cv, bark)
    top = bm & ~shift_mask(cv.op, 0, 1)
    ys, xs = np.nonzero(top)
    for x, y in zip(xs.tolist(), ys.tolist()):
        if (x * 3 + y * 5) % 7 == 0:
            continue
        cv.rgb[y, x] = snow.tones[4] if (x + y * 2) % 5 == 0 else snow.tones[3]
        if (x + y) % 11 == 0 and y + 1 < cv.H and bm[y + 1, x]:
            cv.rgb[y + 1, x] = snow.tones[2]


def _trunk_folds(cv: Canvas, pts: Sequence[tuple[float, float, float]], bark: BarkRamp,
                 rng: random.Random, *, folds: int = 5, s0: float = 0.10,
                 s1: float = 0.90, u_min: float = -0.60, u_max: float = 0.60,
                 groove_width: int = 1, soft: bool = False) -> None:
    """Wavy vertical bark folds for giant trunks (baobab, kapok, fig) instead of brick plates."""
    samples = catmull(pts, 18)
    if len(samples) < 3 or folds <= 0:
        return
    ordered = sorted(samples, key=lambda p: p[1])
    ys_p = np.array([p[1] for p in ordered], dtype=np.float32)
    xs_p = np.array([p[0] for p in ordered], dtype=np.float32)
    rs_p = np.array([p[2] for p in ordered], dtype=np.float32)
    y_min, y_max = float(ys_p[0]), float(ys_p[-1])
    if y_max - y_min < 6.0:
        return
    y_start = y_min + (y_max - y_min) * max(0.0, min(0.9, s0))
    y_end = y_min + (y_max - y_min) * max(0.05, min(1.0, s1))
    if y_end <= y_start + 2.0:
        return
    bark_set = set(bark.tones)
    folds_meta = []
    for k in range(folds):
        base_u = u_min + (u_max - u_min) * ((k + 0.5) / folds) + rng.uniform(-0.05, 0.05)
        phase = rng.uniform(0.0, TAU)
        cycles = rng.uniform(0.8, 1.5)
        groove = bark.shadow if (soft or k % 3) else bark.deep
        folds_meta.append((base_u, phase, cycles, groove, k))
    for py in range(int(round(y_start)), int(round(y_end)) + 1):
        if not (0 <= py < cv.H):
            continue
        cx_p = float(np.interp(py, ys_p, xs_p))
        r_p = float(np.interp(py, ys_p, rs_p))
        s = (py - y_start) / max(1.0, y_end - y_start)
        for base_u, phase, cycles, groove, k in folds_meta:
            uu = base_u + 0.075 * math.sin(phase + s * cycles * TAU)
            px = int(round(cx_p + uu * r_p))
            if not (1 <= px < cv.W - 1):
                continue
            if not cv.op[py, px] or tuple(int(v) for v in cv.rgb[py, px]) not in bark_set:
                continue
            for gw in range(groove_width):
                gx = px + gw
                if 0 <= gx < cv.W and tuple(int(v) for v in cv.rgb[py, gx]) in bark_set:
                    cv.rgb[py, gx] = groove
            # lit ridge on the sunward (left) flank of the groove
            if k % 2 == 0 and tuple(int(v) for v in cv.rgb[py, px - 1]) in bark_set:
                cv.rgb[py, px - 1] = bark.light
            if not soft and k % 2 == 0 and px + groove_width < cv.W:
                if tuple(int(v) for v in cv.rgb[py, px + groove_width]) in bark_set:
                    cv.rgb[py, px + groove_width] = bark.deep


def _stamp_pinecones(cv: Canvas, rng: random.Random, bark: BarkRamp, *, cx: float,
                     y_lo: float, y_hi: float, half_w: float, count: int) -> None:
    """2-4 hanging pinecones embedded in the lower/mid canopy edges."""
    if count <= 0:
        return
    hi = tuple(min(255, c + 26) for c in bark.mid)
    pattern = [
        ((0, -2), bark.mid), ((1, -2), hi), ((2, -2), bark.mid),
        ((0, -1), bark.light), ((1, -1), bark.mid), ((2, -1), bark.shadow),
        ((0, 0), bark.mid), ((1, 0), bark.deep), ((2, 0), bark.shadow),
        ((0, 1), bark.shadow), ((1, 1), bark.deep), ((2, 1), bark.deep),
        ((1, 2), bark.deep),
    ]
    placed = 0
    for _ in range(count * 24):
        x = int(round(cx + rng.uniform(-half_w, half_w)))
        y = int(round(rng.uniform(y_lo, y_hi)))
        if not (2 <= x < cv.W - 4 and 2 <= y < cv.H - 3):
            continue
        if not all(cv.op[y + dy, x + dx] for (dx, dy), _ in pattern):
            continue
        for (dx, dy), col in pattern:
            cv.rgb[y + dy, x + dx] = col
        placed += 1
        if placed >= count:
            break


def _stamp_rim_sprigs(cv: Canvas, rng: random.Random, spots: Sequence[tuple], ramp: FoliageRamp,
                      shape: str, leaf_scale: float, crown_cx: float, crown_cy: float,
                      *, n: int = 3) -> None:
    """Add a few hand-placed sunlit leaf sprigs at the top-left crown rim for extra life."""
    if n <= 0 or not spots:
        return
    usable = [s for s in spots if s[4] >= 2]
    if len(usable) < 2:
        usable = list(spots)
    usable.sort(key=lambda s: (s[0] - crown_cx) + (s[1] - crown_cy) * 0.55)
    candidates = usable[: max(2, min(4, len(usable)))]
    for _ in range(n):
        b = candidates[rng.randrange(len(candidates))]
        bx, by, rx, ry = b[0], b[1], b[2], b[3]
        dx, dy = bx - crown_cx, by - crown_cy
        if abs(dx) + abs(dy) < 1e-3:
            ang0 = rng.uniform(-2.4, -1.0)
        else:
            ang0 = math.atan2(dy * 0.85 - abs(dx) * 0.25, dx * 0.85 - abs(dy) * 0.20)
            ang0 += rng.uniform(-0.35, 0.35)
        root_x = bx + math.cos(ang0) * rx * 0.58
        root_y = by + math.sin(ang0) * ry * 0.58
        for j in range(rng.randint(2, 3)):
            ang = ang0 + rng.uniform(-0.48, 0.48)
            ln = 4.4 * leaf_scale * rng.uniform(0.90, 1.15)
            wd = 2.0 * leaf_scale * rng.uniform(0.90, 1.10)
            stamp_leaf(cv, root_x, root_y, ang, ln, wd, ramp, 3 if j == 0 else 2,
                       curve=rng.uniform(-0.16, 0.16), shape=shape,
                       lit_edge=True, occl_below=True)


def _limb_points(x0: float, y0: float, r0: float, x1: float, y1: float, r1: float,
                 arch: float = 0.22) -> list[tuple[float, float, float]]:
    """Graceful curved S/arched bough control points sweeping into a crown cushion."""
    mx = (x0 + x1) * 0.5
    my = (y0 + y1) * 0.5 - abs(x1 - x0) * arch
    return [
        (x0, y0, r0),
        (x0 + (mx - x0) * 0.58, y0 + (my - y0) * 0.46, r0 * 0.80 + r1 * 0.20),
        (mx + (x1 - mx) * 0.30, my + (y1 - my) * 0.22, r0 * 0.45 + r1 * 0.55),
        (x1, y1, r1),
    ]


def _paint_single_broadleaf_tree(
    cv: Canvas, rng: random.Random, *, cx: float, base_y: float, w: float, H: float,
    ramp: FoliageRamp, bark: BarkRamp, shape: str = "oak",
    crown_w: float = 0.88, crown_h: float = 0.72, top: float = 0.50,
    r_base: float | None = None, r_top: float | None = None, k: float = 1.0,
    lean: float = 0.0, lenticels: int = 0, accent: RGB | None = None,
    accent_mode: str | None = None, accent_count: int = 0,
    blossom_center: RGB = (242, 211, 95), snow: FoliageRamp | None = None,
    no_limbs: bool = False, grass_ramp: FoliageRamp | None = None,
    grass_n: int = 5, fallen: int = 0, pebbles: int = 0,
    biome: str | None = None, moss: FoliageRamp | None = None,
    bend: float = 1.0, trunk_scale: float = 1.0, ground_flavor: bool = True,
) -> None:
    l_shape = _leaf_shape(shape)
    l_scale = max(0.76, min(1.18, 0.80 + 0.0020 * H))
    cw = max(24.0, w * crown_w * 0.94)
    ch = max(20.0, H * crown_h * 0.82)
    crown_top_y = base_y - H * 0.84
    crown_cy = crown_top_y + ch * 0.46
    crown_cx = cx + lean * w * 0.14
    crotch_y = crown_cy + ch * (0.28 if shape in ("oak", "maple", "blossom", "beech") else 0.34)
    crotch_x = cx + lean * w * 0.06

    if r_base is None:
        r_base = max(3.6, min(12.5, w * 0.068 + 1.8))
    if r_top is None:
        r_top = max(2.2, r_base * 0.60)
    if shape == "airy":
        r_base *= 0.74
        r_top *= 0.70
    r_base *= trunk_scale
    r_top *= trunk_scale

    # Define cohesive asymmetric sculpted bough cushions (back -> mid -> front/top!)
    # Format: (fx, fy, rx_f, ry_f, body_tone, has_limb)
    if shape == "airy":  # birch / aspen — tall slender column with crisp airy pockets
        boughs = [
            (-0.22, -0.34, 0.34, 0.24, 1, False),
            (0.26, -0.18, 0.34, 0.25, 0, False),
            (-0.26, 0.12, 0.38, 0.26, 1, True),
            (0.24, 0.20, 0.36, 0.25, 1, True),
            (0.02, -0.44, 0.34, 0.22, 2, False),
            (-0.18, -0.06, 0.38, 0.26, 2, False),
            (0.16, -0.02, 0.36, 0.24, 2, True),
            (-0.08, 0.26, 0.34, 0.22, 2, False),
            (0.00, -0.26, 0.34, 0.24, 3, False),
        ]
    elif shape in ("maple", "flame"):  # upright flame crown with warm peaked spire
        boughs = [
            (-0.34, 0.18, 0.32, 0.25, 0, True),
            (0.36, 0.14, 0.32, 0.26, 0, True),
            (-0.26, -0.16, 0.34, 0.26, 1, True),
            (0.28, -0.14, 0.32, 0.26, 1, True),
            (0.00, -0.38, 0.30, 0.25, 2, False),
            (-0.28, 0.04, 0.34, 0.25, 2, False),
            (0.22, 0.08, 0.32, 0.24, 2, False),
            (-0.14, -0.22, 0.34, 0.25, 3, False),
            (0.04, -0.44, 0.24, 0.20, 3, False),
            (0.12, -0.14, 0.28, 0.22, 2, False),
        ]
    elif shape == "elm":  # sweeping vase/fan crown
        boughs = [
            (-0.42, -0.02, 0.32, 0.26, 0, True),
            (0.42, -0.04, 0.32, 0.26, 0, True),
            (-0.26, -0.28, 0.34, 0.26, 1, True),
            (0.26, -0.26, 0.34, 0.26, 1, True),
            (0.00, 0.08, 0.34, 0.24, 1, False),
            (-0.32, -0.16, 0.32, 0.24, 2, False),
            (0.26, -0.18, 0.32, 0.24, 2, False),
            (-0.08, -0.36, 0.36, 0.26, 3, False),
            (0.16, -0.30, 0.28, 0.22, 2, False),
        ]
    elif shape == "blossom":  # asymmetric billowing lush cloud
        boughs = [
            (-0.38, 0.06, 0.36, 0.28, 1, True),
            (0.40, 0.14, 0.34, 0.26, 0, True),
            (0.18, -0.28, 0.36, 0.28, 2, True),
            (-0.18, -0.32, 0.38, 0.30, 2, False),
            (-0.32, -0.12, 0.34, 0.26, 3, False),
            (0.26, 0.02, 0.34, 0.26, 2, False),
            (-0.04, 0.12, 0.36, 0.26, 2, False),
            (-0.10, -0.26, 0.34, 0.26, 3, False),
        ]
    elif shape == "umbrella":
        boughs = [
            (-0.44, 0.06, 0.30, 0.22, 0, True),
            (0.44, 0.06, 0.30, 0.22, 0, True),
            (-0.22, -0.14, 0.34, 0.24, 1, True),
            (0.24, -0.12, 0.34, 0.24, 1, True),
            (0.00, -0.24, 0.36, 0.24, 2, False),
            (-0.30, -0.06, 0.30, 0.22, 2, False),
            (0.24, -0.06, 0.30, 0.22, 2, False),
            (-0.08, -0.18, 0.30, 0.22, 3, False),
        ]
    elif shape == "beech":  # broad smooth-spreading woodland dome
        boughs = [
            (-0.42, 0.14, 0.29, 0.25, 0, True),
            (0.42, 0.12, 0.29, 0.25, 0, True),
            (-0.30, -0.15, 0.33, 0.26, 1, True),
            (0.30, -0.13, 0.33, 0.26, 1, True),
            (0.00, -0.31, 0.31, 0.24, 2, False),
            (-0.36, -0.04, 0.29, 0.22, 2, False),
            (0.37, -0.02, 0.29, 0.22, 2, False),
            (-0.15, -0.29, 0.30, 0.23, 3, False),
            (0.17, -0.27, 0.30, 0.23, 3, False),
            (0.00, 0.17, 0.29, 0.21, 2, False),
        ]
    elif shape == "dense":  # columnar rainforest mahogany
        boughs = [
            (-0.22, 0.20, 0.29, 0.21, 0, False),
            (0.23, 0.18, 0.29, 0.21, 0, False),
            (-0.25, 0.00, 0.31, 0.23, 1, True),
            (0.25, -0.02, 0.31, 0.23, 1, True),
            (0.00, -0.18, 0.33, 0.23, 2, True),
            (-0.17, -0.29, 0.27, 0.19, 3, False),
            (0.14, -0.31, 0.27, 0.19, 3, False),
            (0.00, -0.43, 0.23, 0.17, 3, False),
            (-0.12, 0.11, 0.27, 0.21, 2, False),
            (0.13, 0.11, 0.27, 0.21, 2, False),
        ]
    elif shape == "scrub":  # low savanna three-tuft scrub
        boughs = [
            (-0.38, 0.10, 0.32, 0.25, 1, True),
            (0.38, 0.08, 0.32, 0.25, 1, True),
            (0.00, -0.20, 0.34, 0.26, 2, False),
            (-0.19, -0.08, 0.29, 0.23, 2, False),
            (0.21, -0.06, 0.29, 0.23, 2, False),
            (-0.06, 0.26, 0.32, 0.21, 2, False),
            (0.20, 0.24, 0.27, 0.20, 2, False),
        ]
    else:  # classic heroic oak — Pixel Crawler multi-cushion sculpted volume!
        boughs = [
            # back/deep shadow underside cushions framing the crown cavity
            (-0.38, 0.18, 0.30, 0.24, 0, True),
            (0.38, 0.14, 0.30, 0.24, 1, True),
            (-0.36, -0.18, 0.32, 0.25, 1, True),
            (0.36, -0.14, 0.32, 0.25, 2, True),
            (0.04, -0.34, 0.34, 0.25, 2, False),
            # rich mid body cushions overlapping the rear cavities
            (0.24, 0.02, 0.30, 0.24, 2, False),
            (-0.28, -0.06, 0.32, 0.25, 2, False),
            (0.18, -0.22, 0.28, 0.22, 3, False),
            # heroic sunlit top-left crown caps
            (-0.14, -0.30, 0.34, 0.25, 3, False),
            (-0.34, -0.12, 0.28, 0.22, 3, False),
            # lower-left front cushion overlapping in FRONT of the trunk crotch!
            (-0.16, 0.22, 0.28, 0.22, 2, False),
        ]

    # Small trees need slightly fewer cushions so individual leaves stay bold & legible
    if H < 95:
        boughs = boughs[::2] + [boughs[-1]]

    resolved = []
    for fx, fy, rxf, ryf, b_t, has_l in boughs:
        bx = crown_cx + (fx + rng.uniform(-0.04, 0.04)) * cw
        by = crown_cy + (fy + rng.uniform(-0.04, 0.04)) * ch
        rx = max(6.5, cw * rxf * rng.uniform(0.92, 1.08))
        ry = max(5.5, ch * ryf * rng.uniform(0.92, 1.08))
        resolved.append((bx, by, rx, ry, b_t, has_l))

    # 1) Deep shadowed foliage backdrop BEHIND the trunk & limbs (instant 3D depth!)
    for (bx, by, rx, ry, b_t, _) in resolved[: max(2, len(resolved) // 2)]:
        sculpted_bough(cv, bx, by, rx * 1.02, ry * 1.02, ramp, rng, body=0,
                       shape=l_shape, leaf_scale=l_scale, ink_lip=False,
                       hero_leaves=0, highlight_cap=False, recess_depth=1)
    paint_crown_cavity(cv, crotch_x, crotch_y - ch * 0.10, cw * 0.30, ch * 0.22, ramp, rng)

    # 2) Organic S-curved trunk & gripping roots
    bend_shift = (bend - 1.0) * w * 0.055
    trunk_pts = [
        (cx, base_y - 0.5, r_base),
        (cx + lean * w * 0.02 + rng.uniform(-2.2, 2.2) + bend_shift,
         (base_y + crotch_y) * 0.54, r_base * 0.80),
        (crotch_x, crotch_y + ch * 0.04, r_top),
    ]
    if bend > 1.06:
        trunk_pts.insert(1, (
            cx + (trunk_pts[1][0] - cx) * 0.40 - bend_shift * 0.45,
            base_y - (base_y - crotch_y) * 0.25,
            r_base * 0.92,
        ))
    draw_trunk_with_roots(cv, trunk_pts, bark, rng, roots=4 if H > 100 else 3,
                          root_spread=1.05, fissures=2 if H > 110 else 1, lenticels=lenticels)

    # 3) Curved organic woody limbs emerging OUT of the crotch cavity INTO the cushions
    if not no_limbs:
        for (bx, by, rx, ry, b_t, has_l) in resolved:
            if not has_l:
                continue
            tx = bx * 0.72 + crotch_x * 0.28
            ty = by * 0.72 + crotch_y * 0.28 + ry * 0.18
            lr0 = max(1.6, r_top * 0.68)
            lr1 = max(1.0, lr0 * 0.42)
            pts = _limb_points(crotch_x, crotch_y + ch * 0.02, lr0, tx, ty, lr1, arch=0.18)
            cv.paint_tube(pts, bark, steps=7, plates=2, cracks=0, ridge=True, rng=rng,
                          tone_cap=3 if bx < crotch_x else 2)

    # 4) Paint the sculpted LEAFY bough cushions back-to-front so front cushions overlap
    #    naturally OVER the limb ends & trunk crotch (ZERO pasted-on Y-fork stickers!)
    for idx, (bx, by, rx, ry, b_t, _) in enumerate(resolved):
        # keep very first 2 deepest backdrop lobes clean dark pockets, layer rest forward!
        if idx < 2 and b_t == 0:
            sculpted_bough(cv, bx, by, rx, ry, ramp, rng, body=0, shape=l_shape,
                           leaf_scale=l_scale, ink_lip=True, hero_leaves=2,
                           highlight_cap=False, recess_depth=2)
        else:
            bm = sculpted_bough(
                cv, bx, by, rx, ry, ramp, rng, body=b_t, shape=l_shape,
                leaf_scale=l_scale, ink_lip=(b_t >= 2),
                hero_leaves=-1 if H >= 100 else 2,
                highlight_cap=(b_t >= 2), recess_depth=2,
                accent=None, accent_count=0,
            )
            if snow is not None and b_t >= 2:
                _snow_cap_bough(cv, bm, snow, rng, amount=0.34, coverage=0.85)

    _stamp_rim_sprigs(
        cv, rng, resolved, ramp, l_shape, l_scale, crown_cx, crown_cy,
        n=3 if H >= 100 else 2,
    )

    # Real blossom stars / berry clusters instead of 1px plus signs
    spots = [(bx, by, rx, ry, b_t) for (bx, by, rx, ry, b_t, _) in resolved]
    if accent is not None and accent_mode == "berries":
        berry_spots = [s for s in spots if s[4] >= 1]
        _stamp_berries(cv, rng, berry_spots, accent, max(6, accent_count), scale=0.95)
    elif accent is not None and accent_mode == "blossoms":
        _stamp_blossoms(cv, rng, spots, accent, max(6, accent_count),
                        rmin=2.1, rmax=3.0, center=blossom_center)

    # Small trunk character: knots, damp moss, alpine snow on upward-facing bark
    _finish_bark(
        cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - H * 0.60,
        knots=1, moss=moss, snow=snow,
    )

    # Ground tufts / fallen leaves / pebbles in the world's own grass ramp
    auto_litter = _BIOME_LITTER_AUTO.get(biome or "", 0) if ground_flavor else 0
    _ground_tufts(cv, cx, base_y, r_base * 1.4, rng,
                  grass_ramp or ramp,
                  n=min(6, max(2, grass_n)), fallen=fallen or auto_litter,
                  pebbles=pebbles, biome=biome, litter_ramp=ramp,
                  flowers=None if (ground_flavor and accent is None) else 0,
                  snow_clumps=None if ground_flavor else 0,
                  cattails=None if ground_flavor else 0,
                  mushrooms=None if ground_flavor else 0,
                  petal_colors=[accent] if accent is not None and accent_mode in ("blossoms", "berries") else None,
                  petals=(4 if accent_mode == "blossoms" else 2 if accent_mode == "berries" else 0))


# ---------------------------------------------------------------------------
# 1. BROADLEAF (33 specs: oak, birch, elm, blossom, maple, beech, etc.)
# ---------------------------------------------------------------------------
def broadleaf(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
              shape: str = "oak", crown_w: float = 0.88, crown_h: float = 0.76,
              top: float = 0.50, r_base: float | None = None, r_top: float | None = None,
              k: float = 1.0, lean: float = 0.0, bend: float = 1.0, lenticels: int = 0,
              accent: RGB | None = None, accent_mode: str | None = None, accent_count: int = 0,
              snow: FoliageRamp | None = None, moss: FoliageRamp | None = None,
              skip_prob: float = 0.0, root_scale: float = 1.0, root_spread: float = 1.0,
              root_thick: float = 1.0, trunk_scale: float = 1.0, limb_scale: float = 1.0,
              plates: int = 24, cracks: int = 2, no_limbs: bool = False,
              crown_shift_x: float = 0.0, crown_shift_y: float = 0.0,
              top_extra: int = 9, margin: int = 18, twin: bool = False, brows: bool = True,
              layout_override: dict | None = None, shadow_ry: float | None = None,
              blossom_center: RGB = (242, 211, 95), leaves: int | None = None,
              front_root_n: int = 2, grass_n: int = 6, grass_h: float = 6.2,
              grass_ramp: FoliageRamp | None = None, fallen: int = 0, pebbles: int = 0,
              leaf_len: float = 4.2, leaf_w: float = 1.15, knuckles: bool = False,
              grass: FoliageRamp | None = None, detail: float = 1.0,
              biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=margin, top_extra=top_extra, rng=rng)
    cv.shadow_rx_ratio = 0.42
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.2, w * 0.042)
    base_y = cv.base_y
    cx = cv.cx + crown_shift_x * w * 0.10
    gr = grass_ramp or grass

    if twin:
        _paint_single_broadleaf_tree(
            cv, rng, cx=cx - w * 0.15, base_y=base_y, w=w * 0.72, H=h * 0.88,
            ramp=ramp, bark=bark, shape=shape, crown_w=crown_w * 0.94, crown_h=crown_h,
            lean=-0.6, lenticels=lenticels, accent=accent, accent_mode=accent_mode,
            accent_count=accent_count // 2, blossom_center=blossom_center, snow=snow,
            no_limbs=no_limbs, grass_ramp=gr, grass_n=2, biome=biome, moss=moss,
            bend=bend, trunk_scale=trunk_scale, ground_flavor=False,
        )
        _paint_single_broadleaf_tree(
            cv, rng, cx=cx + w * 0.15, base_y=base_y, w=w * 0.78, H=h * 0.96,
            ramp=ramp, bark=bark, shape=shape, crown_w=crown_w * 0.96, crown_h=crown_h,
            lean=0.5, lenticels=lenticels, accent=accent, accent_mode=accent_mode,
            accent_count=accent_count // 2, blossom_center=blossom_center, snow=snow,
            no_limbs=no_limbs, grass_ramp=gr, grass_n=3, fallen=fallen, pebbles=pebbles,
            biome=biome, moss=moss, bend=bend, trunk_scale=trunk_scale,
        )
    else:
        _paint_single_broadleaf_tree(
            cv, rng, cx=cx, base_y=base_y, w=w, H=h, ramp=ramp, bark=bark, shape=shape,
            crown_w=crown_w, crown_h=crown_h, top=top, r_base=r_base, r_top=r_top, k=k,
            lean=lean, lenticels=lenticels, accent=accent, accent_mode=accent_mode,
            accent_count=accent_count, blossom_center=blossom_center, snow=snow,
            no_limbs=no_limbs, grass_ramp=gr, grass_n=grass_n, fallen=fallen, pebbles=pebbles,
            biome=biome, moss=moss, bend=bend, trunk_scale=trunk_scale,
        )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 2. CONIFER (21 specs: spruce, fir, larch, snow_spruce, cypress)
# ---------------------------------------------------------------------------
def _paint_single_conifer(cv: Canvas, rng: random.Random, *, cx: float, base_y: float,
                          w: float, H: float, ramp: FoliageRamp, bark: BarkRamp,
                          style: str = "spruce", snow: FoliageRamp | None = None,
                          tiers: int | None = None, slender: float = 1.0,
                          base_vis: float = 0.16, crown_top_pad: float = 0.03) -> None:
    scale = max(0.76, min(1.22, 0.80 + 0.0020 * H))
    r_base = max(2.6, min(8.2, w * 0.056 + 1.4))
    top_y = base_y - H * (0.86 - crown_top_pad)
    skirt_bot = base_y - H * max(0.08, min(0.19, base_vis))

    # Visible trunk rising cleanly up into the deep shadowed core
    trunk_pts = [
        (cx, base_y - 0.5, r_base),
        (cx + rng.uniform(-1.5, 1.5), (base_y + top_y) * 0.55, r_base * 0.62),
        (cx, top_y + H * 0.16, max(1.2, r_base * 0.28)),
    ]
    draw_trunk_with_roots(cv, trunk_pts, bark, rng, roots=3 if H > 95 else 2,
                          root_spread=0.95, root_len=0.72, fissures=1)

    if tiers is None:
        if style == "cypress":
            tiers = max(5, min(9, int(H / 20)))
        elif style == "fir":
            tiers = max(5, min(8, int(H / 24)))
        else:
            tiers = max(4, min(8, int(H / 22)))

    # Deep central dark spruce spine backing so zero awkward holes peek through the cone
    core_w = w * 0.24 * slender
    for i in range(tiers):
        f = i / max(1, tiers - 1)
        ty = skirt_bot - f * (skirt_bot - top_y - 8)
        tw = core_w * (1.0 - 0.78 * (f ** 1.05))
        cm, _ = cv.cloud_mask(cx, ty, max(3.0, tw), max(4.0, (skirt_bot - top_y) / tiers * 0.9),
                              rng=rng, style="round", bubbles=3, tips=0)
        cv.write(cm, ramp.deep)

    # Staggered bottom -> top drooping jagged serrated bough sprays!
    span = skirt_bot - top_y
    tier_h = max(9.0, span / max(1, tiers) * (1.35 if style != "larch" else 1.15))
    for i in range(tiers):
        f = i / max(1, tiers - 1)  # 0 bottom widest -> 1 top apex
        ty = skirt_bot - f * (span - tier_h * 0.42)
        if style == "cypress":
            # tall flame profile
            env = math.sin(math.pi * (f ** 0.75 * 0.85 + 0.08))
            hw = max(6.0, w * 0.32 * slender * (0.35 + 0.72 * env))
        elif style == "fir":
            hw = max(7.5, w * 0.56 * slender * ((1.0 - f) ** 0.72 + 0.08))
        elif style == "larch":
            hw = max(6.5, w * 0.46 * slender * ((1.0 - f) ** 0.80 + 0.08))
        else:  # spruce — fuller lush sweeping conical silhouette
            hw = max(7.5, w * 0.54 * slender * ((1.0 - f) ** 0.78 + 0.08))
        body = 1 if f < 0.25 else (2 if f < 0.72 else 3)
        conifer_tier_boughs(cv, cx + rng.uniform(-1.5, 1.5), ty, hw, tier_h,
                            ramp, rng, body=body, style=style, snow=snow, scale=scale)

    # Crisp pointed needle leader spire tucked seamlessly into the top tier!
    stamp_leaf(cv, cx, top_y + 15, -math.pi * 0.5, max(13.0, tier_h * 0.92),
               max(3.2, 4.4 * scale), ramp, 3, shape="needle", occl_below=False)
    stamp_leaf(cv, cx - 2.5, top_y + 16, -math.pi * 0.5 - 0.52, max(9.5, tier_h * 0.68),
               max(2.6, 3.6 * scale), ramp, 3, shape="needle", occl_below=False)
    stamp_leaf(cv, cx + 2.5, top_y + 16, -math.pi * 0.5 + 0.52, max(9.5, tier_h * 0.68),
               max(2.6, 3.6 * scale), ramp, 2, shape="needle", occl_below=False)
    if snow is not None:
        stamp_leaf(cv, cx - 0.4, top_y + 10.5, -math.pi * 0.5, max(6.8, tier_h * 0.42),
                   max(1.9, 2.3 * scale), snow, 3, shape="needle", lit_edge=True, occl_below=False)


def conifer(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
            style: str = "spruce", snow: FoliageRamp | None = None, trunks: int = 1,
            tiers: int | None = None, moss: FoliageRamp | None = None,
            slender: float = 1.0, gap: float = 0.0, k: float = 1.0,
            base_vis: float = 0.16, crown_top_pad: float = 0.03,
            shadow_ry: float | None = None, biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=18, top_extra=12, rng=rng)
    cv.shadow_rx_ratio = 0.38
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.0, w * 0.042)
    if trunks >= 2:
        _paint_single_conifer(cv, rng, cx=cv.cx - w * 0.18, base_y=cv.base_y,
                              w=w * 0.72, H=h * 0.86, ramp=ramp, bark=bark,
                              style=style, snow=snow, tiers=tiers, slender=slender,
                              base_vis=base_vis, crown_top_pad=crown_top_pad)
        _paint_single_conifer(cv, rng, cx=cv.cx + w * 0.14, base_y=cv.base_y,
                              w=w * 0.80, H=h * 0.98, ramp=ramp, bark=bark,
                              style=style, snow=snow, tiers=tiers, slender=slender,
                              base_vis=base_vis, crown_top_pad=crown_top_pad)
    else:
        _paint_single_conifer(cv, rng, cx=cv.cx, base_y=cv.base_y, w=w, H=h,
                              ramp=ramp, bark=bark, style=style, snow=snow,
                              tiers=tiers, slender=slender, base_vis=base_vis,
                              crown_top_pad=crown_top_pad)
    _finish_bark(cv, bark, rng, biome=biome, base_y=cv.base_y, top_y=cv.base_y - h * 0.46,
                 knots=0, moss=moss)
    _stamp_pinecones(
        cv, rng, bark, cx=cv.cx,
        y_lo=cv.base_y - h * 0.72, y_hi=cv.base_y - h * 0.20,
        half_w=w * 0.31, count=max(1, min(4, int(round(h / 45.0)))),
    )
    _ground_tufts(
        cv, cv.cx, cv.base_y, max(5.0, w * 0.15), rng,
        snow or FOLIAGE["taiga_spruce"], n=3,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=2,
        biome=biome, litter_ramp=ramp, litter_shape="narrow", flowers=0,
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 3. PAD PINE (6 specs: tall Scots pine with curved trunk & layered pads!)
# ---------------------------------------------------------------------------
def pad_pine(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
             snow: FoliageRamp | None = None,
             pads: Sequence[tuple[float, float, float, float, int]] | None = None,
             lean: float = 0.0, crown_top: float = 0.97, crown_bottom: float = 0.44,
             crown_w: float = 0.92, k: float = 1.0, visible_limbs: int = 4,
             top_extra: int = 9, bark_plates: int = 14, wind: float = 0.0,
             shadow_ry: float | None = None, biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=20, top_extra=top_extra, rng=rng)
    cv.shadow_rx_ratio = 0.40
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.2, w * 0.04)
    cx, base_y = cv.cx, cv.base_y
    r_base = max(3.8, min(9.5, w * 0.056))
    r_top = max(1.8, r_base * 0.36)
    sway = (lean + wind * 0.6) * w * 0.14

    trunk_pts = [
        (cx - sway * 0.18, base_y - 0.5, r_base),
        (cx + sway * 0.45 + rng.uniform(-6, 6), base_y - h * 0.36, r_base * 0.68),
        (cx - sway * 0.25 + rng.uniform(-5, 5), base_y - h * 0.66, r_base * 0.48),
        (cx + sway * 0.15, base_y - h * 0.88, r_top),
    ]
    draw_trunk_with_roots(cv, trunk_pts, bark, rng, roots=4, root_spread=1.1, fissures=2)

    if pads is None:
        cw = w * crown_w
        pad_defs = [
            (-0.34, 0.34, 0.30, 0.10, 1),
            (0.32, 0.44, 0.32, 0.11, 1),
            (-0.30, 0.58, 0.34, 0.11, 2),
            (0.28, 0.68, 0.30, 0.10, 2),
            (-0.08, 0.84, 0.36, 0.12, 3),
            (0.14, 0.91, 0.26, 0.09, 3),
        ]
        resolved = [(cx + fx * cw, base_y - h * fy, cw * rxf, h * ryf, b_t) for fx, fy, rxf, ryf, b_t in pad_defs]
    else:
        resolved = [(cx + fx * w, base_y - h * fy, w * rxf, h * ryf, b_t) for fx, fy, rxf, ryf, b_t in pads]

    # Visible crooked woody pine branches reaching out beneath each needle pad!
    for (px, py, prx, pry, b_t) in resolved:
        t_f = max(0.1, min(0.95, (base_y - py) / max(1.0, h * 0.92)))
        tx = cx + sway * 0.15 * math.sin(t_f * math.pi)
        ty = py + pry * 0.85 + 6.0
        pts = _limb_points(tx, ty, max(1.5, r_base * 0.36), px, py + pry * 0.22, 1.0, arch=0.14)
        cv.paint_tube(pts, bark, steps=6, plates=2, cracks=0, ridge=True, rng=rng)

    # Crisp layered flat needle pads built from sculpted leaf cushions + needle tips
    for (px, py, prx, pry, b_t) in resolved:
        sculpted_bough(cv, px, py, max(10.0, prx), max(6.5, pry), ramp, rng,
                       body=b_t, shape="oak", leaf_scale=0.92,
                       flat_bottom=py + pry * 0.62, ink_lip=True,
                       hero_leaves=3, highlight_cap=(b_t >= 2), recess_depth=2)
        if snow is not None and b_t >= 2:
            sculpted_bough(cv, px - 2, py - pry * 0.34, max(7.0, prx * 0.72), max(4.0, pry * 0.45),
                           snow, rng, body=3, shape="oak", leaf_scale=0.82,
                           ink_lip=False, hero_leaves=0, highlight_cap=True, recess_depth=1)
    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.74,
                 knots=1)
    _stamp_pinecones(
        cv, rng, bark, cx=cx,
        y_lo=base_y - h * 0.88, y_hi=base_y - h * 0.44,
        half_w=w * crown_w * 0.40, count=max(2, min(4, int(round(h / 60.0)))),
    )
    _ground_tufts(
        cv, cx, base_y, r_base * 1.75, rng, snow or ramp, n=3,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=2,
        biome=biome, litter_ramp=ramp, litter_shape="narrow", flowers=0,
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 4. WIND TREE (8 specs: alpine krummholz, juniper, tamarisk, coastal cypress)
# ---------------------------------------------------------------------------
def _snow_cap_bough(cv: Canvas, bm: np.ndarray, snow: FoliageRamp,
                    rng: random.Random, *, amount: float = 0.7,
                    coverage: float = 0.80) -> None:
    """Dust the exposed upper crest of a foliage bough with a crisp cel snow cap.

    Snow is painted directly onto the leaf mass (rather than as a second floating white
    bough), so the white follows the real leafy silhouette and never reads as a stack of
    lily pads.
    """
    if not bm.any() or rng.random() > coverage:
        return
    ys, xs = np.nonzero(bm)
    ya, yb = int(ys.min()), int(ys.max()) + 1
    xa, xb = int(xs.min()), int(xs.max()) + 1
    sm = bm[ya:yb, xa:xb]
    X = cv.X[ya:yb, xa:xb]
    Y = cv.Y[ya:yb, xa:xb]
    rel_y = (Y - float(ys.min())) / max(1.0, float(ys.max() - ys.min()))

    ph = rng.uniform(0.0, TAU)
    snow_line = np.clip(
        0.10 + 0.52 * amount
        + 0.055 * np.sin(X * 0.22 + ph)
        + 0.032 * np.sin(X * 0.41 + ph * 1.7),
        0.10, 0.70,
    )
    snow_m = sm & (rel_y <= snow_line)
    if not snow_m.any():
        return

    st = np.array(snow.tones, dtype=np.uint8)
    s_plane = np.full(sm.shape, 3, dtype=np.int16)
    s_plane[snow_m & (rel_y > snow_line - 0.16)] = 2
    rel_x = (X - float(xs.min())) / max(1.0, float(xs.max() - xs.min()))
    s_plane[snow_m & (rel_y < 0.25) & (rel_x < 0.64)] = 4
    lip = snow_m & ~shift_mask(snow_m, 0, -1)
    s_plane[lip] = 1

    cv.rgb[ya:yb, xa:xb][snow_m] = st[np.clip(s_plane, 0, 4)][snow_m]


def wind_tree(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
              wind_dir: int = 1, snow: FoliageRamp | None = None,
              accent: RGB | None = None, accent_count: int = 0, crown_frac: float = 0.72,
              k: float = 1.0, pad_style: str = "round", low: bool = False,
              trunk_r: float = 5.6, tiers: int = 3, trunk_h: float = 0.52,
              shadow_ry: float | None = None, style: str | None = None,
              biome: str | None = None) -> tuple:
    """Gnarled wind-shaped tree: one cohesive, asymmetric crown — NEVER stacked pads.

    Layouts are authored as overlapping back/mid/front boughs around a single crown centre.
    The windward shoulder stays compact while the leeward side streams out and droops.
    Limbs are drawn BEFORE the main boughs so only their natural fork inside the crown
    cavity shows; no bare diagonal poles ever cross the foliage.
    """
    if style is None:
        if low and pad_style == "wide":
            style = "krummholz"
        elif pad_style == "wide":
            style = "cypress"
        else:
            style = "juniper"

    # ----- species-specific crown recipes (fx, fy, rxf, ryf, tone) -------------
    # fx: + is downwind; fy: - is up. Every list is painted back -> front.
    if style == "tamarisk":
        leaf_shape, leaf_scale = "narrow", 0.80
        bark = BARK["tamarisk"]
        back = [
            (-0.28, 0.16, 0.25, 0.19, 0),
            (0.38, 0.15, 0.30, 0.19, 0),
            (-0.10, -0.20, 0.26, 0.19, 1),
            (0.24, -0.18, 0.28, 0.19, 1),
        ]
        mid = [
            (-0.32, -0.04, 0.24, 0.18, 1),
            (0.00, 0.01, 0.28, 0.22, 1),
            (0.42, 0.05, 0.27, 0.18, 2),
            (0.60, 0.16, 0.17, 0.11, 1),
        ]
        front = [
            (-0.18, 0.26, 0.24, 0.16, 2),
            (0.14, 0.25, 0.28, 0.17, 2),
            (0.44, 0.24, 0.22, 0.13, 2),
        ]
        top = [
            (-0.24, -0.33, 0.20, 0.13, 3),
            (0.32, -0.22, 0.20, 0.12, 2),
        ]
        width_frac, trunk_show = 1.00, 0.28
    elif style == "cypress":
        leaf_shape, leaf_scale = "needle", 0.94
        bark = BARK["cypress"]
        back = [
            (-0.24, 0.20, 0.32, 0.17, 0),
            (0.30, 0.22, 0.34, 0.16, 0),
            (-0.30, -0.12, 0.28, 0.17, 1),
            (0.20, -0.12, 0.30, 0.17, 1),
        ]
        mid = [
            (-0.46, 0.04, 0.25, 0.16, 1),
            (-0.12, -0.02, 0.30, 0.16, 2),
            (0.22, 0.04, 0.33, 0.18, 2),
            (0.54, 0.12, 0.20, 0.12, 1),
        ]
        front = [
            (-0.32, 0.22, 0.24, 0.14, 2),
            (0.34, 0.22, 0.25, 0.14, 2),
        ]
        top = [
            (-0.26, -0.31, 0.27, 0.15, 3),
            (0.06, -0.25, 0.28, 0.15, 3),
            (0.38, -0.18, 0.23, 0.12, 3),
        ]
        width_frac, trunk_show = 1.08, 0.33
    elif style == "krummholz":
        leaf_shape, leaf_scale = "needle", 0.82
        back = [
            (-0.24, 0.10, 0.30, 0.19, 0),
            (0.38, 0.12, 0.32, 0.17, 0),
            (-0.04, -0.16, 0.28, 0.17, 1),
            (0.28, -0.14, 0.30, 0.17, 1),
        ]
        mid = [
            (-0.30, -0.02, 0.25, 0.16, 2),
            (0.08, 0.02, 0.31, 0.19, 2),
            (0.44, 0.02, 0.29, 0.16, 2),
        ]
        front = [
            (-0.14, 0.18, 0.23, 0.14, 2),
            (0.18, 0.20, 0.27, 0.14, 2),
            (0.46, 0.16, 0.22, 0.12, 2),
        ]
        top = [
            (-0.06, -0.23, 0.26, 0.13, 3),
            (0.28, -0.26, 0.26, 0.13, 3),
        ]
        width_frac, trunk_show = 1.12, 0.20
    else:  # juniper
        leaf_shape, leaf_scale = "needle", 0.82
        back = [
            (-0.28, 0.16, 0.29, 0.21, 0),
            (0.34, 0.15, 0.30, 0.20, 0),
            (-0.10, -0.21, 0.28, 0.19, 1),
            (0.24, -0.19, 0.28, 0.19, 1),
        ]
        mid = [
            (-0.32, -0.02, 0.26, 0.19, 2),
            (0.02, 0.02, 0.29, 0.22, 2),
            (0.40, 0.03, 0.27, 0.19, 2),
            (0.55, 0.12, 0.17, 0.12, 2),
        ]
        front = [
            (-0.22, 0.25, 0.25, 0.17, 2),
            (0.14, 0.25, 0.28, 0.17, 2),
            (0.42, 0.20, 0.22, 0.15, 2),
            (0.64, 0.36, 0.17, 0.11, 2),
        ]
        top = [
            (-0.22, -0.32, 0.25, 0.16, 3),
            (0.06, -0.27, 0.25, 0.16, 3),
        ]
        width_frac, trunk_show = 1.00, 0.26

    cv = Canvas(w, h, margin=22, top_extra=10, rng=rng)
    cv.shadow_rx_ratio = 0.43
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.0, w * 0.042)
    base_y = cv.base_y

    # Crown box: top reaches ~0.95-0.98 h, bottom sits above the visible trunk.
    top_frac = 0.94 + 0.05 * max(0.0, min(1.0, (crown_frac - 0.88) / 0.08))
    if style == "cypress":
        # A Monterey cypress is a broad, flat-topped wind flag — wider and lower than a juniper.
        top_frac -= 0.075
    elif style == "krummholz":
        # A wind-pruned alpine mat hugs the ground instead of standing up as a dome.
        top_frac -= 0.090
    crown_top = base_y - h * top_frac
    crown_bot = base_y - h * trunk_show
    all_boughs = back + mid + front + top
    top_ext = max(-(fy - ryf) for _, fy, _, ryf, _ in all_boughs)
    bot_ext = max(fy + ryf for _, fy, _, ryf, _ in all_boughs)
    x_ext = (
        max(fx + rxf for fx, _, rxf, _, _ in all_boughs)
        - min(fx - rxf for fx, _, rxf, _, _ in all_boughs)
    )
    ch = max(8.0, (crown_bot - crown_top) / max(0.2, top_ext + bot_ext))
    cw = max(12.0, (w * width_frac) / max(0.4, x_ext + 0.12))
    crown_cy = crown_top + top_ext * ch
    crown_shift = {
        "krummholz": 0.100,
        "cypress": 0.060,
        "tamarisk": 0.065,
        "juniper": 0.045,
    }.get(style, 0.050)
    crown_cx = cv.cx + wind_dir * w * crown_shift

    def _bough_geom(fx: float, fy: float, rxf: float, ryf: float):
        return (
            crown_cx + wind_dir * fx * cw,
            crown_cy + fy * ch,
            max(7.0, rxf * cw),
            max(5.5, ryf * ch),
        )

    # 1) Deep shadowed foliage backdrop behind trunk and limbs
    for fx, fy, rxf, ryf, tone in back:
        bx, by, rx, ry = _bough_geom(fx, fy, rxf, ryf)
        sculpted_bough(cv, bx, by, rx, ry, ramp, rng, body=tone,
                       shape=leaf_shape, leaf_scale=leaf_scale, ink_lip=False,
                       hero_leaves=2, highlight_cap=False, recess_depth=1)

    # 2) Dark crown cavity behind the branch fork
    crotch_y = crown_cy + ch * 0.18
    crotch_x = crown_cx - wind_dir * cw * 0.09
    paint_crown_cavity(cv, crotch_x, crotch_y + ch * 0.03,
                       cw * 0.27, ch * 0.21, ramp, rng)

    # 3) Sturdy leaning trunk: planted upwind, sweeping into the crown
    base_x = crown_cx - wind_dir * cw * 0.28
    r_b = max(4.2, min(9.2, trunk_r * 1.18 * (0.94 if low else 1.0)))
    r_top = max(2.2, r_b * 0.56)
    t_pts = [
        (base_x, base_y - 0.5, r_b),
        (base_x + wind_dir * cw * 0.020, base_y - h * 0.17, r_b * 0.94),
        (base_x + wind_dir * cw * 0.105, base_y - h * 0.29, r_b * 0.78),
        (crotch_x, crotch_y, r_top),
    ]
    trunk_tone_cap = 3 if style == "tamarisk" else 4
    draw_trunk_with_roots(
        cv, t_pts, bark, rng, roots=0,
        fissures=2 if h >= 105 else 1,
        base_flare=1.30 if low else 1.34,
        tone_cap=trunk_tone_cap,
    )
    if style in ("juniper", "krummholz", "tamarisk"):
        # A low, wind-tormented second stem forking off near the foot — junipers, tamarisks
        # and alpine mats are rarely a single perfect lollipop pole.
        s0 = 0.085 if style == "juniper" else 0.045
        s1 = 0.125 if style == "juniper" else 0.075
        s2 = 0.080 if style == "juniper" else 0.040
        st = 0.230 if style == "juniper" else 0.160
        stem2 = [
            (base_x - wind_dir * cw * s0, base_y - 0.5, r_b * 0.60),
            (base_x - wind_dir * cw * s1, base_y - h * 0.14, r_b * 0.53),
            (base_x - wind_dir * cw * s2, base_y - h * 0.24, r_b * 0.39),
            (crotch_x - wind_dir * cw * st, crotch_y - ch * 0.04, r_top * 0.48),
        ]
        draw_trunk_with_roots(
            cv, stem2, bark, rng, roots=0, fissures=1,
            base_flare=1.14, tone_cap=trunk_tone_cap,
        )

    # 4) Main limbs — drawn now so the mid/front boughs bury their ends naturally
    limb_targets = mid[:3]
    for fx, fy, rxf, ryf, _ in limb_targets:
        bx, by, rx, ry = _bough_geom(fx, fy, rxf, ryf)
        lr0 = max(1.7, r_top * 0.72)
        lr1 = max(1.0, lr0 * 0.36)
        pts = _limb_points(
            crotch_x, crotch_y + ch * 0.015, lr0,
            bx - wind_dir * rx * 0.10, by - ry * 0.05, lr1, arch=0.16,
        )
        cv.paint_tube(pts, bark, steps=6, plates=1, cracks=0, ridge=True, rng=rng,
                      tone_cap=3 if fx <= 0 else 2)

    # 5) Mid / front / top boughs overlap into one continuous wind-shaped canopy
    def _paint_layer(group, *, snow_cover: float, snow_amount: float) -> None:
        for fx, fy, rxf, ryf, tone in group:
            bx, by, rx, ry = _bough_geom(fx, fy, rxf, ryf)
            bm = sculpted_bough(
                cv, bx, by, rx, ry, ramp, rng, body=tone,
                shape=leaf_shape, leaf_scale=leaf_scale,
                ink_lip=(tone >= 3),
                hero_leaves=-1 if w >= 96 else 3,
                highlight_cap=(tone >= 2), recess_depth=2,
                accent=accent, accent_count=accent_count // max(1, len(mid) + len(front))
                if accent and tone >= 2 else 0,
            )
            if snow is not None and tone >= 2:
                _snow_cap_bough(cv, bm, snow, rng, amount=snow_amount,
                                coverage=snow_cover)

    if style == "krummholz":
        _paint_layer(mid, snow_cover=0.0, snow_amount=0.0)
        _paint_layer(front, snow_cover=0.0, snow_amount=0.0)
        _paint_layer(top, snow_cover=1.0, snow_amount=0.88)
    elif snow is not None:
        _paint_layer(mid, snow_cover=0.0, snow_amount=0.0)
        _paint_layer(front, snow_cover=0.0, snow_amount=0.0)
        _paint_layer(top, snow_cover=0.98, snow_amount=0.82)
    else:
        _paint_layer(mid, snow_cover=0.0, snow_amount=0.0)
        _paint_layer(front, snow_cover=0.0, snow_amount=0.0)
        _paint_layer(top, snow_cover=0.0, snow_amount=0.0)

    # A tamarisk's leeward edge trails off into feathery plume fans
    if style == "tamarisk":
        plume_sources = [
            (mid[2], -0.05, 2),
            (mid[3], 0.30, 2),
            (front[2], 0.45, 2),
            (top[1], -0.45, 3),
        ]
        for (fx, fy, rxf, ryf, _), base_ang, base_tone in plume_sources:
            bx, by, rx, ry = _bough_geom(fx, fy, rxf, ryf)
            root_x = bx + wind_dir * rx * 0.52
            root_y = by + ry * 0.06
            for j in (-1, 0, 1):
                a = base_ang + j * 0.24
                ang = a if wind_dir > 0 else math.pi - a
                ln = max(10.0, min(20.0, rx * (0.72 + 0.07 * j)))
                wd = 2.35 if j == 0 else 1.95
                stamp_leaf(
                    cv, root_x, root_y, ang, ln, wd, ramp,
                    base_tone if j >= 0 else min(3, base_tone + 1),
                    curve=wind_dir * 0.16,
                    shape="narrow", lit_edge=True, occl_below=False,
                )

    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.52,
                 knots=1, snow=snow)
    _ground_tufts(
        cv, base_x, base_y, max(r_b * 1.65, cw * 0.23), rng, ramp, n=3,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 1), pebbles=2,
        biome=biome, litter_ramp=ramp, flowers=0,
    )
    im, meta = cv.finish(drop_specks=True)

    # The engine anchors every sprite at width/2; pad the upwind side so the visible
    # trunk foot (and its soft contact shadow) sit exactly on that anchor. Without this
    # a wind-swept crown shifts the whole tree 10-20 px off its world placement point.
    rgba = np.array(im)
    opaque = rgba[:, :, 3] == 255
    base_row = im.height - meta["base_offset_y"] - 1
    low = opaque[max(0, base_row - 2) : base_row + 1]
    ys, xs = np.nonzero(low)
    if len(xs):
        base_cx = int(round(float(xs.mean())))
        pad_l = max(0, im.width - 2 * base_cx)
        pad_r = max(0, 2 * base_cx - im.width)
        if pad_l or pad_r:
            canvas = np.zeros((im.height, im.width + pad_l + pad_r, 4), np.uint8)
            canvas[:, pad_l : pad_l + im.width] = rgba
            im = Image.fromarray(canvas, "RGBA")
            meta["width"] = im.width

    # Keep a clean 3 px transparent rim around the finished tree so the outlined
    # silhouette never kisses (or clips on) the atlas cell border.
    rim = 3
    bordered = np.zeros((im.height + 2 * rim, im.width + 2 * rim, 4), np.uint8)
    bordered[rim : rim + im.height, rim : rim + im.width] = np.array(im)
    im = Image.fromarray(bordered, "RGBA")
    meta["width"] = im.width
    meta["height"] = im.height
    meta["base_offset_y"] = int(meta["base_offset_y"]) + rim
    return im, meta


# ---------------------------------------------------------------------------
# 5. WILLOW (3 specs: graceful weeping dome + tapered foliage curtains!)
# ---------------------------------------------------------------------------
def willow(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
           moss: FoliageRamp | None = None, strands: int = 14, k: float = 1.0,
           lean: float = 0.0, shadow_ry: float | None = None,
           biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=22, top_extra=12, rng=rng)
    cv.shadow_rx_ratio = 0.46
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.6, w * 0.044)
    cx, base_y = cv.cx + lean * w * 0.06, cv.base_y
    r_b = max(4.8, min(11.0, w * 0.058))
    crown_cy = base_y - h * 0.60
    cw = w * 0.90
    ch = h * 0.44

    # 1) Back dark weeping curtains peeking behind the trunk
    n_back = max(6, strands // 2 + 1)
    for i in range(n_back):
        f = (i / max(1, n_back - 1)) * 2.0 - 1.0
        sx = cx + f * cw * 0.40 + rng.uniform(-3, 3)
        sy = crown_cy + ch * rng.uniform(0.02, 0.22)
        ln = h * rng.uniform(0.36, 0.54) * (1.0 - 0.14 * abs(f))
        willow_curtain(cv, sx, sy, ln, rng.uniform(1.8, 3.4), ramp, 0 if i % 2 else 1,
                       rng, width=rng.uniform(4.2, 5.8), drift=f * 0.22, front=False)

    # 2) Thick gnarled shaded trunk & flared roots
    t_pts = [
        (cx, base_y - 0.5, r_b),
        (cx + rng.uniform(-2.5, 2.5), (base_y + crown_cy) * 0.56, r_b * 0.80),
        (cx + lean * 4.0, crown_cy + ch * 0.18, r_b * 0.62),
    ]
    draw_trunk_with_roots(cv, t_pts, bark, rng, roots=5, root_spread=1.18, fissures=3)

    # 3) Lush billowing tall weeping crown dome (NO flat pancake!)
    dome_defs = [
        (-0.34, 0.10, 0.30, 0.28, 1),
        (0.34, 0.12, 0.30, 0.26, 1),
        (-0.22, -0.14, 0.34, 0.30, 2),
        (0.24, -0.10, 0.32, 0.28, 2),
        (-0.04, -0.28, 0.36, 0.32, 3),
        (0.10, -0.22, 0.28, 0.26, 2),
    ]
    for fx, fy, rxf, ryf, b_t in dome_defs:
        sculpted_bough(cv, cx + fx * cw, crown_cy + fy * ch, cw * rxf, ch * ryf,
                       ramp, rng, body=b_t, shape="narrow", leaf_scale=0.98,
                       ink_lip=(b_t >= 2), hero_leaves=-1, highlight_cap=(b_t >= 2))

    # 4) Front sunlit weeping curtains tucked snugly under the dome edge!
    n_front = max(7, strands // 2 + 2)
    for i in range(n_front):
        f = (i / max(1, n_front - 1)) * 2.0 - 1.0
        if abs(f) < 0.14:
            continue
        sx = cx + f * cw * 0.42 + rng.uniform(-3.0, 3.0)
        sy = crown_cy + ch * (-0.04 + 0.14 * (1.0 - abs(f))) + rng.uniform(-3.0, 4.0)
        ln = h * rng.uniform(0.30, 0.48) * (0.88 + 0.18 * math.cos(f * 1.4))
        t_c = 2 if f < 0.15 else 1
        willow_curtain(cv, sx, sy, ln, rng.uniform(2.0, 3.8), ramp, t_c,
                       rng, width=rng.uniform(4.2, 5.8), drift=f * 0.20, front=True)

    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.55,
                 knots=1, moss=moss)
    _ground_tufts(
        cv, cx, base_y, r_b * 1.75, rng, moss or ramp, n=5,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=2,
        biome=biome, litter_ramp=ramp, litter_shape="narrow",
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 6. ACACIA (5 specs: sweeping tiered flat-umbrella savanna crown!)
# ---------------------------------------------------------------------------
def acacia(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
           twin_tier: bool = False, k: float = 1.0, tiers: int = 2, canopy_w: float = 0.96,
           shadow_ry: float | None = None, trunk_h: float = 0.30,
           accent: RGB | None = None, accent_count: int = 0,
           biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=24, top_extra=10, rng=rng)
    cv.shadow_rx_ratio = 0.44
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.6, w * 0.036)
    cx, base_y = cv.cx, cv.base_y
    r_b = max(4.8, min(12.0, w * 0.052))
    crotch_y = base_y - h * max(0.28, min(0.42, trunk_h + 0.08))
    cw = w * canopy_w * 0.94

    pads = [
        (-0.34, 0.62, 0.25, 0.12, 1),
        (0.35, 0.60, 0.25, 0.12, 1),
        (-0.22, 0.72, 0.25, 0.12, 2),
        (0.24, 0.71, 0.24, 0.12, 2),
        (-0.02, 0.80, 0.29, 0.13, 3),
    ]
    if twin_tier or tiers >= 3:
        pads = [
            (-0.38, 0.54, 0.23, 0.11, 1),
            (0.38, 0.54, 0.23, 0.11, 1),
            (-0.24, 0.66, 0.25, 0.12, 2),
            (0.26, 0.65, 0.24, 0.11, 2),
            (-0.04, 0.78, 0.29, 0.13, 3),
        ]
    resolved = [(cx + fx * cw, base_y - h * fy, max(14.0, cw * rxf), max(8.0, h * ryf), b_t)
                for fx, fy, rxf, ryf, b_t in pads]

    # Deep dark underside cushions behind the sweeping limbs!
    paint_crown_cavity(cv, cx, crotch_y - h * 0.08, cw * 0.22, h * 0.12, ramp, rng)
    for (px, py, prx, pry, _) in resolved:
        sculpted_bough(cv, px, py + 2.5, prx * 0.98, pry * 0.94, ramp, rng, body=0,
                       shape="oak", leaf_scale=0.95, flat_bottom=py + pry * 0.65,
                       ink_lip=False, hero_leaves=0, highlight_cap=False, recess_depth=1)

    # Stout tapered trunk & sweeping curved diagonal limbs tucking UNDER the pads!
    t_pts = [
        (cx, base_y - 0.5, r_b),
        (cx + rng.uniform(-2.0, 2.0), (base_y + crotch_y) * 0.56, r_b * 0.78),
        (cx, crotch_y, r_b * 0.56),
    ]
    draw_trunk_with_roots(cv, t_pts, bark, rng, roots=4, root_spread=1.18, fissures=2)
    for (px, py, prx, pry, _) in resolved:
        pts = _limb_points(cx, crotch_y + 2.0, max(2.2, r_b * 0.44),
                           px * 0.86 + cx * 0.14, py + pry * 0.24, 1.3, arch=0.12)
        cv.paint_tube(pts, bark, steps=8, plates=2, cracks=0, ridge=True, rng=rng,
                      tone_cap=3 if px < cx else 2)

    # Crisp umbrella pads with gently scalloped leafy lower rims (no ruler-straight bottom cut!)
    for (px, py, prx, pry, b_t) in resolved:
        sculpted_bough(cv, px, py, prx, pry, ramp, rng, body=b_t, shape="oak",
                       leaf_scale=0.96, flat_bottom=py + pry * 0.86, ink_lip=True,
                       hero_leaves=4, highlight_cap=(b_t >= 2), recess_depth=2)

    _stamp_rim_sprigs(
        cv, rng, resolved, ramp, "oak", 0.96, cx, base_y - h * 0.68, n=3,
    )
    if accent is None:
        accent = ACCENTS["yellow_petal"]
    n_bloom = accent_count if accent_count > 0 else max(4, min(8, int(round(w * 0.045))))
    spots = [(px, py, prx, pry, b_t) for (px, py, prx, pry, b_t) in resolved if b_t >= 2]
    _stamp_blossoms(cv, rng, spots, accent, n_bloom, rmin=2.1, rmax=2.75,
                    center=ACCENTS["orange_berry"])
    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.50,
                 knots=1)
    _ground_tufts(
        cv, cx, base_y, r_b * 1.65, rng, FOLIAGE["savanna_dry"], n=4,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=3, biome=biome,
        litter_ramp=ramp, petal_colors=[accent], petals=3, flowers=0,
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 7. BAOBAB (3 specs: massive bottle trunk + compact leafy tuft crown!)
# ---------------------------------------------------------------------------
def baobab(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
           k: float = 1.0, shadow_ry: float | None = None, sparse: float = 1.0,
           accent: RGB | None = None, accent_count: int = 0,
           biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=22, top_extra=10, rng=rng)
    cv.shadow_rx_ratio = 0.46
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(4.0, w * 0.044)
    cx, base_y = cv.cx, cv.base_y
    r_b = max(10.0, min(22.0, w * 0.145))
    crotch_y = base_y - h * 0.62

    # Iconic swollen bottle trunk!
    t_pts = [
        (cx, base_y - 0.5, r_b * 1.12),
        (cx + rng.uniform(-2, 2), base_y - h * 0.24, r_b * 1.24),
        (cx - rng.uniform(-1, 2), base_y - h * 0.46, r_b * 0.96),
        (cx, crotch_y, r_b * 0.68),
    ]
    draw_trunk_with_roots(cv, t_pts, bark, rng, roots=0, fissures=2, base_flare=1.06, plates=0)
    _trunk_folds(
        cv, t_pts, bark, rng, folds=3, s0=0.12, s1=0.86,
        u_min=0.02, u_max=0.56, groove_width=2, soft=True,
    )
    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.58,
                 knots=2)

    # Thick root-like gnarly top limbs fanning into compact leaf cushions
    crown_defs = [
        (-0.34, 0.72, 0.20, 0.13, 1),
        (0.34, 0.74, 0.20, 0.13, 1),
        (-0.16, 0.84, 0.24, 0.14, 2),
        (0.18, 0.82, 0.22, 0.14, 2),
        (0.00, 0.90, 0.24, 0.13, 3),
    ]
    if sparse < 0.85:
        crown_defs = [
            (-0.34, 0.74, 0.20, 0.13, 1),
            (0.34, 0.76, 0.20, 0.13, 1),
            (0.00, 0.88, 0.23, 0.13, 3),
        ]
    for fx, fy, rxf, ryf, b_t in crown_defs:
        px = cx + fx * w
        py = base_y - h * fy
        pts = _limb_points(cx + fx * r_b * 0.6, crotch_y + 4.0, max(3.0, r_b * 0.34),
                           px, py + 4.0, 1.8, arch=0.16)
        cv.paint_tube(pts, bark, steps=7, plates=2, cracks=0, ridge=True, rng=rng)
    for fx, fy, rxf, ryf, b_t in crown_defs:
        px = cx + fx * w
        py = base_y - h * fy
        sculpted_bough(cv, px, py, max(11.0, w * rxf), max(8.0, h * ryf), ramp, rng,
                       body=b_t, shape="oak", leaf_scale=0.92, ink_lip=True,
                       hero_leaves=3, highlight_cap=(b_t >= 2), recess_depth=2)

    crown_spots = [
        (cx + fx * w, base_y - h * fy, max(11.0, w * rxf), max(8.0, h * ryf), b_t)
        for fx, fy, rxf, ryf, b_t in crown_defs
    ]
    _stamp_rim_sprigs(
        cv, rng, crown_spots, ramp, "oak", 0.92, cx, base_y - h * 0.82, n=2,
    )
    if accent is None:
        accent = ACCENTS["stem_cream"]
    n_bloom = accent_count if accent_count > 0 else 5
    spots = [s for s in crown_spots if s[4] >= 2]
    _stamp_blossoms(cv, rng, spots, accent, n_bloom, rmin=2.2, rmax=2.85,
                    center=ACCENTS["date_gold"])
    _ground_tufts(
        cv, cx, base_y, r_b * 1.3, rng, FOLIAGE["savanna_dry"], n=4,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=3, biome=biome,
        litter_ramp=ramp, petal_colors=[accent], petals=2, flowers=0,
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 8. PALM (14 specs: date palm, coconut palm, twin palm, fan palm)
# ---------------------------------------------------------------------------
def _paint_single_palm(cv: Canvas, rng: random.Random, *, bx: float, base_y: float,
                       w: float, H: float, ramp: FoliageRamp, bark: BarkRamp,
                       lean_dir: int = 1, fronds: int = 8, fruit: RGB | None = None,
                       fan: bool = False, trunk_frac: float = 0.60, frond_len: float = 0.50,
                       droop: float = 0.46) -> None:
    r_b = max(3.8, min(7.8, w * 0.044))
    r_t = max(2.6, r_b * 0.62)
    crown_x = bx + lean_dir * w * rng.uniform(0.08, 0.18)
    crown_y = base_y - H * max(0.46, min(0.72, trunk_frac))

    # Smooth S-curved palm trunk
    t_pts = [
        (bx, base_y - 0.5, r_b),
        (bx + lean_dir * w * 0.04, (base_y + crown_y) * 0.56, r_b * 0.80),
        (crown_x, crown_y + 2.0, r_t),
    ]
    draw_trunk_with_roots(cv, t_pts, bark, rng, roots=0, fissures=0, base_flare=1.22)

    # Clean curved collar rings spaced organically up the trunk!
    steps = max(7, int((base_y - crown_y) / 6.5))
    for i in range(1, steps):
        s = i / steps
        rx_c = bx + (crown_x - bx) * (s ** 1.15)
        ry_c = base_y - (base_y - crown_y) * s
        hw = r_b * (1.22 - 0.58 * s)
        for dx in range(-int(hw), int(hw) + 1):
            px = int(round(rx_c + dx))
            py = int(round(ry_c + 0.18 * (dx * dx) / max(1.0, hw)))
            if 0 <= px < cv.W and 0 <= py < cv.H and cv.op[py, px]:
                cv.rgb[py, px] = bark.shadow if dx < hw * 0.2 else bark.deep

    # A couple of tattered dry fronds hanging under the crown (skirt)
    if not fan:
        dry_len = max(14.0, w * frond_len * 0.62)
        for side in (-1, 1):
            stamp_leaf(
                cv, crown_x + side * 2.2, crown_y + 2.0,
                math.pi * 0.5 + side * rng.uniform(0.20, 0.42),
                dry_len * rng.uniform(0.50, 0.74), 1.9, bark, rng.choice((1, 2)),
                curve=side * 0.20, shape="narrow", lit_edge=True, occl_below=True,
            )

    # Radial 3/4 crown of lush arched fronds (back/lower darker, front/upper sunlit!)
    flen = max(22.0, w * frond_len * (0.94 if fan else 1.04))
    fwid = flen * (0.34 if fan else 0.28)
    angles = []
    n_fr = max(6, int(fronds))
    for i in range(n_fr):
        a = (i / n_fr) * TAU + rng.uniform(-0.14, 0.14)
        # sort back (top/sides) first -> front (drooping down) last!
        order = math.sin(a)  # -1 up/back -> +1 down/front
        angles.append((order, a))
    angles.sort(key=lambda it: it[0])

    for idx, (ord_v, ang) in enumerate(angles):
        if ord_v < -0.30:
            b_t = 0
        elif ord_v > 0.35:
            b_t = 2 if math.cos(ang) < 0.1 else 1
        else:
            b_t = 3 if math.cos(ang) < 0.15 else 2
        palm_frond(cv, rng, (crown_x, crown_y), ang, flen * rng.uniform(0.88, 1.08),
                   fwid * rng.uniform(0.90, 1.12), ramp, b_t,
                   droop=droop * (1.08 if ord_v > 0 else 0.86),
                   density=1.15 if fan else 1.0)

    # Coconuts / date clusters nestled snugly at the sunlit crown heart!
    if fruit is not None:
        fr_r = max(2.1, min(3.6, w * 0.028))
        for ox, oy in ((-5, 3), (2, 2), (5, 5), (-1, 7)):
            fx, fy = int(round(crown_x + ox)), int(round(crown_y + oy))
            if fr_r + 2 <= fx < cv.W - fr_r - 2 and fr_r + 2 <= fy < cv.H - fr_r - 2:
                _v6_stamp_fruit(cv, rng, fx, fy, fr_r * rng.uniform(0.90, 1.08), fruit)


def palm(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
         lean_dir: int = 1, fronds: int = 8, fruit: RGB | None = None,
         twin: bool = False, fan: bool = False, trunk_frac: float = 0.60,
         frond_len: float = 0.50, k: float = 1.0, droop: float = 0.46,
         shadow_ry: float | None = None, biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=24, top_extra=14, rng=rng)
    cv.shadow_rx_ratio = 0.36
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.2, w * 0.038)
    if twin:
        _paint_single_palm(cv, rng, bx=cv.cx - w * 0.14, base_y=cv.base_y,
                           w=w * 0.78, H=h * 0.84, ramp=ramp, bark=bark,
                           lean_dir=-1, fronds=max(6, fronds - 1), fruit=fruit,
                           fan=fan, trunk_frac=trunk_frac, frond_len=frond_len, droop=droop)
        _paint_single_palm(cv, rng, bx=cv.cx + w * 0.10, base_y=cv.base_y,
                           w=w * 0.88, H=h * 0.98, ramp=ramp, bark=bark,
                           lean_dir=1, fronds=fronds, fruit=fruit,
                           fan=fan, trunk_frac=trunk_frac, frond_len=frond_len, droop=droop)
    else:
        _paint_single_palm(cv, rng, bx=cv.cx - lean_dir * w * 0.06, base_y=cv.base_y,
                           w=w, H=h, ramp=ramp, bark=bark, lean_dir=lean_dir,
                           fronds=fronds, fruit=fruit, fan=fan,
                           trunk_frac=trunk_frac, frond_len=frond_len, droop=droop)
    _ground_tufts(
        cv, cv.cx, cv.base_y, max(6.5, w * 0.14), rng, ramp, n=3,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=2,
        biome=biome, litter_ramp=ramp, litter_shape="narrow",
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 9. BANANA (2 specs: clean glossy folded paddles, ZERO pepper noise!)
# ---------------------------------------------------------------------------
def banana(rng: random.Random, w: int, h: int, ramp: FoliageRamp, *, k: float = 1.0,
           leaves: int | None = None, fan: bool = False, trunk_h: float = 0.34,
           leaf_len: float = 0.60, shadow_ry: float | None = None,
           biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=22, top_extra=12, rng=rng)
    cv.shadow_rx_ratio = 0.38
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.2, w * 0.04)
    cx, base_y = cv.cx, cv.base_y
    r_b = max(4.4, min(9.0, w * 0.064))
    crown_y = base_y - h * max(0.32, min(0.46, trunk_h))

    stem_bark = BarkRamp(deep=ramp.deep, shadow=ramp.shadow, mid=ramp.mid, light=ramp.light, hi=ramp.hi)
    t_pts = [(cx, base_y - 0.5, r_b), (cx, crown_y + 2.0, r_b * 0.72)]
    cv.paint_tube(t_pts, stem_bark, steps=8, plates=0, cracks=0, ridge=True, rng=rng, tone_cap=3)
    # Overlapping curved leaf-sheath collar lines
    for y in range(int(crown_y + 5), int(base_y - 2), 6):
        hw = int(r_b * 0.85)
        for dx in range(-hw, hw + 1):
            px = int(round(cx + dx))
            py = int(round(y + abs(dx) * 0.25))
            if 0 <= px < cv.W and 0 <= py < cv.H and cv.op[py, px]:
                cv.rgb[py, px] = ramp.deep if dx > 0 else ramp.shadow

    n_lf = leaves if leaves is not None else 7
    flen = max(32.0, w * leaf_len * 0.90)
    fwid = max(10.0, flen * 0.27)
    layout = [
        (-math.pi * 0.62, 0.88, 1, 2),
        (-math.pi * 0.38, 0.88, 1, 2),
        (-math.pi * 0.88, 0.94, 2, 3),
        (-math.pi * 0.12, 0.94, 2, 3),
        (math.pi * 0.72, 0.92, 2, 3),
        (math.pi * 0.28, 0.92, 2, 3),
        (-math.pi * 0.50, 0.68, 3, 1),
    ][: max(5, min(7, n_lf))]
    for idx, (ang, l_mul, b_t, splits) in enumerate(layout):
        y_off = -3.0 if idx == len(layout) - 1 else rng.uniform(-1.5, 1.5)
        banana_leaf_blade(cv, rng, cx, crown_y + y_off, ang + rng.uniform(-0.06, 0.06),
                          flen * l_mul, fwid * rng.uniform(0.92, 1.08), ramp, b_t,
                          droop=0.22 if math.sin(ang) < 0 else 0.34, splits=splits)

    # Small ripe banana hand hanging just below the crown lip
    _stamp_banana_bunch(cv, rng, cx, crown_y + 9.0, ramp)

    _ground_tufts(
        cv, cx, base_y, r_b * 1.45, rng, ramp, n=3,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=1, biome=biome,
        litter_ramp=ramp, litter_shape="narrow",
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 10. JOSHUA TREE (3 specs: knobby desert yucca arms + spiky leaf crowns!)
# ---------------------------------------------------------------------------
def joshua(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
           arms: int = 2, k: float = 1.0, height: float = 0.90, arm_span: float = 0.36,
           bloom: bool | None = None, shadow_ry: float | None = None,
           biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=20, top_extra=12, rng=rng)
    cv.shadow_rx_ratio = 0.36
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.0, w * 0.04)
    cx, base_y = cv.cx, cv.base_y
    r_b = max(4.0, min(8.0, w * 0.056))
    fork_y = base_y - h * 0.44

    draw_trunk_with_roots(cv, [(cx, base_y - 0.5, r_b), (cx + rng.uniform(-2, 2), fork_y, r_b * 0.80)],
                          bark, rng, roots=2, root_spread=0.8, root_len=0.5, fissures=2)

    tips = [(cx + rng.uniform(-4, 4), base_y - h * height * 0.86, r_b * 0.62)]
    for i in range(max(1, arms)):
        side = -1 if i % 2 == 0 else 1
        ex = cx + side * w * arm_span * rng.uniform(0.75, 1.05)
        ey = base_y - h * rng.uniform(0.58, 0.78)
        pts = [
            (cx, fork_y + 4.0, r_b * 0.68),
            (cx + side * w * arm_span * 0.55, fork_y - 2.0, r_b * 0.58),
            (ex, ey, r_b * 0.50),
        ]
        cv.paint_tube(pts, bark, steps=8, plates=2, cracks=0, ridge=True, rng=rng)
        tips.append((ex, ey, r_b * 0.50))

    # Central leader up to the middle rosette — keeps the head attached to the fork.
    ctx, cty, ctr = tips[0]
    cv.paint_tube(
        [(cx + rng.uniform(-1.5, 1.5), fork_y + 2.0, r_b * 0.62),
         (cx + (ctx - cx) * 0.45, (fork_y + cty) * 0.55, r_b * 0.55),
         (ctx, cty + 1.0, max(1.6, ctr * 0.82))],
        bark, steps=8, plates=2, cracks=0, ridge=True, rng=rng,
    )

    # Spiky radiating yucca leaf rosettes at every arm tip!
    if bloom is None:
        bloom = arms >= 2
    dry_ramp = FOLIAGE["savanna_dry"]
    for tx, ty, tr in tips:
        # tattered dry skirt blades hanging under each rosette
        for j in range(4):
            da = math.pi * 0.5 + (j - 1.5) * 0.28 + rng.uniform(-0.10, 0.10)
            stamp_leaf(
                cv, tx + rng.uniform(-tr * 0.5, tr * 0.5), ty + tr * 0.35,
                da, rng.uniform(5.0, 8.0), 1.1, dry_ramp, rng.choice((1, 2)),
                shape="narrow", lit_edge=False, occl_below=False,
            )
        for i in range(11):
            ang = (i / 11) * TAU + rng.uniform(-0.12, 0.12)
            t = 3 if math.sin(ang) < 0 else (2 if math.cos(ang) < 0 else 1)
            stamp_leaf(cv, tx, ty, ang, rng.uniform(11.0, 16.0), 2.1, ramp, t,
                       shape="needle", occl_below=True)
        if bloom and rng.random() < 0.72:
            _stamp_flower(
                cv, rng, tx + rng.uniform(-2.0, 2.0), ty - 5.0 + rng.uniform(-1.0, 2.0),
                rng.uniform(2.0, 2.6), ACCENTS["stem_cream"], ACCENTS["date_gold"],
                petals=5, rot=rng.uniform(0, TAU), on_art=False,
            )
    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.46,
                 knots=1)
    _ground_tufts(
        cv, cx, base_y, r_b * 1.55, rng, ramp, n=1, fallen=1, pebbles=3,
        biome=biome, litter_ramp=ramp, litter_shape="narrow", flowers=0,
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 11. DEAD TREE (11 specs: sculptural gnarled lightning/marsh/driftwood!)
# ---------------------------------------------------------------------------
def dead_tree(rng: random.Random, w: int, h: int, bark: BarkRamp, *,
              style: str = "snag", snow: FoliageRamp | None = None,
              moss: FoliageRamp | None = None, k: float = 1.0, lean: float = 0.0,
              branches: int = 4, top_frac: float = 0.92, trunk_r: float = 5.6,
              width_use: float = 0.40, shadow_ry: float | None = None,
              grass: FoliageRamp | None = None, bare_ground: bool = False,
              biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=22, top_extra=10, rng=rng)
    cv.shadow_rx_ratio = 0.40
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(3.2, w * 0.04)
    cx, base_y = cv.cx, cv.base_y

    if style == "driftwood":
        pts = [
            (cx - w * 0.34, base_y - 3.0, 5.5),
            (cx - w * 0.10, base_y - 11.0, 6.2),
            (cx + w * 0.16, base_y - 8.0, 4.8),
            (cx + w * 0.36, base_y - 2.0, 2.6),
        ]
        cv.paint_tube(pts, bark, steps=10, plates=4, cracks=2, ridge=True, rng=rng)
        # A few dry splinters at the broken ends
        for ex, ey, side in ((pts[0][0], pts[0][1], -1), (pts[-1][0], pts[-1][1], 1)):
            for _ in range(2):
                stamp_leaf(
                    cv, ex + side * rng.uniform(0.0, 1.5), ey - rng.uniform(0.0, 1.8),
                    side * rng.uniform(-0.35, 0.15) - math.pi * 0.5,
                    rng.uniform(4.0, 6.8), 1.15, bark, rng.choice((1, 2)),
                    shape="narrow", lit_edge=False, occl_below=False,
                )
        _ground_tufts(
            cv, cx, base_y, w * 0.38, rng, FOLIAGE["grass_dry"], n=1, fallen=0,
            pebbles=4, biome=biome, flowers=0, cattails=0, snow_clumps=0,
        )
        return cv.finish(drop_specks=True)

    r_b = max(4.2, min(11.0, trunk_r * 1.15))
    top_y = base_y - h * max(0.76, min(0.92, top_frac))
    t_pts = [
        (cx, base_y - 0.5, r_b),
        (cx + rng.uniform(-7, 7) + lean * 8, base_y - h * 0.34, r_b * 0.72),
        (cx + rng.uniform(-8, 8) - lean * 4, base_y - h * 0.64, r_b * 0.46),
        (cx + rng.uniform(-5, 5), top_y, max(1.3, r_b * 0.22)),
    ]
    draw_trunk_with_roots(cv, t_pts, bark, rng, roots=4, root_spread=1.18, fissures=3)
    axis_samples = sorted(catmull(t_pts, 18), key=lambda p: p[1])
    axis_ys = np.array([p[1] for p in axis_samples], dtype=np.float32)
    axis_xs = np.array([p[0] for p in axis_samples], dtype=np.float32)

    def _axis_x(y: float) -> float:
        return float(np.interp(y, axis_ys, axis_xs))

    # Organic crooked gnarled dead branches & secondary twigs!
    n_b = max(4, min(7, branches + 1))
    for i in range(n_b):
        side = -1 if (i % 2 == 0) else 1
        f = 0.28 + 0.58 * (i / max(1, n_b - 1))
        oy = base_y - h * f
        ox = _axis_x(oy) + rng.uniform(-1.2, 1.2)
        blen = w * width_use * rng.uniform(0.72, 1.18) * (1.15 - 0.42 * f)
        ex = ox + side * blen
        ey = oy - h * rng.uniform(0.08, 0.20)
        mx = (ox + ex) * 0.5
        my = (oy + ey) * 0.5 + rng.uniform(-5, 6)
        br = max(1.8, r_b * (0.48 - 0.22 * f))
        cv.paint_tube([(ox, oy, br), (mx, my, br * 0.72), (ex, ey, max(1.0, br * 0.34))],
                      bark, steps=7, plates=2, cracks=0, ridge=True, rng=rng)
        # forked secondary twig
        tx = mx + side * blen * rng.uniform(0.28, 0.48)
        ty = my - h * rng.uniform(0.06, 0.14)
        cv.paint_tube([(mx, my, max(1.3, br * 0.58)), (tx, ty, 0.85)],
                      bark, steps=5, plates=0, cracks=0, ridge=False, rng=rng)
        if rng.random() < 0.72:
            tx2 = tx + side * rng.uniform(2.0, 4.5) + rng.uniform(-1.0, 1.0)
            ty2 = ty - rng.uniform(2.0, 4.5)
            tx2 = max(cx - w * 0.46, min(cx + w * 0.46, tx2))
            cv.paint_tube(
                [(mx, my, max(1.0, br * 0.50)),
                 (tx2, ty2, 0.78)],
                bark, steps=4, plates=0, cracks=0, ridge=False, rng=rng,
            )
        if moss is not None and i % 2 == 0:
            willow_curtain(cv, mx, my + 1.0, rng.uniform(12.0, 24.0), 1.6, moss, 2,
                           rng, width=2.2, front=True)

    # Splintered crown at the broken top of the snag
    top_x, top_y_point = t_pts[-1][0], t_pts[-1][1]
    for k in range(3):
        ang = -math.pi * 0.5 + (k - 1) * rng.uniform(0.22, 0.40)
        stamp_leaf(
            cv, top_x + (k - 1) * 0.9, top_y_point + 1.0, ang,
            rng.uniform(5.5, 10.0), 1.3, bark, rng.choice((1, 2)),
            shape="narrow", lit_edge=False, occl_below=False,
        )

    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.88,
                 knots=2, moss=moss, snow=snow,
                 snow_patches=6 if snow is not None else None)
    if snow is not None:
        _rime_top_edges(cv, bark, snow, rng)
    if not bare_ground:
        _ground_tufts(
            cv, cx, base_y, r_b * 1.5, rng, grass or moss, n=3, fallen=2,
            pebbles=3, biome=biome, litter_ramp=bark, litter_shape="narrow", flowers=0,
        )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 12. MANGROVE (2 specs: arched multi-depth stilt roots + layered umbrella!)
# ---------------------------------------------------------------------------
def mangrove(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
             k: float = 1.0, stilt: int = 5, aerial: int = 3,
             shadow_ry: float | None = None, accent: RGB | None = None,
             accent_count: int = 0, biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=24, top_extra=12, rng=rng)
    cv.shadow_rx_ratio = 0.46
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(4.0, w * 0.044)
    cx, base_y = cv.cx, cv.base_y
    crotch_y = base_y - h * 0.56
    r_b = max(7.0, min(14.0, w * 0.068))

    # 1) Dark canopy cavity behind the big stout trunk
    paint_crown_cavity(cv, cx, crotch_y - h * 0.08, w * 0.34, h * 0.16, ramp, rng)

    # 2) Single big stout trunk planted straight into the ground (no splayed stilt roots)
    t_pts = [
        (cx, base_y - 0.5, r_b),
        (cx + rng.uniform(-2.0, 2.0), (base_y + crotch_y) * 0.56, r_b * 0.78),
        (cx, crotch_y, r_b * 0.58),
    ]
    draw_trunk_with_roots(cv, t_pts, bark, rng, roots=0, fissures=3, base_flare=1.34)
    _trunk_folds(cv, t_pts, bark, rng, folds=3, s0=0.10, s1=0.86)
    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.52,
                 knots=1)

    # 4) Broad layered mangrove leaf-cushion umbrella + dangling aerial root tendrils
    cw = w * 0.92
    b_defs = [
        (-0.36, 0.66, 0.26, 0.16, 0),
        (0.36, 0.66, 0.26, 0.16, 0),
        (-0.24, 0.74, 0.28, 0.17, 1),
        (0.24, 0.74, 0.28, 0.17, 1),
        (0.00, 0.80, 0.30, 0.17, 2),
        (-0.18, 0.78, 0.26, 0.15, 3),
    ]
    for fx, fy, rxf, ryf, b_t in b_defs:
        px = cx + fx * cw
        py = base_y - h * fy
        if b_t <= 1:
            pts = _limb_points(cx, crotch_y + 2.0, r_b * 0.42, px, py + 4.0, 1.4, arch=0.14)
            cv.paint_tube(pts, bark, steps=6, plates=1, cracks=0, ridge=True, rng=rng)
    for _ in range(max(2, aerial)):
        ax = cx + rng.uniform(-cw * 0.36, cw * 0.36)
        ay = base_y - h * 0.62
        cv.paint_tube([(ax, ay, 1.15), (ax + rng.uniform(-2, 2), ay + h * rng.uniform(0.18, 0.34), 0.9)],
                      bark, steps=5, plates=0, cracks=0, ridge=False, rng=rng, tone_cap=2)
    for fx, fy, rxf, ryf, b_t in b_defs:
        px = cx + fx * cw
        py = base_y - h * fy
        sculpted_bough(cv, px, py, max(14.0, cw * rxf), max(10.0, h * ryf), ramp, rng,
                       body=b_t, shape="oak", leaf_scale=0.96, flat_bottom=py + h * ryf * 0.88,
                       ink_lip=(b_t >= 2), hero_leaves=4, highlight_cap=(b_t >= 2), recess_depth=2)

    if accent is None:
        accent = ACCENTS["stem_cream"]
    n_bloom = accent_count if accent_count > 0 else 6
    all_spots = [(cx + fx * cw, base_y - h * fy, max(14.0, cw * rxf), max(10.0, h * ryf), b_t)
                 for fx, fy, rxf, ryf, b_t in b_defs]
    _stamp_rim_sprigs(
        cv, rng, all_spots, ramp, "oak", 0.96, cx, base_y - h * 0.74, n=2,
    )
    spots = [s for s in all_spots if s[4] >= 2]
    _stamp_blossoms(cv, rng, spots, accent, n_bloom, rmin=2.0, rmax=2.6,
                    center=ACCENTS["date_gold"])
    _ground_tufts(
        cv, cx, base_y, w * 0.28, rng, ramp, n=4,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 2), pebbles=2, biome=biome,
        litter_ramp=ramp, litter_shape="narrow", petal_colors=[accent], petals=2,
    )
    return cv.finish(drop_specks=True)


# ---------------------------------------------------------------------------
# 13. RAINFOREST GIANT (5 specs: emergent kapok & buttressed strangler fig!)
# ---------------------------------------------------------------------------
def rainforest_giant(rng: random.Random, w: int, h: int, ramp: FoliageRamp, bark: BarkRamp, *,
                     moss: FoliageRamp | None = None, style: str = "kapok", k: float = 1.0,
                     vines: int = 3, buttress: float = 1.25,
                     shadow_ry: float | None = None, accent: RGB | None = None,
                     accent_count: int = 0, biome: str | None = None) -> tuple:
    cv = Canvas(w, h, margin=24, top_extra=12, rng=rng)
    cv.shadow_rx_ratio = 0.44
    cv.shadow_ry = shadow_ry if shadow_ry is not None else max(4.0, w * 0.044)
    cx, base_y = cv.cx, cv.base_y
    r_b = max(7.2, min(15.0, w * 0.072))
    crotch_y = base_y - h * (0.54 if style == "kapok" else 0.48)
    cw = w * 1.04

    # Towering buttressed trunk
    t_pts = [
        (cx, base_y - 0.5, r_b),
        (cx + rng.uniform(-2.5, 2.5), (base_y + crotch_y) * 0.55, r_b * 0.72),
        (cx, crotch_y, r_b * 0.54),
    ]
    draw_trunk_with_roots(cv, t_pts, bark, rng, roots=0, fissures=3, plates=7)
    _trunk_folds(cv, t_pts, bark, rng, folds=5, s0=0.06, s1=0.92)
    _finish_bark(cv, bark, rng, biome=biome, base_y=base_y, top_y=base_y - h * 0.54,
                 knots=1, moss=moss)

    # Dark shadowed foliage cavity behind the giant limbs
    paint_crown_cavity(cv, cx, crotch_y - h * 0.06, cw * 0.36, h * 0.16, ramp, rng)

    boughs = [
        (-0.38, 0.64, 0.30, 0.17, 0),
        (0.38, 0.64, 0.30, 0.17, 0),
        (-0.26, 0.72, 0.32, 0.17, 1),
        (0.28, 0.70, 0.30, 0.16, 1),
        (-0.08, 0.79, 0.36, 0.17, 2),
        (0.18, 0.77, 0.30, 0.15, 2),
        (-0.22, 0.76, 0.28, 0.14, 3),
    ]
    # Sweeping thick limbs reaching up into the emergent crown
    for fx, fy, rxf, ryf, b_t in boughs[:4]:
        px = cx + fx * cw
        py = base_y - h * fy
        pts = _limb_points(cx, crotch_y + 4.0, r_b * 0.44, px, py + 5.0, 1.8, arch=0.16)
        cv.paint_tube(pts, bark, steps=7, plates=2, cracks=0, ridge=True, rng=rng)

    # Hanging mossy jungle vines
    vr = moss or ramp
    for i in range(max(2, vines)):
        vx = cx + rng.uniform(-cw * 0.38, cw * 0.38)
        vy = base_y - h * 0.66
        willow_curtain(cv, vx, vy, h * rng.uniform(0.18, 0.32), 2.2, vr, 1 if i % 2 else 2,
                       rng, width=2.4, front=False)

    # Crisp layered rainforest crown cushions
    for fx, fy, rxf, ryf, b_t in boughs:
        px = cx + fx * cw
        py = base_y - h * fy
        sculpted_bough(cv, px, py, max(16.0, cw * rxf), max(11.0, h * ryf), ramp, rng,
                       body=b_t, shape="oak", leaf_scale=1.02, ink_lip=(b_t >= 2),
                       hero_leaves=4, highlight_cap=(b_t >= 2), recess_depth=2)

    if accent is None and style == "kapok":
        accent = ACCENTS["pink_petal"]
    all_spots = [
        (cx + fx * cw, base_y - h * fy, max(16.0, cw * rxf), max(11.0, h * ryf), b_t)
        for fx, fy, rxf, ryf, b_t in boughs
    ]
    _stamp_rim_sprigs(
        cv, rng, all_spots, ramp, "oak", 1.02, cx, base_y - h * 0.72, n=3,
    )
    if accent is not None:
        n_bloom = accent_count if accent_count > 0 else max(6, min(9, int(round(w * 0.048))))
        spots = [s for s in all_spots if s[4] >= 2]
        _stamp_blossoms(cv, rng, spots, accent, n_bloom, rmin=2.3, rmax=2.95,
                        center=ACCENTS["date_gold"])
    if style == "fig":
        # 3 cauliflorous figs clustered at one trunk node (not beads evenly up the bark)
        fig_y = base_y - h * 0.34
        for dx, dy, fcol in (
            (-2.7, 0.8, ACCENTS["purple_berry"]),
            (0.3, -1.3, ACCENTS["red_berry"]),
            (2.4, 0.7, ACCENTS["purple_berry"]),
        ):
            _v6_stamp_fruit(cv, rng, cx + dx, fig_y + dy,
                            rng.uniform(1.55, 1.85), fcol)

    _ground_tufts(
        cv, cx, base_y, r_b * 1.65, rng, vr, n=5,
        fallen=_BIOME_LITTER_AUTO.get(biome or "", 3), pebbles=2, biome=biome,
        litter_ramp=ramp, petal_colors=[accent] if accent is not None else None,
        petals=3 if accent is not None else 0,
        flowers=0 if accent is not None else None,
    )
    return cv.finish(drop_specks=True)
