"""R2 formation builder: layered R2 rock masses + detail ops.

Spec format
-----------
``{"pieces": [piece, ...], "ops": [op, ...]}``

* A **piece** is one faceted solid: box centre ``dx`` / bottom ``dy`` relative
  to the sprite base anchor, ``w``/``h``, solid ``kind`` + shape params,
  ``ramp`` key, optional ``sep`` (1px crease over what is already drawn),
  ``strata`` / ``carve`` / ``cap`` passes, and piece-local ``ops`` (anchored to
  the piece's bottom-centre).
* **Ops** are pixel passes relative to their anchor: grass, patch, leaves,
  crack, vine, crystal, vein, lava_crack, geode, pool, runes, driftwood,
  dust, barnacles, kelp, flower.

Every family below returns such a spec; ``build_spec`` renders it.
"""

from __future__ import annotations

import math
from typing import Any, Iterable, Optional, Sequence

import numpy as np

from palettes_r1 import (
    BARK_DRIFT,
    BASALT,
    BASALT_LIGHT,
    CRYSTAL_RAMPS,
    GLOBAL_CAPS,
    LAVA_GLOW,
    ORE_RAMPS,
    RAMPS_BY_NAME,
    RUNESTONE_GLOW,
    Cap,
    CrystalRamp,
    Ramp,
    RGB,
    darken,
    lighten,
    mix,
)
import r1_engine as E
from r1_engine import Layer, dilate4, shift_bool

CANVAS_W, CANVAS_H = 200, 192
CX, BY = 100, 178

# ---------------------------------------------------------------------------
# resolution helpers
# ---------------------------------------------------------------------------
def resolve_ramp(st, name) -> Ramp:
    if isinstance(name, Ramp):
        return name
    if name is None or name == "base":
        return st.base
    if name == "alt":
        return st.alt
    if name == "dark":
        return st.dark
    if name in RAMPS_BY_NAME:
        return RAMPS_BY_NAME[name]
    raise KeyError(f"unknown ramp {name!r}")


def resolve_cap(st, name) -> Cap:
    if isinstance(name, Cap):
        return name
    if name in st.caps:
        return st.caps[name]
    if name in GLOBAL_CAPS:
        return GLOBAL_CAPS[name]
    if name == "moss":
        return st.caps.get("moss") or GLOBAL_CAPS["moss_meadow"]
    if name == "grass":
        return st.caps.get("grass") or GLOBAL_CAPS["grass_meadow"]
    if name == "lichen":
        return st.caps.get("lichen") or GLOBAL_CAPS["lichen_highland"]
    raise KeyError(f"unknown cap {name!r}")


# ---------------------------------------------------------------------------
# geometry helpers
# ---------------------------------------------------------------------------
def _line_pixels(p0, p1) -> list[tuple[int, int]]:
    x0, y0 = int(round(p0[0])), int(round(p0[1]))
    x1, y1 = int(round(p1[0])), int(round(p1[1]))
    dx, dy = abs(x1 - x0), abs(y1 - y0)
    sx = 1 if x0 < x1 else -1
    sy = 1 if y0 < y1 else -1
    err = dx - dy
    out: list[tuple[int, int]] = []
    while True:
        out.append((x0, y0))
        if x0 == x1 and y0 == y1:
            break
        e2 = 2 * err
        if e2 > -dy:
            err -= dy
            x0 += sx
        if e2 < dx:
            err += dx
            y0 += sy
    return out


def walk_polyline(pts: Sequence[Sequence[float]]) -> list[tuple[int, int]]:
    out: list[tuple[int, int]] = []
    for i in range(len(pts) - 1):
        seg = _line_pixels(pts[i], pts[i + 1])
        if out and seg and out[-1] == seg[0]:
            seg = seg[1:]
        out.extend(seg)
    return out


def _solid(layer: Layer, x: int, y: int) -> bool:
    return 0 <= x < layer.w and 0 <= y < layer.h and layer.rgba[y, x, 3] == 255


def _paint(layer: Layer, x: int, y: int, rgb: RGB, *, force: bool = False) -> bool:
    if not (0 <= x < layer.w and 0 <= y < layer.h):
        return False
    if not force and layer.rgba[y, x, 3] != 255:
        return False
    layer.rgba[y, x] = (rgb[0], rgb[1], rgb[2], 255)
    layer.tone[y, x] = -1
    return True


# ---------------------------------------------------------------------------
# piece-level passes
# ---------------------------------------------------------------------------
def cap_for_box(
    layer: Layer, cap: Cap, box: tuple[int, int, int, int], rng: np.random.Generator,
    *, inset: float = 0.08, core: int = 6, drips: int = 2, hi_frac: float = 0.36,
    lip_frac: float = 0.72, plateau: float = 0.22, under_deep: bool = True,
    y_pad: int = 1,
) -> Optional[np.ndarray]:
    x0, y0, w, h = box
    xa = int(x0 + w * inset)
    xb = int(x0 + w * (1.0 - inset))
    ylo = max(0, int(y0) - y_pad)
    yhi = int(y0 + h) + 2
    xs: list[int] = []
    for x in range(max(0, xa), min(layer.w, xb)):
        col = np.nonzero(layer.rgba[: min(layer.h, yhi + 1), x, 3] == 255)[0]
        if col.size and ylo <= col[0] <= yhi:
            xs.append(x)
    if len(xs) < 4:
        return None
    return E.apply_cap(
        layer, cap, xa=min(xs), xb=max(xs) + 1, rng=rng, core=core, drips=drips,
        hi_frac=hi_frac, lip_frac=lip_frac, plateau=plateau, under_deep=under_deep, y_limit=yhi,
    )


def cap_for_rect(
    layer: Layer, cap: Cap, box: tuple[int, int, int, int], rng: np.random.Generator,
    *, inset: float = 0.06, core: int = 6, drips: int = 2, hi_frac: float = 0.36,
    lip_frac: float = 0.72, plateau: float = 0.36, under_deep: bool = True, y_pad: int = 2,
) -> Optional[np.ndarray]:
    """Cap a rounded boulder/slab: use the columns whose top silhouette is this piece."""
    x0, y0, w, h = box
    xa = int(x0 + w * inset)
    xb = int(x0 + w * (1.0 - inset))
    ylo = max(0, int(y0) - y_pad)
    yhi = int(y0 + h) + 2
    xs: list[int] = []
    for x in range(max(0, xa), min(layer.w, xb)):
        col = np.nonzero(layer.rgba[: min(layer.h, yhi + 1), x, 3] == 255)[0]
        if col.size and ylo <= col[0] <= yhi:
            xs.append(x)
    if len(xs) < 4:
        return None
    return E.apply_cap(
        layer, cap, xa=min(xs), xb=max(xs) + 1, rng=rng, core=core, drips=drips,
        hi_frac=hi_frac, lip_frac=lip_frac, plateau=plateau, under_deep=under_deep, y_limit=yhi,
    )


def carve_cleft(
    layer: Layer, ramp: Ramp, cx: float, top_y: float, bottom_y: float,
    top_w: float, bottom_w: float, rng: np.random.Generator, wobble: float = 1.0,
) -> None:
    """Cut a deep dark split into a rock face (never punches alpha)."""
    H, W = layer.h, layer.w
    top_y = max(0, int(round(top_y)))
    bottom_y = min(H - 2, int(round(bottom_y)))
    if bottom_y <= top_y + 2:
        return
    phase = float(rng.uniform(0.0, math.tau))
    core_col = ramp.outline
    edge_col = darken(ramp.deep, 0.20)
    for y in range(top_y, bottom_y + 1):
        t = (y - top_y) / max(1, bottom_y - top_y)
        half = (top_w + (bottom_w - top_w) * t) / 2.0
        off = int(round(math.sin(phase + t * 6.5) * wobble * (1.0 - 0.5 * t))) + int(round((t - 0.5) * 0.8))
        c = cx + off
        xl = int(math.floor(c - half + 0.25))
        xr = int(math.ceil(c + half - 0.25))
        for x in range(xl, xr + 1):
            if not _solid(layer, x, y) or layer.tone[y, x] < 0:
                continue
            inner = abs(x - c) <= max(0.5, half - 1.15)
            col = core_col if inner else edge_col
            layer.rgba[y, x] = (col[0], col[1], col[2], 255)
            layer.tone[y, x] = -1
        # lit left rim, dark lower-right rim
        if _solid(layer, xl - 1, y) and layer.tone[y, xl - 1] >= 0:
            base = int(layer.tone[y, xl - 1])
            col = ramp.bevel if base >= 3 else ramp.tone(min(3, base + 2))
            layer.rgba[y, xl - 1] = (col[0], col[1], col[2], 255)
            layer.tone[y, xl - 1] = -1
        if _solid(layer, xr + 1, y) and layer.tone[y, xr + 1] >= 0:
            layer.rgba[y, xr + 1] = (edge_col[0], edge_col[1], edge_col[2], 255)
            layer.tone[y, xr + 1] = -1


