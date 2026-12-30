"""R2 rock pixel-art engine -- hand-cut faceted boulders rendered as 16-bit pixel art.

The engine deliberately follows the "big flat planar faces" rule:
  * every rock is a lumpy prism-like mass (irregular base polygon, tilted top
    ring + peak, flat clamped base) projected in a 3/4 top-down camera; solid
    kinds ``cube`` / ``dodeca`` / ``icosa`` / ``hull`` / ``prismN`` / ``pyrN``
    all build such R2 masses,
  * each face is filled with ONE flat ramp tone chosen from its world-space
    normal against a top-left-front light (deep / shadow / mid / hi / bevel),
  * plane borders get a 1px *dark* crease (never a white wireframe), a few
    flat highlight patches sit on the sun-facing planes, and pockmarks,
    chipped corners and hairline cracks add hand-cut texture,
  * caps (moss / snow / lichen / leaves), cracks, strata, grass, vines, ore,
    crystals and arches are separate deterministic pixel passes,
  * a hue-matched dark outline wraps the finished silhouette (heavier along
    the bottom / right), and a soft contact shadow (RGB 12,18,28,
    0<alpha<255) is added in the last ``base_offset_y`` rows.

The legacy convex-solids renderer is kept for crystals (``crystalN`` kinds),
whose bright bevel ridges are the intended gem look.

Pure Python + numpy + Pillow; no external art, no antialiasing, no gradients.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Iterable, Optional, Sequence

import numpy as np
from PIL import Image

from palettes_r1 import Cap, Ramp, RGB, darken, lighten, mix

# ---------------------------------------------------------------------------
# camera + light (3/4 top-down, sun from upper-left-front)
# ---------------------------------------------------------------------------
ELEV = math.radians(34.0)
CE, SE = math.cos(ELEV), math.sin(ELEV)
VIEW = np.array([0.0, -CE, SE])          # unit vector from world to camera
_l = np.array([-0.66, -0.34, 0.67])
LIGHT = _l / np.linalg.norm(_l)
T_HI, T_MID, T_SHADOW = 0.63, 0.30, 0.0
# R2 rock light: higher sun so top faces are the brightest planes, side planes
# step down through two shades, and the far side falls into deep shadow.
_l2 = np.array([-0.52, -0.40, 0.75])
LIGHT_R2 = _l2 / np.linalg.norm(_l2)
T_R2_HI, T_R2_LIT, T_R2_MID, T_R2_SHADOW = 0.70, 0.50, 0.25, 0.02
SHADOW_RGB: RGB = (12, 18, 28)

_PHI = (1.0 + 5.0 ** 0.5) / 2.0


# ---------------------------------------------------------------------------
# geometry helpers
# ---------------------------------------------------------------------------
def convex_hull_faces(points: np.ndarray, eps: float = 1e-6) -> list[list[int]]:
    """Brute-force convex hull faces (for <= 24 points).  Coplanar cycles merged."""
    n = len(points)
    planes: dict[tuple, list[int]] = {}
    for i in range(n):
        for j in range(i + 1, n):
            for k in range(j + 1, n):
                p0, p1, p2 = points[i], points[j], points[k]
                nrm = np.cross(p1 - p0, p2 - p0)
                ln = float(np.linalg.norm(nrm))
                if ln < 1e-9:
                    continue
                nrm = nrm / ln
                d = float(nrm @ p0)
                dist = points @ nrm - d
                if dist.max() <= eps:
                    pass
                elif dist.min() >= -eps:
                    nrm, d, dist = -nrm, -d, -dist
                else:
                    continue
                key = tuple(np.round(nrm, 4)) + (round(d, 4),)
                if key in planes:
                    continue
                on = [idx for idx in range(n) if abs(dist[idx]) <= 3e-5]
                if len(on) < 3:
                    continue
                pts = points[on]
                c = pts.mean(axis=0)
                u = pts[0] - c
                un = float(np.linalg.norm(u))
                if un < 1e-9:
                    continue
                u = u / un
                w = np.cross(nrm, u)
                rel = pts - c
                ang = np.arctan2(rel @ w, rel @ u)
                planes[key] = [on[t] for t in np.argsort(ang)]
    return list(planes.values())


def _normalize(pts: np.ndarray) -> np.ndarray:
    rms = float(np.sqrt((pts ** 2).sum(axis=1).mean()))
    return pts / max(rms, 1e-9)


def _dodeca_points() -> np.ndarray:
    p = []
    for sx in (-1, 1):
        for sy in (-1, 1):
            for sz in (-1, 1):
                p.append((sx, sy, sz))
    for s1 in (-1, 1):
        for s2 in (-1, 1):
            p.append((0.0, s1 / _PHI, s2 * _PHI))
            p.append((s1 / _PHI, s2 * _PHI, 0.0))
            p.append((s1 * _PHI, 0.0, s2 / _PHI))
    return _normalize(np.array(p, dtype=float))


def _icosa_points() -> np.ndarray:
    p = []
    for s1 in (-1, 1):
        for s2 in (-1, 1):
            p.append((0.0, s1, s2 * _PHI))
            p.append((s1, s2 * _PHI, 0.0))
            p.append((s1 * _PHI, 0.0, s2))
    return _normalize(np.array(p, dtype=float))


_CUBE_PTS = _normalize(np.array(
    [(x, y, z) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)], dtype=float
))
_CUBE_FACES = [
    [0, 1, 3, 2], [4, 5, 7, 6],   # bottom / top
    [0, 1, 5, 4], [2, 3, 7, 6],   # front / back
    [0, 2, 6, 4], [1, 3, 7, 5],   # left / right
]
_DODECA_PTS = _dodeca_points()
_DODECA_FACES = convex_hull_faces(_DODECA_PTS)
_ICOSA_PTS = _icosa_points()
_ICOSA_FACES = convex_hull_faces(_ICOSA_PTS)


@dataclass
class Solid:
    pts: np.ndarray            # (N,3) world space
    faces: list[list[int]]
    style: str = "legacy"      # "legacy" (bevel crystals) or "r2" (hand-cut rock)


def tone_r2(n: np.ndarray, bias: int = 0) -> int:
    """R2 plane tone from a world-space outward normal (5 flat shades)."""
    t = float(n @ LIGHT_R2)
    if t >= T_R2_HI:
        base = 4
    elif t >= T_R2_LIT:
        base = 3
    elif t >= T_R2_MID:
        base = 2
    elif t >= T_R2_SHADOW:
        base = 1
    else:
        base = 0
    return max(0, min(4, base + bias))


def _make_rock_solid(
    rng: np.random.Generator,
    kind: str,
    *,
    aspect: tuple[float, float, float] = (1.0, 1.0, 1.0),
    jitter: float = 0.10,
    top_scale: Optional[float] = None,
    top_shift: tuple[float, float] = (0.0, 0.0),
    yaw: Optional[float] = None,
    lean: float = 0.0,
    tilt: float = 0.0,
    rng_side: float = 0.0,
    r1: float = 1.0,
) -> Solid:
    """Lumpy, flat-bottomed rock mass: irregular base ring, inward top ring with a
    tilted / peaking crown, and a fan of top planes.

    This is the R2 replacement for random convex hulls (which read as gems):
    vertical-ish side walls give big readable planes (lit / front / shadow), the
    uneven crown gives a peak-and-shoulder silhouette, and the clamped base rests
    on the ground.
    """
    ax, ay, az = float(aspect[0]), float(aspect[1]), float(aspect[2])
    # ---- shape family defaults (n base vertices, height, top ring size) ----
    column = False
    if kind == "cube":
        if az >= 1.25:
            n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 4, 5, 1.02, 1.16, 0.76, 0.86
        elif az <= 0.75:
            n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 5, 7, 0.98, 1.12, 0.76, 0.88
        else:
            n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 4, 6, 1.0, 1.14, 0.74, 0.86
    elif kind == "dodeca":
        n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 6, 7, 1.12, 1.34, 0.62, 0.78
    elif kind == "icosa":
        n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 5, 6, 1.24, 1.48, 0.50, 0.66
    elif kind.startswith("prism"):
        nn = max(4, min(7, int(kind[5:]) if len(kind) > 5 else 5))
        if top_scale is not None and top_scale >= 0.9 and nn >= 6:
            column = True
        n_lo = n_hi = nn
        h_lo, h_hi, ts_lo, ts_hi = 1.16, 1.40, 0.60, 0.76
    elif kind.startswith("pyr"):
        nn = max(4, min(7, int(kind[3:]) if len(kind) > 3 else 5))
        n_lo = n_hi = nn
        h_lo, h_hi, ts_lo, ts_hi = 1.34, 1.62, 0.26, 0.40
    elif kind == "slab":
        n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 6, 8, 0.80, 0.94, 0.82, 0.92
    elif kind == "spire":
        n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 4, 6, 1.35, 1.65, 0.34, 0.52
    else:  # "hull" and anything unknown falls back to a broad boulder
        n_lo, n_hi, h_lo, h_hi, ts_lo, ts_hi = 6, 8, 1.12, 1.40, 0.56, 0.74
    n = int(rng.integers(n_lo, n_hi + 1))
    step = math.tau / n
    off = float(rng.uniform(0.0, step))
    angs = [off + i * step + float(rng.uniform(-0.24, 0.24)) * step for i in range(n)]
    rb = [float(rng.uniform(0.90 if kind == "slab" else 0.84, 1.0)) for _ in range(n)]
    base_h = float(rng.uniform(h_lo, h_hi))
    hz = base_h * az
    ts = float(top_scale) if top_scale is not None else float(rng.uniform(ts_lo, ts_hi))
    ts *= (0.92 + 0.08 * float(r1))
    ts *= float(rng.uniform(0.97, 1.03))
    # the high point of the crown: usually the sun-side (left / front) half so the
    # lit plane is the tall peak and the shadow side shoulders down
    if rng.random() < 0.68:
        peak = math.pi + float(rng.uniform(-0.75, 0.75))
    else:
        peak = float(rng.uniform(0.0, math.tau))
    peak_amp = 0.06 if column else (0.10 if kind == "slab" else 0.22)
    if column:
        ts = min(ts, 0.97)
    base: list[tuple[float, float, float]] = []
    top: list[tuple[float, float, float]] = []
    for i, a in enumerate(angs):
        r = rb[i]
        base.append((r * math.cos(a) * ax, r * math.sin(a) * ay, 0.0))
        bump = 0.5 + 0.5 * math.cos(a - peak)
        z = hz * (1.0 - peak_amp + peak_amp * bump) + float(rng.uniform(-1.0, 1.0)) * jitter * 0.22 * hz
        rr = r * ts * float(rng.uniform(0.94, 1.06))
        x = rr * math.cos(a) * ax + top_shift[0] * ax
        y = rr * math.sin(a) * ay + top_shift[1] * ay
        top.append((x, y, max(z, hz * 0.35)))
    cx = float(np.mean([p[0] for p in top])) + (0.06 if column else 0.10) * ax * math.cos(peak)
    cy = float(np.mean([p[1] for p in top])) + (0.04 if column else 0.09) * ay * math.sin(peak)
    cz = float(np.mean([p[2] for p in top])) + (hz * 0.02 if column else hz * 0.10)
    pts = base + top + [(cx, cy, cz)]
    cb = 2 * n
    faces: list[list[int]] = []
    for i in range(n):
        j = (i + 1) % n
        faces.append([i, j, n + j, n + i])
        faces.append([n + i, n + j, cb])
    faces.append(list(range(n - 1, -1, -1)))
    P = np.array(pts, dtype=float)
    if rng_side:
        P[:, 0] += P[:, 2] * rng.uniform(-rng_side, rng_side, size=len(P))
        P[:, 1] += P[:, 2] * rng.uniform(-rng_side, rng_side, size=len(P))
    if yaw is None:
        yaw = float(rng.uniform(-0.55, 0.55))
    R = _rot_z(yaw)
    if tilt:
        R = _rot_x(tilt) @ R
    if lean:
        R = _rot_y(lean) @ R
    P = P @ R.T
    return Solid(pts=P, faces=faces, style="r2")


def _prism(n: int, *, offset: float = 0.0, z0: float = -1.0, z1: float = 1.0,
           r0: float = 1.0, r1: float = 1.0, apex: bool = False) -> tuple[np.ndarray, list[list[int]]]:
    ang = [offset + math.tau * i / n for i in range(n)]
    bot = [(r0 * math.cos(a), r0 * math.sin(a), z0) for a in ang]
    top = [(r1 * math.cos(a), r1 * math.sin(a), z1) for a in ang]
    pts = bot + top
    faces: list[list[int]] = []
    if apex:
        pts.append((0.0, 0.0, z1 + 0.75))
        ap = 2 * n
        for i in range(n):
            faces.append([i, (i + 1) % n, n + (i + 1) % n, n + i])
            faces.append([n + i, n + (i + 1) % n, ap])
        faces.append(list(range(n - 1, -1, -1)))
    else:
        for i in range(n):
            faces.append([i, (i + 1) % n, n + (i + 1) % n, n + i])
        faces.append(list(range(n - 1, -1, -1)))
        faces.append(list(range(n, 2 * n)))
    return np.array(pts, dtype=float), faces


def _pyramid(n: int, *, offset: float = 0.0) -> tuple[np.ndarray, list[list[int]]]:
    ang = [offset + math.tau * i / n for i in range(n)]
    pts = [(math.cos(a), math.sin(a), -1.0) for a in ang] + [(0.0, 0.0, 1.0)]
    faces = [[i, (i + 1) % n, n] for i in range(n)] + [list(range(n - 1, -1, -1))]
    return np.array(pts, dtype=float), faces


def _dipyramid(n: int, *, offset: float = 0.0) -> tuple[np.ndarray, list[list[int]]]:
    ang = [offset + math.tau * i / n for i in range(n)]
    pts = [(math.cos(a), math.sin(a), 0.0) for a in ang] + [(0.0, 0.0, 1.0), (0.0, 0.0, -1.0)]
    faces = []
    for i in range(n):
        faces.append([i, (i + 1) % n, n])
        faces.append([(i + 1) % n, i, n + 1])
    return np.array(pts, dtype=float), faces


def _hull_cloud(rng: np.random.Generator, n: int = 11) -> tuple[np.ndarray, list[list[int]]]:
    i = np.arange(n) + 0.5
    phi = np.arccos(1.0 - 2.0 * i / n)
    theta = math.pi * (1.0 + 5.0 ** 0.5) * i
    pts = np.stack([np.cos(theta) * np.sin(phi), np.sin(theta) * np.sin(phi), np.cos(phi)], axis=1)
    rad = rng.uniform(0.86, 1.14, size=(n, 1))
    pts = pts * rad + rng.uniform(-0.08, 0.08, size=(n, 3))
    return pts, convex_hull_faces(pts)


def _rot_x(a: float) -> np.ndarray:
    c, s = math.cos(a), math.sin(a)
    return np.array([[1, 0, 0], [0, c, -s], [0, s, c]])


def _rot_y(a: float) -> np.ndarray:
    c, s = math.cos(a), math.sin(a)
    return np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])


def _rot_z(a: float) -> np.ndarray:
    c, s = math.cos(a), math.sin(a)
    return np.array([[c, -s, 0], [s, c, 0], [0, 0, 1]])


def make_solid(
    rng: np.random.Generator,
    kind: str = "dodeca",
    *,
    aspect: tuple[float, float, float] = (1.0, 1.0, 1.0),
    jitter: float = 0.10,
    top_scale: Optional[float] = None,
    top_shift: tuple[float, float] = (0.0, 0.0),
    yaw: Optional[float] = None,
    lean: float = 0.0,
    tilt: float = 0.0,
    rng_side: float = 0.0,
    r1: float = 1.0,
) -> Solid:
    """Build a faceted convex-ish solid from a base topology + procedural jitter."""
    # R2 rock kinds (everything except faceted gem crystals) build lumpy
    # flat-bottomed masses instead of convex hulls.
    if not kind.startswith("crystal") and (
        kind in ("cube", "dodeca", "icosa", "hull", "slab", "spire")
        or kind.startswith("prism")
        or kind.startswith("pyr")
    ):
        return _make_rock_solid(
            rng, kind, aspect=aspect, jitter=jitter, top_scale=top_scale,
            top_shift=top_shift, yaw=yaw, lean=lean, tilt=tilt, rng_side=rng_side, r1=r1,
        )
    if kind == "cube":
        pts, faces = _CUBE_PTS.copy() * 1.0, [list(f) for f in _CUBE_FACES]
    elif kind == "dodeca":
        pts, faces = _DODECA_PTS.copy(), [list(f) for f in _DODECA_FACES]
        pts = pts * 0.82
    elif kind == "icosa":
        pts, faces = _ICOSA_PTS.copy(), [list(f) for f in _ICOSA_FACES]
        pts = pts * 0.78
    elif kind.startswith("prism"):
        n = int(kind[5:])
        off = float(rng.uniform(0.0, math.tau / n))
        pts, faces = _prism(n, offset=off, r1=r1)
        pts = _normalize(pts)
    elif kind.startswith("pyr"):
        n = int(kind[3:])
        off = float(rng.uniform(0.0, math.tau / n))
        pts, faces = _pyramid(n, offset=off)
        pts = _normalize(pts)
    elif kind.startswith("dipyramid"):
        n = int(kind[9:])
        off = float(rng.uniform(0.0, math.tau / n))
        pts, faces = _dipyramid(n, offset=off)
        pts = _normalize(pts)
    elif kind.startswith("crystal"):
        n = int(kind[7:]) if len(kind) > 7 else 6
        off = float(rng.uniform(0.0, math.tau / n))
        pts, faces = _prism(n, offset=off, z1=0.55, r1=0.86, apex=True)
        pts = _normalize(pts)
    elif kind == "hull":
        pts, faces = _hull_cloud(rng, n=11)
    else:
        raise ValueError(f"unknown solid kind: {kind}")

    pts = pts.astype(float).copy()
    # radial jitter
    if jitter > 0:
        if kind in ("dodeca", "icosa", "hull"):
            rad = 1.0 + rng.uniform(-jitter, jitter, size=(len(pts), 1))
            pts = pts * rad
        else:
            pts = pts + rng.uniform(-jitter, jitter, size=pts.shape)
    # optional side sway so silhouettes vary per-vertex (x/y lean with z)
    if rng_side:
        pts[:, 0] += pts[:, 2] * rng.uniform(-rng_side, rng_side, size=len(pts))
        pts[:, 1] += pts[:, 2] * rng.uniform(-rng_side, rng_side, size=len(pts))
    # taper the top ring/vertices
    if top_scale is not None:
        top = pts[:, 2] > 0.02
        pts[top, 0] *= top_scale
        pts[top, 1] *= top_scale
    if top_shift != (0.0, 0.0):
        top = pts[:, 2] > 0.02
        pts[top, 0] += top_shift[0]
        pts[top, 1] += top_shift[1]
    # anisotropic body scale
    pts = pts * np.array(aspect, dtype=float)
    # orientation
    if kind == "hull":
        faces = convex_hull_faces(pts)
    if yaw is None:
        yaw = float(rng.uniform(-0.55, 0.55))
    R = _rot_z(yaw)
    if tilt:
        R = _rot_x(tilt) @ R
    if lean:
        R = _rot_y(lean) @ R
    pts = pts @ R.T
    return Solid(pts=pts, faces=faces)


def project(P: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Orthographic 3/4 projection -> screen coords (y down) and depth (larger = closer)."""
    sx = P[:, 0]
    sy = -(P[:, 2] * CE + P[:, 1] * SE)
    depth = -P[:, 1] * CE + P[:, 2] * SE
    return np.stack([sx, sy], axis=1), depth


