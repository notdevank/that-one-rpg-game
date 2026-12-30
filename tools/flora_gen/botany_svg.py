"""Artistic SVG botanical builders for crisp 16-bit fantasy RPG trees, bushes, and flora.

V2 craft pass (post-pilot critique):
- Crisp, jagged, leafy scalloped canopies with satellite perimeter leaf tufts (never smooth blobs!)
- Rich multi-tier internal foliage texture: deep recessed shadow pockets, layered crescent leaf
  groups, directional top-left sunlit leaf chips (zero uniform noise, zero smooth oval caps)
- Curved organic branches, asymmetric splayed roots, textured bark grain, and hanging swaying vines
- Top-left warm sunlight & warm-umber outline harmony across every biome
"""

from __future__ import annotations

import math
import random
from typing import Iterable

from palettes import ACCENTS, BARK_RAMPS, FOLIAGE_RAMPS, RGB, hex_rgb


class SvgBuilder:
    def __init__(self, width: int, height: int) -> None:
        self.w = width
        self.h = height
        self.elems: list[str] = []

    def add(self, s: str) -> None:
        self.elems.append(s)

    def path(self, d: str, fill: RGB, stroke: RGB | None = None, sw: float = 0.0) -> None:
        st = f' stroke="{hex_rgb(stroke)}" stroke-width="{sw:.2f}" stroke-linejoin="round" stroke-linecap="round"' if stroke else ""
        self.add(f'<path d="{d}" fill="{hex_rgb(fill)}"{st}/>')

    def poly(self, pts: Iterable[tuple[float, float]], fill: RGB) -> None:
        p = " ".join(f"{x:.2f},{y:.2f}" for x, y in pts)
        self.add(f'<polygon points="{p}" fill="{hex_rgb(fill)}"/>')

    def ellipse(self, cx: float, cy: float, rx: float, ry: float, fill: RGB, rot: float = 0.0) -> None:
        tr = f' transform="rotate({rot:.1f} {cx:.2f} {cy:.2f})"' if abs(rot) > 0.1 else ""
        self.add(f'<ellipse cx="{cx:.2f}" cy="{cy:.2f}" rx="{rx:.2f}" ry="{ry:.2f}" fill="{hex_rgb(fill)}"{tr}/>')

    def rect(self, x: float, y: float, w: float, h: float, fill: RGB, rx: float = 0.0) -> None:
        r = f' rx="{rx:.2f}"' if rx > 0 else ""
        self.add(f'<rect x="{x:.2f}" y="{y:.2f}" width="{w:.2f}" height="{h:.2f}" fill="{hex_rgb(fill)}"{r}/>')

    def line(self, x1: float, y1: float, x2: float, y2: float, color: RGB, sw: float) -> None:
        self.add(
            f'<line x1="{x1:.2f}" y1="{y1:.2f}" x2="{x2:.2f}" y2="{y2:.2f}" '
            f'stroke="{hex_rgb(color)}" stroke-width="{sw:.2f}" stroke-linecap="round"/>'
        )

    def quad(self, x0: float, y0: float, cx: float, cy: float, x1: float, y1: float, color: RGB, sw: float) -> None:
        self.add(
            f'<path d="M {x0:.2f} {y0:.2f} Q {cx:.2f} {cy:.2f} {x1:.2f} {y1:.2f}" '
            f'fill="none" stroke="{hex_rgb(color)}" stroke-width="{sw:.2f}" stroke-linecap="round"/>'
        )

    def to_svg(self) -> str:
        body = "\n".join(self.elems)
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{self.w}" height="{self.h}" '
            f'viewBox="0 0 {self.w} {self.h}" shape-rendering="geometricPrecision">\n'
            f'{body}\n</svg>\n'
        )


def _serrated_leaf_poly(
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    lobes: int,
    amp: float,
    rng: random.Random,
    squash_bottom: float = 0.85,
) -> list[tuple[float, float]]:
    """Build a crisp jagged/scalloped leaf-mass polygon with organic cusps (no pillow ovals)."""
    pts: list[tuple[float, float]] = []
    phase = rng.uniform(0.0, math.tau)
    n = max(lobes * 3, 18)
    for i in range(n):
        ang = phase + (i / n) * math.tau
        mod = i % 3
        if mod == 0:
            r_mul = 1.0 + amp * rng.uniform(0.65, 1.25)
        elif mod == 1:
            r_mul = 1.0 + amp * rng.uniform(0.15, 0.55)
        else:
            r_mul = 1.0 - amp * rng.uniform(0.55, 1.05)  # sharp inward notch between leaf clumps
        dx = math.cos(ang) * rx * r_mul
        dy = math.sin(ang) * ry * r_mul
        if dy > 0:
            dy *= squash_bottom
        pts.append((cx + dx, cy + dy))
    return pts


def draw_leaf_cluster(
    svg: SvgBuilder,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    ramp: list[RGB],
    rng: random.Random,
    *,
    lobes: int = 8,
    amp: float = 0.24,
    squash_bottom: float = 0.84,
    accent: RGB | None = None,
    accent_count: int = 0,
    dapple_count: int = 4,
    snow_ramp: list[RGB] | None = None,
    leaf_edge_tufts: int = 5,
    flat_top: bool = False,
) -> None:
    """Sculpted pixel-friendly 5-tone leaf cluster with crispy jagged tufts & interior pockets."""
    deep, sh, mid, lit, hi = ramp

    # 1. Deep shadow under-cup with sharp notched leaf edge
    svg.poly(_serrated_leaf_poly(cx + rx * 0.04, cy + ry * 0.14, rx * 1.02, ry * 0.96, lobes, amp, rng, squash_bottom), deep)
    # 2. Cool-leaning shadow body
    svg.poly(_serrated_leaf_poly(cx + rx * 0.02, cy + ry * 0.04, rx * 0.96, ry * 0.90, lobes, amp, rng, squash_bottom), sh)

    # 3. Satellite leaf puffs around the perimeter to break any oval symmetry
    for i in range(leaf_edge_tufts):
        ang = rng.uniform(0.0, math.tau)
        px = cx + math.cos(ang) * rx * rng.uniform(0.58, 0.84)
        py = cy + math.sin(ang) * ry * rng.uniform(0.45, 0.72)
        if py > cy:
            py = cy + (py - cy) * squash_bottom
        prx = max(2.2, rx * rng.uniform(0.22, 0.34))
        pry = max(1.8, ry * rng.uniform(0.20, 0.32))
        col_puff = deep if (math.sin(ang) > 0.35 or math.cos(ang) > 0.45) else (sh if math.sin(ang) > -0.15 else mid)
        svg.poly(_serrated_leaf_poly(px, py, prx, pry, 5, 0.25, rng, 0.85), col_puff)

    # 4. Sculpted overlapping midtone leaf tufts inside the crown (replaces single smooth oval)
    n_mid = 3 if rx < 11 else 5
    for i in range(n_mid):
        ox = rng.uniform(-0.42, 0.28) * rx
        oy = rng.uniform(-0.40, 0.12) * ry
        if flat_top and oy < -ry * 0.25:
            oy *= 0.65
        mrx = rx * rng.uniform(0.36, 0.56)
        mry = ry * rng.uniform(0.30, 0.48)
        svg.poly(_serrated_leaf_poly(cx + ox, cy + oy, mrx, mry, 6, 0.24, rng, 0.82), mid)

    # 5. Deep recessed leaf pocket creases (separates sub-crowns like real pixel art!)
    n_pockets = 1 if rx < 12 else 3
    for _ in range(n_pockets):
        kx = cx + rng.uniform(-0.34, 0.36) * rx
        ky = cy + rng.uniform(-0.04, 0.34) * ry
        krx = max(1.6, rx * rng.uniform(0.16, 0.26))
        kry = max(1.1, ry * rng.uniform(0.10, 0.18))
        svg.poly(_serrated_leaf_poly(kx, ky, krx, kry, 4, 0.24, rng, 0.8), deep)

    # 6. Directional sunlit top-left leaf tuft caps (crisp faceted clusters, never wide balloons)
    n_caps = 2 if rx < 10 else (4 if rx > 20 else 3)
    for i in range(n_caps):
        ox = rng.uniform(-0.50, 0.08) * rx
        oy = rng.uniform(-0.52, -0.10) * ry
        if flat_top:
            oy = rng.uniform(-0.42, -0.12) * ry
        crx = max(2.2, rx * rng.uniform(0.24, 0.38))
        cry = max(1.8, ry * rng.uniform(0.20, 0.32))
        svg.poly(_serrated_leaf_poly(cx + ox, cy + oy, crx, cry, 5, 0.24, rng, 0.78), lit)

    # 7. Crisp sunlit leaf-chip highlights (upper-left edges only — readable at 1x!)
    for _ in range(dapple_count):
        dx = rng.uniform(-0.56, 0.06) * rx
        dy = rng.uniform(-0.58, -0.18) * ry
        drx = max(1.3, rx * rng.uniform(0.10, 0.16))
        dry = max(1.0, ry * rng.uniform(0.08, 0.14))
        svg.poly(_serrated_leaf_poly(cx + dx, cy + dy, drx, dry, 4, 0.20, rng, 0.8), hi)

    # 8. Optional thick pillowy snow drift resting strictly across upper face of bough/crown
    if snow_ramp is not None:
        _, ss, sm, sl, shw = snow_ramp
        svg.poly(_serrated_leaf_poly(cx - rx * 0.02, cy - ry * 0.34, rx * 0.88, ry * 0.44, 6, 0.20, rng, 0.68), ss)
        svg.poly(_serrated_leaf_poly(cx - rx * 0.06, cy - ry * 0.44, rx * 0.78, ry * 0.36, 6, 0.18, rng, 0.62), sm)
        svg.poly(_serrated_leaf_poly(cx - rx * 0.18, cy - ry * 0.50, rx * 0.48, ry * 0.22, 5, 0.16, rng, 0.56), sl)
        svg.ellipse(cx - rx * 0.24, cy - ry * 0.52, max(1.5, rx * 0.22), max(1.0, ry * 0.10), shw)

    # 9. Optional blossoms / berries nestled into sunlit & mid pockets (with dark pixel tuck!)
    if accent and accent_count > 0:
        for _ in range(accent_count):
            ax = rng.uniform(-0.58, 0.50) * rx
            ay = rng.uniform(-0.52, 0.26) * ry
            ar = rng.uniform(1.3, 2.0)
            svg.ellipse(cx + ax + 0.5, cy + ay + 0.7, ar * 0.95, ar * 0.90, deep)
            svg.ellipse(cx + ax, cy + ay, ar, ar, accent)


