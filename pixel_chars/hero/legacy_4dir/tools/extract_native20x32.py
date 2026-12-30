#!/usr/bin/env python3
"""Extract a native 20x32 hero strip from an NB3 4:3 2x4 card.

The card uses the shipped 104x78 virtual grid (chibi_32 2x4 layout), but the
character is authored at the game's native 20x32 cell resolution: figure about
13-15 native pixels wide and 28-29 tall, one authored pixel = one game pixel.

The skill's extractor is imported and called with foot_y=31 so a 29px-tall
figure is not clipped. Each 32x32 extraction cell is then cropped (no scaling)
to the 20x32 game cell. Nothing is resampled after extraction.
"""
from __future__ import annotations

import argparse
import json
import os
import sys
import tempfile
from pathlib import Path

from PIL import Image

SKILL_DIR = Path(os.environ.get("NB3_SKILL_DIR", Path.home() / ".dsh/skills/nb3-pixel-character-craft"))
sys.path.insert(0, str(SKILL_DIR / "tools"))
import extract_nb3_strip as nb3  # noqa: E402

# Same slot geometry as the official chibi_32 2x4 card, but keep a taller
# figure by putting the feet on the bottom row of the 32px cell.
nb3.ARCH_GRID_2X4["chibi_32"] = dict(nb3.ARCH_GRID_2X4["chibi_32"], foot_y=31)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--input", required=True, help="raw NB3 4:3 2x4 image")
    ap.add_argument("--output", required=True, help="output strip: 8 frames of 20x32")
    args = ap.parse_args()

    out = Path(args.output)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="hero_native_") as td:
        tmp = Path(td) / "cell32.png"
        result = nb3.extract_8_frames_2x4(str(args.input), "chibi_32", out_strip_path=str(tmp))
        strip32 = Image.open(tmp).convert("RGBA")
    strip20 = Image.new("RGBA", (20 * 8, 32), (0, 0, 0, 0))
    for i in range(8):
        cell = strip32.crop((i * 32, 0, (i + 1) * 32, 32))
        strip20.paste(cell.crop((6, 0, 26, 32)), (i * 20, 0))
    strip20.save(out)
    result["native_cell"] = [20, 32]
    result["out"] = str(out)
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
