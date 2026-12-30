"""Additional V3 pro pixel-art species & flora builders using PixelCanvas + Sel-Out."""

from __future__ import annotations

import math
import random

from PIL import Image

from palettes_v3 import ACCENTS, BARK, BarkRamp, FOLIAGE, FoliageRamp, RGB
from pixel_engine import (
    BROAD_STAMPS,
    CrownLobe,
    FINE_STAMPS,
    MAT_ACCENT,
    MAT_BARK,
    MAT_LEAF,
    NEEDLE_STAMPS,
    PixelCanvas,
    _draw_roots_and_trunk,
    _fill_volumetric_crown,
)


def px_baobab(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    top_y = by - h * 0.48
    # Monumental swollen bottle trunk built as 3 stacked tapered capsules
    r_bot = max(6.5, w * 0.14)
    r_mid = r_bot * 0.94
    r_top = r_bot * 0.62
    c.draw_capsule(bx - 1, by, r_bot * 1.05, bx, by - h * 0.18, r_mid, bark, z_base=0.5)
    c.draw_capsule(bx, by - h * 0.18, r_mid, bx, top_y, r_top, bark, ao_top_y=top_y - 4, ao_span=14, z_base=0.5)
    # Stubby gnarled roots
    for side in (-1, 1):
        c.draw_capsule(bx + side * r_bot * 0.5, by - 4, r_bot * 0.35, bx + side * r_bot * 1.35, by + 1, 1.8, bark, z_base=0.2)
    arms = [
        (bx - r_top * 0.7, top_y + 2, bx - w * 0.30, top_y - h * 0.13),
        (bx - r_top * 0.2, top_y, bx - w * 0.11, top_y - h * 0.22),
        (bx + r_top * 0.25, top_y, bx + w * 0.13, top_y - h * 0.19),
        (bx + r_top * 0.72, top_y + 2, bx + w * 0.30, top_y - h * 0.11),
    ]
    lobes = []
    for sx, sy, ex, ey in arms:
        c.draw_capsule(sx, sy, 2.8, ex, ey, 1.6, bark, z_base=0.2)
        lobes.append(CrownLobe(ex, ey - 2.0, 10.0, w * 0.16, h * 0.085, 10.0))
    lobes.append(CrownLobe(bx, top_y - h * 0.20, 12.0, w * 0.24, h * 0.10, 12.0))
    _fill_volumetric_crown(c, lobes, foliage, FINE_STAMPS, rng, density=0.32)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=4 if h > 110 else 3)


def px_cypress(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp, moss: FoliageRamp) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    top_y = h * 0.28
    base_r = max(3.6, w * 0.088)
    _draw_roots_and_trunk(c, bx, by, bx + rng.uniform(-2, 2), top_y, base_r, base_r * 0.42, bark, rng, flare=1.95, roots=5, moss=moss, ao_span=22)
    # Hanging Spanish moss drapes under lower tiers
    for i in range(7):
        mx = bx + (i - 3) * w * 0.10 + rng.uniform(-1.5, 1.5)
        my = int(top_y + h * rng.uniform(0.05, 0.15))
        mlen = int(h * rng.uniform(0.14, 0.26))
        for dy in range(mlen):
            col = moss.shadow if dy % 2 else moss.deep
            c.put(int(mx + math.sin(dy * 0.25 + i) * 0.8), my + dy, col, MAT_LEAF, moss.outline_sh, moss.outline_lit, 3.0)
    lobes = [
        CrownLobe(bx - w * 0.22, top_y + h * 0.10, 7.0, w * 0.20, h * 0.10, 12.0),
        CrownLobe(bx + w * 0.22, top_y + h * 0.08, 7.0, w * 0.20, h * 0.10, 12.0),
        CrownLobe(bx, top_y - h * 0.02, 11.0, w * 0.26, h * 0.12, 14.0),
        CrownLobe(bx - w * 0.10, top_y - h * 0.14, 12.0, w * 0.20, h * 0.10, 12.0),
        CrownLobe(bx + w * 0.10, top_y - h * 0.16, 11.0, w * 0.18, h * 0.09, 11.0),
        CrownLobe(bx, top_y - h * 0.24, 14.0, w * 0.15, h * 0.08, 10.0),
    ]
    _fill_volumetric_crown(c, lobes, foliage, FINE_STAMPS, rng, density=0.30)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=3)