def _newell(v: np.ndarray) -> np.ndarray:
    n = np.zeros(3)
    m = len(v)
    for i in range(m):
        p, q = v[i], v[(i + 1) % m]
        n[0] += (p[1] - q[1]) * (p[2] + q[2])
        n[1] += (p[2] - q[2]) * (p[0] + q[0])
        n[2] += (p[0] - q[0]) * (p[1] + q[1])
    ln = float(np.linalg.norm(n))
    return n / ln if ln > 1e-9 else n


def tone_of_normal(n: np.ndarray, bias: int = 0) -> int:
    t = float(n @ LIGHT)
    if t > T_HI:
        base = 3
    elif t > T_MID:
        base = 2
    elif t > T_SHADOW:
        base = 1
    else:
        base = 0
    return max(0, min(3, base + bias))


# ---------------------------------------------------------------------------
# pixel layer
# ---------------------------------------------------------------------------
def shift_bool(m: np.ndarray, dy: int, dx: int, fill: bool = False) -> np.ndarray:
    out = np.full_like(m, fill)
    h, w = m.shape
    ys0, ys1 = max(0, dy), min(h, h + dy)
    xs0, xs1 = max(0, dx), min(w, w + dx)
    if ys1 > ys0 and xs1 > xs0:
        out[ys0:ys1, xs0:xs1] = m[ys0 - dy:ys1 - dy, xs0 - dx:xs1 - dx]
    return out


def shift_int(m: np.ndarray, dy: int, dx: int, fill: int = 99) -> np.ndarray:
    out = np.full(m.shape, fill, dtype=m.dtype)
    h, w = m.shape
    ys0, ys1 = max(0, dy), min(h, h + dy)
    xs0, xs1 = max(0, dx), min(w, w + dx)
    if ys1 > ys0 and xs1 > xs0:
        out[ys0:ys1, xs0:xs1] = m[ys0 - dy:ys1 - dy, xs0 - dx:xs1 - dx]
    return out


def dilate4(m: np.ndarray) -> np.ndarray:
    out = m.copy()
    out[1:, :] |= m[:-1, :]
    out[:-1, :] |= m[1:, :]
    out[:, 1:] |= m[:, :-1]
    out[:, :-1] |= m[:, 1:]
    return out


def erode4(m: np.ndarray) -> np.ndarray:
    return ~dilate4(~m)


def _convex_mask(poly: np.ndarray, x0: int, y0: int, x1: int, y1: int) -> Optional[np.ndarray]:
    """Boolean mask of pixel centers inside a convex polygon (clipped slice bounds)."""
    n = len(poly)
    if n < 3 or x1 <= x0 or y1 <= y0:
        return None
    area = 0.0
    for i in range(n):
        ax, ay = poly[i]
        bx, by = poly[(i + 1) % n]
        area += ax * by - bx * ay
    if abs(area) < 1e-9:
        return None
    sgn = 1.0 if area > 0 else -1.0
    gx = np.arange(x0, x1, dtype=float) + 0.5
    gy = np.arange(y0, y1, dtype=float) + 0.5
    XX, YY = np.meshgrid(gx, gy)
    inside = np.ones(XX.shape, dtype=bool)
    for i in range(n):
        ax, ay = poly[i]
        bx, by = poly[(i + 1) % n]
        cross = (bx - ax) * (YY - ay) - (by - ay) * (XX - ax)
        inside &= (cross * sgn) >= -1e-7
    return inside