def draw_trunk(
    svg: SvgBuilder,
    bx: float,
    by: float,
    top_x: float,
    top_y: float,
    base_w: float,
    top_w: float,
    bark: list[RGB],
    rng: random.Random,
    *,
    flare: float = 1.85,
    lean_ctrl: float = 0.0,
    lenticels: bool = False,
    moss_ramp: list[RGB] | None = None,
    roots: int = 4,
    branches: list[tuple[float, float, float, float, float]] | None = None,
) -> None:
    """Draw a gnarled, tapered organic trunk with asymmetric root flare & curved bark grain."""
    bd, bs, bm, bl = bark
    mx = (bx + top_x) * 0.5 + lean_ctrl
    my = (by + top_y) * 0.5

    # Ground-hugging asymmetric roots (staggered y ends avoid flat cutoff!)
    for i in range(roots):
        t = (i / max(1, roots - 1)) * 2.0 - 1.0 if roots > 1 else 0.0
        jitter = rng.uniform(-0.18, 0.18)
        rx = bx + (t + jitter) * base_w * flare * rng.uniform(0.75, 1.15)
        ry = by + (1.6 if abs(t) < 0.35 else rng.uniform(-0.8, 0.9))
        rw = max(1.6, base_w * 0.28)
        d = (
            f"M {bx + t * base_w * 0.22:.2f} {by - base_w * 0.85:.2f} "
            f"Q {bx + t * base_w * 0.78:.2f} {by - base_w * 0.22:.2f} {rx:.2f} {ry:.2f} "
            f"L {rx - t * rw * 0.65:.2f} {ry + 0.9:.2f} "
            f"Q {bx + t * base_w * 0.22:.2f} {by - 0.5:.2f} {bx:.2f} {by - base_w * 0.25:.2f} Z"
        )
        svg.path(d, bs if t > 0.1 else (bl if t < -0.5 else bm))

    # Full bark silhouette
    d_full = (
        f"M {bx - base_w * 0.52 * flare * 0.80:.2f} {by + 0.4:.2f} "
        f"Q {bx - base_w * 0.46:.2f} {by - (by - top_y) * 0.16:.2f} {mx - (base_w + top_w) * 0.26:.2f} {my:.2f} "
        f"Q {top_x - top_w * 0.54:.2f} {top_y + (by - top_y) * 0.18:.2f} {top_x - top_w * 0.5:.2f} {top_y:.2f} "
        f"L {top_x + top_w * 0.5:.2f} {top_y:.2f} "
        f"Q {top_x + top_w * 0.54:.2f} {top_y + (by - top_y) * 0.18:.2f} {mx + (base_w + top_w) * 0.26:.2f} {my:.2f} "
        f"Q {bx + base_w * 0.46:.2f} {by - (by - top_y) * 0.16:.2f} {bx + base_w * 0.52 * flare * 0.80:.2f} {by + 0.4:.2f} Z"
    )
    svg.path(d_full, bd)

    # Mid bark plane
    d_mid = (
        f"M {bx - base_w * 0.48 * flare * 0.66:.2f} {by - 0.2:.2f} "
        f"Q {mx - (base_w + top_w) * 0.25:.2f} {my:.2f} {top_x - top_w * 0.48:.2f} {top_y:.2f} "
        f"L {top_x + top_w * 0.22:.2f} {top_y:.2f} "
        f"Q {mx + (base_w + top_w) * 0.10:.2f} {my:.2f} {bx + base_w * 0.20:.2f} {by - 0.5:.2f} Z"
    )
    svg.path(d_mid, bm)

    # Lit left bark ridge
    d_lit = (
        f"M {bx - base_w * 0.44:.2f} {by - 1.2:.2f} "
        f"Q {mx - (base_w + top_w) * 0.23:.2f} {my:.2f} {top_x - top_w * 0.44:.2f} {top_y + 1.0:.2f} "
        f"L {top_x - top_w * 0.08:.2f} {top_y + 1.0:.2f} "
        f"Q {mx - (base_w + top_w) * 0.04:.2f} {my:.2f} {bx - base_w * 0.10:.2f} {by - 1.6:.2f} Z"
    )
    svg.path(d_lit, bl)

    # Deep right vertical shadow groove
    svg.quad(
        bx + base_w * 0.26, by - 1.5,
        mx + (base_w + top_w) * 0.14, my,
        top_x + top_w * 0.26, top_y + 2.0,
        bs, max(1.0, top_w * 0.20),
    )

    # Bark markings
    span_h = by - top_y
    if lenticels:
        n_marks = max(3, int(span_h // 5.5))
        for i in range(n_marks):
            t = (i + 0.4 + rng.uniform(-0.2, 0.2)) / (n_marks + 0.5)
            ly = by - t * span_h
            lx_c = bx + (top_x - bx) * t + lean_ctrl * 4.0 * t * (1.0 - t)
            lw = (base_w * (1 - t) + top_w * t) * rng.uniform(0.32, 0.58)
            lx_off = rng.uniform(-0.24, 0.24) * base_w
            svg.line(lx_c + lx_off - lw * 0.5, ly, lx_c + lx_off + lw * 0.5, ly, (42, 36, 34), 1.15)
    else:
        for _ in range(max(2, int(span_h // 11))):
            t0 = rng.uniform(0.10, 0.72)
            t1 = min(0.94, t0 + rng.uniform(0.12, 0.25))
            off = rng.uniform(-0.26, 0.22)
            x0 = bx + (top_x - bx) * t0 + lean_ctrl * 4.0 * t0 * (1.0 - t0) + off * base_w
            x1 = bx + (top_x - bx) * t1 + lean_ctrl * 4.0 * t1 * (1.0 - t1) + off * top_w
            y0 = by - t0 * span_h
            y1 = by - t1 * span_h
            svg.line(x0, y0, x1, y1, bd, 0.95)
        # Occasional subtle dark knot hollow
        if base_w >= 7.5 and rng.random() < 0.65:
            kt = rng.uniform(0.32, 0.60)
            kx = bx + (top_x - bx) * kt + lean_ctrl * 2.0 * kt * (1 - kt) + rng.uniform(-1.0, 1.0)
            ky = by - kt * span_h
            svg.ellipse(kx, ky, 1.6, 2.2, bd)

    # Organic curved fork branches peeking beneath canopy
    if branches:
        for sx, sy, ex, ey, sw in branches:
            cx_b = (sx + ex) * 0.5 + rng.uniform(-3.0, 3.0)
            cy_b = (sy + ey) * 0.5 + rng.uniform(1.5, 4.5)
            svg.quad(sx, sy, cx_b, cy_b, ex, ey, bd, sw + 0.9)
            svg.quad(sx - 0.5, sy - 0.5, cx_b - 0.5, cy_b - 0.5, ex - 0.5, ey - 0.5, bm, max(1.0, sw * 0.68))

    # Moss tuft hugging damp roots
    if moss_ramp is not None:
        svg.poly(_serrated_leaf_poly(bx - base_w * 0.36, by - 1.6, max(2.2, base_w * 0.30), 2.5, 5, 0.25, rng), moss_ramp[2])
        svg.poly(_serrated_leaf_poly(bx + base_w * 0.30, by - 1.0, max(1.8, base_w * 0.24), 2.0, 4, 0.25, rng), moss_ramp[1])


# ============================================================================
# Tree species builders
# ============================================================================

def build_broadleaf_tree(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: list[RGB],
    bark: list[RGB],
    crown_style: str = "round",  # round | wide | vase | tiered | pointed | crooked | twin
    accent: RGB | None = None,
    snow_ramp: list[RGB] | None = None,
    moss_ramp: list[RGB] | None = None,
    lenticels: bool = False,
) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5 + rng.uniform(-1.5, 1.5)
    by = h - 7.0
    trunk_h = h * rng.uniform(0.28, 0.36 if crown_style != "vase" else 0.42)
    base_w = max(4.8, min(14.5, w * rng.uniform(0.10, 0.14)))
    if lenticels:
        base_w *= 0.64
    top_w = max(3.0, base_w * 0.60)
    lean = rng.uniform(-w * 0.06, w * 0.06)
    if crown_style == "crooked":
        lean = rng.choice([-1, 1]) * w * 0.14
    top_x = bx + lean * 0.65
    top_y = by - trunk_h

    branches = [
        (top_x - top_w * 0.25, top_y + trunk_h * 0.20, top_x - w * 0.23, top_y - h * 0.08, max(2.2, top_w * 0.54)),
        (top_x + top_w * 0.25, top_y + trunk_h * 0.26, top_x + w * 0.23, top_y - h * 0.06, max(2.2, top_w * 0.50)),
    ]
    if crown_style == "twin":
        draw_trunk(svg, bx - 2.5, by, bx - w * 0.15, top_y + 4, base_w * 0.72, top_w * 0.62, bark, rng, lean_ctrl=-4.2, lenticels=lenticels, moss_ramp=moss_ramp, roots=2)
        draw_trunk(svg, bx + 2.5, by, bx + w * 0.13, top_y - 2, base_w * 0.82, top_w * 0.68, bark, rng, lean_ctrl=4.0, lenticels=lenticels, moss_ramp=moss_ramp, roots=2)
    else:
        draw_trunk(svg, bx, by, top_x, top_y, base_w, top_w, bark, rng, lean_ctrl=lean * 0.5, lenticels=lenticels, moss_ramp=moss_ramp, roots=4 if base_w > 7 else 3, branches=branches)

    cy = top_y - h * 0.17
    cw = w * 0.37
    ch = h * 0.23
    if crown_style == "wide":
        clusters = [
            (top_x - cw * 0.66, cy + ch * 0.24, cw * 0.52, ch * 0.60),
            (top_x + cw * 0.66, cy + ch * 0.28, cw * 0.50, ch * 0.56),
            (top_x - cw * 0.20, cy + ch * 0.18, cw * 0.58, ch * 0.62),
            (top_x + cw * 0.28, cy + ch * 0.12, cw * 0.54, ch * 0.60),
            (top_x - cw * 0.44, cy - ch * 0.26, cw * 0.50, ch * 0.58),
            (top_x + cw * 0.40, cy - ch * 0.24, cw * 0.48, ch * 0.54),
            (top_x - cw * 0.04, cy - ch * 0.46, cw * 0.56, ch * 0.58),
        ]
    elif crown_style == "vase":
        clusters = [
            (top_x - cw * 0.56, cy - ch * 0.08, cw * 0.50, ch * 0.58),
            (top_x + cw * 0.54, cy - ch * 0.04, cw * 0.48, ch * 0.56),
            (top_x - cw * 0.24, cy - ch * 0.48, cw * 0.52, ch * 0.54),
            (top_x + cw * 0.26, cy - ch * 0.44, cw * 0.48, ch * 0.52),
            (top_x, cy - ch * 0.72, cw * 0.48, ch * 0.46),
        ]
    elif crown_style == "tiered":
        clusters = [
            (top_x - cw * 0.48, cy + ch * 0.34, cw * 0.48, ch * 0.46),
            (top_x + cw * 0.50, cy + ch * 0.32, cw * 0.46, ch * 0.44),
            (top_x - cw * 0.12, cy - ch * 0.06, cw * 0.58, ch * 0.52),
            (top_x + cw * 0.24, cy - ch * 0.14, cw * 0.46, ch * 0.44),
            (top_x - cw * 0.18, cy - ch * 0.52, cw * 0.48, ch * 0.46),
            (top_x + cw * 0.12, cy - ch * 0.84, cw * 0.34, ch * 0.34),
        ]
    elif crown_style == "pointed":
        # Asymmetric flame-shaped maple / beech crown
        clusters = [
            (top_x - cw * 0.54, cy + ch * 0.26, cw * 0.48, ch * 0.52),
            (top_x + cw * 0.52, cy + ch * 0.20, cw * 0.50, ch * 0.52),
            (top_x + cw * 0.06, cy + ch * 0.02, cw * 0.58, ch * 0.62),
            (top_x - cw * 0.30, cy - ch * 0.28, cw * 0.46, ch * 0.50),
            (top_x + cw * 0.30, cy - ch * 0.32, cw * 0.44, ch * 0.48),
            (top_x - cw * 0.08, cy - ch * 0.68, cw * 0.40, ch * 0.52),
            (top_x + cw * 0.04, cy - ch * 1.00, cw * 0.26, ch * 0.34),
        ]
    elif crown_style == "twin":
        clusters = [
            (bx - w * 0.22, top_y - h * 0.08, cw * 0.50, ch * 0.60),
            (bx + w * 0.20, top_y - h * 0.18, cw * 0.56, ch * 0.66),
            (bx - w * 0.12, top_y - h * 0.38, cw * 0.46, ch * 0.52),
            (bx + w * 0.14, top_y - h * 0.48, cw * 0.42, ch * 0.46),
        ]
    else:  # round / crooked
        clusters = [
            (top_x - cw * 0.52, cy + ch * 0.26, cw * 0.50, ch * 0.56),
            (top_x + cw * 0.52, cy + ch * 0.22, cw * 0.48, ch * 0.54),
            (top_x - cw * 0.06, cy + ch * 0.10, cw * 0.60, ch * 0.64),
            (top_x - cw * 0.28, cy - ch * 0.36, cw * 0.52, ch * 0.56),
            (top_x + cw * 0.28, cy - ch * 0.38, cw * 0.48, ch * 0.52),
            (top_x - cw * 0.02, cy - ch * 0.58, cw * 0.40, ch * 0.42),
        ]

    clusters_sorted = sorted(clusters, key=lambda c: c[1], reverse=True)
    for idx, (cx_i, cy_i, rx, ry) in enumerate(clusters_sorted):
        draw_leaf_cluster(
            svg, cx_i, cy_i, rx, ry, foliage, rng,
            lobes=8 if rx > 14 else 6,
            amp=0.25,
            accent=accent,
            accent_count=(3 if (accent and idx >= len(clusters_sorted) - 3) else 0),
            dapple_count=4 if rx > 14 else 2,
            snow_ramp=snow_ramp,
            leaf_edge_tufts=5 if rx > 13 else 3,
        )

    if accent and accent == ACCENTS["white_petal"]:
        for _ in range(5):
            px = rng.uniform(w * 0.14, w * 0.86)
            py = rng.uniform(by - trunk_h * 0.9, by - 3)
            svg.ellipse(px, py, 1.1, 0.9, ACCENTS["pink_petal"])

    return svg.to_svg()


def build_conifer_tree(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: list[RGB],
    bark: list[RGB],
    style: str = "spruce",  # spruce | fir | scots | larch | krummholz | twin
    snow_ramp: list[RGB] | None = None,
) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5 + rng.uniform(-1.0, 1.0)
    by = h - 7.0
    base_w = max(4.2, min(11.5, w * 0.12))
    lean = rng.uniform(-w * 0.04, w * 0.04)
    if style in ("scots", "krummholz"):
        lean = rng.choice([-1, 1]) * w * 0.14
    top_x = bx + lean
    top_y = h * (0.14 if style != "scots" else 0.36)
    if style == "twin":
        draw_trunk(svg, bx - 3, by, bx - w * 0.12, h * 0.24, base_w * 0.72, 2.2, bark, rng, roots=2)
        draw_trunk(svg, bx + 3, by, bx + w * 0.08, h * 0.16, base_w * 0.84, 2.6, bark, rng, roots=2)
    else:
        draw_trunk(svg, bx, by, top_x, top_y, base_w, max(2.0, base_w * 0.35), bark, rng, lean_ctrl=lean * 0.38, roots=4)

    if style == "scots":
        pads = [
            (top_x - w * 0.22, h * 0.40, w * 0.23, h * 0.10),
            (top_x + w * 0.18, h * 0.32, w * 0.25, h * 0.11),
            (top_x - w * 0.04, h * 0.22, w * 0.30, h * 0.12),
            (top_x + w * 0.06, h * 0.13, w * 0.19, h * 0.08),
        ]
        for px, py, prx, pry in pads:
            svg.quad(top_x, h * 0.44, (top_x + px) * 0.5, py + 8, px, py + 2, bark[0], 3.0)
            svg.quad(top_x - 0.5, h * 0.44, (top_x + px) * 0.5 - 0.5, py + 7, px - 0.5, py + 1.5, bark[2], 1.5)
            draw_leaf_cluster(svg, px, py, prx, pry, foliage, rng, lobes=8, amp=0.25, squash_bottom=0.58, snow_ramp=snow_ramp, flat_top=True)
        return svg.to_svg()

    if style == "krummholz":
        tiers = 4
        y_start = by - (by - top_y) * 0.22
    else:
        tiers = max(4, min(7, int(h // 19)))
        y_start = by - h * (0.20 if style == "fir" else 0.25)

    deep, sh, mid, lit, hi = foliage
    y_end = h * 0.07
    for i in range(tiers):
        t = i / max(1, tiers - 1)
        ty = y_start + (y_end - y_start) * t
        tx = bx + (top_x - bx) * (0.25 + 0.75 * t)
        span = w * (0.44 if style == "fir" else 0.40) * (1.0 - t * 0.72) + 3.0
        th = (y_start - y_end) / tiers * 1.50

        def bough_pts(ox: float, oy: float, s: float, hgt: float, droops: int = 5) -> list[tuple[float, float]]:
            pts = [(tx + ox, ty + oy - hgt * 0.78)]
            for j in range(1, droops + 1):
                f = j / droops
                rx_p = tx + ox + s * f * (0.86 + 0.16 * (j % 2))
                ry_p = ty + oy + hgt * (f * 0.56 + (0.16 if j % 2 else -0.05))
                pts.append((rx_p, ry_p))
            for j in range(droops - 1, -droops, -1):
                f = j / droops
                ux = tx + ox + s * f * 0.84
                uy = ty + oy + hgt * (0.52 + (0.18 if abs(j) % 2 == 1 else 0.0) - (1.0 - abs(f)) * 0.08)
                pts.append((ux, uy))
            for j in range(droops, 0, -1):
                f = j / droops
                lx_p = tx + ox - s * f * (0.86 + 0.16 * (j % 2))
                ly_p = ty + oy + hgt * (f * 0.56 + (0.16 if j % 2 else -0.05))
                pts.append((lx_p, ly_p))
            return pts

        droops = 4 if span > 18 else 3
        svg.poly(bough_pts(0.6, 2.2, span, th, droops), deep)
        svg.poly(bough_pts(0.0, 0.4, span * 0.96, th * 0.94, droops), sh)
        svg.poly(bough_pts(-1.0, -0.8, span * 0.84, th * 0.86, droops), mid)
        lit_pts = [
            (tx - 0.6, ty - th * 0.76),
            (tx + span * 0.14, ty - th * 0.12),
            (tx - span * 0.20, ty + th * 0.18),
            (tx - span * 0.72, ty + th * 0.42),
            (tx - span * 0.52, ty + th * 0.05),
        ]
        svg.poly(lit_pts, lit)
        if i >= tiers - 3 or span > 15:
            svg.ellipse(tx - span * 0.28, ty - th * 0.14, max(1.3, span * 0.16), max(1.0, th * 0.13), hi, -24)

        if snow_ramp is not None:
            _, ss, sm, sl, shw = snow_ramp
            svg.poly(bough_pts(-0.4, -2.0, span * 0.74, th * 0.48, max(2, droops - 1)), ss)
            svg.poly(bough_pts(-0.8, -2.6, span * 0.66, th * 0.36, max(2, droops - 1)), sm)
            svg.ellipse(tx - span * 0.22, ty - th * 0.28, max(1.6, span * 0.28), max(1.0, th * 0.16), sl, -16)
            svg.ellipse(tx - span * 0.26, ty - th * 0.36, max(1.2, span * 0.15), max(0.8, th * 0.09), shw)

    return svg.to_svg()


def build_willow_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB], moss_ramp: list[RGB] | None = None) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_x = bx + rng.uniform(-3.0, 3.0)
    top_y = by - h * 0.36
    base_w = max(6.5, w * 0.12)
    draw_trunk(svg, bx, by, top_x, top_y, base_w, base_w * 0.56, bark, rng, flare=2.0, moss_ramp=moss_ramp, roots=5)

    deep, sh, mid, lit, hi = foliage
    # Back cascading vine strands (with open center gap revealing the gnarly trunk!)
    n_vines = max(11, int(w // 6.0))
    for i in range(n_vines):
        f = i / max(1, n_vines - 1)
        if 0.43 < f < 0.57:
            continue
        vx = bx + (f - 0.5) * w * 0.80 + rng.uniform(-1.5, 1.5)
        arch_y = top_y - h * (0.28 - abs(f - 0.5) * 0.28)
        vlen = h * rng.uniform(0.32, 0.56) * (1.0 - abs(f - 0.5) * 0.40)
        vw = rng.uniform(2.0, 3.4)
        sway = rng.uniform(-2.6, 2.6)
        col = deep if abs(f - 0.5) > 0.34 or i % 3 == 0 else sh
        svg.path(
            f"M {vx - vw * 0.5:.2f} {arch_y:.2f} Q {vx + sway - vw * 0.5:.2f} {arch_y + vlen * 0.55:.2f} {vx + sway:.2f} {arch_y + vlen:.2f} "
            f"Q {vx + sway + vw * 0.5:.2f} {arch_y + vlen * 0.55:.2f} {vx + vw * 0.5:.2f} {arch_y:.2f} Z",
            col,
        )

    # Shaggy multi-lobe willow crown (5 overlapping jagged domes — never a helmet!)
    clusters = [
        (top_x - w * 0.28, top_y - h * 0.08, w * 0.20, h * 0.14),
        (top_x + w * 0.28, top_y - h * 0.06, w * 0.20, h * 0.14),
        (top_x - w * 0.12, top_y - h * 0.20, w * 0.24, h * 0.16),
        (top_x + w * 0.14, top_y - h * 0.18, w * 0.22, h * 0.15),
        (top_x, top_y - h * 0.28, w * 0.22, h * 0.13),
    ]
    for cx_i, cy_i, rx, ry in clusters:
        draw_leaf_cluster(svg, cx_i, cy_i, rx, ry, foliage, rng, lobes=8, amp=0.26, squash_bottom=0.72, dapple_count=3, leaf_edge_tufts=4)

    # Front swaying vine drapes with sunlit upper-left tips
    for i in range(n_vines - 1):
        f = (i + 0.5) / max(1, n_vines - 1)
        if 0.44 < f < 0.56 and rng.random() < 0.7:
            continue
        vx = bx + (f - 0.5) * w * 0.76 + rng.uniform(-1.5, 1.5)
        arch_y = top_y - h * (0.24 - abs(f - 0.5) * 0.24)
        vlen = h * rng.uniform(0.20, 0.46) * (1.0 - abs(f - 0.5) * 0.36)
        vw = rng.uniform(1.8, 2.9)
        sway = rng.uniform(-2.0, 2.0)
        col = lit if f < 0.38 else (mid if f < 0.72 else sh)
        svg.path(
            f"M {vx - vw * 0.45:.2f} {arch_y:.2f} Q {vx + sway - vw * 0.5:.2f} {arch_y + vlen * 0.62:.2f} {vx + sway:.2f} {arch_y + vlen:.2f} "
            f"Q {vx + sway + vw * 0.5:.2f} {arch_y + vlen * 0.62:.2f} {vx + vw * 0.45:.2f} {arch_y:.2f} Z",
            col,
        )
        if f < 0.40 and i % 2 == 0:
            svg.quad(vx - 0.4, arch_y + 2, vx + sway * 0.4, arch_y + vlen * 0.28, vx + sway * 0.6, arch_y + vlen * 0.48, hi, 1.0)
    return svg.to_svg()


def build_acacia_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB], twin_tier: bool = False) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    fork_y = by - h * 0.32
    base_w = max(5.2, w * 0.085)
    lean = rng.uniform(-4.5, 4.5)
    draw_trunk(svg, bx, by, bx + lean, fork_y, base_w, base_w * 0.64, bark, rng, lean_ctrl=lean * 0.55, roots=4)

    pads = [
        (bx - w * 0.28, h * 0.31, w * 0.27, h * 0.10),
        (bx + w * 0.27, h * 0.34, w * 0.26, h * 0.095),
        (bx + lean * 0.4, h * 0.21, w * 0.33, h * 0.11),
    ]
    if twin_tier:
        pads.append((bx - w * 0.14, h * 0.45, w * 0.19, h * 0.075))
    for px, py, prx, _ in pads:
        cx_b = (bx + lean + px) * 0.5
        cy_b = (fork_y + py) * 0.5 + 3.0
        svg.quad(bx + lean, fork_y + 2, cx_b, cy_b, px, py + 4, bark[0], 3.4)
        svg.quad(bx + lean - 0.6, fork_y + 1, cx_b - 0.6, cy_b - 0.6, px - 0.6, py + 3, bark[2], 1.8)
        # Small secondary Y-fork under wider pads
        svg.quad(cx_b, cy_b, (cx_b + px - prx * 0.4) * 0.5, py + 7, px - prx * 0.42, py + 3, bark[0], 2.0)
    for px, py, prx, pry in sorted(pads, key=lambda p: p[1], reverse=True):
        draw_leaf_cluster(svg, px, py, prx, pry, foliage, rng, lobes=9, amp=0.25, squash_bottom=0.38, dapple_count=4, leaf_edge_tufts=5, flat_top=True)
    return svg.to_svg()


def build_baobab_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB]) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = by - h * 0.50
    bd, bs, bm, bl = bark
    hw = w * 0.18
    tw = w * 0.12
    svg.path(
        f"M {bx - hw * 1.18:.2f} {by + 0.5:.2f} "
        f"C {bx - hw * 1.28:.2f} {by - h * 0.18:.2f} {bx - hw * 0.94:.2f} {top_y + h * 0.18:.2f} {bx - tw:.2f} {top_y:.2f} "
        f"L {bx + tw:.2f} {top_y:.2f} "
        f"C {bx + hw * 0.94:.2f} {top_y + h * 0.18:.2f} {bx + hw * 1.28:.2f} {by - h * 0.18:.2f} {bx + hw * 1.18:.2f} {by + 0.5:.2f} Z",
        bd,
    )
    svg.path(
        f"M {bx - hw * 1.06:.2f} {by - 0.5:.2f} "
        f"C {bx - hw * 1.16:.2f} {by - h * 0.18:.2f} {bx - hw * 0.85:.2f} {top_y + h * 0.18:.2f} {bx - tw * 0.92:.2f} {top_y:.2f} "
        f"L {bx + tw * 0.35:.2f} {top_y:.2f} "
        f"C {bx + hw * 0.32:.2f} {top_y + h * 0.22:.2f} {bx + hw * 0.44:.2f} {by - h * 0.18:.2f} {bx + hw * 0.34:.2f} {by - 0.5:.2f} Z",
        bm,
    )
    svg.path(
        f"M {bx - hw * 0.88:.2f} {by - 2:.2f} "
        f"C {bx - hw * 0.96:.2f} {by - h * 0.18:.2f} {bx - hw * 0.72:.2f} {top_y + h * 0.18:.2f} {bx - tw * 0.76:.2f} {top_y + 1:.2f} "
        f"L {bx - tw * 0.20:.2f} {top_y + 1:.2f} "
        f"C {bx - hw * 0.24:.2f} {top_y + h * 0.18:.2f} {bx - hw * 0.28:.2f} {by - h * 0.18:.2f} {bx - hw * 0.30:.2f} {by - 2:.2f} Z",
        bl,
    )
    arms = [
        (bx - tw * 0.7, top_y + 3, bx - w * 0.35, top_y - h * 0.14),
        (bx - tw * 0.2, top_y + 1, bx - w * 0.14, top_y - h * 0.23),
        (bx + tw * 0.25, top_y + 1, bx + w * 0.16, top_y - h * 0.20),
        (bx + tw * 0.72, top_y + 3, bx + w * 0.34, top_y - h * 0.12),
    ]
    for sx, sy, ex, ey in arms:
        svg.quad(sx, sy, (sx + ex) * 0.5, (sy + ey) * 0.5 + 3, ex, ey, bd, 4.8)
        svg.quad(sx - 0.8, sy - 0.8, (sx + ex) * 0.5 - 0.6, (sy + ey) * 0.5 + 2.2, ex - 0.6, ey - 0.6, bm, 2.8)
    for _, _, ex, ey in arms:
        draw_leaf_cluster(svg, ex, ey - 3.0, w * 0.17, h * 0.085, foliage, rng, lobes=6, amp=0.25, squash_bottom=0.55, dapple_count=2, leaf_edge_tufts=3)
    draw_leaf_cluster(svg, bx, top_y - h * 0.20, w * 0.25, h * 0.11, foliage, rng, lobes=7, amp=0.25, squash_bottom=0.55, dapple_count=3, leaf_edge_tufts=4)
    return svg.to_svg()


def build_palm_tree(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: list[RGB],
    bark: list[RGB],
    lean_dir: int = 1,
    fronds: int = 7,
    fruit: RGB | None = None,
    twin: bool = False,
) -> str:
    svg = SvgBuilder(w, h)
    deep, sh, mid, lit, hi = foliage
    bd, bs, bm, bl = bark

    def one_palm(bx: float, by: float, top_x: float, top_y: float, bw: float) -> None:
        segs = max(8, int((by - top_y) // 8))
        ctrl_x = bx + (top_x - bx) * 0.26 + lean_dir * w * 0.12
        ctrl_y = (by + top_y) * 0.5
        for i in range(segs):
            t0 = i / segs
            t1 = (i + 1) / segs
            def pt(t: float) -> tuple[float, float]:
                u = 1.0 - t
                return (
                    u * u * bx + 2 * u * t * ctrl_x + t * t * top_x,
                    u * u * by + 2 * u * t * ctrl_y + t * t * top_y,
                )
            x0, y0 = pt(t0)
            x1, y1 = pt(t1)
            r0 = bw * (0.58 - 0.23 * t0)
            r1 = bw * (0.58 - 0.23 * t1)
            svg.poly([(x0 - r0, y0 + 0.5), (x0, y0 + 0.5), (x1, y1 - 0.5), (x1 - r1, y1 - 0.5)], bl if i % 2 == 0 else bm)
            svg.poly([(x0, y0 + 0.5), (x0 + r0, y0 + 0.5), (x1 + r1, y1 - 0.5), (x1, y1 - 0.5)], bs if i % 2 == 0 else bd)
            svg.line(x1 - r1, y1, x1 + r1, y1, bd, 0.95)

        if fruit:
            for ox, oy in [(-3.0, 2.4), (2.4, 2.6), (-0.4, 4.0)]:
                svg.ellipse(top_x + ox, top_y + oy, 2.3, 2.5, fruit)

        angles = [-168, -138, -104, -68, -32, -6, 22, 148][:fronds]
        for deg in angles:
            rad = math.radians(deg + rng.uniform(-5, 5))
            flen = w * rng.uniform(0.36, 0.46)
            ex = top_x + math.cos(rad) * flen
            ey = top_y + math.sin(rad) * flen * 0.70 + flen * 0.34
            cx_f = (top_x + ex) * 0.5
            cy_f = min(top_y, ey) - flen * 0.28
            col_main = lit if deg < -75 else (mid if deg < -25 else sh)
            col_edge = hi if deg < -95 else mid
            svg.quad(top_x, top_y, cx_f, cy_f, ex, ey, deep, 3.0)
            n_leaf = 8
            for k in range(1, n_leaf + 1):
                t = k / (n_leaf + 0.5)
                u = 1.0 - t
                px = u * u * top_x + 2 * u * t * cx_f + t * t * ex
                py = u * u * top_y + 2 * u * t * cy_f + t * t * ey
                llen = (1.0 - abs(t - 0.42)) * flen * 0.34 + 2.4
                dir_x = 1 if math.cos(rad) >= 0 else -1
                d_lf = (
                    f"M {px:.2f} {py:.2f} "
                    f"Q {px + dir_x * llen * 0.34:.2f} {py + llen * 0.34:.2f} {px + dir_x * llen * 0.14:.2f} {py + llen:.2f} "
                    f"Q {px - dir_x * llen * 0.14:.2f} {py + llen * 0.42:.2f} {px - dir_x * 1.5:.2f} {py + 1.0:.2f} Z"
                )
                svg.path(d_lf, col_edge if k <= 3 and deg < -80 else (col_main if k % 2 else sh))
            svg.line(top_x, top_y - 0.4, cx_f, cy_f + 2.0, col_edge, 1.4)

    by = h - 7.0
    if twin:
        one_palm(w * 0.43, by, w * 0.28, h * 0.31, max(5.6, w * 0.088))
        one_palm(w * 0.56, by, w * 0.66, h * 0.22, max(6.2, w * 0.095))
    else:
        bx = w * (0.40 if lean_dir > 0 else 0.60)
        top_x = w * (0.58 if lean_dir > 0 else 0.42)
        one_palm(bx, by, top_x, h * 0.24, max(6.6, w * 0.11))
    return svg.to_svg()


def build_kapok_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB], moss_ramp: list[RGB] | None = None, aerial_roots: bool = False) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = h * 0.36
    base_w = max(9.5, w * 0.13)
    branches = [
        (bx - 3, top_y + 10, bx - w * 0.32, top_y - 6, 4.4),
        (bx + 3, top_y + 8, bx + w * 0.32, top_y - 8, 4.2),
    ]
    draw_trunk(svg, bx, by, bx, top_y, base_w, base_w * 0.56, bark, rng, flare=2.25, moss_ramp=moss_ramp, roots=5, branches=branches)

    if aerial_roots:
        for i in range(6):
            rx = bx + (i - 2.5) * w * 0.13 + rng.uniform(-2, 2)
            rlen = h * rng.uniform(0.24, 0.44)
            sway = rng.uniform(-4.0, 4.0)
            svg.quad(rx, top_y - 4, rx + sway, top_y + rlen * 0.5, rx + sway * 0.4, top_y - 4 + rlen, bark[0], 1.6)
            svg.quad(rx - 0.5, top_y - 4, rx + sway - 0.5, top_y + rlen * 0.4, rx + sway * 0.3 - 0.5, top_y + rlen * 0.65, bark[2], 0.9)

    # Billowy multi-lobe emergent rainforest crown (8 organic jagged domes, zero surfboard decks!)
    decks = [
        (bx - w * 0.34, top_y + 2, w * 0.21, h * 0.13),
        (bx + w * 0.34, top_y + 0, w * 0.21, h * 0.13),
        (bx - w * 0.14, top_y - h * 0.03, w * 0.25, h * 0.14),
        (bx + w * 0.16, top_y - h * 0.05, w * 0.24, h * 0.14),
        (bx - w * 0.28, top_y - h * 0.14, w * 0.22, h * 0.13),
        (bx + w * 0.26, top_y - h * 0.15, w * 0.22, h * 0.12),
        (bx - w * 0.05, top_y - h * 0.20, w * 0.26, h * 0.14),
        (bx + w * 0.06, top_y - h * 0.26, w * 0.20, h * 0.12),
    ]
    for cx_i, cy_i, rx, ry in decks:
        draw_leaf_cluster(svg, cx_i, cy_i, rx, ry, foliage, rng, lobes=8, amp=0.26, squash_bottom=0.68, dapple_count=3, leaf_edge_tufts=5)
    return svg.to_svg()


def build_cypress_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB], moss_ramp: list[RGB]) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = h * 0.28
    base_w = max(8.5, w * 0.16)
    draw_trunk(svg, bx, by, bx + rng.uniform(-2, 2), top_y, base_w, base_w * 0.42, bark, rng, flare=2.3, moss_ramp=moss_ramp, roots=5)
    for i in range(6):
        mx = bx + (i - 2.5) * w * 0.12
        my = top_y + h * rng.uniform(0.04, 0.16)
        svg.quad(mx, my, mx + rng.uniform(-2, 2), my + h * 0.10, mx + rng.uniform(-1, 1), my + h * rng.uniform(0.16, 0.28), moss_ramp[1], 1.8)
    tiers = [
        (bx - w * 0.24, top_y + h * 0.12, w * 0.22, h * 0.11),
        (bx + w * 0.24, top_y + h * 0.10, w * 0.22, h * 0.11),
        (bx, top_y - h * 0.02, w * 0.30, h * 0.13),
        (bx - w * 0.12, top_y - h * 0.14, w * 0.24, h * 0.11),
        (bx + w * 0.10, top_y - h * 0.16, w * 0.22, h * 0.10),
        (bx, top_y - h * 0.24, w * 0.18, h * 0.09),
    ]
    for cx_i, cy_i, rx, ry in tiers:
        draw_leaf_cluster(svg, cx_i, cy_i, rx, ry, foliage, rng, lobes=8, amp=0.25, squash_bottom=0.66, dapple_count=2, leaf_edge_tufts=4)
    return svg.to_svg()


def build_mangrove_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB]) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    fork_y = by - h * 0.34
    for i in range(-3, 4):
        tx = bx + i * w * 0.098
        ctrl_x = bx + i * w * 0.065
        ctrl_y = fork_y + h * 0.03
        svg.quad(bx + i * 1.4, fork_y, ctrl_x, ctrl_y, tx, by, bark[0], 2.7)
        svg.quad(bx + i * 1.2 - 0.4, fork_y, ctrl_x - 0.4, ctrl_y, tx - 0.4, by, bark[2], 1.1)
    draw_trunk(svg, bx, fork_y + 4, bx + rng.uniform(-3, 3), h * 0.40, w * 0.12, w * 0.09, bark, rng, flare=1.2, roots=0)
    clusters = [
        (bx - w * 0.25, h * 0.42, w * 0.24, h * 0.16),
        (bx + w * 0.25, h * 0.40, w * 0.24, h * 0.16),
        (bx, h * 0.29, w * 0.30, h * 0.18),
    ]
    for cx_i, cy_i, rx, ry in clusters:
        draw_leaf_cluster(svg, cx_i, cy_i, rx, ry, foliage, rng, lobes=8, amp=0.25, squash_bottom=0.72, dapple_count=3, leaf_edge_tufts=4)
    return svg.to_svg()


