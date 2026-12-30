#!/usr/bin/env python3
"""Hand-posed 20x32 jump frames for the hero (S, E, N source directions).

The previous jump row was assembled from walk/run frames, so it read as a
run in place. This module authors eight real phase poses per direction on the
fixed 20x32 cell grid, keeping the locked palette and the ground row 31:

    frame 0  crouch   grounded, body lowered 2px, knees bent, arms back
    frame 1  launch   grounded, legs extending, arms thrown up
    frame 2  rise     airborne, knees bent, arms up
    frame 3  apex     airborne, tucked legs, arms up
    frame 4  fall 1   airborne, legs starting to extend, arms up/out
    frame 5  fall 2   airborne, lower, legs reaching for the ground
    frame 6  land     grounded crouch, arms out/down
    frame 7  recover  exact aligned idle frame

Airborne frames bake a modest internal lift/tuck (air bottoms stay above row
31) so the pose reads as a jump even before the engine adds its own vertical
`jump_z` offset; grounded frames still reach row 31. West is never built here:
`build_traversal_sheet.py` mirrors East cell by cell, exactly as for other clips.

Usage (refresh the authored source strips after the traversal build):
    python3 pixel_chars/hero/tools/jump_poses.py --write-strips
"""
from __future__ import annotations

import argparse
from pathlib import Path

import numpy as np
from PIL import Image

CELL_W, CELL_H = 20, 32
ROOT = Path(__file__).resolve().parents[3]

PALETTE: dict[str, tuple[int, int, int]] = {
    "#": (58, 34, 24),    # outline #3A2218
    "D": (118, 60, 40),   # deep    #763C28
    "s": (165, 99, 65),   # shade   #A56341
    "m": (190, 124, 79),  # mid     #BE7C4F
    "b": (220, 160, 100), # base    #DCA064
    "H": (252, 204, 150), # highlight #FCCC96
    "L": (28, 38, 60),    # lash    #1C263C
    "E": (33, 129, 178),  # iris    #2181B2
    "G": (206, 238, 253), # glint   #CEEEFD
}

# (pose key, per-pose dy applied to limbs, grounded)
POSES: list[tuple[str, int, bool]] = [
    ("crouch", 2, True),
    ("launch", 0, True),
    ("rise", -2, False),
    ("apex", -3, False),
    ("fall1", -2, False),
    ("fall2", -1, False),
    ("land", 2, True),
    ("recover", 0, True),
]

# Machine-readable pose table exported for atlas metadata / QA.
POSE_TABLE: list[dict] = [
    {"frame": i, "pose": key, "phase": phase, "grounded": grounded, "dy": dy}
    for i, (key, dy, grounded, phase) in enumerate([
        ("crouch", 2, True, "takeoff"),
        ("launch", 0, True, "takeoff"),
        ("rise", -2, False, "rise"),
        ("apex", -3, False, "apex"),
        ("fall1", -2, False, "fall"),
        ("fall2", -1, False, "fall"),
        ("land", 2, True, "land"),
        ("recover", 0, True, "land"),
    ])
]

GROUNDED_FRAMES = [p["frame"] for p in POSE_TABLE if p["grounded"]]
AIRBORNE_FRAMES = [p["frame"] for p in POSE_TABLE if not p["grounded"]]

# ---------------------------------------------------------------- front (S)
S_TORSO_ROWS = {
    13: "......#bs##sb#......",
    14: ".....#bbbssbbb#.....",
    15: ".....#bbbbbbbb#.....",
    16: ".....#bbbbbbbb#.....",
    17: "......#sbDDbs#......",
    18: "......#sbbbbs#......",
    19: "......#bbbbbb#......",
    20: "......#sbbbbs#......",
    21: "......#bbbbbb#......",
    22: "......#bbDDbb#......",
}
S_ARMS = {
    "crouch": [[(4, 14), (3, 18), (3, 21)], [(14, 14), (15, 18), (15, 21)]],
    "launch": [[(4, 14), (3, 11), (4, 8)], [(14, 14), (15, 11), (14, 8)]],
    "rise": [[(4, 14), (2, 10), (2, 6)], [(14, 14), (16, 10), (16, 6)]],
    "apex": [[(4, 14), (2, 10), (2, 5)], [(14, 14), (16, 10), (16, 5)]],
    "fall": [[(4, 14), (2, 12), (2, 8)], [(14, 14), (16, 12), (16, 8)]],
    "land": [[(4, 14), (2, 17), (2, 20)], [(14, 14), (16, 17), (16, 20)]],
}
S_LEGS = {
    "crouch": [[(7, 22), (5, 25), (6, 27)], [(11, 22), (13, 25), (12, 27)]],
    "launch": [[(7, 22), (7, 25), (7, 29)], [(11, 22), (11, 25), (11, 29)]],
    "rise": [[(7, 22), (5, 24), (5, 27)], [(11, 22), (13, 24), (13, 27)]],
    "apex": [[(7, 22), (5, 24), (5, 26), (7, 27)], [(11, 22), (13, 24), (13, 26), (11, 27)]],
    "fall": [[(7, 22), (6, 25), (5, 28)], [(11, 22), (12, 25), (13, 28)]],
    "land": [[(7, 22), (5, 25), (6, 27)], [(11, 22), (13, 25), (12, 27)]],
}

