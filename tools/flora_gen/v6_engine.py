"""V5 pixel-art flora engine — hand-pixeled 16-bit look, built from a few honest primitives.

Design lessons applied (from studying classic 16-bit RPG flora craft, never copying pixels):
  * ONE warm-umber ink outline around the finished sprite silhouette only. Interior overlaps are
    separated by occlusion seams (the tone behind a front mass is stepped one ramp tone darker),
    NOT by outlining every ball / branch / root.
  * A leaf mass ("lump") is a union of 3–6 plump round leaf-clumps with crisp cusps, flat-shaded
    by a single top-left light field + low-frequency wobble so tone boundaries wander at leaf-clump
    scale (no 1px confetti, no per-pixel noise).
  * Short ramps: 5 flat tones per material. Highlight caps are painted as brighter sub-lumps that
    sit ON the mass; their occlusion seam does the drawing.
  * Trunks are tapered, curved, flared and segmented: a continuous tube with band shading in the
    lateral coordinate, clean bark plates, long cracks and a lit ridge.
  * Every sprite gets a soft contact shadow (RGB 12,18,28) and is cropped so its lowest art row
    is the base line.

Alpha contract: art is strictly 0/255; only soft-shadow pixels are translucent, and they are
always exactly SHADOW_RGB.
"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass
from typing import Iterable, Sequence

import numpy as np
from PIL import Image

from palettes_v5 import BARK, DARKER, FOLIAGE, INK, SHADOW_ALPHAS, SHADOW_RGB, BarkRamp, FoliageRamp, RGB

TAU = math.tau


# ---------------------------------------------------------------------------
# small raster helpers
# ---------------------------------------------------------------------------
def shift_mask(m: np.ndarray, dx: int, dy: int) -> np.ndarray:
    """Shift a boolean mask by (dx, dy), filling with False."""
    out = np.zeros_like(m)
    h, w = m.shape
    ys0, ys1 = max(0, -dy), min(h, h - dy)
    xs0, xs1 = max(0, -dx), min(w, w - dx)
    if ys0 < ys1 and xs0 < xs1:
        out[ys0 + dy : ys1 + dy, xs0 + dx : xs1 + dx] = m[ys0:ys1, xs0:xs1]
    return out


def dilate4(m: np.ndarray) -> np.ndarray:
    return shift_mask(m, 1, 0) | shift_mask(m, -1, 0) | shift_mask(m, 0, 1) | shift_mask(m, 0, -1) | m


def dilate8(m: np.ndarray) -> np.ndarray:
    return (
        dilate4(m)
        | shift_mask(m, 1, 1)
        | shift_mask(m, -1, 1)
        | shift_mask(m, 1, -1)
        | shift_mask(m, -1, -1)
    )


def _pack(rgb: RGB) -> int:
    return (int(rgb[0]) << 16) | (int(rgb[1]) << 8) | int(rgb[2])


_DARKER_PACK: dict[int, int] = {_pack(k): _pack(v) for k, v in DARKER.items()}


def is_inside(px: float, py: float, w: int, h: int) -> bool:
    return 0 <= px < w and 0 <= py < h


# ---------------------------------------------------------------------------
# Tube centreline sampling (Catmull-Rom on x, y and radius)
# ---------------------------------------------------------------------------
def catmull(
    pts: Sequence[tuple[float, float, float]],
    steps: int = 8,
) -> list[tuple[float, float, float]]:
    """Sample a Catmull-Rom spline through (x, y, r) control points."""
    if len(pts) < 2:
        return list(pts)
    if len(pts) == 2:
        out = []
        for i in range(steps + 1):
            t = i / steps
            out.append(
                (
                    pts[0][0] + (pts[1][0] - pts[0][0]) * t,
                    pts[0][1] + (pts[1][1] - pts[0][1]) * t,
                    pts[0][2] + (pts[1][2] - pts[0][2]) * t,
                )
            )
        return out
    out = []
    n = len(pts)
    for i in range(n - 1):
        p0 = pts[max(0, i - 1)]
        p1 = pts[i]
        p2 = pts[i + 1]
        p3 = pts[min(n - 1, i + 2)]
        cnt = steps if i < n - 2 else steps + 1
        for s in range(cnt):
            t = s / steps
            t2, t3 = t * t, t * t * t

            def cm(a: float, b: float, c: float, d: float) -> float:
                return 0.5 * (
                    2 * b + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3
                )

            out.append(
                (
                    cm(p0[0], p1[0], p2[0], p3[0]),
                    cm(p0[1], p1[1], p2[1], p3[1]),
                    max(0.42, cm(p0[2], p1[2], p2[2], p3[2])),
                )
            )
    return out


@dataclass
class TubeMesh:
    mask: np.ndarray
    u: np.ndarray       # lateral coordinate normalised to -1..1 (positive = shaded side)
    s: np.ndarray       # 0..1 arc length along the tube
    r: np.ndarray       # local radius
    xs: np.ndarray
    ys: np.ndarray
    length: float       # arc length in pixels


def tube_mesh(X: np.ndarray, Y: np.ndarray, pts: Sequence[tuple[float, float, float]], steps: int = 10) -> TubeMesh:
    h, w = X.shape
    samples = catmull(pts, steps)
    n = len(samples)
    # dense resample in arc length so the union has no gaps
    dense: list[tuple[float, float, float]] = []
    for i in range(n - 1):
        x0, y0, r0 = samples[i]
        x1, y1, r1 = samples[i + 1]
        seg = math.hypot(x1 - x0, y1 - y0)
        k = max(1, int(math.ceil(seg / 0.6)))
        for j in range(k):
            t = j / k
            dense.append((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, r0 + (r1 - r0) * t))
    dense.append(samples[-1])

    mask = np.zeros((h, w), bool)
    for (cx, cy, r) in dense:
        x0 = max(0, int(math.floor(cx - r - 1)))
        x1 = min(w, int(math.ceil(cx + r + 2)))
        y0 = max(0, int(math.floor(cy - r - 1)))
        y1 = min(h, int(math.ceil(cy + r + 2)))
        if x0 >= x1 or y0 >= y1:
            continue
        sub = ((X[y0:y1, x0:x1] - cx) ** 2 + (Y[y0:y1, x0:x1] - cy) ** 2) <= (r * r + 0.25)
        mask[y0:y1, x0:x1] |= sub

    ys, xs = np.nonzero(mask)
    if len(xs) == 0:
        z = np.zeros((h, w), np.float32)
        return TubeMesh(mask, z, z.copy(), z.copy(), xs, ys, 1.0)

    # nearest sample (in pixel space, using the smooth Catmull samples) for u / s
    P = np.stack([xs.astype(np.float32), ys.astype(np.float32)], axis=1)
    S = np.array([[p[0], p[1]] for p in samples], dtype=np.float32)
    R = np.array([p[2] for p in samples], dtype=np.float32)
    arc = np.zeros(len(samples), np.float32)
    for i in range(1, len(samples)):
        arc[i] = arc[i - 1] + float(np.hypot(S[i, 0] - S[i - 1, 0], S[i, 1] - S[i - 1, 1]))
    total_len = float(arc[-1]) if len(arc) else 1.0
    total_len = max(total_len, 1.0)
    best_d = np.full(len(xs), 1e9, np.float32)
    best_i = np.zeros(len(xs), np.int32)
    for i in range(len(samples)):
        d = (P[:, 0] - S[i, 0]) ** 2 + (P[:, 1] - S[i, 1]) ** 2
        better = d < best_d
        best_d[better] = d[better]
        best_i[better] = i
    tangent = np.zeros((len(xs), 2), np.float32)
    along = np.zeros(len(xs), np.float32)
    for i in range(len(samples)):
        sel = best_i == i
        if not sel.any():
            continue
        a = samples[max(0, i - 1)]
        b = samples[min(len(samples) - 1, i + 1)]
        tx, ty = b[0] - a[0], b[1] - a[1]
        tl = math.hypot(tx, ty) or 1.0
        tx, ty = tx / tl, ty / tl
        tangent[sel, 0] = tx
        tangent[sel, 1] = ty
        along[sel] = (P[sel, 0] - S[i, 0]) * tx + (P[sel, 1] - S[i, 1]) * ty
    nx, ny = -tangent[:, 1], tangent[:, 0]
    # orient the normal so +u is the shadow side (right / down)
    flip = (nx * 0.3 + ny * 1.0) < 0
    nx = np.where(flip, -nx, nx)
    ny = np.where(flip, -ny, ny)
    lat = (P[:, 0] - S[best_i, 0]) * nx + (P[:, 1] - S[best_i, 1]) * ny
    rr = R[best_i]
    uu = np.clip(lat / np.maximum(rr, 0.5), -1.15, 1.15)
    ss = np.clip((arc[best_i] + along) / total_len, -0.02, 1.02)
    u = np.zeros((h, w), np.float32)
    s = np.zeros((h, w), np.float32)
    r = np.zeros((h, w), np.float32)
    u[ys, xs] = uu
    s[ys, xs] = ss
    r[ys, xs] = rr
    return TubeMesh(mask, u, s, r, xs, ys, total_len)


# ---------------------------------------------------------------------------
# Canvas
# ---------------------------------------------------------------------------
class Canvas:
    """RGBA sprite canvas with opaque-art mask and deferred ink outline + soft shadow."""

    def __init__(self, w: int, h: int, seed: int = 0, *, margin: int = 8, bottom: int = 8, top_extra: int = 6, rng: random.Random | None = None):
        # w,h = design art box; art may spill into the margins if a species needs it
        self.w = w
        self.h = h
        self.margin = margin
        self.W = w + 2 * margin
        self.H = h + margin + bottom + top_extra
        self.cx = margin + w / 2.0
        self.base_y = margin + top_extra + h - 1  # row of the lowest art pixel
        self.rng = rng if rng is not None else random.Random(seed)
        self.rgb = np.zeros((self.H, self.W, 3), np.uint8)
        self.op = np.zeros((self.H, self.W), bool)
        self.Y, self.X = np.mgrid[0 : self.H, 0 : self.W].astype(np.float32)
        # default shadow parameters (species can refine)
        self.shadow_rx_ratio = 0.40
        self.shadow_ry = 3.0
        self.shadow_strength = 1.0
        self.shadow_cx: float | None = None

    # -- primitive writes ---------------------------------------------------
    def write(self, mask: np.ndarray, color: RGB) -> None:
        if not mask.any():
            return
        self.rgb[mask] = color
        self.op |= mask

    def write_colors(self, mask: np.ndarray, colors: np.ndarray) -> None:
        """colors: (H,W,3) uint8."""
        if not mask.any():
            return
        self.rgb[mask] = colors[mask]
        self.op |= mask

    def darken(self, mask: np.ndarray, steps: int = 1) -> None:
        """Step the colours of masked op pixels down their own ramp (occlusion seams)."""
        m = mask & self.op
        if not m.any():
            return
        ys, xs = np.nonzero(m)
        cols = self.rgb[ys, xs].astype(np.int32)
        packed = (cols[:, 0] << 16) | (cols[:, 1] << 8) | cols[:, 2]
        out = packed.copy()
        for _ in range(steps):
            mapped = np.array([_DARKER_PACK.get(int(v), int(v)) for v in out], dtype=np.int32)
            out = mapped
        self.rgb[ys, xs, 0] = (out >> 16) & 255
        self.rgb[ys, xs, 1] = (out >> 8) & 255
        self.rgb[ys, xs, 2] = out & 255

    def occlude(self, mask: np.ndarray, depth: int = 2, steps: int = 1, dx: int = 0) -> None:
        """Before painting `mask`, cast a crisp occlusion seam onto existing art just below it."""
        cover = mask.copy()
        for k in range(1, depth + 1):
            below = shift_mask(mask, dx, k) & ~cover
            self.darken(below & self.op, steps)
            cover |= below

    def darken_inside(self, mask: np.ndarray, region: np.ndarray, steps: int = 1) -> None:
        self.darken(mask & region, steps)

    # -- leaf cloud: a bough built from plump leaf clumps ---------------------
    def cloud_mask(
        self,
        cx: float,
        cy: float,
        rx: float,
        ry: float,
        *,
        rng: random.Random | None = None,
        style: str = "round",
        bubbles: int | None = None,
        tips: int = 0,
        rot: float = 0.0,
        rings: Sequence[tuple[float, float, float, float]] | None = None,
        flat_bottom: float | None = None,
        flat_top: float | None = None,
    ) -> tuple[np.ndarray, list[tuple[float, float, float, float]]]:
        """Union of plump round leaf clumps. Returns (mask, bubble list).

        Each bubble = (cx, cy, horizontal radius, vertical radius). The cusps between
        overlapping bubbles form the unmistakable scalloped leaf-clump silhouette.
        """
        rng = rng or self.rng
        X, Y = self.X, self.Y
        m = np.zeros((self.H, self.W), bool)
        blobs: list[tuple[float, float, float, float]] = []

        def disk(px: float, py: float, ax: float, ay: float) -> np.ndarray:
            dx = X - px
            dy = Y - py
            lx = dx * math.cos(rot) + dy * math.sin(rot)
            ly = -dx * math.sin(rot) + dy * math.cos(rot)
            return (lx / max(ax, 0.6)) ** 2 + (ly / max(ay, 0.6)) ** 2 <= 1.0

        def add(px: float, py: float, ax: float, ay: float) -> None:
            nonlocal m
            m |= disk(px, py, ax, ay)
            blobs.append((px, py, ax, ay))

        if rings is not None:
            for bx, by, ax, ay in rings:
                add(cx + bx, cy + by, ax, ay)
            if flat_bottom is not None:
                m &= Y <= flat_bottom
            if flat_top is not None:
                m &= Y >= flat_top
            return m, blobs

        if style == "round":
            k = bubbles if bubbles is not None else rng.randint(5, 7)
            add(cx, cy, rx * 0.66, ry * 0.64)
            a0 = rng.uniform(0, TAU)
            for i in range(k):
                ang = a0 + i * TAU / k + rng.uniform(-0.26, 0.26)
                ax = rx * rng.uniform(0.30, 0.40)
                ay = ry * rng.uniform(0.30, 0.40)
                dx = math.cos(ang) * max(0.0, rx - ax * 0.90)
                dy = math.sin(ang) * max(0.0, ry - ay * 0.90)
                add(cx + dx, cy + dy, ax, ay)
        elif style == "wide":
            k = bubbles if bubbles is not None else rng.randint(5, 7)
            add(cx, cy, rx * 0.72, ry * 0.58)
            for i in range(k):
                f = (i / max(1, k - 1)) * 2 - 1 if k > 1 else 0.0
                ax = rx * rng.uniform(0.20, 0.28)
                ay = ry * rng.uniform(0.42, 0.58)
                dx = f * rx * 0.72 + rng.uniform(-rx * 0.05, rx * 0.05)
                dy = (abs(f) ** 1.6) * ry * 0.20 - ry * 0.04 + rng.uniform(-ry * 0.10, ry * 0.10)
                add(cx + dx, cy + dy, ax, ay)
            # top bumps
            for _ in range(2):
                ax = rx * rng.uniform(0.20, 0.28)
                ay = ry * rng.uniform(0.36, 0.46)
                add(cx + rng.uniform(-0.45, 0.45) * rx, cy - ry * rng.uniform(0.26, 0.40), ax, ay)
        elif style == "pad":
            # flat-bottomed needle cloud: a row of top bumps over a wide flat belly
            k = bubbles if bubbles is not None else rng.randint(4, 6)
            add(cx, cy + ry * 0.10, rx * 0.80, ry * 0.52)
            for i in range(k):
                f = (i / max(1, k - 1)) * 2 - 1 if k > 1 else 0.0
                ax = rx * rng.uniform(0.17, 0.24)
                ay = ry * rng.uniform(0.44, 0.58)
                dx = f * rx * 0.68 + rng.uniform(-0.03, 0.03) * rx
                dy = -ry * 0.22 + (abs(f) ** 1.5) * ry * 0.26 + rng.uniform(-0.06, 0.06) * ry
                add(cx + dx, cy + dy, ax, ay)
            # 1-2 higher tufts near the centre
            for _ in range(rng.randint(1, 2)):
                add(cx + rng.uniform(-0.22, 0.22) * rx, cy - ry * rng.uniform(0.38, 0.50), rx * rng.uniform(0.20, 0.28), ry * rng.uniform(0.36, 0.46))
        elif style == "droop":
            # conifer bough: high middle tuft, drooping arms at both tips
            k = bubbles if bubbles is not None else rng.randint(5, 7)
            for i in range(k):
                f = (i / max(1, k - 1)) * 2 - 1 if k > 1 else 0.0
                ax = rx * rng.uniform(0.13, 0.19)
                ay = ry * (0.36 + abs(f) * 0.26)
                dx = f * rx * 0.78
                dy = (f * f) * ry * 0.42 - ry * 0.16 + rng.uniform(-0.05, 0.05) * ry
                add(cx + dx, cy + dy, ax, ay)
            add(cx, cy - ry * 0.22, rx * 0.38, ry * 0.58)
            add(cx + rng.uniform(-0.2, 0.2) * rx, cy - ry * 0.50, rx * 0.26, ry * 0.42)
        elif style == "clump":
            k = bubbles if bubbles is not None else 3
            a0 = rng.uniform(0, TAU)
            for i in range(k):
                ang = a0 + i * TAU / k + rng.uniform(-0.35, 0.35)
                ax = rx * rng.uniform(0.56, 0.72)
                ay = ry * rng.uniform(0.56, 0.72)
                dx = math.cos(ang) * max(0.0, rx - ax * 0.82) * 0.75
                dy = math.sin(ang) * max(0.0, ry - ay * 0.82) * 0.75
                add(cx + dx, cy + dy, ax, ay)
        elif style == "tall":
            # vertical flame/oval cloud (cypress, poplar, birch tops)
            k = bubbles if bubbles is not None else rng.randint(5, 7)
            add(cx, cy, rx * 0.62, ry * 0.66)
            a0 = rng.uniform(0, TAU)
            for i in range(k):
                ang = a0 + i * TAU / k + rng.uniform(-0.25, 0.25)
                ax = rx * rng.uniform(0.26, 0.38)
                ay = ry * rng.uniform(0.22, 0.32)
                dx = math.cos(ang) * max(0.0, rx - ax * 0.9) * 0.85
                dy = math.sin(ang) * max(0.0, ry - ay * 0.9) * 0.94
                add(cx + dx, cy + dy, ax, ay)
        else:
            raise ValueError(style)

        # leafy tips: tiny protruding leaf points (place on the lit rim by default)
        for _ in range(tips):
            ang = rng.uniform(-math.pi * 1.12, 0.20)
            px = cx + math.cos(ang) * rx * 0.94
            py = cy + math.sin(ang) * ry * 0.94
            tr = rng.uniform(1.5, 2.4)
            add(px, py, tr, tr)
        if flat_bottom is not None:
            m &= Y <= flat_bottom
        if flat_top is not None:
            m &= Y >= flat_top
        return m, blobs

    @staticmethod
    def _dir_depth(mask: np.ndarray, dx: int, dy: int, maxd: int) -> np.ndarray:
        """Steps from each masked pixel toward (dx,dy) before leaving the mask."""
        D = np.full(mask.shape, -1, np.int16)
        cur = mask.copy()
        D[cur] = 0
        for k in range(1, maxd + 1):
            cur = cur & shift_mask(mask, -dx * k, -dy * k)
            # keep only pixels whose whole path stayed inside
            cur = cur & (D >= k - 1)
            if not cur.any():
                break
            D[cur] = k
        D[~mask] = -1
        return D

    def paint_cloud(
        self,
        cx: float,
        cy: float,
        rx: float,
        ry: float,
        ramp: FoliageRamp,
        *,
        body: int = 2,
        style: str = "round",
        rng: random.Random | None = None,
        bubbles: int | None = None,
        tips: int = 0,
        rot: float = 0.0,
        rings: Sequence[tuple[float, float, float, float]] | None = None,
        flat_bottom: float | None = None,
        flat_top: float | None = None,
        occl: int = 2,
        occl_steps: int = 1,
        ink_seam: bool = False,
        hi_scale: float = 0.36,
        sh_scale: float = 0.28,
        wobble: float = 1.0,
        arcs: int = 3,
        cold_side: bool = True,
        teeth: float = 1.0,
        _blobs_only: bool = False,
    ):
        """One cohesive bough/leaf mass: cloud of clumps shaded in rim-distance bands.

        The light band hugs the actual clump scallops, so highlights break into leaf
        clusters like hand pixel art instead of smooth sphere gradients.
        body: base tone index for the mass interior (2 = mid, 3 = light, 1 = shadow).
        """
        rng = rng or self.rng
        mask, blobs = self.cloud_mask(cx, cy, rx, ry, rng=rng, style=style, bubbles=bubbles, tips=tips, rot=rot, rings=rings, flat_bottom=flat_bottom, flat_top=flat_top)
        if not mask.any():
            return mask
        if occl > 0:
            # crisp ink-tinted seam first (1px), then a softer tone step
            if ink_seam:
                seam1 = shift_mask(mask, 0, 1) & ~mask & self.op
                self.write(seam1, ramp.deep)
                self.darken(shift_mask(mask, 0, 1) & ~mask & self.op, 1)
            self.occlude(mask, depth=occl, steps=occl_steps)
        maxd = int(max(rx, ry) * 1.45) + 3
        D_lit = self._dir_depth(mask, -1, -1, maxd)
        D_dark = self._dir_depth(mask, 1, 1, maxd)
        Y, X = self.Y, self.X
        s = min(rx, ry)
        ph1, ph2 = rng.uniform(0, TAU), rng.uniform(0, TAU)
        wl = 0.8 if s < 9 else (0.55 if s < 18 else 0.40)
        w = wobble * (
            1.25 * np.sin((X * 0.64 - Y * 0.77) * wl * 1.45 + ph1)
            + 0.85 * np.sin((X * 0.86 + Y * 0.42) * wl * 2.05 + ph2)
        )
        # V6 hero detail: bands stay leaf-cluster sized (capped) even on big boughs, so a
        # large canopy reads as many small lit leaf clusters instead of one giant light blob.
        A = max(1.2, min(hi_scale * 2.0 * s * 0.5, 4.2))   # inner highlight depth
        B = max(2.6, min(hi_scale * 1.9 * s, 8.6))         # outer light band depth
        C = max(1.6, min(sh_scale * 1.7 * s, 6.6))         # shade band depth
        # leaf-tip zig-zag: the tone boundaries break into sharp 2-4px leaf scallops
        teeth_w = 0.0
        if teeth > 0.0 and s >= 4.2:
            ph3, ph4 = rng.uniform(0, TAU), rng.uniform(0, TAU)
            kt = 1.95 if s < 10 else (1.55 if s < 20 else 1.28)
            teeth_w = teeth * (0.95 if s < 10 else 1.15) * (
                np.sin((X * 0.96 + Y * 1.16) * kt + ph3) * np.sin((X * 1.22 - Y * 0.74) * kt * 0.90 + ph4)
                + 0.35 * np.sin((X * 0.55 - Y * 1.25) * kt * 0.70 + ph3)
            )
        dl = D_lit.astype(np.float32) + w + teeth_w
        dd = D_dark.astype(np.float32) + 0.8 * w - 0.85 * teeth_w
        tone = np.full(mask.shape, body, np.int16)
        tone = np.where(dl <= B, body + 1, tone)
        tone = np.where(dl <= A, body + 2, tone)
        tone = np.where(dd <= C, body - 1, tone)
        tone = np.where(dd <= 1.0, body - 2, tone)
        tone = np.clip(tone, 0, 4)
        tones = np.array(ramp.tones, dtype=np.uint8)
        self.write_colors(mask, tones[tone])

        # ---- sub-clump seams: little dark arcs on the shaded lip of leaf clumps ----
        if arcs > 0 and s >= 5:
            bubbles_sorted = sorted(blobs, key=lambda bl: bl[2] * bl[3], reverse=True)
            tries = 0
            placed = 0
            while placed < arcs and tries < arcs * 4 and bubbles_sorted:
                tries += 1
                bx, by, ax, ay = rng.choice(bubbles_sorted[1:] if len(bubbles_sorted) > 1 else bubbles_sorted)
                if ax * ay < 9:
                    continue
                a0 = rng.uniform(0.15, 0.55)
                a1 = a0 + rng.uniform(0.65, 1.25)
                ang = np.arctan2(Y - by, X - bx)
                rel = (ang - a0) % TAU
                arc = mask & (rel <= (a1 - a0)) & (D_dark >= 1)
                # radius band just inside the bubble rim
                rad = ((X - bx) / ax) ** 2 + ((Y - by) / ay) ** 2
                arc &= (rad >= 0.52) & (rad <= 1.0)
                # not on the bright lit rim
                arc &= ~(dl <= A)
                if arc.sum() < 2:
                    continue
                self.darken(arc, 1)
                placed += 1
        # ---- a couple of bright leaf-tip flecks on the lit flank --------------------
        if s >= 7:
            nf = 1 + int(s / 16)
            cand = mask & (dl > A) & (dl <= B + 2.5)
            ys, xs = np.nonzero(cand)
            if len(xs) > 2:
                pick = rng.sample(range(len(xs)), min(nf, len(xs)))
                for pi in pick:
                    x, y = int(xs[pi]), int(ys[pi])
                    for ox, oy in ((0, 0), (1, 0), (0, -1)):
                        qx, qy = x + ox, y + oy
                        if 0 <= qx < self.W and 0 <= qy < self.H and mask[qy, qx]:
                            t = int(tone[qy, qx])
                            self.rgb[qy, qx] = ramp.tones[min(4, t + 1)]
        return mask if _blobs_only else mask

    # ------------------------------------------------------------------
    # Tubes: trunks, limbs, roots, stems, fronds' spines
    # ------------------------------------------------------------------
    def paint_tube(
        self,
        pts: Sequence[tuple[float, float, float]],
        ramp: BarkRamp | FoliageRamp,
        *,
        steps: int = 10,
        bands: Sequence[float] | None = None,
        occl: int = 0,
        occl_steps: int = 1,
        bark: bool = True,
        plates: int = 0,
        cracks: int = 0,
        ridge: bool = True,
        rng: random.Random | None = None,
        ring_period: float | None = None,
        lenticels: int = 0,
        tone_cap: int = 4,
        tone_floor: int = 0,
        must_connect_from: int | None = None,
        s_range: tuple[float, float] = (0.0, 1.0),
        return_mesh: bool = False,
    ):
        """Paint a shaded tapered tube. bands = lateral threshold list (default 5-band cel)."""
        rng = rng or self.rng
        mesh = tube_mesh(self.X, self.Y, pts, steps=steps)
        mask = mesh.mask
        if not mask.any():
            return None if not return_mesh else mesh
        if occl > 0:
            self.occlude(mask, depth=occl, steps=occl_steps)
        u = mesh.u
        thr = list(bands) if bands is not None else [-0.66, -0.20, 0.30, 0.74]
        tone = np.digitize(u, thr) + 1  # 1..5 -> clamp 0..4
        tone = np.clip(tone - 1, 0, 4)  # 0..4
        tone = np.clip(tone + tone_floor, 0, min(4, tone_cap))
        tones = np.array(ramp.tones, dtype=np.uint8)
        self.write_colors(mask, tones[tone])
        # store the per-pixel tone index on the canvas for later mark placement
        self._last_tube = mesh
        self._last_tone = tone
        if bark or plates or cracks:
            self._tube_marks(mesh, tone, ramp, rng, plates=plates, cracks=cracks, ridge=ridge, ring_period=ring_period, lenticels=lenticels)
        if return_mesh:
            return mesh
        return None

    def _tube_marks(
        self,
        mesh: TubeMesh,
        tone: np.ndarray,
        ramp: BarkRamp | FoliageRamp,
        rng: random.Random,
        *,
        plates: int,
        cracks: int,
        ridge: bool,
        ring_period: float | None,
        lenticels: int,
    ) -> None:
        """Crisp bark / stem marks placed in (s, u) tube coordinates.

        s = 0..1 arc length, u = -1 (lit flank) .. +1 (shaded flank). One pixel in s is
        ``1 / length``; one pixel laterally is roughly ``2*r`` wide in u at radius r.
        """
        h, w = mesh.mask.shape
        xs, ys = mesh.xs, mesh.ys
        if len(xs) == 0:
            return
        L = max(1.0, mesh.length)
        # V6 hero: hero trees have longer, taller trunks — keep bark plate/lenticel density
        # constant per pixel of bark instead of thinning the pattern out.
        mlen = max(1.0, L / 55.0)
        plates = int(round(plates * mlen)) if plates > 0 else 0
        cracks = int(round(cracks * (mlen ** 0.7))) if cracks > 0 else 0
        lenticels = int(round(lenticels * mlen)) if lenticels > 0 else 0
        u = mesh.u[ys, xs]
        s = mesh.s[ys, xs]
        r = mesh.r[ys, xs]
        px_per_s = L
        tones = np.array(ramp.tones, dtype=np.uint8)

        def paint(sel: np.ndarray, step: int) -> None:
            qx = xs[sel]
            qy = ys[sel]
            t = np.clip(tone[qy, qx] + step, 0, 4)
            self.rgb[qy, qx] = tones[t]

        # --- ring bands (palms / segmented stems) --------------------------
        if ring_period and ring_period > 0:
            phase = rng.uniform(0, ring_period)
            rel = (s * L - phase) / ring_period
            ring = rel - np.floor(rel) < (0.9 / ring_period) * 1.0
            ring &= (r >= 1.7)
            paint(ring, -1)
            # lit lip directly above the dark ring (slightly sunlit side)
            rel_up = (s * L - phase + 1.2) / ring_period
            lip = (rel_up - np.floor(rel_up) < (0.75 / ring_period)) & (r >= 1.7) & (u < 0.15) & ~ring
            paint(lip, +1)

        # --- long continuous cracks (flow down the trunk) -----------------
        if cracks > 0:
            for ci in range(cracks):
                u0 = rng.uniform(-0.42, 0.28)
                s0 = rng.uniform(0.03, 0.28)
                s1 = rng.uniform(0.55, 0.96)
                ph = rng.uniform(0, TAU)
                ph2 = rng.uniform(0, TAU)
                sel = (s >= s0) & (s <= s1) & (r > 2.0)
                target = u0 + 0.09 * np.sin(s * 11.0 + ph) + 0.04 * np.sin(s * 29.0 + ph2)
                half = 0.07 if True else 0.1
                crack = sel & (np.abs(u - target) < half) & (r > 2.4)
                paint(crack, -2)
                lip = sel & (u - target > half) & (u - target < half + 0.12) & (r > 3.2)
                # ridge highlight only where the base tone is not already the shadow flank
                lip &= tone[ys, xs] <= 2
                paint(lip, +1)

        # --- bark plates: short lateral dashes (tree "eyebrows") ----------
        if plates > 0:
            for _ in range(plates):
                ss0 = rng.uniform(0.04, 0.95)
                uu0 = rng.uniform(-0.55, 0.74)
                half_u = rng.uniform(0.10, 0.26)
                thick = rng.uniform(0.9, 1.4) / px_per_s
                sel = (np.abs(s - ss0) <= thick) & (np.abs(u - uu0) <= half_u) & (r >= 2.2)
                if not sel.any():
                    continue
                base_t = tone[ys[sel], xs[sel]]
                if (base_t >= 4).all():
                    continue
                paint(sel, -1)
                lip_sel = (np.abs(s - ss0 - 1.1 / px_per_s) <= 0.9 / px_per_s) & (np.abs(u - uu0 - 0.07) <= half_u * 0.8) & (r >= 2.2)
                lip_sel &= tone[ys, xs] <= 2
                paint(lip_sel, +1)

        # --- lit ridge: broken bright strip on the sunlit flank -----------
        if ridge and L > 12:
            band = (np.abs(u + 0.50) < 0.085) & (r > 2.0)
            run = 0.10
            slot = np.floor(s / run).astype(np.int32)
            on = ((slot * 5 + 2) % 3) != 0
            paint(band & on & (tone[ys, xs] <= 3), +1)

        # --- birch lenticels: distinct dark horizontal dashes -------------
        if lenticels > 0:
            for _ in range(lenticels):
                ss0 = rng.uniform(0.04, 0.92)
                uu0 = rng.uniform(-0.6, 0.5)
                half_u = rng.uniform(0.14, 0.34)
                thick = 0.55 / px_per_s
                sel = (np.abs(s - ss0) <= thick) & (np.abs(u - uu0) <= half_u) & (r >= 1.6)
                if not sel.any():
                    continue
                self.rgb[ys[sel], xs[sel]] = ramp.deep
                lip = (np.abs(s - ss0 - 1.3 / px_per_s) <= thick) & (np.abs(u - uu0) <= half_u) & (r >= 1.6)
                self.rgb[ys[lip], xs[lip]] = ramp.hi

    def carve_notches(self, count: int, rng: random.Random | None = None, *, depth: int = 2, ymax: int | None = None) -> None:
        """Bite small leaf-shaped notches out of the silhouette (before the ink outline).

        Only removes pixels that are on the outer rim and whose removal cannot orphan art,
        so silhouettes lose their "bubble" smoothness and gain crisp leafy steps.
        """
        rng = rng or self.rng
        for _ in range(count * 3):
            if count <= 0:
                break
            op = self.op
            b = op & ~(shift_mask(op, 1, 0) & shift_mask(op, -1, 0) & shift_mask(op, 0, 1) & shift_mask(op, 0, -1))
            ys, xs = np.nonzero(b)
            if len(xs) == 0:
                break
            i = rng.randrange(len(xs))
            x, y = int(xs[i]), int(ys[i])
            if y > (self.base_y - 3 if ymax is None else ymax):
                continue
            if not op[y, x]:
                continue
            # inward direction = neighbour that is opaque (the boundary pixel touches air on the other side)
            nbrs = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            rng.shuffle(nbrs)
            for dx, dy in nbrs:
                nx, ny = x + dx, y + dy
                if 0 <= nx < self.W and 0 <= ny < self.H and op[ny, nx]:
                    # tangential = perpendicular
                    tx, ty = -dy, dx
                    # V-shaped bite: 3 px mouth (centre + both sides), then 1-2 px tip
                    bite = [(x, y), (x + tx, y + ty)]
                    if rng.random() < 0.75:
                        bite.append((x - tx, y - ty))
                    tip = (x + dx, y + dy)
                    if depth >= 2 and rng.random() < 0.6:
                        bite.append(tip)
                        if rng.random() < 0.5:
                            bite.append((tip[0] + dx, tip[1] + dy))
                    ok = True
                    for bx, by in bite:
                        if not (0 <= bx < self.W and 0 <= by < self.H and self.op[by, bx]):
                            ok = False
                            break
                    if not ok:
                        continue
                    # avoid breaking tiny isolated art (keep 2+ opaque 4-neighbours around each bite pixel)
                    safe = True
                    for bx, by in bite:
                        cnt = 0
                        for ex, ey in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                            qx, qy = bx + ex, by + ey
                            if 0 <= qx < self.W and 0 <= qy < self.H and self.op[qy, qx] and (qx, qy) not in bite:
                                cnt += 1
                        if cnt == 0:
                            safe = False
                            break
                    if not safe:
                        continue
                    for bx, by in bite:
                        self.op[by, bx] = False
                        self.rgb[by, bx] = (0, 0, 0)
                    count -= 1
                    break
            if count <= 0:
                break

    # ------------------------------------------------------------------
    # finish: ink outline, soft shadow, crop
    # ------------------------------------------------------------------
    def finish(self, *, ink: RGB = INK, outline: bool = True, outline_ymax: int | None = None,
               drop_specks: bool = False) -> tuple[Image.Image, dict]:
        rgb = self.rgb.copy()
        op = self.op.copy()
        H, W = self.H, self.W
        # the base line is the lowest art row: clip anything drawn below it (roots, trunk, grass)
        op[self.base_y + 1 :, :] = False
        if drop_specks:
            # V6 finer leaf/nib detail is small enough that a tuft perched on a bubble-cluster rim
            # can end up 1 px clear of the canopy. Drop those tiny detached fragments above the
            # ground line (ground tufts/pebbles stay; large detached canopy pads such as a baobab's
            # crown stay too, since their area is far above the speck limit).
            seen = np.zeros((H, W), bool)
            comps: list[list[tuple[int, int]]] = []
            ys0, xs0 = np.nonzero(op)
            for y0, x0 in zip(ys0, xs0):
                if seen[y0, x0]:
                    continue
                stack = [(int(y0), int(x0))]
                seen[y0, x0] = True
                pts: list[tuple[int, int]] = []
                while stack:
                    cy, cx = stack.pop()
                    pts.append((cy, cx))
                    for dy in (-1, 0, 1):
                        for dx in (-1, 0, 1):
                            if dy == 0 and dx == 0:
                                continue
                            qy, qx = cy + dy, cx + dx
                            if 0 <= qy < H and 0 <= qx < W and op[qy, qx] and not seen[qy, qx]:
                                seen[qy, qx] = True
                                stack.append((qy, qx))
                comps.append(pts)
            if len(comps) > 1:
                comps.sort(key=len, reverse=True)
                for pts in comps[1:]:
                    if len(pts) <= 260 and max(p_[0] for p_ in pts) <= self.base_y - 8:
                        for py, px in pts:
                            op[py, px] = False
                            rgb[py, px] = (0, 0, 0)
        ymax = self.base_y if outline_ymax is None else outline_ymax
        if outline:
            # silhouette ink outline (4-neighbour), never below the base line
            ring = np.zeros((H, W), bool)
            ring[1:, :] |= op[:-1, :]
            ring[:-1, :] |= op[1:, :]
            ring[:, 1:] |= op[:, :-1]
            ring[:, :-1] |= op[:, 1:]
            ys, xs = np.mgrid[0:H, 0:W]
            ring &= ~op & (ys <= ymax)
            rgb[ring] = ink
            op |= ring

        # --- soft contact shadow ------------------------------------------
        ay, ax = np.nonzero(op)
        if len(ax) == 0:
            im = Image.new("RGBA", (24, 24), (0, 0, 0, 0))
            return im, {"width": 24, "height": 24, "base_offset_y": 2, "colors": 0}
        art_left, art_right = int(ax.min()), int(ax.max())
        art_top = int(ay.min())
        base = self.base_y
        # base x: centre of art in the lowest 3 rows
        low = op[max(0, base - 2) : base + 1, :]
        _, lx = np.nonzero(low)
        bcx = float(lx.mean()) if len(lx) else (art_left + art_right) * 0.5
        shadow = np.zeros((H, W), np.uint8)
        srx = max(5.0, (art_right - art_left + 1) * self.shadow_rx_ratio)
        sry = self.shadow_ry
        if self.shadow_cx is not None:
            bcx = self.shadow_cx
        scy = base + 1.0
        yy, xx = np.mgrid[0:H, 0:W]
        d2 = ((xx - bcx) / srx) ** 2 + ((yy - scy) / sry) ** 2
        al = SHADOW_ALPHAS
        shadow = np.where(d2 <= 0.34, al[0], np.where(d2 <= 0.68, al[1], np.where(d2 <= 1.0, al[2], 0))).astype(np.uint8)
        if self.shadow_strength != 1.0:
            shadow = np.clip((shadow.astype(np.float32) * self.shadow_strength), 1, 255).astype(np.uint8)
        shadow[op] = 0

        # crop = bbox of art + shadow
        sy, sx = np.nonzero(shadow > 0)
        if len(sx):
            left = min(art_left, int(sx.min()))
            right = max(art_right, int(sx.max()))
            bottom = max(int(ay.max()), int(sy.max()))
        else:
            left, right, bottom = art_left, art_right, int(ay.max())
        top = max(0, art_top - 1)
        # keep one transparent border row/col for clean packing
        left = max(0, left - 1)
        right = min(W - 1, right + 1)
        top = max(0, top - 1)
        bottom = min(H - 1, bottom + 1)

        ch = bottom - top + 1
        cw = right - left + 1
        out = np.zeros((ch, cw, 4), np.uint8)
        sub_op = op[top : bottom + 1, left : right + 1]
        out[sub_op, :3] = rgb[top : bottom + 1, left : right + 1][sub_op]
        out[sub_op, 3] = 255
        sub_sh = shadow[top : bottom + 1, left : right + 1] > 0
        only_sh = sub_sh & ~sub_op
        out[only_sh, 0] = SHADOW_RGB[0]
        out[only_sh, 1] = SHADOW_RGB[1]
        out[only_sh, 2] = SHADOW_RGB[2]
        out[only_sh, 3] = shadow[top : bottom + 1, left : right + 1][only_sh]
        im = Image.fromarray(out, "RGBA")
        base_offset = bottom - base
        # contact row in the cropped image must be non-empty
        contact_row = ch - base_offset - 1
        colors = len(np.unique(out[sub_op, :3].reshape(-1, 3), axis=0)) if sub_op.any() else 0
        return im, {
            "width": cw,
            "height": ch,
            "base_offset_y": int(base_offset),
            "colors": int(colors),
            "contact_ok": bool(sub_op[contact_row].any()) if 0 <= contact_row < ch else False,
        }


# ---------------------------------------------------------------------------
# tiny helpers used by species modules
# ---------------------------------------------------------------------------
def jitter(rng: random.Random, v: float, amt: float) -> float:
    return v + rng.uniform(-amt, amt)


def polar(cx: float, cy: float, ang: float, dx: float, dy: float) -> tuple[float, float]:
    return cx + math.cos(ang) * dx, cy + math.sin(ang) * dy
