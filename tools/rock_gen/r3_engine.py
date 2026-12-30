"""R3.1 Sculpted Crisp-Facet 16-bit Pixel-Art Rock Engine.

Combines the best of handcrafted Pixel Crawler stone craft with procedural
3/4 top-down geology:
  * Chiseled asymmetrical polygonal silhouettes rooted flat into the ground
    (never ovals, never stacked toy blocks, never stray 1px debris).
  * True crisp planar faceting via seeded 3D half-plane / ridge-cell carving:
    every facet is filled with ONE bold, flat, hue-shifted ramp tone (0..5)
    giving instant 3D mass & strong sunlit-top vs shadowed-flank value split.
  * Smooth / water-worn stones use clean cel-shaded crescent bands with soft
    bevelled shoulders & warm-to-cool bounce light (no fake egg cracks!).
  * Selective crisp 2-4px bevel catchlights (tone 5) ONLY on sharp sunlit
    ridge breaks, and sparse darker crease pixels only where planes drop sharply.
  * Chunky scalloped moss / snow / leaf / lichen cushions on upper shelves,
    biome-specific grounded foot dressing, crisp 1px warm-umber outline.
  * Bespoke translucent hexagonal crystal spears, embedded metallic ore veins,
    sharp hexagonal basalt colonnades, carved glowing runestones, and arches.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Optional, Sequence

import numpy as np
from PIL import Image

from r3_palettes import (
    BARNACLE,
    BASALT,
    DressRamp,
    GemRamp,
    GRASS_DRY,
    KELP,
    LEAF_CRIMSON,
    LEAF_GOLD,
    LEAF_ORANGE,
    MOSS_TAIGA,
    PATINA,
    RGB,
    SAND_DRIFT,
    SNOW_CAP,
    StoneRamp,
    WATER_POOL,
    mix,
)

SHADOW_RGB: RGB = (12, 18, 28)

# 3/4 top-down sun from upper-left-front
_L = np.array([-0.55, -0.42, 0.72], dtype=np.float32)
SUN = _L / float(np.linalg.norm(_L))

MAT_NONE = 0
MAT_STONE = 1
MAT_DRESS = 2
MAT_GEM = 3
MAT_WOOD = 4


# ---------------------------------------------------------------------------
# Fast numpy morphological helpers
# ---------------------------------------------------------------------------
def shift_bool(m: np.ndarray, dy: int, dx: int, fill: bool = False) -> np.ndarray:
    h, w = m.shape
    out = np.full((h, w), fill, dtype=bool)
    sy0, sy1 = max(0, -dy), min(h, h - dy)
    sx0, sx1 = max(0, -dx), min(w, w - dx)
    if sy1 > sy0 and sx1 > sx0:
        out[sy0 + dy:sy1 + dy, sx0 + dx:sx1 + dx] = m[sy0:sy1, sx0:sx1]
    return out


def shift_i(a: np.ndarray, dy: int, dx: int, fill: int = -1) -> np.ndarray:
    h, w = a.shape
    out = np.full((h, w), fill, dtype=a.dtype)
    sy0, sy1 = max(0, -dy), min(h, h - dy)
    sx0, sx1 = max(0, -dx), min(w, w - dx)
    if sy1 > sy0 and sx1 > sx0:
        out[sy0 + dy:sy1 + dy, sx0 + dx:sx1 + dx] = a[sy0:sy1, sx0:sx1]
    return out


def shift_f(a: np.ndarray, dy: int, dx: int, fill: float = 0.0) -> np.ndarray:
    h, w = a.shape
    out = np.full((h, w), fill, dtype=np.float32)
    sy0, sy1 = max(0, -dy), min(h, h - dy)
    sx0, sx1 = max(0, -dx), min(w, w - dx)
    if sy1 > sy0 and sx1 > sx0:
        out[sy0 + dy:sy1 + dy, sx0 + dx:sx1 + dx] = a[sy0:sy1, sx0:sx1]
    return out


def dilate4(m: np.ndarray) -> np.ndarray:
    return m | shift_bool(m, -1, 0) | shift_bool(m, 1, 0) | shift_bool(m, 0, -1) | shift_bool(m, 0, 1)


def erode4(m: np.ndarray) -> np.ndarray:
    return m & shift_bool(m, -1, 0) & shift_bool(m, 1, 0) & shift_bool(m, 0, -1) & shift_bool(m, 0, 1)


def keep_large_components(mask: np.ndarray, min_px: int = 8) -> np.ndarray:
    """Remove tiny disconnected stray specks so outlines never float off the rock."""
    h, w = mask.shape
    visited = np.zeros((h, w), dtype=bool)
    out = np.zeros((h, w), dtype=bool)
    ys, xs = np.nonzero(mask)
    for sy, sx in zip(ys, xs):
        if visited[sy, sx]:
            continue
        stack = [(int(sy), int(sx))]
        visited[sy, sx] = True
        comp = []
        while stack:
            cy, cx = stack.pop()
            comp.append((cy, cx))
            for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
                if 0 <= ny < h and 0 <= nx < w and mask[ny, nx] and not visited[ny, nx]:
                    visited[ny, nx] = True
                    stack.append((ny, nx))
        if len(comp) >= min_px:
            for cy, cx in comp:
                out[cy, cx] = True
    return out


def value_noise(h: int, w: int, cell: float, rng: np.random.Generator) -> np.ndarray:
    gy = max(2, int(math.ceil(h / cell)) + 2)
    gx = max(2, int(math.ceil(w / cell)) + 2)
    grid = rng.random((gy, gx), dtype=np.float32)
    ys = np.arange(h, dtype=np.float32) / cell
    xs = np.arange(w, dtype=np.float32) / cell
    iy = np.floor(ys).astype(np.int32)
    ix = np.floor(xs).astype(np.int32)
    fy = ys - iy
    fx = xs - ix
    uy = fy * fy * (3.0 - 2.0 * fy)
    ux = fx * fx * (3.0 - 2.0 * fx)
    v00 = grid[iy[:, None], ix[None, :]]
    v10 = grid[iy[:, None], ix[None, :] + 1]
    v01 = grid[iy[:, None] + 1, ix[None, :]]
    v11 = grid[iy[:, None] + 1, ix[None, :] + 1]
    top = v00 * (1.0 - ux[None, :]) + v10 * ux[None, :]
    bot = v01 * (1.0 - ux[None, :]) + v11 * ux[None, :]
    return top * (1.0 - uy[:, None]) + bot * uy[:, None]


def fbm2(h: int, w: int, base_cell: float, rng: np.random.Generator) -> np.ndarray:
    return value_noise(h, w, base_cell, rng) * 0.68 + value_noise(h, w, max(2.0, base_cell * 0.5), rng) * 0.32


def poly_mask(h: int, w: int, pts: Sequence[tuple[float, float]]) -> np.ndarray:
    """Fast scanline rasterization of a 2D polygon into a boolean numpy mask."""
    from PIL import ImageDraw
    im = Image.new("L", (w, h), 0)
    dr = ImageDraw.Draw(im)
    dr.polygon([(float(x), float(y)) for x, y in pts], fill=255)
    return np.asarray(im) > 0


# ---------------------------------------------------------------------------
# Canvas
# ---------------------------------------------------------------------------
@dataclass
class RockCanvas:
    w: int
    h: int
    rgba: np.ndarray = field(init=False)
    tone: np.ndarray = field(init=False)
    mat: np.ndarray = field(init=False)
    nz: np.ndarray = field(init=False)
    facet_id: np.ndarray = field(init=False)

    def __post_init__(self) -> None:
        self.rgba = np.zeros((self.h, self.w, 4), dtype=np.uint8)
        self.tone = np.full((self.h, self.w), -1, dtype=np.int16)
        self.mat = np.zeros((self.h, self.w), dtype=np.uint8)
        self.nz = np.zeros((self.h, self.w), dtype=np.float32)
        self.facet_id = np.full((self.h, self.w), -1, dtype=np.int16)

    @property
    def solid(self) -> np.ndarray:
        return self.rgba[..., 3] == 255

    def set_px(self, y: int, x: int, rgb: RGB, mat: int = MAT_STONE, tone: int = -1) -> None:
        if 0 <= y < self.h and 0 <= x < self.w:
            self.rgba[y, x, 0] = rgb[0]
            self.rgba[y, x, 1] = rgb[1]
            self.rgba[y, x, 2] = rgb[2]
            self.rgba[y, x, 3] = 255
            self.mat[y, x] = mat
            if tone >= -1:
                self.tone[y, x] = tone


# ---------------------------------------------------------------------------
# Facet cleanup (eliminates orphan 1px confetti inside flat planes)
# ---------------------------------------------------------------------------
def _clean_orphans(tone: np.ndarray, mask: np.ndarray) -> np.ndarray:
    t = tone.copy()
    er = erode4(mask)
    u = shift_i(t, -1, 0, -1)
    d = shift_i(t, 1, 0, -1)
    l = shift_i(t, 0, -1, -1)
    r = shift_i(t, 0, 1, -1)
    orphan = er & (t != u) & (t != d) & (t != l) & (t != r)
    for yy, xx in zip(*np.nonzero(orphan)):
        nbs = [int(v) for v in (u[yy, xx], d[yy, xx], l[yy, xx], r[yy, xx]) if v >= 0]
        if nbs:
            t[yy, xx] = max(set(nbs), key=lambda v: nbs.count(v))
    return t


# ---------------------------------------------------------------------------
# Crisp Pixel-Crawler-Style Planar Rock Painter (THE SECRET SAUCE!)
# ---------------------------------------------------------------------------
def paint_faceted_stone(
    cv: RockCanvas,
    mask: np.ndarray,
    ramp: StoneRamp,
    rng: np.random.Generator,
    *,
    smooth: bool = False,
    n_facets: int = 7,
    ledge_count: int = 0,
    cleft_mask: Optional[np.ndarray] = None,
    top_bias: float = 0.0,
    occlusion_seam: bool = True,
    wet_frac: float = 0.0,
    wet_ramp: Optional[StoneRamp] = None,
    bottom_grime: float = 0.16,
    chisel_marks: bool = True,
) -> np.ndarray:
    """Shade ANY rock silhouette into bold, flat, handcrafted-feeling 3/4 rock facets!

    Instead of murky smooth gradients or black triangle wireframes:
      - Faceted mode partitions the silhouette into clean angular Voronoi-like
        cleavage planes driven by a sculpted 3/4 rock volume:
          * top-left sunlit plateau  -> tone 4 (bright warm!)
          * upper-left / center body -> tone 3 (primary mid stone!)
          * front steep bevel        -> tone 2 (shaded transition!)
          * right / lower-right wall -> tone 1 (deep cool shadow!)
          * deep recessed lip/pocket -> tone 0 (crevice occlusion!)
        Then adds crisp broken 2-5px bevel catchlights (tone 5) ONLY along
        sunlit top-to-front ridge breaks, and sparse darker creases where
        two starkly different planes drop!
      - Smooth mode paints clean cel-shaded river-worn curved bands with a
        warm sunlit upper-left crown, broad midtone curve, crisp crescent
        shadow, and subtle lower-right bounce rim (zero Y-cracks!).
    """
    mask = keep_large_components(mask, min_px=max(5, min(14, int(mask.sum()) // 12)))
    if not mask.any():
        return mask

    h, w = mask.shape
    ys, xs = np.nonzero(mask)
    y0, y1 = int(ys.min()), int(ys.max())
    x0, x1 = int(xs.min()), int(xs.max())
    bh = max(4.0, float(y1 - y0 + 1))
    bw = max(4.0, float(x1 - x0 + 1))
    cx = (x0 + x1) * 0.5
    cy = (y0 + y1) * 0.5
    area = int(mask.sum())

    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    un = (xx - cx) / (bw * 0.5)   # -1 left .. +1 right
    vn = (yy - y0) / bh           #  0 top  ..  1 bottom

    tone = np.full((h, w), -1, dtype=np.int16)
    nz_map = np.zeros((h, w), dtype=np.float32)
    fid = np.full((h, w), -1, dtype=np.int16)

    if smooth:
        # Smooth water-worn river stone: silky-clean curved cel bands + gentle rim!
        wn = (value_noise(h, w, max(6.0, min(bw, bh) * 0.48), rng) - 0.5) * 0.065
        # Distance from upper-left sunlit center
        su = (xx - (cx - bw * 0.21)) / max(2.0, bw * 0.64)
        sv = (yy - (y0 + bh * 0.29)) / max(2.0, bh * 0.60)
        d = np.sqrt(su * su * 0.92 + sv * sv * 1.14) + wn

        t_val = np.zeros((h, w), dtype=np.int16)
        t_val[d < 1.20] = 1
        t_val[d < 0.90] = 2
        t_val[d < 0.61] = 3
        t_val[d < 0.34] = 4
        # Subtle lower-right deep wrap shadow on edge
        br = (un > 0.38) & (vn > 0.45) & (~shift_bool(mask, 0, 1) | ~shift_bool(mask, 1, 0))
        t_val[br] = np.minimum(t_val[br], 1)
        # Subtle warm bounce light rim inside deep right shadow on big boulders
        if area > 400:
            er = erode4(mask)
            bounce = er & (~shift_bool(er, 0, 1) | ~shift_bool(er, 1, 0)) & (un > 0.42) & (vn > 0.38) & (vn < 0.88)
            t_val[bounce & (t_val == 1)] = 2

        # Clean upper-left curved specular arc (never an odd floating blob!)
        crown = (d >= 0.14) & (d <= 0.25) & (vn < 0.32) & (un < 0.02) & mask
        if crown.any() and area > 200:
            t_val[crown] = 5

        tone[mask] = t_val[mask]
        nz_map[mask] = np.clip(1.0 - vn[mask] * 1.15, 0.0, 1.0)
        fid[mask] = 1
    else:
        # ---- CRISP ANGULAR GEOLOGICAL FACETS (Pixel Crawler DNA!) ----
        # Randomize horizontal mirror slightly so planes NEVER form a rigid "+" cross!
        fx = float(rng.uniform(-0.18, 0.18))
        seeds: list[tuple[float, float, int, float]] = []
        # Top sunlit plateau (slightly asymmetric off-center!)
        seeds.append((float(rng.uniform(-0.42, -0.02)), float(rng.uniform(0.12, 0.27)), 4, 0.90))
        if bw >= 34:
            seeds.append((float(rng.uniform(0.08, 0.42)), float(rng.uniform(0.16, 0.34)),
                          3 if rng.random() < 0.55 else 4, 1.02))
        # Left sunlit shoulder
        seeds.append((float(rng.uniform(-0.76, -0.42)), float(rng.uniform(0.38, 0.62)), 3, 0.98))
        # Dominant center/front plane (shifted away from exact center)
        seeds.append((float(rng.uniform(-0.28, 0.22)) + fx * 0.4, float(rng.uniform(0.46, 0.70)),
                      3 if rng.random() < 0.56 else 2, 0.90))
        # Lower front cliff base
        seeds.append((float(rng.uniform(-0.56, 0.12)), float(rng.uniform(0.76, 0.93)), 2, 1.04))
        # Right shadow flank (bold dark right side for massive 3D read!)
        seeds.append((float(rng.uniform(0.38, 0.74)), float(rng.uniform(0.34, 0.62)), 1, 0.94))
        # Deep lower-right shadow corner
        seeds.append((float(rng.uniform(0.36, 0.74)), float(rng.uniform(0.72, 0.92)),
                      1 if rng.random() < 0.45 else 0, 1.0))
        # Extra sculpted cleavage facets for larger boulders/giants
        extra = max(0, n_facets - len(seeds))
        for _ in range(extra):
            eu = float(rng.uniform(-0.72, 0.72))
            ev = float(rng.uniform(0.16, 0.88))
            lv = -eu * 0.55 - (ev - 0.32) * 0.82
            et = 4 if lv > 0.30 else (3 if lv > 0.00 else (2 if lv > -0.28 else 1))
            seeds.append((eu, ev, et, float(rng.uniform(0.90, 1.10))))

        # Stronger diagonal tilt breaks up horizontal/vertical grid lines!
        ang = float(rng.uniform(0.18, 0.52)) * (1.0 if rng.random() < 0.5 else -1.0)
        ca, sa = math.cos(ang), math.sin(ang)
        # Gentle organic bend so facet seams look chiseled by hand
        j_x = (value_noise(h, w, max(5.5, min(bw, bh) * 0.30), rng) - 0.5) * 0.12
        j_y = (value_noise(h, w, max(5.5, min(bw, bh) * 0.30), rng) - 0.5) * 0.12

        best_d = np.full((h, w), 1e9, dtype=np.float32)
        second_d = np.full((h, w), 1e9, dtype=np.float32)
        for idx, (su, sv, st, wt) in enumerate(seeds):
            du = (un - su + j_x) * ca + (vn - sv + j_y) * sa
            dv = -(un - su + j_x) * sa + (vn - sv + j_y) * ca
            # Anisotropic faceted metric (crisp angled planes, wider horizontally in 3/4 view!)
            dist = (np.abs(du) * 0.90 + np.abs(dv) * 1.28) * wt
            dist = np.maximum(dist, np.sqrt(du * du * 0.8 + dv * dv * 1.35) * wt * 0.86)
            better = dist < best_d
            second_d = np.where(better, best_d, np.minimum(second_d, dist))
            best_d = np.where(better, dist, best_d)
            fid = np.where(better, idx, fid)
            t_adj = max(0, min(4, int(round(st + top_bias))))
            tone = np.where(better, t_adj, tone)
            nz_map = np.where(better, float(np.clip(0.96 - sv * 0.95, 0.05, 0.98)), nz_map)

        # Clean facet tone border: subtle 1px bevel highlight (tone 5) on sunlit top ridges
        # and sparse 1px shadow crease where a bright plane drops sharply onto a dark one!
        t_dn = shift_i(tone, 1, 0, -1)
        t_rt = shift_i(tone, 0, 1, -1)
        t_up = shift_i(tone, -1, 0, -1)
        t_lt = shift_i(tone, 0, -1, -1)

        # Sunlit ridge highlight: bright facet bordering darker facet below/right!
        n_hi = value_noise(h, w, 3.6, rng)
        ridge_lit = mask & (tone == 4) & (
            ((t_dn >= 0) & (t_dn <= 2)) | ((t_rt >= 0) & (t_rt <= 2))
        ) & (n_hi > 0.34)
        # Also crisp catchlight on upper-left outer rim of tone 4 facets
        tl_outer = mask & (tone == 4) & (~shift_bool(mask, -1, 0) | ~shift_bool(mask, 0, -1)) & (n_hi > 0.45)
        # Crisp mid-ridge step on tone 3 facing darker tone 1
        mid_ridge = mask & (tone == 3) & ((t_dn == 1) | (t_rt == 1)) & (n_hi > 0.62)

        # Subtle dark crease ONLY where light drops by >= 2 tones (never full wireframes!)
        n_cr = value_noise(h, w, 3.2, rng)
        crease_dn = mask & (tone <= 2) & ((t_up >= tone + 2) | (t_lt >= tone + 2)) & (n_cr > 0.25)

        tone[crease_dn] = np.maximum(0, tone[crease_dn] - 1)
        tone[ridge_lit | tl_outer] = 5
        tone[mid_ridge] = 4

        # Subtle stepped horizontal ledges ONLY on sedimentary outcrops/desert/mesas!
        if ledge_count > 0 and bh >= 26:
            ledge_noise = value_noise(h, w, max(5.0, bw * 0.26), rng)
            for k in range(1, ledge_count + 1):
                ly_frac = k / float(ledge_count + 1)
                ly_row = y0 + ly_frac * bh + (ledge_noise - 0.5) * 4.5 + un * rng.uniform(-1.5, 1.5)
                # 1px crisp dark overhang lip + 1px lit rim right above (broken organically!)
                br_n = value_noise(h, w, 4.2, rng)
                lip = mask & (np.abs(yy - ly_row) < 0.72) & (br_n > 0.28)
                over = mask & (yy >= ly_row - 1.7) & (yy < ly_row - 0.5) & (br_n > 0.36) & (tone >= 2)
                tone[lip] = np.maximum(0, tone[lip] - 2)
                tone[over] = np.minimum(5, tone[over] + 1)

        # Deliberate sparse pixel-art rock chisel flecks inside huge blank facets (NO confetti!)
        if chisel_marks and area >= 360:
            er = erode4(mask)
            same_f = (
                (shift_i(fid, 1, 0, -9) == fid) & (shift_i(fid, -1, 0, -9) == fid)
                & (shift_i(fid, 0, 1, -9) == fid) & (shift_i(fid, 0, -1, -9) == fid)
            ) & er
            # Place a handful of crisp 2-3px horizontal flat chisel chips
            cand_y, cand_x = np.nonzero(same_f)
            if cand_y.size > 0:
                n_chips = max(2, min(14, int(area / 280)))
                for _ in range(n_chips):
                    i = int(rng.integers(0, cand_y.size))
                    cy_i, cx_i = int(cand_y[i]), int(cand_x[i])
                    bt = int(tone[cy_i, cx_i])
                    if bt not in (1, 2, 3, 4):
                        continue
                    cw_i = int(rng.integers(2, 4))
                    delta = -1 if (bt >= 3 and rng.random() < 0.65) else (1 if bt <= 2 else 0)
                    if delta == 0:
                        continue
                    for dx in range(cw_i):
                        if 0 <= cx_i + dx < w and same_f[cy_i, cx_i + dx]:
                            tone[cy_i, cx_i + dx] = max(0, min(5, bt + delta))

    # Optional carved split cleft occlusion
    if cleft_mask is not None:
        tone[mask & cleft_mask] = 0

    # Deepen right-bottom silhouette corner slightly for grounded weight
    br_corner = mask & (~shift_bool(mask, 1, 0) | ~shift_bool(mask, 0, 1)) & (un > 0.15) & (vn > 0.35)
    tone[br_corner & (tone >= 2)] = 1
    tone[br_corner & (tone == 1)] = 0

    # Clean stray 1px orphans inside facets
    tone = _clean_orphans(tone, mask)

    # Interior occlusion seam where this new mass overlaps an earlier mass behind it!
    if occlusion_seam and cv.solid.any():
        ring = dilate4(mask) & ~mask & cv.solid & (cv.mat == MAT_STONE)
        for sy, sx in zip(*np.nonzero(ring)):
            old = (int(cv.rgba[sy, sx, 0]), int(cv.rgba[sy, sx, 1]), int(cv.rgba[sy, sx, 2]))
            c = mix(old, ramp.crevice, 0.62)
            cv.rgba[sy, sx, 0] = c[0]
            cv.rgba[sy, sx, 1] = c[1]
            cv.rgba[sy, sx, 2] = c[2]
            cv.tone[sy, sx] = max(0, int(cv.tone[sy, sx]) - 2)

    # Optional bottom dirt-contact grime & coastal intertidal wet band
    wet_y = y1 - bh * wet_frac if wet_frac > 0 else y1 + 20
    grime_y = y1 - bh * bottom_grime if bottom_grime > 0 else y1 + 20
    wn_b = value_noise(h, w, 3.8, rng)

    for py, px in zip(*np.nonzero(mask)):
        t = int(tone[py, px])
        if t < 0:
            t = 2
        if bottom_grime > 0 and py >= grime_y + (wn_b[py, px] - 0.5) * 2.5 and t >= 2:
            t -= 1
        rgb = ramp.tone(t)
        if wet_frac > 0 and wet_ramp is not None:
            wy = wet_y + (wn_b[py, px] - 0.5) * 3.5
            if py >= wy:
                rgb = wet_ramp.tone(max(0, t - 1)) if py < wy + 1.5 else wet_ramp.tone(min(4, t))
        cv.rgba[py, px, 0] = rgb[0]
        cv.rgba[py, px, 1] = rgb[1]
        cv.rgba[py, px, 2] = rgb[2]
        cv.rgba[py, px, 3] = 255
        cv.tone[py, px] = t
        cv.mat[py, px] = MAT_STONE
        cv.nz[py, px] = float(nz_map[py, px])
        cv.facet_id[py, px] = int(fid[py, px])

    return mask


# ---------------------------------------------------------------------------
# Chiseled Silhouette Polygon Generators (NO sterile ovals / NO stacked boxes!)
# ---------------------------------------------------------------------------
def poly_boulder(
    cx: float, by: float, bw: float, bh: float, rng: np.random.Generator,
    *, smooth: bool = False, flat_top: bool = False, lean: float = 0.0,
) -> list[tuple[float, float]]:
    """Asymmetrical grounded 3/4 boulder silhouette polygon."""
    hw = bw * 0.50
    y_top = by - bh
    if smooth:
        # Smooth water-worn asymmetric rounded-trapezoid pebble/boulder (12 vertices)
        pts = []
        n = 12
        asym = float(rng.uniform(-0.14, 0.14))
        for k in range(n):
            a = k * (math.tau / n)
            sx = math.cos(a)
            sy = math.sin(a)
            # Wider near base, gently rounded top shifted slightly toward sun
            w_mod = 1.0 + 0.12 * max(0.0, sy) - 0.10 * max(0.0, -sy)
            r = 1.0 + float(rng.uniform(-0.07, 0.07))
            x = cx + sx * hw * w_mod * r + asym * max(0.0, -sy) * bw * 0.4
            if sy > 0.42:
                y = by - max(0.0, (1.0 - sy) * 3.0)
            else:
                y = (by - bh * 0.47) + sy * (bh * 0.52) * r
            pts.append((x, y))
        return pts

    # Faceted chiseled rock polygon: flat grounded base, bold angled walls, asymmetrical crown!
    pk_off = float(rng.uniform(-0.22, 0.18)) + lean * 0.35
    if flat_top:
        return [
            (cx - hw * float(rng.uniform(0.84, 0.96)), by),
            (cx - hw * float(rng.uniform(0.96, 1.04)), by - bh * float(rng.uniform(0.32, 0.44))),
            (cx - hw * float(rng.uniform(0.70, 0.86)), by - bh * float(rng.uniform(0.72, 0.84))),
            (cx - hw * float(rng.uniform(0.24, 0.44)), y_top + bh * float(rng.uniform(0.0, 0.08))),
            (cx + hw * float(rng.uniform(0.22, 0.44)), y_top + bh * float(rng.uniform(0.04, 0.12))),
            (cx + hw * float(rng.uniform(0.74, 0.90)), by - bh * float(rng.uniform(0.60, 0.74))),
            (cx + hw * float(rng.uniform(0.94, 1.04)), by - bh * float(rng.uniform(0.26, 0.40))),
            (cx + hw * float(rng.uniform(0.82, 0.95)), by),
        ]
    return [
        (cx - hw * float(rng.uniform(0.82, 0.95)), by),
        (cx - hw * float(rng.uniform(0.96, 1.05)), by - bh * float(rng.uniform(0.28, 0.44))),
        (cx - hw * float(rng.uniform(0.76, 0.90)) + lean * bw * 0.10, by - bh * float(rng.uniform(0.66, 0.78))),
        (cx + (pk_off - 0.18) * hw, y_top + bh * float(rng.uniform(0.02, 0.09))),
        (cx + (pk_off + 0.24) * hw, y_top + bh * float(rng.uniform(0.0, 0.07))),
        (cx + hw * float(rng.uniform(0.62, 0.80)) + lean * bw * 0.14, by - bh * float(rng.uniform(0.64, 0.78))),
        (cx + hw * float(rng.uniform(0.94, 1.04)), by - bh * float(rng.uniform(0.30, 0.44))),
        (cx + hw * float(rng.uniform(0.84, 0.96)), by),
    ]


def poly_spire(
    cx: float, by: float, bw: float, bh: float, rng: np.random.Generator,
    *, style: str = "crag",
) -> list[tuple[float, float]]:
    """Continuous chiseled monolithic spire silhouette (ZERO floating stacked hats!)."""
    hw = bw * 0.50
    y_top = by - bh

    if style == "hoodoo":
        # Asymmetric carved desert hoodoo: broad flat-topped cap -> undercut waist -> wide stepped base!
        return [
            (cx - hw * 0.88, by),
            (cx - hw * 0.94, by - bh * 0.18),
            (cx - hw * 0.58, by - bh * 0.30),
            (cx - hw * 0.34, by - bh * 0.48),
            (cx - hw * 0.38, by - bh * 0.66),
            (cx - hw * 0.94, by - bh * 0.72),
            (cx - hw * 0.98, by - bh * 0.86),
            (cx - hw * 0.60, y_top + bh * 0.03),
            (cx + hw * 0.26, y_top),
            (cx + hw * 0.86, by - bh * 0.88),
            (cx + hw * 0.80, by - bh * 0.70),
            (cx + hw * 0.44, by - bh * 0.64),
            (cx + hw * 0.38, by - bh * 0.44),
            (cx + hw * 0.60, by - bh * 0.26),
            (cx + hw * 0.92, by - bh * 0.14),
            (cx + hw * 0.84, by),
        ]
    if style == "menhir":
        tilt = float(rng.uniform(-0.16, 0.16)) * hw
        return [
            (cx - hw * 0.80, by),
            (cx - hw * 0.88, by - bh * 0.28),
            (cx - hw * 0.74, by - bh * 0.68),
            (cx - hw * 0.58 + tilt, y_top + bh * 0.11),
            (cx + hw * 0.12 + tilt, y_top),
            (cx + hw * 0.64 + tilt, y_top + bh * 0.14),
            (cx + hw * 0.80, by - bh * 0.56),
            (cx + hw * 0.88, by - bh * 0.24),
            (cx + hw * 0.78, by),
        ]
    if style == "sea_stack":
        skew = float(rng.uniform(-0.16, 0.16)) * hw
        return [
            (cx - hw * 0.90, by),
            (cx - hw * 0.94, by - bh * 0.18),
            (cx - hw * 0.62, by - bh * 0.30),
            (cx - hw * 0.76, by - bh * 0.54),
            (cx - hw * 0.50 + skew, by - bh * 0.82),
            (cx - hw * 0.18 + skew, y_top + bh * 0.04),
            (cx + hw * 0.34 + skew, y_top),
            (cx + hw * 0.62, by - bh * 0.72),
            (cx + hw * 0.80, by - bh * 0.44),
            (cx + hw * 0.54, by - bh * 0.24),
            (cx + hw * 0.92, by - bh * 0.14),
            (cx + hw * 0.88, by),
        ]
    if style == "karst":
        return [
            (cx - hw * 0.86, by),
            (cx - hw * 0.94, by - bh * 0.24),
            (cx - hw * 0.70, by - bh * 0.46),
            (cx - hw * 0.78, by - bh * 0.62),
            (cx - hw * 0.48, by - bh * 0.82),
            (cx - hw * 0.22, y_top + bh * 0.05),
            (cx + hw * 0.18, y_top),
            (cx + hw * 0.50, by - bh * 0.80),
            (cx + hw * 0.72, by - bh * 0.54),
            (cx + hw * 0.60, by - bh * 0.36),
            (cx + hw * 0.92, by - bh * 0.20),
            (cx + hw * 0.82, by),
        ]
    if style == "leaning":
        s = 1.0 if rng.random() < 0.5 else -1.0
        return [
            (cx - hw * 0.78, by),
            (cx - hw * 0.86, by - bh * 0.26),
            (cx - hw * 0.58 + s * hw * 0.18, by - bh * 0.60),
            (cx - hw * 0.34 + s * hw * 0.46, y_top + bh * 0.08),
            (cx + hw * 0.08 + s * hw * 0.44, y_top),
            (cx + hw * 0.44 + s * hw * 0.26, by - bh * 0.54),
            (cx + hw * 0.84, by - bh * 0.26),
            (cx + hw * 0.76, by),
        ]
    if style == "notched":
        return [
            (cx - hw * 0.88, by),
            (cx - hw * 0.96, by - bh * 0.34),
            (cx - hw * 0.62, by - bh * 0.56),
            (cx - hw * 0.42, by - bh * 0.80),
            (cx - hw * 0.16, y_top),
            (cx + hw * 0.20, y_top + bh * 0.10),
            (cx + hw * 0.30, by - bh * 0.58),
            (cx + hw * 0.74, by - bh * 0.48),
            (cx + hw * 0.94, by - bh * 0.24),
            (cx + hw * 0.86, by),
        ]
    # Classic asymmetric sharp alpine crag blade
    s_lean = 1.0 if rng.random() < 0.5 else -1.0
    return [
        (cx - hw * 0.86, by),
        (cx - hw * 0.94, by - bh * 0.24),
        (cx - hw * 0.72, by - bh * 0.52),
        (cx - hw * 0.36 + s_lean * hw * 0.14, by - bh * 0.78),
        (cx + s_lean * hw * 0.18, y_top),
        (cx + hw * 0.48 + s_lean * hw * 0.08, by - bh * 0.74),
        (cx + hw * 0.72, by - bh * 0.44),
        (cx + hw * 0.92, by - bh * 0.20),
        (cx + hw * 0.82, by),
    ]


def build_arch_mask(
    h: int, w: int, cx: float, by: float, bw: float, bh: float, rng: np.random.Generator,
) -> tuple[np.ndarray, np.ndarray]:
    """Build ONE monolithic sweeping stone arch mask + inner vault shadow mask."""
    hw = bw * 0.50
    y_top = by - bh
    outer_pts = [
        (cx - hw * 0.94, by),
        (cx - hw * 1.00, by - bh * 0.34),
        (cx - hw * 0.88, by - bh * 0.70),
        (cx - hw * 0.54, y_top + bh * 0.09),
        (cx - hw * 0.12, y_top),
        (cx + hw * 0.38, y_top + bh * 0.04),
        (cx + hw * 0.82, by - bh * 0.72),
        (cx + hw * 1.00, by - bh * 0.34),
        (cx + hw * 0.92, by),
    ]
    outer = poly_mask(h, w, outer_pts)
    # Rugged vaulted opening rooted at bottom
    ow = bw * float(rng.uniform(0.22, 0.27))
    oh = bh * float(rng.uniform(0.56, 0.64))
    inner_pts = [
        (cx - ow * 1.02, by + 2),
        (cx - ow * 0.94, by - oh * 0.48),
        (cx - ow * 0.60, by - oh * 0.88),
        (cx + float(rng.uniform(-3, 3)), by - oh),
        (cx + ow * 0.58, by - oh * 0.86),
        (cx + ow * 0.96, by - oh * 0.46),
        (cx + ow * 1.04, by + 2),
    ]
    hole = poly_mask(h, w, inner_pts)
    mask = keep_large_components(outer & ~hole, min_px=20)
    # Cast shadow rim tucked directly under the inner vault arch
    yy = np.arange(h, dtype=np.float32)[:, None]
    vault_lip = mask & dilate4(dilate4(hole)) & (yy < by - oh * 0.22)
    return mask, vault_lip


# ---------------------------------------------------------------------------
# Biome Dressing (Scalloped cushions, leaves, wet band, barnacles, kelp, vines)
# ---------------------------------------------------------------------------
def apply_cushion_cap(
    cv: RockCanvas,
    mask: np.ndarray,
    ramp: DressRamp,
    rng: np.random.Generator,
    *,
    coverage: float = 0.50,
    snow_mode: bool = False,
) -> None:
    """Chunky scalloped moss/snow/lichen cushions hugging the top crown + 1px cast shadow."""
    if not mask.any():
        return
    ys, xs = np.nonzero(mask)
    y0, y1 = int(ys.min()), int(ys.max())
    span = max(4.0, float(y1 - y0))
    yy, xx = np.mgrid[0:cv.h, 0:cv.w].astype(np.float32)
    # Strictly top 36% of rock silhouette (never smears down vertical front cliff!)
    y_max_cap = y0 + span * (0.42 if snow_mode else 0.36)
    n = fbm2(cv.h, cv.w, max(4.0, span * 0.16), rng)
    x_mid = float(xs.mean())
    x_span = max(4.0, float(xs.max() - xs.min()))
    yn = (yy - y0) / span
    xn = (xx - x_mid) / x_span
    # Hug upper-left sunlit rim!
    score = n - yn * 1.15 - xn * 0.16
    thresh = 0.42 - coverage * 0.40
    cap = mask & (yy <= y_max_cap) & (score > thresh)
    cap = keep_large_components(cap, min_px=4)
    if not cap.any():
        return

    # 1px dark occlusion lip on stone right below cushion edge
    under = shift_bool(cap, 1, 0) & ~cap & mask & (cv.mat == MAT_STONE)
    for sy, sx in zip(*np.nonzero(under)):
        old = (int(cv.rgba[sy, sx, 0]), int(cv.rgba[sy, sx, 1]), int(cv.rgba[sy, sx, 2]))
        d = mix(old, ramp.deep, 0.55)
        cv.rgba[sy, sx, 0] = d[0]
        cv.rgba[sy, sx, 1] = d[1]
        cv.rgba[sy, sx, 2] = d[2]

    up = ~shift_bool(cap, -1, 0)
    dn = ~shift_bool(cap, 1, 0)
    lt = ~shift_bool(cap, 0, -1)
    rt = ~shift_bool(cap, 0, 1)
    ln = value_noise(cv.h, cv.w, 3.4, rng)
    for sy, sx in zip(*np.nonzero(cap)):
        if dn[sy, sx]:
            tv = 0 if not snow_mode else 1
        elif up[sy, sx] or (lt[sy, sx] and ln[sy, sx] > 0.25):
            tv = 3
        elif rt[sy, sx]:
            tv = 1
        else:
            tv = 2 if ln[sy, sx] > 0.36 else 1
        cv.set_px(sy, sx, ramp.tone(tv), mat=MAT_DRESS, tone=tv)


def apply_leaf_clusters(cv: RockCanvas, mask: np.ndarray, ramps: Sequence[DressRamp],
                        rng: np.random.Generator, *, count: int = 5) -> None:
    ys, xs = np.nonzero(mask)
    if ys.size == 0:
        return
    y0, y1 = int(ys.min()), int(ys.max())
    y_cut = y0 + int((y1 - y0) * 0.42)
    valid = ys <= y_cut
    ys, xs = ys[valid], xs[valid]
    if ys.size == 0:
        return
    for _ in range(count):
        i = int(rng.integers(0, ys.size))
        ly, lx = int(ys[i]), int(xs[i])
        r = ramps[int(rng.integers(0, len(ramps)))]
        pat = ((0, 0, 3), (0, 1, 2), (1, 0, 1), (1, 1, 0)) if rng.random() < 0.5 else ((0, 0, 2), (0, 1, 3), (1, -1, 1), (1, 0, 2))
        for dy, dx, tv in pat:
            py, px = ly + dy, lx + dx
            if 0 <= py < cv.h and 0 <= px < cv.w and mask[py, px]:
                cv.set_px(py, px, r.tone(tv), mat=MAT_DRESS, tone=tv)


def apply_foot_dressing(cv: RockCanvas, foot_kind: str, ramp: DressRamp,
                        rng: np.random.Generator, *, scale: float = 1.0) -> None:
    solid = cv.solid
    if not solid.any() or foot_kind in ("bare", "wet"):
        return
    ys, xs = np.nonzero(solid)
    y_bot = int(ys.max())
    x_min, x_max = int(xs.min()), int(xs.max())
    span = max(4, x_max - x_min)
    if foot_kind == "moss":
        n_clumps = 1 if span < 24 else 2
        for k in range(n_clumps):
            cx = x_min + int(span * (float(rng.uniform(0.06, 0.22)) if k == 0 else float(rng.uniform(0.78, 0.94))))
            col = np.nonzero(solid[:, max(0, min(cv.w - 1, cx))])[0]
            if col.size == 0 or int(col.max()) < y_bot - 4:
                continue
            by = int(col.max())
            cw = max(2, int(round(3.0 * scale)))
            ch = max(2, int(round(2.0 * scale)))
            for dy in range(-ch + 1, 1):
                for dx in range(-cw // 2, cw // 2 + 1):
                    py, px = by + dy, cx + dx
                    if 0 <= py < cv.h and 0 <= px < cv.w and abs(dy) + abs(dx) <= cw - 1:
                        tv = 3 if (dy == -ch + 1 and dx <= 0) else (2 if dy < 0 else 1)
                        cv.set_px(py, px, ramp.tone(tv), mat=MAT_DRESS, tone=tv)
    elif foot_kind == "sand":
        for x in range(x_min, x_max + 1):
            col = np.nonzero(solid[:, x])[0]
            if col.size > 0 and int(col.max()) >= y_bot - 2 and rng.random() < 0.58:
                by = int(col.max())
                tv = 2 if x < (x_min + x_max) * 0.5 else 1
                cv.set_px(by, x, SAND_DRIFT.tone(tv), mat=MAT_DRESS, tone=tv)
    elif foot_kind == "snow":
        for k in (0, 1):
            cx = x_min + int(span * (float(rng.uniform(0.08, 0.26)) if k == 0 else float(rng.uniform(0.74, 0.92))))
            col = np.nonzero(solid[:, max(0, min(cv.w - 1, cx))])[0]
            if col.size == 0 or int(col.max()) < y_bot - 3:
                continue
            by = int(col.max())
            rad = max(2, int(round(2.8 * scale)))
            for dx in range(-rad, rad + 1):
                hd = max(1, int(round((1.0 - (dx / (rad + 0.5)) ** 2) * (2.0 * scale))))
                for dy in range(-hd + 1, 1):
                    cv.set_px(by + dy, cx + dx, SNOW_CAP.tone(3 if dy == -hd + 1 else (2 if dx < 0 else 1)),
                              mat=MAT_DRESS, tone=2)
    elif foot_kind == "leaf":
        ramps = (LEAF_ORANGE, LEAF_GOLD, LEAF_CRIMSON)
        for _ in range(2 if span < 30 else 3):
            cx = int(rng.integers(x_min + 1, max(x_min + 2, x_max)))
            col = np.nonzero(solid[:, cx])[0]
            if col.size == 0 or int(col.max()) < y_bot - 2:
                continue
            by = int(col.max())
            r = ramps[int(rng.integers(0, len(ramps)))]
            cv.set_px(by, cx, r.tone(2), mat=MAT_DRESS, tone=2)
            cv.set_px(by, cx + 1, r.tone(1), mat=MAT_DRESS, tone=1)
    elif foot_kind == "dry_grass" and span >= 24:
        cx = x_min + int(span * (0.14 if rng.random() < 0.5 else 0.86))
        col = np.nonzero(solid[:, max(0, min(cv.w - 1, cx))])[0]
        if col.size > 0 and int(col.max()) >= y_bot - 2:
            by = int(col.max())
            for off, hh in ((-1, 2), (0, 3), (1, 2)):
                for i in range(hh):
                    cv.set_px(by - i, cx + off, GRASS_DRY.tone(3 if i == hh - 1 else 1), mat=MAT_DRESS, tone=2)


def apply_barnacles(cv: RockCanvas, mask: np.ndarray, rng: np.random.Generator, count: int = 8) -> None:
    ys, xs = np.nonzero(mask)
    if ys.size == 0:
        return
    y_lo = int(ys.min()) + int((int(ys.max()) - int(ys.min())) * 0.50)
    cands = np.nonzero(mask & (np.arange(cv.h)[:, None] >= y_lo))
    if cands[0].size == 0:
        return
    for _ in range(max(1, count // 2)):
        i = int(rng.integers(0, cands[0].size))
        cy, cx = int(cands[0][i]), int(cands[1][i])
        for _j in range(int(rng.integers(2, 4))):
            py, px = cy + int(rng.integers(-1, 2)), cx + int(rng.integers(-2, 3))
            if 0 <= py < cv.h and 0 <= px < cv.w and mask[py, px]:
                cv.set_px(py, px, BARNACLE.tone(3), mat=MAT_DRESS, tone=3)
                if py + 1 < cv.h and mask[py + 1, px]:
                    cv.set_px(py + 1, px, BARNACLE.tone(1), mat=MAT_DRESS, tone=1)


def apply_kelp_drapes(cv: RockCanvas, mask: np.ndarray, rng: np.random.Generator, count: int = 2) -> None:
    ys, xs = np.nonzero(mask)
    if ys.size == 0:
        return
    span = int(ys.max()) - int(ys.min())
    for _ in range(count):
        cx = int(rng.integers(int(xs.min()) + 3, max(int(xs.min()) + 4, int(xs.max()) - 3)))
        col = np.nonzero(mask[:, cx])[0]
        if col.size < 6:
            continue
        sy = int(col.min()) + int(rng.integers(int(col.size * 0.30), max(int(col.size * 0.31), int(col.size * 0.55))))
        ln = int(rng.integers(max(4, span // 5), max(5, span // 3)))
        for k in range(ln):
            py = sy + k
            if py >= cv.h or not mask[py, cx]:
                break
            tv = 3 if k == 0 else (2 if k % 2 == 0 else 1)
            cv.set_px(py, cx, KELP.tone(tv), mat=MAT_DRESS, tone=tv)
            if cx + 1 < cv.w and mask[py, cx + 1]:
                cv.set_px(py, cx + 1, KELP.tone(max(0, tv - 1)), mat=MAT_DRESS, tone=tv)
            if k % 3 == 2:
                cx = max(0, min(cv.w - 1, cx + int(rng.integers(-1, 2))))


def apply_vines(cv: RockCanvas, mask: np.ndarray, ramp: DressRamp, rng: np.random.Generator, count: int = 2) -> None:
    ys, xs = np.nonzero(mask)
    if ys.size == 0:
        return
    y0, y1 = int(ys.min()), int(ys.max())
    x0, x1 = int(xs.min()), int(xs.max())
    for _ in range(count):
        vx = int(rng.integers(x0 + 4, max(x0 + 5, x1 - 4)))
        col = np.nonzero(mask[:, vx])[0]
        if col.size < 8:
            continue
        sy = int(col.min()) + 2
        ln = int(rng.integers(max(6, (y1 - y0) // 3), max(8, int((y1 - y0) * 0.58))))
        cx = vx
        for k in range(ln):
            py = sy + k
            if py >= y1 - 2 or py >= cv.h:
                break
            if mask[py, cx]:
                cv.set_px(py, cx, ramp.tone(2 if k % 3 else 1), mat=MAT_DRESS, tone=1)
                if k % 4 == 1:
                    side = 1 if ((k // 4) % 2 == 0) else -1
                    lx = cx + side
                    if 0 <= lx < cv.w:
                        cv.set_px(py, lx, ramp.tone(3), mat=MAT_DRESS, tone=3)
                        if py + 1 < cv.h:
                            cv.set_px(py + 1, lx, ramp.tone(1), mat=MAT_DRESS, tone=1)
            if k % 4 == 3:
                cx = max(x0 + 1, min(x1 - 1, cx + int(rng.integers(-1, 2))))


def apply_tidepool(cv: RockCanvas, mask: np.ndarray, cx: float, cy: float,
                   rx: float, ry: float, rng: np.random.Generator) -> None:
    yy, xx = np.mgrid[0:cv.h, 0:cv.w].astype(np.float32)
    wn = (value_noise(cv.h, cv.w, 3.0, rng) - 0.5) * 0.22
    d = ((xx - cx) / max(1.8, rx)) ** 2 + ((yy - cy) / max(1.4, ry)) ** 2 + wn
    pool = mask & (d <= 0.90)
    rim = mask & (d > 0.90) & (d <= 1.24)
    for py, px in zip(*np.nonzero(rim)):
        old = (int(cv.rgba[py, px, 0]), int(cv.rgba[py, px, 1]), int(cv.rgba[py, px, 2]))
        c = mix(old, (26, 36, 48), 0.48)
        cv.rgba[py, px, 0] = c[0]
        cv.rgba[py, px, 1] = c[1]
        cv.rgba[py, px, 2] = c[2]
    for py, px in zip(*np.nonzero(pool)):
        dd = float(d[py, px])
        tv = 0 if (py < cy and dd < 0.78) else (1 if dd < 0.55 else 2)
        cv.set_px(py, px, WATER_POOL.tone(tv), mat=MAT_GEM, tone=tv)
    gx, gy = int(round(cx - rx * 0.28)), int(round(cy - ry * 0.14))
    if 0 <= gy < cv.h and 0 <= gx + 1 < cv.w and pool[gy, gx]:
        cv.set_px(gy, gx, WATER_POOL.tone(3), mat=MAT_GEM, tone=3)
        if pool[gy, gx + 1]:
            cv.set_px(gy, gx + 1, WATER_POOL.tone(3), mat=MAT_GEM, tone=3)


# ---------------------------------------------------------------------------
# Translucent Hexagonal Crystal Spear Builder
# ---------------------------------------------------------------------------
def draw_crystal_spear(
    cv: RockCanvas, bx: float, by: float, length: float, radius: float,
    angle: float, ramp: GemRamp, *, tip_ratio: float = 0.28,
) -> np.ndarray:
    ca, sa = math.cos(angle), math.sin(angle)
    dx_u, dy_u = sa, -ca
    px_u, py_u = ca, sa
    pts = [
        (bx - px_u * radius, by - py_u * radius),
        (bx + px_u * radius, by + py_u * radius),
        (bx + dx_u * length, by + dy_u * length),
        (bx + dx_u * length * (1.0 - tip_ratio) - px_u * radius, by + dy_u * length * (1.0 - tip_ratio) - py_u * radius),
        (bx + dx_u * length * (1.0 - tip_ratio) + px_u * radius, by + dy_u * length * (1.0 - tip_ratio) + py_u * radius),
    ]
    x0 = max(0, int(math.floor(min(p[0] for p in pts))) - 1)
    x1 = min(cv.w, int(math.ceil(max(p[0] for p in pts))) + 2)
    y0 = max(0, int(math.floor(min(p[1] for p in pts))) - 1)
    y1 = min(cv.h, int(math.ceil(max(p[1] for p in pts))) + 2)
    out = np.zeros((cv.h, cv.w), dtype=bool)
    body_len = length * (1.0 - tip_ratio)
    ridge = -0.18
    for y in range(y0, y1):
        for x in range(x0, x1):
            rx, ry = x - bx, y - by
            s = rx * dx_u + ry * dy_u
            u = rx * px_u + ry * py_u
            if s < -0.5 or s > length:
                continue
            cur_r = radius * (0.90 + 0.14 * (s / max(1.0, body_len))) if s <= body_len else radius * 1.04 * (1.0 - (s - body_len) / max(1.0, length - body_len))
            if abs(u) > cur_r or cur_r < 0.35:
                continue
            un = u / max(0.35, cur_r)
            sn = s / max(1.0, length)
            if s > body_len:
                tv = (5 if un > ridge - 0.35 else 4) if un < ridge else (3 if un < 0.45 else 2)
            else:
                if un < -0.58:
                    tv = 4 if sn > 0.28 else 3
                elif un < ridge:
                    tv = 3 if sn > 0.20 else 2
                elif un < 0.38:
                    tv = 2 if sn > 0.15 else 1
                else:
                    tv = 1 if sn > 0.30 else 0
                if abs(un - ridge) < 0.18 and sn > 0.38:
                    tv = 4
                if sn < 0.14:
                    tv = max(0, tv - 1)
            rgb = ramp.outline if (abs(u) >= cur_r - 0.95 and tv <= 1 and un > 0.5) else ramp.tone(tv)
            cv.set_px(y, x, rgb, mat=MAT_GEM, tone=tv)
            out[y, x] = True
    tx = int(round(bx + dx_u * (length * 0.78) + px_u * (radius * ridge)))
    ty = int(round(by + dy_u * (length * 0.78) + py_u * (radius * ridge)))
    if 0 <= ty < cv.h and 0 <= tx < cv.w and out[ty, tx]:
        cv.set_px(ty, tx, ramp.tone(5), mat=MAT_GEM, tone=5)
        if 0 <= ty + 1 < cv.h and out[ty + 1, tx]:
            cv.set_px(ty + 1, tx, ramp.tone(4), mat=MAT_GEM, tone=4)
    return out


# ---------------------------------------------------------------------------
# Embedded Metallic Ore Pockets & Veins
# ---------------------------------------------------------------------------
def embed_ore_veins(cv: RockCanvas, mask: np.ndarray, ore_ramp: GemRamp,
                    rng: np.random.Generator, *, pockets: int = 3, patina: bool = False) -> None:
    ys, xs = np.nonzero(mask)
    if ys.size == 0:
        return
    y0, y1 = int(ys.min()), int(ys.max())
    x0, x1 = int(xs.min()), int(xs.max())
    er = erode4(mask)
    # Place bold angular ore pockets connected by jagged glowing metallic seams!
    slots = [
        (0.28, 0.34), (0.62, 0.44), (0.44, 0.68), (0.72, 0.68),
    ]
    centers: list[tuple[int, int]] = []
    for p in range(min(pockets, len(slots))):
        su, sv = slots[p]
        px = int(x0 + (x1 - x0) * (su + float(rng.uniform(-0.06, 0.06))))
        py = int(y0 + (y1 - y0) * (sv + float(rng.uniform(-0.06, 0.06))))
        if not (0 <= py < cv.h and 0 <= px < cv.w and er[py, px]):
            continue
        centers.append((px, py))
    # First carve recessed jagged connecting veins between adjacent ore pockets
    for i in range(len(centers) - 1):
        ax, ay = centers[i]
        bx_, by_ = centers[i + 1]
        steps = max(8, int(math.hypot(bx_ - ax, by_ - ay)))
        for s in range(steps + 1):
            t = s / float(steps)
            vx = int(round(ax + (bx_ - ax) * t + math.sin(t * math.pi * 2.5) * 2.2))
            vy = int(round(ay + (by_ - ay) * t + math.cos(t * math.pi * 2.0) * 1.4))
            if 0 <= vy < cv.h and 0 <= vx < cv.w and er[vy, vx]:
                cv.set_px(vy, vx, ore_ramp.tone(3 if s % 2 == 0 else 2), mat=MAT_GEM, tone=3)
                if vy + 1 < cv.h and er[vy + 1, vx] and cv.mat[vy + 1, vx] != MAT_GEM:
                    cv.set_px(vy + 1, vx, ore_ramp.outline, mat=MAT_STONE, tone=0)
    # Then stamp bold angular ore crystals inside each pocket
    for px, py in centers:
        rx = float(rng.uniform(4.2, 6.6))
        ry = float(rng.uniform(3.2, 5.2))
        ang = float(rng.uniform(-0.7, 0.7))
        ca, sa = math.cos(ang), math.sin(ang)
        pocket = np.zeros((cv.h, cv.w), dtype=bool)
        for dy in range(-int(ry) - 2, int(ry) + 3):
            for dx in range(-int(rx) - 2, int(rx) + 3):
                yy, xx = py + dy, px + dx
                if not (0 <= yy < cv.h and 0 <= xx < cv.w and er[yy, xx]):
                    continue
                lu = (dx * ca + dy * sa) / rx
                lv = (-dx * sa + dy * ca) / ry
                if abs(lu) * 0.80 + abs(lv) * 0.88 + 0.16 * max(abs(lu), abs(lv)) <= 1.06:
                    pocket[yy, xx] = True
        if int(pocket.sum()) < 6:
            continue
        sock = dilate4(pocket) & ~pocket & mask
        for sy, sx in zip(*np.nonzero(sock)):
            cv.set_px(sy, sx, ore_ramp.outline, mat=MAT_STONE, tone=0)
        if patina:
            halo = dilate4(sock) & ~sock & ~pocket & er
            for hy, hx in zip(*np.nonzero(halo)):
                if rng.random() < 0.50:
                    cv.set_px(hy, hx, PATINA.tone(2 if rng.random() < 0.55 else 1), mat=MAT_DRESS, tone=1)
        for oy, ox in zip(*np.nonzero(pocket)):
            lval = -((ox - px) / max(1.0, rx)) * 0.55 - ((oy - py) / max(1.0, ry)) * 0.65 + 0.18
            tv = 4 if lval > 0.30 else (3 if lval > 0.02 else (2 if lval > -0.26 else 1))
            cv.set_px(oy, ox, ore_ramp.tone(tv), mat=MAT_GEM, tone=tv)
        gx, gy = px - max(1, int(rx * 0.28)), py - max(1, int(ry * 0.22))
        if 0 <= gy < cv.h and 0 <= gx < cv.w and pocket[gy, gx]:
            cv.set_px(gy, gx, ore_ramp.tone(5), mat=MAT_GEM, tone=5)
            if gx + 1 < cv.w and pocket[gy, gx + 1]:
                cv.set_px(gy, gx + 1, ore_ramp.tone(4), mat=MAT_GEM, tone=4)


# ---------------------------------------------------------------------------
# Crisp Angular Hexagonal Basalt Columns Colonnade
# ---------------------------------------------------------------------------
def build_basalt_columns(
    cv: RockCanvas, cx: float, by: float, bw: float, bh: float, rng: np.random.Generator,
) -> np.ndarray:
    cols = [
        (-0.24, 0.84, 17), (0.00, 0.98, 19), (0.22, 0.80, 16),
        (-0.39, 0.58, 15), (-0.12, 0.68, 16), (0.12, 0.62, 16), (0.37, 0.52, 15),
        (-0.28, 0.36, 15), (-0.01, 0.42, 16), (0.25, 0.34, 14),
        (-0.42, 0.24, 12), (0.41, 0.22, 12),
    ]
    full = np.zeros((cv.h, cv.w), dtype=bool)
    for df, hf, cw in cols:
        ccx = int(round(cx + df * bw + float(rng.uniform(-1.0, 1.0))))
        ch = max(14, int(round(hf * bh * float(rng.uniform(0.94, 1.04)))))
        cby = int(round(by - (0.0 if hf < 0.48 else (4.0 if hf < 0.78 else 9.0))))
        yt = cby - ch
        hw = cw // 2
        cap_h = max(6, int(round(cw * 0.44)))
        cmask = np.zeros((cv.h, cv.w), dtype=bool)
        # Crisp flat-top 6-sided angular hexagon cap + 3 sharp vertical prism walls!
        cap_pts = [
            (ccx - hw, yt + cap_h * 0.50),
            (ccx - hw * 0.52, yt),
            (ccx + hw * 0.52, yt),
            (ccx + hw, yt + cap_h * 0.50),
            (ccx + hw * 0.52, yt + cap_h),
            (ccx - hw * 0.52, yt + cap_h),
        ]
        cap_m = poly_mask(cv.h, cv.w, cap_pts)
        for y in range(max(0, yt + int(cap_h * 0.5)), min(cv.h, cby + 1)):
            for x in range(max(0, ccx - hw), min(cv.w, ccx + hw + 1)):
                cmask[y, x] = True
                dx = x - ccx
                if dx < -hw * 0.30:
                    tv = 4 if (y < cby - 10) else 3
                elif dx <= hw * 0.32:
                    tv = 2 if (y < cby - 8) else 1
                else:
                    tv = 1 if (y < cby - 8) else 0
                cv.set_px(y, x, BASALT.tone(tv), mat=MAT_STONE, tone=tv)
        # Crisp bright flat sunlit hexagonal top cap!
        for py, px in zip(*np.nonzero(cap_m)):
            cmask[py, px] = True
            is_tl = (px < ccx - hw * 0.20) or (py == yt)
            is_bot = (py >= yt + cap_h - 1) and (px > ccx - hw * 0.2)
            tv = 5 if is_tl else (3 if is_bot else 4)
            cv.set_px(py, px, BASALT.tone(tv), mat=MAT_STONE, tone=tv)
            cv.nz[py, px] = 1.0
        # Dark interstitial shadow line separating front column from rear columns
        if full.any():
            sep = dilate4(cmask) & ~cmask & full
            for sy, sx in zip(*np.nonzero(sep)):
                cv.set_px(sy, sx, BASALT.outline, mat=MAT_STONE, tone=0)
        full |= cmask
    apply_cushion_cap(cv, full & (cv.nz > 0.5), MOSS_TAIGA, rng, coverage=0.28)
    return full


# ---------------------------------------------------------------------------
# Finalization: tight 1px warm-umber outline + soft grounded contact shadow
# ---------------------------------------------------------------------------
def finalize_r3(
    cv: RockCanvas, *, bo: int, outline_rgb: RGB,
    shadow_rgb: RGB = SHADOW_RGB, shadow_span: float = 0.50,
) -> tuple[Image.Image, dict]:
    solid = keep_large_components(cv.solid, min_px=3)
    if not solid.any():
        raise ValueError("empty R3 RockCanvas")
    rgba = cv.rgba.copy()
    # Zero any pruned stray pixels before outlining
    rgba[~solid] = 0
    ring = dilate4(solid) & ~solid
    rgba[ring, 0] = outline_rgb[0]
    rgba[ring, 1] = outline_rgb[1]
    rgba[ring, 2] = outline_rgb[2]
    rgba[ring, 3] = 255
    allm = solid | ring

    ys, xs = np.nonzero(allm)
    y0, y1 = int(ys.min()), int(ys.max()) + 1
    x0, x1 = int(xs.min()), int(xs.max()) + 1
    art = rgba[y0:y1, x0:x1].copy()
    solid_c = solid[y0:y1, x0:x1]
    h_art, w_art = art.shape[:2]

    low_rows = solid_c[max(0, h_art - 4):h_art]
    cxs = np.nonzero(low_rows)[1]
    if cxs.size == 0:
        cxs = np.nonzero(solid_c[h_art - 1])[0]
    fx0, fx1 = float(cxs.min()), float(cxs.max()) + 1.0
    fcx = (fx0 + fx1) * 0.5
    fspan = max(4.0, fx1 - fx0)
    bo = max(2, int(bo))

    W = w_art
    H = h_art + bo
    out = np.zeros((H, W, 4), dtype=np.uint8)
    out[0:h_art, 0:w_art] = art

    rx = min(fspan * shadow_span + 1.1, W * 0.5 - 0.25)
    ys_s = np.arange(h_art, H, dtype=float) + 0.5
    xs_s = np.arange(W, dtype=float) + 0.5
    U = (xs_s[None, :] - fcx) / max(rx, 1.0)
    V = (ys_s[:, None] - (h_art - 0.15)) / (bo + 0.55)
    D = U * U + (V * 0.88) ** 2
    alpha = np.zeros_like(D)
    alpha[D <= 0.36] = 122
    alpha[(D > 0.36) & (D <= 0.68)] = 78
    alpha[(D > 0.68) & (D <= 1.0)] = 42
    band = out[h_art:H]
    free = band[..., 3] == 0
    a = np.round(alpha).astype(np.uint8) * free
    sm = (a > 0) & free
    band[..., 0] = np.where(sm, shadow_rgb[0], band[..., 0])
    band[..., 1] = np.where(sm, shadow_rgb[1], band[..., 1])
    band[..., 2] = np.where(sm, shadow_rgb[2], band[..., 2])
    band[..., 3] = np.where(sm, a, band[..., 3])

    img = Image.fromarray(out, "RGBA")
    return img, {"w": W, "h": H, "base_offset_y": bo, "art_w": w_art, "art_h": h_art,
                 "shadow_rows": bo, "content_px": int(solid.sum())}