def build_banana_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB]) -> str:
    svg = SvgBuilder(w, h)
    deep, sh, mid, lit, hi = foliage
    bx = w * 0.5
    by = h - 7.0
    top_y = by - h * 0.44
    draw_trunk(svg, bx, by, bx, top_y, max(5.5, w * 0.12), max(4.0, w * 0.08), [foliage[0], foliage[1], foliage[2], foliage[3]], rng, flare=1.35, roots=2)
    angles = [-162, -128, -90, -52, -18, 12]
    for deg in angles:
        rad = math.radians(deg + rng.uniform(-5, 5))
        llen = w * rng.uniform(0.34, 0.44)
        ex = bx + math.cos(rad) * llen
        ey = top_y + math.sin(rad) * llen * 0.65 + llen * 0.24
        cx_l = (bx + ex) * 0.5
        cy_l = min(top_y, ey) - llen * 0.26
        col = lit if deg < -80 else (mid if deg < -30 else sh)
        d = (
            f"M {bx:.2f} {top_y + 1:.2f} "
            f"Q {cx_l - 2:.2f} {cy_l - 4:.2f} {ex:.2f} {ey:.2f} "
            f"Q {cx_l + 3:.2f} {cy_l + 10:.2f} {bx:.2f} {top_y + 5:.2f} Z"
        )
        svg.path(d, col, stroke=deep, sw=0.8)
        svg.line(bx, top_y + 2, cx_l, cy_l + 1.5, hi if deg < -75 else mid, 1.3)
    return svg.to_svg()