def stamp_piece(
    layer: Layer, rng: np.random.Generator, st, pc: dict[str, Any], px: float, py: float,
    prev_outline: Optional[RGB] = None,
) -> tuple[np.ndarray, Ramp, tuple[int, int, int, int]]:
    w, h = int(pc["w"]), int(pc["h"])
    box = (int(round(px - w / 2.0)), int(round(py - h)), w, h)
    ramp = resolve_ramp(st, pc.get("ramp", "base"))
    solid = E.make_solid(
        rng, pc.get("kind", "dodeca"),
        aspect=pc.get("aspect", (1.0, 0.82, 0.82)),
        jitter=pc.get("jitter", 0.11),
        top_scale=pc.get("top_scale"),
        top_shift=pc.get("top_shift", (0.0, 0.0)),
        yaw=pc.get("yaw"),
        lean=pc.get("lean", 0.0),
        tilt=pc.get("tilt", 0.0),
        rng_side=pc.get("rng_side", 0.0),
        r1=pc.get("r1", 1.0),
    )
    sep_sel = pc.get("sep", False)
    sep = None
    if sep_sel is True:
        # R2: occlusion between overlapping masses is a deep stone crease, not a
        # near-black cut-out ring (reads as one sculpted formation).
        sep = darken(ramp.deep, 0.22)
    elif sep_sel == "deep":
        sep = ramp.deep
    elif sep_sel == "outline":
        sep = darken(ramp.deep, 0.22)
    elif isinstance(sep_sel, tuple):
        sep = sep_sel
    auto_fill = max(3, min(16, int(round(h * 0.11))))
    mask = E.stamp_mass(
        layer, solid, ramp, box,
        bevel=pc.get("bevel", True), flat_base=pc.get("flat", True),
        flat_fill=int(pc.get("flat_fill", auto_fill)),
        tone_bias=pc.get("tone_bias", 0), sep=sep, outline=pc.get("outline"),
        bevel_style=pc.get("bevel_style", "ridge"),
        rng=rng, pocks=pc.get("pocks"), cracks=pc.get("cracks"), chips=pc.get("chips"),
    )
    if "strata" in pc:
        sd = pc["strata"]
        sx0 = box[0] + int(sd.get("fx0", 0.0) * w)
        sx1 = box[0] + int(sd.get("fx1", 1.0) * w)
        sy0 = box[1] + int(sd.get("fy0", 0.30) * h)
        sy1 = box[1] + int(sd.get("fy1", 1.0) * h)
        E.paint_strata_bands(
            layer, ramp, x0=sx0, x1=sx1, y0=sy0, y1=sy1,
            band_h=sd.get("band_h", 6), slope=sd.get("slope", 0.06),
            pattern=tuple(sd.get("pattern", (0, -1, 1, 0, -1))),
            seam=sd.get("seam", True), lip_highlight=sd.get("lip", True),
            skip_top_tones=sd.get("skip_top", True),
        )
    if "carve" in pc:
        cd = pc["carve"]
        carve_cleft(
            layer, ramp, box[0] + cd.get("fx", 0.5) * w,
            box[1] + cd.get("fy0", 0.03) * h, box[1] + cd.get("fy1", 0.62) * h,
            cd.get("top_w", 5), cd.get("bottom_w", 1), rng, wobble=cd.get("wob", 1.0),
        )
    if pc.get("glint"):
        gd = pc["glint"]
        add_glints(layer, mask, gd.get("color", (255, 255, 255)), rng, gd.get("count", 2),
                   box=box, min_tone=gd.get("min_tone", 3))
    if "cap" in pc:
        cd = pc["cap"]
        cap = resolve_cap(st, cd.get("name", "moss"))
        cap_for_box(
            layer, cap, box, rng, inset=cd.get("inset", 0.08), core=cd.get("core", 6),
            drips=cd.get("drips", 2), hi_frac=cd.get("hi_frac", 0.36),
            lip_frac=cd.get("lip_frac", 0.72), plateau=cd.get("plateau", 0.22),
        )
    return mask, ramp, box


# ---------------------------------------------------------------------------
# pixel ops: glints, veins, lava, geodes, pools, runes, driftwood, critters
# ---------------------------------------------------------------------------
def add_glints(
    layer: Layer, mask: np.ndarray, rgb: RGB, rng: np.random.Generator, count: int = 2,
    *, box: Optional[tuple[int, int, int, int]] = None, min_tone: int = 3,
) -> None:
    region = mask & (layer.tone >= min_tone) & layer.solid
    if box is not None:
        x0, y0, w, h = box
        clip = np.zeros_like(region)
        clip[max(0, y0): max(0, y0 + h), max(0, x0): max(0, x0 + w)] = True
        region &= clip
    ys, xs = np.nonzero(region)
    if ys.size == 0:
        return
    picks = rng.choice(ys.size, size=min(count, ys.size), replace=False)
    for p in picks:
        layer.rgba[ys[p], xs[p]] = (rgb[0], rgb[1], rgb[2], 255)


def paint_vein(
    layer: Layer, rng: np.random.Generator, host_ramp: Ramp, ore_ramp: Ramp,
    pts: Sequence[Sequence[float]], *, width: int = 2, glints: int = 4,
    patina: Optional[Cap] = None, patina_px: int = 0,
) -> None:
    """Chunky ore seam: dark fissure groove, 2px metallic vein, nuggets, glints."""
    pix = walk_polyline(pts)
    if len(pix) < 2:
        return
    H, W = layer.h, layer.w
    groove = darken(host_ramp.deep, 0.40)
    fissure: set[tuple[int, int]] = set()
    for (x, y) in pix:
        for ox, oy in ((0, 0), (1, 0), (0, 1)):
            xx, yy = x + ox, y + oy
            if _solid(layer, xx, yy) and layer.tone[yy, xx] >= 0:
                fissure.add((xx, yy))
    for (x, y) in fissure:
        layer.rgba[y, x] = (groove[0], groove[1], groove[2], 255)
        layer.tone[y, x] = -1
    n = len(pix)
    seam: list[tuple[int, int]] = []
    for i, (x, y) in enumerate(pix):
        if not _solid(layer, x, y):
            continue
        # chunky 2px seam for the first ~72%, tapered tail
        if i < int(n * 0.72):
            cells = [(x, y), (x + 1, y)] if (i % 3) else [(x, y), (x, y + 1)]
        else:
            cells = [(x, y)]
        for k, (cx, cy) in enumerate(cells):
            if not _solid(layer, cx, cy):
                continue
            if k == 0:
                col = ore_ramp.hi if (i % 4) in (0, 1) else ore_ramp.mid
                layer.rgba[cy, cx] = (col[0], col[1], col[2], 255)
                layer.tone[cy, cx] = -1
                seam.append((cx, cy))
            else:
                col = ore_ramp.mid if (i % 5) else ore_ramp.shadow
                layer.rgba[cy, cx] = (col[0], col[1], col[2], 255)
                layer.tone[cy, cx] = -1
    # embedded nuggets (2x2 clusters) along the seam
    for frac in (0.24, 0.52, 0.8):
        if frac >= 0.75 and n < 14:
            continue
        bx, by = pix[int(n * frac)]
        for dx, dy, key in ((0, 0, "hi"), (1, 0, "mid"), (0, 1, "mid"), (1, 1, "shadow")):
            cx, cy = bx + dx, by + dy
            if _solid(layer, cx, cy):
                col = getattr(ore_ramp, key)
                layer.rgba[cy, cx] = (col[0], col[1], col[2], 255)
                layer.tone[cy, cx] = -1
                if key == "hi":
                    seam.append((cx, cy))
    # bright glints on the seam
    if seam:
        for _ in range(min(glints, len(seam))):
            x, y = seam[int(rng.integers(0, len(seam)))]
            if _solid(layer, x, y):
                layer.rgba[y, x] = (*ore_ramp.bevel, 255)
                layer.tone[y, x] = -1
    if patina is not None and patina_px > 0:
        for _ in range(patina_px * 4):
            if patina_px <= 0:
                break
            x, y = pix[int(rng.integers(0, len(pix)))]
            xx = x + int(rng.integers(-3, 5))
            yy = y + int(rng.integers(-3, 4))
            if _solid(layer, xx, yy) and layer.tone[yy, xx] >= 0:
                col = patina.mid if rng.random() < 0.65 else patina.hi
                layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
                layer.tone[yy, xx] = -1
                patina_px -= 1


