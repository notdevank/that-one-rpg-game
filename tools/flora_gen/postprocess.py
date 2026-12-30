"""Deterministic pixel-art finalization after ArtCraft CLI rendering.

Steps:
1. Alpha hard-threshold (0 / 255) — eliminates AA halos cleanly.
2. Snap every opaque RGB to the asset's curated palette (zero stray muddy colors).
3. Remove isolated 1px orphan specks.
4. Add crisp 1px warm-umber 4-connected outline (#2f1c10).
5. Trim tightly around content with clean bottom alignment.
6. Composite translucent soft ground-contact shadow ellipse directly under the base row,
   guaranteeing base_offset_y >= 3 (matching src/terrain/art.rs contract).
"""

from __future__ import annotations

import math
from pathlib import Path
from typing import Sequence

from PIL import Image

from palettes import OUTLINE_UMBER, RGB


def _color_dist2(a: RGB, b: RGB) -> int:
    # Weighted RGB distance approximating perceptual sensitivity
    dr = a[0] - b[0]
    dg = a[1] - b[1]
    db = a[2] - b[2]
    return dr * dr * 3 + dg * dg * 4 + db * db * 2


def finalize_pixel_sprite(
    src_png: Path,
    dst_png: Path,
    palette: Sequence[RGB],
    *,
    outline: RGB = OUTLINE_UMBER,
    alpha_thresh: int = 120,
    shadow_rx_ratio: float = 0.36,
    shadow_ry: int = 3,
    min_base_offset: int = 3,
    add_outline: bool = True,
) -> dict[str, int]:
    """Normalize an ArtCraft-rendered RGBA sprite to razor-sharp 16-bit pixel art."""
    im = Image.open(src_png).convert("RGBA")
    w, h = im.size
    px = im.load()

    # 1. Hard alpha cutoff + palette quantization (zero AA intermediates!)
    pal = list(dict.fromkeys(palette))
    grid: list[list[RGB | None]] = [[None] * w for _ in range(h)]
    cache: dict[RGB, RGB] = {}
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            if a < alpha_thresh:
                continue
            key = (r, g, b)
            mapped = cache.get(key)
            if mapped is None:
                mapped = min(pal, key=lambda c: _color_dist2(key, c))
                cache[key] = mapped
            grid[y][x] = mapped

    # 2. Drop isolated 1px noise specks (no 4-neighbors)
    cleaned: list[list[RGB | None]] = [row[:] for row in grid]
    for y in range(h):
        for x in range(w):
            if grid[y][x] is None:
                continue
            has_n = (
                (x > 0 and grid[y][x - 1] is not None)
                or (x + 1 < w and grid[y][x + 1] is not None)
                or (y > 0 and grid[y - 1][x] is not None)
                or (y + 1 < h and grid[y + 1][x] is not None)
            )
            if not has_n:
                cleaned[y][x] = None
    grid = cleaned

    # 3. 1px warm-umber 4-connected outline
    if add_outline:
        pad_w, pad_h = w + 2, h + 2
        outlined: list[list[RGB | None]] = [[None] * pad_w for _ in range(pad_h)]
        for y in range(h):
            for x in range(w):
                if grid[y][x] is not None:
                    outlined[y + 1][x + 1] = grid[y][x]
        marks: list[tuple[int, int]] = []
        for y in range(pad_h):
            for x in range(pad_w):
                if outlined[y][x] is not None:
                    continue
                if (
                    (x > 0 and outlined[y][x - 1] is not None)
                    or (x + 1 < pad_w and outlined[y][x + 1] is not None)
                    or (y > 0 and outlined[y - 1][x] is not None)
                    or (y + 1 < pad_h and outlined[y + 1][x] is not None)
                ):
                    marks.append((x, y))
        for x, y in marks:
            outlined[y][x] = outline
        grid = outlined
        w, h = pad_w, pad_h

    # 4. Tight crop around opaque content
    xs = [x for y in range(h) for x in range(w) if grid[y][x] is not None]
    ys = [y for y in range(h) for x in range(w) if grid[y][x] is not None]
    if not xs:
        raise ValueError(f"Sprite {src_png} is completely empty after thresholding")
    x0, x1 = min(xs), max(xs)
    y0, y1 = min(ys), max(ys)

    cw = x1 - x0 + 1
    ch = y1 - y0 + 1
    # Ensure bottom shadow has room AND min_base_offset >= 3
    base_offset_y = max(min_base_offset, shadow_ry)
    out_w = max(18, cw + 4)  # symmetric padding for soft shadow edges
    out_h = max(16, ch + base_offset_y + 1)
    ox = (out_w - cw) // 2
    oy = 0

    out = Image.new("RGBA", (out_w, out_h), (0, 0, 0, 0))
    opx = out.load()

    # Copy opaque sprite pixels
    for y in range(ch):
        for x in range(cw):
            c = grid[y0 + y][x0 + x]
            if c is not None:
                opx[ox + x, oy + y] = (c[0], c[1], c[2], 255)

    # 5. Soft contact shadow ellipse below/around base row
    # Estimate base-row center from bottom 15% of opaque pixels (tracks trunk center cleanly!)
    bot_band_y = max(0, ch - max(3, ch // 8))
    bot_xs = [ox + x for y in range(bot_band_y, ch) for x in range(cw) if grid[y0 + y][x0 + x] is not None]
    scx = sum(bot_xs) / len(bot_xs) if bot_xs else out_w * 0.5
    base_row = ch - 1
    scy = base_row + 1
    # Shadow width fits neatly around base footprint or canopy width
    base_span = (max(bot_xs) - min(bot_xs) + 1) if bot_xs else cw * 0.4
    srx = max(5.0, min(out_w * 0.46, max(base_span * 0.92, cw * shadow_rx_ratio)))
    sry = max(2.0, float(shadow_ry))

    for y in range(max(0, int(scy - sry)), min(out_h, int(scy + sry) + 1)):
        for x in range(max(0, int(scx - srx)), min(out_w, int(scx + srx) + 1)):
            if opx[x, y][3] != 0:
                continue
            dx = (x - scx) / (srx + 0.35)
            dy = (y - scy) / (sry + 0.35)
            d = dx * dx + dy * dy
            if d <= 1.0:
                a = 104 if d < 0.48 else (76 if d < 0.80 else 44)
                opx[x, y] = (12, 18, 28, a)

    dst_png.parent.mkdir(parents=True, exist_ok=True)
    out.save(dst_png, format="PNG")
    # Confirm base_offset_y matches actual distance from bottom of image to base_row
    actual_base_offset = out_h - 1 - base_row
    return {
        "width": out_w,
        "height": out_h,
        "base_offset_y": actual_base_offset,
        "colors": len({opx[x, y] for y in range(out_h) for x in range(out_w) if opx[x, y][3] == 255}),
    }
