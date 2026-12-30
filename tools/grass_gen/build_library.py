#!/usr/bin/env python3
"""G1 Grass Library builder.

Builds the project-owned G1 grass art set from curated recipes:

  * assets/grass/grass_atlas.png        packed RGBA atlas (60 standing sprites)
  * assets/grass/sprites/<biome>/...    individual transparent sprite PNGs
  * assets/grass/manifest.json          provenance + dimensions + atlas rects
  * src/terrain/grass_data.rs           embedded atlas bytes + metadata for Bevy
  * crates/terrain_smooth/src/grass_paint_data.rs
                                        ground-stamp pixel maps for the terrain painter
  * target/grass_previews/g1_*.png      contact sheets, palette sheet, ground study

Deterministic: no random clock, no external downloads, no image model. Pure
project-owned pixel art generated from hand-composed recipes and fixed palettes.
"""

from __future__ import annotations

import json
import math
import random
import shutil
import sys
from collections import Counter
from datetime import date
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))

from grass_engine import Canvas, SpriteInfo, draw_blade, draw_pad, mix, tone  # noqa: E402
from grass_palettes import (  # noqa: E402
    ARCHETYPES,
    BIOME_ORDER,
    PALETTES,
    SHADOW_RGB,
    GrassPalette,
    rgb_hex,
    ramp_stats,
)
from grass_sprites import ARCH, build_tuft  # noqa: E402
import ground_stamps as gs  # noqa: E402

ASSETS = REPO / "assets" / "grass"
SPRITES_DIR = ASSETS / "sprites"
PREVIEWS = REPO / "target" / "grass_previews"
RUST_ATLAS_DATA = REPO / "src" / "terrain" / "grass_data.rs"
RUST_GROUND_DATA = REPO / "crates" / "terrain_smooth" / "src" / "grass_paint_data.rs"

# ground tone 1 / 2 of each biome (mirrors crates/terrain_smooth/src/biome.rs ground[1], ground[2])
GROUND_TONE_1: dict[str, tuple[int, int, int]] = {
    "meadow": (70, 130, 82), "autumn": (118, 76, 46), "taiga": (52, 94, 80),
    "snowy": (162, 188, 220), "marsh": (58, 86, 64), "savanna": (150, 112, 50),
    "desert": (206, 146, 86), "rainforest": (30, 84, 66), "highland": (106, 108, 110),
    "coastal": (162, 178, 106),
}
GROUND_TONE_2: dict[str, tuple[int, int, int]] = {
    "meadow": (94, 158, 88), "autumn": (150, 98, 50), "taiga": (70, 116, 88),
    "snowy": (194, 214, 236), "marsh": (78, 106, 68), "savanna": (180, 136, 56),
    "desert": (228, 170, 102), "rainforest": (42, 110, 74), "highland": (130, 130, 128),
    "coastal": (186, 198, 130),
}
# all six ground tones per biome for the simulation (mirrors terrain_smooth/src/biome.rs)
GROUND_TONES: dict[str, list[tuple[int, int, int]]] = {
    "meadow": [(50, 98, 74), (70, 130, 82), (94, 158, 88), (118, 180, 92), (146, 202, 102), (184, 228, 128)],
    "autumn": [(88, 56, 44), (118, 76, 46), (150, 98, 50), (178, 120, 54), (206, 142, 64), (236, 180, 90)],
    "marsh": [(42, 66, 58), (58, 86, 64), (78, 106, 68), (98, 126, 74), (122, 148, 84), (156, 178, 108)],
    "savanna": [(116, 84, 44), (150, 112, 50), (180, 136, 56), (206, 162, 66), (232, 190, 84), (252, 222, 124)],
    "rainforest": [(22, 62, 56), (30, 84, 66), (42, 110, 74), (58, 136, 80), (82, 164, 90), (122, 194, 108)],
}
DETAIL_ACCENTS: dict[str, tuple[tuple[int, int, int], tuple[int, int, int]]] = {
    "meadow": ((252, 230, 142), (246, 160, 182)),
    "autumn": ((246, 162, 74), (222, 96, 62)),
    "marsh": ((184, 214, 152), (120, 220, 190)),
    "savanna": ((252, 226, 140), (238, 152, 74)),
    "rainforest": ((204, 244, 136), (252, 140, 174)),
}


