#!/usr/bin/env python3
"""Parallel ArtCraft CLI batch builder for the entire 195-asset flora library.

Pipeline per sprite:
  1. Generate curated botanical SVG (`botany_svg.py`)
  2. Rasterize at 2x via `vectorcraft-cli convert`
  3. Nearest-snap down to 1x via `photocraft-cli run`
  4. Hard alpha cutoff, palette snap, orphan cleanup, 1px warm-umber outline,
     soft ground shadow ellipse (`postprocess.py`)
Outputs:
  - Individual PNGs: assets/flora/<category>/<biome_or_group>/<id>.png
  - Packed atlas:    assets/flora/flora_atlas.png
  - Manifest JSON:   assets/flora/manifest.json
  - Rust table:      src/terrain/flora_data.rs
  - Preview sheets:  target/flora_previews/*.png
"""

from __future__ import annotations

import concurrent.futures
import json
import random
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw

from artcraft_cli import render_svg_via_artcraft
from catalog import AssetSpec, build_catalog
from palettes import OUTLINE_UMBER
from postprocess import finalize_pixel_sprite

REPO_ROOT = Path(__file__).resolve().parents[2]
ASSETS_DIR = REPO_ROOT / "assets" / "flora"
PREVIEWS_DIR = REPO_ROOT / "target" / "flora_previews"
RUST_DATA_PATH = REPO_ROOT / "src" / "terrain" / "flora_data.rs"


def _render_one(spec: AssetSpec, work_root: Path) -> dict[str, Any]:
    rng = random.Random(spec.seed)
    svg = spec.builder(rng)
    sub = spec.biome.lower() if spec.category == "trees" else spec.category
    dst_png = ASSETS_DIR / sub / f"{spec.id}.png" if spec.category != "trees" else ASSETS_DIR / "trees" / sub / f"{spec.id}.png"
    item_tmp = work_root / spec.id
    item_tmp.mkdir(parents=True, exist_ok=True)
    raw_png = item_tmp / f"{spec.id}_raw.png"

    render_svg_via_artcraft(svg, raw_png, spec.w, spec.h, supersample=2, work_dir=item_tmp)
    meta = finalize_pixel_sprite(
        raw_png,
        dst_png,
        spec.palette,
        outline=OUTLINE_UMBER,
        shadow_rx_ratio=spec.shadow_rx_ratio,
        shadow_ry=spec.shadow_ry,
    )
    rel_path = dst_png.relative_to(REPO_ROOT).as_posix()
    return {
        "id": spec.id,
        "path": rel_path,
        "category": spec.category,
        "biome": spec.biome,
        "prop_kind": spec.prop_kind,
        "species": spec.species,
        "height_class": spec.height_class,
        "tags": list(spec.tags),
        "width": meta["width"],
        "height": meta["height"],
        "base_offset_y": meta["base_offset_y"],
        "colors": meta["colors"],
        "source": {
            "kind": "artcraft_cli_procedural",
            "tools": ["vectorcraft-cli 0.27.0", "photocraft-cli 0.24.6"],
            "license": "project-owned",
        },
        "technical_checks_passed": False,
    }