def paint_lava_paths(
    layer: Layer, rng: np.random.Generator, ramp: Ramp,
    paths: Sequence[Sequence[Sequence[float]]], *, width: int = 2, hot_frac: float = 0.5,
) -> None:
    """Glowing magma fissures: charred rim -> deep orange halo -> hot yellow core."""
    H, W = layer.h, layer.w
    for path in paths:
        pix = walk_polyline(path)
        if len(pix) < 2:
            continue
        n = len(pix)
        thick: list[tuple[int, int]] = []
        for i, (x, y) in enumerate(pix):
            thick.append((x, y))
            if width >= 2 and i < n * 0.9:
                thick.append((x + 1, y))
            if width >= 3 and i < n * 0.6:
                thick.append((x, y + 1))
        thick = list(dict.fromkeys(thick))
        tset = set(thick)
        # charred rim (1px around, only on untouched rock pixels)
        rim: set[tuple[int, int]] = set()
        for (x, y) in thick:
            for ox, oy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                q = (x + ox, y + oy)
                if q not in tset and _solid(layer, q[0], q[1]) and layer.tone[q[1], q[0]] >= 0:
                    rim.add(q)
        for (x, y) in rim:
            layer.rgba[y, x] = (*ramp.outline, 255)
            layer.tone[y, x] = -1
        # halo on widened pixels first
        for (x, y) in thick:
            if (x, y) in set(pix):
                continue
            if not _solid(layer, x, y):
                continue
            layer.rgba[y, x] = (*LAVA_GLOW.tone(1), 255)
            layer.tone[y, x] = -1
        # core line
        for i, (x, y) in enumerate(pix):
            if not _solid(layer, x, y):
                continue
            f = i / max(1, n - 1)
            if f < 0.22:
                col = LAVA_GLOW.tone(4)
            elif f < hot_frac:
                col = LAVA_GLOW.tone(3)
            elif f < 0.82:
                col = LAVA_GLOW.tone(2)
            else:
                col = LAVA_GLOW.tone(2) if i % 2 else LAVA_GLOW.tone(1)
            layer.rgba[y, x] = (col[0], col[1], col[2], 255)
            layer.tone[y, x] = -1
        # bright junction specks
        for _ in range(2):
            x, y = pix[int(rng.integers(0, max(1, n // 2)))]
            if _solid(layer, x, y):
                layer.rgba[y, x] = (*LAVA_GLOW.tone(4), 255)
        # a couple of embers
        for _ in range(2):
            x, y = pix[int(rng.integers(0, n))]
            ex, ey = x + int(rng.integers(-5, 6)), y + int(rng.integers(-4, 5))
            if _solid(layer, ex, ey) and layer.tone[ey, ex] >= 0:
                layer.rgba[ey, ex] = (*LAVA_GLOW.tone(2), 255)
                layer.tone[ey, ex] = -1


def paint_geode_mouth(
    layer: Layer, rng: np.random.Generator, cx: float, cy: float, rx: float, ry: float,
    host_ramp: Ramp, cr: CrystalRamp,
) -> bool:
    """Crystal-lined hollow: dark cavity, pale crystal rind, chunky inward teeth."""
    H, W = layer.h, layer.w
    ys, xs = np.mgrid[0:H, 0:W]
    u = (xs + 0.5 - cx) / rx
    v = (ys + 0.5 - cy) / ry
    r = np.sqrt(u * u + v * v)
    ang = np.arctan2(v, u)
    ph1, ph2 = float(rng.uniform(0, math.tau)), float(rng.uniform(0, math.tau))
    wob = 1.0 + 0.13 * np.sin(3 * ang + ph1) + 0.07 * np.sin(5 * ang + ph2)
    ok = layer.solid & (layer.tone >= 0)
    cav = (r <= wob * 0.94) & ok
    if cav.sum() < 18:
        return False
    outer = (r <= wob * 1.09 + 0.07) & ~cav & ok
    # rock rim: lit top-left, shaded underside
    oy, ox = np.nonzero(outer)
    for yy, xx in zip(oy, ox):
        uu = (xx + 0.5 - cx) / rx
        vv = (yy + 0.5 - cy) / ry
        s = uu * 0.55 + vv * 0.85
        if s > 0.30:
            col = host_ramp.deep
        elif s < -0.35:
            col = host_ramp.hi
        else:
            col = host_ramp.shadow
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        layer.tone[yy, xx] = -1
    # cavity: deep dark hollow
    cy_, cx_ = np.nonzero(cav)
    inner = darken(cr.deep, 0.62)
    inner2 = darken(cr.deep, 0.38)
    for yy, xx in zip(cy_, cx_):
        rr = r[yy, xx] / max(0.4, float(wob[yy, xx]))
        col = inner if rr < 0.62 else (inner2 if rr < 0.86 else darken(cr.deep, 0.16))
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        layer.tone[yy, xx] = -1
    # narrow crystal rind band hugging the wall (blue-shadowed, only lit side bright)
    rind = cav & (r >= wob * 0.86)
    ry_, rx_ = np.nonzero(rind)
    for yy, xx in zip(ry_, rx_):
        uu, vv = u[yy, xx], v[yy, xx]
        lit = (-uu * 0.55 - vv * 0.85)
        col = cr.mid if lit > 0.25 else cr.shadow
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
    # chunky teeth pointing inward from the wall (shorter, so the dark centre stays dark)
    n_teeth = max(7, int((rx + ry) * 0.62))
    painted = np.zeros((H, W), dtype=bool)
    for k in range(n_teeth):
        a = math.tau * k / n_teeth + float(rng.uniform(-0.18, 0.18))
        w0 = 1.0 + 0.13 * math.sin(3 * a + ph1) + 0.07 * math.sin(5 * a + ph2)
        t = float(rng.uniform(0.58, 0.80))
        base = (cx + math.cos(a) * rx * w0 * 0.96, cy + math.sin(a) * ry * w0 * 0.96)
        tip = (cx + math.cos(a) * rx * w0 * t, cy + math.sin(a) * ry * w0 * t)
        seg = _line_pixels(base, tip)
        for j, (sx, sy) in enumerate(seg):
            if not (0 <= sx < W and 0 <= sy < H) or not cav[sy, sx]:
                continue
            frac = j / max(1, len(seg) - 1)
            if frac > 0.80:
                col = cr.bevel
            elif frac > 0.40:
                col = cr.hi
            else:
                col = cr.mid
            if not painted[sy, sx]:
                layer.rgba[sy, sx] = (col[0], col[1], col[2], 255)
                painted[sy, sx] = True
            for fx, fy in ((sx + 1, sy), (sx, sy + 1)):
                if 0 <= fx < W and 0 <= fy < H and cav[fy, fx] and not painted[fy, fx]:
                    fc = cr.shadow
                    layer.rgba[fy, fx] = (fc[0], fc[1], fc[2], 255)
    # dark lip where rim meets cavity (bottom side)
    for yy, xx in zip(oy, ox):
        if yy + 1 < H and cav[yy + 1, xx]:
            layer.rgba[yy, xx] = (*host_ramp.deep, 255)
    # sparkle specks inside the hollow
    for _ in range(3):
        a = float(rng.uniform(0, math.tau))
        rr = float(rng.uniform(0.1, 0.5))
        sx = int(round(cx + math.cos(a) * rx * rr))
        sy = int(round(cy + math.sin(a) * ry * rr))
        if 0 <= sx < W and 0 <= sy < H and cav[sy, sx]:
            layer.rgba[sy, sx] = (*cr.glint, 255)
    return True


def paint_pool(
    layer: Layer, cx: float, cy: float, rx: float, ry: float, water: Cap, wet_ramp: Ramp,
    *, glints: int = 3, rng: Optional[np.random.Generator] = None,
) -> bool:
    water_only = layer.solid & (layer.tone >= 0)
    outer = E.ellipse_mask(layer, cx, cy, rx + 1.7, ry + 1.4) & water_only
    inner = E.ellipse_mask(layer, cx, cy, rx, ry) & outer
    if inner.sum() < 8:
        return False
    ring = outer & ~inner
    ys, xs = np.nonzero(ring)
    for yy, xx in zip(ys, xs):
        u = (xx + 0.5 - cx) / max(rx + 1.2, 1e-6)
        v = (yy + 0.5 - cy) / max(ry + 1.0, 1e-6)
        col = wet_ramp.hi if (u + v < -0.55) else (wet_ramp.shadow if (u + v > 0.45) else wet_ramp.mid)
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        layer.tone[yy, xx] = -1
    ys, xs = np.nonzero(inner)
    for yy, xx in zip(ys, xs):
        u = (xx + 0.5 - cx) / max(rx, 1e-6)
        v = (yy + 0.5 - cy) / max(ry, 1e-6)
        d = math.sqrt(u * u + v * v)
        if d > 0.86:
            col = water.deep
        elif v > 0.20:
            col = water.deep if d > 0.5 else water.shadow
        elif v < -0.15 and abs(u) < 0.55 and d < 0.72:
            col = water.mid
        else:
            col = water.shadow
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
    # small bright glints on the upper-left water surface
    hi_mask = inner & (np.arange(layer.w)[None, :] < cx) & (np.arange(layer.h)[:, None] < cy)
    ys, xs = np.nonzero(hi_mask)
    if ys.size:
        for _ in range(min(glints, max(1, ys.size // 10))):
            p = int((rng or np.random.default_rng(0)).integers(0, ys.size))
            yy, xx = int(ys[p]), int(xs[p])
            layer.rgba[yy, xx] = (*water.hi, 255)
            if xx + 1 < layer.w and inner[yy, xx + 1]:
                layer.rgba[yy, xx + 1] = (*water.hi, 255)
    # 1px dark water line along the bottom inner rim
    ys, xs = np.nonzero(inner)
    for yy, xx in zip(ys, xs):
        if yy + 1 < layer.h and not inner[yy + 1, xx]:
            layer.rgba[yy, xx] = (*water.deep, 255)
    return True


RUNES: dict[str, list[tuple[tuple[int, int], tuple[int, int]]]] = {
    "algiz": [((1, 1), (1, 4)), ((1, 1), (0, 0)), ((1, 1), (2, 0))],
    "tiwaz": [((1, 0), (1, 4)), ((1, 0), (0, 1)), ((1, 0), (2, 1))],
    "kenaz": [((2, 0), (0, 2)), ((0, 2), (2, 4))],
    "gebo": [((0, 0), (2, 4)), ((2, 0), (0, 4))],
    "dagaz": [((0, 0), (0, 4)), ((2, 0), (2, 4)), ((0, 0), (2, 4)), ((2, 0), (0, 4))],
    "thurisaz": [((1, 0), (1, 4)), ((1, 1), (2, 2)), ((1, 3), (2, 2))],
    "sowilo": [((2, 0), (0, 1)), ((0, 1), (2, 3)), ((2, 3), (0, 4))],
    "isa": [((1, 0), (1, 4))],
    "eihwaz": [((1, 0), (1, 4)), ((1, 0), (2, 1)), ((2, 1), (1, 2)), ((1, 2), (0, 3)), ((0, 3), (1, 4))],
    "raido": [((0, 0), (0, 4)), ((0, 0), (2, 1)), ((2, 1), (0, 2)), ((1, 2), (2, 4))],
    "berkano": [((0, 0), (0, 4)), ((0, 0), (2, 1)), ((2, 1), (0, 2)), ((0, 2), (2, 3)), ((2, 3), (0, 4))],
}


def paint_runes(
    layer: Layer, cx: float, cy: float, glyphs: Sequence[str], *, height: int = 5,
    spacing: int = 7, step: int = 2, glow: Ramp = RUNESTONE_GLOW, host: Optional[Ramp] = None,
) -> None:
    gw = 2 * step + 1
    total = len(glyphs) * spacing * step - (spacing * step - gw) if glyphs else 0
    x0 = int(round(cx - total / 2.0))
    y0 = int(round(cy - height * step / 2.0))
    groove = darken(glow.deep, 0.25)
    for gi, name in enumerate(glyphs):
        segs = RUNES.get(name, RUNES["kenaz"])
        gx0 = x0 + gi * spacing * step
        pix: list[tuple[int, int]] = []
        for (a, b) in segs:
            p0 = (gx0 + a[0] * step, y0 + a[1] * step)
            p1 = (gx0 + b[0] * step, y0 + b[1] * step)
            pix.extend(_line_pixels(p0, p1))
        pset = set(pix)
        # carved dark under-edge first (shifted +1 x/+1 y)
        for (x, y) in pix:
            for ox, oy in ((1, 0), (0, 1)):
                q = (x + ox, y + oy)
                if q in pset:
                    continue
                if _solid(layer, q[0], q[1]) and layer.tone[q[1], q[0]] >= 0:
                    layer.rgba[q[1], q[0]] = (groove[0], groove[1], groove[2], 255)
                    layer.tone[q[1], q[0]] = -1
        for i, (x, y) in enumerate(pix):
            if _solid(layer, x, y):
                col = glow.tone(4 if i % 7 == 0 else 3)
                layer.rgba[y, x] = (col[0], col[1], col[2], 255)
                layer.tone[y, x] = -1


def paint_driftwood(
    layer: Layer, rng: np.random.Generator, pts: Sequence[Sequence[float]],
    thickness: float = 3.0, ramp: Ramp = BARK_DRIFT, outline: Optional[RGB] = None,
) -> None:
    tmp = Layer(layer.w, layer.h)
    mask = np.zeros((layer.h, layer.w), dtype=bool)
    # dense walk along polyline, stamping a circle-ish stamp
    for i in range(len(pts) - 1):
        seg = walk_polyline([pts[i], pts[i + 1]])
        for j, (x, y) in enumerate(seg):
            t = (i + j / max(1, len(seg))) / max(1, len(pts) - 1)
            r = thickness * (0.62 + 0.5 * t) * 0.5
            rx = max(1, int(round(r)))
            for yy in range(y - rx, y + rx + 1):
                for xx in range(x - rx, x + rx + 1):
                    if 0 <= xx < layer.w and 0 <= yy < layer.h:
                        if (xx - x) ** 2 + ((yy - y) * 1.25) ** 2 <= r * r + 0.3:
                            mask[yy, xx] = True
    if not mask.any():
        return
    ys, xs = np.nonzero(mask)
    y_top = np.full(layer.w, 10 ** 6)
    y_bot = np.full(layer.w, -1)
    for yy, xx in zip(ys, xs):
        y_top[xx] = min(y_top[xx], yy)
        y_bot[xx] = max(y_bot[xx], yy)
    for yy, xx in zip(ys, xs):
        mid = (y_top[xx] + y_bot[xx]) / 2.0
        rel = (yy - y_top[xx]) / max(1, (y_bot[xx] - y_top[xx]))
        if rel < 0.30:
            col = ramp.hi
        elif rel < 0.55:
            col = ramp.mid
        elif rel < 0.80:
            col = ramp.shadow
        else:
            col = ramp.deep
        tmp.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        tmp.tone[yy, xx] = -1
    # bark grain: a few darker streaks along the middle
    for _ in range(max(2, int(len(ys) / 45))):
        yy, xx = int(ys[rng.integers(0, ys.size)]), int(xs[rng.integers(0, xs.size)])
        if mask[yy, xx] and yy + 1 < layer.h and mask[yy + 1, xx]:
            tmp.rgba[yy + 1, xx] = (*ramp.shadow, 255)
    # outline ring
    ring = dilate4(mask) & ~mask
    tmp.rgba[ring] = (*(outline or ramp.outline), 255)
    layer.compose(tmp)


def paint_dust(
    layer: Layer, rng: np.random.Generator, cx: float, cy: float, rx: float, ry: float,
    cap: Cap, count: int = 8, *, only_top: bool = True,
) -> int:
    placed = 0
    for _ in range(count * 12):
        if placed >= count:
            break
        x = int(round(cx + rng.uniform(-rx, rx)))
        y = int(round(cy + rng.uniform(-ry, ry)))
        if not _solid(layer, x, y) or layer.tone[y, x] < 0:
            continue
        # sand / dust only sits on upward-facing planes
        if layer.topness[y, x] < (0.42 if only_top else 0.3):
            continue
        w = int(rng.integers(1, 4))
        ok = True
        for k in range(w):
            if not _solid(layer, x + k, y) or layer.tone[y, x + k] < 0:
                ok = False
                break
            if layer.topness[y, x + k] < (0.42 if only_top else 0.3):
                ok = False
                break
        if not ok:
            continue
        for k in range(w):
            col = cap.hi if k == 0 else cap.mid
            layer.rgba[y, x + k] = (col[0], col[1], col[2], 255)
            layer.tone[y, x + k] = -1
        if _solid(layer, x, y + 1) and layer.tone[y + 1, x] >= 0:
            layer.rgba[y + 1, x] = (*cap.shadow, 255)
            layer.tone[y + 1, x] = -1
        placed += 1
    return placed


def paint_barnacles(
    layer: Layer, rng: np.random.Generator, cx: float, cy: float, rx: float, ry: float,
    cap: Cap, count: int = 8, *, only_tones: Optional[tuple[int, ...]] = (0, 1, 2),
) -> int:
    placed = 0
    for _ in range(count * 14):
        if placed >= count:
            break
        x = int(round(cx + rng.uniform(-rx, rx)))
        y = int(round(cy + rng.uniform(-ry, ry)))
        if not _solid(layer, x, y) or layer.tone[y, x] < 0:
            continue
        if only_tones is not None and int(layer.tone[y, x]) not in only_tones:
            continue
        # 2-3px nub cluster
        pts = [(x, y, "hi"), (x + 1, y, "mid")]
        if rng.random() < 0.55 and _solid(layer, x, y + 1):
            pts.append((x, y + 1, "shadow"))
        if rng.random() < 0.35 and _solid(layer, x + 1, y + 1):
            pts.append((x + 1, y + 1, "shadow"))
        ok = all(_solid(layer, px, py) and layer.tone[py, px] >= 0 for px, py, _ in pts)
        if not ok:
            continue
        for px, py, key in pts:
            col = getattr(cap, key)
            layer.rgba[py, px] = (col[0], col[1], col[2], 255)
            layer.tone[py, px] = -1
        placed += 1
    return placed


def paint_crater_bowl(
    layer: Layer, rng: np.random.Generator, cx: float, cy: float, rx: float, ry: float,
    rim: Ramp = BASALT, shard: Optional[Ramp] = None,
) -> bool:
    """Dark scorched impact bowl with concentric rock tones and a small meteor shard."""
    ok = layer.solid & (layer.tone >= 0)
    outer = E.ellipse_mask(layer, cx, cy, rx + 2.2, ry + 1.8) & ok
    if outer.sum() < 20:
        return False
    ys, xs = np.mgrid[0:layer.h, 0:layer.w]
    u = (xs + 0.5 - cx) / rx
    v = (ys + 0.5 - cy) / ry
    r = np.sqrt(u * u + v * v)
    ang = np.arctan2(v, u)
    ph = float(rng.uniform(0, math.tau))
    wob = 1.0 + 0.08 * np.sin(3 * ang + ph) + 0.05 * np.sin(5 * ang + ph * 2.1)
    bowl = (r <= wob * 0.94) & outer
    rimring = outer & ~bowl
    # rim ring: lit upper-left, dark lower-right
    for yy, xx in zip(*np.nonzero(rimring)):
        uu, vv = u[yy, xx], v[yy, xx]
        s = uu * 0.5 + vv * 0.9
        col = rim.deep if s > 0.32 else (rim.hi if s < -0.42 else rim.shadow)
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        layer.tone[yy, xx] = -1
    # bowl interior: concentric charred tones with a lit far wall
    for yy, xx in zip(*np.nonzero(bowl)):
        rr = r[yy, xx] / max(0.4, float(wob[yy, xx]))
        vv = v[yy, xx]
        if rr > 0.82:
            col = rim.deep
        elif rr > 0.58:
            col = darken(rim.deep, 0.22)
            if vv < -0.15:
                col = rim.shadow
        elif rr > 0.32:
            col = darken(rim.deep, 0.42)
        else:
            col = (16, 14, 22)
        layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
        layer.tone[yy, xx] = -1
    # scorch rays on the rim
    for k in range(7):
        a = math.tau * k / 7 + float(rng.uniform(-0.25, 0.25))
        for rr in (1.02, 1.08):
            sx = int(round(cx + math.cos(a) * rx * rr))
            sy = int(round(cy + math.sin(a) * ry * rr))
            if _solid(layer, sx, sy) and layer.tone[sy, sx] >= 0:
                layer.rgba[sy, sx] = (*darken(rim.deep, 0.25), 255)
                layer.tone[sy, sx] = -1
    # dim ember glow around the impact point (warm contrast inside the dark bowl)
    ember_hi, ember_lo = (236, 132, 52), (128, 52, 30)
    for (ex, ey, er) in ((-3.0, -0.5, 1.9), (3.2, 0.6, 1.7), (0.4, 2.4, 1.6), (-1.6, 1.8, 1.3), (2.0, -1.6, 1.2)):
        for yy in range(int(cy + ey - 2), int(cy + ey + 3)):
            for xx in range(int(cx + ex - 2), int(cx + ex + 3)):
                if not (0 <= xx < layer.w and 0 <= yy < layer.h):
                    continue
                if not bowl[yy, xx]:
                    continue
                d = (xx - (cx + ex)) ** 2 + (yy - (cy + ey)) ** 2
                if d <= er * er and (xx + yy) % 2 == 0:
                    col = ember_hi if d < 0.8 else ember_lo
                    layer.rgba[yy, xx] = (col[0], col[1], col[2], 255)
    # small metallic shard at the bowl floor
    if shard is not None:
        for (dx, dy, key) in ((0, 0, "hi"), (1, 0, "mid"), (0, 1, "shadow"), (-1, 0, "mid"), (1, 1, "shadow")):
            sx, sy = int(round(cx + dx)), int(round(cy + 1 + dy))
            if 0 <= sx < layer.w and 0 <= sy < layer.h and layer.solid[sy, sx]:
                col = getattr(shard, key)
                layer.rgba[sy, sx] = (col[0], col[1], col[2], 255)
    return True


def paint_flower(layer: Layer, x: int, y: int, petal: Cap, center: RGB, stem: Cap) -> None:
    """Tiny 3-5px flower at (x, y) = base of stem."""
    _paint(layer, x, y, stem.shadow, force=True)
    _paint(layer, x, y - 1, stem.mid, force=True)
    for dx, dy in ((0, -2), (-1, -2), (1, -2), (-1, -3), (1, -3)):
        _paint(layer, x + dx, y + dy, petal.hi if dy == -3 else petal.mid, force=True)
    _paint(layer, x, y - 3, center, force=True)
    _paint(layer, x + 1, y - 2, petal.shadow, force=True)


# ---------------------------------------------------------------------------
# spec builder
# ---------------------------------------------------------------------------
def run_ops(layer: Layer, rng: np.random.Generator, st, ops: Sequence[dict[str, Any]], bx: float, by: float) -> None:
    for op in ops:
        kind = op["op"]
        x = bx + float(op.get("dx", 0.0))
        y = by + float(op.get("dy", 0.0))
        if kind == "grass":
            cap = resolve_cap(st, op.get("cap", "grass"))
            E.grass_tuft(layer, rng, cap, x, y, blades=op.get("blades", 4), height=op.get("h", 6),
                         spread=op.get("spread", 2), lean=op.get("lean", 0.0))
        elif kind == "patch":
            cap = resolve_cap(st, op["cap"])
            E.stamp_patch(layer, cap, x, y, op.get("rx", 8), op.get("ry", 4), rng=rng,
                          deep_edge=op.get("deep", False), hi_side=op.get("hi", True),
                          only_tones=tuple(op["tones"]) if op.get("tones") else None,
                          top_only=op.get("top_only", True))
        elif kind == "leaves":
            caps = [resolve_cap(st, n) for n in op["caps"]]
            rx, ry = op.get("rx", 20), op.get("ry", 8)
            count = op.get("count", 4)
            placed = 0
            tries = 0
            while placed < count and tries < count * 30:
                tries += 1
                xx = int(round(x + rng.uniform(-rx, rx)))
                yy = int(round(y + rng.uniform(-ry, ry)))
                if not (0 <= xx < layer.w - 2 and 0 <= yy < layer.h - 2):
                    continue
                if layer.rgba[yy, xx, 3] != 255:
                    continue
                t = int(layer.tone[yy, xx])
                if t < 0 and op.get("rock_only", True):
                    continue
                # leaves only rest on upward-facing planes / ledges (never vertical faces)
                min_top = 0.5 if op.get("only_top", True) else 0.3
                if layer.topness[yy, xx] < min_top:
                    continue
                cap = caps[int(rng.integers(0, len(caps)))]
                if E.stamp_leaf(layer, rng, cap, xx, yy, require_rock=op.get("rock_only", True), min_top=min_top):
                    placed += 1
                    # leaves gather in little piles: 1-2 neighbouring leaves on the same top plane
                    if rng.random() < 0.7:
                        for _ in range(int(rng.integers(1, 3))):
                            nx = xx + int(rng.integers(-3, 4))
                            ny = yy + int(rng.integers(-2, 3))
                            if not (0 <= nx < layer.w - 2 and 0 <= ny < layer.h - 2):
                                continue
                            if layer.rgba[ny, nx, 3] != 255:
                                continue
                            t2 = int(layer.tone[ny, nx])
                            if t2 < 0 and op.get("rock_only", True):
                                continue
                            if layer.topness[ny, nx] < min_top:
                                continue
                            cap2 = caps[int(rng.integers(0, len(caps)))]
                            E.stamp_leaf(layer, rng, cap2, nx, ny, require_rock=op.get("rock_only", True), min_top=min_top)
        elif kind == "litter":
            # fallen leaves resting ON the ground line at the rock foot (never floating)
            caps = [resolve_cap(st, n) for n in op["caps"]]
            n = op.get("count", 3)
            ground_y = int(round(by + op.get("dy", 0.0)))
            for _ in range(n):
                shape_i = int(rng.integers(0, len(E.LEAF_SHAPES)))
                cells = E.LEAF_SHAPES[shape_i]
                hgt = max(dy for (_, dy), _ in cells) + 1
                xx = int(round(x + rng.uniform(-op.get("rx", 10), op.get("rx", 10))))
                yy = ground_y - hgt + 1
                # keep it inside the sprite columns & above the ground line
                if not (1 <= xx < layer.w - 3 and 1 <= yy < layer.h - 2):
                    continue
                # grounded: there must be some rock / previous art at this foot column nearby
                col_solid = layer.rgba[max(0, yy - 6):ground_y + 1, max(0, xx - 1):xx + 4, 3] == 255
                if not col_solid.any():
                    continue
                cap = caps[int(rng.integers(0, len(caps)))]
                E.stamp_leaf(layer, rng, cap, xx, yy, shape=shape_i, require_rock=False, allow_air=True)
        elif kind == "crack":
            ramp = resolve_ramp(st, op.get("ramp", "base"))
            E.paint_crack(layer, rng, ramp, int(round(x)), int(round(y)), op.get("length", 10),
                          highlight=op.get("highlight", True), branch=op.get("branch", False),
                          wide=op.get("wide", False), deep_extra=op.get("deep_extra", 0.15))
        elif kind == "vine":
            cap = resolve_cap(st, op.get("cap", "moss"))
            E.vine_strand(layer, rng, cap, int(round(x)), int(round(y)), op.get("length", 16),
                          leaves=op.get("leaves", True))
        elif kind == "crystal":
            cr = CRYSTAL_RAMPS[op["ramp"]]
            cw, ch = op.get("w", 12), op.get("h", 28)
            solid = E.make_solid(rng, op.get("kind", "crystal6"), aspect=(0.85, 0.85, 1.7),
                                 jitter=op.get("jitter", 0.03), yaw=op.get("yaw"),
                                 lean=op.get("lean", 0.0), tilt=op.get("tilt", 0.0))
            cbox = (int(round(x - cw / 2.0)), int(round(y - ch)), int(cw), int(ch))
            m = E.stamp_mass(layer, solid, cr, cbox, flat_base=False,
                             sep=op.get("sep"), outline=cr.outline, bevel=True, rng=rng)
            if op.get("glint", True):
                add_glints(layer, m, cr.glint, rng, op.get("glints", 2), box=cbox, min_tone=3)
        elif kind == "vein":
            host = resolve_ramp(st, op.get("host", "base"))
            ore = ORE_RAMPS[op["ore"]]
            pts = [(x + px, y + py) for px, py in op["pts"]]
            patina = resolve_cap(st, op["patina"]) if op.get("patina") else None
            paint_vein(layer, rng, host, ore, pts, width=op.get("width", 2), glints=op.get("glints", 3),
                       patina=patina, patina_px=op.get("patina_px", 0))
        elif kind == "lava":
            ramp = resolve_ramp(st, op.get("ramp", "lava"))
            paths = [[(x + px, y + py) for px, py in path] for path in op["paths"]]
            paint_lava_paths(layer, rng, ramp, paths, width=op.get("width", 2), hot_frac=op.get("hot_frac", 0.45))
        elif kind == "geode":
            host = resolve_ramp(st, op.get("host", "base"))
            cr = CRYSTAL_RAMPS[op.get("ramp", "geode_quartz")]
            paint_geode_mouth(layer, rng, x, y, op.get("rx", 12), op.get("ry", 8), host, cr)
        elif kind == "pool":
            cap = resolve_cap(st, op.get("cap", "water"))
            wet = resolve_ramp(st, op.get("wet", "dark"))
            paint_pool(layer, x, y, op.get("rx", 12), op.get("ry", 5), cap, wet,
                       glints=op.get("glints", 3), rng=rng)
        elif kind == "runes":
            host = resolve_ramp(st, op.get("host", "base"))
            glow = resolve_ramp(st, op.get("glow", "host"))
            paint_runes(layer, x, y, op["glyphs"], height=op.get("height", 5),
                        spacing=op.get("spacing", 7), step=op.get("step", 2),
                        glow=glow if isinstance(glow, Ramp) else RUNESTONE_GLOW, host=host)
        elif kind == "driftwood":
            pts = [(x + px, y + py) for px, py in op["pts"]]
            paint_driftwood(layer, rng, pts, thickness=op.get("thickness", 3.0))
        elif kind == "dust":
            cap = resolve_cap(st, op["cap"])
            paint_dust(layer, rng, x, y, op.get("rx", 12), op.get("ry", 5), cap,
                       count=op.get("count", 8), only_top=op.get("only_top", True))
        elif kind == "barnacles":
            cap = resolve_cap(st, op["cap"])
            paint_barnacles(layer, rng, x, y, op.get("rx", 12), op.get("ry", 5), cap,
                            count=op.get("count", 8),
                            only_tones=tuple(op["tones"]) if op.get("tones") else None)
        elif kind == "kelp":
            cap = resolve_cap(st, op["cap"])
            E.vine_strand(layer, rng, cap, int(round(x)), int(round(y)), op.get("length", 14),
                          leaves=op.get("leaves", True), sway=op.get("sway", 0.55))
        elif kind == "flower":
            cap = resolve_cap(st, op["cap"])
            stem = resolve_cap(st, op.get("stem", "grass"))
            center = op.get("center", GLOBAL_CAPS["flower_yellow"].mid)
            paint_flower(layer, int(round(x)), int(round(y)), cap, center, stem)
        elif kind == "smooth":
            ramp = resolve_ramp(st, op.get("ramp", "base"))
            sw, sh = int(op["w"]), int(op["h"])
            sbox = (int(round(x - sw / 2.0)), int(round(y - sh)), sw, sh)
            tmp = Layer(layer.w, layer.h)
            E.draw_smooth(
                tmp, ramp, sbox, rng, style=op.get("style", "boulder"), lumps=op.get("lumps", 1),
                grooves=op.get("grooves", 0), bands=op.get("bands", 0), pits=op.get("pits", 0),
                crack=op.get("crack", 0.0), chips=op.get("chips", 0),
                lumpiness=op.get("lumpiness", 0.12), tone_bias=op.get("tone_bias", 0),
                rim=op.get("rim", True), bounce=op.get("bounce", True),
                contact=op.get("contact", 2), flat_fill=op.get("flat_fill"),
            )
            cd = op.get("cap")
            if cd:
                capc = resolve_cap(st, cd.get("name", "moss"))
                cap_for_rect(
                    tmp, capc, sbox, rng, inset=cd.get("inset", 0.06), core=cd.get("core", 6),
                    drips=cd.get("drips", 2), hi_frac=cd.get("hi_frac", 0.36),
                    lip_frac=cd.get("lip_frac", 0.72), plateau=cd.get("plateau", 0.36),
                    under_deep=cd.get("under_deep", True),
                )
            if op.get("outline"):
                ring = dilate4(tmp.solid) & ~tmp.solid
                tmp.fill_mask(ring, ramp.outline)
            sel = op.get("sep")
            sep_c: Optional[RGB] = None
            if sel == "outline":
                sep_c = darken(ramp.deep, 0.22)
            elif sel == "deep":
                sep_c = ramp.deep
            elif sel == "ramp_outline":
                sep_c = ramp.outline
            elif isinstance(sel, tuple):
                sep_c = sel
            layer.compose(tmp, sep=sep_c)
        elif kind == "crater":
            rim = resolve_ramp(st, op.get("ramp", "meteorite"))
            shard = resolve_ramp(st, op["shard"]) if op.get("shard") else None
            paint_crater_bowl(layer, rng, x, y, op.get("rx", 20), op.get("ry", 8), rim, shard)
        elif kind == "glint":
            rgb = tuple(op.get("color", (255, 255, 255)))
            box = None
            if "box" in op:
                fx, fy, fw, fh = op["box"]
                box = (int(x + fx), int(y + fy), int(fw), int(fh))
            reg = layer.solid & (layer.tone >= op.get("min_tone", 4))
            if box is not None:
                clip = np.zeros_like(reg)
                clip[max(0, box[1]): max(0, box[1] + box[3]), max(0, box[0]): max(0, box[0] + box[2])] = True
                reg &= clip
            ys, xs = np.nonzero(reg)
            if ys.size:
                for _ in range(op.get("count", 2)):
                    p = int(rng.integers(0, ys.size))
                    layer.rgba[ys[p], xs[p]] = (rgb[0], rgb[1], rgb[2], 255)
        else:
            raise ValueError(f"unknown op {kind!r}")


def build_spec(rng: np.random.Generator, st, spec: dict[str, Any]) -> Layer:
    layer = Layer(CANVAS_W, CANVAS_H)
    prev_outline: Optional[RGB] = None
    for pc in spec["pieces"]:
        px = CX + float(pc.get("dx", 0.0))
        py = BY + float(pc.get("dy", 0.0))
        _, ramp, box = stamp_piece(layer, rng, st, pc, px, py, prev_outline)
        prev_outline = resolve_ramp(st, pc.get("ramp", "base")).outline
        if pc.get("ops"):
            run_ops(layer, rng, st, pc["ops"], px, py)
    if spec.get("ops"):
        run_ops(layer, rng, st, spec["ops"], CX, BY)
    return layer


# ===========================================================================
# FORMATION FAMILIES (spec generators)
# ===========================================================================
def _small_piece(c: dict[str, Any], base_ramp: str = "base") -> dict[str, Any]:
    pc = {
        "dx": c["dx"], "dy": c.get("dy", 0), "w": c["w"], "h": c["h"],
        "kind": c.get("kind", "hull"),
        "aspect": c.get("aspect", (1.0, 0.82, 0.82)),
        "jitter": c.get("jitter", 0.12),
        "top_scale": c.get("top_scale"),
        "yaw": c.get("yaw"),
        "lean": c.get("lean", 0.0),
        "ramp": c.get("ramp", base_ramp),
        "flat": c.get("flat", True),
        "bevel": c.get("bevel", True),
        "sep": c.get("sep", "outline"),
    }
    if c.get("cap"):
        pc["cap"] = c["cap"]
    if c.get("ops"):
        pc["ops"] = c["ops"]
    if c.get("strata"):
        pc["strata"] = c["strata"]
    if c.get("carve"):
        pc["carve"] = c["carve"]
    if c.get("glint"):
        pc["glint"] = c["glint"]
    return pc


def fam_boulder(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Main faceted boulder with optional back/front companions and dressing."""
    pieces: list[dict[str, Any]] = []
    for c in p.get("back", []):
        cc = dict(c)
        cc.setdefault("sep", False)
        cc["ramp"] = c.get("ramp", "alt")
        pieces.append(_small_piece(cc))
    main: dict[str, Any] = {
        "dx": p.get("dx", 0), "dy": 0, "w": p["w"], "h": p["h"],
        "kind": p.get("kind", "dodeca"),
        "aspect": p.get("aspect", (1.0, 0.82, 0.84)),
        "jitter": p.get("jitter", 0.11),
        "top_scale": p.get("top_scale"),
        "yaw": p.get("yaw"),
        "lean": p.get("lean", 0.0),
        "rng_side": p.get("rng_side", 0.0),
        "ramp": p.get("ramp", "base"),
        "flat": True,
        "sep": True if p.get("back") else False,
    }
    if p.get("carve"):
        main["carve"] = p["carve"]
    if p.get("strata"):
        main["strata"] = p["strata"]
    if p.get("cap"):
        main["cap"] = p["cap"]
    if p.get("ops"):
        main["ops"] = list(p["ops"])
    pieces.append(main)
    for c in p.get("front", []):
        cc = dict(c)
        cc["ramp"] = c.get("ramp", "alt")
        pieces.append(_small_piece(cc))
    return {"pieces": pieces, "ops": list(p.get("after", []))}


def fam_heap(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """A shared-outline heap / pile of stones (pebble clusters, kopje, tors)."""
    stones = p["stones"]
    pieces: list[dict[str, Any]] = []
    for s in stones:
        cc = dict(s)
        cc["ramp"] = s.get("ramp", "base")
        cc.setdefault("sep", None)
        pieces.append(_small_piece(cc))
    # heap-level cap on a stone (index) applied via extra pieces? handled per stone cap
    return {"pieces": pieces, "ops": list(p.get("after", []))}


def fam_pair(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Two explicit boulders: left + right (front/back), each with own dressing."""
    return fam_boulder(rng, st, p)


def fam_split(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Big boulder split by a deep dark cleft, with optional wedged chunk."""
    p2 = dict(p)
    p2.setdefault("carve", {"fx": 0.52, "fy0": 0.04, "fy1": 0.72, "top_w": 6, "bottom_w": 1, "wob": 1})
    p2.setdefault("front", [])
    return fam_boulder(rng, st, p2)


def fam_ledges(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Terraced outcrop: several low slabs, optional top cap and strata."""
    pieces: list[dict[str, Any]] = []
    for i, sl in enumerate(p["slabs"]):
        pc: dict[str, Any] = {
            "dx": sl.get("dx", 0), "dy": sl.get("dy", 0), "w": sl["w"], "h": sl["h"],
            "kind": sl.get("kind", "cube"),
            "aspect": sl.get("aspect", (1.28, 0.82, 0.52)),
            "jitter": sl.get("jitter", 0.08),
            "top_scale": sl.get("top_scale", 0.86),
            "yaw": sl.get("yaw"),
            "lean": sl.get("lean", 0.0),
            "ramp": sl.get("ramp", "base" if i == 0 else "alt"),
            "flat": sl.get("flat", True),
            "sep": sl.get("sep", True if i > 0 else False),
        }
        for key in ("strata", "cap", "carve", "ops", "glint", "bevel_style"):
            if sl.get(key):
                pc[key] = sl[key]
        pieces.append(pc)
    return {"pieces": pieces, "ops": list(p.get("ops", []))}


def fam_spire(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Tall stacked formation: base, shaft blocks, optional neck and caprock."""
    pieces: list[dict[str, Any]] = []
    for i, blk in enumerate(p["blocks"]):
        pc: dict[str, Any] = {
            "dx": blk.get("dx", 0), "dy": blk.get("dy", 0), "w": blk["w"], "h": blk["h"],
            "kind": blk.get("kind", "prism5" if i > 0 else "cube"),
            "aspect": blk.get("aspect", (1.0, 0.84, 1.0)),
            "jitter": blk.get("jitter", 0.09),
            "top_scale": blk.get("top_scale"),
            "yaw": blk.get("yaw"),
            "lean": blk.get("lean", 0.0),
            "tilt": blk.get("tilt", 0.0),
            "rng_side": blk.get("rng_side", 0.0),
            "ramp": blk.get("ramp", "base"),
            "flat": blk.get("flat", True),
            "sep": blk.get("sep", True if i > 0 else False),
        }
        for key in ("strata", "cap", "carve", "ops", "glint"):
            if blk.get(key):
                pc[key] = blk[key]
        pieces.append(pc)
    return {"pieces": pieces, "ops": list(p.get("ops", []))}


def fam_arch(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Stone arch: two legs + bridge block(s); the air gap stays real alpha=0."""
    pieces: list[dict[str, Any]] = []
    for leg in p["legs"]:
        pc: dict[str, Any] = {
            "dx": leg["dx"], "dy": leg.get("dy", 0), "w": leg["w"], "h": leg["h"],
            "kind": leg.get("kind", "prism5" if leg.get("taper", True) else "cube"),
            "aspect": leg.get("aspect", (1.0, 0.86, 1.0)),
            "jitter": leg.get("jitter", 0.09),
            "top_scale": leg.get("top_scale"),
            "yaw": leg.get("yaw"),
            "lean": leg.get("lean", 0.0),
            "ramp": leg.get("ramp", "base"),
            "flat": leg.get("flat", True),
            "sep": leg.get("sep", False),
        }
        for key in ("strata", "cap", "ops", "glint"):
            if leg.get(key):
                pc[key] = leg[key]
        pieces.append(pc)
    for foot in p.get("feet", []):
        cc = dict(foot)
        cc["ramp"] = foot.get("ramp", "alt")
        cc.setdefault("sep", "outline")
        pieces.append(_small_piece(cc))
    for bridge in p["bridges"]:
        pc = {
            "dx": bridge.get("dx", 0), "dy": bridge.get("dy", 0), "w": bridge["w"], "h": bridge["h"],
            "kind": bridge.get("kind", "cube"),
            "aspect": bridge.get("aspect", (1.35, 0.84, 0.66)),
            "jitter": bridge.get("jitter", 0.08),
            "top_scale": bridge.get("top_scale", 0.88),
            "yaw": bridge.get("yaw"),
            "lean": bridge.get("lean", 0.0),
            "tilt": bridge.get("tilt", 0.0),
            "ramp": bridge.get("ramp", "base"),
            "flat": bridge.get("flat", True),
            "sep": bridge.get("sep", True),
        }
        for key in ("strata", "cap", "ops", "carve", "glint"):
            if bridge.get(key):
                pc[key] = bridge[key]
        pieces.append(pc)
    return {"pieces": pieces, "ops": list(p.get("ops", []))}


def fam_columns(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Basalt column cluster: staggered hexagonal prisms drawn back to front."""
    pieces: list[dict[str, Any]] = []
    for blk in p["columns"]:
        pc: dict[str, Any] = {
            "dx": blk["dx"], "dy": blk.get("dy", 0), "w": blk["w"], "h": blk["h"],
            "kind": blk.get("kind", "prism6"),
            "aspect": blk.get("aspect", (1.0, 0.9, 2.2)),
            "jitter": blk.get("jitter", 0.035),
            "top_scale": blk.get("top_scale", 0.96),
            "yaw": blk.get("yaw"),
            "lean": blk.get("lean", 0.0),
            "ramp": blk.get("ramp", "basalt"),
            "flat": blk.get("flat", True),
            "sep": blk.get("sep", True),
        }
        for key in ("ops", "cap", "glint"):
            if blk.get(key):
                pc[key] = blk[key]
        pieces.append(pc)
    return {"pieces": pieces, "ops": list(p.get("ops", []))}


def fam_crystal(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    """Dark faceted host boulder(s) + crystal prisms bursting out (ops)."""
    host = {
        "dx": p.get("dx", 0), "dy": 0, "w": p["w"], "h": p["h"],
        "kind": p.get("kind", "dodeca"),
        "aspect": p.get("aspect", (1.0, 0.82, 0.8)),
        "jitter": p.get("jitter", 0.12),
        "top_scale": p.get("top_scale"),
        "yaw": p.get("yaw"),
        "ramp": p.get("ramp", "host_dark"),
        "flat": True,
        "sep": False,
        "ops": list(p.get("host_ops", [])),
    }
    if p.get("host_cap"):
        host["cap"] = p["host_cap"]
    pieces = [host]
    for c in p.get("front", []):
        cc = dict(c)
        cc["ramp"] = c.get("ramp", "host")
        pieces.append(_small_piece(cc))
    ops = list(p.get("crystal_ops", [])) + list(p.get("after", []))
    return {"pieces": pieces, "ops": ops}


def fam_geode(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    host = {
        "dx": p.get("dx", 0), "dy": 0, "w": p["w"], "h": p["h"],
        "kind": p.get("kind", "dodeca"),
        "aspect": p.get("aspect", (1.0, 0.82, 0.84)),
        "jitter": p.get("jitter", 0.11),
        "yaw": p.get("yaw"),
        "ramp": p.get("ramp", "host"),
        "flat": True,
        "sep": False,
    }
    pieces = [host]
    for c in p.get("front", []):
        cc = dict(c)
        cc["ramp"] = c.get("ramp", "host_dark")
        pieces.append(_small_piece(cc))
    return {"pieces": pieces, "ops": list(p.get("after", []))}


def fam_lava(rng, st, p: dict[str, Any]) -> dict[str, Any]:
    host = {
        "dx": 0, "dy": 0, "w": p["w"], "h": p["h"],
        "kind": p.get("kind", "dodeca"),
        "aspect": p.get("aspect", (1.0, 0.82, 0.84)),
        "jitter": p.get("jitter", 0.12),
        "yaw": p.get("yaw"),
        "ramp": "lava",
        "flat": True,
        "sep": False,
    }
    pieces = [host]
    for c in p.get("front", []):
        cc = dict(c)
        cc["ramp"] = c.get("ramp", "lava")
        pieces.append(_small_piece(cc))
    return {"pieces": pieces, "ops": list(p.get("after", []))}


def fam_arch_simple(rng, st, p):
    return fam_arch(rng, st, p)