def px_mangrove(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    fork_y = by - h * 0.34
    # Arched prop stilt roots curving into bog mud
    for i in range(-3, 4):
        tx = bx + i * w * 0.095
        mx = bx + i * w * 0.068
        my = fork_y + h * 0.05
        c.draw_capsule(bx + i * 1.2, fork_y, 1.8, mx, my, 1.5, bark, z_base=-0.4 + (0.5 if abs(i) < 2 else 0.0))
        c.draw_capsule(mx, my, 1.5, tx, by, 1.15, bark, z_base=-0.4 + (0.5 if abs(i) < 2 else 0.0))
    c.draw_capsule(bx, fork_y + 3, max(2.8, w * 0.06), bx + rng.uniform(-2, 2), h * 0.40, 2.2, bark, ao_top_y=h * 0.36, ao_span=14, z_base=0.6)
    lobes = [
        CrownLobe(bx - w * 0.24, h * 0.42, 8.0, w * 0.22, h * 0.15, 13.0),
        CrownLobe(bx + w * 0.24, h * 0.40, 8.0, w * 0.22, h * 0.15, 13.0),
        CrownLobe(bx, h * 0.29, 12.0, w * 0.28, h * 0.17, 15.0),
    ]
    _fill_volumetric_crown(c, lobes, foliage, BROAD_STAMPS, rng, density=0.25)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=3)


def px_banana(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    top_y = by - h * 0.44
    stem_bark = BarkRamp(outline=foliage.outline_sh, deep=foliage.deep, shadow=foliage.shadow, mid=foliage.mid, light=foliage.light, hi=foliage.hi)
    c.draw_capsule(bx, by, max(2.4, w * 0.055), bx, top_y, max(1.8, w * 0.038), stem_bark, z_base=1.0)
    angles = [-164, -128, -90, -52, -16, 14]
    for deg in angles:
        rad = math.radians(deg + rng.uniform(-5, 5))
        llen = w * rng.uniform(0.36, 0.45)
        ex = bx + math.cos(rad) * llen
        ey = top_y + math.sin(rad) * llen * 0.62 + llen * 0.24
        cfx = (bx + ex) * 0.5
        cfy = min(top_y, ey) - llen * 0.28
        z_f = 16.0 if deg < -55 else 12.0
        steps = int(llen * 1.5)
        for s in range(steps):
            t = s / max(1, steps)
            u = 1.0 - t
            px = u * u * bx + 2 * u * t * cfx + t * t * ex
            py = u * u * top_y + 2 * u * t * cfy + t * t * ey
            hw = int(math.sin(t * math.pi) * (w * 0.095) + 1.0)
            # Subtle tropical tear notch
            if s % 7 == 0 and t > 0.3:
                hw = max(1, hw - 1)
            for k in range(-hw, hw + 1):
                if k < -1:
                    col = foliage.hi if deg < -80 and t < 0.6 else foliage.light
                elif k <= 0:
                    col = foliage.light if deg < -60 else foliage.mid
                elif k < hw - 1:
                    col = foliage.mid if deg < -25 else foliage.shadow
                else:
                    col = foliage.shadow
                c.put(int(px), int(py + k), col, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, z_f - abs(k) * 0.05)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=3)


def px_joshua(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp, multi_arm: bool = True) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    fork_y = by - h * 0.42
    base_r = max(2.6, w * 0.058)
    _draw_roots_and_trunk(c, bx, by, bx, fork_y, base_r, base_r * 0.72, bark, rng, roots=3, rings=True)
    tips = [(bx, h * 0.24)]
    c.draw_capsule(bx, fork_y + 2, base_r * 0.68, bx, h * 0.26, base_r * 0.56, bark, rings=True)
    if multi_arm:
        for sx, ex, ey in [(bx - 2, bx - w * 0.26, h * 0.34), (bx + 2, bx + w * 0.28, h * 0.38)]:
            c.draw_capsule(sx, fork_y + 3, base_r * 0.58, ex, ey, base_r * 0.46, bark, rings=True)
            tips.append((ex, ey - 2))
    # Spiky sunlit rosette tufts
    for tx, ty in tips:
        for k in range(16):
            ang = (k / 16.0) * math.tau + rng.uniform(-0.08, 0.08)
            r = w * rng.uniform(0.14, 0.21)
            col = foliage.hi if math.sin(ang) < -0.45 and math.cos(ang) < 0.25 else (foliage.light if math.sin(ang) < 0.05 else foliage.mid)
            for s in range(int(r)):
                px = int(tx + math.cos(ang) * s)
                py = int(ty + math.sin(ang) * s * 0.85)
                c.put(px, py, col if s > r * 0.35 else foliage.shadow, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, 10.0 + (1.0 if math.sin(ang) < 0 else -1.0))
                if s < r * 0.55:
                    c.put(px, py + 1, foliage.deep, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, 9.5)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.35, shadow_ry=3)


