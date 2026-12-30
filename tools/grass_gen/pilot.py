#!/usr/bin/env python3
"""Quick pilot sheet for tuning G1 grass sprites before building the full atlas."""

from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))

from grass_palettes import ARCHETYPES, BIOME_ORDER, PALETTES
from grass_sprites import build_tuft


def main() -> None:
    biome = sys.argv[1] if len(sys.argv) > 1 else "meadow"
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else Path("/tmp/grass_pilot.png")
    pal = PALETTES[biome]
    scale = 5
    ground = (70, 130, 82)
    bg_detail = (94, 158, 88)
    cell_w, cell_h = 230, 230
    sheet = Image.new("RGB", (cell_w * 3, cell_h * 2), ground)
    d = ImageDraw.Draw(sheet)
    # faint checker of ground tones so sprites are judged on the real turf palette
    for gy in range(sheet.height // 32 + 1):
        for gx in range(sheet.width // 32 + 1):
            if (gx * 7 + gy * 13) % 5 == 0:
                d.rectangle((gx * 32, gy * 32, gx * 32 + 31, gy * 32 + 31), fill=bg_detail)
    for i, arch in enumerate(ARCHETYPES):
        im, info = build_tuft(pal, arch, biome)
        zoom = im.resize((im.width * scale, im.height * scale), Image.Resampling.NEAREST)
        x = (i % 3) * cell_w + (cell_w - zoom.width) // 2
        y = (i // 3) * cell_h + 12
        sheet.paste(zoom, (x, y), zoom)
        d.text(((i % 3) * cell_w + 10, (i // 3) * cell_h + cell_h - 20), f"{arch}  {im.width}x{im.height}  colors={info.colors}  base_off={info.base_offset_y}", fill=(255, 255, 255))
        # also draw a 1x copy small in the corner for the real scale read
        sheet.paste(im, ((i % 3) * cell_w + cell_w - im.width - 10, (i // 3) * cell_h + 14), im)
    sheet.save(out)
    print("wrote", out, sheet.size)


if __name__ == "__main__":
    main()