class Layer:
    def __init__(self, w: int, h: int):
        self.w = w
        self.h = h
        self.rgba = np.zeros((h, w, 4), dtype=np.uint8)
        self.tone = np.full((h, w), -1, dtype=np.int8)
        # world-space normal z of the face last painted on each pixel (-1 = empty / detail)
        self.topness = np.full((h, w), -1.0, dtype=np.float32)

    @property
    def solid(self) -> np.ndarray:
        return self.rgba[..., 3] == 255

    def copy(self) -> "Layer":
        l = Layer(self.w, self.h)
        l.rgba = self.rgba.copy()
        l.tone = self.tone.copy()
        l.topness = self.topness.copy()
        return l

    def top_mask(self, min_z: float = 0.45) -> np.ndarray:
        """Pixels that belong to upward-facing rock planes (caps may sit on these)."""
        return self.solid & (self.topness >= min_z) & (self.tone >= 0)

    # -- low level ---------------------------------------------------------
    def px(self, x: int, y: int, rgb: RGB, *, alpha: int = 255, tone: int = -1) -> None:
        if 0 <= x < self.w and 0 <= y < self.h:
            self.rgba[y, x] = (rgb[0], rgb[1], rgb[2], alpha)
            self.tone[y, x] = tone

    def put_if_solid(self, x: int, y: int, rgb: RGB, *, tone: int = -1) -> bool:
        if 0 <= x < self.w and 0 <= y < self.h and self.rgba[y, x, 3] == 255:
            self.rgba[y, x] = (rgb[0], rgb[1], rgb[2], 255)
            self.tone[y, x] = tone
            return True
        return False

    def fill_mask(self, mask: np.ndarray, rgb: RGB, *, tone: int = -1) -> None:
        self.rgba[mask, 0] = rgb[0]
        self.rgba[mask, 1] = rgb[1]
        self.rgba[mask, 2] = rgb[2]
        self.rgba[mask, 3] = 255
        self.tone[mask] = tone
        self.topness[mask] = -1.0

    # -- solids ------------------------------------------------------------
    def draw_solid(self, solid: Solid, ramp, box: tuple[int, int, int, int], *,
                   tone_bias: int = 0) -> np.ndarray:
        """Draw a faceted solid fitted into pixel box (x, y, w, h).  Returns mask."""
        bx, by, bw, bh = box
        bw = max(int(round(bw)), 1)
        bh = max(int(round(bh)), 1)
        bx, by = int(round(bx)), int(round(by))
        P, depth = project(solid.pts)
        mn, mx = P.min(axis=0), P.max(axis=0)
        span = np.maximum(mx - mn, 1e-6)
        Q = np.empty_like(P)
        Q[:, 0] = bx + (P[:, 0] - mn[0]) * (bw / span[0])
        Q[:, 1] = by + (P[:, 1] - mn[1]) * (bh / span[1])
        center = solid.pts.mean(axis=0)
        infos = []
        for f in solid.faces:
            v = solid.pts[f]
            if len(f) < 3:
                continue
            n = _newell(v)
            fc = v.mean(axis=0)
            if float(n @ (fc - center)) < 0:
                n = -n
            infos.append((float(depth[f].mean()), f, tone_of_normal(n, tone_bias), float(n[2])))
        infos.sort(key=lambda t: t[0])
        mask = np.zeros((self.h, self.w), dtype=bool)
        for _, f, t, nz in infos:
            poly = Q[f]
            x0 = max(0, int(math.floor(poly[:, 0].min())) - 1)
            x1 = min(self.w, int(math.ceil(poly[:, 0].max())) + 1)
            y0 = max(0, int(math.floor(poly[:, 1].min())) - 1)
            y1 = min(self.h, int(math.ceil(poly[:, 1].max())) + 1)
            if x1 <= x0 or y1 <= y0:
                continue
            m = _convex_mask(poly, x0, y0, x1, y1)
            if m is None:
                continue
            sub = self.rgba[y0:y1, x0:x1]
            rgb = ramp.tone(t)
            sub[m, 0] = rgb[0]
            sub[m, 1] = rgb[1]
            sub[m, 2] = rgb[2]
            sub[m, 3] = 255
            self.tone[y0:y1, x0:x1][m] = t
            self.topness[y0:y1, x0:x1][m] = nz
            mask[y0:y1, x0:x1] |= m
        return mask

    def apply_bevel(self, mask: np.ndarray, ramp, *, style: str = "ridge") -> np.ndarray:
        """1px highlight along sun-facing ridge edges (brighter face's border)."""
        t = self.tone.astype(np.int16)
        interior = erode4(mask)
        cand = interior & (t >= 2) & (t <= 3)
        hit = np.zeros_like(cand)
        dirs = ((0, 1), (1, 0), (1, 1), (-1, 1)) if style == "ridge" else ((0, 1), (1, 0))
        for dy, dx in dirs:
            nt = shift_int(t, dy, dx, fill=99)
            nm = shift_bool(mask, dy, dx, fill=False)
            hit |= cand & nm & (nt >= 0) & (nt < t)
        if not hit.any():
            return hit
        tt = t[hit]
        cols = np.empty((tt.size, 4), dtype=np.uint8)
        cols[tt == 3] = (*ramp.bevel, 255)
        cols[tt == 2] = (*ramp.hi, 255)
        self.rgba[hit] = cols
        self.tone[hit] = 4
        return hit

    def flatten_base(self, mask: np.ndarray, ramp, *, max_fill: int = 3) -> None:
        """Fill tiny gaps under a curved base so the rock sits flat on its shadow."""
        if not mask.any():
            return
        ys, xs = np.nonzero(mask)
        y1 = int(ys.max())
        target = y1 - 1
        cx = float(xs.mean())
        for x in range(int(xs.min()), int(xs.max()) + 1):
            col = np.nonzero(mask[:, x])[0]
            if col.size == 0:
                continue
            by = int(col.max())
            for y in range(by + 1, min(target, by + max_fill) + 1):
                if self.rgba[y, x, 3] == 0:
                    rgb = ramp.deep if x > cx else ramp.shadow
                    self.rgba[y, x] = (rgb[0], rgb[1], rgb[2], 255)
                    self.tone[y, x] = 0 if x > cx else 1
                    self.topness[y, x] = -1.0

    def compose(self, src: "Layer", *, sep: Optional[RGB] = None) -> np.ndarray:
        s = src.solid
        if sep is not None:
            sm = dilate4(s) & self.solid & ~s
            self.fill_mask(sm, sep)
        self.rgba[s] = src.rgba[s]
        self.tone[s] = src.tone[s]
        self.topness[s] = src.topness[s]
        return s


def stamp_mass(
    layer: Layer,
    solid: Solid,
    ramp,
    box: tuple[int, int, int, int],
    *,
    bevel: bool = True,
    flat_base: bool = False,
    flat_fill: int = 3,
    tone_bias: int = 0,
    sep: Optional[RGB] = None,
    outline: Optional[RGB] = None,
    bevel_style: str = "ridge",
    rng: Optional[np.random.Generator] = None,
    pocks: Optional[int] = None,
    cracks: Optional[int] = None,
    chips: Optional[int] = None,
) -> np.ndarray:
    """Draw one solid on a temporary layer (bevel/flatten/outline), then compose."""
    tmp = Layer(layer.w, layer.h)
    if getattr(solid, "style", "legacy") == "r2":
        if rng is None:
            rng = np.random.default_rng(0)
        m = draw_rock_mass(tmp, solid, ramp, box, rng, tone_bias=tone_bias,
                           pocks=pocks, cracks=cracks, chips=chips)
        if flat_base and m.any():
            tmp.flatten_base(m, ramp, max_fill=max(0, int(flat_fill)))
        if outline is not None:
            sm = tmp.solid
            ring = dilate4(sm) & ~sm
            tmp.fill_mask(ring, outline)
        layer.compose(tmp, sep=sep)
        return tmp.solid
    m = tmp.draw_solid(solid, ramp, box, tone_bias=tone_bias)
    if bevel:
        tmp.apply_bevel(m, ramp, style=bevel_style)
    if flat_base:
        tmp.flatten_base(m, ramp, max_fill=max(0, int(flat_fill)))
    if outline is not None:
        ring = dilate4(tmp.solid) & ~tmp.solid
        tmp.fill_mask(ring, outline)
    layer.compose(tmp, sep=sep)
    return tmp.solid


# ---------------------------------------------------------------------------
# pixel-space helpers (2D fills)
# ---------------------------------------------------------------------------
def fill_poly2d(layer: Layer, pts: Sequence[tuple[float, float]], rgb: RGB, *, tone: int = -1) -> np.ndarray:
    """Fill a convex/star-ish 2D polygon (integer-ish coords) with a flat colour."""
    P = np.array(pts, dtype=float)
    x0 = max(0, int(math.floor(P[:, 0].min())) - 1)
    x1 = min(layer.w, int(math.ceil(P[:, 0].max())) + 1)
    y0 = max(0, int(math.floor(P[:, 1].min())) - 1)
    y1 = min(layer.h, int(math.ceil(P[:, 1].max())) + 1)
    m = _convex_mask(P, x0, y0, x1, y1)
    if m is None:
        return np.zeros((layer.h, layer.w), dtype=bool)
    mask = np.zeros((layer.h, layer.w), dtype=bool)
    mask[y0:y1, x0:x1] = m
    layer.fill_mask(mask, rgb, tone=tone)
    return mask


def ellipse_mask(layer: Layer, cx: float, cy: float, rx: float, ry: float) -> np.ndarray:
    ys, xs = np.mgrid[0:layer.h, 0:layer.w]
    u = (xs + 0.5 - cx) / max(rx, 1e-6)
    v = (ys + 0.5 - cy) / max(ry, 1e-6)
    return (u * u + v * v) <= 1.0