# ===========================================================================
# Sprites & atlas
# ===========================================================================
def build_all_sprites() -> list[dict[str, Any]]:
    errors: list[str] = []
    items: list[dict[str, Any]] = []
    for biome in BIOME_ORDER:
        pal = PALETTES[biome]
        for variant, arch in enumerate(ARCHETYPES):
            im, info = build_tuft(pal, arch, biome)
            arr = np.asarray(im)
            alpha = arr[:, :, 3]
            opaque = alpha == 255
            semi = (alpha > 0) & (alpha < 255)
            # alpha contract: only the fixed contact-shadow colour may be translucent
            if semi.any():
                rgb_semi = arr[semi][:, :3]
                if not (np.all(rgb_semi == np.array(SHADOW_RGB))):
                    bad = np.unique(rgb_semi, axis=0)
                    errors.append(f"{biome}/{arch}: translucent non-shadow pixels {bad[:3].tolist()}")
            if not info.contact_ok:
                errors.append(f"{biome}/{arch}: base contact row is empty")
            if not (12 <= info.width <= 60 and 12 <= info.height <= 48):
                errors.append(f"{biome}/{arch}: unexpected size {info.width}x{info.height}")
            if info.colors < 5:
                errors.append(f"{biome}/{arch}: only {info.colors} colours")
            # must use a real ink outline (some ink pixels and a dark silhouette)
            if not np.any(np.all(arr[:, :, :3] == np.array([40, 28, 13])[None, None, :], axis=2) & opaque):
                errors.append(f"{biome}/{arch}: no warm-umber ink outline")
            items.append({
                "id": f"grass_{biome}_{arch}",
                "biome_dir": biome,
                "biome": pal.biome_key,
                "variant": variant,
                "archetype": arch,
                "image": im,
                "info": info,
            })
    if errors:
        raise SystemExit("sprite QA failed:\n  " + "\n  ".join(errors))
    return items


def pack_atlas(items: list[dict[str, Any]], width: int = 512, pad: int = 2) -> tuple[Image.Image, list[dict[str, Any]]]:
    order = sorted(range(len(items)), key=lambda i: (-items[i]["info"].height, -items[i]["info"].width, i))
    x = pad
    y = pad
    row_h = 0
    rects: dict[int, tuple[int, int]] = {}
    for i in order:
        w, h = items[i]["info"].width, items[i]["info"].height
        if x + w + pad > width:
            x = pad
            y += row_h + pad
            row_h = 0
        rects[i] = (x, y)
        x += w + pad
        row_h = max(row_h, h)
    height = y + row_h + pad
    height = int(math.ceil(height / 4) * 4)
    atlas = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    for i, it in enumerate(items):
        ax, ay = rects[i]
        atlas.alpha_composite(it["image"], (ax, ay))
        it["atlas_x"], it["atlas_y"] = ax, ay
    return atlas, items


