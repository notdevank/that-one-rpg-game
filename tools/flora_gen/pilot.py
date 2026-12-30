#!/usr/bin/env python3
"""Pilot sheet generator: test 12 hero trees + 5 flora via ArtCraft CLI and composite onto real game ground."""

from __future__ import annotations

import random
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

from artcraft_cli import render_svg_via_artcraft
from botany_svg import (
    build_acacia_tree,
    build_broadleaf_tree,
    build_bush,
    build_cactus,
    build_conifer_tree,
    build_flower_clump,
    build_glowcap,
    build_juniper_tree,
    build_kapok_tree,
    build_palm_tree,
    build_reeds,
    build_willow_tree,
)
from palettes import ACCENTS, BARK_RAMPS, FOLIAGE_RAMPS, OUTLINE_UMBER
from postprocess import finalize_pixel_sprite


def main() -> None:
    out_dir = Path("/tmp/flora_pilot")
    out_dir.mkdir(parents=True, exist_ok=True)

    specs = [
        ("oak_ancient", 92, 128, lambda r: build_broadleaf_tree(r, w=92, h=128, foliage=FOLIAGE_RAMPS["meadow_oak"], bark=BARK_RAMPS["oak"], crown_style="wide"), FOLIAGE_RAMPS["meadow_oak"] + BARK_RAMPS["oak"]),
        ("birch_mid", 60, 96, lambda r: build_broadleaf_tree(r, w=60, h=96, foliage=FOLIAGE_RAMPS["meadow_birch"], bark=BARK_RAMPS["birch"], crown_style="tiered", lenticels=True), FOLIAGE_RAMPS["meadow_birch"] + BARK_RAMPS["birch"] + [(42, 36, 34)]),
        ("blossom_sm", 58, 74, lambda r: build_broadleaf_tree(r, w=58, h=74, foliage=FOLIAGE_RAMPS["blossom_pink"], bark=BARK_RAMPS["dark_oak"], crown_style="round", accent=ACCENTS["white_petal"]), FOLIAGE_RAMPS["blossom_pink"] + BARK_RAMPS["dark_oak"] + [ACCENTS["white_petal"], ACCENTS["pink_petal"]]),
        ("maple_tall", 82, 118, lambda r: build_broadleaf_tree(r, w=82, h=118, foliage=FOLIAGE_RAMPS["autumn_crimson"], bark=BARK_RAMPS["dark_oak"], crown_style="pointed"), FOLIAGE_RAMPS["autumn_crimson"] + BARK_RAMPS["dark_oak"]),
        ("spruce_tall", 72, 128, lambda r: build_conifer_tree(r, w=72, h=128, foliage=FOLIAGE_RAMPS["taiga_spruce"], bark=BARK_RAMPS["dark_oak"], style="spruce"), FOLIAGE_RAMPS["taiga_spruce"] + BARK_RAMPS["dark_oak"]),
        ("alpine_snow_fir", 66, 98, lambda r: build_conifer_tree(r, w=66, h=98, foliage=FOLIAGE_RAMPS["alpine_pine"], bark=BARK_RAMPS["dark_oak"], style="fir", snow_ramp=FOLIAGE_RAMPS["alpine_snow"]), FOLIAGE_RAMPS["alpine_pine"] + FOLIAGE_RAMPS["alpine_snow"] + BARK_RAMPS["dark_oak"]),
        ("willow_wide", 96, 102, lambda r: build_willow_tree(r, w=96, h=102, foliage=FOLIAGE_RAMPS["marsh_willow"], bark=BARK_RAMPS["cypress"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"]), FOLIAGE_RAMPS["marsh_willow"] + FOLIAGE_RAMPS["marsh_moss"] + BARK_RAMPS["cypress"]),
        ("acacia_hero", 104, 96, lambda r: build_acacia_tree(r, w=104, h=96, foliage=FOLIAGE_RAMPS["savanna_acacia"], bark=BARK_RAMPS["oak"]), FOLIAGE_RAMPS["savanna_acacia"] + BARK_RAMPS["oak"]),
        ("desert_palm", 78, 116, lambda r: build_palm_tree(r, w=78, h=116, foliage=FOLIAGE_RAMPS["desert_palm"], bark=BARK_RAMPS["palm"], lean_dir=1, fronds=7, fruit=ACCENTS["date_gold"]), FOLIAGE_RAMPS["desert_palm"] + BARK_RAMPS["palm"] + [ACCENTS["date_gold"]]),
        ("kapok_giant", 112, 142, lambda r: build_kapok_tree(r, w=112, h=142, foliage=FOLIAGE_RAMPS["jungle_kapok"], bark=BARK_RAMPS["jungle"], moss_ramp=FOLIAGE_RAMPS["marsh_moss"], aerial_roots=True), FOLIAGE_RAMPS["jungle_kapok"] + FOLIAGE_RAMPS["marsh_moss"] + BARK_RAMPS["jungle"]),
        ("cliff_juniper", 68, 72, lambda r: build_juniper_tree(r, w=68, h=72, foliage=FOLIAGE_RAMPS["highland_juniper"], bark=BARK_RAMPS["cypress"], wind_dir=1), FOLIAGE_RAMPS["highland_juniper"] + BARK_RAMPS["cypress"]),
        ("berry_bush", 44, 34, lambda r: build_bush(r, w=44, h=34, foliage=FOLIAGE_RAMPS["meadow_oak"], accent=ACCENTS["red_berry"], accent_count=9, wild_shape="wide"), FOLIAGE_RAMPS["meadow_oak"] + [ACCENTS["red_berry"]]),
        ("flowers_meadow", 28, 26, lambda r: build_flower_clump(r, w=28, h=26, stem_ramp=FOLIAGE_RAMPS["meadow_deep"], petal_a=ACCENTS["white_petal"], petal_b=ACCENTS["blue_petal"], count=5), FOLIAGE_RAMPS["meadow_deep"] + [ACCENTS["white_petal"], ACCENTS["blue_petal"], ACCENTS["yellow_petal"]]),
        ("reeds_cattail", 28, 38, lambda r: build_reeds(r, w=28, h=38, ramp=FOLIAGE_RAMPS["reeds_green"], cattails=2), FOLIAGE_RAMPS["reeds_green"] + [ACCENTS["cattail"], ACCENTS["cattail_hi"]]),
        ("glowcap_cluster", 32, 28, lambda r: build_glowcap(r, w=32, h=28, cap_ramp=FOLIAGE_RAMPS["glowcap_cyan"], count=3), FOLIAGE_RAMPS["glowcap_cyan"] + [ACCENTS["stem_cream"]]),
        ("saguaro_bloom", 34, 52, lambda r: build_cactus(r, w=34, h=52, ramp=FOLIAGE_RAMPS["desert_cactus"], style="saguaro", bloom=True), FOLIAGE_RAMPS["desert_cactus"] + [ACCENTS["cactus_bloom"]]),
    ]

    rendered: list[tuple[str, Image.Image, dict[str, int]]] = []
    with tempfile.TemporaryDirectory(prefix="pilot_ac_") as tmp:
        wdir = Path(tmp)
        for idx, (name, w, h, fn, pal) in enumerate(specs):
            rng = random.Random(1000 + idx * 37)
            svg = fn(rng)
            raw_png = wdir / f"{name}_raw.png"
            final_png = out_dir / f"{name}.png"
            render_svg_via_artcraft(svg, raw_png, w, h, supersample=2, work_dir=wdir)
            meta = finalize_pixel_sprite(raw_png, final_png, pal, outline=OUTLINE_UMBER)
            rendered.append((name, Image.open(final_png).convert("RGBA"), meta))
            print(f"{name:18s} -> {meta['width']}x{meta['height']} base={meta['base_offset_y']} colors={meta['colors']}")

    # Build a crisp contact sheet on the game's actual meadow grass tone + dark contrast row
    cols = 4
    cell_w, cell_h = 140, 175
    rows = (len(rendered) + cols - 1) // cols
    sheet = Image.new("RGBA", (cols * cell_w, rows * cell_h), (64, 118, 72, 255))
    draw = ImageDraw.Draw(sheet)
    for i, (name, im, meta) in enumerate(rendered):
        r, c = divmod(i, cols)
        x0, y0 = c * cell_w, r * cell_h
        # Alternate ground bands so light/dark contrast is immediately judgeable
        bg = (72, 126, 78, 255) if (r + c) % 2 == 0 else (46, 90, 68, 255)
        if "snow" in name or "alpine" in name:
            bg = (196, 214, 236, 255)
        elif "desert" in name or "saguaro" in name or "acacia" in name:
            bg = (212, 178, 120, 255)
        elif "maple" in name:
            bg = (132, 92, 62, 255)
        elif "juniper" in name:
            bg = (146, 148, 142, 255)
        draw.rectangle([x0, y0, x0 + cell_w - 1, y0 + cell_h - 1], fill=bg)
        dx = x0 + (cell_w - im.width) // 2
        dy = y0 + cell_h - 22 - im.height
        sheet.alpha_composite(im, (dx, dy))
        draw.text((x0 + 6, y0 + cell_h - 16), f"{name} ({im.width}x{im.height})", fill=(245, 245, 240, 255))

    sheet_1x = out_dir / "pilot_sheet_1x.png"
    sheet_2x = out_dir / "pilot_sheet_2x.png"
    sheet.save(sheet_1x)
    sheet.resize((sheet.width * 2, sheet.height * 2), Image.Resampling.NEAREST).save(sheet_2x)
    print("Saved:", sheet_1x, sheet_2x)


if __name__ == "__main__":
    main()
