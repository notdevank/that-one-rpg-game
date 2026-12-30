"""V4.2 Hand-Crafted 16-bit Pixel-Art Flora Engine.

Upgraded from V4 pilot side-by-side review against reference sprites:
- Crisp 1px warm-umber outline (#281c0d) on every discrete layer & overlapping leaf seam
- ZERO smiley-face horizontal arcs! Foliage interiors use organic serrated color-band
  transitions + staggered 2–3px jagged pixel-leaf cluster pockets (reads as real leaves!)
- Clean hand-traced continuous vertical bark cracks (no noisy speckling) + curved bottle
  bulges + gnarled clawed roots fanning wide with crisp transparent air gaps
- True scalloped evergreen frond skirts, arching high palm fronds, and grounded shrubs
"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass
from typing import Sequence

from PIL import Image

from palettes_v3 import ACCENTS, BarkRamp, FoliageRamp, RGB

INK: RGB = (40, 28, 13)
SHADOW_RGB: RGB = (12, 18, 28)


class Layer:
    """Crisp integer pixel buffer (0/255 alpha only — zero anti-aliasing)."""

    __slots__ = ("w", "h", "px")

    def __init__(self, w: int, h: int) -> None:
        self.w = w
        self.h = h
        self.px: list[RGB | None] = [None] * (w * h)

    def in_bounds(self, x: int, y: int) -> bool:
        return 0 <= x < self.w and 0 <= y < self.h

    def get(self, x: int, y: int) -> RGB | None:
        if 0 <= x < self.w and 0 <= y < self.h:
            return self.px[y * self.w + x]
        return None

    def set(self, x: int, y: int, col: RGB | None) -> None:
        if 0 <= x < self.w and 0 <= y < self.h:
            self.px[y * self.w + x] = col

    def filled(self, x: int, y: int) -> bool:
        return 0 <= x < self.w and 0 <= y < self.h and self.px[y * self.w + x] is not None

    def outline(self, color: RGB = INK, *, eight_way: bool = False) -> None:
        w, h, px = self.w, self.h, self.px
        dirs = [(-1, 0), (1, 0), (0, -1), (0, 1)]
        if eight_way:
            dirs += [(-1, -1), (1, -1), (-1, 1), (1, 1)]
        to_set: list[int] = []
        for y in range(h):
            row = y * w
            for x in range(w):
                if px[row + x] is not None:
                    continue
                for dx, dy in dirs:
                    nx, ny = x + dx, y + dy
                    if 0 <= nx < w and 0 <= ny < h and px[ny * w + nx] is not None:
                        to_set.append(row + x)
                        break
        for idx in to_set:
            px[idx] = color

    def composite(
        self,
        src: "Layer",
        *,
        cast_shadow_below: int = 0,
        shadow_color: RGB = INK,
    ) -> None:
        w, h = self.w, self.h
        dst_px, src_px = self.px, src.px
        if cast_shadow_below > 0:
            for y in range(h):
                row = y * w
                for x in range(w):
                    sc = src_px[row + x]
                    if sc is not None and sc != INK:
                        for dy in range(1, cast_shadow_below + 1):
                            ny = y + dy
                            if ny < h and dst_px[ny * w + x] is not None and src_px[ny * w + x] is None:
                                if dst_px[ny * w + x] != INK:
                                    dst_px[ny * w + x] = shadow_color
        for i, col in enumerate(src_px):
            if col is not None:
                dst_px[i] = col

    def composite_under(self, src: "Layer") -> None:
        dst_px, src_px = self.px, src.px
        for i, col in enumerate(src_px):
            if col is not None and dst_px[i] is None:
                dst_px[i] = col

    def to_image(
        self,
        *,
        shadow_rx_ratio: float = 0.36,
        shadow_ry: int = 3,
        shadow_bottom_pad: int = 2,
    ) -> tuple[Image.Image, dict[str, int]]:
        w, h, px = self.w, self.h, self.px
        min_x, max_x, min_y, max_y = w, -1, h, -1
        colors: set[RGB] = set()
        for y in range(h):
            row = y * w
            for x in range(w):
                col = px[row + x]
                if col is not None:
                    if x < min_x:
                        min_x = x
                    if x > max_x:
                        max_x = x
                    if y < min_y:
                        min_y = y
                    if y > max_y:
                        max_y = y
                    colors.add(col)

        if max_x < 0:
            im = Image.new("RGBA", (24, 24), (0, 0, 0, 0))
            return im, {"width": 24, "height": 24, "base_offset_y": 2, "colors": 0}

        base_y = max_y
        xs = [x for x in range(w) if px[base_y * w + x] is not None]
        if base_y > 0:
            xs += [x for x in range(w) if px[(base_y - 1) * w + x] is not None]
        scx = sum(xs) / max(1, len(xs)) if xs else (min_x + max_x) * 0.5

        img = Image.new("RGBA", (w, h + shadow_bottom_pad + 2), (0, 0, 0, 0))
        srx = max(5.0, (max_x - min_x + 1) * shadow_rx_ratio)
        sry = max(2.0, float(shadow_ry))
        scy = base_y + 1.0
        for y in range(int(scy - sry - 1), int(scy + sry + 2)):
            if not (0 <= y < img.height):
                continue
            for x in range(int(scx - srx - 1), int(scx + srx + 2)):
                if not (0 <= x < img.width):
                    continue
                d2 = ((x - scx) / srx) ** 2 + ((y - scy) / sry) ** 2
                if d2 <= 0.36:
                    a = 104
                elif d2 <= 0.72:
                    a = 68
                elif d2 <= 1.02:
                    a = 38
                else:
                    continue
                img.putpixel((x, y), (*SHADOW_RGB, a))

        for y in range(h):
            row = y * w
            for x in range(w):
                col = px[row + x]
                if col is not None:
                    img.putpixel((x, y), (*col, 255))

        final_bot = min(img.height - 1, base_y + max(2, shadow_ry))
        final_top = max(0, min_y - 1)
        final_left = max(0, min(min_x - 1, int(scx - srx) - 1))
        final_right = min(img.width - 1, max(max_x + 1, int(scx + srx) + 1))

        cropped = img.crop((final_left, final_top, final_right + 1, final_bot + 1))
        base_offset_y = max(2, final_bot - base_y)
        return cropped, {
            "width": cropped.width,
            "height": cropped.height,
            "base_offset_y": base_offset_y,
            "colors": len(colors),
        }


# ============================================================================
# Organic Splines, Continuous Bark Cracks, Knots, Roots & Dead Twigs
# ============================================================================

def _sample_polyline(
    pts: Sequence[tuple[float, float, float]],
    steps_per_seg: int = 12,
) -> list[tuple[float, float, float]]:
    out: list[tuple[float, float, float]] = []
    if len(pts) == 2:
        x0, y0, r0 = pts[0]
        x1, y1, r1 = pts[1]
        for s in range(steps_per_seg + 1):
            t = s / steps_per_seg
            out.append((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, r0 + (r1 - r0) * t))
        return out
    for i in range(len(pts) - 1):
        p0 = pts[max(0, i - 1)]
        p1 = pts[i]
        p2 = pts[i + 1]
        p3 = pts[min(len(pts) - 1, i + 2)]
        cnt = steps_per_seg if i < len(pts) - 2 else steps_per_seg + 1
        for s in range(cnt):
            t = s / steps_per_seg
            t2, t3 = t * t, t * t * t
            def cm(a: float, b: float, c: float, d: float) -> float:
                return 0.5 * ((2 * b) + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3)
            out.append((
                cm(p0[0], p1[0], p2[0], p3[0]),
                cm(p0[1], p1[1], p2[1], p3[1]),
                max(0.55, cm(p0[2], p1[2], p2[2], p3[2])),
            ))
    return out


def draw_bark_tube(
    layer: Layer,
    pts: Sequence[tuple[float, float, float]],
    bark: BarkRamp,
    rng: random.Random,
    *,
    fissures: bool = True,
    lenticels: bool = False,
    rings: bool = False,
    knot_at: float | None = None,
    moss: FoliageRamp | None = None,
    snow: FoliageRamp | None = None,
    outline: bool = True,
    outline_color: RGB = INK,
    canopy_shadow_y: float | None = None,
    shadow_span: float = 12.0,
    rib_mode: bool = False,
) -> None:
    """Paint a smooth gnarled bark trunk/branch/root with clean continuous vertical cracks."""
    tube = Layer(layer.w, layer.h)
    samples = _sample_polyline(pts, steps_per_seg=12)
    # Build pixel mask + row bounds for clean vertical bark cracks
    u_map: dict[tuple[int, int], tuple[float, float, float]] = {}  # (x,y)->(u, r, t)
    rows_x: dict[int, list[int]] = {}
    total = max(1, len(samples) - 1)

    for idx, (cx, cy, r) in enumerate(samples):
        if idx < len(samples) - 1:
            dx_t, dy_t = samples[idx + 1][0] - cx, samples[idx + 1][1] - cy
        else:
            dx_t, dy_t = cx - samples[idx - 1][0], cy - samples[idx - 1][1]
        tlen = max(0.001, math.hypot(dx_t, dy_t))
        nx, ny = -dy_t / tlen, dx_t / tlen
        if abs(dx_t) < abs(dy_t) and nx < 0:
            nx = -nx
            ny = -ny
        t = idx / total
        ir = int(math.ceil(r)) + 1
        icx, icy = int(round(cx)), int(round(cy))
        for oy in range(-ir, ir + 1):
            for ox in range(-ir, ir + 1):
                if ox * ox + oy * oy <= r * r:
                    px, py = icx + ox, icy + oy
                    if not tube.in_bounds(px, py):
                        continue
                    proj = (px - cx) * nx + (py - cy) * ny
                    u = max(-1.0, min(1.0, proj / max(0.6, r)))
                    prev = u_map.get((px, py))
                    if prev is None or r > prev[1]:
                        u_map[(px, py)] = (u, r, t)
                        tube.set(px, py, bark.mid)

    for (px, py) in u_map:
        rows_x.setdefault(py, []).append(px)

    # Clean 4-band cylindrical cel-shading (light from top-left!)
    for (px, py), (u, r, t) in u_map.items():
        if r <= 1.25:
            col = bark.light if u < -0.15 else (bark.mid if u < 0.35 else bark.shadow)
        elif u < -0.58:
            col = bark.hi
        elif u < -0.18:
            col = bark.light
        elif u < 0.32:
            col = bark.mid
        elif u < 0.72:
            col = bark.shadow
        else:
            col = bark.deep

        if canopy_shadow_y is not None and py < canopy_shadow_y + shadow_span:
            d = (py - canopy_shadow_y) / max(1.0, shadow_span)
            if d < 0.35:
                col = bark.deep
            elif d < 0.72 and col in (bark.hi, bark.light):
                col = bark.mid
            elif d < 0.72 and col == bark.mid:
                col = bark.shadow
        tube.set(px, py, col)

    # Clean CONTINUOUS vertical bark cracks (or cactus ribs!) — zero scattered dot noise!
    if rib_mode:
        # Smooth continuous vertical ribs for saguaro cactus trunks
        for py in sorted(rows_x):
            xs = sorted(rows_x[py])
            if len(xs) < 4:
                continue
            w_row = xs[-1] - xs[0]
            for frac in (0.28, 0.56, 0.80):
                rx_pos = int(round(xs[0] + w_row * frac))
                if tube.filled(rx_pos, py):
                    tube.set(rx_pos, py, bark.deep)
            # Subtle spine ticks ONLY on outer left/right silhouette every 5px
            if py % 5 == 0:
                if tube.filled(xs[0], py):
                    tube.set(xs[0], py, ACCENTS["cactus_spine"])
                if tube.filled(xs[-1], py):
                    tube.set(xs[-1], py, ACCENTS["cactus_spine"])
    elif fissures:
        sorted_ys = sorted(rows_x)
        if len(sorted_ys) >= 6:
            # Trace 2 or 3 long flowing cracks down the trunk using continuous walk
            for seed_f, u_frac in enumerate((-0.36, 0.14, 0.52)):
                cur_phase = rng.uniform(0.0, math.tau)
                seg_on = True
                seg_len = rng.randint(6, 14)
                for step_i, py in enumerate(sorted_ys):
                    xs = sorted(rows_x[py])
                    w_row = xs[-1] - xs[0] + 1
                    if w_row < (5 if seed_f == 1 else 7):
                        continue
                    seg_len -= 1
                    if seg_len <= 0:
                        seg_on = not seg_on
                        seg_len = rng.randint(5, 11) if seg_on else rng.randint(2, 4)
                    if not seg_on:
                        continue
                    drift = math.sin(step_i * 0.18 + cur_phase) * 0.10
                    fx = int(round((xs[0] + xs[-1]) * 0.5 + (u_frac + drift) * (w_row * 0.5)))
                    if tube.filled(fx, py) and fx > xs[0] and fx < xs[-1]:
                        tube.set(fx, py, bark.deep if u_frac < 0.25 else outline_color)
                        # Crisp sunlit bark-ridge edge immediately LEFT of major crack!
                        if w_row >= 8 and u_frac < 0.2 and tube.filled(fx - 1, py) and fx - 1 > xs[0]:
                            tube.set(fx - 1, py, bark.light)

    # Birch horizontal crisp dark dashes
    if lenticels:
        sorted_ys = sorted(rows_x)
        for idx_y in range(0, len(sorted_ys), 3):
            if rng.random() < 0.58:
                py = sorted_ys[idx_y]
                xs = sorted(rows_x[py])
                if len(xs) >= 4:
                    span = min(len(xs) - 2, rng.randint(1, 3))
                    sx = rng.choice(xs[1 : max(2, len(xs) - span)])
                    for k in range(span):
                        tube.set(sx + k, py, outline_color if k < 2 else bark.deep)

    # Palm segmented bark rings (subtle warm-brown step, NOT harsh thick black bars!)
    if rings:
        for idx in range(4, len(samples) - 3, 5):
            cx, cy, r = samples[idx]
            if r < 1.5:
                continue
            iy = int(round(cy))
            xs = rows_x.get(iy)
            if not xs:
                continue
            for px in xs:
                u = u_map[(px, iy)][0]
                tube.set(px, iy, bark.shadow if u < 0.1 else bark.deep)
                if tube.filled(px, iy + 1) and u < 0.0:
                    tube.set(px, iy + 1, bark.hi if u < -0.4 else bark.light)

    # Subtle carved knothole on wider trunks
    if knot_at is not None and len(samples) > 4:
        kx, ky, kr = samples[int(max(0, min(len(samples) - 1, knot_at * (len(samples) - 1))))]
        if kr >= 3.0:
            ix, iy = int(round(kx - kr * 0.12)), int(round(ky))
            tube.set(ix, iy, outline_color)
            tube.set(ix, iy + 1, outline_color)
            if tube.filled(ix - 1, iy):
                tube.set(ix - 1, iy, bark.deep)
            if tube.filled(ix + 1, iy):
                tube.set(ix + 1, iy, bark.deep)
            if tube.filled(ix, iy - 1):
                tube.set(ix, iy - 1, bark.deep)
            if tube.filled(ix - 1, iy - 1):
                tube.set(ix - 1, iy - 1, bark.light)

    # Subtle moss tufts on base of swamp/forest trunks
    if moss:
        sorted_ys = sorted(rows_x)
        base_span = max(3, int(len(sorted_ys) * 0.28))
        for py in sorted_ys[-base_span:]:
            xs = sorted(rows_x[py])
            if len(xs) >= 4 and (py % 2 == 0):
                mx = xs[0] + (1 if py % 4 == 0 else 0)
                if tube.filled(mx, py):
                    tube.set(mx, py, moss.light if py % 4 == 0 else moss.mid)
                    if tube.filled(mx + 1, py) and len(xs) >= 6:
                        tube.set(mx + 1, py, moss.shadow)

    if snow:
        for (px, py), (u, r, t) in u_map.items():
            if not tube.filled(px, py - 1) and r >= 1.2:
                tube.set(px, py, snow.hi)
                if tube.filled(px, py + 1) and r >= 2.2:
                    tube.set(px, py + 1, snow.light)

    if outline:
        tube.outline(outline_color)
    layer.composite(tube)


def draw_dead_twig(
    layer: Layer,
    x0: float,
    y0: float,
    ang_deg: float,
    length: float,
    bark: BarkRamp,
    rng: random.Random,
    *,
    thickness: float = 1.2,
    fork: bool = True,
    outline_color: RGB = INK,
) -> None:
    rad = math.radians(ang_deg)
    mx = x0 + math.cos(rad) * length * 0.55 + rng.uniform(-1.5, 1.5)
    my = y0 + math.sin(rad) * length * 0.55 + rng.uniform(-1.0, 1.0)
    x1 = x0 + math.cos(rad) * length + rng.uniform(-1.8, 1.8)
    y1 = y0 + math.sin(rad) * length + rng.uniform(-1.4, 1.4)
    draw_bark_tube(layer, [(x0, y0, thickness), (mx, my, max(0.75, thickness * 0.72)), (x1, y1, 0.55)], bark, rng, fissures=False, outline=True, outline_color=outline_color)
    if fork and length > 6.5:
        fr = math.radians(ang_deg + rng.choice([-44, -34, 34, 44]))
        fx = mx + math.cos(fr) * (length * 0.46)
        fy = my + math.sin(fr) * (length * 0.46)
        draw_bark_tube(layer, [(mx, my, 0.8), (fx, fy, 0.55)], bark, rng, fissures=False, outline=True, outline_color=outline_color)


# ============================================================================
# Discrete Scalloped & Serrated Leaf-Cluster Generator (ZERO smiley arcs!)
# ============================================================================

@dataclass
class LeafPuff:
    dx: float
    dy: float
    rx: float
    ry: float


def _build_ruffled_mask(
    w: int,
    h: int,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    rng: random.Random,
    *,
    style: str = "oak",
) -> tuple[set[tuple[int, int]], list[LeafPuff]]:
    puffs: list[LeafPuff] = []
    if style == "pine_pad":
        n = max(4, int(rx / 3.8))
        for i in range(n):
            f = (i / max(1, n - 1)) * 2.0 - 1.0
            px = f * rx * 0.76 + rng.uniform(-1.4, 1.4)
            py = abs(f) * ry * 0.25 + rng.uniform(-1.2, 1.0)
            puffs.append(LeafPuff(px, py, max(3.5, rx * 0.30), max(2.8, ry * 0.76)))
        puffs.append(LeafPuff(rng.uniform(-rx * 0.2, rx * 0.2), -ry * 0.32, rx * 0.44, ry * 0.68))
    elif style == "spruce_skirt":
        # Wide sweeping downward-drooping shingled conifer skirt (NOT a puffy bubble!)
        n = max(5, int(rx / 3.4))
        for i in range(n):
            f = (i / max(1, n - 1)) * 2.0 - 1.0
            px = f * rx * 0.84
            # Arch high at center apex, droop sharply down at outer tips!
            py = (f * f) * ry * 0.58 - ry * 0.12
            puffs.append(LeafPuff(px, py, max(2.8, rx * 0.26), max(3.0, ry * (0.62 + abs(f) * 0.22))))
        puffs.append(LeafPuff(0.0, -ry * 0.42, rx * 0.54, ry * 0.62))
    elif style == "acacia":
        n = max(5, int(rx / 4.4))
        for i in range(n):
            f = (i / max(1, n - 1)) * 2.0 - 1.0
            puffs.append(LeafPuff(f * rx * 0.80, (f * f) * ry * 0.22 + rng.uniform(-0.8, 0.8), max(3.6, rx * 0.26), max(2.6, ry * 0.72)))
        puffs.append(LeafPuff(0.0, -ry * 0.18, rx * 0.44, ry * 0.66))
    elif style == "maple":
        puffs.append(LeafPuff(0.0, -ry * 0.26, rx * 0.52, ry * 0.60))
        for ang in (-145, -35, 180, 0, 125, 55):
            rad = math.radians(ang + rng.uniform(-12, 12))
            puffs.append(LeafPuff(
                math.cos(rad) * rx * rng.uniform(0.36, 0.56),
                math.sin(rad) * ry * rng.uniform(0.28, 0.48),
                rx * rng.uniform(0.34, 0.48),
                ry * rng.uniform(0.34, 0.48),
            ))
    elif style == "birch":
        for i in range(5):
            ang = (i / 5.0) * math.tau + rng.uniform(-0.3, 0.3)
            puffs.append(LeafPuff(
                math.cos(ang) * rx * rng.uniform(0.24, 0.52),
                math.sin(ang) * ry * rng.uniform(0.22, 0.48),
                rx * rng.uniform(0.36, 0.52),
                ry * rng.uniform(0.36, 0.50),
            ))
    else:  # oak / blossom / bush
        puffs.append(LeafPuff(0.0, 0.0, rx * 0.62, ry * 0.60))
        n_sub = rng.randint(5, 7)
        for i in range(n_sub):
            ang = (i / n_sub) * math.tau + rng.uniform(-0.22, 0.22)
            dist = rng.uniform(0.36, 0.60)
            puffs.append(LeafPuff(
                math.cos(ang) * rx * dist,
                math.sin(ang) * ry * dist,
                rx * rng.uniform(0.34, 0.48),
                ry * rng.uniform(0.34, 0.48),
            ))

    mask: set[tuple[int, int]] = set()
    x0 = max(1, int(cx - rx - 4))
    x1 = min(w - 2, int(cx + rx + 4))
    y0 = max(1, int(cy - ry - 4))
    y1 = min(h - 2, int(cy + ry + 4))
    p1 = rng.uniform(0.0, math.tau)
    p2 = rng.uniform(0.0, math.tau)
    tooth_freq = 11.0 if style in ("maple", "birch", "pine_pad", "spruce_skirt") else 9.0
    tooth_amp = 0.22 if style in ("maple", "pine_pad", "spruce_skirt") else 0.16

    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            for pf in puffs:
                dx = (x - (cx + pf.dx)) / max(1.0, pf.rx)
                dy = (y - (cy + pf.dy)) / max(1.0, pf.ry)
                d = math.hypot(dx, dy)
                if d > 1.28:
                    continue
                ang = math.atan2(dy, dx)
                scallop = abs(math.sin(ang * tooth_freq * 0.5 + p1)) * tooth_amp + math.sin(ang * 3.0 + p2) * 0.08
                thresh = 0.88 + scallop
                if style == "spruce_skirt" and dy > 0.15:
                    # Sharp downward-hanging needle teeth!
                    thresh += abs(math.sin((x - cx) * 0.72 + p1)) * 0.30
                if style == "acacia" and dy < -0.45:
                    thresh -= 0.14
                if d <= thresh:
                    mask.add((x, y))
                    break

    # Extra crisp serrated perimeter leaf-tips (never smooth bubbles!)
    if rx >= 5.5:
        n_tips = max(3, min(10, int((rx + ry) / 4.2)))
        for i in range(n_tips):
            ang = (i / n_tips) * math.tau + rng.uniform(-0.3, 0.3)
            tx, ty = cx, cy
            for s in range(int(max(rx, ry)) + 5):
                nx = int(round(cx + math.cos(ang) * s))
                ny = int(round(cy + math.sin(ang) * s))
                if (nx, ny) in mask:
                    tx, ty = nx, ny
            sx = int(round(tx + math.cos(ang) * 1.0))
            sy = int(round(ty + math.sin(ang) * 1.0))
            for ox, oy in ((0, 0), (int(round(math.cos(ang))), int(round(math.sin(ang))))):
                px, py = sx + ox, sy + oy
                if 1 <= px < w - 1 and 1 <= py < h - 1:
                    mask.add((px, py))

    # Fill 1px pinholes so cluster stays chunky
    fill = [
        (x, y)
        for y in range(y0, y1 + 1)
        for x in range(x0, x1 + 1)
        if (x, y) not in mask and sum(1 for dx, dy in ((-1, 0), (1, 0), (0, -1), (0, 1)) if (x + dx, y + dy) in mask) >= 3
    ]
    mask.update(fill)
    return mask, puffs


def _leaf_noise(x: int, y: int, seed: int) -> float:
    """Deterministic coarse serrated leaf-clump wave (creates jagged color-band edges!)."""
    return (
        math.sin(x * 0.62 + y * 0.38 + seed * 0.7) * 0.55
        + math.sin(x * 1.15 - y * 0.85 + seed * 1.3) * 0.30
        + math.cos(x * 0.35 + y * 0.92 - seed * 0.5) * 0.35
    )


def draw_leaf_cluster(
    canvas: Layer,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    foliage: FoliageRamp,
    rng: random.Random,
    *,
    tone: str = "mid",
    style: str = "oak",
    outline_color: RGB = INK,
    cast_shadow_below: int = 1,
    snow: FoliageRamp | None = None,
    accent: RGB | None = None,
    accent_mode: str = "berries",
    deep_bottom: bool = True,
) -> None:
    """Paint one crisp hand-crafted serrated leaf-bough with jagged leaf color-bands (NO smiley arcs!)."""
    mask, puffs = _build_ruffled_mask(canvas.w, canvas.h, cx, cy, rx, ry, rng, style=style)
    if not mask:
        return

    layer = Layer(canvas.w, canvas.h)
    seed = rng.randint(0, 999)

    if tone == "hi":
        c_top, c_body, c_shade, c_under = foliage.hi, foliage.light, foliage.mid, foliage.shadow
    elif tone == "light":
        c_top, c_body, c_shade, c_under = foliage.hi, foliage.light, foliage.mid, foliage.shadow
    elif tone == "mid":
        c_top, c_body, c_shade, c_under = foliage.light, foliage.mid, foliage.shadow, foliage.deep
    elif tone == "shadow":
        c_top, c_body, c_shade, c_under = foliage.mid, foliage.shadow, foliage.deep, foliage.deep
    else:
        c_top, c_body, c_shade, c_under = foliage.shadow, foliage.deep, foliage.deep, outline_color

    def edge_dist(px: int, py: int, dx: int, dy: int, max_d: int) -> bool:
        for k in range(1, max_d + 1):
            if (px + dx * k, py + dy * k) not in mask:
                return True
        return False

    # First pass: serrated leaf-band cel-shading (jagged leaf silhouettes BETWEEN tones!)
    for px, py in mask:
        rel_x = (px - cx) / max(1.0, rx)
        rel_y = (py - cy) / max(1.0, ry)
        ln = _leaf_noise(px, py, seed)
        # Directional sunlit value with strong jagged leaf modulation
        val = -rel_x * 0.36 - rel_y * 0.62 + ln * 0.38

        if deep_bottom and (edge_dist(px, py, 0, 1, 1) and rel_y > -0.1):
            col = c_under
        elif val < -0.52 or (deep_bottom and rel_y > 0.56 + ln * 0.18):
            col = c_under
        elif val < -0.08 or (rel_x > 0.52 and rel_y > 0.05):
            col = c_shade
        elif val > 0.44 and tone in ("hi", "light", "mid"):
            col = c_top
        elif val > 0.18 and edge_dist(px, py, -1, -1, 2) and tone in ("hi", "light"):
            col = c_top
        else:
            col = c_body
        layer.set(px, py, col)

    # Second pass: **STAGGERED 2–3px JAGGED LEAF-CLUSTER DETAIL** (replaces cartoon smiley arcs!)
    # Stamps tiny dark-leaf pockets + bright overlapping leaf-tips angled organically around sub-puffs
    n_details = max(3, min(18, int((rx * ry) / 18.0)))
    for i in range(n_details):
        if puffs and rng.random() < 0.72:
            pf = rng.choice(puffs)
            lx = int(round(cx + pf.dx + rng.uniform(-pf.rx * 0.55, pf.rx * 0.55)))
            ly = int(round(cy + pf.dy + rng.uniform(-pf.ry * 0.45, pf.ry * 0.55)))
        else:
            lx = int(round(cx + rng.uniform(-rx * 0.62, rx * 0.62)))
            ly = int(round(cy + rng.uniform(-ry * 0.52, ry * 0.55)))
        if (lx, ly) not in mask or edge_dist(lx, ly, 0, 1, 1) or edge_dist(lx, ly, 0, -1, 1):
            continue
        is_bottom_half = (ly > cy - ry * 0.05) or (lx > cx + rx * 0.25)
        if is_bottom_half:
            # Tiny asymmetric 2–4px jagged leaf shadow pocket (NO horizontal smiley curve!)
            pat = rng.choice([
                [(0, 0), (1, 0), (0, 1)],
                [(0, 0), (1, 1), (2, 1)],
                [(0, 0), (-1, 1), (0, 1)],
                [(0, 0), (0, 1), (1, 1)],
                [(0, 0), (1, 0), (1, 1), (2, 0)],
            ])
            col = outline_color if (ly > cy + ry * 0.28 and rng.random() < 0.42) else c_under
            for ox, oy in pat:
                if (lx + ox, ly + oy) in mask:
                    layer.set(lx + ox, ly + oy, col)
            # Crisp 1-2px lit leaf pixel directly top-left of pocket for chunky 3D overlapping leaf read!
            if tone in ("hi", "light", "mid") and (lx - 1, ly - 1) in mask and layer.get(lx - 1, ly - 1) != outline_color:
                layer.set(lx - 1, ly - 1, c_top)
        else:
            # Tiny diagonal sunlit leaf-spray highlight (3 pixels shaped like a tiny leaf!)
            pat = rng.choice([
                [(0, 0), (1, 0), (0, 1)],
                [(0, 0), (1, -1), (1, 0)],
                [(0, 0), (-1, 1), (0, 1)],
            ])
            for ox, oy in pat:
                if (lx + ox, ly + oy) in mask and layer.get(lx + ox, ly + oy) != outline_color:
                    layer.set(lx + ox, ly + oy, c_top)

    # Crisp ruffled snow slopes clinging to TOP serrated edges of each bough
    if snow is not None:
        cols: dict[int, list[int]] = {}
        for px, py in mask:
            cols.setdefault(px, []).append(py)
        for px, ys in cols.items():
            ys.sort()
            top_y = ys[0]
            depth = 2 + int(abs(math.sin(px * 0.72 + seed)) * 2.5)
            for k in range(depth):
                if (px, top_y + k) in mask:
                    if k == 0:
                        sc = snow.hi if (px - cx) < rx * 0.3 else snow.light
                    elif k < depth - 1:
                        sc = snow.light if (px - cx) < rx * 0.18 else snow.mid
                    else:
                        sc = snow.shadow
                    layer.set(px, top_y + k, sc)
            if (px, top_y + depth) in mask:
                layer.set(px, top_y + depth, outline_color if (px % 4 == 0) else foliage.deep)

    # Crisp readable berries / blossoms (hand-drawn 2x2 or 5px tufts!)
    if accent is not None:
        sh_ac = (max(0, accent[0] - 58), max(0, accent[1] - 58), max(0, accent[2] - 48))
        hi_ac = (min(255, accent[0] + 46), min(255, accent[1] + 42), min(255, accent[2] + 38))
        n_acc = max(2, min(8, int((rx * ry) / 48.0)))
        for _ in range(n_acc):
            ax = int(round(cx + rng.uniform(-rx * 0.58, rx * 0.58)))
            ay = int(round(cy + rng.uniform(-ry * 0.52, ry * 0.42)))
            if (ax, ay) not in mask or (ax + 1, ay + 1) not in mask:
                continue
            if accent_mode == "blossoms":
                layer.set(ax, ay, ACCENTS["white_petal"] if accent != ACCENTS["white_petal"] else ACCENTS["yellow_petal"])
                for dx, dy, col in [(-1, 0, hi_ac), (0, -1, hi_ac), (1, 0, accent), (0, 1, sh_ac)]:
                    if (ax + dx, ay + dy) in mask:
                        layer.set(ax + dx, ay + dy, col)
            else:
                layer.set(ax, ay, hi_ac)
                layer.set(ax + 1, ay, accent)
                layer.set(ax, ay + 1, accent)
                layer.set(ax + 1, ay + 1, sh_ac)

    layer.outline(outline_color)
    canvas.composite(layer, cast_shadow_below=cast_shadow_below, shadow_color=outline_color)


def scatter_ground_bits(
    canvas: Layer,
    cx: float,
    base_y: float,
    spread_x: float,
    rng: random.Random,
    *,
    leaf_colors: Sequence[RGB] = (),
    grass: FoliageRamp | None = None,
    count: int = 5,
    outline_color: RGB = INK,
) -> None:
    bits = Layer(canvas.w, canvas.h)
    for i in range(count):
        gx = int(round(cx + rng.uniform(-spread_x, spread_x)))
        gy = int(round(base_y + rng.uniform(-2.0, 2.0)))
        if not (2 <= gx < canvas.w - 2 and 2 <= gy < canvas.h - 2):
            continue
        if grass and i < 2:
            for dx, h_b, col in [(-2, 3, grass.light), (0, 4, grass.mid), (2, 2, grass.shadow)]:
                for k in range(h_b):
                    bits.set(gx + dx, gy - k, col)
        elif leaf_colors:
            lc = rng.choice(leaf_colors)
            bits.set(gx, gy, lc)
            bits.set(gx + 1, gy, lc)
    bits.outline(outline_color)
    canvas.composite_under(bits)


def draw_clawed_roots(
    layer: Layer,
    bx: float,
    by: float,
    base_r: float,
    bark: BarkRamp,
    rng: random.Random,
    *,
    spread: float = 2.65,
    count: int = 5,
    moss: FoliageRamp | None = None,
    snow: FoliageRamp | None = None,
    outline_color: RGB = INK,
) -> None:
    """Asymmetric clawed roots fanning WIDE with crisp transparent gaps between them."""
    for i in range(count):
        f = (i / max(1, count - 1)) * 2.0 - 1.0 if count > 1 else 0.0
        end_x = bx + f * base_r * spread * rng.uniform(1.0, 1.30)
        end_y = by + rng.uniform(0.5, 3.2) * (1.0 - abs(f) * 0.28)
        knee_x = bx + f * base_r * spread * 0.54 + rng.uniform(-1.5, 1.5)
        knee_y = by - base_r * 0.42 + rng.uniform(-0.8, 1.0)
        start_x = bx + f * base_r * 0.52
        start_y = by - base_r * 1.9
        r_start = max(1.6, base_r * (0.46 if abs(f) < 0.4 else 0.42))
        draw_bark_tube(
            layer,
            [(start_x, start_y, r_start), (knee_x, knee_y, max(1.2, r_start * 0.78)), (end_x, end_y, 0.85)],
            bark, rng, fissures=(r_start >= 2.6), moss=moss, snow=snow, outline=True, outline_color=outline_color,
        )
        if abs(f) > 0.42 and base_r >= 3.2 and rng.random() < 0.7:
            toe_x = knee_x + (1 if f > 0 else -1) * rng.uniform(3.5, 6.2)
            toe_y = end_y + rng.uniform(-1.5, 0.6)
            draw_bark_tube(layer, [(knee_x, knee_y, 1.2), (toe_x, toe_y, 0.7)], bark, rng, fissures=False, outline=True, outline_color=outline_color)
