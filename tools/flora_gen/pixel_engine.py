"""V3 Pro Pixel-Art Flora Engine — true native-grid synthesis.

Implements the exact techniques separating master-grade 16-bit RPG foliage from vector clip-art:
1. **3D Tapered Capsule Skeletons**: Organic branching trunks, asymmetric splayed buttress roots,
   visible crooked inner boughs, cylindrical top-left normal shading, wrapping bark-plate furrows,
   and vertical Ambient Occlusion directly under the canopy crown.
2. **3D Volumetric Crowns + Hand-Crafted Leaf-Bundle Stamper** (Slynyrd / normal-lit foliage method):
   Each crown lobe is a real 3D ellipsoid anchored to branch tips. We compute surface normals,
   top-left directional sunlight, AND sphere-to-sphere ray-cast Ambient Occlusion, then stamp
   hundreds of crisp pixel-art leaf-bundle sprites (oak clusters, fine birch/acacia sprays,
   drooping conifer needle fans, weeping willow ribbons, feather palm fronds, blossom petal tufts,
   snow pillows) depth-sorted back-to-front so every single cluster pokes organically out of the
   silhouette with individual sunlit top pixels and deep cool undersides!
3. **Selective Outlines (Sel-Out)**: Outer edges dynamically adopt each material's darkest
   hue-shifted ink tone, lifted subtly on the top-left sunlit face so sprites integrate seamlessly
   into the world without harsh uniform black sticker borders.
4. **Rooted Ground Details**: Tiny moss tufts / grass wisps / fallen petals / soft shadow ellipse
   anchoring every tree cleanly into the ground.
"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass
from typing import Sequence

from PIL import Image

from palettes_v3 import ACCENTS, BARK, BarkRamp, FOLIAGE, FoliageRamp, RGB

RGBA = tuple[int, int, int, int]

# Sun direction in image space (x right, y down, z toward camera): top-left-front
_SL = math.sqrt(0.48 * 0.48 + 0.62 * 0.62 + 0.62 * 0.62)
SUN = (-0.48 / _SL, -0.62 / _SL, 0.62 / _SL)


# ============================================================================
# Hand-crafted pixel-art leaf-bundle stamps ('.' empty, '0'=shadow, '1'=mid, '2'=lit)
# ============================================================================

BROAD_STAMPS: list[list[str]] = [
    [
        "..221..",
        ".22110.",
        "2111100",
        "111000.",
        ".0000..",
    ],
    [
        ".221...",
        "221110.",
        "2111000",
        ".11000.",
        "..00...",
    ],
    [
        "..2221...",
        ".221110..",
        "22111100.",
        "11110000.",
        ".100000..",
        "..00.0...",
    ],
    [
        "...211..",
        ".221110.",
        "21111100",
        "1110000.",
        ".0000...",
    ],
    [
        ".211.",
        "21100",
        "1100.",
        ".00..",
    ],
]

FINE_STAMPS: list[list[str]] = [
    [
        ".2211..",
        "211100.",
        ".00.00.",
    ],
    [
        "..2110.",
        "2111100",
        ".0.00..",
    ],
    [
        ".211.",
        "21100",
        ".00..",
    ],
]

NEEDLE_STAMPS: list[list[str]] = [
    [
        "..211..",
        ".21110.",
        "2110100",
        "00.0.00",
    ],
    [
        "..2211...",
        ".211110..",
        "21101100.",
        "00.00.00.",
    ],
    [
        ".2110.",
        "210100",
        "0..0.0",
    ],
]

BLOSSOM_STAMPS: list[list[str]] = [
    [
        ".2.2.",
        "22110",
        ".110.",
        "100.0",
    ],
    [
        "..221..",
        ".21110.",
        "2110100",
        ".00.00.",
    ],
    [
        ".21.",
        "2110",
        ".00.",
    ],
]

SNOW_STAMPS: list[list[str]] = [
    [
        ".2221..",
        "221110.",
        ".00000.",
    ],
    [
        "..221..",
        ".21110.",
        "110000.",
    ],
]


def _flip_stamp(st: list[str], fx: bool) -> list[str]:
    return [row[::-1] for row in st] if fx else st


# ============================================================================
# Layered Pixel Canvas with Material Tags (for crisp Sel-Out!)
# ============================================================================

# Material group tags for selective outline color selection
MAT_NONE = 0
MAT_BARK = 1
MAT_LEAF = 2
MAT_SNOW = 3
MAT_ACCENT = 4


class PixelCanvas:
    def __init__(self, w: int, h: int) -> None:
        self.w = w
        self.h = h
        self.col: list[RGB | None] = [None] * (w * h)
        self.mat: list[int] = [MAT_NONE] * (w * h)
        self.depth: list[float] = [-1e9] * (w * h)
        self.out_sh: list[RGB] = [(0, 0, 0)] * (w * h)
        self.out_lit: list[RGB] = [(0, 0, 0)] * (w * h)

    @inline_dec if False else (lambda f: f)
    def put(
        self,
        x: int,
        y: int,
        c: RGB,
        mat: int,
        out_sh: RGB,
        out_lit: RGB,
        z: float = 0.0,
    ) -> None:
        if 0 <= x < self.w and 0 <= y < self.h:
            i = y * self.w + x
            if z >= self.depth[i]:
                self.col[i] = c
                self.mat[i] = mat
                self.depth[i] = z
                self.out_sh[i] = out_sh
                self.out_lit[i] = out_lit

    def get(self, x: int, y: int) -> RGB | None:
        if 0 <= x < self.w and 0 <= y < self.h:
            return self.col[y * self.w + x]
        return None

    def get_mat(self, x: int, y: int) -> int:
        if 0 <= x < self.w and 0 <= y < self.h:
            return self.mat[y * self.w + x]
        return MAT_NONE

    def stamp_leaf(
        self,
        cx: int,
        cy: int,
        stamp: list[str],
        ramp: FoliageRamp,
        light_val: float,
        z: float,
        *,
        mat: int = MAT_LEAF,
        accent: RGB | None = None,
        rng: random.Random | None = None,
    ) -> None:
        """Stamp one pixel-art leaf bundle colored from its 3D normal lighting."""
        # Map continuous lighting [0..1] into ramp indices cleanly (5 tones inside leaf!)
        if light_val > 0.80:
            c2, c1, c0 = ramp.hi, ramp.light, ramp.mid
        elif light_val > 0.60:
            c2, c1, c0 = ramp.light, ramp.mid, ramp.shadow
        elif light_val > 0.40:
            c2, c1, c0 = ramp.mid, ramp.mid, ramp.shadow
        elif light_val > 0.22:
            c2, c1, c0 = ramp.mid, ramp.shadow, ramp.deep
        else:
            c2, c1, c0 = ramp.shadow, ramp.deep, ramp.deep

        sh = len(stamp)
        sw = len(stamp[0])
        ox = cx - sw // 2
        oy = cy - sh // 2
        for ry, row in enumerate(stamp):
            for rx, ch in enumerate(row):
                if ch == ".":
                    continue
                col = c2 if ch == "2" else (c1 if ch == "1" else c0)
                if accent and ch == "2" and rng and rng.random() < 0.35:
                    col = accent
                # Tiny micro depth jitter breaks flat seams between overlapping bundles
                self.put(ox + rx, oy + ry, col, mat, ramp.outline_sh, ramp.outline_lit, z + (0.04 if ch == "2" else 0.0))

    def draw_capsule(
        self,
        x0: float,
        y0: float,
        r0: float,
        x1: float,
        y1: float,
        r1: float,
        bark: BarkRamp,
        *,
        ao_top_y: float = -1e9,
        ao_span: float = 18.0,
        z_base: float = 0.0,
        rng: random.Random | None = None,
        lenticels: bool = False,
        rings: bool = False,
        moss: FoliageRamp | None = None,
        moss_above_y: float = 1e9,
    ) -> None:
        """Render a 3D cylindrical tapered bark branch/trunk with normal shading & furrows."""
        dx, dy = x1 - x0, y1 - y0
        seg_len2 = max(1e-4, dx * dx + dy * dy)
        seg_len = math.sqrt(seg_len2)
        pad = int(math.ceil(max(r0, r1))) + 1
        bx0 = max(0, int(math.floor(min(x0, x1))) - pad)
        bx1 = min(self.w - 1, int(math.ceil(max(x0, x1))) + pad)
        by0 = max(0, int(math.floor(min(y0, y1))) - pad)
        by1 = min(self.h - 1, int(math.ceil(max(y0, y1))) + pad)
        nx_seg = -dy / seg_len
        ny_seg = dx / seg_len

        for y in range(by0, by1 + 1):
            for x in range(bx0, bx1 + 1):
                t = ((x - x0) * dx + (y - y0) * dy) / seg_len2
                if t < -0.05 or t > 1.05:
                    continue
                tc = max(0.0, min(1.0, t))
                px = x0 + dx * tc
                py = y0 + dy * tc
                rad = r0 + (r1 - r0) * tc
                dist_x = (x - px) * nx_seg + (y - py) * ny_seg
                dist = math.hypot(x - px, y - py)
                if dist > rad:
                    continue
                u = max(-1.0, min(1.0, dist_x / max(0.5, rad)))
                # Ensure lit normal always points toward left/up side of screen
                if nx_seg > 0:
                    u = -u
                nz = math.sqrt(max(0.0, 1.0 - u * u))
                # Cylindrical Lambert light from top-left
                dot = max(0.0, -u * 0.72 + nz * 0.68)
                # Wrapping bark plate furrows (clean vertical ridges, zero uniform noise!)
                furrow = math.sin(u * 9.5 + tc * seg_len * 0.22 + (x * 0.13))
                if rad >= 2.6 and not lenticels and not rings and furrow < -0.78:
                    dot -= 0.26
                if rings and rad >= 2.0:
                    ring_pos = (tc * seg_len) % 4.5
                    if ring_pos < 0.9:
                        dot -= 0.28
                    elif ring_pos < 1.8:
                        dot += 0.10
                # Vertical AO darkening directly under canopy crown
                if y < ao_top_y + ao_span:
                    ao_t = max(0.0, min(1.0, (y - ao_top_y) / max(1.0, ao_span)))
                    dot *= (0.48 + 0.52 * ao_t)
                # Map dot into 5-tone bark ramp
                if dot > 0.78:
                    c = bark.hi
                elif dot > 0.60:
                    c = bark.light
                elif dot > 0.42:
                    c = bark.mid
                elif dot > 0.24:
                    c = bark.shadow
                else:
                    c = bark.deep

                # Birch horizontal dark lenticels
                if lenticels and rad >= 1.6:
                    band = int(tc * seg_len)
                    if band % 4 == 1 and abs(u + ((band * 7) % 5 - 2) * 0.20) < 0.42:
                        c = ACCENTS["birch_mark"]

                # Occasional damp moss climbing base of trunk
                if moss is not None and y >= moss_above_y and u < 0.1 and ((x * 13 + y * 7) % 11 == 0):
                    c = moss.mid if u < -0.3 else moss.shadow

                self.put(x, y, c, MAT_BARK, bark.outline, bark.deep, z_base + nz * 2.0)

    def apply_sel_out(self) -> None:
        """Apply clean 1px selective colored outline around exterior edges."""
        marks: list[tuple[int, int, RGB, int]] = []
        for y in range(self.h):
            for x in range(self.w):
                if self.col[y * self.w + x] is not None:
                    continue
                # Check 4-neighbors; prefer pixel whose direction matches silhouette normal
                best = None
                is_lit_edge = False
                for dx, dy in ((1, 0), (0, 1), (-1, 0), (0, -1)):
                    nx, ny = x + dx, y + dy
                    if 0 <= nx < self.w and 0 <= ny < self.h:
                        ni = ny * self.w + nx
                        if self.col[ni] is not None:
                            # If solid neighbor is BELOW or RIGHT of empty pixel, this is a top-left sunlit edge!
                            if dx == 1 or dy == 1:
                                is_lit_edge = True
                            best = ni
                            break
                if best is not None:
                    col = self.out_lit[best] if is_lit_edge else self.out_sh[best]
                    marks.append((x, y, col, self.mat[best]))
        for x, y, col, mt in marks:
            i = y * self.w + x
            self.col[i] = col
            self.mat[i] = mt

    def to_image(self, *, shadow_rx_ratio: float = 0.36, shadow_ry: int = 3, min_base_offset: int = 3) -> tuple[Image.Image, dict[str, int]]:
        """Tight-trim, ground-center, add crisp translucent contact shadow ellipse."""
        xs = [x for y in range(self.h) for x in range(self.w) if self.col[y * self.w + x] is not None]
        ys = [y for y in range(self.h) for x in range(self.w) if self.col[y * self.w + x] is not None]
        if not xs:
            raise ValueError("Empty pixel canvas")
        x0, x1 = min(xs), max(xs)
        y0, y1 = min(ys), max(ys)
        cw = x1 - x0 + 1
        ch = y1 - y0 + 1
        base_off = max(min_base_offset, shadow_ry)
        out_w = max(18, cw + 4)
        out_h = max(16, ch + base_off + 1)
        ox = (out_w - cw) // 2

        img = Image.new("RGBA", (out_w, out_h), (0, 0, 0, 0))
        px = img.load()
        colors = set()
        for y in range(ch):
            for x in range(cw):
                c = self.col[(y0 + y) * self.w + (x0 + x)]
                if c is not None:
                    px[ox + x, y] = (c[0], c[1], c[2], 255)
                    colors.add(c)

        # Contact shadow anchored strictly to trunk base center
        bot_start = max(0, ch - max(3, ch // 9))
        bot_xs = [ox + x for y in range(bot_start, ch) for x in range(cw) if self.col[(y0 + y) * self.w + (x0 + x)] is not None]
        scx = sum(bot_xs) / len(bot_xs) if bot_xs else out_w * 0.5
        base_row = ch - 1
        scy = base_row + 1
        base_span = (max(bot_xs) - min(bot_xs) + 1) if bot_xs else cw * 0.4
        srx = max(5.0, min(out_w * 0.46, max(base_span * 1.15, cw * shadow_rx_ratio)))
        sry = max(2.0, float(shadow_ry))
        for y in range(max(0, int(scy - sry)), min(out_h, int(scy + sry) + 1)):
            for x in range(max(0, int(scx - srx)), min(out_w, int(scx + srx) + 1)):
                if px[x, y][3] != 0:
                    continue
                dx = (x - scx) / (srx + 0.35)
                dy = (y - scy) / (sry + 0.35)
                d = dx * dx + dy * dy
                if d <= 1.0:
                    a = 108 if d < 0.45 else (76 if d < 0.78 else 42)
                    px[x, y] = (12, 18, 28, a)

        return img, {
            "width": out_w,
            "height": out_h,
            "base_offset_y": out_h - 1 - base_row,
            "colors": len(colors),
        }


# ============================================================================
# 3D Volumetric Crown Lobe + Normal-Lit Leaf-Bundle Scattering
# ============================================================================

@dataclass
class CrownLobe:
    cx: float
    cy: float
    cz: float
    rx: float
    ry: float
    rz: float


def _fill_volumetric_crown(
    canvas: PixelCanvas,
    lobes: Sequence[CrownLobe],
    ramp: FoliageRamp,
    stamps: list[list[str]],
    rng: random.Random,
    *,
    density: float = 0.24,
    accent: RGB | None = None,
    snow: FoliageRamp | None = None,
    mat: int = MAT_LEAF,
    inner_fill: bool = True,
) -> None:
    """Stamp hundreds of depth-sorted leaf bundles onto 3D lobes with sphere-to-sphere AO."""
    # Compute global crown bounding box for height ambient occlusion
    y_min = min(l.cy - l.ry for l in lobes)
    y_max = max(l.cy + l.ry for l in lobes)
    y_span = max(1.0, y_max - y_min)

    def light_at(px: float, py: float, pz: float, own: CrownLobe) -> float:
        # Surface normal on owning ellipsoid
        nx = (px - own.cx) / max(1.0, own.rx * own.rx)
        ny = (py - own.cy) / max(1.0, own.ry * own.ry)
        nz = (pz - own.cz) / max(1.0, own.rz * own.rz)
        nl = math.sqrt(nx * nx + ny * ny + nz * nz) or 1.0
        nx, ny, nz = nx / nl, ny / nl, nz / nl

        ndotl = max(0.0, nx * SUN[0] + ny * SUN[1] + nz * SUN[2])
        # Hemisphere height gradient (lower leaves darken naturally)
        h_frac = max(0.0, min(1.0, (y_max - py) / y_span))
        # Ray-stepped ambient occlusion against *other* crown lobes toward sun
        ao = 1.0
        for other in lobes:
            if other is own:
                continue
            for step in (6.0, 12.0, 19.0):
                sx = px + SUN[0] * step
                sy = py + SUN[1] * step
                sz = pz + SUN[2] * step
                dx = (sx - other.cx) / max(1.0, other.rx)
                dy = (sy - other.cy) / max(1.0, other.ry)
                dz = (sz - other.cz) / max(1.0, other.rz)
                if dx * dx + dy * dy + dz * dz < 0.92:
                    ao -= 0.22
                    break
        lit = (0.14 + 0.68 * ndotl + 0.24 * h_frac) * max(0.32, ao)
        return max(0.0, min(1.0, lit + rng.uniform(-0.06, 0.06)))

    # 1. Optional deep solid recessed under-core so leaf gaps reveal rich dark foliage (never empty sky!)
    if inner_fill:
        for l in lobes:
            ix0 = max(0, int(l.cx - l.rx * 0.80))
            ix1 = min(canvas.w - 1, int(l.cx + l.rx * 0.80))
            iy0 = max(0, int(l.cy - l.ry * 0.72))
            iy1 = min(canvas.h - 1, int(l.cy + l.ry * 0.82))
            for y in range(iy0, iy1 + 1):
                for x in range(ix0, ix1 + 1):
                    dx = (x - l.cx) / max(1.0, l.rx * 0.80)
                    dy = (y - l.cy) / max(1.0, l.ry * 0.76)
                    if dx * dx + dy * dy <= 1.0:
                        zz = l.cz + math.sqrt(max(0.0, 1.0 - dx * dx - dy * dy)) * l.rz * 0.35 - 3.5
                        canvas.put(x, y, ramp.deep, mat, ramp.outline_sh, ramp.outline_lit, zz)

    # 2. Sample dense leaf-bundle points across every 3D lobe surface, sort back-to-front
    bundles: list[tuple[float, float, float, float, CrownLobe, list[str]]] = []
    for l in lobes:
        area = math.pi * l.rx * l.ry
        count = max(14, int(area * density))
        for _ in range(count):
            # Biased toward visible upper-front hemisphere with organic rim jitter
            theta = rng.uniform(0.0, math.tau)
            rr = math.sqrt(rng.uniform(0.02, 1.02))
            lx = l.cx + math.cos(theta) * l.rx * rr
            ly = l.cy + math.sin(theta) * l.ry * rr * (0.94 if math.sin(theta) < 0 else 0.90)
            nz_part = math.sqrt(max(0.0, 1.0 - min(0.99, rr * rr)))
            lz = l.cz + nz_part * l.rz + rng.uniform(-1.5, 1.5)
            st = _flip_stamp(rng.choice(stamps), rng.random() < 0.5)
            bundles.append((lz, lx, ly, light_at(lx, ly, lz, l), l, st))

    # Paint strictly back-to-front so front leaf bundles naturally overlap & pop!
    bundles.sort(key=lambda b: b[0])
    for lz, lx, ly, lv, _, st in bundles:
        canvas.stamp_leaf(int(round(lx)), int(round(ly)), st, ramp, lv, lz, mat=mat, accent=accent, rng=rng)

    # 3. Optional crisp sculpted snow caps resting on top-facing surfaces of lobes
    if snow is not None:
        s_bundles: list[tuple[float, float, float, float, list[str]]] = []
        for l in lobes:
            count = max(8, int(l.rx * 1.45))
            for _ in range(count):
                dx = rng.uniform(-0.82, 0.78)
                if abs(dx) > 0.85:
                    continue
                lx = l.cx + dx * l.rx
                ly = l.cy - math.sqrt(max(0.0, 1.0 - dx * dx)) * l.ry * rng.uniform(0.45, 0.92)
                lz = l.cz + l.rz * 0.75 + (1.0 - abs(dx)) * 3.0
                lv = max(0.0, min(1.0, 0.55 - dx * 0.38 + rng.uniform(-0.08, 0.12)))
                st = _flip_stamp(rng.choice(SNOW_STAMPS), rng.random() < 0.5)
                s_bundles.append((lz, lx, ly, lv, st))
        s_bundles.sort(key=lambda b: b[0])
        for lz, lx, ly, lv, st in s_bundles:
            canvas.stamp_leaf(int(round(lx)), int(round(ly)), st, snow, lv, lz + 4.0, mat=MAT_SNOW)


# ============================================================================
# Species-specific V3 Pro Pixel-Art Builders
# ============================================================================

def _draw_roots_and_trunk(
    c: PixelCanvas,
    bx: float,
    by: float,
    top_x: float,
    top_y: float,
    base_r: float,
    top_r: float,
    bark: BarkRamp,
    rng: random.Random,
    *,
    flare: float = 1.50,
    roots: int = 4,
    lenticels: bool = False,
    rings: bool = False,
    moss: FoliageRamp | None = None,
    ao_span: float = 20.0,
) -> None:
    # Sturdy grounded roots curving gently downward into soil (not spider-splayed)
    for i in range(roots):
        t = (i / max(1, roots - 1)) * 2.0 - 1.0 if roots > 1 else 0.0
        rx = bx + (t + rng.uniform(-0.14, 0.14)) * base_r * flare * 1.28
        ry = by + (1.3 if abs(t) < 0.4 else rng.uniform(-0.2, 0.8))
        c.draw_capsule(
            bx + t * base_r * 0.40, by - base_r * 1.30, max(1.4, base_r * 0.56),
            rx, ry, 1.05, bark, z_base=-0.5 + (0.6 if abs(t) < 0.4 else 0.0), rng=rng, moss=moss, moss_above_y=by - 4,
        )
    # Main curved trunk (2-segment gentle S-curve!)
    mid_x = (bx + top_x) * 0.5 + rng.uniform(-2.0, 2.0)
    mid_y = (by + top_y) * 0.5
    mid_r = (base_r + top_r) * 0.52
    c.draw_capsule(bx, by, base_r * 1.08, mid_x, mid_y, mid_r, bark, ao_top_y=top_y - 3, ao_span=ao_span, z_base=0.0, rng=rng, lenticels=lenticels, rings=rings, moss=moss, moss_above_y=by - 9)
    c.draw_capsule(mid_x, mid_y, mid_r, top_x, top_y, top_r, bark, ao_top_y=top_y - 3, ao_span=ao_span, z_base=0.0, rng=rng, lenticels=lenticels, rings=rings)
    # Subtle dark root-tuck moss tufts flanking base
    if moss is not None:
        for side in (-1, 1):
            mx = int(bx + side * base_r * rng.uniform(0.95, 1.35))
            c.stamp_leaf(mx, int(by), FINE_STAMPS[2], moss, 0.68 if side < 0 else 0.35, 3.0)


def px_broadleaf(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    crown_style: str = "round",  # round | wide | vase | tiered | pointed | crooked | twin
    accent: RGB | None = None,
    snow: FoliageRamp | None = None,
    moss: FoliageRamp | None = None,
    lenticels: bool = False,
    blossom: bool = False,
) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5 + rng.uniform(-1.5, 1.5)
    by = h - 6.0
    trunk_h = h * rng.uniform(0.28, 0.35 if crown_style != "vase" else 0.42)
    base_r = max(2.2, min(6.6, w * rng.uniform(0.055, 0.072)))
    if lenticels:
        base_r *= 0.68
    top_r = max(1.5, base_r * 0.58)
    lean = rng.uniform(-w * 0.05, w * 0.05)
    if crown_style == "crooked":
        lean = rng.choice([-1, 1]) * w * 0.14
    top_x = bx + lean
    top_y = by - trunk_h

    if crown_style == "twin":
        _draw_roots_and_trunk(c, bx - 2, by, bx - w * 0.16, top_y + 4, base_r * 0.72, top_r * 0.64, bark, rng, roots=2, lenticels=lenticels, moss=moss)
        _draw_roots_and_trunk(c, bx + 2, by, bx + w * 0.14, top_y - 2, base_r * 0.84, top_r * 0.72, bark, rng, roots=2, lenticels=lenticels, moss=moss)
    else:
        _draw_roots_and_trunk(c, bx, by, top_x, top_y, base_r, top_r, bark, rng, roots=4 if base_r > 3.2 else 3, lenticels=lenticels, moss=moss, ao_span=max(12.0, trunk_h * 0.55))

    # Visible crooked primary boughs reaching out into the lower canopy
    if crown_style != "twin":
        for side in (-1, 1):
            ex = top_x + side * w * rng.uniform(0.18, 0.25)
            ey = top_y - h * rng.uniform(0.07, 0.13)
            c.draw_capsule(top_x, top_y + 4, top_r * 0.72, ex, ey, max(1.1, top_r * 0.42), bark, ao_top_y=top_y - 10, ao_span=14, z_base=-0.2)

    # Space-colonization-inspired crown lobes anchored to branches!
    cy = top_y - h * 0.16
    cw = w * 0.35
    ch = h * 0.21
    lobes: list[CrownLobe] = []
    if crown_style == "wide":
        pts = [
            (-0.62, 0.24, -4, 0.52, 0.56), (0.62, 0.26, -4, 0.50, 0.54),
            (-0.18, 0.18, 6, 0.56, 0.58), (0.28, 0.12, 4, 0.52, 0.56),
            (-0.44, -0.26, 2, 0.48, 0.54), (0.40, -0.24, 2, 0.46, 0.50),
            (-0.04, -0.50, 8, 0.54, 0.56),
        ]
    elif crown_style == "vase":
        pts = [
            (-0.56, -0.06, -2, 0.48, 0.54), (0.54, -0.02, -2, 0.46, 0.52),
            (-0.22, -0.46, 6, 0.52, 0.54), (0.26, -0.42, 4, 0.48, 0.52),
            (0.0, -0.74, 8, 0.46, 0.44),
        ]
    elif crown_style == "tiered":
        pts = [
            (-0.48, 0.32, -2, 0.46, 0.44), (0.50, 0.30, -2, 0.44, 0.42),
            (-0.10, -0.06, 6, 0.56, 0.48), (0.26, -0.14, 2, 0.44, 0.42),
            (-0.16, -0.52, 6, 0.46, 0.44), (0.10, -0.82, 8, 0.32, 0.32),
        ]
    elif crown_style == "pointed":
        pts = [
            (-0.52, 0.26, -2, 0.46, 0.50), (0.50, 0.20, -2, 0.48, 0.50),
            (0.04, 0.02, 6, 0.56, 0.58), (-0.30, -0.28, 2, 0.44, 0.48),
            (0.28, -0.32, 2, 0.42, 0.46), (-0.06, -0.68, 6, 0.38, 0.48),
            (0.02, -0.96, 8, 0.24, 0.32),
        ]
    elif crown_style == "twin":
        pts = [
            (-0.58, 0.14, 2, 0.48, 0.56), (0.48, -0.08, 4, 0.54, 0.62),
            (-0.34, -0.32, 6, 0.42, 0.48), (0.34, -0.46, 6, 0.40, 0.44),
        ]
    else:
        pts = [
            (-0.50, 0.26, -2, 0.48, 0.54), (0.50, 0.22, -2, 0.46, 0.52),
            (-0.04, 0.08, 6, 0.58, 0.62), (-0.28, -0.34, 4, 0.50, 0.54),
            (0.26, -0.38, 2, 0.46, 0.50), (-0.02, -0.56, 8, 0.38, 0.40),
        ]

    for ox, oy, oz, rxm, rym in pts:
        lobes.append(CrownLobe(
            top_x + ox * cw + rng.uniform(-1.2, 1.2),
            cy + oy * ch + rng.uniform(-1.2, 1.2),
            float(oz) + 10.0,
            max(4.5, cw * rxm),
            max(4.0, ch * rym),
            max(5.0, cw * rxm * 0.85),
        ))

    stamps = BLOSSOM_STAMPS if blossom else (FINE_STAMPS if lenticels else BROAD_STAMPS)
    _fill_volumetric_crown(
        c, lobes, foliage, stamps, rng,
        density=0.22 if w < 70 else 0.18,
        accent=accent, snow=snow,
    )

    # Falling blossom petals resting in grass beside trunk
    if blossom:
        for _ in range(5):
            px = int(rng.uniform(w * 0.16, w * 0.84))
            py = int(rng.uniform(by - 2, by + 1))
            c.put(px, py, ACCENTS["blossom_drop"], MAT_ACCENT, foliage.outline_sh, foliage.outline_lit, 2.0)

    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.38, shadow_ry=3 if h < 120 else 4)


def px_conifer(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    style: str = "spruce",  # spruce | fir | scots | krummholz | twin
    snow: FoliageRamp | None = None,
) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    base_r = max(2.0, min(5.4, w * 0.068))
    lean = rng.uniform(-2.0, 2.0)
    if style in ("scots", "krummholz"):
        lean = rng.choice([-1, 1]) * w * 0.14
    top_x = bx + lean
    top_y = h * (0.14 if style != "scots" else 0.34)

    if style == "twin":
        _draw_roots_and_trunk(c, bx - 3, by, bx - w * 0.12, h * 0.22, base_r * 0.72, 1.2, bark, rng, roots=2)
        _draw_roots_and_trunk(c, bx + 3, by, bx + w * 0.08, h * 0.14, base_r * 0.88, 1.3, bark, rng, roots=2)
    else:
        _draw_roots_and_trunk(c, bx, by, top_x, top_y, base_r, 1.2, bark, rng, roots=3, ao_span=14)

    if style == "scots":
        pads = [
            (top_x - w * 0.22, h * 0.38, w * 0.22, h * 0.095),
            (top_x + w * 0.18, h * 0.30, w * 0.24, h * 0.10),
            (top_x - w * 0.02, h * 0.20, w * 0.28, h * 0.11),
            (top_x + w * 0.06, h * 0.12, w * 0.18, h * 0.075),
        ]
        lobes = []
        for px, py, prx, pry in pads:
            c.draw_capsule(top_x, h * 0.42, 1.8, px, py + 2, 1.0, bark, z_base=-0.2)
            lobes.append(CrownLobe(px, py, 10.0, prx, pry, prx * 0.85))
        _fill_volumetric_crown(c, lobes, foliage, NEEDLE_STAMPS, rng, density=0.22, snow=snow)
        c.apply_sel_out()
        return c.to_image(shadow_rx_ratio=0.34, shadow_ry=3)

    tiers = 4 if style == "krummholz" else max(5, min(7, int(h // 19)))
    y_start = by - h * (0.20 if style == "fir" else 0.25)
    y_end = h * 0.11
    lobes = []
    for i in range(tiers):
        t = i / max(1, tiers - 1)
        ty = y_start + (y_end - y_start) * t
        tx = bx + (top_x - bx) * (0.2 + 0.8 * t)
        # Wider conical skirt at base, sharp taper toward spire!
        span = w * (0.48 if style == "fir" else 0.44) * ((1.0 - t * 0.78) ** 0.92) + 2.6
        ry = max(3.4, (y_start - y_end) / tiers * 0.68)
        lobes.append(CrownLobe(tx - span * 0.48, ty + ry * 0.34, 5.0 + t * 5.0, span * 0.56, ry * 0.82, span * 0.48))
        lobes.append(CrownLobe(tx + span * 0.48, ty + ry * 0.36, 5.0 + t * 5.0, span * 0.54, ry * 0.80, span * 0.48))
        lobes.append(CrownLobe(tx, ty - ry * 0.10, 9.0 + t * 5.0, span * 0.60, ry * 0.96, span * 0.54))
    lobes.append(CrownLobe(top_x, y_end - 3.5, 15.0, max(2.8, w * 0.065), max(4.2, h * 0.055), 3.6))

    _fill_volumetric_crown(c, lobes, foliage, NEEDLE_STAMPS, rng, density=0.28, snow=snow)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.35, shadow_ry=3 if h < 120 else 4)


def px_willow(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    moss: FoliageRamp | None = None,
) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    top_y = by - h * 0.36
    base_r = max(3.2, w * 0.065)
    _draw_roots_and_trunk(c, bx, by, bx, top_y, base_r, base_r * 0.58, bark, rng, flare=2.0, roots=4, moss=moss)

    # Back cascading vine drapes (behind trunk center)
    n_vines = max(12, int(w // 4.2))
    for i in range(n_vines):
        f = i / max(1, n_vines - 1)
        if 0.44 < f < 0.56:
            continue
        vx = bx + (f - 0.5) * w * 0.80
        vy0 = top_y - h * (0.28 - abs(f - 0.5) * 0.28)
        vlen = int(h * rng.uniform(0.32, 0.56) * (1.0 - abs(f - 0.5) * 0.38))
        sway = rng.uniform(-2.0, 2.0)
        for dy in range(vlen):
            t = dy / max(1, vlen)
            px = int(round(vx + sway * t * t))
            py = int(round(vy0 + dy))
            col = foliage.deep if (t > 0.65 or i % 3 == 0) else foliage.shadow
            c.put(px, py, col, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, 2.0)
            if t < 0.75 and dy % 3 != 0:
                c.put(px + 1, py, foliage.deep, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, 1.9)

    lobes = [
        CrownLobe(bx - w * 0.24, top_y - h * 0.12, 10.0, w * 0.22, h * 0.14, 14.0),
        CrownLobe(bx + w * 0.24, top_y - h * 0.10, 10.0, w * 0.22, h * 0.14, 14.0),
        CrownLobe(bx - w * 0.08, top_y - h * 0.22, 13.0, w * 0.24, h * 0.15, 16.0),
        CrownLobe(bx + w * 0.12, top_y - h * 0.20, 12.0, w * 0.22, h * 0.14, 14.0),
    ]
    _fill_volumetric_crown(c, lobes, foliage, FINE_STAMPS, rng, density=0.25)

    # Front sunlit swaying willow ribbons with notched leaf ticks
    for i in range(n_vines - 1):
        f = (i + 0.5) / max(1, n_vines - 1)
        if 0.45 < f < 0.55 and rng.random() < 0.75:
            continue
        vx = bx + (f - 0.5) * w * 0.76
        vy0 = top_y - h * (0.24 - abs(f - 0.5) * 0.24)
        vlen = int(h * rng.uniform(0.22, 0.46) * (1.0 - abs(f - 0.5) * 0.34))
        sway = rng.uniform(-1.8, 1.8)
        for dy in range(vlen):
            t = dy / max(1, vlen)
            px = int(round(vx + sway * t * t))
            py = int(round(vy0 + dy))
            col = foliage.hi if (f < 0.35 and t < 0.28) else (foliage.light if (f < 0.45 and t < 0.65) else (foliage.mid if f < 0.72 else foliage.shadow))
            c.put(px, py, col, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, 24.0)
            if t < 0.7 and dy % 2 == 0:
                c.put(px + (1 if f > 0.5 else -1), py, foliage.mid if f < 0.5 else foliage.shadow, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, 23.5)

    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=3)


def px_acacia(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    twin_tier: bool = False,
) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    fork_y = by - h * 0.32
    base_r = max(2.4, w * 0.044)
    _draw_roots_and_trunk(c, bx, by, bx + rng.uniform(-2, 2), fork_y, base_r, base_r * 0.68, bark, rng, roots=3)

    pads = [
        (bx - w * 0.26, h * 0.31, w * 0.25, h * 0.09),
        (bx + w * 0.26, h * 0.34, w * 0.24, h * 0.085),
        (bx, h * 0.21, w * 0.31, h * 0.10),
    ]
    if twin_tier:
        pads.append((bx - w * 0.13, h * 0.44, w * 0.18, h * 0.07))
    lobes = []
    for px, py, prx, pry in pads:
        mx = (bx + px) * 0.5
        my = (fork_y + py) * 0.5 + 3.0
        c.draw_capsule(bx, fork_y + 2, base_r * 0.68, mx, my, base_r * 0.48, bark, z_base=-0.2)
        c.draw_capsule(mx, my, base_r * 0.48, px, py + 3, 1.3, bark, z_base=-0.2)
        c.draw_capsule(mx, my, 1.4, px - prx * 0.38, py + 3, 1.0, bark, z_base=-0.2)
        lobes.append(CrownLobe(px, py, 10.0, prx, pry, prx * 0.7))

    _fill_volumetric_crown(c, lobes, foliage, FINE_STAMPS, rng, density=0.30)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=3)


def px_palm(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    lean_dir: int = 1,
    fronds: int = 7,
    fruit: RGB | None = None,
    twin: bool = False,
) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)

    def one_palm(bx: float, by: float, tx: float, ty: float, br: float) -> None:
        segs = max(8, int((by - ty) // 7))
        cx_p = bx + (tx - bx) * 0.25 + lean_dir * w * 0.12
        cy_p = (by + ty) * 0.5
        pts = []
        for i in range(segs + 1):
            t = i / segs
            u = 1.0 - t
            pts.append((u * u * bx + 2 * u * t * cx_p + t * t * tx, u * u * by + 2 * u * t * cy_p + t * t * ty))
        for i in range(segs):
            r0 = br * (1.0 - 0.38 * (i / segs))
            r1 = br * (1.0 - 0.38 * ((i + 1) / segs))
            c.draw_capsule(pts[i][0], pts[i][1], r0, pts[i + 1][0], pts[i + 1][1], r1, bark, z_base=1.0, rings=True)

        if fruit:
            for ox, oy in [(-3, 2), (2, 2), (0, 4)]:
                for dy in range(-2, 3):
                    for dx in range(-2, 3):
                        if dx * dx + dy * dy <= 4:
                            c.put(int(tx + ox + dx), int(ty + oy + dy), fruit if dx < 0 and dy < 0 else bark.shadow, MAT_ACCENT, bark.outline, bark.deep, 5.0)

        angles = [-168, -138, -104, -68, -32, -4, 24, 148][:fronds]
        for deg in angles:
            rad = math.radians(deg + rng.uniform(-5, 5))
            flen = w * rng.uniform(0.36, 0.44)
            ex = tx + math.cos(rad) * flen
            ey = ty + math.sin(rad) * flen * 0.68 + flen * 0.32
            cfx = (tx + ex) * 0.5
            cfy = min(ty, ey) - flen * 0.28
            z_f = 18.0 if deg < -60 else 14.0
            dir_x = 1 if math.cos(rad) >= 0 else -1
            steps = int(flen * 1.4)
            for s in range(steps):
                t = s / max(1, steps)
                u = 1.0 - t
                px = u * u * tx + 2 * u * t * cfx + t * t * ex
                py = u * u * ty + 2 * u * t * cfy + t * t * ey
                spine_c = foliage.hi if (deg < -80 and t < 0.55) else (foliage.light if t < 0.65 else foliage.mid)
                c.put(int(px), int(py), spine_c, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, z_f + 1.0)
                c.put(int(px), int(py) + 1, foliage.deep, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, z_f)
                # Individual feathery hanging leaflets!
                if s % 2 == 0 and t > 0.08:
                    llen = int((1.0 - abs(t - 0.42)) * flen * 0.30 + 2.0)
                    for k in range(1, llen + 1):
                        lx = int(px + dir_x * k * 0.22)
                        ly = int(py + k)
                        lc = foliage.light if (deg < -85 and k < llen * 0.55) else (foliage.mid if k < llen * 0.68 else foliage.shadow)
                        c.put(lx, ly, lc, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, z_f - 0.2)
                        if k < llen * 0.6:
                            c.put(lx - dir_x, ly, foliage.shadow, MAT_LEAF, foliage.outline_sh, foliage.outline_lit, z_f - 0.4)

    by = h - 6.0
    if twin:
        one_palm(w * 0.43, by, w * 0.28, h * 0.30, max(2.8, w * 0.044))
        one_palm(w * 0.56, by, w * 0.66, h * 0.22, max(3.0, w * 0.048))
    else:
        bx = w * (0.40 if lean_dir > 0 else 0.60)
        tx = w * (0.58 if lean_dir > 0 else 0.42)
        one_palm(bx, by, tx, h * 0.24, max(3.2, w * 0.052))

    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.36, shadow_ry=3)


def px_kapok(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    bark: BarkRamp,
    moss: FoliageRamp | None = None,
    aerial_roots: bool = False,
) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    bx = w * 0.5
    by = h - 6.0
    top_y = h * 0.38
    base_r = max(4.2, w * 0.068)
    _draw_roots_and_trunk(c, bx, by, bx, top_y, base_r, base_r * 0.58, bark, rng, flare=2.2, roots=5, moss=moss, ao_span=26)

    for side in (-1, 1):
        c.draw_capsule(bx, top_y + 8, base_r * 0.52, bx + side * w * 0.30, top_y - 6, 2.0, bark, z_base=-0.2)

    if aerial_roots:
        for i in range(6):
            rx = bx + (i - 2.5) * w * 0.12 + rng.uniform(-1.5, 1.5)
            rlen = int(h * rng.uniform(0.24, 0.42))
            for dy in range(rlen):
                c.put(int(rx + math.sin(dy * 0.12 + i) * 1.2), int(top_y - 2 + dy), bark.shadow if dy % 2 else bark.mid, MAT_BARK, bark.outline, bark.deep, 1.5)

    lobes = [
        CrownLobe(bx - w * 0.30, top_y + 0, 8.0, w * 0.21, h * 0.12, 14.0),
        CrownLobe(bx + w * 0.30, top_y - 2, 8.0, w * 0.21, h * 0.12, 14.0),
        CrownLobe(bx - w * 0.12, top_y - h * 0.04, 12.0, w * 0.24, h * 0.13, 16.0),
        CrownLobe(bx + w * 0.14, top_y - h * 0.06, 11.0, w * 0.23, h * 0.13, 16.0),
        CrownLobe(bx - w * 0.24, top_y - h * 0.14, 10.0, w * 0.21, h * 0.12, 14.0),
        CrownLobe(bx + w * 0.24, top_y - h * 0.15, 10.0, w * 0.20, h * 0.11, 14.0),
        CrownLobe(bx, top_y - h * 0.22, 15.0, w * 0.26, h * 0.13, 18.0),
    ]
    _fill_volumetric_crown(c, lobes, foliage, BROAD_STAMPS, rng, density=0.22)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.40, shadow_ry=4)


def px_bush(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: FoliageRamp,
    accent: RGB | None = None,
    snow: FoliageRamp | None = None,
    wild_shape: str = "round",
) -> tuple[Image.Image, dict[str, int]]:
    c = PixelCanvas(w, h)
    cx = w * 0.5
    cy = h - 5.0 - h * 0.28
    rx = w * 0.36
    ry = h * 0.32
    if wild_shape == "wide":
        lobes = [
            CrownLobe(cx - rx * 0.42, cy + ry * 0.12, 6.0, rx * 0.58, ry * 0.72, 10.0),
            CrownLobe(cx + rx * 0.42, cy + ry * 0.14, 6.0, rx * 0.56, ry * 0.70, 10.0),
            CrownLobe(cx, cy - ry * 0.16, 10.0, rx * 0.68, ry * 0.74, 12.0),
        ]
    elif wild_shape == "tall":
        lobes = [
            CrownLobe(cx, cy + ry * 0.14, 6.0, rx * 0.72, ry * 0.72, 10.0),
            CrownLobe(cx - rx * 0.08, cy - ry * 0.34, 10.0, rx * 0.58, ry * 0.64, 10.0),
        ]
    else:
        lobes = [
            CrownLobe(cx, cy, 8.0, rx, ry, 11.0),
            CrownLobe(cx - rx * 0.32, cy - ry * 0.12, 10.0, rx * 0.56, ry * 0.62, 10.0),
        ]
    _fill_volumetric_crown(c, lobes, foliage, FINE_STAMPS if wild_shape == "scrub" else BROAD_STAMPS, rng, density=0.38, accent=accent, snow=snow)
    c.apply_sel_out()
    return c.to_image(shadow_rx_ratio=0.42, shadow_ry=2)
