#!/usr/bin/env python3
"""Extract the 8-direction Gemini base-mannequin board to native 20x32 strips.

Source: pixel_chars/hero/raw/hero_traversal_8dir_gemini.png (1728x2304 presentation board).
The board carries 8 direction rows x (4 idle + 6 walk + 6 run) figures, but it is not an
engine sheet: figures are ~168 px tall, on a baked dark background, with titles, labels and
grid lines. This tool:

  1. Detects the 8 figure rows and 16 frame columns from the warm (skin/cloth) pixels.
  2. Crops EVERY figure with one fixed source window per row/column (no per-frame scale drift),
     resamples it to the 20x32 cell, and cuts a binary alpha mask.
  3. Smooths away the source's AI shading noise (0.55 px Gaussian + gentle unsharp mask on
     the 20x32 result) and snaps the interior to the new hero palette; the silhouette gets
     a crisp 1px outline (#2B1918). The small unsharp pass keeps the eyes/brow and
     arm/leg seams readable after the blur.
  4. Fills tiny enclosed 1-2 px transparent holes caused by the warm-key mask (larger gaps,
     such as the NE idle leg slit, are kept).
  5. Uses the five right/canonical rows S, SE, E, NE, N from the board and builds the left
     half by exact per-cell horizontal mirroring: NW <- NE, W <- E, SW <- SE. This also drops
     the Gemini sparkle watermark that sits on the source's bottom-right SW run frame.
  6. Rows are kept in the board's counter-clockwise compass order: S, SE, E, NE, N, NW, W, SW.
     Output strips: pixel_chars/hero/strips_8dir/hero_<clip>_<dir>_native.png
     (idle: 80x32 = 4 frames, walk/run: 120x32 = 6 frames, cell 20x32).

No generative calls or network access are involved; the raw board is the only source.

Usage:
    python3 pixel_chars/hero/tools/extract_gemini8_sheet.py
"""
from __future__ import annotations

from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parents[3]
RAW_BOARD = ROOT / "pixel_chars" / "hero" / "raw" / "hero_traversal_8dir_gemini.png"
STRIPS_DIR = ROOT / "pixel_chars" / "hero" / "strips_8dir"

CELL_W, CELL_H = 20, 32
GROUND_ROW = 31

# Source board extraction geometry (pixels). One fixed window around each figure's column
# centre / row baseline maps to one 20x32 cell; keep these constant so frames do not drift.
WIN_W, WIN_H = 90, 190
ROW_BASELINE_PAD = 2
WARM_MARGIN = 4         # r > b + 4 identifies skin/cloth/outline vs the navy board
BOTTOM_MASK_MIN = 60    # reject near-black background pixels from the warm key
ALPHA_THRESHOLD = 128   # binary alpha after resampling
BLUR_RADIUS = 0.55      # smooths AI shading noise before palette snap
UNSHARP_PERCENT = 120   # restores eye/brow and seam contrast after the blur
HOLE_FILL_MAX = 2       # fill enclosed transparent holes up to this many pixels

# New locked palette for the 8-direction base-mannequin hero (10 colours).
# Row 0 is the outline colour; rows 1..9 are the interior ramp (dark -> light).
PALETTE: list[tuple[int, int, int]] = [
    (43, 25, 24),    # #2B1918 outline
    (90, 53, 40),    # #5A3528 deep
    (122, 78, 60),   # #7A4E3C shade dark
    (145, 104, 84),  # #916854 cloth/shade mid
    (168, 121, 97),  # #A87961 skin shadow
    (190, 140, 109), # #BE8C6D mid
    (214, 161, 123), # #D6A17B base low
    (229, 176, 138), # #E5B08A base
    (238, 189, 148), # #EEBD94 light
    (246, 207, 170), # #F6CFAA highlight
]
PALETTE_ARR = np.array(PALETTE, dtype=np.int16)
PALETTE_HEX = ["#%02X%02X%02X" % c for c in PALETTE]
INTERIOR_ARR = PALETTE_ARR[1:]

CLIPS = [("idle", 4), ("walk", 6), ("run", 6)]
CLIP_COLUMNS = 4 + 6 + 6  # total frame columns on the source board

# Sheet row order (counter-clockwise from the viewer, same as the source board).
# (id, game Dir8 name, game Dir8 index, view label, mirror-of or None)
DIRECTIONS = [
    ("S",  "Down",      0, "south / front",                     None),
    ("SE", "DownRight", 7, "south-east / 3/4 front right",      None),
    ("E",  "Right",     6, "east / right profile",              None),
    ("NE", "UpRight",   5, "north-east / 3/4 back right",       None),
    ("N",  "Up",        4, "north / back",                      None),
    ("NW", "UpLeft",    3, "north-west / 3/4 back left",        "NE"),
    ("W",  "Left",      2, "west / left profile",               "E"),
    ("SW", "DownLeft",  1, "south-west / 3/4 front left",       "SE"),
]
CANONICAL_DIRS = ["S", "SE", "E", "NE", "N"]
SOURCE_ROWS_USED = 5