def write_sprites_and_atlas(items: list[dict[str, Any]]) -> tuple[Image.Image, dict[str, Any]]:
    if SPRITES_DIR.exists():
        shutil.rmtree(SPRITES_DIR)
    for it in items:
        d = SPRITES_DIR / it["biome_dir"]
        d.mkdir(parents=True, exist_ok=True)
        it["path"] = f"assets/grass/sprites/{it['biome_dir']}/{it['id']}.png"
        it["image"].save(REPO / it["path"])
    atlas, items = pack_atlas(items)
    atlas.save(ASSETS / "grass_atlas.png")

    assets: list[dict[str, Any]] = []
    for it in items:
        info: SpriteInfo = it["info"]
        assets.append({
            "id": it["id"],
            "path": it["path"],
            "biome": it["biome"],
            "variant": it["variant"],
            "archetype": it["archetype"],
            "width": info.width,
            "height": info.height,
            "base_offset_y": info.base_offset_y,
            "colors": info.colors,
            "atlas_x": it["atlas_x"],
            "atlas_y": it["atlas_y"],
            "source": {
                "kind": "project_owned_g1_pixel_engine",
                "tools": [
                    "tools/grass_gen/build_library.py",
                    "tools/grass_gen/grass_engine.py",
                    "tools/grass_gen/grass_sprites.py",
                    "tools/grass_gen/grass_palettes.py",
                ],
                "license": "project-owned",
            },
            "technical_checks_passed": True,
        })
    manifest = {
        "schema_version": 1,
        "generated_by": "tools/grass_gen/build_library.py",
        "generated_on": date.today().isoformat(),
        "art_direction": "G1 Sunlit Meadow Grass — project-owned 16-bit 3/4 top-down pixel style",
        "atlas": {
            "file": "assets/grass/grass_atlas.png",
            "width": atlas.width,
            "height": atlas.height,
            "padding": 2,
        },
        "counts": {
            "sprites": len(assets),
            "biomes": len(BIOME_ORDER),
            "variants_per_biome": len(ARCHETYPES),
            "ground_stamp_sets": {k: len(v[5]) for k, v in gs.SETS.items()},
            "ground_stamp_pixels": sum(len(gs.packed_pixels(r)) for _, (_, _, _, _, _, ss) in gs.SETS.items() for r in ss),
        },
        "biomes": [
            {
                "dir": b,
                "biome": PALETTES[b].biome_key,
                "name": PALETTES[b].name,
                "ramp": [rgb_hex(c) for c in PALETTES[b].ramp.tones],
                "ramp_stats": ramp_stats(PALETTES[b].ramp),
            }
            for b in BIOME_ORDER
        ],
        "variants": [
            {"index": i, "archetype": a, "role": ROLE_TEXT[a]} for i, a in enumerate(ARCHETYPES)
        ],
        "assets": assets,
    }
    (ASSETS / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return atlas, manifest


ROLE_TEXT = {
    "short": "low meadow tuft (front-of-field filler)",
    "lush": "mid-size lush clump (default hero tuft)",
    "tall": "tall slender fan for meadow depth",
    "seed": "tall seed-head clump (oat-like kernels)",
    "clover": "low clover rosette patch with tiny flowers",
    "wide": "wide low clump for foreground / edges",
}


def write_rust_atlas_data(items: list[dict[str, Any]], manifest: dict[str, Any]) -> None:
    lines: list[str] = []
    lines.append("//! G1 grass atlas metadata — GENERATED by tools/grass_gen/build_library.py.")
    lines.append("//! Do not edit by hand; regenerate with `python3 tools/grass_gen/build_library.py`.")
    lines.append("")
    lines.append(f'pub const GRASS_ATLAS_PNG: &[u8] = include_bytes!("../../assets/grass/grass_atlas.png");')
    lines.append(f"pub const GRASS_ATLAS_W: u32 = {manifest['atlas']['width']};")
    lines.append(f"pub const GRASS_ATLAS_H: u32 = {manifest['atlas']['height']};")
    lines.append("pub const GRASS_VARIANT_COUNT: u8 = 6;")
    lines.append("")
    lines.append("/// One packed G1 grass sprite (60 total: 10 biomes × 6 variants).")
    lines.append("#[derive(Clone, Copy, Debug)]")
    lines.append("pub struct GrassMeta {")
    lines.append("    pub id: &'static str,")
    lines.append("    pub biome: &'static str,")
    lines.append("    pub variant: u8,")
    lines.append("    pub archetype: &'static str,")
    lines.append("    pub x: u16,")
    lines.append("    pub y: u16,")
    lines.append("    pub w: u16,")
    lines.append("    pub h: u16,")
    lines.append("    pub base_offset_y: u8,")
    lines.append("}")
    lines.append("")
    lines.append("pub const GRASS_ENTRIES: &[GrassMeta] = &[")
    for a in manifest["assets"]:
        lines.append(
            "    GrassMeta { id: \"%s\", biome: \"%s\", variant: %d, archetype: \"%s\", x: %d, y: %d, w: %d, h: %d, base_offset_y: %d },"
            % (a["id"], a["biome"], a["variant"], a["archetype"], a["atlas_x"], a["atlas_y"], a["width"], a["height"], a["base_offset_y"])
        )
    lines.append("];")
    lines.append("")
    lines.append("/// Biome keys present in the G1 grass atlas, in manifest order.")
    lines.append("pub const GRASS_BIOME_KEYS: &[&str] = &[")
    for b in BIOME_ORDER:
        lines.append(f'    "{PALETTES[b].biome_key}",')
    lines.append("];")
    lines.append("")
    RUST_ATLAS_DATA.write_text("\n".join(lines), encoding="utf-8")


def write_rust_ground_data() -> None:
    errors = gs.validate()
    if errors:
        raise SystemExit("ground stamp validation failed:\n  " + "\n  ".join(errors))
    lines: list[str] = []
    lines.append("// G1 ground grass stamp pixel maps — GENERATED by tools/grass_gen/build_library.py.")
    lines.append("// Included inside `grass_paint.rs`; codes are resolved there against the biome tones.")
    lines.append("// Each Stamp is `Stamp::new(width, height, &[(x, y, code), ...])`, origin at top-left.")
    lines.append("")
    for name, (cell, ax0, axs, ay0, ays, stamps) in gs.SETS.items():
        lines.append(f"/// Cell {cell} px; anchor x = cell_x*{cell} + {ax0}..{ax0 + axs - 1}, y = cell_y*{cell} + {ay0}..{ay0 + ays - 1}.")
        lines.append(f"pub(crate) const {name}_CELL: i32 = {cell};")
        lines.append(f"pub(crate) const {name}_AX0: i32 = {ax0};")
        lines.append(f"pub(crate) const {name}_AX_SPAN: u32 = {axs};")
        lines.append(f"pub(crate) const {name}_AY0: i32 = {ay0};")
        lines.append(f"pub(crate) const {name}_AY_SPAN: u32 = {ays};")
        lines.append(f"pub(crate) const {name}: &[Stamp] = &[")
        for rows in stamps:
            w = len(rows[0])
            h = len(rows)
            px = ", ".join(f"({x}, {y}, {c})" for x, y, c in gs.packed_pixels(rows))
            lines.append(f"    Stamp::new({w}, {h}, &[{px}]),")
        lines.append("];")
        lines.append("")
    RUST_GROUND_DATA.write_text("\n".join(lines), encoding="utf-8")


# ===========================================================================
# Previews
# ===========================================================================
def _checker_ground(biome: str, w: int, h: int, cell: int = 32) -> Image.Image:
    g1, g2 = GROUND_TONE_1[biome], GROUND_TONE_2[biome]
    im = Image.new("RGB", (w, h), g1)
    d = ImageDraw.Draw(im)
    for gy in range(h // cell + 1):
        for gx in range(w // cell + 1):
            if (gx * 7 + gy * 13) % 5 == 0:
                d.rectangle((gx * cell, gy * cell, gx * cell + cell - 1, gy * cell + cell - 1), fill=g2)
    return im


def preview_meadow_showcase(items: list[dict[str, Any]]) -> None:
    scale = 5
    cell_w, cell_h = 236, 220
    out = _checker_ground("meadow", cell_w * 3, cell_h * 2).convert("RGBA")
    d = ImageDraw.Draw(out)
    for i, arch in enumerate(ARCHETYPES):
        it = next(x for x in items if x["biome_dir"] == "meadow" and x["archetype"] == arch)
        im = it["image"]
        zoom = im.resize((im.width * scale, im.height * scale), Image.Resampling.NEAREST)
        cx = (i % 3) * cell_w
        cy = (i // 3) * cell_h
        out.alpha_composite(zoom, (cx + (cell_w - zoom.width) // 2, cy + 10))
        out.alpha_composite(im, (cx + cell_w - im.width - 10, cy + 10))
        d = ImageDraw.Draw(out)
        d.text((cx + 8, cy + cell_h - 20), f"v{i} {arch} · {im.width}x{im.height} · {it['info'].colors} colors", fill=(255, 255, 240))
    out.convert("RGB").save(PREVIEWS / "g1_meadow_showcase_5x.png")


def preview_all_biomes(items: list[dict[str, Any]]) -> None:
    scale = 3
    col_w, row_h = 150, 150
    out = Image.new("RGB", (col_w * 6, row_h * len(BIOME_ORDER)), (20, 24, 22))
    d = ImageDraw.Draw(out)
    for r, biome in enumerate(BIOME_ORDER):
        bg = _checker_ground(biome, col_w * 6, row_h, 24)
        for c, arch in enumerate(ARCHETYPES):
            it = next(x for x in items if x["biome_dir"] == biome and x["archetype"] == arch)
            im = it["image"]
            zoom = im.resize((im.width * scale, im.height * scale), Image.Resampling.NEAREST)
            cx = c * col_w
            cy = 0  # per-biome background; pasted into the big sheet at r * row_h
            bg.paste(zoom, (cx + (col_w - zoom.width) // 2, cy + 8), zoom)
            # 1x inset bottom-right
            bg.paste(im, (cx + col_w - im.width - 6, cy + row_h - im.height - 6), im)
        out.paste(bg, (0, r * row_h))
        d = ImageDraw.Draw(out)
        label = f"{PALETTES[biome].name}  ({biome})"
        d.text((6, r * row_h + 4), label, fill=(255, 255, 240))
    out.save(PREVIEWS / "g1_all_biomes_3x.png")


def preview_palette_sheet() -> None:
    cell_w, cell_h = 148, 96
    out = Image.new("RGB", (cell_w * 5, cell_h * 2), (24, 26, 24))
    d = ImageDraw.Draw(out)
    for i, biome in enumerate(BIOME_ORDER):
        p = PALETTES[biome]
        x, y = (i % 5) * cell_w, (i // 5) * cell_h
        d.text((x + 6, y + 4), p.name, fill=(255, 255, 240))
        for j, c in enumerate(p.ramp.tones):
            d.rectangle((x + 6 + j * 26, y + 22, x + 28 + j * 26, y + 46), fill=c, outline=(16, 16, 16))
        # seed + flower swatches
        extras = [p.seed_mid, p.flower_petal, p.flower_center, p.accent_petal]
        for j, c in enumerate(extras):
            d.rectangle((x + 6 + j * 32, y + 54, x + 32 + j * 32, y + 70), fill=c, outline=(16, 16, 16))
        st = ramp_stats(p.ramp)
        d.text((x + 6, y + 76), f"mean sat {st['mean_sat']:.2f}", fill=(220, 226, 210))
    out.save(PREVIEWS / "g1_palette_sheet.png")


# ---- ground simulation ------------------------------------------------------
def _smooth_noise(seed: int, x: float, y: float, cell: float) -> float:
    def h(ix: int, iy: int) -> float:
        n = (ix * 374761393 + iy * 668265263 + seed * 1442695041) & 0xFFFFFFFF
        n = (n ^ (n >> 13)) * 1274126177 & 0xFFFFFFFF
        return ((n ^ (n >> 16)) & 0xFFFF) / 65535.0
    fx, fy = x / cell, y / cell
    ix, iy = math.floor(fx), math.floor(fy)
    tx, ty = fx - ix, fy - iy
    tx = tx * tx * (3 - 2 * tx)
    ty = ty * ty * (3 - 2 * ty)
    a = h(ix, iy) + (h(ix + 1, iy) - h(ix, iy)) * tx
    b = h(ix, iy + 1) + (h(ix + 1, iy + 1) - h(ix, iy + 1)) * tx
    return a + (b - a) * ty


def _h2(seed: int, x: int, y: int) -> int:
    n = (seed ^ 0xA0761D6478BD642F) & 0xFFFFFFFFFFFFFFFF
    n ^= ((x * 0x9E3779B97F4A7C15) & 0xFFFFFFFFFFFFFFFF)
    n = (n ^ (n >> 30)) * 0xBF58476D1CE4E5B9 & 0xFFFFFFFFFFFFFFFF
    n ^= (y * 0xC2B2AE3D27D4EB4F) & 0xFFFFFFFFFFFFFFFF
    n = (n ^ (n >> 27)) * 0x94D049BB133111EB & 0xFFFFFFFFFFFFFFFF
    return (n ^ (n >> 31)) & 0xFFFFFFFFFFFFFFFF


def _lighten(c: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return tuple(int(c[i] + (255 - c[i]) * t) for i in range(3))  # type: ignore[return-value]


def _darken(c: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return tuple(int(c[i] * (1 - t)) for i in range(3))  # type: ignore[return-value]


def resolve_code(biome: str, tone_i: int, code: int) -> tuple[int, int, int]:
    g = GROUND_TONES[biome]
    da, db = DETAIL_ACCENTS[biome]
    if 0 <= code <= 6:
        k = tone_i + code - 3
        if k < 0:
            return _darken(g[0], (-k) * 0.12)
        if k > 5:
            return _lighten(g[5], (k - 5) * 0.14)
        return g[k]
    if code == 7:
        return _lighten(g[5], 0.16)
    if code == 8:
        return da
    if code == 9:
        return db
    if code == 10:
        return (250, 246, 232)
    return _darken(g[0], 0.28)


def _layer_pixel(biome: str, tone_i: int, x: int, y: int, name: str, density: float, seed: int = 0x4752_4153_5331) -> tuple[int, int, int] | None:
    cell, ax0, axs, ay0, ays, stamps = gs.SETS[name]
    cx, cy = x // cell, y // cell
    h = _h2(seed ^ gs.SETS[name][0] ^ 0xD37, cx, cy)
    if (h & 0xFFFF) / 65536.0 >= density:
        return None
    ax = cx * cell + ax0 + (h >> 16) % axs
    ay = cy * cell + ay0 + (h >> 24) % ays
    st = stamps[(h >> 32) % len(stamps)]
    w, hh = len(st[0]), len(st)
    x0, y0 = ax - w // 2, ay - hh + 1
    dx, dy = x - x0, y - y0
    if 0 <= dx < w and 0 <= dy < hh:
        ch = st[dy][dx]
        if ch != ".":
            return resolve_code(biome, tone_i, gs.GLYPH_CODES[ch])
    return None


STYLE_LAYERS: dict[str, tuple[float, float, float, float, float, float]] = {
    # (LEAVES, TICKS, SMALL, MEDIUM, HERO, FLOWERS) — mirrors grass_paint.rs
    "GrassTufts": (0.00, 0.88, 0.94, 0.94, 0.90, 0.55),
    "LeafLitter": (0.50, 0.60, 0.68, 0.68, 0.55, 0.12),
    "MarshTufts": (0.00, 0.66, 0.80, 0.74, 0.60, 0.12),
    "DryGrass": (0.00, 0.55, 0.62, 0.68, 0.55, 0.10),
    "JungleTufts": (0.00, 0.90, 0.95, 0.95, 0.85, 0.22),
}
GROUND_STYLE = {
    "meadow": "GrassTufts", "autumn": "LeafLitter", "marsh": "MarshTufts",
    "savanna": "DryGrass", "rainforest": "JungleTufts",
}


def simulate_ground(biome: str, w: int, h: int) -> Image.Image:
    """Design-study approximation of the Rust grass floor: calm turf tone + stamps.

    The real painter supplies the tone field and cliff/cast shadows; this study
    reproduces the lowland 1/2 balance with the same stamp densities and layers,
    so the contact sheets judge the art rather than the engine.
    """
    dens = STYLE_LAYERS[GROUND_STYLE[biome]]
    im = Image.new("RGB", (w, h))
    px = im.load()
    g = GROUND_TONES[biome]
    for y in range(h):
        for x in range(w):
            n = 0.62 * _smooth_noise(11, x, y, 54) + 0.38 * _smooth_noise(29, x, y, 23)
            t = 1
            if n > 0.60:
                t = 2
            if n > 0.76:
                t = 3
            # Rust mapping: lift raw tone 0 to 1 on grassy floors; keep 2.. as-is.
            t = max(t, 1)
            col = g[t]
            for idx, name in enumerate(("LEAVES", "TICKS", "SMALL", "MEDIUM", "HERO", "FLOWERS")):
                d = dens[idx]
                if d <= 0:
                    continue
                c = _layer_pixel(biome, t, x, y, name, d)
                if c is not None:
                    col = c
            px[x, y] = col
    return im

def preview_ground_study(items: list[dict[str, Any]]) -> None:
    w, h = 480, 270
    sim = simulate_ground("meadow", w, h).convert("RGBA")
    rnd = random.Random(42)
    # paste standing G1 tufts y-sorted at natural positions (no gameplay props; pure grass study)
    meadow = [it for it in items if it["biome_dir"] == "meadow"]
    placements: list[tuple[int, dict[str, Any], int]] = []
    for _ in range(22):
        it = rnd.choice(meadow)
        if it["archetype"] in ("tall", "seed"):
            it = rnd.choice([x for x in meadow if x["archetype"] in ("short", "lush", "clover", "wide")])
        x = rnd.randint(18, w - 22)
        y = rnd.randint(24, h - 12)
        placements.append((y, it, x))
    placements.sort(key=lambda p: p[0])
    for y, it, x in placements:
        im = it["image"]
        sim.alpha_composite(im, (x - im.width // 2, y - (im.height - it["info"].base_offset_y - 1)))
    sim.convert("RGB").save(PREVIEWS / "g1_meadow_ground_study_1x.png")
    sim.convert("RGB").resize((w * 3, h * 3), Image.Resampling.NEAREST).save(PREVIEWS / "g1_meadow_ground_study_3x.png")
    # other grass-biome ground strips
    strips = []
    for biome in ("autumn", "marsh", "savanna", "rainforest"):
        g = simulate_ground(biome, 240, 135)
        strips.append((biome, g))
    sheet = Image.new("RGB", (480, 270 * 2), (20, 22, 20))
    for i, (biome, g) in enumerate(strips):
        # 2×2 grid of 240x135
        sheet.paste(g, ((i % 2) * 240, (i // 2) * 135 + (0 if i < 2 else 270)))
    d = ImageDraw.Draw(sheet)
    # simpler: one clean 2x2 sheet
    out = Image.new("RGB", (480, 270), (20, 22, 20))
    for i, (biome, g) in enumerate(strips):
        out.paste(g, ((i % 2) * 240, (i // 2) * 135))
    out.resize((960, 540), Image.Resampling.NEAREST).save(PREVIEWS / "g1_other_grass_biomes_ground_study_2x.png")


def main() -> None:
    ASSETS.mkdir(parents=True, exist_ok=True)
    PREVIEWS.mkdir(parents=True, exist_ok=True)
    items = build_all_sprites()
    atlas, manifest = write_sprites_and_atlas(items)
    write_rust_atlas_data(items, manifest)
    write_rust_ground_data()
    preview_meadow_showcase(items)
    preview_all_biomes(items)
    preview_palette_sheet()
    preview_ground_study(items)
    print(f"built {len(items)} G1 grass sprites; atlas {atlas.width}x{atlas.height}")
    print(f"ground stamps: " + ", ".join(f"{k}={len(v[5])}" for k, v in gs.SETS.items()))
    print(f"wrote {RUST_ATLAS_DATA.relative_to(REPO)} and {RUST_GROUND_DATA.relative_to(REPO)}")
    for p in sorted(PREVIEWS.glob("g1_*.png")):
        print("preview:", p.relative_to(REPO), Image.open(p).size)


if __name__ == "__main__":
    main()