# ---------------------------------------------------------------------------
# detail passes
# ---------------------------------------------------------------------------
def apply_cap(
    layer: Layer,
    cap: Cap,
    *,
    xa: int,
    xb: int,
    rng: np.random.Generator,
    core: int = 5,
    y_limit: Optional[int] = None,
    drips: int = 2,
    under_deep: bool = True,
    plateau: float = 0.22,
    hi_frac: float = 0.36,
    lip_frac: float = 0.72,
    drip_min: int = 2,
    drip_max: int = 4,
) -> np.ndarray:
    """Draped moss / snow / lichen cap with its own top-left sun.

    R2 caps cover most (not all) of the crown, have a lumpy cushion profile with
    ragged ends, shade in clustered light / mid / shadow patches (never flat
    horizontal stripes or a white ribbon), hang a few 2-4px drips and paint a
    deep under-lip line onto the rock below / right of the cap.
    """
    H, W = layer.h, layer.w
    xa = max(0, int(xa))
    xb = min(W, int(xb))
    n = xb - xa
    out = np.zeros((H, W), dtype=bool)
    if n < 4:
        return out
    tops: list[Optional[int]] = []
    for x in range(xa, xb):
        ymax = H if y_limit is None else min(H, y_limit + 1)
        col = np.nonzero(layer.rgba[:ymax, x, 3] == 255)[0]
        tops.append(int(col[0]) if col.size else None)
    # coverage window: biased toward the sun-side (left) crown, ragged ends
    cov = float(rng.uniform(0.66, 0.95)) if n >= 9 else float(rng.uniform(0.86, 1.0))
    ca = int(round(n * float(rng.uniform(0.0, 0.14))))
    cb = ca + max(3, int(round(n * cov)))
    if rng.random() < 0.55:
        cb = min(n, cb + int(round(n * 0.04)))
    cb = min(cb, n)
    cols = [i for i in range(ca, cb) if tops[i] is not None]
    if len(cols) < 3:
        return out
    lo, hi = cols[0], cols[-1]
    m = max(3, hi - lo + 1)
    ph1, ph2 = float(rng.uniform(0.0, math.tau)), float(rng.uniform(0.0, math.tau))
    freq1 = float(rng.uniform(0.85, 1.35))
    thick: dict[int, int] = {}
    for i in cols:
        u = (i - lo) / max(1, m - 1)
        bump = 0.74 + 0.26 * math.sin(ph1 + u * math.tau * freq1)
        bump *= 0.80 + 0.20 * math.sin(ph2 + u * math.tau * 2.15)
        ends = min(1.0, u / 0.14, (1.0 - u) / 0.14)
        prof = 0.50 + 0.50 * max(0.0, ends)
        t = int(round(core * bump * prof * float(rng.uniform(0.85, 1.15))))
        if 0.18 < u < 0.82:
            t = max(1, t)
        thick[i] = max(0, t)
    vals = np.zeros((H, W), dtype=np.float32)
    for i in cols:
        T = thick.get(i, 0)
        if T <= 0:
            continue
        top = tops[i]
        if top is None:
            continue
        xs = xa + i
        for k in range(T):
            y = top + k
            if y >= H or layer.rgba[y, xs, 3] != 255:
                break
            out[y, xs] = True
            u = (i - lo) / max(1, m - 1)
            depth = k / max(1, T - 1) if T > 1 else 0.0
            s = 0.56 * (1.0 - u) + 0.46 * (1.0 - min(1.0, depth * 1.18)) + float(rng.uniform(-0.20, 0.20))
            vals[y, xs] = s
    if not out.any():
        return out
    # ragged lip: shave dangling pixels that no longer sit on the rock
    for i in cols:
        xs = xa + i
        col = np.nonzero(out[:, xs])[0]
        if col.size == 0:
            continue
        yb = int(col[-1])
        if yb + 1 < H and layer.rgba[yb + 1, xs, 3] != 255:
            out[yb, xs] = False
        elif rng.random() < 0.16 and yb + 1 < H and layer.rgba[yb + 1, xs, 3] == 255:
            out[yb + 1, xs] = True
            vals[yb + 1, xs] = 0.05
    # clustered shading: sun-side top patches light, shadow-side lip dark
    hi_t = 0.58 - 0.35 * (hi_frac - 0.36)
    mid_t = 0.30 + 0.30 * (lip_frac - 0.72)
    ys, xs = np.nonzero(out)
    for yy, xx in zip(ys, xs):
        s = float(vals[yy, xx])
        if s >= hi_t:
            col = cap.hi
        elif s >= mid_t:
            col = cap.mid
        elif s >= mid_t - 0.24:
            col = cap.shadow
        else:
            col = cap.deep
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        layer.tone[yy, xx] = -1
        layer.topness[yy, xx] = -1.0
    # hanging drips (mid stems with dark tips)
    for _ in range(int(drips)):
        if hi - lo < 5:
            break
        i = int(rng.integers(lo + 1, max(lo + 2, hi)))
        xs = xa + i
        col = np.nonzero(out[:, xs])[0]
        if col.size == 0:
            continue
        yb = int(col[-1])
        dl = int(rng.integers(drip_min, drip_max + 1))
        u = (i - lo) / max(1, m - 1)
        for k in range(dl):
            y = yb + 1 + k
            if y >= H or layer.rgba[y, xs, 3] != 255 or out[y, xs]:
                break
            if k == dl - 1:
                col_c = cap.shadow
            elif u < 0.45 and k < 2:
                col_c = cap.mid
            else:
                col_c = cap.shadow if k >= dl - 2 else cap.mid
            out[y, xs] = True
            layer.rgba[y, xs] = (col_c[0], col_c[1], col_c[2], 255)
            layer.tone[y, xs] = -1
            layer.topness[y, xs] = -1.0
    # deep shadow lip on the rock under / right of the cap
    if under_deep:
        deep = cap.deep
        ring = shift_bool(out, 1, 0, False) & layer.solid & ~out
        ring |= shift_bool(out, 0, 1, False) & layer.solid & ~out
        layer.rgba[ring] = (deep[0], deep[1], deep[2], 255)
        layer.tone[ring] = -1
        layer.topness[ring] = -1.0
    return out


def stamp_patch(
    layer: Layer,
    cap: Cap,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    *,
    rng: Optional[np.random.Generator] = None,
    require_rock_tone: bool = True,
    deep_edge: bool = False,
    hi_side: bool = True,
    only_tones: Optional[tuple[int, ...]] = None,
    top_only: bool = True,
    min_top: float = 0.45,
) -> bool:
    """Ragged 2-3 lobe lichen / moss patch.

    By default the patch only paints upward-facing planes (``topness``) so moss and
    lichen hug top surfaces, ledges and shelves instead of floating on vertical
    cliff faces.  If the requested spot has no top-facing rock it nudges upward a
    few pixels (still on top faces) before giving up.
    """
    H, W = layer.h, layer.w
    ok = layer.solid
    if require_rock_tone:
        ok &= (layer.tone >= 0)
    if only_tones is not None:
        ok &= np.isin(layer.tone, only_tones)
    if top_only:
        ok &= (layer.topness >= min_top)

    def build_raw(cy0: float):
        raw0 = ellipse_mask(layer, cx, cy0, rx, ry)
        if rng is not None:
            for _ in range(int(rng.integers(1, 3))):
                ox = float(rng.uniform(-0.65, 0.65)) * rx
                oy = float(rng.uniform(-0.45, 0.55)) * ry
                rr = float(rng.uniform(0.42, 0.68))
                raw0 |= ellipse_mask(layer, cx + ox, cy0 + oy, rx * rr, ry * rr * 1.15)
            edge = raw0 & ~erode4(raw0)
            ys, xs = np.nonzero(edge)
            for yy, xx in zip(ys, xs):
                if rng.random() < 0.42:
                    raw0[yy, xx] = False
            for _ in range(max(1, int(rx * 0.3))):
                ang = float(rng.uniform(0, math.tau))
                px = int(round(cx + math.cos(ang) * rx * 0.9))
                py = int(round(cy0 + math.sin(ang) * ry * 0.9))
                if 0 <= px < W and 0 <= py < H:
                    raw0[py, px] = True
        return raw0

    blob = np.zeros((H, W), dtype=bool)
    raw = np.zeros((H, W), dtype=bool)
    if top_only:
        probe = build_raw(cy)
        want = max(4, int(probe.sum() * 0.45))
        best = probe & ok
        best_raw = probe
        for shift in (-2, -4, -6, -8, -10):
            if int(best.sum()) >= want:
                break
            cand_raw = build_raw(cy + shift)
            cand = cand_raw & ok
            if int(cand.sum()) > int(best.sum()):
                best, best_raw = cand, cand_raw
        blob, raw = best, best_raw
    else:
        raw = build_raw(cy)
        blob = raw & ok
    if not blob.any():
        return False
    tones = layer.tone.copy()
    layer.rgba[blob, 0] = cap.mid[0]
    layer.rgba[blob, 1] = cap.mid[1]
    layer.rgba[blob, 2] = cap.mid[2]
    layer.rgba[blob, 3] = 255
    layer.tone[blob] = -2
    layer.topness[blob] = -1.0
    ys, xs = np.nonzero(blob)
    for yy, xx in zip(ys, xs):
        up_in = yy > 0 and blob[yy - 1, xx]
        left_in = xx > 0 and blob[yy, xx - 1]
        dn_in = yy + 1 < H and blob[yy + 1, xx]
        rt_in = xx + 1 < W and blob[yy, xx + 1]
        if hi_side and (not up_in or not left_in):
            col = cap.hi
        elif not dn_in or not rt_in:
            col = cap.shadow
        else:
            col = cap.mid
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
    if deep_edge:
        edge = dilate4(blob) & ~blob & layer.solid & (tones >= 0)
        edge &= shift_bool(blob, -1, 0, False) | shift_bool(blob, 0, -1, False)
        layer.rgba[edge] = (*cap.deep, 255)
        layer.tone[edge] = -1
        layer.topness[edge] = -1.0
    layer.tone[blob] = -1
    layer.topness[blob] = -1.0
    return True


LEAF_SHAPES = (
    [((0, 0), "hi"), ((1, 0), "mid"), ((1, 1), "shadow"), ((2, 1), "shadow")],
    [((0, 0), "hi"), ((1, 0), "hi"), ((0, 1), "mid"), ((1, 1), "shadow"), ((2, 1), "shadow")],
    [((0, 0), "hi"), ((1, 0), "mid"), ((2, 0), "mid"), ((1, 1), "shadow"), ((2, 1), "shadow"), ((0, 1), "shadow")],
    [((1, 0), "hi"), ((0, 1), "mid"), ((1, 1), "mid"), ((2, 1), "shadow"), ((1, 2), "shadow")],
    [((0, 0), "hi"), ((1, 0), "mid"), ((2, 0), "shadow"), ((0, 1), "mid"), ((1, 1), "shadow")],
    [((0, 0), "hi"), ((1, 0), "mid"), ((1, 1), "shadow"), ((0, 2), "shadow")],
    [((0, 1), "hi"), ((1, 0), "hi"), ((1, 1), "mid"), ((2, 1), "shadow"), ((1, 2), "shadow")],
)


def stamp_leaf(layer: Layer, rng: np.random.Generator, cap: Cap, x: int, y: int,
               shape: Optional[int] = None, *, require_rock: bool = True,
               min_top: float = -1.0, allow_air: bool = False) -> bool:
    cells = LEAF_SHAPES[int(rng.integers(0, len(LEAF_SHAPES))) if shape is None else shape]
    targets = []
    for (dx, dy), key in cells:
        xx, yy = x + dx, y + dy
        if not (0 <= xx < layer.w and 0 <= yy < layer.h):
            return False
        if not allow_air and layer.rgba[yy, xx, 3] != 255:
            return False
        if require_rock and layer.tone[yy, xx] < 0:
            return False
        if min_top >= 0 and layer.topness[yy, xx] < min_top:
            return False
        targets.append((xx, yy, getattr(cap, key)))
    for xx, yy, col in targets:
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        layer.tone[yy, xx] = -1
        layer.topness[yy, xx] = -1.0
    return True


# ---------------------------------------------------------------------------
# R1.2 smooth / eroded boulders: rounded superellipsoid meshes, flat-tone bands
# ---------------------------------------------------------------------------
GROUNDED_DROP = 0.0  # (unused placeholder retained for clarity)


def _spow(v, e):
    return np.sign(v) * (np.abs(v) ** e)


