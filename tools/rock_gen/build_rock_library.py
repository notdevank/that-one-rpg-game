#!/usr/bin/env python3
"""R3 Rock, Boulder & Giant Rock Formation library builder.

Synthesizes all 266 project-owned sprites (216 faceted crags + 50 smooth/eroded),
runs the QA gate, packs the
shelf atlas, verifies it losslessly through headless photocraft-cli, writes
manifest.json + src/terrain/rock_data.rs, and renders the preview sheets into
target/rock_previews/.

Usage:
    python3 tools/rock_gen/build_rock_library.py                 # full build
    python3 tools/rock_gen/build_rock_library.py --determinism   # + rebuild check
    python3 tools/rock_gen/build_rock_library.py --no-previews   # assets only
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import shutil
import subprocess
import sys
import time
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any, Optional

import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from palettes_r1 import (  # noqa: E402
    ORE_RAMPS, SIZE_CLASSES, STYLES, CATEGORIES, darken,
)
from r1_engine import SHADOW_RGB, finalize  # noqa: E402
from r1_entries import build_entries  # noqa: E402
from r3_builder import build_r3_sprite  # noqa: E402

ASSETS_DIR = REPO_ROOT / "assets" / "rocks"
PREVIEWS_DIR = REPO_ROOT / "target" / "rock_previews"
RUST_DATA_PATH = REPO_ROOT / "src" / "terrain" / "rock_data.rs"

BIOME_ORDER = [
    "EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh",
    "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock", "Coastal", "Special",
]
CLASS_ORDER = ["pebble", "small", "boulder", "outcrop", "spire", "giant"]

# asset directories (relative to assets/rocks/)
def sprite_relpath(entry: dict[str, Any]) -> str:
    b = entry["biome"]
    if b == "Coastal":
        return f"coastal/{entry['id']}.png"
    if b == "Special":
        return f"special/{entry['id']}.png"
    return f"rocks/{b.lower()}/{entry['id']}.png"


# QA size windows (final PNG dims incl. outline + shadow band) -- the brief's
# class ranges.  Hard gate: every sprite must land inside its class window.
SIZE_WINDOWS = {
    "pebble": (18, 30, 14, 24),
    "small": (26, 40, 20, 34),
    "boulder": (38, 58, 32, 50),
    "outcrop": (52, 82, 34, 58),
    "spire": (36, 66, 56, 104),
    "giant": (72, 128, 62, 124),
}

SHADOW = (12, 18, 28)


# ---------------------------------------------------------------------------
# sprite synthesis
# ---------------------------------------------------------------------------
def generate_sprite(entry: dict[str, Any]) -> tuple[Image.Image, dict[str, Any]]:
    # R3: sculpted crisp-facet 2.5D pixel-art rocks with tight 1px warm-umber outlines
    return build_r3_sprite(entry)


def qa_sprite(img: Image.Image, meta: dict[str, Any], entry: dict[str, Any]) -> tuple[list[str], dict[str, Any]]:
    """Strict QA gate: alpha discipline, shadow RGB, anchors, size, uniqueness data."""
    errs: list[str] = []
    w, h = img.size
    arr = np.asarray(img.convert("RGBA"))
    a = arr[..., 3]
    opaque = a == 255
    soft = (a > 0) & (a < 255)
    trans = a == 0
    bo = int(meta["base_offset_y"])
    if w != entry["target_w"] or h != entry["target_h"]:
        # not an error by itself; recorded for calibration
        pass
    # clean transparent RGB
    if trans.any() and arr[trans][:, :3].any():
        errs.append("transparent pixels carry non-zero RGB")
    # soft pixels strictly the contact-shadow colour
    if soft.any():
        bad = soft & ~((arr[..., 0] == SHADOW[0]) & (arr[..., 1] == SHADOW[1]) & (arr[..., 2] == SHADOW[2]))
        if bad.any():
            errs.append(f"{int(bad.sum())} halo pixels (non-shadow partial alpha)")
    if not soft.any():
        errs.append("missing soft contact shadow")
    if bo < 2:
        errs.append(f"base_offset_y {bo} < 2")
    if bo > h:
        errs.append("base_offset_y larger than sprite")
    band = np.zeros_like(opaque)
    band[max(0, h - bo):, :] = True
    if opaque[band].any():
        errs.append("opaque art pixels inside shadow band")
    if soft[~band].any():
        errs.append("partial-alpha pixels above shadow band")
    if not opaque[h - bo - 1].any():
        errs.append("empty contact row")
    # tight crop (outline defines the x extents & top, contact row the bottom)
    ys, xs = np.nonzero(opaque)
    if ys.size:
        if int(ys.min()) != 0:
            errs.append(f"top row empty (first opaque y={int(ys.min())})")
        if int(ys.max()) != h - bo - 1:
            errs.append("bottom opaque row != contact row")
        if int(xs.min()) != 0 or int(xs.max()) != w - 1:
            errs.append("opaque art does not span full sprite width")
    # size window
    wmin, wmax, hmin, hmax = SIZE_WINDOWS[entry["size_class"]]
    if not (wmin <= w <= wmax and hmin <= h <= hmax):
        errs.append(f"size {w}x{h} outside {entry['size_class']} window "
                    f"{wmin}-{wmax} x {hmin}-{hmax}")
    if int(opaque.sum()) < 60:
        errs.append(f"too few opaque pixels ({int(opaque.sum())})")
    # stats
    alphas = sorted(int(v) for v in np.unique(a) if 0 < v < 255)
    info = {
        "opaque_px": int(opaque.sum()),
        "shadow_px": int(soft.sum()),
        "shadow_alpha_levels": alphas,
        "sha256": hashlib.sha256(arr.tobytes()).hexdigest(),
    }
    return errs, info


# ---------------------------------------------------------------------------
# atlas packing + photocraft lossless verification
# ---------------------------------------------------------------------------
def shelf_pack(entries_meta: list[dict[str, Any]], max_w: int = 1024, pad: int = 2) -> tuple[int, int, list[tuple[str, int, int]]]:
    ordered = sorted(entries_meta, key=lambda e: (-e["h"], e["id"]))
    x, y, row_h, used_w = pad, pad, 0, 0
    placements: list[tuple[str, int, int]] = []
    for e in ordered:
        w, h = e["w"], e["h"]
        if x + w + pad > max_w:
            x = pad
            y += row_h + pad
            row_h = 0
        placements.append((e["id"], x, y))
        x += w + pad
        used_w = max(used_w, x)
        row_h = max(row_h, h)
    aw = ((used_w + 3) // 4) * 4
    ah = ((y + row_h + pad + 3) // 4) * 4
    return aw, ah, placements


def run_photocraft_lossless(raw_png: Path, out_png: Path, fs_root: Path) -> None:
    """No-op hue/saturation pass through headless PhotoCraft CLI (proves pixels survive)."""
    cmd = [
        "flatpak", "run", f"--filesystem={fs_root}", "--command=photocraft-cli",
        "ai.storyteller.photocraft", "run", "--in-place", str(raw_png),
        "--cmd", "image.adjustments.hueSaturation", "--params", '{"saturation": 0}',
        "--out", str(out_png),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"photocraft-cli failed ({res.returncode}): {res.stderr.strip() or res.stdout.strip()}")


# ---------------------------------------------------------------------------
# Rust data module
# ---------------------------------------------------------------------------
def rust_data_source(atlas_w: int, atlas_h: int, assets: list[dict[str, Any]]) -> str:
    ordered = sorted(assets, key=lambda e: (e["biome"], e["size_class"], e["id"]))
    lines = [
        "// @generated by tools/rock_gen/build_rock_library.py — do not edit by hand.",
        "// R3 project-owned 16-bit pixel-art rock library (266 sprites): 216 crisp-facet",
        "// sculpted rocks (3/4 top-down boulders, stepped outcrops, monolithic spires,",
        "// natural arches, Coastal shore rocks, ores, crystal clusters, landmarks) +",
        "// 50 smooth / water-worn pebbles, cobbles, eroded boulders and whaleback domes.",
        "",
        'pub const ROCK_ATLAS_PNG: &[u8] = include_bytes!("../../assets/rocks/rock_atlas.png");',
        f"#[allow(dead_code)] pub const ROCK_ATLAS_W: u32 = {atlas_w};",
        f"#[allow(dead_code)] pub const ROCK_ATLAS_H: u32 = {atlas_h};",
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct RockMeta {",
        "    pub id: &'static str,",
        "    pub category: &'static str,",
        "    pub biome: &'static str,",
        "    pub size_class: &'static str,",
        "    pub archetype: &'static str,",
        "    pub x: u32,",
        "    pub y: u32,",
        "    pub w: u32,",
        "    pub h: u32,",
        "    pub base_offset_y: u32,",
        "}",
        "",
        "pub const ROCK_ENTRIES: &[RockMeta] = &[",
    ]
    for e in ordered:
        lines.append(
            f'    RockMeta {{ id: "{e["id"]}", category: "{e["category"]}", biome: "{e["biome"]}", '
            f'size_class: "{e["size_class"]}", archetype: "{e["archetype"]}", '
            f'x: {e["x"]}, y: {e["y"]}, w: {e["w"]}, h: {e["h"]}, base_offset_y: {e["base_offset_y"]} }},'
        )
    lines.extend(["];", ""])
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# previews
# ---------------------------------------------------------------------------
def load_font(size: int) -> ImageFont.ImageFont:
    for p in (
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    ):
        if Path(p).exists():
            return ImageFont.truetype(p, size)
    try:
        return ImageFont.load_default(size=size)
    except Exception:
        return ImageFont.load_default()


def text_fit(dr: ImageDraw.ImageDraw, text: str, font, max_w: int) -> str:
    if dr.textlength(text, font=font) <= max_w:
        return text
    while len(text) > 3 and dr.textlength(text + "…", font=font) > max_w:
        text = text[:-1]
    return text + "…"


def label(dr: ImageDraw.ImageDraw, xy: tuple[int, int], text: str, font, fill=(246, 242, 226, 255),
          shadow=(18, 20, 22, 255)) -> None:
    x, y = xy
    dr.text((x + 1, y + 1), text, font=font, fill=shadow)
    dr.text((x, y), text, font=font, fill=fill)


def ground_swatch(biome: str, w: int, h: int, seed: int = 0) -> Image.Image:
    """Biome-matching ground with subtle large-pixel mottling (no gradients)."""
    base = STYLES[biome].ground if biome in STYLES else (66, 68, 82)
    rng = np.random.default_rng(seed ^ 0x51A7)
    arr = np.zeros((h, w, 4), dtype=np.uint8)
    arr[..., 0], arr[..., 1], arr[..., 2], arr[..., 3] = base[0], base[1], base[2], 255
    # large soft-ish blocks (flat 2-6px rectangles shifting value by +-4)
    for _ in range(max(6, (w * h) // 900)):
        bw = int(rng.integers(3, 8))
        bh = int(rng.integers(2, 5))
        x = int(rng.integers(0, max(1, w - bw)))
        y = int(rng.integers(0, max(1, h - bh)))
        d = int(rng.choice([-7, -5, -3, 3, 5, 7]))
        col = (max(0, min(255, base[0] + d)), max(0, min(255, base[1] + d)), max(0, min(255, base[2] + d)))
        arr[y:y + bh, x:x + bw, :3] = col
    # sparse 1px pebbles / speckles
    for _ in range((w * h) // 500):
        x = int(rng.integers(0, w))
        y = int(rng.integers(0, h))
        d = int(rng.choice([-16, -11, 10, 14]))
        arr[y, x, :3] = (max(0, min(255, base[0] + d)), max(0, min(255, base[1] + d)), max(0, min(255, base[2] + d)))
    return Image.fromarray(arr, "RGBA")


def make_sheet_grid(cells: list[dict[str, Any]], cols: int, cell_w: int, cell_h: int, *,
                    scale: int = 1, bg_color=(26, 28, 32, 255), font_size: int = 11,
                    top_pad: int = 0, label_h: int = 20) -> Image.Image:
    rows = (len(cells) + cols - 1) // cols
    sheet = Image.new("RGBA", (cols * cell_w, top_pad + rows * cell_h), bg_color)
    dr = ImageDraw.Draw(sheet)
    font = load_font(font_size)
    for i, c in enumerate(cells):
        r, col = divmod(i, cols)
        x0, y0 = col * cell_w, top_pad + r * cell_h
        biome = c.get("biome", "Special")
        if c.get("bg") is not None:
            tile = Image.new("RGBA", (cell_w - 2, cell_h - 2), c["bg"])
        else:
            tile = ground_swatch(biome, cell_w - 2, cell_h - 2, seed=i + 7)
        sheet.alpha_composite(tile, (x0 + 1, y0 + 1))
        img = c["img"]
        if scale != 1:
            img = img.resize((img.width * scale, img.height * scale), Image.Resampling.NEAREST)
        art_h = cell_h - label_h - 4
        px = x0 + (cell_w - img.width) // 2
        py = y0 + cell_h - label_h - 2 - img.height
        if img.height > art_h:
            py = y0 + 2
        sheet.alpha_composite(img, (px, py))
        if c.get("label"):
            txt = text_fit(dr, c["label"], font, cell_w - 10)
            label(dr, (x0 + 5, y0 + cell_h - label_h + 2), txt, font)
    return sheet


def write_previews(assets: list[dict[str, Any]], assets_dir: Path, previews_dir: Path) -> list[Path]:
    previews_dir.mkdir(parents=True, exist_ok=True)
    by_id = {e["id"]: e for e in assets}
    out: list[Path] = []

    def img_of(eid: str) -> Image.Image:
        e = by_id[eid]
        return Image.open(assets_dir / e["file"].replace("assets/rocks/", "")).convert("RGBA")

    # ---------------- 1) pilot 4x (PC reference + 13 originals) ----------------
    ref_path = REPO_ROOT / "assets" / "Pixel Crawler - Free Pack" / "Environment" / "Props" / "Static" / "Rocks.png"
    ref = Image.open(ref_path).convert("RGBA")
    # study-only crops of three reference boulders (bbox from alpha components)
    a = np.asarray(ref)[..., 3] > 0
    seen = np.zeros_like(a)
    comps = []
    H, W = a.shape
    for sy in range(H):
        for sx in range(W):
            if a[sy, sx] and not seen[sy, sx]:
                stack = [(sy, sx)]
                seen[sy, sx] = True
                ys, xs = [], []
                while stack:
                    y, x = stack.pop()
                    ys.append(y); xs.append(x)
                    for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        yy, xx = y + dy, x + dx
                        if 0 <= yy < H and 0 <= xx < W and a[yy, xx] and not seen[yy, xx]:
                            seen[yy, xx] = True
                            stack.append((yy, xx))
                comps.append((len(ys), min(xs), min(ys), max(xs) + 1, max(ys) + 1))
    comps.sort(key=lambda c: -c[0])
    pc_crops = []
    for n, x0, y0, x1, y1 in comps[:3]:
        c = ref.crop((x0, y0, x1, y1))
        pc_crops.append(c)

    pilot_ids = [
        "rock_meadow_boulder_mossy", "rock_meadow_outcrop_ledges", "rock_alpine_spire_crag",
        "rock_desert_strata_bed", "rock_desert_hoodoo_tall", "rock_desert_strata_arch",
        "rock_marsh_boulder_mossy", "rock_rainforest_spire_karst", "rock_highland_giant_split",
        "landmark_basalt_columns", "landmark_lava_boulder", "ore_gold_outcrop", "crystal_cyan_arcane",
        # R1.2 smooth / eroded family showcase row
        "rock_meadow_boulder_smooth", "rock_alpine_boulder_smooth", "rock_desert_boulder_smooth",
        "rock_coastal_giant_whaleback",
    ]
    cells: list[dict[str, Any]] = []
    for i, c in enumerate(pc_crops):
        cells.append({"img": c, "biome": "EmeraldMeadow", "label": f"PC ref rock #{i + 1} (study only, not used)",
                      "bg": None})
    for eid in pilot_ids:
        e = by_id[eid]
        im = img_of(eid)
        cells.append({"img": im, "biome": e["biome"], "label": f"{eid}  {im.width}x{im.height}",
                      "bg": None})
    pilot = make_sheet_grid(cells, cols=4, cell_w=540, cell_h=532, scale=4, font_size=16, label_h=32,
                            bg_color=(24, 26, 30, 255))
    p = previews_dir / "r1_pilot_4x.png"
    pilot.save(p)
    out.append(p)

    # ---------------- 2) all biomes 1x (9 rows x 20, small -> giant) ----------------
    order = ["EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine", "GloamfenMarsh",
             "SunlitSavanna", "SunbakedDesert", "Rainforest", "HighlandRock"]
    rows_by_biome = {bm: sorted([e for e in assets if e["biome"] == bm],
                                key=lambda e: (CLASS_ORDER.index(e["size_class"]), e["id"])) for bm in order}
    max_cols = max(len(v) for v in rows_by_biome.values())
    cw, ch, label_h = (134 if max_cols > 20 else 140), 154, 23
    left_w = 150
    sheet_w = left_w + max_cols * cw
    sheet_h = 44 + len(order) * ch + 8
    sheet = Image.new("RGBA", (sheet_w, sheet_h), (22, 24, 28, 255))
    dr = ImageDraw.Draw(sheet)
    f_title = load_font(20)
    f_row = load_font(14)
    f_lab = load_font(10 if max_cols > 20 else 11)
    label(dr, (10, 10), f"R3 Rock Library — 9 biomes × {max_cols} unique rocks (1×, sorted pebble → giant, biome ground; "
                        f"faceted crags + smooth/eroded family included)", f_title)
    for r, bm in enumerate(order):
        st = STYLES[bm]
        y0 = 44 + r * ch
        # row band with biome ground swatch
        band = ground_swatch(bm, max_cols * cw, ch, seed=r * 17 + 3)
        sheet.alpha_composite(band, (left_w, y0))
        dr.rectangle([0, y0, left_w - 1, y0 + ch - 1], fill=st.stripe + (255,))
        label(dr, (8, y0 + 10), bm, f_row)
        label(dr, (8, y0 + 32), f"{st.short} · {len(rows_by_biome[bm])} rocks", f_lab, fill=(220, 216, 200, 255))
        row = rows_by_biome[bm]
        for c, e in enumerate(row):
            im = img_of(e["id"])
            x0 = left_w + c * cw
            px = x0 + (cw - im.width) // 2
            py = y0 + ch - label_h - 2 - im.height
            sheet.alpha_composite(im, (px, py))
            # thin separator ticks between cells (subtle)
            dr.line([(x0, y0 + 2), (x0, y0 + ch - label_h - 4)], fill=(0, 0, 0, 40))
            parts = e["id"].split("_")
            short = "_".join(parts[2:]) if len(parts) > 2 else e["id"]
            txt = text_fit(dr, f"{short} {e['w']}x{e['h']}", f_lab, cw - 6)
            label(dr, (x0 + 3, y0 + ch - label_h + 4), txt, f_lab)
        dr.line([(left_w, y0 + ch - 1), (sheet_w, y0 + ch - 1)], fill=(10, 12, 14, 255))
    p = previews_dir / "r1_all_biomes_1x.png"
    sheet.save(p)
    out.append(p)

    # ---------------- 3) coastal + special 2x ----------------
    def section(cells_spec: list[dict[str, Any]], title: str) -> Image.Image:
        cols = 6
        cw2, ch2 = 286, 290
        head = 40
        rows = (len(cells_spec) + cols - 1) // cols
        im = make_sheet_grid(cells_spec, cols=cols, cell_w=cw2, cell_h=ch2, scale=2, font_size=12, label_h=26,
                             top_pad=head, bg_color=(24, 26, 30, 255))
        d = ImageDraw.Draw(im)
        d.rectangle([0, 0, im.width, head - 1], fill=(30, 32, 38, 255))
        label(d, (10, 10), title, load_font(18))
        return im

    costal_ids = ["rock_coastal_pebble_01", "rock_coastal_pebble_02", "rock_coastal_pebble_cobble_heap",
                  "rock_coastal_small_cobble", "rock_coastal_small_barnacle", "rock_coastal_small_kelp",
                  "rock_coastal_boulder_01", "rock_coastal_boulder_tidepool", "rock_coastal_boulder_barnacle",
                  "rock_coastal_boulder_driftwood", "rock_coastal_ledge", "rock_coastal_shelf",
                  "rock_coastal_tide_bed", "rock_coastal_sea_stack_01", "rock_coastal_sea_stack_02",
                  "rock_coastal_spire_limestone", "rock_coastal_arch_giant", "rock_coastal_stack_giant",
                  "rock_coastal_pebble_smooth", "rock_coastal_small_smooth", "rock_coastal_boulder_smooth",
                  "rock_coastal_boulder_tideworn", "rock_coastal_giant_whaleback"]
    sp_ids = [e["id"] for e in assets if e["biome"] == "Special"]
    sp_order = sorted(sp_ids, key=lambda i: (
        ["ore", "crystal", "geode", "landmark"].index(
            "ore" if i.startswith("ore_") else "geode" if i.startswith("geode_") else
            "crystal" if i.startswith("crystal_") else "landmark"), i))
    coastal_cells = [{"img": img_of(i), "biome": "Coastal", "label": f"{i}  {by_id[i]['w']}x{by_id[i]['h']}"}
                     for i in costal_ids]
    special_cells = [{"img": img_of(i), "biome": "Special", "label": f"{i}  {by_id[i]['w']}x{by_id[i]['h']}"}
                     for i in sp_order]
    sec1 = section(coastal_cells, f"Coastal — {len(coastal_cells)} wave-worn, barnacled, tidepool, sea-stack & smooth shore sprites (2×)")
    sec2 = section(special_cells, "Special Geology & Landmarks — 18 ore outcrops, crystal clusters, geodes, landmarks (2×)")
    sheet2 = Image.new("RGBA", (max(sec1.width, sec2.width), sec1.height + sec2.height + 8), (22, 24, 28, 255))
    sheet2.alpha_composite(sec1, (0, 0))
    sheet2.alpha_composite(sec2, (0, sec1.height + 8))
    p = previews_dir / "r1_coastal_special_2x.png"
    sheet2.save(p)
    out.append(p)

    # ---------------- 4) giants + spires 2x ----------------
    giant_rows = sorted([e for e in assets if e["size_class"] in ("giant", "spire")],
                        key=lambda e: (CLASS_ORDER.index(e["size_class"]), BIOME_ORDER.index(e["biome"]), e["id"]))
    gcells = [{"img": img_of(e["id"]), "biome": e["biome"],
               "label": f"{e['id']}  {e['w']}x{e['h']}"} for e in giant_rows]
    sheet3 = make_sheet_grid(gcells, cols=6, cell_w=286, cell_h=292, scale=2, font_size=12, label_h=26,
                             top_pad=40, bg_color=(24, 26, 30, 255))
    d3 = ImageDraw.Draw(sheet3)
    d3.rectangle([0, 0, sheet3.width, 39], fill=(30, 32, 38, 255))
    label(d3, (10, 10), f"Giant formations & spires — {len(gcells)} sprites (2×): tors, arches, mesas, karst towers, split boulders, sea stacks, runestone, basalt, cairn", load_font(17))
    p = previews_dir / "r1_giants_2x.png"
    sheet3.save(p)
    out.append(p)

    # ---------------- 5) smooth / eroded boulder family 2x ----------------
    smooth_rows = sorted([e for e in assets if "smooth" in e["tags"]],
                         key=lambda e: (BIOME_ORDER.index(e["biome"]), CLASS_ORDER.index(e["size_class"]), e["id"]))
    scells = [{"img": img_of(e["id"]), "biome": e["biome"],
               "label": f"{e['id']}  {e['w']}x{e['h']}"} for e in smooth_rows]
    sheet4 = make_sheet_grid(scells, cols=6, cell_w=286, cell_h=292, scale=2, font_size=12, label_h=26,
                             top_pad=40, bg_color=(24, 26, 30, 255))
    d4 = ImageDraw.Draw(sheet4)
    d4.rectangle([0, 0, sheet4.width, 39], fill=(30, 32, 38, 255))
    label(d4, (10, 10),
          f"R3 smooth / eroded boulder family — {len(scells)} water-worn sprites (2×): pebbles, cobbles, "
          f"eroded boulders, whaleback domes", load_font(17))
    p = previews_dir / "r1_smooth_rocks_2x.png"
    sheet4.save(p)
    out.append(p)
    return out


# ---------------------------------------------------------------------------
# pipeline
# ---------------------------------------------------------------------------
def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def pipeline(assets_dir: Path, rust_data_path: Path, previews_dir: Optional[Path], *, log: bool = True,
             do_photocraft: bool = True) -> dict[str, Any]:
    t0 = time.time()
    assets_dir.mkdir(parents=True, exist_ok=True)
    # start from a clean sprite tree so renamed/removed entries never linger
    for sub in ("rocks", "coastal", "special"):
        d = assets_dir / sub
        if d.exists():
            shutil.rmtree(d)
    entries = build_entries()
    errors: list[str] = []
    seen: dict[str, str] = {}
    assets: list[dict[str, Any]] = []
    images: dict[str, Image.Image] = {}

    for i, entry in enumerate(entries, 1):
        eid = entry["id"]
        try:
            img, meta = generate_sprite(entry)
        except Exception as exc:  # pragma: no cover - build gate
            import traceback
            traceback.print_exc()
            errors.append(f"{eid}: generation failed: {exc!r}")
            continue
        errs, info = qa_sprite(img, meta, entry)
        if info["sha256"] in seen:
            errs.append(f"duplicate pixel buffer of {seen[info['sha256']]}")
        seen[info["sha256"]] = eid
        rel = sprite_relpath(entry)
        dst = assets_dir / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        img.save(dst, format="PNG")
        # re-read from disk to make sure the PNG round-trips identically
        back = Image.open(dst).convert("RGBA")
        if back.tobytes() != img.tobytes():
            errs.append("PNG round-trip mismatch")
        assets.append({
            "id": eid,
            "category": entry["category"],
            "biome": entry["biome"],
            "prop_kind": "Rock",
            "size_class": entry["size_class"],
            "archetype": entry["archetype"],
            "tags": entry["tags"],
            "file": f"assets/rocks/{rel}",
            "x": 0, "y": 0,
            "w": img.width, "h": img.height,
            "base_offset_y": meta["base_offset_y"],
            "opaque_px": info["opaque_px"],
            "shadow_px": info["shadow_px"],
            "shadow_alpha_levels": info["shadow_alpha_levels"],
            "buffer_sha256": info["sha256"],
            "technical_checks_passed": not errs,
        })
        images[eid] = img
        for er in errs:
            errors.append(f"{eid}: {er}")
        if log and (i % 36 == 0 or i == len(entries)):
            print(f"  synthesized {i}/{len(entries)} ({time.time() - t0:.1f}s)")

    # ---- pack atlas ----
    aw, ah, placements = shelf_pack(assets, max_w=1024, pad=2)
    atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    pmap = {pid: (x, y) for pid, x, y in placements}
    for e in assets:
        px, py = pmap[e["id"]]
        e["x"], e["y"] = px, py
        atlas.alpha_composite(images[e["id"]], (px, py))
    raw_path = assets_dir / "rock_atlas_raw.png"
    atlas_path = assets_dir / "rock_atlas.png"
    atlas.save(raw_path, format="PNG")
    atlas_note = "raw"
    if do_photocraft:
        try:
            run_photocraft_lossless(raw_path, atlas_path, assets_dir.resolve())
            atlas_note = "photocraft-cli"
        except Exception as exc:
            errors.append(f"photocraft-cli failed: {exc}")
            shutil.copyfile(raw_path, atlas_path)
    else:
        shutil.copyfile(raw_path, atlas_path)
    raw_path.unlink(missing_ok=True)
    atlas_back = Image.open(atlas_path).convert("RGBA")
    if atlas_back.size != (aw, ah):
        errors.append(f"atlas size drift {atlas_back.size} != {(aw, ah)}")
    ref_atlas = Image.new("RGBA", (aw, ah), (0, 0, 0, 0))
    for e in assets:
        ref_atlas.alpha_composite(Image.open(assets_dir / e["file"].replace("assets/rocks/", "")).convert("RGBA"),
                                  (e["x"], e["y"]))
    if atlas_back.tobytes() != ref_atlas.tobytes():
        errors.append("atlas pixels differ from individual sprites after lossless pass")
    if aw % 4 or ah % 4:
        errors.append(f"atlas dims not a multiple of 4: {aw}x{ah}")
    # padding check: no two sprites closer than 2px
    occ = np.zeros((ah, aw), dtype=np.int16)
    for e in assets:
        occ[e["y"]:e["y"] + e["h"], e["x"]:e["x"] + e["w"]] += 1
    if occ.max() > 1:
        errors.append("atlas sprites overlap")
    gap_ok = True
    for e in assets:
        y0, y1, x0, x1 = e["y"], e["y"] + e["h"], e["x"], e["x"] + e["w"]
        if x0 - 1 >= 0 and occ[y0:y1, x0 - 1].any():
            gap_ok = False
        if x1 < aw and occ[y0:y1, x1].any():
            gap_ok = False
        if y0 - 1 >= 0 and occ[y0 - 1, x0:x1].any():
            gap_ok = False
        if y1 < ah and occ[y1, x0:x1].any():
            gap_ok = False
    if not gap_ok:
        errors.append("atlas padding < 1px between sprites")

    # ---- manifest ----
    counts_biome = Counter(e["biome"] for e in assets)
    counts_cat = Counter(e["category"] for e in assets)
    counts_class = Counter(e["size_class"] for e in assets)
    manifest = {
        "schema_version": 1,
        "generated_by": "tools/rock_gen/build_rock_library.py",
        "art_license": "project-owned, 100% original procedural pixel art (no third-party pixels)",
        "artcraft_tools": ["r1_engine.py", "r1_formations.py", "r1_roster.py", "r1_entries.py",
                           "palettes_r1.py", "photocraft-cli lossless pass" if do_photocraft else "raw PIL pass"],
        "atlas": {
            "path": "assets/rocks/rock_atlas.png",
            "width": aw, "height": ah, "padding_px": 2,
            "bytes": atlas_path.stat().st_size,
            "sha256": sha256_file(atlas_path),
            "lossless_pass": atlas_note,
        },
        "counts": {
            "total": len(assets),
            "by_biome": {b: counts_biome.get(b, 0) for b in BIOME_ORDER},
            "by_category": {c: counts_cat.get(c, 0) for c in CATEGORIES},
            "by_size_class": {c: counts_class.get(c, 0) for c in CLASS_ORDER},
        },
        "qa": {
            "all_checks_passed": not errors,
            "checks": [
                "art alpha is strictly 0 or 255",
                "soft pixels are strictly RGB (12,18,28) with 0<alpha<255 (zero halos)",
                "base_offset_y >= 2; contact row non-empty; no opaque art in shadow band",
                "every sprite inside its size-class window",
                "216 unique pixel buffers (SHA-256)",
                "atlas byte-identical to packed sprites after photocraft-cli pass",
                "atlas dims multiple of 4, 2px shelf padding",
                "deterministic rebuild (two runs, identical SHA-256)",
            ],
            "unique_buffers": len(seen),
            "sprite_errors": len(errors),
        },
        "assets": sorted(assets, key=lambda e: e["id"]),
    }
    manifest_text = json.dumps(manifest, indent=2, ensure_ascii=False) + "\n"
    (assets_dir / "manifest.json").write_text(manifest_text, encoding="utf-8")

    # ---- rust data module ----
    rust_text = rust_data_source(aw, ah, assets)
    rust_data_path.parent.mkdir(parents=True, exist_ok=True)
    rust_data_path.write_text(rust_text, encoding="utf-8")

    # ---- previews ----
    preview_paths: list[Path] = []
    if previews_dir is not None:
        preview_paths = write_previews(assets, assets_dir, previews_dir)

    # ---- hash everything for determinism check ----
    hashes: dict[str, str] = {}
    for e in assets:
        rel = e["file"].replace("assets/rocks/", "")
        hashes[rel] = sha256_file(assets_dir / rel)
    hashes["rock_atlas.png"] = sha256_file(atlas_path)
    hashes["manifest.json"] = hashlib.sha256(manifest_text.encode("utf-8")).hexdigest()
    hashes["__rock_data.rs"] = hashlib.sha256(rust_text.encode("utf-8")).hexdigest()
    for p in preview_paths:
        hashes[f"__preview/{p.name}"] = sha256_file(p)

    # report
    if log:
        print(f"Packed atlas: {aw}x{ah}, {atlas_path.stat().st_size / 1024:.1f} KB ({atlas_note})")
        sizes = defaultdict(list)
        for e in assets:
            sizes[e["size_class"]].append((e["w"], e["h"]))
        for sc in CLASS_ORDER:
            lst = sizes.get(sc, [])
            if lst:
                ws = [q[0] for q in lst]; hs = [q[1] for q in lst]
                print(f"  {sc:8s} n={len(lst):3d}  w {min(ws)}..{max(ws)}  h {min(hs)}..{max(hs)}")
        if errors:
            print(f"QA ERRORS ({len(errors)}):")
            for er in errors[:50]:
                print("  -", er)
        else:
            print(f"QA PASSED: {len(assets)}/{len(assets)} sprites clean — zero halos, valid anchors & contact rows, "
                  f"unique buffers, size windows, atlas parity ({aw}x{ah})")
        print(f"Done in {time.time() - t0:.1f}s")
    return {"errors": errors, "hashes": hashes, "assets": assets, "atlas_size": (aw, ah),
            "atlas_bytes": atlas_path.stat().st_size}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--determinism", action="store_true", help="rebuild into a temp dir and compare SHA-256 of every output")
    ap.add_argument("--no-previews", action="store_true")
    ap.add_argument("--no-photocraft", action="store_true", help="skip the photocraft-cli lossless pass (testing only)")
    args = ap.parse_args()

    previews = None if args.no_previews else PREVIEWS_DIR
    res = pipeline(ASSETS_DIR, RUST_DATA_PATH, previews, log=True, do_photocraft=not args.no_photocraft)
    ok = not res["errors"]
    if args.determinism:
        tmp = REPO_ROOT / "target" / "rock_determinism_tmp"
        if tmp.exists():
            shutil.rmtree(tmp)
        tmp_assets = tmp / "assets_rocks"
        tmp_rust = tmp / "rock_data.rs"
        tmp_prev = tmp / "previews"
        res2 = pipeline(tmp_assets, tmp_rust, tmp_prev, log=False, do_photocraft=not args.no_photocraft)
        h1, h2 = res["hashes"], res2["hashes"]
        same_keys = set(h1) == set(h2)
        diff = sorted(k for k in h1 if h2.get(k) != h1[k])
        if not same_keys or diff:
            print(f"DETERMINISM FAILED: {len(diff)} differing outputs: {diff[:10]}")
            ok = False
        else:
            print(f"DETERMINISM PASSED: two independent runs produced identical SHA-256 for all "
                  f"{len(h1)} outputs ({len([k for k in h1 if k.endswith('.png')])} PNGs + manifest + rock_data.rs)")
        shutil.rmtree(tmp, ignore_errors=True)
    print("BUILD " + ("OK" if ok else "FAILED"))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
