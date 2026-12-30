#!/usr/bin/env python3
"""Hand-built 8-direction float loop for the base-mannequin hero.

Only the head + shoulders are kept (source idle rows 0..15). Rows 16..31 stay fully
transparent so the water layer owns the waterline (no ring/tint/splash baked in).
The loop is 8 frames drawn from the four idle frames (twice around) with a gentle
1 px upper-body bob on frames 2-5:

    frame: 0   1   2   3   4   5   6   7
    idle:  0   1   2   3   0   1   2   3
    bob:   0   0  -1  -1  -1  -1   0   0   (px, negative = up)

With a -1 bob the crop reads source rows 1..16 so the waterline row 15 still carries
the shoulder edge; rows 0..15 stay populated and row 0 stays clear. 425 ms/frame
gives the same 3.4 s loop as the earlier float clip.

Canonical directions S, SE, E, NE, N are built here; NW <- NE, W <- E, SW <- SE are
exact per-cell mirrors added by build_traversal_8dir.py.
"""
from __future__ import annotations

from typing import Iterable

import numpy as np

from extract_gemini8_sheet import CELL_H, CELL_W

FLOAT_FRAMES = 8
FLOAT_FRAME_MS = 425.0
FLOAT_WATERLINE_ROW = 15
FLOAT_BOB = [0, 0, -1, -1, -1, -1, 0, 0]
FLOAT_SOURCE = [0, 1, 2, 3, 0, 1, 2, 3]
FLOAT_POSE_TABLE = [
    {"frame": i, "source_idle_frame": FLOAT_SOURCE[i], "bob_px": FLOAT_BOB[i]}
    for i in range(FLOAT_FRAMES)
]

CANONICAL_FLOATS = ["S", "SE", "E", "NE", "N"]
MIRROR_FLOAT = {"NW": "NE", "W": "E", "SW": "SE"}


def build_float_frames(idle_frames: Iterable[np.ndarray]) -> list[np.ndarray]:
    """Return 8 float frames (20x32 RGBA arrays, rows 0..15 only) from 4 idle frames."""
    frames_idle = list(idle_frames)
    if len(frames_idle) != 4:
        raise ValueError(f"expected 4 idle frames, got {len(frames_idle)}")
    for f in frames_idle:
        if f.shape != (CELL_H, CELL_W, 4):
            raise ValueError(f"bad idle frame shape {f.shape}")

    out: list[np.ndarray] = []
    for src, bob in zip(FLOAT_SOURCE, FLOAT_BOB):
        src_arr = frames_idle[src]
        cell = np.zeros((CELL_H, CELL_W, 4), dtype=np.uint8)
        for y in range(CELL_H):
            ny = y + bob
            if 0 <= ny <= FLOAT_WATERLINE_ROW:
                row = src_arr[y]
                cell[ny] = row
        # Hard guarantee: nothing below the waterline, nothing on the top row.
        cell[FLOAT_WATERLINE_ROW + 1:] = 0
        cell[0] = 0
        out.append(cell)
    return out


def build_all_float_frames(idle_frames: dict[str, list[np.ndarray]]) -> dict[str, list[np.ndarray]]:
    """Build all 8 directions' float frames; left-facing dirs exact per-cell mirrors."""
    out: dict[str, list[np.ndarray]] = {}
    for d in CANONICAL_FLOATS:
        out[d] = build_float_frames(idle_frames[d])
    for dst, src in MIRROR_FLOAT.items():
        out[dst] = [np.ascontiguousarray(np.fliplr(f)) for f in out[src]]
    return out