def _runs(profile: np.ndarray, threshold: int, min_len: int) -> list[tuple[int, int]]:
    on = profile > threshold
    out: list[tuple[int, int]] = []
    start = None
    for i, val in enumerate(on):
        if val and start is None:
            start = i
        elif not val and start is not None:
            if i - start >= min_len:
                out.append((start, i - 1))
            start = None
    if start is not None and len(profile) - start >= min_len:
        out.append((start, len(profile) - 1))
    return out


def _snap(rgb: np.ndarray, palette: np.ndarray) -> np.ndarray:
    """Nearest-colour palette snap for an HxWx3 uint8/float array."""
    diff = rgb[:, :, None, :].astype(np.int32) - palette[None, None, :, :].astype(np.int32)
    d = (diff * diff).sum(axis=3)
    return palette[d.argmin(axis=2)].astype(np.uint8)


def _boundary_mask(alpha: np.ndarray) -> np.ndarray:
    """Opaque pixels touching transparent space (8-neighbour) — 1px silhouette ring."""
    opaque = alpha > 0
    eroded = opaque.copy()
    h, w = opaque.shape
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            if dx == 0 and dy == 0:
                continue
            sh = np.zeros_like(opaque)
            ys = slice(max(0, dy), min(h, h + dy))
            xs = slice(max(0, dx), min(w, w + dx))
            yd = slice(max(0, -dy), min(h, h - dy))
            xd = slice(max(0, -dx), min(w, w - dx))
            sh[ys, xs] = opaque[yd, xd]
            eroded &= sh  # every existing 8-neighbour must be opaque to stay interior
    return opaque & ~eroded


def _fill_tiny_holes(out: np.ndarray, blurred_rgb: np.ndarray, max_size: int) -> int:
    """Fill enclosed transparent pockets <= max_size pixels; return number filled."""
    alpha0 = out[..., 3] == 0
    h, w = alpha0.shape
    outside = np.zeros_like(alpha0)
    stack: list[tuple[int, int]] = []
    for x in range(w):
        for y in (0, h - 1):
            if alpha0[y, x] and not outside[y, x]:
                outside[y, x] = True
                stack.append((y, x))
    for y in range(h):
        for x in (0, w - 1):
            if alpha0[y, x] and not outside[y, x]:
                outside[y, x] = True
                stack.append((y, x))
    while stack:
        y, x = stack.pop()
        for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            ny, nx = y + dy, x + dx
            if 0 <= ny < h and 0 <= nx < w and alpha0[ny, nx] and not outside[ny, nx]:
                outside[ny, nx] = True
                stack.append((ny, nx))
    enclosed = alpha0 & ~outside
    seen = np.zeros_like(enclosed)
    filled = 0
    for y in range(h):
        for x in range(w):
            if enclosed[y, x] and not seen[y, x]:
                comp: list[tuple[int, int]] = []
                st = [(y, x)]
                seen[y, x] = True
                while st:
                    yy, xx = st.pop()
                    comp.append((yy, xx))
                    for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        ny, nx = yy + dy, xx + dx
                        if 0 <= ny < h and 0 <= nx < w and enclosed[ny, nx] and not seen[ny, nx]:
                            seen[ny, nx] = True
                            st.append((ny, nx))
                if len(comp) <= max_size:
                    for yy, xx in comp:
                        rgb = _snap(blurred_rgb[yy:yy + 1, xx:xx + 1], INTERIOR_ARR)[0, 0]
                        out[yy, xx, :3] = rgb
                        out[yy, xx, 3] = 255
                        filled += 1
    return filled


def _extract_cell(board: np.ndarray, mask: np.ndarray, row: tuple[int, int], col_center: float) -> np.ndarray:
    y0, y1 = row
    x_start = int(round(col_center - WIN_W / 2))
    x_end = x_start + WIN_W
    y_end = y1 + ROW_BASELINE_PAD
    y_start = y_end - WIN_H
    if x_start < 0 or y_start < 0 or x_end > board.shape[1] or y_end > board.shape[0]:
        raise ValueError(f"extraction window out of bounds: x {x_start}..{x_end}, y {y_start}..{y_end}")

    sub = board[y_start:y_end, x_start:x_end]
    sm = mask[y_start:y_end, x_start:x_end]

    rgb = np.asarray(Image.fromarray(sub, "RGB").resize((CELL_W, CELL_H), Image.LANCZOS))
    alpha = np.asarray(Image.fromarray((sm * 255).astype(np.uint8), "L").resize((CELL_W, CELL_H), Image.LANCZOS))
    out = np.zeros((CELL_H, CELL_W, 4), dtype=np.uint8)
    out[..., :3] = rgb
    out[..., 3] = np.where(alpha >= ALPHA_THRESHOLD, 255, 0)

    # Smooth away source shading noise on a neutral mid-tone, then snap the interior.
    comp = Image.new("RGB", (CELL_W, CELL_H), (180, 130, 100))
    comp.paste(Image.fromarray(out[..., :3], "RGB"), (0, 0), Image.fromarray(out[..., 3], "L"))
    blurred_img = comp.filter(ImageFilter.GaussianBlur(BLUR_RADIUS))
    blurred_img = blurred_img.filter(ImageFilter.UnsharpMask(radius=1, percent=UNSHARP_PERCENT, threshold=0))
    blurred = np.asarray(blurred_img)

    interior = _snap(blurred, INTERIOR_ARR)
    opaque = out[..., 3] > 0
    out[..., :3][opaque] = interior[opaque]
    out[_boundary_mask(out[..., 3]), :3] = PALETTE[0]
    out[~opaque] = 0

    _fill_tiny_holes(out, blurred, HOLE_FILL_MAX)
    # Re-assert the outline after hole filling (filled pockets sit inside, so this is a no-op
    # unless a filled pixel touches the ring, in which case the crisp outline wins).
    out[_boundary_mask(out[..., 3]), :3] = PALETTE[0]
    return out


