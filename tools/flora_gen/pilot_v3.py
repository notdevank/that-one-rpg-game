#!/usr/bin/env python3
"""V3 Hero Pilot: compare our new true pixel-art leaf-bundle + sel-out engine directly
beside the reference World Build oak (Tree_01.png) at 2x scale!"""

from __future__ import annotations

import random
from pathlib import Path

from PIL import Image, ImageDraw

from palettes_v3 import ACCENTS, BARK, FOLIAGE
from pixel_engine import px_acacia, px_broadleaf, px_bush, px_conifer, px_kapok, px_palm, px_willow


def main() -> None:
    out_dir = Path("/tmp/flora_v3_pilot")
    out_dir.mkdir(parents=True, exist_ok=True)

    specs = [
        ("v3_oak_ancient", (68, 122, 74, 255), lambda r: px_broadleaf(r, w=104, h=126, foliage=FOLIAGE["meadow_oak"], bark=BARK["oak"], crown_style="wide", moss=FOLIAGE["marsh_moss"])),
        ("v3_birch_tall", (52, 96, 68, 255), lambda r: px_broadleaf(r, w=68, h=110, foliage=FOLIAGE["meadow_birch"], bark=BARK["birch"], crown_style="tiered", lenticels=True)),
        ("v3_blossom_mid", (68, 122, 74, 255), lambda r: px_broadleaf(r, w=78, h=94, foliage=FOLIAGE["blossom_pink"], bark=BARK["dark_oak"], crown_style="round", accent=ACCENTS["white_petal"], blossom=True)),
        ("v3_maple_giant", (122, 82, 54, 255), lambda r: px_broadleaf(r, w=98, h=124, foliage=FOLIAGE["autumn_crimson"], bark=BARK["dark_oak"], crown_style="pointed")),
        ("v3_spruce_tall", (52, 92, 78, 255), lambda r: px_conifer(r, w=78, h=136, foliage=FOLIAGE["taiga_spruce"], bark=BARK["dark_oak"], style="spruce")),
        ("v3_alpine_snow", (196, 214, 236, 255), lambda r: px_conifer(r, w=82, h=132, foliage=FOLIAGE["alpine_pine"], bark=BARK["dark_oak"], style="fir", snow=FOLIAGE["alpine_snow"])),
        ("v3_willow_wide", (54, 82, 66, 255), lambda r: px_willow(r, w=108, h=112, foliage=FOLIAGE["marsh_willow"], bark=BARK["cypress"], moss=FOLIAGE["marsh_moss"])),
        ("v3_acacia_hero", (182, 142, 64, 255), lambda r: px_acacia(r, w=114, h=106, foliage=FOLIAGE["savanna_acacia"], bark=BARK["oak"], twin_tier=True)),
        ("v3_palm_tall", (214, 174, 114, 255), lambda r: px_palm(r, w=88, h=124, foliage=FOLIAGE["desert_palm"], bark=BARK["palm"], lean_dir=1, fronds=8, fruit=ACCENTS["date_gold"])),
        ("v3_kapok_giant", (36, 92, 64, 255), lambda r: px_kapok(r, w=114, h=148, foliage=FOLIAGE["jungle_kapok"], bark=BARK["jungle"], moss=FOLIAGE["marsh_moss"], aerial_roots=True)),
        ("v3_bush_berry", (68, 122, 74, 255), lambda r: px_bush(r, w=48, h=36, foliage=FOLIAGE["meadow_oak"], accent=ACCENTS["red_berry"], wild_shape="wide")),
        ("v3_bush_snow", (196, 214, 236, 255), lambda r: px_bush(r, w=48, h=36, foliage=FOLIAGE["alpine_pine"], snow=FOLIAGE["alpine_snow"], wild_shape="wide")),
    ]

    cols = 4
    cw, ch = 140, 175
    rows = (len(specs) + cols - 1) // cols
    sheet = Image.new("RGBA", (cols * cw, rows * ch), (48, 84, 58, 255))
    draw = ImageDraw.Draw(sheet)

    for i, (name, bg, fn) in enumerate(specs):
        rng = random.Random(4200 + i * 73)
        im, meta = fn(rng)
        im.save(out_dir / f"{name}.png")
        r, c = divmod(i, cols)
        x0, y0 = c * cw, r * ch
        draw.rectangle([x0, y0, x0 + cw - 1, y0 + ch - 1], fill=bg)
        sheet.alpha_composite(im, (x0 + (cw - im.width) // 2, y0 + ch - 20 - im.height))
        draw.text((x0 + 6, y0 + ch - 15), f"{name} {meta['width']}x{meta['height']} ({meta['colors']}c)", fill=(250, 250, 240, 255))
        print(f"{name:18s} -> {meta['width']}x{meta['height']} colors={meta['colors']} base={meta['base_offset_y']}")

    s1 = out_dir / "v3_pilot_1x.png"
    s2 = out_dir / "v3_pilot_2x.png"
    sheet.save(s1)
    sheet.resize((sheet.width * 2, sheet.height * 2), Image.Resampling.NEAREST).save(s2)
    print("Saved:", s2)


if __name__ == "__main__":
    main()