def px_juniper(rng: random.Random, *, w: int, h: int, foliage: FoliageRamp, bark: BarkRamp, wind_dir: int = 1) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * (0.38 if wind_dir > 0 else 0.62)
    by = h - 6.0
    p1 = (bx - wind_dir * w * 0.08, by - h * 0.22)
    p2 = (bx + wind_dir * w * 0.14, by - h * 0.36)
    p3 = (bx + wind_dir * w * 0.22, h * 0.36)
    r = max(2.8, w * 0.056)
    c.draw_capsule(bx, by, r * 1.15, p1[0], p1[1], r * 0.92, bark, z_base=0.4)
    c.draw_capsule(p1[0], p1[1], r * 0.92, p2[0], p2[1], r * 0.72, bark, z_base=0.4)
    c.draw_capsule(p2[0], p2[1], r * 0.72, p3[0], p3[1], r * 0.52, bark, z_base=0.4)
    lobes = [
        CrownLobe(bx - wind_dir * w * 0.10, h * 0.54, 8.0, w * 0.22, h * 0.10, 12.0),
        CrownLobe(p2[0] + wind_dir * w * 0.10, h * 0.44, 10.0, w * 0.24, h * 0.105, 13.0),
        CrownLobe(p3[0], h * 0.28, 12.0, w * 0.26, h * 0.11, 14.0),
    ]
    _fill_volumetric_crown(c, lobes, foliage, NEEDLE_STAMPS, rng, density=0.32)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=3)


def px_dead(rng: random.Random, *, w: int, h: int, bark: BarkRamp, moss: FoliageRamp | None = None, snow: FoliageRamp | None = None) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    top_y = h * 0.28
    base_r = max(2.6, w * 0.068)
    lean = rng.uniform(-w * 0.07, w * 0.07)
    _draw_roots_and_trunk(c, bx, by, bx + lean, top_y, base_r, max(1.3, base_r * 0.36), bark, rng, flare=1.65, roots=4, moss=moss)

    def branch(x0: float, y0: float, ang_deg: float, length: float, r: float, depth: int) -> None:
        rad = math.radians(ang_deg)
        x1 = x0 + math.cos(rad) * length
        y1 = y0 + math.sin(rad) * length
        c.draw_capsule(x0, y0, r, x1, y1, max(0.85, r * 0.60), bark, z_base=0.2)
        if snow and r >= 1.2:
            steps = max(3, int(length))
            for s in range(steps):
                t = s / steps
                sx = int(x0 + (x1 - x0) * t)
                sy = int(y0 + (y1 - y0) * t - r * 0.9)
                c.put(sx, sy, snow.light if t < 0.6 else snow.mid, MAT_LEAF, snow.outline_sh, snow.outline_lit, 2.0)
        if depth > 0:
            branch(x1, y1, ang_deg - rng.uniform(22, 36), length * 0.68, r * 0.66, depth - 1)
            branch(x1, y1, ang_deg + rng.uniform(20, 34), length * 0.62, r * 0.62, depth - 1)

    branch(bx + lean * 0.4, by - h * 0.38, -142, w * 0.26, max(1.8, base_r * 0.56), 2)
    branch(bx + lean * 0.5, by - h * 0.44, -38, w * 0.25, max(1.7, base_r * 0.52), 2)
    branch(bx + lean * 0.8, top_y + h * 0.08, -118, w * 0.22, max(1.4, base_r * 0.44), 1)
    branch(bx + lean * 0.9, top_y + h * 0.04, -64, w * 0.22, max(1.4, base_r * 0.42), 1)
    branch(bx + lean, top_y, -92, h * 0.14, max(1.2, base_r * 0.36), 1)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.34, shadow_ry=3)