def _smooth_mesh(rng: np.random.Generator, style: str, lumpiness: float) -> tuple[np.ndarray, list[list[int]]]:
    """Rounded superellipsoid boulder mesh (lat/lon grid, flat clamped base).

    Lower exponents than an ellipsoid (0.55-0.9) give chunky water-worn masses
    with flat-ish faces; low-frequency lumps, a leaning top and a tilted crown
    keep the silhouette asymmetric (never an egg).
    """
    u = lambda a, b: float(rng.uniform(a, b))
    if style in ("round", "boulder"):
        L, K = 12, 7
        eh, ev = u(0.70, 0.84), u(0.68, 0.82)
        aspect = (1.0, u(0.80, 0.94), u(0.82, 0.96))
        phimax = math.radians(78)
    elif style == "dome":
        L, K = 12, 7
        eh, ev = u(0.86, 0.96), u(0.72, 0.84)
        aspect = (1.0, u(0.84, 0.95), u(1.0, 1.12))
        phimax = math.radians(78)
    elif style == "egg":
        L, K = 12, 7
        eh, ev = u(0.82, 0.92), u(0.84, 0.94)
        aspect = (u(0.82, 0.92), u(0.82, 0.92), u(1.0, 1.1))
        phimax = math.radians(78)
    elif style == "slab":
        L, K = 12, 6
        eh, ev = u(0.60, 0.72), u(0.56, 0.66)
        aspect = (1.0, u(0.86, 0.96), u(0.6, 0.72))
        phimax = math.radians(74)
    elif style == "pebble":
        L, K = 10, 5
        eh, ev = u(0.80, 0.9), u(0.78, 0.9)
        aspect = (1.0, u(0.78, 0.9), u(0.72, 0.86))
        phimax = math.radians(76)
    elif style == "whale":
        L, K = 14, 7
        eh, ev = u(0.86, 0.97), u(0.72, 0.84)
        aspect = (1.0, u(0.82, 0.94), u(0.62, 0.74))
        phimax = math.radians(76)
    else:
        raise ValueError(f"unknown smooth style {style!r}")
    ph1, ph2, ph3 = rng.uniform(0.0, math.tau, 3)
    phi0 = -math.radians(u(42, 56))
    tilt = u(-1.0, 1.0) * (0.16 + 0.6 * lumpiness)
    pts: list[tuple[float, float, float]] = []
    for k in range(K + 1):
        t = k / K
        phi = phi0 + t * (phimax - phi0)
        cp, sp_ = math.cos(phi), math.sin(phi)
        for j in range(L):
            th = math.tau * j / L
            ct, st = math.cos(th), math.sin(th)
            x = _spow(cp, eh) * _spow(ct, eh)
            y = _spow(cp, eh) * _spow(st, eh)
            z = _spow(sp_, ev)
            # low-frequency lumps -> asymmetric, non-elliptical silhouette
            r = 1.0 + lumpiness * (0.60 * math.cos(2 * th + ph1) + 0.40 * math.cos(3 * th + ph2)) * (0.45 + 0.55 * cp)
            r += lumpiness * 0.45 * math.sin(phi * 2.0 + ph3)
            x *= r
            y *= r
            x += (0.08 + 0.6 * lumpiness) * math.cos(ph1) * max(0.0, z) * max(0.0, z)
            y += (0.06 + 0.5 * lumpiness) * math.sin(ph2) * max(0.0, z) * max(0.0, z)
            z += tilt * x
            pts.append((x, y, z))
    top_i = len(pts)
    pts.append((0.10 * math.cos(ph1), 0.08 * math.sin(ph2), 1.0 + lumpiness * 0.3 * math.sin(ph3) + tilt * 0.1))
    bottom_i = len(pts)
    zc = float(np.mean([p[2] for p in pts[:L]])) - 0.01
    pts.append((0.0, 0.0, zc))
    P = np.array(pts, dtype=float)
    P[:, 2] = np.maximum(P[:, 2], zc)          # flat clamped base ring
    P *= np.array(aspect, dtype=float)
    yaw = u(-0.5, 0.5)
    c, s_ = math.cos(yaw), math.sin(yaw)
    R = np.array([[c, -s_, 0.0], [s_, c, 0.0], [0.0, 0.0, 1.0]])
    P = P @ R.T

    def ring(k: int, j: int) -> int:
        return k * L + (j % L)

    faces: list[list[int]] = []
    for k in range(K):
        for j in range(L):
            faces.append([ring(k, j), ring(k, j + 1), ring(k + 1, j + 1), ring(k + 1, j)])
    for j in range(L):
        faces.append([ring(K, j), ring(K, j + 1), top_i])
        faces.append([ring(0, j + 1), ring(0, j), bottom_i])
    return P, faces