def _validate_cell(cell: np.ndarray, where: str) -> None:
    if cell.shape != (CELL_H, CELL_W, 4):
        raise ValueError(f"{where}: bad shape {cell.shape}")
    opaque = cell[..., 3] > 0
    if not opaque.any():
        raise ValueError(f"{where}: empty cell")
    alpha = set(int(v) for v in np.unique(cell[..., 3]))
    if not alpha <= {0, 255}:
        raise ValueError(f"{where}: non-binary alpha {alpha}")
    rgb = {tuple(int(v) for v in px) for px in cell[opaque][:, :3]}
    if not rgb <= set(PALETTE):
        raise ValueError(f"{where}: colours outside palette: {rgb - set(PALETTE)}")
    if int(cell[:, 0, 3].sum() + cell[:, -1, 3].sum() + cell[0, :, 3].sum()) != 0:
        raise ValueError(f"{where}: pixels on left/right/top cell border")


def extract_all(board_path: Path = RAW_BOARD) -> dict[str, dict[str, list[np.ndarray]]]:
    """Return frames[dir_id][clip_id] = list of 20x32 RGBA numpy arrays (sheet row order)."""
    board = np.asarray(Image.open(board_path).convert("RGB"))
    r = board[..., 0].astype(np.int16)
    g = board[..., 1].astype(np.int16)
    b = board[..., 2].astype(np.int16)
    mask = (r > b + WARM_MARGIN) & (r + g + b > BOTTOM_MASK_MIN)

    rows = _runs(mask.sum(axis=1), 10, 50)
    if len(rows) != 8:
        raise ValueError(f"expected 8 figure rows, found {len(rows)}: {rows}")
    row_cols = [_runs(mask[y0:y1 + 1].sum(axis=0), 2, 20) for (y0, y1) in rows]
    for i, cols in enumerate(row_cols):
        if len(cols) != CLIP_COLUMNS:
            raise ValueError(f"row {i}: expected {CLIP_COLUMNS} frame columns, found {len(cols)}")

    centers = [
        float(np.median([(row_cols[ri][ci][0] + row_cols[ri][ci][1]) / 2.0 for ri in range(8)]))
        for ci in range(CLIP_COLUMNS)
    ]

    canonical: dict[str, dict[str, list[np.ndarray]]] = {}
    for ri, d in enumerate(CANONICAL_DIRS):
        clip_frames: dict[str, list[np.ndarray]] = {}
        col = 0
        for clip, count in CLIPS:
            frames: list[np.ndarray] = []
            for ci in range(col, col + count):
                cell = _extract_cell(board, mask, rows[ri], centers[ci])
                _validate_cell(cell, f"{d} {clip} frame {ci - col + 1}")
                frames.append(cell)
            clip_frames[clip] = frames
            col += count
        canonical[d] = clip_frames

    frames: dict[str, dict[str, list[np.ndarray]]] = {}
    for d, _game_name, _game_idx, _view, mirror_of in DIRECTIONS:
        if mirror_of is None:
            frames[d] = {clip: [f.copy() for f in canonical[d][clip]] for clip, _n in CLIPS}
        else:
            frames[d] = {
                clip: [np.ascontiguousarray(np.fliplr(f)) for f in canonical[mirror_of][clip]]
                for clip, _n in CLIPS
            }
            for clip, _n in CLIPS:
                for i, cell in enumerate(frames[d][clip]):
                    _validate_cell(cell, f"{d} {clip} frame {i + 1} (mirror of {mirror_of})")
    return frames


def write_strips(frames: dict[str, dict[str, list[np.ndarray]]], out_dir: Path = STRIPS_DIR) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    for d, _game_name, _game_idx, _view, _mirror in DIRECTIONS:
        for clip, _count in CLIPS:
            cells = frames[d][clip]
            strip = Image.new("RGBA", (CELL_W * len(cells), CELL_H), (0, 0, 0, 0))
            for i, cell in enumerate(cells):
                strip.alpha_composite(Image.fromarray(cell, "RGBA"), (i * CELL_W, 0))
            strip.save(out_dir / f"hero_{clip}_{d}_native.png")


def main() -> int:
    frames = extract_all()
    write_strips(frames)
    total = sum(len(frames[d][clip]) for d in frames for clip, _n in CLIPS)
    print(f"wrote {len(DIRECTIONS)} directions x {len(CLIPS)} clips = {total} native 20x32 frames to {STRIPS_DIR}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
