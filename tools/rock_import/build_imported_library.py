#!/usr/bin/env python3
"""Build the imported rock library: Klyssilla (top-down 32x32) + curated Yavuz (CC0).

Only the medium/large rock sprites are imported: the packs' tiny pebble bits (5-18 px) and
shore-stone pieces read as flat 2D tiles in the 3/4 world, so pebble scatter, shore stones and
small riffle stones stay the project's own R3 / procedural art.

Reads the two source packs from disk (kept outside the repo), normalises every sprite
to the game's R3 look using the project's own ramps (tools/rock_gen/r3_palettes.py) with
the *calm* recipe (the first, full-contrast quantile + outer-ring pass read too bold):
  * calm value-band body: source stone tones keep their order, are rescaled into the R3 biome
    interior luminance band (20th-90th percentile of that biome's own R3 rocks) and snapped to
    the nearest R3 ramp tone -> 3-5 flat tones that keep the source's form shading (dark
    front/base faces, lit tops -> readable 3/4 top-down volume) without hi slabs or black pits;
    the source's interior outline pixels land on deep/shadow tones (quiet occlusion seams).
    Gem ramps (ice, amethyst) and accent ramps (moss, snow, lava, gold, ore) keep their full
    mapping,
  * in-place 1 px soft warm-umber silhouette rim: the source's own outline pixels are recoloured
    to a slightly lightened ramp outline (no extra outer ring, single crisp 1 px line),
  * R3 three-step contact shadow band (RGB 12,18,28; alpha 122/78/42; 4 rows).
Writes:
  assets/rocks/imported_atlas.png        shelf-packed atlas (2 px padding, dims % 4 == 0)
  assets/rocks/imported_manifest.json    provenance + QA + entries + scatter table
  src/terrain/rock_import_data.rs        generated Rust constants
  target/rock_previews/rocks_import_*.png  review boards

Run:  python3 tools/rock_import/build_imported_library.py [--src-dir /path/to/downloads]
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(ROOT / "tools" / "rock_gen"))
import r3_palettes as P  # noqa: E402
import normalize_pilot as NP  # noqa: E402

OUT_ATLAS = ROOT / "assets" / "rocks" / "imported_atlas.png"
OUT_MANIFEST = ROOT / "assets" / "rocks" / "imported_manifest.json"
OUT_RS = ROOT / "src" / "terrain" / "rock_import_data.rs"
BOARD_DIR = ROOT / "target" / "rock_previews"
SHADOW_RGB = (12, 18, 28)
CONTACT_ROWS = 4
CYAN_RIM = (71, 201, 199)


# ---------------------------------------------------------------------------
# ramp helpers
# ---------------------------------------------------------------------------
def ramp_tones(ramp):
    if hasattr(ramp, "crevice"):
        return [ramp.crevice, ramp.deep, ramp.shadow, ramp.mid, ramp.lit, ramp.hi]
    if hasattr(ramp, "core"):
        return [ramp.deep, ramp.shadow, ramp.mid, ramp.lit, ramp.hi, ramp.core]
    return [ramp.deep, ramp.shadow, ramp.mid, ramp.hi]


def ramp_outline(ramp):
    return getattr(ramp, "outline", None)


def mix(a, b, t):
    return tuple(int(round(a[i] + (b[i] - a[i]) * t)) for i in range(3))


def soft_outline(ramp):
    """Warm-umber silhouette rim, nudged toward the ramp's deep tone so the outline stays a
    quiet 1 px line instead of a bold black edge (gem ramps keep their crisp outline)."""
    T = ramp_tones(ramp)
    if hasattr(ramp, "core") or len(T) < 5:
        return ramp.outline
    return mix(ramp.outline, T[1], 0.38)


def ramp_allowed(ramp):
    out = set(ramp_tones(ramp))
    ol = ramp_outline(ramp)
    if ol is not None:
        out.add(ol)
        out.add(soft_outline(ramp))
    return out


def lum(c):
    return 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]


def r3_value_bands():
    """Per-biome interior luminance band (p20, p90) of the R3 rocks themselves.

    Read from the project atlas + manifest; the outline ring and contact shadow are excluded
    so the band describes the rock-body values imported sprites must sit inside to keep the
    R3 3/4 top-down volume without popping out of the world.
    """
    manifest = json.loads((ROOT / "assets" / "rocks" / "manifest.json").read_text())
    atlas = np.array(Image.open(ROOT / "assets" / "rocks" / "rock_atlas.png").convert("RGBA"))
    per = {}
    for a in manifest["assets"]:
        if a["size_class"] not in ("boulder", "small", "outcrop", "giant"):
            continue
        rgba = atlas[a["y"]:a["y"] + a["h"], a["x"]:a["x"] + a["w"]]
        op = rgba[..., 3] == 255
        pad = np.pad(op, 1, constant_values=False)
        interior = op & pad[:-2, 1:-1] & pad[2:, 1:-1] & pad[1:-1, :-2] & pad[1:-1, 2:]
        rgb = rgba[interior][:, :3].astype(float)
        if len(rgb) == 0:
            continue
        v = 0.299 * rgb[:, 0] + 0.587 * rgb[:, 1] + 0.114 * rgb[:, 2]
        per.setdefault(a["biome"], []).append(v)
    return {
        k: (float(np.percentile(np.concatenate(v), 20)), float(np.percentile(np.concatenate(v), 90)))
        for k, v in per.items()
    }


BANDS = r3_value_bands()

_RAMP_BIOME = {}
for _b, _kit in P.BIOME_KITS.items():
    for _r in (_kit.main, _kit.alt, _kit.dark):
        _RAMP_BIOME[id(_r)] = _b
for _r, _b in [(P.COASTAL_WET, "Coastal"), (P.COASTAL_RED, "Coastal"),
               (P.HOST_STONE, "Special"), (P.HOST_DARK, "Special"),
               (P.BASALT, "Special"), (P.LAVA_CHAR, "Special")]:
    _RAMP_BIOME[id(_r)] = _b


def band_for_ramp(ramp):
    """Luminance band of the biome whose R3 rocks use this target ramp."""
    return BANDS.get(_RAMP_BIOME.get(id(ramp), "Special"), (55.0, 150.0))


def calm_map(cols, ramp):
    """Value-band calm map: source tones keep their order, are rescaled into the R3 biome
    interior luminance band (20th-90th percentile of that biome's R3 rock bodies) and snapped
    to the nearest R3 ramp tone.

    Result: 3-5 flat tones that keep the source's form shading (dark base/front faces, lit
    tops -> readable 3/4 top-down volume) while staying inside the value range of the biome's
    own R3 rocks: no hi highlight slabs, no crevice/black pits, and the source's interior
    outline pixels land on a deep/shadow tone (quiet occlusion seams, never black cracks).
    Gem ramps (ice, amethyst) use the full vivid quantile map instead.
    """
    T = list(ramp_tones(ramp))
    tl = [lum(c) for c in T]
    cols = sorted(cols, key=lum)
    lo, hi = band_for_ramp(ramp)
    if len(cols) == 1:
        return {cols[0]: T[3]}
    smin, smax = lum(cols[0]), lum(cols[-1])
    m = {}
    for c in cols:
        u = 0.0 if smax == smin else (lum(c) - smin) / (smax - smin)
        t = lo + u * (hi - lo)
        m[c] = T[min(range(len(T)), key=lambda k: abs(tl[k] - t))]
    return m


def calm_finalize(rgb, solid, outline_rgb, bo=CONTACT_ROWS, shadow_span=0.50):
    """Recolour the source's own silhouette rim to the R3 outline (no extra ring), crop
    tight on the art, and append the R3 three-step contact shadow band."""
    h, w = solid.shape
    pad = np.pad(solid, 1, constant_values=False)
    interior = solid & pad[:-2, 1:-1] & pad[2:, 1:-1] & pad[1:-1, :-2] & pad[1:-1, 2:]
    out_rgb = rgb.copy()
    out_rgb[solid & ~interior] = outline_rgb
    ys, xs = np.nonzero(solid)
    y0, y1, x0, x1 = ys.min(), ys.max() + 1, xs.min(), xs.max() + 1
    art_rgb = out_rgb[y0:y1, x0:x1]
    solid_c = solid[y0:y1, x0:x1]
    h_art, w_art = solid_c.shape
    low_rows = solid_c[max(0, h_art - 4):h_art]
    cxs = np.nonzero(low_rows)[1]
    if cxs.size == 0:
        cxs = np.nonzero(solid_c[h_art - 1])[0]
    fx0, fx1 = float(cxs.min()), float(cxs.max()) + 1.0
    fcx = (fx0 + fx1) * 0.5
    fspan = max(4.0, fx1 - fx0)
    out = np.zeros((h_art + bo, w_art, 4), dtype=np.uint8)
    out[0:h_art, :w_art, :3] = np.where(solid_c[..., None], art_rgb, 0)
    out[0:h_art, :w_art, 3] = np.where(solid_c, 255, 0)
    rx = min(fspan * shadow_span + 1.1, w_art * 0.5 - 0.25)
    ys_s = np.arange(h_art, h_art + bo, dtype=float) + 0.5
    xs_s = np.arange(w_art, dtype=float) + 0.5
    U = (xs_s[None, :] - fcx) / max(rx, 1.0)
    V = (ys_s[:, None] - (h_art - 0.15)) / (bo + 0.55)
    D = U * U + (V * 0.88) ** 2
    alpha = np.zeros_like(D)
    alpha[D <= 0.36] = 122
    alpha[(D > 0.36) & (D <= 0.68)] = 78
    alpha[(D > 0.68) & (D <= 1.0)] = 42
    band = out[h_art:]
    free = band[..., 3] == 0
    a = np.where(free, alpha, 0).astype(np.uint8)
    sm = a > 0
    for k in range(3):
        band[..., k] = np.where(sm, SHADOW_RGB[k], band[..., k])
    band[..., 3] = np.where(sm, a, band[..., 3])
    return out


def calm_sprite(rgb, solid, ramp, feature_ramp=None, feature_cols=None):
    """Calm-normalise one source sprite: 3-tone calm mapping + in-place soft umber rim + shadow.

    Gem-ramp targets (ice / amethyst) keep the vivid full quantile map; feature tones (moss,
    snow, lava, gold, ore) keep the full feature ramp where one is given.
    """
    cols = [tuple(int(v) for v in c) for c in np.unique(rgb[solid], axis=0)]
    if hasattr(ramp, "core"):
        m = NP.map_ramp(sorted(cols, key=lum), ramp_tones(ramp))
    elif feature_cols is not None and feature_ramp is not None:
        fset = set(feature_cols)
        stone_cols = [c for c in cols if c not in fset]
        m = calm_map(stone_cols, ramp)
        m.update(NP.map_ramp(sorted(feature_cols, key=lum), ramp_tones(feature_ramp)))
    else:
        m = calm_map(cols, ramp)
    h, w = solid.shape
    out = np.where(solid[..., None], rgb, 0).copy()
    flat = rgb.reshape(-1, 3)
    o = out.reshape(-1, 3)
    sr = solid.ravel()
    for i in range(len(flat)):
        if sr[i]:
            c = tuple(int(v) for v in flat[i])
            if c in m:
                o[i] = m[c]
    return calm_finalize(o.reshape(h, w, 3), solid, soft_outline(ramp))


# ---------------------------------------------------------------------------
# Klyssilla extraction
# ---------------------------------------------------------------------------
KL_INDEX = {
    "k_imgray": (0, False), "k_imdarkgray": (1, False), "k_rosy": (2, False),
    "k_dkbrown": (3, False), "k_rust": (4, False), "k_dkrust": (5, False),
    "k_olive": (6, False), "k_dkolive": (7, False),
    "k_mosslt": (0, True), "k_mossdk": (1, True), "k_redlt": (2, True),
    "k_reddk": (3, True), "k_slatelt": (4, True), "k_slatedk": (5, True),
    "k_white": (6, True), "k_graylt": (7, True),
}


def klyss_strip(img, colourway, layout="A"):
    """160x64 rock strip for one colourway. A = land arrangement (row0 top / row1 bottom),
    B = second (waterline) layout (row0 bottom / row2 top)."""
    gx, accent = KL_INDEX[colourway]
    if layout == "A":
        y0 = 0 if not accent else 192
    else:
        y0 = 64 if not accent else 256
    return img[y0:y0 + 64, gx * 160:(gx + 1) * 160]


def strip_mask(strip):
    rgb = strip[..., :3].astype(int)
    cyan = (rgb[..., 2] > rgb[..., 0] + 20) & (rgb[..., 1] > rgb[..., 0] + 20)
    solid = (strip[..., 3] == 255) & ~cyan
    return solid


def strip_tone_map(strip, ramp):
    solid = strip_mask(strip)
    cols = np.unique(strip[..., :3][solid], axis=0)
    cols = sorted([tuple(int(v) for v in c) for c in cols], key=NP.lum)
    return NP.map_ramp(cols, ramp_tones(ramp)), ramp_outline(ramp)


def _piece(strip, solid_all, comp):
    x, y, w, h, _ = comp
    region = strip[y:y + h, x:x + w]
    return region[..., :3].copy(), solid_all[y:y + h, x:x + w]


def extract_A(strip):
    """The 14 pieces of the land arrangement A, classified by bbox."""
    solid_all = strip_mask(strip)
    comps = NP.opaque_components(solid_all, min_px=10)
    out, pebbles = {}, []
    for comp in comps:
        x, y, w, h, area = comp
        p = _piece(strip, solid_all, comp)
        if w >= 45:
            out["pile"] = p
        elif w >= 28 and h >= 24:
            if x <= 40 and y <= 4:
                out["cluster_a"] = p
            elif w >= 30:
                out["cluster_b"] = p
            else:
                out["cluster_c"] = p
        elif 22 <= w < 28 and h >= 20:
            out["cluster_c"] = p
        elif 15 <= w <= 18 and h >= 18:
            out["stone_a"] = p
        elif 10 <= w <= 14 and h >= 15:
            out["stone_b"] = p
        elif w <= 16 and h <= 9:
            pebbles.append(((y, x), p))
    pebbles.sort(key=lambda t: t[0])
    for i, (_, p) in enumerate(pebbles):
        out[f"pebble_{i}"] = p
    return out


def extract_B(strip):
    """The 10 waterline-layout pieces of arrangement B (cyan rim stripped)."""
    solid_all = strip_mask(strip)
    comps = NP.opaque_components(solid_all, min_px=10)
    out, ledges, pebbles = {}, [], []
    for comp in comps:
        x, y, w, h, area = comp
        p = _piece(strip, solid_all, comp)
        if w >= 45:
            ledges.append(p)
        elif w >= 28 and h >= 20:
            out["cluster_big" if h >= 28 else "cluster_small"] = p
        elif 10 <= w <= 22 and h >= 10:
            out[f"stone_{w}x{h}"] = p
        elif w <= 10 and h <= 10:
            pebbles.append(((y, x), p))
    ledges.sort(key=lambda pr: -pr[1].shape[1])
    out["ledge_1"], out["ledge_2"] = ledges[0], ledges[1]
    pebbles.sort(key=lambda t: t[0])
    for i, (_, p) in enumerate(pebbles):
        out[f"pebble_{i}"] = p
    return out


def compose(pieces, specs):
    pts = []
    for name, dx, dy in specs:
        rgb, m = pieces[name]
        h, w = m.shape
        pts.append((rgb, m, dx, dy, w, h))
    minx = min(dx for _, _, dx, dy, w, h in pts)
    miny = min(dy for _, _, dx, dy, w, h in pts)
    maxx = max(dx + w for _, _, dx, dy, w, h in pts)
    maxy = max(dy + h for _, _, dx, dy, w, h in pts)
    W, H = maxx - minx, maxy - miny
    canvas = np.zeros((H, W, 3), np.uint8)
    mask = np.zeros((H, W), bool)
    for rgb, m, dx, dy, w, h in pts:
        x, y = dx - minx, dy - miny
        canvas[y:y + h, x:x + w][m] = rgb[m]
        mask[y:y + h, x:x + w] |= m
    return canvas, mask


PAIR_SPEC = [("stone_b", 0, 0), ("stone_a", 14, 0)]


# ---------------------------------------------------------------------------
# Yavuz extraction
# ---------------------------------------------------------------------------
def yavuz_cell(img_rgba, gy, gx):
    cell = img_rgba[gy * 192:(gy + 1) * 192, gx * 192:(gx + 1) * 192]
    solid = cell[..., 3] == 255
    ys, xs = np.nonzero(solid)
    bb = (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
    return cell[bb[1]:bb[3], bb[0]:bb[2], :3].copy(), solid[bb[1]:bb[3], bb[0]:bb[2]]


def yavuz_remap(sheet, rgb, solid, stone_ramp, feature_ramp=None):
    """Tone map for one Yavuz cell under the calm 3-tone recipe."""
    stem = sheet.replace("_isometric.png", "")
    if stem in NP.FEATURE_COLORS:
        ss, fs = NP.FEATURE_COLORS[stem]
        stone_cols = [NP.hex_to_rgb(x) for x in ss]
        feat_cols = [NP.hex_to_rgb(x) for x in fs]
        if hasattr(stone_ramp, "core"):
            m = NP.map_ramp(sorted(stone_cols, key=lum), ramp_tones(stone_ramp))
        else:
            m = calm_map(stone_cols, stone_ramp)
        if feature_ramp is not None:
            m.update(NP.map_ramp(sorted(feat_cols, key=lum), ramp_tones(feature_ramp)))
        else:
            m.update(calm_map(feat_cols, stone_ramp))
        return m, soft_outline(stone_ramp), feat_cols
    cols = [tuple(int(v) for v in c) for c in np.unique(rgb[solid], axis=0)]
    if hasattr(stone_ramp, "core"):
        m = NP.map_ramp(sorted(cols, key=lum), ramp_tones(stone_ramp))
    else:
        m = calm_map(cols, stone_ramp)
    return m, soft_outline(stone_ramp), None


def make_yavuz(sheet, gy, gx, img, stone_ramp, feature_ramp=None, half=False):
    rgb, solid = yavuz_cell(img, gy, gx)
    m, ol, feat_cols = yavuz_remap(sheet, rgb, solid, stone_ramp, feature_ramp)
    if hasattr(stone_ramp, "core") or feat_cols is None:
        h, w = solid.shape
        out = np.where(solid[..., None], rgb, 0).copy()
        flat = rgb.reshape(-1, 3)
        o = out.reshape(-1, 3)
        sr = solid.ravel()
        for i in range(len(flat)):
            if sr[i]:
                c = tuple(int(v) for v in flat[i])
                if c in m:
                    o[i] = m[c]
        matched = calm_finalize(o.reshape(h, w, 3), solid, ol)
    else:
        matched = calm_sprite(rgb, solid, stone_ramp, feature_ramp, feat_cols)
    if not half:
        return matched
    msolid = matched[..., 3] == 255
    half_rgb, half_solid = NP.smart_downsample_2x(matched[..., :3], msolid)
    return calm_finalize(half_rgb, half_solid, ol)


# ---------------------------------------------------------------------------
# generation tables
# ---------------------------------------------------------------------------
BIOMES = [
    "EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh",
    "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock",
]

# per-biome Klyssilla colourways: (primary, secondary)
BIOME_KL = {
    "EmeraldMeadow": ("k_imgray", "k_dkbrown"),
    "AutumnWoodland": ("k_rosy", "k_dkbrown"),
    "BorealTaiga": ("k_slatelt", "k_imdarkgray"),
    "SnowyAlpine": ("k_white", "k_slatelt"),
    "GloamfenMarsh": ("k_dkolive", "k_imdarkgray"),
    "SunlitSavanna": ("k_olive", "k_rosy"),
    "SunbakedDesert": ("k_rust", "k_dkrust"),
    "Rainforest": ("k_mosslt", "k_mossdk"),
    "HighlandRock": ("k_slatelt", "k_slatedk"),
}

# per-biome curated Yavuz cells: (sheet, row, col); outcrop cells are half-scaled
# "boulder" -> Yavuz 1:1 boulder for scatter variant 13
# "boulder2" -> second Yavuz 1:1 boulder for scatter variant 19 (replaces the old R3 round
#               smooth / eroded boulder family in the scatter)
# "outcrop" -> Yavuz row-2 cluster at 50% smart 2x2 for scatter variant 12
# "giant"   -> curated Yavuz 1:1 giant formation for scatter variant 18 (None = R3 giant stays)
YAVUZ_BIOME = {
    "EmeraldMeadow": {"boulder": ("gray", 0, 4), "boulder2": ("gray", 0, 5), "outcrop": ("gray", 2, 0), "giant": None},
    "AutumnWoodland": {"boulder": ("sandstone", 0, 9), "boulder2": ("granite", 0, 1), "outcrop": ("brown", 2, 0), "giant": None},
    "BorealTaiga": {"boulder": ("slate", 0, 1), "boulder2": ("dark_gray", 0, 4), "outcrop": ("slate", 2, 0), "giant": ("glacier_teal", 3, 7)},
    "SnowyAlpine": {"boulder": ("snowy", 0, 0), "boulder2": ("glacier_teal", 0, 0), "outcrop": ("snowy", 2, 1), "giant": ("snowy", 3, 7)},
    "GloamfenMarsh": {"boulder": ("dark_gray", 0, 0), "boulder2": ("basalt", 0, 0), "outcrop": ("mossy", 2, 3), "giant": None},
    "SunlitSavanna": {"boulder": ("sand_beige", 0, 8), "boulder2": ("limestone", 0, 0), "outcrop": ("sand_beige", 2, 0), "giant": None},
    "SunbakedDesert": {"boulder": ("red_rock", 0, 0), "boulder2": ("limestone", 0, 6), "outcrop": ("sandstone", 2, 0), "giant": ("sandstone", 3, 7)},
    "Rainforest": {"boulder": ("dark_gray", 0, 4), "boulder2": ("dark_gray", 0, 0), "outcrop": ("mossy", 2, 3), "giant": None},
    "HighlandRock": {"boulder": ("granite", 0, 1), "boulder2": ("slate", 0, 1), "outcrop": ("granite", 2, 0), "giant": ("basalt", 3, 6)},
}

# scatter variant -> (tag, bucket) for the Klyssilla land entries
# water scenes -> [(colourway, ramp name), ...]
WATER_KITS = {
    "Beach": [("k_graylt", "COASTAL_GRANITE"), ("k_white", "COASTAL_MAIN"), ("k_slatelt", "HIGHLAND_MAIN")],
    "Pond": [("k_imgray", "MEADOW_MAIN"), ("k_mosslt", "JUNGLE_ALT")],
    "Cenote": [("k_imgray", "MEADOW_MAIN"), ("k_slatelt", "TAIGA_MAIN")],
    "River": [("k_imgray", "MEADOW_MAIN"), ("k_slatelt", "TAIGA_MAIN"), ("k_mosslt", "JUNGLE_ALT")],
    "Swamp": [("k_imdarkgray", "MARSH_DARK"), ("k_dkolive", "MARSH_MAIN"), ("k_mossdk", "JUNGLE_DARK")],
}

# only medium/large water pieces (>= 24 px wide): the tiny 12-18 px bits read as flat tile
# pebbles in the 3/4 world, so riffle/plunge/coast small stones stay procedural
WATER_PIECES = [
    ("pair", "water_cluster", "pair"),
    ("cluster_c", "water_cluster", "cluster_s"),
    ("cluster_a", "water_big", "cluster_a"),
    ("cluster_b", "water_big", "cluster_b"),
    ("b_ledge_1", "water_big", "ledge_1"),
    ("b_ledge_2", "water_big", "ledge_2"),
]
COASTAL_KITS = [
    ("k_graylt", "COASTAL_GRANITE"),
    ("k_white", "COASTAL_MAIN"),
    ("k_imdarkgray", "COASTAL_WET"),
]
COASTAL_PIECES = [
    ("b_ledge_1", "ledge_1"), ("b_ledge_2", "ledge_2"),
    ("b_cluster_big", "cluster_big"), ("b_cluster_small", "cluster_small"),
    ("b_stone_19x24", "stone_a"), ("b_stone_17x14", "stone_b"),
]
SPECIALS = [
    ("gold_vein", 0, 6), ("gold_vein", 2, 0), ("lava", 2, 0), ("lava", 4, 7),
    ("amethyst", 2, 0), ("amethyst", 4, 2), ("ice", 2, 0), ("ice", 4, 3),
    ("marble", 2, 0), ("marble", 4, 6), ("purple", 4, 2), ("purple", 2, 0),
    ("obsidian", 2, 0), ("obsidian", 4, 1), ("basalt", 4, 1), ("granite", 4, 1),
]


# ---------------------------------------------------------------------------
# build
# ---------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--src-dir", default="/home/devank/Downloads")
    args = ap.parse_args()
    src = Path(args.src_dir)
    klyss = np.array(Image.open(src / "Rocks by Klyssilla_Tileset_32x32.png").convert("RGBA"))
    yav_dir = src / "Rock Rock Rock"

    entries = []          # list of dicts (id, biome, group, bucket, source, label, rgba, allowed)
    scatter = []          # (biome, variant, entry_id)
    yav_cache = {}
    kl_cache = {}

    def yavuz_img(sheet):
        if sheet not in yav_cache:
            yav_cache[sheet] = np.array(Image.open(yav_dir / f"{sheet}_isometric.png").convert("RGBA"))
        return yav_cache[sheet]

    def kl_pieces(colourway):
        """Cached A/B pieces + tone maps per colourway for the Kyssilla strips."""
        if colourway not in kl_cache:
            stripA = klyss_strip(klyss, colourway, "A")
            stripB = klyss_strip(klyss, colourway, "B")
            pieces = dict(extract_A(stripA))
            pair_rgb, pair_m = compose(pieces, PAIR_SPEC)
            pieces["pair"] = (pair_rgb, pair_m)
            bpieces = extract_B(stripB)
            for k, v in bpieces.items():
                pieces["b_" + k] = v
            kl_cache[colourway] = (pieces, stripA, stripB)
        return kl_cache[colourway]

    def add(entry_id, biome, group, bucket, source, label, rgba, allowed):
        entries.append({
            "id": entry_id, "biome": biome, "group": group, "bucket": bucket,
            "source": source, "label": label, "rgba": rgba, "allowed": set(allowed),
        })
        return entry_id

    def kl_sprite(colourway, ramp, piece_name):
        pieces, _, _ = kl_pieces(colourway)
        rgb, solid = pieces[piece_name]
        allowed = ramp_allowed(ramp)
        return calm_sprite(rgb, solid, ramp), allowed

    # ---------------- biome land sets -------------------------------------
    for biome in BIOMES:
        kit = P.BIOME_KITS[biome]
        c1, c2 = BIOME_KL[biome]
        r1, r2 = kit.main, kit.alt
        # Klyssilla sprites: (tag, variant, bucket, colourway, ramp, piece)
        ops = [
            ("pair_main", 3, "small", c1, r1, "pair"),
            ("cluster_alt", 10, "small", c2, r2, "cluster_c"),
            ("pair_alt", 14, "small", c2, r2, "pair"),
            ("pile_main", 5, "boulder", c1, r1, "pile"),
            ("pile_alt", 17, "boulder", c2, r2, "pile"),
        ]
        for tag, variant, bucket, cw, ramp, piece in ops:
            rgba, allowed = kl_sprite(cw, ramp, piece)
            eid = add(f"imp_{biome.lower()}_{tag}", biome, "land", bucket, "klyssilla",
                      f"{cw}:{piece}", rgba, allowed)
            scatter.append((biome, variant, eid))
        # Yavuz curated cells
        yb = YAVUZ_BIOME[biome]
        spec = yb.get("boulder")
        if spec:
            sheet, gy, gx = spec
            img = yavuz_img(sheet)
            feat = kit.cap if sheet == "mossy" else (P.SNOW_CAP if sheet == "snowy" else None)
            rgba = make_yavuz(f"{sheet}_isometric.png", gy, gx, img, kit.main, feat)
            allowed = ramp_allowed(kit.main) | (ramp_allowed(feat) if feat is not None else set())
            eid = add(f"imp_{biome.lower()}_yavuz_boulder", biome, "land", "boulder", "yavuz",
                      f"{sheet} r{gy}c{gx}", rgba, allowed)
            scatter.append((biome, 13, eid))
        spec = yb.get("boulder2")
        if spec:
            sheet, gy, gx = spec
            img = yavuz_img(sheet)
            feat = kit.cap if sheet == "mossy" else (P.SNOW_CAP if sheet == "snowy" else None)
            rgba = make_yavuz(f"{sheet}_isometric.png", gy, gx, img, kit.main, feat)
            allowed = ramp_allowed(kit.main) | (ramp_allowed(feat) if feat is not None else set())
            eid = add(f"imp_{biome.lower()}_yavuz_boulder2", biome, "land", "boulder", "yavuz",
                      f"{sheet} r{gy}c{gx}", rgba, allowed)
            scatter.append((biome, 19, eid))
        spec = yb.get("outcrop")
        if spec:
            sheet, gy, gx = spec
            img = yavuz_img(sheet)
            feat = kit.cap if sheet == "mossy" else (P.SNOW_CAP if sheet == "snowy" else None)
            rgba = make_yavuz(f"{sheet}_isometric.png", gy, gx, img, kit.alt, feat, half=True)
            allowed = ramp_allowed(kit.alt) | (ramp_allowed(feat) if feat is not None else set())
            eid = add(f"imp_{biome.lower()}_yavuz_outcrop", biome, "land", "outcrop", "yavuz",
                      f"{sheet} r{gy}c{gx} @50%", rgba, allowed)
            scatter.append((biome, 12, eid))
        spec = yb.get("giant")
        if spec:
            sheet, gy, gx = spec
            img = yavuz_img(sheet)
            feat = kit.cap if sheet == "mossy" else (P.SNOW_CAP if sheet == "snowy" else None)
            rgba = make_yavuz(f"{sheet}_isometric.png", gy, gx, img, kit.main, feat)
            allowed = ramp_allowed(kit.main) | (ramp_allowed(feat) if feat is not None else set())
            eid = add(f"imp_{biome.lower()}_yavuz_giant", biome, "land", "giant", "yavuz",
                      f"{sheet} r{gy}c{gx}", rgba, allowed)
            scatter.append((biome, 18, eid))

    # ---------------- water sets (scene keyed; clusters / ledges only) -----
    for scene, kits in WATER_KITS.items():
        for cw, ramp_name in kits:
            ramp = getattr(P, ramp_name)
            for piece, bucket, tag in WATER_PIECES:
                rgba, allowed = kl_sprite(cw, ramp, piece)
                add(f"imp_{scene.lower()}_{tag}_{cw}", scene, "water", bucket, "klyssilla",
                    f"{cw}:{piece}", rgba, allowed)

    # ---------------- coastal pool ----------------------------------------
    for cw, ramp_name in COASTAL_KITS:
        ramp = getattr(P, ramp_name)
        for piece, tag in COASTAL_PIECES:
            rgba, allowed = kl_sprite(cw, ramp, piece)
            add(f"imp_coastal_{tag}_{cw}", "Coastal", "coastal", "coastal", "klyssilla",
                f"{cw}:{piece}", rgba, allowed)

    # ---------------- specials (Yavuz fixed ramps) -------------------------
    for sheet, gy, gx in SPECIALS:
        img = yavuz_img(sheet)
        ramp, feat, _label = NP.YAVUZ_MAP[sheet]
        rgba = make_yavuz(f"{sheet}_isometric.png", gy, gx, img, ramp, feat)
        allowed = ramp_allowed(ramp) | (ramp_allowed(feat) if feat is not None else set())
        add(f"imp_special_{sheet}_r{gy}c{gx}", "Special", "special", "special", "yavuz",
            f"{sheet} r{gy}c{gx}", rgba, allowed)

    # ---------------- QA gate (before packing) ----------------------------
    problems = []
    for e in entries:
        rgba = e["rgba"]
        al = set(int(v) for v in np.unique(rgba[..., 3]))
        if not al <= {0, 255, 42, 78, 122}:
            problems.append((e["id"], "alpha", sorted(al)))
        if (rgba[rgba[..., 3] == 0][:, :3] != 0).any():
            problems.append((e["id"], "transparent rgb not zero"))
        rgb255 = rgba[rgba[..., 3] == 255][:, :3]
        cols = set(tuple(int(v) for v in c) for c in np.unique(rgb255, axis=0))
        bad = cols - e["allowed"]
        if bad:
            problems.append((e["id"], "colors", sorted(bad)[:4]))
        soft = (rgba[..., 3] > 0) & (rgba[..., 3] < 255)
        if soft.any() and not (rgba[soft][:, :3] == np.array(SHADOW_RGB)).all():
            problems.append((e["id"], "soft shadow rgb"))
        h, w = rgba.shape[:2]
        if h <= CONTACT_ROWS or w < 1:
            problems.append((e["id"], "too small"))
        # bottom 4 rows must be shadow-only (no opaque art)
        if (rgba[h - CONTACT_ROWS:h, :, 3] == 255).any():
            problems.append((e["id"], "opaque in shadow band"))
        # opaque art must touch the contact row (h-1-CONTACT_ROWS) somewhere
        if not (rgba[h - 1 - CONTACT_ROWS, :, 3] == 255).any():
            problems.append((e["id"], "no contact row"))
    if problems:
        for p in problems[:20]:
            print("QA FAIL:", p)
        raise SystemExit(f"QA failed with {len(problems)} problems")
    print(f"QA passed: {len(entries)} entries, {len(scatter)} scatter overrides")

    # ---------------- pack atlas ------------------------------------------
    entries.sort(key=lambda e: (e["group"], e["biome"], e["bucket"], e["id"]))
    for i, e in enumerate(entries):
        e["index"] = i
    by_id = {e["id"]: e for e in entries}
    max_w, pad = 1024, 2
    x, y, row_h = pad, pad, 0
    for e in entries:
        h, w = e["rgba"].shape[:2]
        if x + w + pad > max_w:
            x = pad
            y += row_h + pad
            row_h = 0
        e["x"], e["y"] = x, y
        x += w + pad
        row_h = max(row_h, h)
    atlas_w = max_w
    atlas_h = int(math.ceil((y + row_h + pad) / 4.0) * 4)
    atlas = np.zeros((atlas_h, atlas_w, 4), np.uint8)
    for e in entries:
        h, w = e["rgba"].shape[:2]
        atlas[e["y"]:e["y"] + h, e["x"]:e["x"] + w] = e["rgba"]
    OUT_ATLAS.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(atlas, "RGBA").save(OUT_ATLAS, optimize=True)

    atlas_bytes = OUT_ATLAS.read_bytes()
    atlas_sha = hashlib.sha256(atlas_bytes).hexdigest()

    # ---------------- write Rust data --------------------------------------
    rs = []
    rs.append("// @generated by tools/rock_import/build_imported_library.py — do not edit by hand.")
    rs.append("// Imported rocks normalised to the R3 look: Klyssilla top-down 32x32 pack")
    rs.append("// (land scatter, in-water rocks + shore stones, coastal ledges) and curated")
    rs.append("// Yavuz CC0 isometric rocks (boulders, outcrops, giants, special formations).")
    rs.append("// Every sprite carries the R3 1 px warm-umber ring + 4-row contact shadow band.")
    rs.append("")
    rs.append("#![allow(dead_code)]")
    rs.append("")
    rs.append("pub const IMPORTED_ROCK_ATLAS_PNG: &[u8] = include_bytes!(\"../../assets/rocks/imported_atlas.png\");")
    rs.append(f"pub const IMPORTED_ROCK_ATLAS_W: u32 = {atlas_w};")
    rs.append(f"pub const IMPORTED_ROCK_ATLAS_H: u32 = {atlas_h};")
    rs.append("")
    rs.append("#[derive(Clone, Copy, Debug)]")
    rs.append("pub struct ImportedRockMeta {")
    rs.append("    pub id: &'static str,")
    rs.append("    pub biome: &'static str,")
    rs.append("    pub group: &'static str,")
    rs.append("    pub bucket: &'static str,")
    rs.append("    pub source: &'static str,")
    rs.append("    pub label: &'static str,")
    rs.append("    pub x: u32,")
    rs.append("    pub y: u32,")
    rs.append("    pub w: u32,")
    rs.append("    pub h: u32,")
    rs.append("    pub base_offset_y: u32,")
    rs.append("}")
    rs.append("")
    rs.append("pub const IMPORTED_ROCK_ENTRIES: &[ImportedRockMeta] = &[")
    for e in entries:
        h, w = e["rgba"].shape[:2]
        rs.append(
            "    ImportedRockMeta { "
            f'id: "{e["id"]}", biome: "{e["biome"]}", group: "{e["group"]}", bucket: "{e["bucket"]}", '
            f'source: "{e["source"]}", label: "{e["label"]}", x: {e["x"]}, y: {e["y"]}, '
            f"w: {w}, h: {h}, base_offset_y: {CONTACT_ROWS} }},"
        )
    rs.append("];")
    rs.append("")
    rs.append("/// `(biome key, PropKind::Rock scatter variant 0..20, entry index)` overrides.")
    rs.append("pub const IMPORTED_SCATTER: &[(&str, u8, u16)] = &[")
    for biome, variant, eid in sorted(scatter, key=lambda t: (t[0], t[1])):
        rs.append(f'    ("{biome}", {variant}, {by_id[eid]["index"]}),')
    rs.append("];")
    rs.append("")
    OUT_RS.write_text("\n".join(rs))

    # ---------------- manifest ---------------------------------------------
    counts = {}
    for e in entries:
        key = f'{e["group"]}/{e["bucket"]}'
        counts[key] = counts.get(key, 0) + 1
    manifest = {
        "schema_version": 1,
        "generated_by": "tools/rock_import/build_imported_library.py",
        "atlas": {
            "path": "assets/rocks/imported_atlas.png",
            "width": atlas_w, "height": atlas_h, "padding_px": pad,
            "bytes": len(atlas_bytes), "sha256": atlas_sha,
        },
        "sources": {
            "klyssilla": {
                "title": "Rocks - Asset Pack (32x32)",
                "author": "Klyssilla",
                "url": "https://klyssilla.itch.io/rocks-asset-pack-32x32",
                "terms": "Personal & commercial use allowed; free to modify; credit optional; may not resell, repackage or redistribute (also modified). Raw sheet kept outside the repo; only normalised in-game sprites are embedded.",
            },
            "yavuz": {
                "title": "Isometric Rock Pack - 1000 Unique Pixel Art Rocks",
                "author": "Yavuz",
                "url": "https://arsden.itch.io/isometric-rock-pack-1000-unique-pixel-art-rocks",
                "terms": "CC0 (page text: ALL FREE <3 CC0).",
            },
        },
        "contact_shadow": {"rgb": list(SHADOW_RGB), "alpha_levels": [122, 78, 42], "rows": CONTACT_ROWS},
        "counts": {"total": len(entries), "scatter_overrides": len(scatter), "by_group_bucket": counts},
        "qa": {"all_checks_passed": True, "problems": 0},
        "scatter": [{"biome": b, "variant": v, "entry": eid, "entry_index": by_id[eid]["index"]} for b, v, eid in sorted(scatter)],
        "entries": [
            {
                "id": e["id"], "biome": e["biome"], "group": e["group"], "bucket": e["bucket"],
                "source": e["source"], "label": e["label"],
                "x": e["x"], "y": e["y"], "w": int(e["rgba"].shape[1]), "h": int(e["rgba"].shape[0]),
                "base_offset_y": CONTACT_ROWS,
                "source_hash": hashlib.sha256(np.ascontiguousarray(e["rgba"]).tobytes()).hexdigest()[:16],
            }
            for e in entries
        ],
    }
    OUT_MANIFEST.write_text(json.dumps(manifest, indent=1))
    print(f"atlas {atlas_w}x{atlas_h} ({len(atlas_bytes)//1024} KB) -> {OUT_ATLAS}")
    print(f"rust data -> {OUT_RS}")

    # ---------------- review boards ---------------------------------------
    board_dir = BOARD_DIR
    board_dir.mkdir(parents=True, exist_ok=True)
    _boards(entries, by_id, scatter, P, board_dir, yav_dir)


def _boards(entries, by_id, scatter, P, board_dir, yav_dir):
    font = NP.get_font(12)
    font_b = NP.get_font(15)
    font_s = NP.get_font(10)
    S = 2

    # ---- Board 1: per-biome imported scatter (what the game now shows) ----
    rows = []
    for biome in BIOMES:
        items = [(v, by_id[eid]) for (b, v, eid) in scatter if b == biome]
        items.sort()
        rows.append((biome, items))
    row_h = 282
    W = 1500
    H = 62 + len(rows) * row_h
    board = Image.new("RGBA", (W, H), (26, 28, 34, 255))
    d = ImageDraw.Draw(board)
    d.text((14, 8), "Imported rocks in every biome's PropKind::Rock scatter (normalised to R3 ramps, 2x)", fill=(255, 255, 255), font=font_b)
    d.text((14, 34), "Labels = scatter variant index (v4/v11 pebbles, v3/v10 small, v5/v17/v13 boulders, v12 outcrop, v18 giant). Grounds = R3 preview swatches.", fill=(190, 200, 210), font=font_s)
    avail = row_h - 12 - 26 - 24
    for ri, (biome, items) in enumerate(rows):
        cy = 62 + ri * row_h
        g = P.BIOME_KITS[biome].ground
        d.rectangle([10, cy, W - 10, cy + row_h - 12], fill=tuple(g) + (255,))
        d.text((18, cy + 4), biome, fill=(18, 18, 18), font=font)
        x = 18
        for v, e in items:
            rgba = e["rgba"]
            im = Image.fromarray(rgba, "RGBA")
            im2 = im.resize((im.width * S, im.height * S), Image.NEAREST)
            if x + im2.width > W - 16:
                break
            top = cy + 24 + max(0, (avail - im2.height) // 2)
            board.alpha_composite(im2, (x, top))
            d.text((x, cy + row_h - 26), f"v{v}", fill=(18, 18, 18), font=font_s)
            x += max(im2.width, 34) + 10
    board.convert("RGB").save(board_dir / "rocks_import_biome_scatter_2x.png")

    # ---- Board 2: imported in-water rocks per scene -----------------------
    scenes = list(WATER_KITS.keys())
    row_h = 178
    W = 1300
    H = 62 + len(scenes) * row_h
    board = Image.new("RGBA", (W, H), (26, 28, 34, 255))
    d = ImageDraw.Draw(board)
    d.text((14, 8), "Rocks for water: imported in-water clusters / ledges per water scene (2x); small riffle stones + shore stones stay project art", fill=(255, 255, 255), font=font_b)
    d.text((14, 34), "Cyan rims stripped; submerge_water_rock() cuts the waterline, tints submerged rows and draws the foam collar in the game palette.", fill=(190, 200, 210), font=font_s)
    water_bg = {"Beach": (58, 146, 190), "Pond": (92, 164, 152), "Cenote": (56, 140, 170), "River": (78, 160, 204), "Swamp": (58, 84, 64)}
    for si, scene in enumerate(scenes):
        cy = 62 + si * row_h
        d.rectangle([10, cy, W - 10, cy + row_h - 12], fill=water_bg[scene] + (255,))
        d.text((18, cy + 4), scene, fill=(255, 255, 255), font=font)
        x = 18
        for bucket in ["water_cluster", "water_big"]:
            pool = [e for e in entries if e["group"] == "water" and e["biome"] == scene and e["bucket"] == bucket]
            for e in pool[:3]:
                im = Image.fromarray(e["rgba"], "RGBA")
                im2 = im.resize((im.width * S, im.height * S), Image.NEAREST)
                if x + im2.width > W - 16:
                    break
                board.alpha_composite(im2, (x, cy + 24))
                d.text((x, cy + row_h - 26), bucket.replace("water_", ""), fill=(255, 255, 255), font=font_s)
                x += im2.width + 8
            x += 10
    board.convert("RGB").save(board_dir / "rocks_import_water_2x.png")


if __name__ == "__main__":
    main()