# ------------------------------------------------------------- back (N)
N_TORSO_ROWS = {
    17: "......#sbbbbs#......",
    18: "......#bbbbbb#......",
    19: "......#sbbbbs#......",
    20: "......#bbbbbb#......",
    21: "......#bbDDbb#......",
    22: "......#bbbbbb#......",
}

# ------------------------------------------------------- side profile (E)
E_TORSO_ROWS = {
    15: "......#Hbbbbb#......",
    16: ".......#sbbb#.......",
    17: ".......#sbbb#.......",
    18: ".......#bsbb#.......",
    19: ".......#bsbb#.......",
    20: ".......#bsbb#.......",
    21: ".......#bsbb#.......",
    22: ".......#bbDb#.......",
}
E_ARM = {
    "crouch": [(10, 15), (7, 18), (6, 21)],
    "launch": [(10, 15), (14, 12), (15, 9)],
    "rise": [(10, 15), (14, 11), (15, 7)],
    "apex": [(10, 15), (14, 10), (15, 6)],
    "fall": [(10, 15), (14, 12), (15, 8)],
    "land": [(10, 15), (7, 18), (6, 21)],
}
E_LEGS = {
    "crouch": [[(8, 22), (6, 25), (6, 27), (7, 27)], [(10, 22), (12, 25), (13, 27), (14, 27)]],
    "launch": [[(8, 22), (8, 25), (7, 29), (8, 29)], [(10, 22), (10, 25), (11, 29), (12, 29)]],
    "rise": [[(8, 22), (7, 24), (6, 26)], [(10, 22), (12, 23), (12, 25)]],
    "apex": [[(8, 22), (7, 23), (8, 25)], [(10, 22), (12, 22), (11, 24)]],
    "fall": [[(8, 22), (8, 25), (7, 27)], [(10, 22), (11, 25), (12, 27)]],
    "land": [[(8, 22), (6, 25), (6, 27), (7, 27)], [(10, 22), (12, 25), (13, 27), (14, 27)]],
}


def _empty() -> np.ndarray:
    return np.zeros((CELL_H, CELL_W, 4), dtype=np.uint8)


def _put(dst: np.ndarray, x: int, y: int, ch: str) -> None:
    if 0 <= x < CELL_W and 0 <= y < CELL_H:
        dst[y, x, :3] = PALETTE[ch]
        dst[y, x, 3] = 255


def _stamp_rect(dst: np.ndarray, src: np.ndarray, y0: int, y1: int, dy: int = 0) -> None:
    """Copy opaque pixels of src rows [y0, y1) shifted down by dy."""
    for y in range(y0, y1):
        ny = y + dy
        if not (0 <= ny < CELL_H):
            continue
        for x in range(CELL_W):
            px = src[y, x]
            if px[3]:
                dst[ny, x] = px


def _line_mask(path: list[tuple[int, int]], width: int) -> np.ndarray:
    """Fill mask for a limb; path points are top-left corners of fill blocks."""
    m = np.zeros((CELL_H, CELL_W), dtype=bool)
    for (x0, y0), (x1, y1) in zip(path, path[1:]):
        steps = max(abs(x1 - x0), abs(y1 - y0), 1)
        for i in range(steps + 1):
            t = i / steps
            cx = int(round(x0 + (x1 - x0) * t))
            cy = int(round(y0 + (y1 - y0) * t))
            for yy in range(cy, cy + width):
                for xx in range(cx, cx + width):
                    if 0 <= xx < CELL_W and 0 <= yy < CELL_H:
                        m[yy, xx] = True
    return m


def _draw_limb(dst: np.ndarray, path: list[tuple[int, int]], width: int) -> None:
    """1px outline (8-neighbour dilation outside fill), base fill, shaded bottom edge."""
    fm = _line_mask(path, width)
    om = np.zeros_like(fm)
    ys, xs = np.where(fm)
    for y, x in zip(ys, xs):
        for ddy in (-1, 0, 1):
            for ddx in (-1, 0, 1):
                ny, nx = y + ddy, x + ddx
                if 0 <= ny < CELL_H and 0 <= nx < CELL_W and not fm[ny, nx]:
                    om[ny, nx] = True
    for y, x in zip(*np.where(om)):
        dst[y, x, :3] = PALETTE["#"]
        dst[y, x, 3] = 255
    for y, x in zip(ys, xs):
        col = "s" if (y + 1 >= CELL_H or not fm[y + 1, x]) else "b"
        dst[y, x, :3] = PALETTE[col]
        dst[y, x, 3] = 255