def build_joshua_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB], multi_arm: bool = True) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    fork_y = by - h * 0.42
    base_w = max(5.5, w * 0.12)
    draw_trunk(svg, bx, by, bx + rng.uniform(-2, 2), fork_y, base_w, base_w * 0.72, bark, rng, flare=1.4, roots=3)
    tips = [(bx, h * 0.22)]
    if multi_arm:
        arm_defs = [
            (bx - 2, fork_y + 2, bx - w * 0.26, h * 0.34),
            (bx + 2, fork_y + 4, bx + w * 0.28, h * 0.38),
        ]
        for sx, sy, ex, ey in arm_defs:
            svg.quad(sx, sy, (sx + ex) * 0.5, sy + 2, ex, ey, bark[0], 5.2)
            svg.quad(sx - 0.8, sy - 0.8, (sx + ex) * 0.5 - 0.8, sy + 1, ex - 0.8, ey - 0.8, bark[2], 3.0)
            tips.append((ex, ey - 3))
    svg.line(bx, fork_y + 2, bx, h * 0.24, bark[0], 4.8)
    svg.line(bx - 0.8, fork_y + 2, bx - 0.8, h * 0.24, bark[2], 2.8)
    _, sh, mid, lit, hi = foliage
    for tx, ty in tips:
        for k in range(13):
            ang = (k / 13.0) * math.tau + rng.uniform(-0.1, 0.1)
            r = w * rng.uniform(0.14, 0.21)
            col = hi if math.sin(ang) < -0.5 and math.cos(ang) < 0.2 else (lit if math.sin(ang) < 0 else mid)
            px = tx + math.cos(ang) * r
            py = ty + math.sin(ang) * r * 0.85
            nx = -math.sin(ang) * 2.2
            ny = math.cos(ang) * 2.2
            svg.poly([(tx - nx, ty - ny), (px, py), (tx + nx, ty + ny)], col)
        svg.ellipse(tx, ty, 4.0, 3.5, sh)
    return svg.to_svg()