def px_flower_clump(rng: random.Random, *, w: int, h: int, stem: FoliageRamp, petal_a: RGB, petal_b: RGB, count: int = 5) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 5.0
    # Basal curved leafy blades
    for i in range(-3, 4):
        tx = bx + i * 3.2 + rng.uniform(-0.8, 0.8)
        ty = by - rng.uniform(5.0, 9.0)
        steps = 8
        for s in range(steps):
            t = s / steps
            px = int(bx + (tx - bx) * t)
            py = int(by + (ty - by) * t - math.sin(t * math.pi) * 2.0)
            c.put(px, py, stem.light if i < 0 and t > 0.4 else (stem.mid if t > 0.3 else stem.shadow), MAT_LEAF, stem.outline_sh, stem.outline_lit, 2.0)
    # Cupped multi-pixel blossoms
    for i in range(count):
        fx = bx + (i - (count - 1) * 0.5) * (w * 0.15) + rng.uniform(-1.0, 1.0)
        fy = by - h * rng.uniform(0.34, 0.62)
        for s in range(12):
            t = s / 12.0
            px = int(bx + (fx - bx) * (t * t))
            py = int(by + (fy - by) * t)
            c.put(px, py, stem.shadow if i % 2 else stem.mid, MAT_LEAF, stem.outline_sh, stem.outline_lit, 4.0)
        pc = petal_a if i % 2 == 0 else petal_b
        sh_pc = (max(0, pc[0] - 48), max(0, pc[1] - 48), max(0, pc[2] - 42))
        for dy, dx, col in [(-1, 0, pc), (0, -1, pc), (0, 1, pc), (1, 0, sh_pc), (-1, -1, pc), (-1, 1, pc), (1, -1, sh_pc), (1, 1, sh_pc), (0, 0, ACCENTS["yellow_petal"])]:
            c.put(int(fx + dx), int(fy + dy), col, MAT_ACCENT, stem.outline_sh, stem.outline_lit, 8.0 + (0.2 if dy == 0 and dx == 0 else 0.0))
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.44, shadow_ry=2)


def px_grass_tuft(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, blades: int = 7) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 4.0
    for i in range(blades):
        f = (i / max(1, blades - 1)) * 2.0 - 1.0
        x0 = bx + f * w * 0.22
        tx = bx + f * w * 0.42 + rng.uniform(-1.0, 1.0)
        ty = by - h * rng.uniform(0.42, 0.78) * (1.0 - abs(f) * 0.26)
        steps = 12
        for s in range(steps):
            t = s / steps
            px = int(x0 + (tx - x0) * t * t)
            py = int(by + (ty - by) * t)
            col = ramp.hi if (f < -0.15 and t > 0.7) else (ramp.light if t > 0.55 and f < 0.2 else (ramp.mid if t > 0.25 else ramp.shadow))
            c.put(px, py, col, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 5.0 - abs(f))
            if t < 0.55:
                c.put(px + 1, py, ramp.shadow, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 4.5 - abs(f))
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=2)


def px_fern(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 4.0
    for idx, deg in enumerate([-162, -130, -90, -50, -18]):
        rad = math.radians(deg + rng.uniform(-4, 4))
        fl = w * (0.44 if abs(deg + 90) > 25 else 0.36)
        ex = bx + math.cos(rad) * fl
        ey = by + math.sin(rad) * fl * 0.80
        cfx = (bx + ex) * 0.5
        cfy = (by + ey) * 0.5 - 3.5
        steps = int(fl * 1.4)
        for s in range(steps):
            t = s / max(1, steps)
            u = 1.0 - t
            px = u * u * bx + 2 * u * t * cfx + t * t * ex
            py = u * u * by + 2 * u * t * cfy + t * t * ey
            c.put(int(px), int(py), ramp.shadow if t < 0.4 else ramp.mid, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 6.0)
            if s % 3 == 0 and 0.14 < t < 0.92:
                llen = max(2, int((1.0 - t * 0.55) * 4.5))
                nx = -math.sin(rad)
                ny = math.cos(rad)
                for k in range(1, llen + 1):
                    c.put(int(px + nx * k), int(py + ny * k), ramp.light if deg < -80 and k > 1 else ramp.mid, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 5.5)
                    c.put(int(px - nx * k), int(py - ny * k), ramp.mid if k == 1 else ramp.shadow, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 5.5)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=2)