def _body_S(dst: np.ndarray, idle: np.ndarray, dy: int) -> None:
    _stamp_rect(dst, idle, 4, 13, dy)   # head + neck from the aligned idle
    _stamp_rect(dst, idle, 13, 17, dy)  # shoulder yoke
    for y in range(17, 23):
        for x, ch in enumerate(S_TORSO_ROWS[y]):
            if ch != ".":
                _put(dst, x, y + dy, ch)


def _body_N(dst: np.ndarray, idle: np.ndarray, dy: int) -> None:
    _stamp_rect(dst, idle, 5, 14, dy)   # symmetric back head + nape
    _stamp_rect(dst, idle, 14, 17, dy)  # shoulders
    for y in range(17, 23):
        for x, ch in enumerate(N_TORSO_ROWS[y]):
            if ch != ".":
                _put(dst, x, y + dy, ch)


def _body_E(dst: np.ndarray, idle: np.ndarray, dy: int) -> None:
    _stamp_rect(dst, idle, 4, 15, dy)   # profile head + neck + shoulder top
    for y in range(15, 23):
        for x, ch in enumerate(E_TORSO_ROWS[y]):
            if ch != ".":
                _put(dst, x, y + dy, ch)


def _limb_key(pose: str) -> str:
    return "fall" if pose in ("fall1", "fall2") else pose


def build_jump_frames(direction: str, idle_frame: Image.Image) -> list[Image.Image]:
    """Return 8 hand-posed 20x32 jump frames for direction in S/E/N.

    idle_frame is the aligned idle frame (20x32) used for the character's
    head/shoulders and returned unchanged as frame 8 (recover).
    """
    if direction not in ("S", "E", "N"):
        raise ValueError(f"direction must be S, E or N (got {direction!r})")
    idle = np.asarray(idle_frame.convert("RGBA"))
    if idle.shape[:2] != (CELL_H, CELL_W):
        raise ValueError(f"idle frame must be {CELL_W}x{CELL_H}, got {idle.shape[1]}x{idle.shape[0]}")

    frames: list[Image.Image] = []
    for pose, dy, _grounded in POSES:
        if pose == "recover":
            frames.append(Image.fromarray(idle.copy(), "RGBA"))
            continue
        a = _empty()
        key = _limb_key(pose)
        if direction == "S":
            for path in S_LEGS[key]:
                _draw_limb(a, [(x, y + dy) for x, y in path], width=2)
            for path in S_ARMS[key]:
                _draw_limb(a, [(x, y + dy) for x, y in path], width=1)
            _body_S(a, idle, dy)
        elif direction == "N":
            for path in S_LEGS[key]:
                _draw_limb(a, [(x, y + dy) for x, y in path], width=2)
            for path in S_ARMS[key]:
                _draw_limb(a, [(x, y + 1 + dy) for x, y in path], width=1)
            _body_N(a, idle, dy)
        else:  # E: one near arm, two offset legs, slim profile torso
            for path in E_LEGS[key]:
                _draw_limb(a, [(x, y + dy) for x, y in path], width=2)
            _draw_limb(a, [(x, y + dy) for x, y in E_ARM[key]], width=1)
            _body_E(a, idle, dy)
        frames.append(Image.fromarray(a, "RGBA"))
    return frames


def _load_idle(path: Path) -> Image.Image:
    im = Image.open(path).convert("RGBA")
    if im.size != (CELL_W * 8, CELL_H):
        raise ValueError(f"{path}: expected {CELL_W * 8}x{CELL_H}, got {im.size}")
    return im.crop((0, 0, CELL_W, CELL_H))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--refined-dir", type=Path, default=ROOT / "pixel_chars" / "hero" / "refined",
                    help="directory holding aligned hero_idle_<dir>_native.png strips")
    ap.add_argument("--source-dir", type=Path, default=ROOT / "pixel_chars" / "hero" / "strips",
                    help="directory to write hero_jump_<dir>_native.png strips into")
    ap.add_argument("--write-strips", action="store_true",
                    help="write the generated S/E/N jump strips into --source-dir")
    args = ap.parse_args()

    for d in ("S", "E", "N"):
        idle = _load_idle(args.refined_dir / f"hero_idle_{d}_native.png")
        frames = build_jump_frames(d, idle)
        if args.write_strips:
            strip = Image.new("RGBA", (CELL_W * len(frames), CELL_H), (0, 0, 0, 0))
            for i, f in enumerate(frames):
                strip.alpha_composite(f, (i * CELL_W, 0))
            out = args.source_dir / f"hero_jump_{d}_native.png"
            strip.save(out)
            print(f"wrote {out}")
    if not args.write_strips:
        print("dry run: no files written (pass --write-strips to refresh jump strips)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