def build_juniper_tree(rng: random.Random, *, w: int, h: int, foliage: list[RGB], bark: list[RGB], wind_dir: int = 1) -> str:
    svg = SvgBuilder(w, h)
    bx = w * (0.38 if wind_dir > 0 else 0.62)
    by = h - 7.0
    mid_x = bx + wind_dir * w * 0.18
    top_x = bx + wind_dir * w * 0.24
    top_y = h * 0.36
    svg.path(
        f"M {bx:.2f} {by:.2f} C {bx - wind_dir * w * 0.12:.2f} {by - h * 0.24:.2f} "
        f"{mid_x:.2f} {by - h * 0.36:.2f} {top_x:.2f} {top_y:.2f}",
        bark[0], stroke=bark[0], sw=7.2,
    )
    svg.path(
        f"M {bx - 1:.2f} {by:.2f} C {bx - wind_dir * w * 0.12 - 1:.2f} {by - h * 0.24:.2f} "
        f"{mid_x - 1:.2f} {by - h * 0.36:.2f} {top_x - 1:.2f} {top_y:.2f}",
        bark[2], stroke=bark[2], sw=3.6,
    )
    pads = [
        (bx - wind_dir * w * 0.10, h * 0.56, w * 0.23, h * 0.10),
        (mid_x + wind_dir * w * 0.08, h * 0.44, w * 0.26, h * 0.11),
        (top_x, h * 0.28, w * 0.28, h * 0.12),
    ]
    for px, py, prx, pry in pads:
        draw_leaf_cluster(svg, px, py, prx, pry, foliage, rng, lobes=8, amp=0.25, squash_bottom=0.50, dapple_count=3, leaf_edge_tufts=4, flat_top=True)
    return svg.to_svg()