def _pack_atlas(entries: list[dict[str, Any]], atlas_path: Path) -> tuple[int, int]:
    """Shelf-pack all finished sprites with 2px transparent padding into one atlas PNG."""
    pad = 2
    sorted_e = sorted(entries, key=lambda e: (-e["height"], e["id"]))
    max_w = 2048
    x, y, row_h = pad, pad, 0
    placements: dict[str, tuple[int, int]] = {}
    used_w = 0
    for e in sorted_e:
        w, h = e["width"], e["height"]
        if x + w + pad > max_w:
            x = pad
            y += row_h + pad
            row_h = 0
        placements[e["id"]] = (x, y)
        x += w + pad
        used_w = max(used_w, x)
        row_h = max(row_h, h)
    atlas_h = y + row_h + pad
    # Round up nicely to multiples of 4
    atlas_w = ((used_w + 3) // 4) * 4
    atlas_h = ((atlas_h + 3) // 4) * 4
    atlas = Image.new("RGBA", (atlas_w, atlas_h), (0, 0, 0, 0))
    for e in entries:
        px, py = placements[e["id"]]
        e["atlas_x"] = px
        e["atlas_y"] = py
        im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
        atlas.paste(im, (px, py))
    atlas_path.parent.mkdir(parents=True, exist_ok=True)
    atlas.save(atlas_path, format="PNG")
    return atlas_w, atlas_h


def _run_qa(entries: list[dict[str, Any]]) -> list[str]:
    errors: list[str] = []
    seen_hashes: set[bytes] = set()
    for e in entries:
        im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
        w, h = im.size
        if w != e["width"] or h != e["height"]:
            errors.append(f"{e['id']}: size mismatch")
        if w < 18 or h < 16:
            errors.append(f"{e['id']}: too small {w}x{h}")
        if w > 130 or h > 180:
            errors.append(f"{e['id']}: too large {w}x{h}")
        raw = im.tobytes()
        opaque = 0
        soft = 0
        bad_semi = 0
        for i in range(0, len(raw), 4):
            r, g, b, a = raw[i], raw[i + 1], raw[i + 2], raw[i + 3]
            if a == 255:
                opaque += 1
            elif a > 0:
                soft += 1
                # Only allow intentional contact-shadow RGB (12, 18, 28)
                if (r, g, b) != (12, 18, 28):
                    bad_semi += 1
        if opaque < 60:
            errors.append(f"{e['id']}: too few opaque pixels ({opaque})")
        if soft == 0:
            errors.append(f"{e['id']}: missing soft contact shadow")
        if bad_semi > 0:
            errors.append(f"{e['id']}: {bad_semi} semi-transparent halo pixels!")
        if e["base_offset_y"] < 2:
            errors.append(f"{e['id']}: base_offset_y={e['base_offset_y']} < 2")
        base_row = h - e["base_offset_y"] - 1
        row_px = sum(1 for x in range(w) if im.getpixel((x, base_row))[3] > 0)
        if row_px == 0:
            errors.append(f"{e['id']}: empty base row {base_row}")
        if e["colors"] > 24:
            errors.append(f"{e['id']}: too many opaque colors ({e['colors']})")
        if raw in seen_hashes:
            errors.append(f"{e['id']}: duplicate pixel buffer!")
        seen_hashes.add(raw)
        e["technical_checks_passed"] = not any(err.startswith(f"{e['id']}:") for err in errors)
    return errors


def _write_rust_data(entries: list[dict[str, Any]], atlas_w: int, atlas_h: int) -> None:
    """Emit static Rust metadata pointing into embedded assets/flora/flora_atlas.png."""
    lines = [
        "// @generated by tools/flora_gen/build_library.py — do not edit by hand.",
        "// Built with ArtCraft CLI (vectorcraft-cli + photocraft-cli).",
        "",
        "pub const FLORA_ATLAS_PNG: &[u8] = include_bytes!(\"../../assets/flora/flora_atlas.png\");",
        f"#[allow(dead_code)] pub const FLORA_ATLAS_W: u32 = {atlas_w};",
        f"#[allow(dead_code)] pub const FLORA_ATLAS_H: u32 = {atlas_h};",
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct FloraMeta {",
        "    pub id: &'static str,",
        "    pub category: &'static str,",
        "    pub biome: &'static str,",
        "    pub prop_kind: &'static str,",
        "    pub height_class: &'static str,",
        "    pub x: u32,",
        "    pub y: u32,",
        "    pub w: u32,",
        "    pub h: u32,",
        "    pub base_offset_y: u32,",
        "}",
        "",
        f"pub const FLORA_ENTRIES: &[FloraMeta] = &[",
    ]
    for e in sorted(entries, key=lambda x: (x["category"], x["biome"], x["prop_kind"], x["id"])):
        lines.append(
            f'    FloraMeta {{ id: "{e["id"]}", category: "{e["category"]}", biome: "{e["biome"]}", '
            f'prop_kind: "{e["prop_kind"]}", height_class: "{e["height_class"]}", '
            f'x: {e["atlas_x"]}, y: {e["atlas_y"]}, w: {e["width"]}, h: {e["height"]}, '
            f'base_offset_y: {e["base_offset_y"]} }},'
        )
    lines.append("];")
    lines.append("")
    RUST_DATA_PATH.write_text("\n".join(lines), encoding="utf-8")


def _build_previews(entries: list[dict[str, Any]]) -> None:
    PREVIEWS_DIR.mkdir(parents=True, exist_ok=True)
    bg_map = {
        "EmeraldMeadow": (68, 122, 74, 255),
        "AutumnWoodland": (122, 82, 54, 255),
        "BorealTaiga": (52, 92, 78, 255),
        "SnowyAlpine": (196, 214, 236, 255),
        "GloamfenMarsh": (54, 82, 66, 255),
        "SunlitSavanna": (182, 142, 64, 255),
        "SunbakedDesert": (214, 174, 114, 255),
        "Rainforest": (36, 92, 64, 255),
        "HighlandRock": (132, 134, 136, 255),
        "Coastal": (218, 194, 138, 255),
    }

    # 1. Master Trees Sheet (all 116 trees grouped by biome rows!)
    trees_by_biome: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for e in entries:
        if e["category"] == "trees":
            trees_by_biome[e["biome"]].append(e)

    biomes_order = [
        "EmeraldMeadow", "AutumnWoodland", "BorealTaiga", "SnowyAlpine",
        "GloamfenMarsh", "SunlitSavanna", "SunbakedDesert", "Rainforest",
        "HighlandRock", "Coastal",
    ]
    cw, ch = 132, 178
    cols = 12
    sheet = Image.new("RGBA", (cols * cw, len(biomes_order) * ch), (34, 42, 38, 255))
    draw = ImageDraw.Draw(sheet)
    for r, bm in enumerate(biomes_order):
        bg = bg_map.get(bm, (64, 96, 68, 255))
        row_items = sorted(trees_by_biome[bm], key=lambda x: x["height"])
        draw.rectangle([0, r * ch, cols * cw, (r + 1) * ch - 1], fill=bg)
        draw.text((8, r * ch + 4), f"{bm} ({len(row_items)} trees)", fill=(250, 250, 240, 255))
        for c, e in enumerate(row_items[:cols]):
            im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
            x0, y0 = c * cw, r * ch
            dx = x0 + (cw - im.width) // 2
            dy = y0 + ch - 18 - im.height
            sheet.alpha_composite(im, (dx, dy))
            draw.text((x0 + 4, y0 + ch - 14), f"{e['species'][:10]} {e['height']}px", fill=(245, 245, 238, 255))
    sheet.save(PREVIEWS_DIR / "all_trees_116_1x.png")
    sheet.resize((sheet.width, sheet.height), Image.Resampling.NEAREST)

    # 2. Bushes & Flora Sheet (all 79 non-tree flora)
    flora = sorted([e for e in entries if e["category"] != "trees"], key=lambda x: (x["category"], x["biome"], x["id"]))
    fcols, fcw, fch = 10, 68, 86
    frows = (len(flora) + fcols - 1) // fcols
    fsheet = Image.new("RGBA", (fcols * fcw, frows * fch), (58, 98, 66, 255))
    fdraw = ImageDraw.Draw(fsheet)
    for i, e in enumerate(flora):
        r, c = divmod(i, fcols)
        x0, y0 = c * fcw, r * fch
        bg = bg_map.get(e["biome"], (58, 98, 66, 255))
        fdraw.rectangle([x0, y0, x0 + fcw - 1, y0 + fch - 1], fill=bg)
        im = Image.open(REPO_ROOT / e["path"]).convert("RGBA")
        dx = x0 + (fcw - im.width) // 2
        dy = y0 + fch - 16 - im.height
        fsheet.alpha_composite(im, (dx, dy))
        fdraw.text((x0 + 2, y0 + fch - 12), e["id"].split("_", 1)[1][:10], fill=(248, 248, 240, 255))
    fsheet.save(PREVIEWS_DIR / "all_flora_79_1x.png")
    fsheet.resize((fsheet.width * 2, fsheet.height * 2), Image.Resampling.NEAREST).save(PREVIEWS_DIR / "all_flora_79_2x.png")


def main() -> int:
    t0 = time.time()
    catalog = build_catalog()
    trees_n = sum(1 for c in catalog if c.category == "trees")
    flora_n = len(catalog) - trees_n
    print(f"Building {len(catalog)} assets ({trees_n} trees, {flora_n} bushes & flora) via ArtCraft CLI...")

    ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    entries: list[dict[str, Any]] = []
    with tempfile.TemporaryDirectory(prefix="flora_build_") as tmp:
        wroot = Path(tmp)
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as ex:
            futs = [ex.submit(_render_one, spec, wroot) for spec in catalog]
            done = 0
            for fut in concurrent.futures.as_completed(futs):
                entries.append(fut.result())
                done += 1
                if done % 25 == 0 or done == len(catalog):
                    print(f"  rendered {done}/{len(catalog)} ({time.time() - t0:.1f}s)")

    atlas_path = ASSETS_DIR / "flora_atlas.png"
    aw, ah = _pack_atlas(entries, atlas_path)
    print(f"Packed atlas: {atlas_path.relative_to(REPO_ROOT)} ({aw}x{ah}, {atlas_path.stat().st_size // 1024} KB)")

    errors = _run_qa(entries)
    if errors:
        print(f"QA WARNINGS/ERRORS ({len(errors)}):")
        for err in errors[:30]:
            print("  -", err)
    else:
        print(f"QA PASSED: {len(entries)}/{len(entries)} sprites clean (zero halos, valid anchors, unique buffers)!")

    manifest = {
        "schema_version": 1,
        "generated_by": "tools/flora_gen/build_library.py",
        "artcraft_tools": ["vectorcraft-cli 0.27.0", "photocraft-cli 0.24.6"],
        "atlas": {"path": "assets/flora/flora_atlas.png", "width": aw, "height": ah},
        "counts": {
            "total": len(entries),
            "trees": trees_n,
            "flora_and_bushes": flora_n,
        },
        "assets": sorted(entries, key=lambda x: x["id"]),
    }
    (ASSETS_DIR / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    _write_rust_data(entries, aw, ah)
    _build_previews(entries)
    print(f"Wrote manifest.json, src/terrain/flora_data.rs, and previews in {time.time() - t0:.1f}s.")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