def px_reeds(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, cattails: int = 2) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 4.0
    for i in range(6):
        f = (i / 5.0) * 2.0 - 1.0
        x0 = bx + f * w * 0.24
        tx = bx + f * w * 0.34 + rng.uniform(-1.5, 1.5)
        ty = by - h * rng.uniform(0.42, 0.78)
        for s in range(18):
            t = s / 18.0
            px = int(x0 + (tx - x0) * t * t)
            py = int(by + (ty - by) * t)
            col = ramp.light if i < 2 and t > 0.4 else (ramp.mid if i < 4 else ramp.shadow)
            c.put(px, py, col, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 4.0)
    for k in range(cattails):
        cx = int(bx + (k - (cattails - 1) * 0.5) * 6.5)
        top_y = int(by - h * rng.uniform(0.68, 0.84))
        for y in range(top_y - 3, int(by)):
            c.put(cx, y, ramp.shadow, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 6.0)
        for y in range(top_y + 2, top_y + 10):
            for dx in (-1, 0, 1):
                col = ACCENTS["cattail_hi"] if dx == -1 and y < top_y + 7 else ACCENTS["cattail"]
                c.put(cx + dx, y, col, MAT_ACCENT, (48, 26, 16), (78, 42, 24), 8.0)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=2)


def px_glowcap(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, count: int = 3) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    by = h - 5.0
    if count == 1:
        caps = [(w * 0.5, by, h * 0.56, w * 0.30)]
    elif count == 2:
        caps = [(w * 0.35, by, h * 0.42, w * 0.20), (w * 0.62, by, h * 0.58, w * 0.26)]
    else:
        caps = [(w * 0.26, by, h * 0.34, w * 0.16), (w * 0.52, by, h * 0.60, w * 0.25), (w * 0.76, by, h * 0.40, w * 0.17)]
    stem_bark = BarkRamp(outline=(68, 66, 58), deep=(120, 118, 104), shadow=(156, 152, 136), mid=(196, 192, 174), light=(226, 222, 204), hi=(244, 242, 228))
    for cx, base_y, ch, cr in caps:
        cap_y = base_y - ch
        c.draw_capsule(cx, base_y, max(1.4, cr * 0.26), cx, cap_y + 2, max(1.2, cr * 0.20), stem_bark, z_base=2.0)
        ix0, ix1 = int(cx - cr - 1), int(cx + cr + 1)
        iy0, iy1 = int(cap_y - cr * 0.85), int(cap_y + cr * 0.40)
        for y in range(iy0, iy1 + 1):
            for x in range(ix0, ix1 + 1):
                dx = (x - cx) / max(1.0, cr)
                dy = (y - cap_y) / max(1.0, cr * 0.75)
                if dx * dx + dy * dy <= 1.0 and dy <= 0.38:
                    # Underside glowing gills!
                    if dy > 0.16:
                        col = ramp.light if (x % 2 == 0) else ramp.mid
                    else:
                        dot = max(0.0, -dx * 0.45 - dy * 0.65 + 0.35)
                        col = ramp.hi if dot > 0.86 else (ramp.light if dot > 0.62 else (ramp.mid if dot > 0.36 else ramp.shadow))
                    c.put(x, y, col, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 10.0)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.44, shadow_ry=2)