def build_dead_tree(
    rng: random.Random,
    *,
    w: int,
    h: int,
    bark: list[RGB],
    moss_ramp: list[RGB] | None = None,
    snow_ramp: list[RGB] | None = None,
) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 7.0
    top_y = h * 0.28
    base_w = max(5.8, w * 0.14)
    lean = rng.uniform(-w * 0.08, w * 0.08)
    draw_trunk(svg, bx, by, bx + lean, top_y, base_w, base_w * 0.38, bark, rng, flare=2.0, lean_ctrl=lean * 0.5, moss_ramp=moss_ramp, roots=4)

    def branch(x0: float, y0: float, ang_deg: float, length: float, sw: float, depth: int) -> None:
        rad = math.radians(ang_deg)
        x1 = x0 + math.cos(rad) * length
        y1 = y0 + math.sin(rad) * length
        cx_b = (x0 + x1) * 0.5 + rng.uniform(-2.0, 2.0)
        cy_b = (y0 + y1) * 0.5 + rng.uniform(-1.5, 2.5)
        svg.quad(x0, y0, cx_b, cy_b, x1, y1, bark[0], sw)
        svg.quad(x0 - 0.5, y0 - 0.5, cx_b - 0.5, cy_b - 0.5, x1 - 0.5, y1 - 0.5, bark[3 if depth == 0 else 2], max(0.8, sw * 0.45))
        if snow_ramp and sw > 1.8:
            svg.line(x0, y0 - sw * 0.45, x1, y1 - sw * 0.45, snow_ramp[3], max(1.0, sw * 0.35))
        if depth > 0:
            branch(x1, y1, ang_deg - rng.uniform(22, 38), length * 0.68, sw * 0.66, depth - 1)
            branch(x1, y1, ang_deg + rng.uniform(20, 36), length * 0.62, sw * 0.62, depth - 1)

    branch(bx + lean * 0.4, by - h * 0.38, -142, w * 0.26, 3.6, 2)
    branch(bx + lean * 0.5, by - h * 0.44, -38, w * 0.25, 3.4, 2)
    branch(bx + lean * 0.8, top_y + h * 0.08, -118, w * 0.22, 2.8, 1)
    branch(bx + lean * 0.9, top_y + h * 0.04, -64, w * 0.22, 2.8, 1)
    branch(bx + lean, top_y, -92, h * 0.14, 2.2, 1)
    return svg.to_svg()