def draw_smooth(
    layer: Layer, ramp, box: tuple[int, int, int, int], rng: np.random.Generator, *,
    style: str = "boulder", lumps: int = 1, grooves: int = 0, bands: int = 0, pits: int = 0,
    crack: float = 0.0, chips: int = 0, lumpiness: float = 0.12, tone_bias: int = 0,
    rim: bool = True, bounce: bool = True, contact: int = 2, flat_fill: Optional[int] = None,
) -> np.ndarray:
    """Rounded, water-worn boulder in the R2 hand-cut language.

    A lumpy superellipsoid mesh is lit with the shared top-left sun and quantised
    into five big flat value bands (brightest top-left, deep shadow on the
    bottom-right).  On top of that: angular chipped silhouette bites, 1-2 flat
    flaked facets with a dark lower rim and a lit upper edge, broken highlight
    patches (never a continuous rim-light), pockmarks, and a hairline crack.

    Draws into ``layer`` (in place) and returns the mask.
    """
    bx, by, bw, bh = [int(round(v)) for v in box]
    bw = max(bw, 6)
    bh = max(bh, 6)
    lumpiness = float(lumpiness) * (0.75 + 0.25 * float(lumps))
    pts, faces = _smooth_mesh(rng, style, lumpiness)
    P, depth = project(pts)
    mn, mx = P.min(axis=0), P.max(axis=0)
    span = np.maximum(mx - mn, 1e-6)
    Q = np.empty_like(P)
    Q[:, 0] = bx + (P[:, 0] - mn[0]) * (bw / span[0])
    Q[:, 1] = by + (P[:, 1] - mn[1]) * (bh / span[1])
    center = pts.mean(axis=0)
    H, W = layer.h, layer.w
    tmp = Layer(W, H)
    bias = 0.035 * float(tone_bias)
    s_th = (0.76, 0.55, 0.34, 0.10)
    infos = []
    for f in faces:
        v = pts[f]
        n = _newell(v)
        if float(n @ (v.mean(axis=0) - center)) < 0:
            n = -n
        if float(n @ VIEW) <= 0.02:
            continue
        t = float(n @ LIGHT_R2) + bias
        if t >= s_th[0]:
            tone = 4
        elif t >= s_th[1]:
            tone = 3
        elif t >= s_th[2]:
            tone = 2
        elif t >= s_th[3]:
            tone = 1
        else:
            tone = 0
        infos.append((float(depth[f].mean()), f, tone, float(n[2])))
    infos.sort(key=lambda q: q[0])
    mask = np.zeros((H, W), dtype=bool)
    for _, f, tone, nz in infos:
        poly = Q[f]
        x0 = max(0, int(math.floor(poly[:, 0].min())) - 1)
        x1 = min(W, int(math.ceil(poly[:, 0].max())) + 1)
        y0 = max(0, int(math.floor(poly[:, 1].min())) - 1)
        y1 = min(H, int(math.ceil(poly[:, 1].max())) + 1)
        if x1 <= x0 or y1 <= y0:
            continue
        m = _convex_mask(poly, x0, y0, x1, y1)
        if m is None:
            continue
        rgb = ramp.tone(tone)
        sub = tmp.rgba[y0:y1, x0:x1]
        sub[m, 0] = rgb[0]
        sub[m, 1] = rgb[1]
        sub[m, 2] = rgb[2]
        sub[m, 3] = 255
        tmp.tone[y0:y1, x0:x1][m] = tone
        tmp.topness[y0:y1, x0:x1][m] = float(nz)
        mask[y0:y1, x0:x1] |= m
    if not mask.any():
        return mask
    area = int(mask.sum())
    ys_all, xs_all = np.nonzero(mask)
    y_min, y_max = int(ys_all.min()), int(ys_all.max())
    x_min, x_max = int(xs_all.min()), int(xs_all.max())
    rscale = max(0.55, min(1.5, min(bw, bh) / 46.0))

    # ---- angular chipped silhouette bites ----
    for _ in range(int(chips)):
        bnd = mask & ~erode4(mask)
        bys, bxs = np.nonzero(bnd)
        if bys.size == 0:
            break
        good = (bys > y_min + 0.06 * (y_max - y_min)) & (bys < y_min + 0.74 * (y_max - y_min))
        idx = np.nonzero(good)[0]
        if idx.size == 0:
            idx = np.arange(bys.size)
        pick = int(rng.integers(0, idx.size))
        py, px = int(bys[idx[pick]]), int(bxs[idx[pick]])
        cy_, cx_ = float(ys_all.mean()), float(xs_all.mean())
        ix, iy = cx_ - px, cy_ - py
        il = math.hypot(ix, iy)
        if il < 1e-3:
            continue
        ix, iy = ix / il, iy / il
        tx, ty = -iy, ix
        hw = float(rng.uniform(2.0, 4.0)) * rscale
        dp = float(rng.uniform(1.8, 3.8)) * rscale
        poly = [(px + tx * hw, py + ty * hw), (px - tx * hw, py - ty * hw),
                (px + ix * dp, py + iy * dp)]
        x0 = max(0, int(math.floor(min(p[0] for p in poly))) - 1)
        x1 = min(W, int(math.ceil(max(p[0] for p in poly))) + 1)
        y0 = max(0, int(math.floor(min(p[1] for p in poly))) - 1)
        y1 = min(H, int(math.ceil(max(p[1] for p in poly))) + 1)
        if x1 <= x0 or y1 <= y0:
            continue
        m = _convex_mask(np.array(poly, dtype=float), x0, y0, x1, y1)
        if m is None:
            continue
        cut = np.zeros((H, W), dtype=bool)
        cut[y0:y1, x0:x1] = m
        cut &= mask
        ncut = int(cut.sum())
        if ncut < max(3, int(3 * rscale)) or ncut > area * 0.16:
            continue
        if int(np.nonzero(cut)[0].max()) > y_max - max(2, int(3 * rscale)):
            continue
        mask &= ~cut
        tmp.rgba[cut] = 0
        tmp.tone[cut] = -1
        tmp.topness[cut] = -1.0
    if not mask.any():
        return mask
    area = int(mask.sum())
    er1 = erode4(mask)
    er2 = erode4(er1)

    # ---- flat flaked facets (fresh breaks with a dark lower rim) ----
    n_flakes = 1 if (area > 900 and style != "whale" and rng.random() < 0.65) else 0
    for _ in range(n_flakes):
        for _try in range(12):
            fx = float(rng.uniform(0.24, 0.70)) * bw + bx
            fy = float(rng.uniform(0.26, 0.64)) * bh + by
            cx_i, cy_i = int(round(fx)), int(round(fy))
            if not (1 <= cx_i < W - 1 and 1 <= cy_i < H - 1) or not er1[cy_i, cx_i]:
                continue
            base_t = int(tmp.tone[cy_i, cx_i])
            if base_t not in (2, 3, 4):
                continue
            nv = int(rng.integers(3, 6))
            rad = float(rng.uniform(1.9, 3.0)) * rscale
            a0 = float(rng.uniform(0.0, math.tau))
            ar = np.sort(rng.uniform(0.0, math.tau, nv - 1))
            angs = np.concatenate([[a0], ar + a0 + 0.4])
            poly = []
            for k in range(nv):
                an = a0 + k * (math.tau / nv) + float(rng.uniform(-0.25, 0.25))
                rr = rad * float(rng.uniform(0.72, 1.2))
                poly.append((cx_i + math.cos(an) * rr * 1.25, cy_i + math.sin(an) * rr * 0.78))
            x0 = max(0, int(math.floor(min(p[0] for p in poly))))
            x1 = min(W, int(math.ceil(max(p[0] for p in poly))) + 1)
            y0 = max(0, int(math.floor(min(p[1] for p in poly))))
            y1 = min(H, int(math.ceil(max(p[1] for p in poly))) + 1)
            if x1 <= x0 + 1 or y1 <= y0 + 1:
                continue
            m = _convex_mask(np.array(poly, dtype=float), x0, y0, x1, y1)
            if m is None:
                continue
            flake = np.zeros((H, W), dtype=bool)
            flake[y0:y1, x0:x1] = m
            flake &= er2
            if int(flake.sum()) < max(4, int(5 * rscale)):
                continue
            delta = 1 if base_t >= 3 and rng.random() < 0.7 else -1
            if base_t == 4:
                delta = -1
            new_t = max(0, min(4, base_t + delta))
            fcol = ramp.tone(new_t)
            tmp.rgba[flake, 0] = fcol[0]
            tmp.rgba[flake, 1] = fcol[1]
            tmp.rgba[flake, 2] = fcol[2]
            tmp.rgba[flake, 3] = 255
            tmp.tone[flake] = new_t
            # dark rim just outside the flake on its bottom / right
            rim_d = (shift_bool(flake, 1, 0, False) | shift_bool(flake, 0, 1, False)) & ~flake & mask
            if rim_d.any():
                rt = np.minimum(tmp.tone[rim_d].astype(np.int16), new_t - 1)
                rt = np.maximum(rt, 0)
                for tv in range(5):
                    mm = rim_d & (tmp.tone == tv)
                    if mm.any():
                        cc = ramp.tone(max(0, tv - 1))
                        tmp.rgba[mm, 0] = cc[0]
                        tmp.rgba[mm, 1] = cc[1]
                        tmp.rgba[mm, 2] = cc[2]
                        tmp.tone[mm] = max(0, tv - 1)
            # lit upper-left edge inside the flake
            rim_u = (flake & ~erode4(flake)) & (shift_bool(~flake, 1, 0, False) | shift_bool(~flake, 0, 1, False))
            if rim_u.any() and new_t >= 1:
                cc = ramp.tone(min(4, new_t + 1)) if new_t < 4 else lighten(ramp.bevel, 0.35)
                tmp.rgba[rim_u, 0] = cc[0]
                tmp.rgba[rim_u, 1] = cc[1]
                tmp.rgba[rim_u, 2] = cc[2]
                tmp.tone[rim_u] = min(4, new_t + 1)
            break
    # ---- contact darkening along the foot ----
    if contact > 0:
        for xx in range(bx, min(W, bx + bw)):
            col = np.nonzero(mask[:, xx])[0]
            if col.size == 0:
                continue
            yb0 = int(col.max())
            for k in range(int(contact) + 1):
                yy = yb0 - k
                if yy < 0 or not mask[yy, xx]:
                    continue
                lim = 1 if k < contact else 2
                tmp.tone[yy, xx] = min(int(tmp.tone[yy, xx]), lim)
    # ---- broken highlight patches on the sun-facing top / left rim ----
    if rim:
        hl = lighten(ramp.bevel, 0.45)
        up_s = shift_bool(mask, 1, 0, False)
        left_s = shift_bool(mask, 0, 1, False)
        hi_rim = mask & (tmp.tone >= 3) & (~up_s | ~left_s)
        ys, xs = np.nonzero(hi_rim)
        for yy in np.unique(ys):
            row = np.nonzero(hi_rim[yy])[0]
            if row.size == 0:
                continue
            splits = np.split(row, np.where(np.diff(row) > 1)[0] + 1)
            for run in splits:
                if run.size < 2 or rng.random() < 0.25:
                    continue
                l = max(1, int(round(run.size * float(rng.uniform(0.35, 0.70)))))
                s0 = int(rng.integers(0, run.size - l + 1))
                seg = run[s0:s0 + l]
                tmp.rgba[yy, seg, 0] = hl[0]
                tmp.rgba[yy, seg, 1] = hl[1]
                tmp.rgba[yy, seg, 2] = hl[2]
                tmp.tone[yy, seg] = 5
        # a couple of flat highlight flecks inside the brightest band
        cand = np.nonzero(mask & (tmp.tone >= 3))
        if cand[0].size:
            for _ in range(max(1, int(cand[0].size / 260))):
                i = int(rng.integers(0, cand[0].size))
                yy, xx = int(cand[0][i]), int(cand[1][i])
                if 3 <= xx < W - 4 and 3 <= yy < H - 3 and er2[yy, xx] and er2[yy - 1, xx + 1]:
                    cc = ramp.bevel if tmp.tone[yy, xx] == 3 else hl
                    tmp.rgba[yy, xx:xx + 3, 0] = cc[0]
                    tmp.rgba[yy, xx:xx + 3, 1] = cc[1]
                    tmp.rgba[yy, xx:xx + 3, 2] = cc[2]
                    tmp.rgba[yy, xx:xx + 3, 3] = 255
                    tmp.tone[yy, xx:xx + 3] = min(5, int(tmp.tone[yy, xx]) + 1)
                    if rng.random() < 0.6:
                        cc2 = hl
                        tmp.rgba[yy - 1, xx + 1, 0] = cc2[0]
                        tmp.rgba[yy - 1, xx + 1, 1] = cc2[1]
                        tmp.rgba[yy - 1, xx + 1, 2] = cc2[2]
                        tmp.rgba[yy - 1, xx + 1, 3] = 255
                        tmp.tone[yy - 1, xx + 1] = 5
    # ---- pockmarks (dimples: dark pit + a lit rim pixel on its lower right) ----
    n_pit = int(pits) if pits else 0
    n_pit += int(max(0, area / 150.0))
    inner = np.nonzero(er2)
    if inner[0].size:
        for _ in range(n_pit):
            i = int(rng.integers(0, inner[0].size))
            yy, xx = int(inner[0][i]), int(inner[1][i])
            t = int(tmp.tone[yy, xx])
            if t < 0 or t > 4:
                continue
            dark = ramp.tone(t - 1) if t >= 1 else darken(ramp.deep, 0.22)
            lite = ramp.tone(min(4, t + 1))
            tmp.rgba[yy, xx, 0] = dark[0]
            tmp.rgba[yy, xx, 1] = dark[1]
            tmp.rgba[yy, xx, 2] = dark[2]
            tmp.rgba[yy, xx, 3] = 255
            tmp.tone[yy, xx] = max(0, t - 1)
            if rng.random() < 0.6 and xx + 1 < W and er2[yy, xx + 1] and tmp.tone[yy, xx + 1] >= 1:
                tmp.rgba[yy, xx + 1, 0] = lite[0]
                tmp.rgba[yy, xx + 1, 1] = lite[1]
                tmp.rgba[yy, xx + 1, 2] = lite[2]
                tmp.tone[yy, xx + 1] = min(4, t + 1)
            elif rng.random() < 0.45 and xx + 1 < W and er2[yy, xx + 1]:
                tmp.rgba[yy, xx + 1, 0] = dark[0]
                tmp.rgba[yy, xx + 1, 1] = dark[1]
                tmp.rgba[yy, xx + 1, 2] = dark[2]
                tmp.tone[yy, xx + 1] = max(0, t - 1)
    # ---- hairline crack with a lit lip (shared crack painter) ----
    if crack > 0:
        x = bx + int(round(rng.uniform(0.30, 0.56) * bw))
        y = by + int(round(rng.uniform(0.12, 0.24) * bh))
        paint_crack(tmp, rng, ramp, x, y, max(3, int(bh * crack)), highlight=True,
                    branch=(crack >= 0.28), wide=False, deep_extra=0.1)
        mask = mask | (tmp.solid & ~mask)
    # ---- rewrite pixels for any tone-level edits ----
    for t in range(5):
        m = mask & (tmp.tone == t)
        if m.any():
            rgb = ramp.tones[t]
            tmp.rgba[m, 0] = rgb[0]
            tmp.rgba[m, 1] = rgb[1]
            tmp.rgba[m, 2] = rgb[2]
            tmp.rgba[m, 3] = 255
    layer.compose(tmp)
    ff = int(flat_fill) if flat_fill is not None else max(2, min(5, bw // 16))
    layer.flatten_base(mask, ramp, max_fill=ff)
    return mask


# ---------------------------------------------------------------------------
# R2 rock masses: plane-first shading, dark creases, chipped corners
# ---------------------------------------------------------------------------
def draw_rock_mass(
    layer: Layer,
    solid: Solid,
    ramp,
    box: tuple[int, int, int, int],
    rng: np.random.Generator,
    *,
    tone_bias: int = 0,
    fit_stretch: float = 64.0,
    pocks: Optional[int] = None,
    cracks: Optional[int] = None,
    chips: Optional[int] = None,
    highlights: bool = True,
) -> np.ndarray:
    """Draw one R2 rock mass into ``layer`` (in place) and return its pixel mask.

    Planes are lit with the shared top-left sun (deep / shadow / mid / hi /
    brightest), plane borders get a 1px darker crease, the brightest planes
    carry a few flat highlight patches, and pockmarks, chipped corners and
    hairline cracks are painted as hand-cut texture.  Sizes are fitted to the
    box with at most ``fit_stretch`` anisotropy so the drawn silhouette stays
    broken instead of boxing out to four hard edges.
    """
    bx, by, bw, bh = box
    bw = max(int(round(bw)), 4)
    bh = max(int(round(bh)), 4)
    bx, by = int(round(bx)), int(round(by))
    P, depth = project(solid.pts)
    mn, mx = P.min(axis=0), P.max(axis=0)
    span = np.maximum(mx - mn, 1e-6)
    sx0, sy0 = bw / span[0], bh / span[1]
    sx = min(sx0, sy0 * fit_stretch)
    sy = min(sy0, sx0 * fit_stretch)
    Q = np.empty_like(P)
    Q[:, 0] = bx + (bw - span[0] * sx) * 0.5 + (P[:, 0] - mn[0]) * sx
    Q[:, 1] = by + (bh - span[1] * sy) + (P[:, 1] - mn[1]) * sy
    center = solid.pts.mean(axis=0)
    infos = []
    for fi, f in enumerate(solid.faces):
        if len(f) < 3:
            continue
        v = solid.pts[f]
        n = _newell(v)
        fc = v.mean(axis=0)
        if float(n @ (fc - center)) < 0:
            n = -n
        if float(n @ VIEW) <= 0.02:
            continue
        infos.append((float(depth[f].mean()), fi, f, n))
    infos.sort(key=lambda q: q[0])
    H, W = layer.h, layer.w
    fid = np.full((H, W), -1, dtype=np.int16)
    mask = np.zeros((H, W), dtype=bool)
    tones: dict[int, int] = {}
    for k, (_, fi, f, n) in enumerate(infos):
        t = tone_r2(n, tone_bias)
        r = rng.random()
        if t in (2, 3) and r < 0.20:
            t += 1
        elif t in (1, 2, 3) and r > 0.82:
            t -= 1
        tones[fi] = max(0, min(4, t))
    for k, (_, fi, f, n) in enumerate(infos):
        poly = Q[f]
        x0 = max(0, int(math.floor(poly[:, 0].min())) - 1)
        x1 = min(W, int(math.ceil(poly[:, 0].max())) + 1)
        y0 = max(0, int(math.floor(poly[:, 1].min())) - 1)
        y1 = min(H, int(math.ceil(poly[:, 1].max())) + 1)
        if x1 <= x0 or y1 <= y0:
            continue
        m = _convex_mask(poly, x0, y0, x1, y1)
        if m is None:
            continue
        t = tones[fi]
        rgb = ramp.tone(t)
        sub = layer.rgba[y0:y1, x0:x1]
        sub[m, 0] = rgb[0]
        sub[m, 1] = rgb[1]
        sub[m, 2] = rgb[2]
        sub[m, 3] = 255
        layer.tone[y0:y1, x0:x1][m] = t
        layer.topness[y0:y1, x0:x1][m] = float(n[2])
        fid[y0:y1, x0:x1][m] = np.int16(k)
        mask[y0:y1, x0:x1] |= m
    if not mask.any():
        return mask
    area = int(mask.sum())
    ys_all, xs_all = np.nonzero(mask)
    y_min, y_max = int(ys_all.min()), int(ys_all.max())
    x_min, x_max = int(xs_all.min()), int(xs_all.max())
    rscale = max(0.55, min(1.5, min(bw, bh) / 46.0))

    # ---- chipped silhouette corners (angular bites, never round holes) ----
    if chips is None:
        chips = 1 if (area > 620 and rng.random() < 0.6) else 0
    for _ in range(int(chips)):
        er_all = erode4(mask)
        bnd = mask & ~er_all
        bys, bxs = np.nonzero(bnd)
        if bys.size == 0:
            break
        good = (bys > y_min + 0.06 * (y_max - y_min)) & (bys < y_min + 0.74 * (y_max - y_min))
        idx = np.nonzero(good)[0]
        if idx.size == 0:
            idx = np.arange(bys.size)
        pick = int(rng.integers(0, idx.size))
        py, px = int(bys[idx[pick]]), int(bxs[idx[pick]])
        cy, cx = float(ys_all.mean()), float(xs_all.mean())
        ix, iy = cx - px, cy - py
        il = math.hypot(ix, iy)
        if il < 1e-3:
            continue
        ix, iy = ix / il, iy / il
        tx, ty = -iy, ix
        half_w = float(rng.uniform(2.2, 4.4)) * rscale
        dep = float(rng.uniform(2.0, 4.2)) * rscale
        poly = [(px + tx * half_w, py + ty * half_w),
                (px - tx * half_w, py - ty * half_w),
                (px + ix * dep, py + iy * dep)]
        x0 = max(0, int(math.floor(min(p[0] for p in poly))) - 1)
        x1 = min(W, int(math.ceil(max(p[0] for p in poly))) + 1)
        y0 = max(0, int(math.floor(min(p[1] for p in poly))) - 1)
        y1 = min(H, int(math.ceil(max(p[1] for p in poly))) + 1)
        if x1 <= x0 or y1 <= y0:
            continue
        m = _convex_mask(np.array(poly, dtype=float), x0, y0, x1, y1)
        if m is None:
            continue
        cut = np.zeros((H, W), dtype=bool)
        cut[y0:y1, x0:x1] = m
        cut &= mask
        ncut = int(cut.sum())
        if ncut < max(3, int(3 * rscale)) or ncut > area * 0.16:
            continue
        if int(np.nonzero(cut)[0].max()) > y_max - max(2, int(3 * rscale)):
            continue
        mask &= ~cut
        layer.rgba[cut] = 0
        layer.tone[cut] = -1
        layer.topness[cut] = -1.0
        fid[cut] = -1
    if not mask.any():
        return mask
    area = int(mask.sum())

    # ---- dark creases where two differently-lit planes meet ----
    tt = layer.tone.astype(np.int16)
    crease = np.zeros((H, W), dtype=bool)
    for dy, dx in ((0, 1), (1, 0)):
        fb = shift_int(fid, dy, dx, fill=-9)
        tb = shift_int(tt, dy, dx, fill=99)
        crease |= (
            mask & shift_bool(mask, dy, dx, False) & (fid != fb) & (fb != -9)
            & (tt > tb) & (tt >= 1) & (tt <= 4)
        )
    if crease.any():
        ct = tt[crease]
        for t in range(1, 5):
            mm = crease & (tt == t)
            if mm.any():
                rgb = ramp.tone(t - 1)
                layer.rgba[mm, 0] = rgb[0]
                layer.rgba[mm, 1] = rgb[1]
                layer.rgba[mm, 2] = rgb[2]
                layer.rgba[mm, 3] = 255
                layer.tone[mm] = t - 1
        layer.topness[crease] = -1.0

    # ---- flat highlight patches on the sun-facing planes ----
    if highlights:
        hl = lighten(ramp.bevel, 0.45)
        hc = tuple(int(v) for v in hl)
        up_s = shift_bool(mask, 1, 0, False)
        left_s = shift_bool(mask, 0, 1, False)
        rim = mask & (layer.tone >= 3) & (~up_s | ~left_s)
        ys, xs = np.nonzero(rim)
        for yy in np.unique(ys):
            row = np.nonzero(rim[yy])[0]
            if row.size == 0:
                continue
            splits = np.split(row, np.where(np.diff(row) > 1)[0] + 1)
            for run in splits:
                if run.size < 2 or rng.random() < 0.22:
                    continue
                l = max(1, int(round(run.size * float(rng.uniform(0.35, 0.72)))))
                s0 = int(rng.integers(0, run.size - l + 1))
                seg = run[s0:s0 + l]
                layer.rgba[yy, seg, 0] = hc[0]
                layer.rgba[yy, seg, 1] = hc[1]
                layer.rgba[yy, seg, 2] = hc[2]
                layer.rgba[yy, seg, 3] = 255
                layer.tone[yy, seg] = 5
        er_hi = erode4(mask)
        cand = np.nonzero(mask & (layer.tone == 3))
        if cand[0].size:
            nfl = int(cand[0].size / 190.0)
            for _ in range(nfl):
                i = int(rng.integers(0, cand[0].size))
                yy, xx = int(cand[0][i]), int(cand[1][i])
                if not (3 <= xx < W - 3 and 3 <= yy < H - 3):
                    continue
                if not (er_hi[yy, xx] and er_hi[yy - 1, xx + 1]):
                    continue
                rgb = ramp.bevel
                layer.rgba[yy, xx:xx + 2, 0] = rgb[0]
                layer.rgba[yy, xx:xx + 2, 1] = rgb[1]
                layer.rgba[yy, xx:xx + 2, 2] = rgb[2]
                layer.rgba[yy, xx:xx + 2, 3] = 255
                layer.tone[yy, xx:xx + 2] = 4
                if rng.random() < 0.5:
                    layer.rgba[yy - 1, xx, 0] = hc[0]
                    layer.rgba[yy - 1, xx, 1] = hc[1]
                    layer.rgba[yy - 1, xx, 2] = hc[2]
                    layer.rgba[yy - 1, xx, 3] = 255
                    layer.tone[yy - 1, xx] = 5

    # ---- pockmarks: tiny dark dimples (light rim on their shadow side) ----
    if pocks is None:
        pocks = int(round(min(20.0, max(2.0, area / 105.0))))
    er1 = erode4(mask)
    inner = np.nonzero(er1)
    if inner[0].size:
        for _ in range(max(0, int(pocks))):
            i = int(rng.integers(0, inner[0].size))
            yy, xx = int(inner[0][i]), int(inner[1][i])
            t = int(layer.tone[yy, xx])
            if t < 0 or t > 4:
                continue
            dark = ramp.tone(t - 1) if t >= 1 else darken(ramp.deep, 0.22)
            lite = ramp.tone(min(4, t + 1))
            layer.rgba[yy, xx, 0] = dark[0]
            layer.rgba[yy, xx, 1] = dark[1]
            layer.rgba[yy, xx, 2] = dark[2]
            layer.rgba[yy, xx, 3] = 255
            layer.tone[yy, xx] = max(0, t - 1)
            if rng.random() < 0.55 and xx + 1 < W and er1[yy, xx + 1] and layer.tone[yy, xx + 1] >= 1:
                layer.rgba[yy, xx + 1, 0] = lite[0]
                layer.rgba[yy, xx + 1, 1] = lite[1]
                layer.rgba[yy, xx + 1, 2] = lite[2]
                layer.rgba[yy, xx + 1, 3] = 255
                layer.tone[yy, xx + 1] = min(4, t + 1)
            elif rng.random() < 0.5 and xx + 1 < W and er1[yy, xx + 1]:
                layer.rgba[yy, xx + 1, 0] = dark[0]
                layer.rgba[yy, xx + 1, 1] = dark[1]
                layer.rgba[yy, xx + 1, 2] = dark[2]
                layer.rgba[yy, xx + 1, 3] = 255
                layer.tone[yy, xx + 1] = max(0, t - 1)
    # ---- hairline cracks (deep line + one lit lip pixel at the top) ----
    if cracks is None:
        cracks = 1 if (area > 480 and rng.random() < 0.72) else 0
        if area > 2400 and rng.random() < 0.5:
            cracks += 1
    crack_col = darken(ramp.deep, 0.25)
    for _ in range(int(cracks)):
        xs_pick = int(rng.integers(x_min + max(1, int(0.18 * (x_max - x_min))),
                                   max(x_min + 2, x_min + int(0.76 * (x_max - x_min)))))
        col = np.nonzero(mask[: min(H, y_max + 1), xs_pick])[0]
        if col.size == 0:
            continue
        yy = int(col[0]) + int(rng.integers(1, 4))
        xx = xs_pick
        ln = int(rng.integers(max(3, bh // 6), max(4, int(bh / 2.5))))
        for k in range(ln):
            if not (0 <= yy < H and 0 <= xx < W and mask[yy, xx]):
                break
            layer.rgba[yy, xx, 0] = crack_col[0]
            layer.rgba[yy, xx, 1] = crack_col[1]
            layer.rgba[yy, xx, 2] = crack_col[2]
            layer.rgba[yy, xx, 3] = 255
            layer.tone[yy, xx] = 0
            if k == 0 and xx - 1 >= 0 and mask[yy, xx - 1] and 0 <= layer.tone[yy, xx - 1] < 4:
                b = int(layer.tone[yy, xx - 1])
                lc = ramp.tone(min(4, b + 1))
                layer.rgba[yy, xx - 1, 0] = lc[0]
                layer.rgba[yy, xx - 1, 1] = lc[1]
                layer.rgba[yy, xx - 1, 2] = lc[2]
                layer.tone[yy, xx - 1] = min(4, b + 1)
            if rng.random() < 0.45:
                xx += int(rng.integers(-1, 2))
            yy += 1
    return mask


def scatter_leaves(
    layer: Layer,
    rng: np.random.Generator,
    caps: Sequence[Cap],
    *,
    x0: int,
    x1: int,
    y0: int,
    y1: int,
    count: int,
    tries: int = 40,
    only_tones: Optional[tuple[int, ...]] = None,
    min_top: float = 0.45,
) -> int:
    """Scatter chunky leaves on upward-facing rock pixels within a box."""
    placed = 0
    for _ in range(tries):
        if placed >= count:
            break
        x = int(rng.integers(max(0, x0), max(1, x1 - 2)))
        y = int(rng.integers(max(0, y0), max(1, y1 - 1)))
        if not (0 <= x < layer.w and 0 <= y < layer.h):
            continue
        tone_ok = layer.tone[y, x] >= 3 if only_tones is None else (layer.tone[y, x] in only_tones)
        if not tone_ok or layer.topness[y, x] < min_top:
            continue
        cap = caps[int(rng.integers(0, len(caps)))]
        if stamp_leaf(layer, rng, cap, x, y, min_top=min_top):
            placed += 1
    return placed


def paint_crack(
    layer: Layer,
    rng: np.random.Generator,
    ramp,
    x: int,
    y: int,
    length: int,
    *,
    highlight: bool = True,
    branch: bool = False,
    wide: bool = False,
    deep_extra: float = 0.15,
) -> None:
    """Crisp 1px fracture in the ramp deep tone with sun-side lip highlight."""
    tt = layer.tone.copy()
    crack_col = darken(ramp.deep, deep_extra)
    pts: list[tuple[int, int]] = []
    cx = int(x)
    row_dir = 0
    for i in range(int(length)):
        cy = int(y) + i
        if not (0 <= cx < layer.w and 0 <= cy < layer.h):
            break
        if layer.rgba[cy, cx, 3] != 255:
            break
        pts.append((cx, cy))
        # wobble in small runs
        if rng.random() < 0.34:
            row_dir = int(rng.integers(-1, 2))
        nx = cx + row_dir
        if 0 <= nx < layer.w and layer.rgba[cy, nx, 3] == 255:
            cx = nx
    if branch and len(pts) >= 3:
        bx, by = pts[len(pts) // 2]
        for k in range(1, 4):
            xx = bx + k
            yy = by + k
            if 0 <= xx < layer.w and 0 <= yy < layer.h and layer.rgba[yy, xx, 3] == 255 and tt[yy, xx] >= 0:
                pts.append((xx, yy))
    pset = set(pts)
    for (cx, cy) in pts:
        layer.rgba[cy, cx] = (crack_col[0], crack_col[1], crack_col[2], 255)
        layer.tone[cy, cx] = -1
    if highlight:
        for (cx, cy) in pts:
            for hx, hy in ((cx - 1, cy), (cx, cy - 1)):
                if (hx, hy) in pset or not (0 <= hx < layer.w and 0 <= hy < layer.h):
                    continue
                if layer.rgba[hy, hx, 3] != 255:
                    continue
                base = int(tt[hy, hx])
                if 0 <= base <= 2:
                    col = ramp.tone(min(3, base + 1 + (1 if base == 2 else 0)))
                    layer.rgba[hy, hx] = (col[0], col[1], col[2], 255)
                    layer.tone[hy, hx] = -1
                    break
    if wide:
        for (cx, cy) in pts[: max(1, len(pts) // 2)]:
            xx = cx + 1
            if 0 <= xx < layer.w and layer.rgba[cy, xx, 3] == 255 and (xx, cy) not in pset:
                layer.rgba[cy, xx] = (crack_col[0], crack_col[1], crack_col[2], 255)
                layer.tone[cy, xx] = -1


def paint_strata_bands(
    layer: Layer,
    ramp,
    *,
    x0: int,
    x1: int,
    y0: int,
    y1: int,
    band_h: int = 6,
    slope: float = 0.07,
    pattern: Sequence[int] = (0, -1, 1, 0, -1),
    seam: bool = True,
    lip_highlight: bool = True,
    skip_top_tones: bool = True,
) -> None:
    """Sedimentary banding clipped to side faces (tone-shift bands + dark seam + lit lip)."""
    H, W = layer.h, layer.w
    cxm = (x0 + x1) / 2.0
    xa, xb = max(0, x0), min(W, x1)
    ya, yb = max(0, y0), min(H, y1)
    if xb <= xa or yb <= ya:
        return
    for x in range(xa, xb):
        basef = ya + slope * (x - cxm)
        # recolour bands
        for y in range(ya, yb):
            if layer.rgba[y, x, 3] != 255:
                continue
            t = int(layer.tone[y, x])
            if t < 0 or t > 3:
                continue
            if skip_top_tones and t == 3:
                continue
            k = int(math.floor((y - basef) / band_h))
            shift = int(pattern[k % len(pattern)])
            nt = max(0, min(3, t + shift))
            col = ramp.tone(nt)
            layer.rgba[y, x] = (col[0], col[1], col[2], 255)
            layer.tone[y, x] = nt
        if not seam:
            continue
        # seams at band tops
        k0 = int(math.floor((ya - basef) / band_h))
        k1 = int(math.floor((yb - 1 - basef) / band_h))
        for k in range(k0, k1 + 1):
            ys = int(round(basef + band_h * k))
            if not (ya <= ys < yb):
                continue
            if layer.rgba[ys, x, 3] != 255:
                continue
            t = int(layer.tone[ys, x])
            if t < 0 or (skip_top_tones and t >= 3):
                continue
            layer.rgba[ys, x] = (ramp.deep[0], ramp.deep[1], ramp.deep[2], 255)
            layer.tone[ys, x] = 0
            if lip_highlight and ys - 1 >= ya and layer.rgba[ys - 1, x, 3] == 255:
                tu = int(layer.tone[ys - 1, x])
                if tu in (1, 2):
                    col = ramp.tone(min(3, tu + 1))
                    layer.rgba[ys - 1, x] = (col[0], col[1], col[2], 255)
                    layer.tone[ys - 1, x] = -1


def grass_tuft(
    layer: Layer,
    rng: np.random.Generator,
    cap: Cap,
    x: float,
    y: float,
    *,
    blades: int = 4,
    height: int = 5,
    spread: int = 3,
    lean: float = 0.0,
    allow_outside: bool = True,
) -> None:
    """Fanned grass blades rising from (x, y): 2-tone blades + bright tips."""
    yb = int(round(y))
    xb = int(round(x))
    n = max(2, int(blades))
    offs = np.linspace(-float(spread), float(spread), n)
    for i, off in enumerate(offs):
        bx = xb + int(round(off + float(rng.uniform(-0.5, 0.5))))
        bh = max(2, int(round(height * (0.7 + 0.45 * float(rng.random())))))
        if abs(off) < 0.01:
            dirn = 0.0
        else:
            dirn = 1.0 if off > 0 else -1.0
        l = lean * 0.5 + dirn * (0.55 + 0.55 * float(rng.random())) + float(rng.uniform(-0.3, 0.3))
        for j in range(bh):
            t = j / max(1, bh - 1)
            yy = yb - j
            xx = int(round(bx + l * (t ** 1.3) * (1.2 + 0.4 * t)))
            if not (0 <= xx < layer.w and 0 <= yy < layer.h):
                continue
            if not allow_outside and layer.rgba[yy, xx, 3] != 255:
                continue
            if j == bh - 1:
                col = cap.hi
            elif j >= bh - 2:
                col = cap.mid
            elif j <= 1:
                col = cap.shadow
            else:
                col = cap.mid if (i % 2 == 0) else cap.shadow
            layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
            layer.tone[yy, xx] = -1
    # tiny base clump
    for dx in (-1, 0, 1):
        if rng.random() < 0.75:
            xx = xb + dx
            if 0 <= xx < layer.w and 0 <= yb < layer.h:
                layer.rgba[yb, xx] = (*cap.shadow, 255)
                layer.tone[yb, xx] = -1


def vine_strand(
    layer: Layer,
    rng: np.random.Generator,
    cap: Cap,
    x: int,
    y0: int,
    length: int,
    *,
    leaves: bool = True,
    sway: float = 0.35,
) -> None:
    """Hanging vine: 2px stem (mid + dark flank) with alternating chunky leaves."""
    cx = int(x)
    for i in range(int(length)):
        yy = int(y0) + i
        if not (0 <= yy < layer.h):
            break
        if i > 0 and i % 5 == 0 and rng.random() < 0.55:
            cx += int(rng.integers(-1, 2))
        if not (0 <= cx < layer.w):
            break
        # stem: lit pixel + dark flank (skip transparent above the top, allow air)
        layer.rgba[yy, cx] = (*cap.mid, 255)
        layer.tone[yy, cx] = -1
        if cx + 1 < layer.w:
            layer.rgba[yy, cx + 1] = (*cap.shadow, 255)
            layer.tone[yy, cx + 1] = -1
        if leaves and i % 4 == 2:
            side = 1 if ((i // 4) % 2 == 0) else -1
            lx = cx + (1 if side > 0 else -2)
            if 0 <= lx < layer.w - 1:
                # 2x2 chunky leaf
                lx2 = min(layer.w - 1, lx + 1)
                layer.rgba[yy, lx] = (*cap.hi, 255)
                layer.rgba[yy, lx2] = (*cap.mid, 255)
                if yy + 1 < layer.h:
                    layer.rgba[yy + 1, lx] = (*cap.mid, 255)
                    layer.rgba[yy + 1, lx2] = (*cap.shadow, 255)
                layer.tone[yy, lx] = -1
                layer.tone[yy, lx2] = -1
                if yy + 1 < layer.h:
                    layer.tone[yy + 1, lx] = -1
                    layer.tone[yy + 1, lx2] = -1
        if i == int(length) - 1:
            # leaf tip
            if 0 <= cx < layer.w - 1:
                layer.rgba[yy, cx] = (*cap.hi, 255)
                layer.rgba[yy, cx + 1] = (*cap.mid, 255)


# ---------------------------------------------------------------------------
# finalisation: outline, crop, contact shadow band
# ---------------------------------------------------------------------------
def finalize(
    layer: Layer,
    *,
    bo: int,
    outline_rgb: RGB,
    shadow_rgb: RGB = SHADOW_RGB,
    shadow_span: float = 0.5,
    shadow_min_rows: int = 2,
) -> tuple[Image.Image, dict]:
    """Wrap silhouette in 1px outline, crop, add soft contact shadow rows."""
    solid = layer.solid
    if not solid.any():
        raise ValueError("empty layer")
    ring = dilate4(solid) & ~solid
    layer.fill_mask(ring, outline_rgb)
    # R2: heavier bottom-right outline (one extra pixel below / right of the ring)
    dark_ol = darken(outline_rgb, 0.30)
    ring2 = dilate4(ring) & ~solid & ~ring
    ring2 &= shift_bool(ring, 1, 0, False) | shift_bool(ring, 0, 1, False) | shift_bool(ring, 1, 1, False)
    layer.fill_mask(ring2, dark_ol)
    allm = solid | ring | ring2
    ys, xs = np.nonzero(allm)
    y0, y1, x0, x1 = int(ys.min()), int(ys.max()) + 1, int(xs.min()), int(xs.max()) + 1
    art = layer.rgba[y0:y1, x0:x1].copy()
    solid_c = solid[y0:y1, x0:x1]
    h_art, w_art = art.shape[:2]
    # footprint of the lowest art rows (solid rock, not outline)
    low_rows = solid_c[max(0, h_art - 4):h_art]
    cys, cxs = np.nonzero(low_rows)
    if cxs.size == 0:
        cxs = np.nonzero(solid_c[h_art - 1])[0]
    fx0, fx1 = float(cxs.min()), float(cxs.max()) + 1.0
    fcx = (fx0 + fx1) / 2.0
    fspan = max(4.0, fx1 - fx0)
    bo = max(2, int(bo))
    # keep the soft shadow inside the art width so sprite size stays predictable
    W = w_art
    H = h_art + bo
    out = np.zeros((H, W, 4), dtype=np.uint8)
    ax = 0
    out[0:h_art, ax:ax + w_art] = art
    cx = ax + fcx
    rx = min(fspan * shadow_span + 1.1, W * 0.5 - 0.25)
    ys_s = np.arange(h_art, H, dtype=float) + 0.5
    xs_s = np.arange(W, dtype=float) + 0.5
    U = (xs_s[None, :] - cx) / max(rx, 1.0)
    V = (ys_s[:, None] - (h_art - 0.15)) / (bo + 0.55)
    D = U * U + (V * 0.88) ** 2
    alpha = np.zeros_like(D)
    alpha[D <= 0.36] = 124
    alpha[(D > 0.36) & (D <= 0.68)] = 80
    alpha[(D > 0.68) & (D <= 1.0)] = 44
    band = out[h_art:H]
    free = band[..., 3] == 0
    a = np.round(alpha).astype(np.uint8) * free
    sm = (a > 0) & free
    band[..., 0] = np.where(sm, shadow_rgb[0], band[..., 0])
    band[..., 1] = np.where(sm, shadow_rgb[1], band[..., 1])
    band[..., 2] = np.where(sm, shadow_rgb[2], band[..., 2])
    band[..., 3] = np.where(sm, a, band[..., 3])
    img = Image.fromarray(out, "RGBA")
    meta = {
        "w": W, "h": H, "base_offset_y": bo,
        "art_w": w_art, "art_h": h_art,
        "shadow_rows": bo,
        "content_px": int(solid.sum()),
    }
    return img, meta