def px_cactus(rng: random.Random, *, w: int, h: int, ramp: FoliageRamp, style: str = "saguaro", bloom: bool = False) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 5.0
    stem = BarkRamp(outline=ramp.outline_sh, deep=ramp.deep, shadow=ramp.shadow, mid=ramp.mid, light=ramp.light, hi=ramp.hi)
    if style == "barrel":
        rx, ry = w * 0.30, h * 0.30
        cy = by - ry
        for y in range(int(cy - ry - 1), int(cy + ry + 1)):
            for x in range(int(bx - rx - 1), int(bx + rx + 1)):
                dx = (x - bx) / max(1.0, rx)
                dy = (y - cy) / max(1.0, ry)
                if dx * dx + dy * dy <= 1.0:
                    rib = math.sin(dx * 11.0)
                    dot = -dx * 0.55 - dy * 0.30 + 0.45 + rib * 0.14
                    col = ramp.hi if dot > 0.85 else (ramp.light if dot > 0.58 else (ramp.mid if dot > 0.34 else (ramp.shadow if dot > 0.14 else ramp.deep)))
                    c.put(x, y, col, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 6.0)
        if bloom:
            for dx, dy in [(-1, 0), (0, -1), (1, 0), (0, 0), (0, 1)]:
                c.put(int(bx + dx), int(cy - ry + dy), ACCENTS["cactus_bloom"], MAT_ACCENT, ramp.outline_sh, ramp.outline_lit, 9.0)
    elif style == "prickly":
        pads = [(bx, by - 6, 6.5, 6.2), (bx - 6.5, by - 13, 5.2, 5.0), (bx + 6.0, by - 12, 5.0, 4.8), (bx + 1.0, by - 19, 4.4, 4.4)]
        for px, py, prx, pry in pads:
            for y in range(int(py - pry - 1), int(py + pry + 1)):
                for x in range(int(px - prx - 1), int(px + prx + 1)):
                    dx = (x - px) / prx
                    dy = (y - py) / pry
                    if dx * dx + dy * dy <= 1.0:
                        dot = -dx * 0.5 - dy * 0.4 + 0.45
                        col = ramp.light if dot > 0.62 else (ramp.mid if dot > 0.36 else ramp.shadow)
                        c.put(x, y, col, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 6.0 + py * -0.05)
            if bloom and py < by - 16:
                for dx, dy in [(-1, 0), (0, -1), (1, 0), (0, 0)]:
                    c.put(int(px + dx), int(py - pry + dy), ACCENTS["cactus_bloom"], MAT_ACCENT, ramp.outline_sh, ramp.outline_lit, 10.0)
    elif style == "agave":
        for i in range(-4, 5):
            ang = -90 + i * 18
            rad = math.radians(ang)
            llen = w * (0.44 - abs(i) * 0.035)
            for s in range(int(llen * 1.4)):
                t = s / (llen * 1.4)
                px = bx + math.cos(rad) * llen * t
                py = by + math.sin(rad) * llen * t
                col = ramp.hi if i < -1 and t > 0.65 else (ramp.light if i < 0 else (ramp.mid if i < 2 else ramp.shadow))
                c.put(int(px), int(py), col, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 6.0 - abs(i) * 0.1)
                if t < 0.6:
                    c.put(int(px + 1), int(py), ramp.shadow, MAT_LEAF, ramp.outline_sh, ramp.outline_lit, 5.5 - abs(i) * 0.1)
    else:  # saguaro
        br = max(3.0, w * 0.105)
        top_y = h * 0.16
        c.draw_capsule(bx, by, br, bx, top_y, br * 0.92, stem, z_base=2.0)
        c.draw_capsule(bx - br * 0.6, by - h * 0.38, br * 0.68, bx - w * 0.28, by - h * 0.38, br * 0.62, stem, z_base=1.5)
        c.draw_capsule(bx - w * 0.28, by - h * 0.38, br * 0.62, bx - w * 0.28, by - h * 0.62, br * 0.56, stem, z_base=1.5)
        c.draw_capsule(bx + br * 0.6, by - h * 0.46, br * 0.65, bx + w * 0.28, by - h * 0.46, br * 0.60, stem, z_base=1.5)
        c.draw_capsule(bx + w * 0.28, by - h * 0.46, br * 0.60, bx + w * 0.28, by - h * 0.72, br * 0.54, stem, z_base=1.5)
        if bloom:
            for dx, dy in [(-1, 0), (0, -1), (1, 0), (0, 0)]:
                c.put(int(bx + dx), int(top_y - br + dy), ACCENTS["cactus_bloom"], MAT_ACCENT, ramp.outline_sh, ramp.outline_lit, 9.0)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=2)