# ============================================================================
# Bushes & flora builders
# ============================================================================

def build_bush(
    rng: random.Random,
    *,
    w: int,
    h: int,
    foliage: list[RGB],
    accent: RGB | None = None,
    accent_count: int = 0,
    snow_ramp: list[RGB] | None = None,
    wild_shape: str = "round",  # round | wide | tall | scrub
) -> str:
    svg = SvgBuilder(w, h)
    cx = w * 0.5
    cy = h - 7.0 - h * 0.26
    rx = w * 0.38
    ry = h * 0.34
    if wild_shape == "wide":
        draw_leaf_cluster(svg, cx - rx * 0.38, cy + ry * 0.08, rx * 0.62, ry * 0.72, foliage, rng, lobes=7, amp=0.25, squash_bottom=0.66, accent=accent, accent_count=accent_count // 2, dapple_count=2, snow_ramp=snow_ramp, leaf_edge_tufts=4)
        draw_leaf_cluster(svg, cx + rx * 0.38, cy + ry * 0.10, rx * 0.60, ry * 0.70, foliage, rng, lobes=7, amp=0.25, squash_bottom=0.66, accent=accent, accent_count=accent_count // 2, dapple_count=2, snow_ramp=snow_ramp, leaf_edge_tufts=4)
        draw_leaf_cluster(svg, cx, cy - ry * 0.18, rx * 0.70, ry * 0.72, foliage, rng, lobes=7, amp=0.25, squash_bottom=0.70, accent=accent, accent_count=max(0, accent_count - 2 * (accent_count // 2)), dapple_count=3, snow_ramp=snow_ramp, leaf_edge_tufts=4)
    elif wild_shape == "tall":
        draw_leaf_cluster(svg, cx, cy + ry * 0.12, rx * 0.78, ry * 0.76, foliage, rng, lobes=7, amp=0.25, squash_bottom=0.70, dapple_count=2, leaf_edge_tufts=4)
        draw_leaf_cluster(svg, cx - rx * 0.08, cy - ry * 0.34, rx * 0.64, ry * 0.68, foliage, rng, lobes=7, amp=0.25, squash_bottom=0.72, accent=accent, accent_count=accent_count, dapple_count=2, snow_ramp=snow_ramp, leaf_edge_tufts=3)
    elif wild_shape == "scrub":
        for t in [-0.4, 0.0, 0.4]:
            svg.line(cx, h - 6.0, cx + t * w * 0.5, cy, BARK_RAMPS["bleached"][0], 2.0)
        draw_leaf_cluster(svg, cx - rx * 0.32, cy - ry * 0.06, rx * 0.48, ry * 0.54, foliage, rng, lobes=6, amp=0.26, squash_bottom=0.58, accent=accent, accent_count=accent_count // 2, dapple_count=1, leaf_edge_tufts=3)
        draw_leaf_cluster(svg, cx + rx * 0.30, cy + ry * 0.04, rx * 0.46, ry * 0.50, foliage, rng, lobes=6, amp=0.26, squash_bottom=0.58, accent=accent, accent_count=accent_count // 2, dapple_count=1, leaf_edge_tufts=3)
    else:
        draw_leaf_cluster(svg, cx, cy, rx, ry, foliage, rng, lobes=7, amp=0.26, squash_bottom=0.66, accent=accent, accent_count=accent_count, dapple_count=3, snow_ramp=snow_ramp, leaf_edge_tufts=5)
    return svg.to_svg()


def build_flower_clump(
    rng: random.Random,
    *,
    w: int,
    h: int,
    stem_ramp: list[RGB],
    petal_a: RGB,
    petal_b: RGB,
    center: RGB = (250, 206, 58),
    count: int = 5,
) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 6.0
    for i in range(-3, 4):
        ang = -90 + i * 18 + rng.uniform(-5, 5)
        rad = math.radians(ang)
        ex = bx + math.cos(rad) * w * 0.30
        ey = by + math.sin(rad) * h * 0.28
        svg.line(bx + i * 1.4, by, ex, ey, stem_ramp[1 if i % 2 else 2], 2.2)
    for i in range(count):
        fx = bx + (i - (count - 1) * 0.5) * (w * 0.14) + rng.uniform(-1.5, 1.5)
        fy = by - h * rng.uniform(0.32, 0.62)
        svg.line(bx + (fx - bx) * 0.25, by, fx, fy, stem_ramp[2 if i % 2 else 3], 1.7)
        pc = petal_a if i % 2 == 0 else petal_b
        pr = rng.uniform(1.8, 2.5)
        for p in range(5):
            pa = (p / 5.0) * math.tau
            svg.ellipse(fx + math.cos(pa) * pr * 0.85, fy + math.sin(pa) * pr * 0.85, pr * 0.62, pr * 0.62, pc)
        svg.ellipse(fx, fy, pr * 0.50, pr * 0.50, center)
    return svg.to_svg()


def build_grass_tuft(rng: random.Random, *, w: int, h: int, ramp: list[RGB], blades: int = 7) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 5.0
    for i in range(blades):
        f = (i / max(1, blades - 1)) * 2.0 - 1.0
        x0 = bx + f * w * 0.24
        tip_x = bx + f * w * 0.42 + rng.uniform(-1.5, 1.5)
        tip_y = by - h * rng.uniform(0.40, 0.74) * (1.0 - abs(f) * 0.28)
        cx_b = (x0 + tip_x) * 0.5 + f * 1.5
        cy_b = (by + tip_y) * 0.5
        col = ramp[3] if f < -0.15 else (ramp[2] if f < 0.3 else ramp[1])
        svg.path(
            f"M {x0 - 1.5:.2f} {by:.2f} Q {cx_b - 0.8:.2f} {cy_b:.2f} {tip_x:.2f} {tip_y:.2f} "
            f"Q {cx_b + 1.2:.2f} {cy_b:.2f} {x0 + 1.5:.2f} {by:.2f} Z",
            col,
        )
        if f < -0.2:
            svg.line(x0, by - 2, tip_x, tip_y + 1, ramp[4], 0.9)
    return svg.to_svg()


def build_fern(rng: random.Random, *, w: int, h: int, ramp: list[RGB]) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 5.0
    angles = [-164, -132, -92, -52, -18]
    for idx, deg in enumerate(angles):
        rad = math.radians(deg + rng.uniform(-4, 4))
        fl = w * (0.44 if abs(deg + 90) > 25 else 0.38)
        ex = bx + math.cos(rad) * fl
        ey = by + math.sin(rad) * fl * 0.82
        cx_f = (bx + ex) * 0.5
        cy_f = (by + ey) * 0.5 - 3.0
        col = ramp[3] if deg < -88 else ramp[2]
        svg.quad(bx, by, cx_f, cy_f, ex, ey, ramp[1], 1.4)
        for k in range(1, 5):
            t = k / 5.0
            u = 1.0 - t
            px = u * u * bx + 2 * u * t * cx_f + t * t * ex
            py = u * u * by + 2 * u * t * cy_f + t * t * ey
            llen = (1.0 - t * 0.55) * 4.6
            nx = -math.sin(rad) * llen
            ny = math.cos(rad) * llen
            svg.poly([(px, py), (px + nx, py + ny - 0.8), (px + math.cos(rad) * 1.4, py + math.sin(rad) * 1.4)], col)
            svg.poly([(px, py), (px - nx, py - ny - 0.8), (px + math.cos(rad) * 1.4, py + math.sin(rad) * 1.4)], ramp[1])
        svg.ellipse(ex, ey, 1.3, 1.3, ramp[4] if idx < 2 else col)
    return svg.to_svg()


def build_reeds(rng: random.Random, *, w: int, h: int, ramp: list[RGB], cattails: int = 2) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 5.0
    for i in range(6):
        f = (i / 5.0) * 2.0 - 1.0
        x0 = bx + f * w * 0.24
        tip_x = bx + f * w * 0.34 + rng.uniform(-2, 2)
        tip_y = by - h * rng.uniform(0.42, 0.78)
        svg.path(
            f"M {x0 - 1.3:.2f} {by:.2f} Q {x0 + f * 3:.2f} {(by + tip_y) * 0.5:.2f} {tip_x:.2f} {tip_y:.2f} "
            f"Q {x0 + f * 4 + 1.2:.2f} {(by + tip_y) * 0.5:.2f} {x0 + 1.3:.2f} {by:.2f} Z",
            ramp[3 if i < 2 else (2 if i < 4 else 1)],
        )
    for k in range(cattails):
        cx_r = bx + (k - (cattails - 1) * 0.5) * 6.0 + rng.uniform(-1, 1)
        top_y = by - h * rng.uniform(0.68, 0.84)
        svg.line(cx_r, by, cx_r, top_y - 3, ramp[1], 1.5)
        svg.rect(cx_r - 2.0, top_y + 2, 4.0, 8.0, ACCENTS["cattail"], rx=1.8)
        svg.rect(cx_r - 1.6, top_y + 2.8, 1.4, 5.5, ACCENTS["cattail_hi"], rx=0.7)
    return svg.to_svg()


def build_glowcap(rng: random.Random, *, w: int, h: int, cap_ramp: list[RGB], count: int = 3) -> str:
    svg = SvgBuilder(w, h)
    by = h - 6.0
    if count == 1:
        caps = [(w * 0.5, by, h * 0.58, w * 0.32)]
    elif count == 2:
        caps = [(w * 0.36, by, h * 0.44, w * 0.20), (w * 0.62, by, h * 0.60, w * 0.26)]
    else:
        caps = [
            (w * 0.26, by, h * 0.34, w * 0.16),
            (w * 0.52, by, h * 0.60, w * 0.25),
            (w * 0.76, by, h * 0.40, w * 0.17),
        ]
    for cx, base_y, ch, cr in caps:
        cap_y = base_y - ch
        svg.path(
            f"M {cx - cr * 0.22:.2f} {base_y:.2f} Q {cx - cr * 0.18:.2f} {cap_y + ch * 0.45:.2f} {cx - cr * 0.14:.2f} {cap_y + cr * 0.2:.2f} "
            f"L {cx + cr * 0.18:.2f} {cap_y + cr * 0.2:.2f} Q {cx + cr * 0.22:.2f} {cap_y + ch * 0.45:.2f} {cx + cr * 0.24:.2f} {base_y:.2f} Z",
            ACCENTS["stem_cream"],
        )
        svg.ellipse(cx, cap_y + cr * 0.32, cr * 0.88, cr * 0.28, cap_ramp[3])
        svg.path(
            f"M {cx - cr:.2f} {cap_y + cr * 0.30:.2f} Q {cx - cr * 0.9:.2f} {cap_y - cr * 0.68:.2f} {cx:.2f} {cap_y - cr * 0.72:.2f} "
            f"Q {cx + cr * 0.9:.2f} {cap_y - cr * 0.68:.2f} {cx + cr:.2f} {cap_y + cr * 0.30:.2f} Z",
            cap_ramp[1],
        )
        svg.path(
            f"M {cx - cr * 0.86:.2f} {cap_y + cr * 0.12:.2f} Q {cx - cr * 0.72:.2f} {cap_y - cr * 0.64:.2f} {cx - cr * 0.06:.2f} {cap_y - cr * 0.66:.2f} "
            f"Q {cx + cr * 0.62:.2f} {cap_y - cr * 0.60:.2f} {cx + cr * 0.68:.2f} {cap_y + cr * 0.08:.2f} Z",
            cap_ramp[2],
        )
        svg.ellipse(cx - cr * 0.22, cap_y - cr * 0.24, cr * 0.46, cr * 0.28, cap_ramp[3])
        svg.ellipse(cx - cr * 0.30, cap_y - cr * 0.36, cr * 0.20, cr * 0.12, cap_ramp[4])
    return svg.to_svg()


def build_cactus(rng: random.Random, *, w: int, h: int, ramp: list[RGB], style: str = "saguaro", bloom: bool = False) -> str:
    svg = SvgBuilder(w, h)
    bx = w * 0.5
    by = h - 6.0
    deep, sh, mid, lit, _ = ramp
    if style == "barrel":
        rx, ry = w * 0.32, h * 0.32
        cy = by - ry
        svg.ellipse(bx, cy, rx, ry, mid)
        svg.ellipse(bx - rx * 0.28, cy - ry * 0.10, rx * 0.46, ry * 0.76, lit)
        for off in [-0.55, -0.18, 0.22, 0.55]:
            svg.line(bx + off * rx, cy - ry * 0.82, bx + off * rx, cy + ry * 0.82, deep, 1.0)
        if bloom:
            svg.ellipse(bx, cy - ry * 0.90, 3.2, 2.4, ACCENTS["cactus_bloom"])
    elif style == "prickly":
        pads = [(bx, by - 7, 7.0, 7.0), (bx - 6.5, by - 14, 5.6, 5.6), (bx + 6.0, by - 13, 5.2, 5.4), (bx + 1.0, by - 21, 4.6, 4.8)]
        for px, py, prx, pry in pads:
            svg.ellipse(px, py, prx, pry, mid)
            svg.ellipse(px - prx * 0.24, py - pry * 0.22, prx * 0.52, pry * 0.48, lit)
            if bloom and py < by - 18:
                svg.ellipse(px, py - pry * 0.90, 2.6, 2.0, ACCENTS["cactus_bloom"])
    elif style == "agave":
        for i in range(-4, 5):
            ang = -90 + i * 18
            rad = math.radians(ang)
            llen = w * (0.44 - abs(i) * 0.035)
            ex = bx + math.cos(rad) * llen
            ey = by + math.sin(rad) * llen
            col = lit if i < -1 else (mid if i < 2 else sh)
            svg.poly([(bx - 2.4, by), (ex, ey), (bx + 2.4, by)], col)
    else:
        cw = max(6.0, w * 0.22)
        top_y = h * 0.14
        svg.rect(bx - cw * 0.5, top_y, cw, by - top_y, mid, rx=cw * 0.48)
        svg.rect(bx - cw * 0.42, top_y + 1, cw * 0.46, by - top_y - 2, lit, rx=cw * 0.24)
        svg.rect(bx + cw * 0.18, top_y + 2, cw * 0.30, by - top_y - 3, sh, rx=cw * 0.16)
        svg.line(bx - cw * 0.18, top_y + 3, bx - cw * 0.18, by - 2, deep, 0.9)
        svg.line(bx + cw * 0.20, top_y + 3, bx + cw * 0.20, by - 2, deep, 0.9)
        svg.line(bx - cw * 0.3, by - h * 0.38, bx - w * 0.28, by - h * 0.38, mid, cw * 0.72)
        svg.line(bx - w * 0.28, by - h * 0.38, bx - w * 0.28, by - h * 0.62, lit, cw * 0.68)
        svg.line(bx + cw * 0.3, by - h * 0.46, bx + w * 0.28, by - h * 0.46, mid, cw * 0.68)
        svg.line(bx + w * 0.28, by - h * 0.46, bx + w * 0.28, by - h * 0.72, mid, cw * 0.66)
        if bloom:
            svg.ellipse(bx, top_y - 1.0, 2.8, 2.2, ACCENTS["cactus_bloom"])
    return svg.to_svg()


def build_mushroom_cluster(rng: random.Random, *, w: int, h: int, cap_ramp: list[RGB], count: int = 3) -> str:
    return build_glowcap(rng, w=w, h=h, cap_ramp=cap_ramp, count=count)
