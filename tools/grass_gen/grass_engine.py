"""G1 grass sprite raster engine.

A small numpy/Pillow toolkit tuned for grass only: crisp integer-pixel blades with
a lit left edge, body tone and shaded right edge; flat 5-tone ramps; one warm-umber
ink outline; a soft contact shadow made of the project's fixed shadow RGB. No
anti-aliasing, no dithering, no semi-transparent art pixels.
"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass
from typing import Iterable, Sequence

import numpy as np
from PIL import Image

from grass_palettes import (
    INK,
    SHADOW_ALPHAS,
    SHADOW_RGB,
    GrassPalette,
    GrassRamp,
    RGB,
)


def shift_mask(m: np.ndarray, dx: int, dy: int) -> np.ndarray:
    out = np.zeros_like(m)
    h, w = m.shape
    ys0, ys1 = max(0, -dy), min(h, h - dy)
    xs0, xs1 = max(0, -dx), min(w, w - dx)
    if ys0 < ys1 and xs0 < xs1:
        out[ys0 + dy : ys1 + dy, xs0 + dx : xs1 + dx] = m[ys0:ys1, xs0:xs1]
    return out


def dilate4(m: np.ndarray) -> np.ndarray:
    return shift_mask(m, 1, 0) | shift_mask(m, -1, 0) | shift_mask(m, 0, 1) | shift_mask(m, 0, -1) | m


def _pack(rgb: RGB) -> int:
    return (int(rgb[0]) << 16) | (int(rgb[1]) << 8) | int(rgb[2])


@dataclass
class SpriteInfo:
    width: int
    height: int
    base_offset_y: int
    colors: int
    contact_ok: bool


class Canvas:
    """RGBA pixel canvas with deferred 1 px ink outline and contact shadow."""

    def __init__(self, w: int, h: int, *, margin: int = 10, bottom: int = 5, top_extra: int = 4):
        self.w = w
        self.h = h
        self.margin = margin
        self.W = w + 2 * margin
        self.H = h + margin + bottom + top_extra
        self.cx = margin + w / 2.0
        self.base_y = margin + top_extra + h - 1
        self.rgb = np.zeros((self.H, self.W, 3), np.uint8)
        self.op = np.zeros((self.H, self.W), bool)
        self.Y, self.X = np.mgrid[0 : self.H, 0 : self.W].astype(np.float32)
        self.shadow_rx_ratio = 0.40
        self.shadow_ry = 2.6
        self.shadow_strength = 1.0
        self.shadow_cx: float | None = None
        self.shadow_min_rx = 5.0

    # -- primitives ---------------------------------------------------------
    def write(self, mask: np.ndarray, color: RGB) -> None:
        if not mask.any():
            return
        self.rgb[mask] = color
        self.op |= mask

    def put(self, x: int, y: int, color: RGB) -> None:
        if 0 <= x < self.W and 0 <= y < self.H:
            self.rgb[y, x] = color
            self.op[y, x] = True

    def col_at(self, x: int, y: int) -> RGB | None:
        if 0 <= x < self.W and 0 <= y < self.H and self.op[y, x]:
            return tuple(int(v) for v in self.rgb[y, x])  # type: ignore[return-value]
        return None

    def darken_ramp(self, mask: np.ndarray, ramp: GrassRamp, steps: int = 1) -> None:
        """Step ramp-coloured pixels in ``mask`` down their own ramp (never below deep)."""
        m = mask & self.op
        if not m.any():
            return
        lookup = {_pack(c): i for i, c in enumerate(ramp.tones)}
        ys, xs = np.nonzero(m)
        for y, x in zip(ys.tolist(), xs.tolist()):
            idx = lookup.get(_pack(tuple(int(v) for v in self.rgb[y, x])))
            if idx is not None:
                self.rgb[y, x] = ramp.tones[max(0, idx - steps)]

    def finish(
        self,
        *,
        ink: RGB = INK,
        outline: bool = True,
        shadow: bool = True,
        outline_ymax: int | None = None,
    ) -> tuple[Image.Image, SpriteInfo]:
        rgb = self.rgb.copy()
        op = self.op.copy()
        H, W = self.H, self.W
        # base line is the lowest art row: nothing is allowed below it
        op[self.base_y + 1 :, :] = False
        ymax = self.base_y if outline_ymax is None else outline_ymax
        if outline:
            ring = np.zeros((H, W), bool)
            ring[1:, :] |= op[:-1, :]
            ring[:-1, :] |= op[1:, :]
            ring[:, 1:] |= op[:, :-1]
            ring[:, :-1] |= op[:, 1:]
            ys, xs = np.mgrid[0:H, 0:W]
            ring &= ~op & (ys <= ymax)
            rgb[ring] = ink
            op |= ring

        ay, ax = np.nonzero(op)
        if len(ax) == 0:
            im = Image.new("RGBA", (24, 24), (0, 0, 0, 0))
            return im, SpriteInfo(24, 24, 2, 0, False)

        art_left, art_right = int(ax.min()), int(ax.max())
        art_top = int(ay.min())
        base = self.base_y
        low = op[max(0, base - 2) : base + 1, :]
        _, lx = np.nonzero(low)
        bcx = float(lx.mean()) if len(lx) else (art_left + art_right) * 0.5
        if self.shadow_cx is not None:
            bcx = self.shadow_cx

        shadow_a = np.zeros((H, W), np.uint8)
        if shadow:
            srx = max(self.shadow_min_rx, (art_right - art_left + 1) * self.shadow_rx_ratio)
            sry = self.shadow_ry
            scy = base + 1.0
            yy, xx = np.mgrid[0:H, 0:W]
            d2 = ((xx - bcx) / srx) ** 2 + ((yy - scy) / sry) ** 2
            al = SHADOW_ALPHAS
            shadow_a = np.where(d2 <= 0.34, al[0], np.where(d2 <= 0.72, al[1], np.where(d2 <= 1.0, al[2], 0))).astype(
                np.uint8
            )
            if self.shadow_strength != 1.0:
                shadow_a = np.clip(shadow_a.astype(np.float32) * self.shadow_strength, 1, 255).astype(np.uint8)
            shadow_a[op] = 0

        sy, sx = np.nonzero(shadow_a > 0)
        if len(sx):
            left = min(art_left, int(sx.min()))
            right = max(art_right, int(sx.max()))
            bottom = max(int(ay.max()), int(sy.max()))
        else:
            left, right, bottom = art_left, art_right, int(ay.max())
        top = max(0, art_top - 1)
        left = max(0, left - 1)
        right = min(W - 1, right + 1)
        bottom = min(H - 1, bottom + 1)

        ch = bottom - top + 1
        cw = right - left + 1
        out = np.zeros((ch, cw, 4), np.uint8)
        sub_op = op[top : bottom + 1, left : right + 1]
        out[sub_op, :3] = rgb[top : bottom + 1, left : right + 1][sub_op]
        out[sub_op, 3] = 255
        sub_sh = shadow_a[top : bottom + 1, left : right + 1] > 0
        only_sh = sub_sh & ~sub_op
        if only_sh.any():
            out[only_sh, 0] = SHADOW_RGB[0]
            out[only_sh, 1] = SHADOW_RGB[1]
            out[only_sh, 2] = SHADOW_RGB[2]
            out[only_sh, 3] = shadow_a[top : bottom + 1, left : right + 1][only_sh]

        im = Image.fromarray(out, "RGBA")
        base_offset = bottom - base
        contact_row = ch - base_offset - 1
        contact_ok = bool(sub_op[contact_row].any()) if 0 <= contact_row < ch else False
        colors = len(np.unique(out[sub_op, :3].reshape(-1, 3), axis=0)) if sub_op.any() else 0
        return im, SpriteInfo(cw, ch, int(base_offset), int(colors), contact_ok)


# ---------------------------------------------------------------------------
# Blades, pads, seeds and clover
# ---------------------------------------------------------------------------
def tone(ramp: GrassRamp, i: int) -> RGB:
    return ramp.tones[max(0, min(4, i))]


def blade_halfwidth(t: float, half_w: float) -> float:
    """Widest near the lower third, then distinctly tapering to a pointed 1 px tip."""
    swell = 0.70 + 0.36 * math.sin(math.pi * min(1.0, t * 0.90))
    taper = 1.0 - t**1.35
    return half_w * swell * taper + 0.08


def draw_blade(
    cv: Canvas,
    base_x: float,
    base_y: float,
    height: float,
    lean: float,
    curve: float,
    half_w: float,
    ramp: GrassRamp,
    base_tone: int,
    *,
    tip_boost: int = 2,
    base_shade: int = 1,
    occlude: bool = True,
    surface_tone: int | None = None,
) -> np.ndarray | None:
    """Draw one crisp grass blade as integer columns.

    The blade is a vertical fan of pixel spans along a curved centreline. Each span
    gets a lit left column, body tone, and shaded right column; the top rows gain
    ``tip_boost`` ramp steps (warm sunlit tip). ``surface_tone`` overrides the ramp
    index for 1 px seed stalks / special blades.
    """
    h = max(2, int(round(height)))
    mask = np.zeros((cv.H, cv.W), bool)
    cols_for_row: list[tuple[int, int, int]] = []
    prev_span: tuple[int, int] | None = None
    for row in range(h):
        t = row / max(1, h - 1)  # 0 at base, 1 at tip
        y = int(round(base_y)) - row
        if y < 0 or y >= cv.H:
            continue
        cxf = base_x + lean * t + curve * (t * t)
        hw = blade_halfwidth(t, half_w)
        xl = int(math.ceil(cxf - hw - 0.10))
        xr = int(math.floor(cxf + hw + 0.10))
        if xr < xl:
            xr = xl = int(round(cxf))
        xl = max(1, xl)
        xr = min(cv.W - 2, xr)
        if xr < xl:
            continue
        # A 1 px tip must stay 4-connected to the row below or the ink outline
        # pinches it off into a floating cap. Once the tip narrows to one column,
        # hold that column (and if the centre stepped outside the row below,
        # pull it back into the overlap).
        if prev_span is not None:
            pl, pr = prev_span
            if xr == xl:
                if pl == pr:
                    xl = xr = pl
                else:
                    xl = xr = min(max(xl, pl), pr)
            elif pl == pr:
                # widen back out of a 1 px section: make sure spans touch
                if xl > pr + 1:
                    xl = pr + 1
                if xr < pl - 1:
                    xr = pl - 1
        prev_span = (xl, xr)
        cols_for_row.append((y, xl, xr))

    old_op = cv.op.copy()
    for y, xl, xr in cols_for_row:
        t = (int(round(base_y)) - y) / max(1, h - 1)
        if surface_tone is not None:
            row_tone = surface_tone
        else:
            row_tone = base_tone
            if t > 0.62:
                row_tone += 1 if tip_boost >= 1 else 0
            if t > 0.82:
                row_tone += 1 if tip_boost >= 2 else 0
            if t < 0.12:
                row_tone -= base_shade
        n = xr - xl + 1
        if surface_tone is not None or n == 1:
            cols = [row_tone] * n
        elif n == 2:
            cols = [row_tone + 1, row_tone]
        else:
            cols = [row_tone + 1] + [row_tone] * (n - 2) + [row_tone - 1]
        for i, x in enumerate(range(xl, xr + 1)):
            cv.rgb[y, x] = tone(ramp, cols[i])
            cv.op[y, x] = True
            mask[y, x] = True

    if occlude and mask.any():
        # 1 px occlusion seam on already-drawn art immediately right / below this blade
        seam = (shift_mask(mask, 1, 0) | shift_mask(mask, 0, 1)) & ~mask
        cv.darken_ramp(seam & old_op, ramp, 1)
    return mask if mask.any() else None


def draw_pad(
    cv: Canvas,
    cx: float,
    base_y: int,
    half_w: float,
    ramp: GrassRamp,
    rng: random.Random,
) -> None:
    """Low ragged dark root pad under a tuft (hidden where blades emerge)."""
    xl = int(round(cx - half_w))
    xr = int(round(cx + half_w))
    deep, shadow = ramp.deep, ramp.shadow
    # bottom row: solid mostly, ragged last pixel removed at the ends
    for x in range(xl, xr + 1):
        if (x == xl or x == xr) and rng.random() < 0.35:
            continue
        if 0 <= x < cv.W:
            cv.put(x, base_y, deep)
    # second row: shorter, broken, with shadow on top-left
    for x in range(xl + 1, xr):
        if rng.random() < 0.22:
            continue
        y = base_y - 1
        if 0 <= x < cv.W and 0 <= y < cv.H:
            cv.put(x, y, deep if rng.random() < 0.30 else shadow)
    # tiny lit rim pixels on the upper-left pad shoulder
    for x in (xl + 1, xl + 2):
        y = base_y - 2
        if 0 <= x < cv.W and 0 <= y < cv.H and rng.random() < 0.6:
            cv.put(x, y, shadow)


def draw_grain(
    cv: Canvas,
    gx: int,
    gy: int,
    pal: GrassPalette,
    ramp: GrassRamp,
    *,
    size: int = 1,
    bright: bool = False,
) -> None:
    """One oat-like seed kernel: 3 columns x 3 rows, lit upper-left."""
    hi = pal.seed_hi
    mid = pal.seed_mid
    shadow = pal.seed_shadow
    if bright:
        hi, mid = mix(hi, (255, 250, 232), 0.30), mix(mid, (255, 244, 216), 0.16)
    yy, xx = np.mgrid[0 : cv.H, 0 : cv.W]
    mask = ((xx - gx) / (1.35 + 0.35 * size)) ** 2 + ((yy - gy) / (1.65 + 0.45 * size)) ** 2 <= 1.0
    if not mask.any():
        return
    cv.write(mask, mid)
    hi_mask = mask & (((xx - (gx - 0.7)) / 0.95) ** 2 + ((yy - (gy - 0.7)) / 1.20) ** 2 <= 1.0)
    cv.write(hi_mask, hi)
    sh_mask = mask & (((xx - (gx + 0.9)) / 0.80) ** 2 + ((yy - (gy + 0.9)) / 1.10) ** 2 <= 1.0)
    cv.write(sh_mask, shadow)
    # awn / bract tick above the grain adds the grass-seed read
    if gy - 2 >= 0 and 0 <= gx < cv.W:
        cv.put(gx, gy - 2, ramp.light)
    if gy - 3 >= 0 and 0 <= gx + 1 < cv.W:
        cv.put(gx + 1, gy - 3, ramp.light)


def draw_seed_stalk(
    cv: Canvas,
    base_x: float,
    base_y: float,
    height: float,
    lean: float,
    curve: float,
    ramp: GrassRamp,
    pal: GrassPalette,
    *,
    grains: int = 2,
    grain_dir: int = 1,
    dim: bool = False,
) -> None:
    """Thin curved stalk ending in a small stack of kernels."""
    top_x = base_x + lean + curve
    top_y = base_y - height
    stalk_tone = 1 if dim else 2
    draw_blade(
        cv,
        base_x,
        base_y,
        height,
        lean,
        curve,
        0.48,
        ramp,
        stalk_tone,
        tip_boost=0,
        base_shade=1,
        occlude=True,
        surface_tone=None,
    )
    for j in range(grains):
        gy = int(round(top_y + 2 + j * 3.0)) - (grains - 1) * 2
        gx = int(round(top_x + grain_dir * (0.6 + 0.8 * (j % 2)))) - (1 if j == 0 else 0) * grain_dir
        draw_grain(cv, gx, gy, pal, ramp, size=0 if dim else 1, bright=not dim)


def draw_clover_leaf(
    cv: Canvas,
    cx: float,
    cy: float,
    ramp: GrassRamp,
    *,
    scale: float = 1.0,
    base_tone: int = 2,
    stems: bool = True,
    stem_tone: int = 1,
) -> None:
    """Top-down trefoil: three rounded leaflets with a lit upper-left lobe."""
    if stems:
        for yy in range(int(round(cy)) + 1, cv.base_y + 1):
            x = int(round(cx)) + (1 if yy > cy + 3 else 0)
            if 0 <= x < cv.W and 0 <= yy < cv.H:
                cv.put(x, yy, tone(ramp, stem_tone))
    yy, xx = np.mgrid[0 : cv.H, 0 : cv.W]
    off = 1.65 * scale
    ry = 1.55 * scale
    rx = 1.65 * scale
    centers = [(cx, cy - off), (cx - off, cy + off * 0.62), (cx + off, cy + off * 0.62)]
    whole = np.zeros_like(cv.op)
    for lx, ly in centers:
        m = ((xx - lx) / rx) ** 2 + ((yy - ly) / ry) ** 2 <= 1.0
        whole |= m
    if not whole.any():
        return
    old = cv.op.copy()
    cv.write(whole, tone(ramp, base_tone))
    for lx, ly in centers:
        m = ((xx - lx) / rx) ** 2 + ((yy - ly) / ry) ** 2 <= 1.0
        cv.write(m, tone(ramp, base_tone))
        hi = m & (((xx - (lx - 0.65 * scale)) / (0.85 * scale)) ** 2 + ((yy - (ly - 0.65 * scale)) / (0.80 * scale)) ** 2 <= 1.0)
        cv.write(hi, tone(ramp, base_tone + 1))
        sh = m & (((xx - (lx + 0.8 * scale)) / (0.75 * scale)) ** 2 + ((yy - (ly + 0.7 * scale)) / (0.70 * scale)) ** 2 <= 1.0)
        cv.write(sh, tone(ramp, base_tone - 1))
    # dark seam under the whole trefoil on existing art
    seam = shift_mask(whole, 0, 1) & ~whole
    cv.darken_ramp(seam & old, ramp, 1)


def draw_tiny_flower(
    cv: Canvas,
    x: int,
    y: int,
    pal: GrassPalette,
    ramp: GrassRamp,
    *,
    petals: str = "white",
    style: int = 0,
) -> None:
    """A 3-5 px flower cluster: stem + 4 petals around a warm eye."""
    petal = pal.flower_petal if petals == "white" else pal.accent_petal
    center = pal.flower_center
    if style == 0:
        # 3 px blossom (four petals + eye)
        for dx, dy in ((0, -1), (-1, 0), (1, 0), (0, 1)):
            if 0 <= x + dx < cv.W and 0 <= y + dy < cv.H:
                cv.put(x + dx, y + dy, petal)
        if 0 <= x < cv.W and 0 <= y < cv.H:
            cv.put(x, y, center)
        # a shaded lower-right petal corner
        if 0 <= x + 1 < cv.W and 0 <= y + 1 < cv.H:
            cv.put(x + 1, y + 1, mix(petal, ramp.shadow, 0.55))
    else:
        # 5 px daisy
        for dx, dy in ((0, -1), (-1, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (1, 1), (0, 1)):
            if 0 <= x + dx < cv.W and 0 <= y + dy < cv.H:
                cv.put(x + dx, y + dy, petal)
        for dx, dy in ((0, -2), (0, 2)) if style == 2 else ():
            if 0 <= x + dx < cv.W and 0 <= y + dy < cv.H:
                cv.put(x + dx, y + dy, petal)
        cv.put(x, y, center)
        # petal shadows bottom-right
        for dx, dy in ((1, 1), (0, 1), (1, 0)):
            if 0 <= x + dx < cv.W and 0 <= y + dy < cv.H and (x + dx, y + dy) != (x, y):
                cv.put(x + dx, y + dy, mix(petal, ramp.shadow, 0.42))


def draw_flower_stem(cv: Canvas, base_x: int, base_y: int, top_x: int, top_y: int, ramp: GrassRamp, tone_idx: int = 1) -> None:
    """1 px slightly bowed stem from base to a flower head."""
    h = max(1, base_y - top_y)
    for i in range(h + 1):
        t = i / h
        x = int(round(base_x + (top_x - base_x) * t + 0.5 * math.sin(math.pi * t)))
        y = base_y - i
        if 0 <= x < cv.W and 0 <= y < cv.H:
            cv.put(x, y, tone(ramp, tone_idx))


def mix(a: RGB, b: RGB, t: float) -> RGB:
    t = max(0.0, min(1.0, t))
    return (
        int(round(a[0] + (b[0] - a[0]) * t)),
        int(round(a[1] + (b[1] - a[1]) * t)),
        int(round(a[2] + (b[2] - a[2]) * t)),
    )
