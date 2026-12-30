#!/usr/bin/env python3
"""Hand-posed 20x32 jump frames for the 8-direction base-mannequin hero.

The base board only contains idle/walk/run, so Jump is authored here on top of the
extracted idle frames. Five canonical directions (S, SE, E, NE, N) are posed directly;
NW <- NE, W <- E, SW <- SE are exact per-cell mirrors added by the caller.

Phase order (8 frames, same convention as the earlier 4-dir jump set):
    0 crouch   grounded, body lowered 2 px, knees bent, arms back/down
    1 launch   grounded, legs driving straight, arms thrown up
    2 rise     airborne, knees bent, arms up
    3 apex     airborne, legs tucked, arms up
    4 fall 1   airborne, legs extending, arms up/out
    5 fall 2   airborne (1 px lower body), legs reaching for the ground
    6 land     grounded crouch, arms out/down
    7 recover  exact aligned idle frame 0

Because the 20x32 base mannequin already fills rows 2..31, upward body travel is capped
at 1 px (row 0 must stay clear); the jump reads through the crouch/stretch, leg tuck and
arm swing, and the engine can still add its own jump_z offset.

Usage:
    python3 pixel_chars/hero/tools/jump_poses_8dir.py   # writes generated strips for review
"""
from __future__ import annotations

from pathlib import Path

import numpy as np
from PIL import Image

from extract_gemini8_sheet import CELL_H, CELL_W, PALETTE, ROOT, STRIPS_DIR

# Palette characters (same notation used in the base spritesheet maps)
C = {
    "#": PALETTE[0],  # outline
    "d": PALETTE[1],  # deep
    "1": PALETTE[2],  # shade dark
    "c": PALETTE[3],  # cloth shade
    "2": PALETTE[4],  # skin shadow
    "3": PALETTE[5],  # mid
    "4": PALETTE[6],  # base low
    "5": PALETTE[7],  # base
    "6": PALETTE[8],  # light
    "7": PALETTE[9],  # highlight
}

# (pose key, body dy, grounded)
POSES: list[tuple[str, int, bool]] = [
    ("crouch", 2, True),
    ("launch", 0, True),
    ("rise", -1, False),
    ("apex", -1, False),
    ("fall1", -1, False),
    ("fall2", 0, False),
    ("land", 2, True),
    ("recover", 0, True),
]

POSE_TABLE: list[dict] = [
    {"frame": i, "pose": key, "phase": phase, "grounded": grounded, "dy": dy}
    for i, (key, dy, grounded, phase) in enumerate([
        ("crouch", 2, True, "takeoff"),
        ("launch", 0, True, "takeoff"),
        ("rise", -1, False, "rise"),
        ("apex", -1, False, "apex"),
        ("fall1", -1, False, "fall"),
        ("fall2", 0, False, "fall"),
        ("land", 2, True, "land"),
        ("recover", 0, True, "land"),
    ])
]

GROUNDED_FRAMES = [p["frame"] for p in POSE_TABLE if p["grounded"]]
AIRBORNE_FRAMES = [p["frame"] for p in POSE_TABLE if not p["grounded"]]

# ---------------------------------------------------------------- body cores
# S / SE / NE / N: head + shoulders are copied from the idle frame through row 15
# (inclusive), then these clean armless torso rows (x = 5..14) sit below.
TORSO_BN = {
    16: "#65666656#",
    17: "#65555556#",
    18: "#5c5555c5#",
    19: "#5c5555c5#",
    20: "#4c3333c4#",
    21: "#4c3333c4#",
    22: "#2cc33cc2#",
}
TORSO_N = {
    16: "#65555556#",
    17: "#65555556#",
    18: "#55c33c55#",
    19: "#55c33c55#",
    20: "#54c33c45#",
    21: "#34c33c43#",
    22: "#2cc33cc2#",
}
TORSO_SE = {
    16: "#55555666#",
    17: "#55555666#",
    18: "#4c555665#",
    19: "#4c555665#",
    20: "#4c333554#",
    21: "#4c333554#",
    22: "#2ccc3cc2#",
}
TORSO_NE = {
    16: "#65555666#",
    17: "#65555666#",
    18: "#4c555666#",
    19: "#4c555666#",
    20: "#4c333554#",
    21: "#4c333554#",
    22: "#2ccc3cc2#",
}
# E profile: narrower 7-px torso (x = 7..13), rows 15..22.
TORSO_E = {
    15: "#65566#",
    16: "#65566#",
    17: "#5c566#",
    18: "#5c556#",
    19: "#4c456#",
    20: "#4c336#",
    21: "#4c336#",
    22: "#2cc34#",
}

# ---------------------------------------------------------------- limbs
# Arm paths, neutral coordinates (dy is added at draw time), fill width 1.
ARMS: dict[str, list[list[tuple[int, int]]]] = {
    "crouch": [[(4, 15), (2, 19), (2, 22)], [(15, 15), (17, 19), (16, 22)]],
    "launch": [[(4, 15), (2, 11), (3, 7)], [(15, 15), (17, 11), (16, 7)]],
    "rise": [[(4, 15), (2, 10), (2, 6)], [(15, 15), (17, 10), (17, 6)]],
    "apex": [[(4, 15), (2, 10), (2, 5)], [(15, 15), (17, 10), (17, 5)]],
    "fall": [[(4, 15), (2, 12), (2, 8)], [(15, 15), (17, 12), (17, 8)]],
    "land": [[(4, 15), (2, 19), (2, 22)], [(15, 15), (17, 19), (16, 22)]],
}
E_ARM: dict[str, list[tuple[int, int]]] = {
    "crouch": [(11, 15), (10, 18), (10, 21)],
    "launch": [(11, 15), (14, 13), (16, 10)],
    "rise": [(11, 15), (14, 12), (16, 8)],
    "apex": [(11, 15), (14, 11), (16, 7)],
    "fall": [(11, 15), (14, 12), (16, 9)],
    "land": [(11, 15), (10, 18), (10, 21)],
}

# Leg paths, fill width 2. Foot bottom = last_y + dy + 2 (fill 2 rows + outline 1).
LEGS_SN = {
    "crouch": [[(7, 22), (5, 25), (6, 27)], [(11, 22), (13, 25), (12, 27)]],
    "launch": [[(7, 22), (7, 25), (7, 29)], [(11, 22), (11, 25), (11, 29)]],
    "rise": [[(7, 22), (5, 24), (5, 27)], [(11, 22), (13, 24), (13, 27)]],
    "apex": [[(7, 22), (4, 23), (4, 24), (6, 25)], [(11, 22), (14, 23), (14, 24), (12, 25)]],
    "fall": [[(7, 22), (6, 25), (5, 28)], [(11, 22), (12, 25), (13, 28)]],
    "land": [[(7, 22), (5, 25), (6, 27)], [(11, 22), (13, 25), (12, 27)]],
}
LEGS_SE = {
    "crouch": [[(7, 22), (5, 25), (6, 27)], [(12, 22), (14, 25), (13, 27)]],
    "launch": [[(7, 22), (7, 25), (7, 29)], [(12, 22), (12, 25), (12, 29)]],
    "rise": [[(7, 22), (5, 24), (5, 27)], [(12, 22), (14, 24), (14, 27)]],
    "apex": [[(7, 22), (4, 23), (4, 24), (6, 25)], [(12, 22), (15, 23), (15, 24), (13, 25)]],
    "fall": [[(7, 22), (6, 25), (5, 28)], [(12, 22), (13, 25), (14, 28)]],
    "land": [[(7, 22), (5, 25), (6, 27)], [(12, 22), (14, 25), (13, 27)]],
}
LEGS_NE = {
    "crouch": [[(6, 22), (4, 25), (5, 27)], [(11, 22), (13, 25), (12, 27)]],
    "launch": [[(6, 22), (6, 25), (6, 29)], [(11, 22), (11, 25), (11, 29)]],
    "rise": [[(6, 22), (4, 24), (4, 27)], [(11, 22), (13, 24), (13, 27)]],
    "apex": [[(6, 22), (3, 23), (3, 24), (5, 25)], [(11, 22), (14, 23), (14, 24), (12, 25)]],
    "fall": [[(6, 22), (5, 25), (4, 28)], [(11, 22), (12, 25), (13, 28)]],
    "land": [[(6, 22), (4, 25), (5, 27)], [(11, 22), (13, 25), (12, 27)]],
}
LEGS_E = {
    "crouch": [[(8, 22), (6, 25), (6, 27), (7, 27)], [(11, 22), (13, 25), (12, 27), (13, 27)]],
    "launch": [[(8, 22), (8, 25), (7, 29), (8, 29)], [(11, 22), (11, 25), (11, 29), (12, 29)]],
    "rise": [[(8, 22), (7, 24), (6, 26)], [(11, 22), (13, 23), (12, 25)]],
    "apex": [[(8, 22), (7, 23), (7, 25)], [(11, 22), (13, 22), (12, 24)]],
    "fall": [[(8, 22), (8, 25), (7, 28)], [(11, 22), (12, 25), (13, 28)]],
    "land": [[(8, 22), (6, 25), (6, 27), (7, 27)], [(11, 22), (13, 25), (12, 27), (13, 27)]],
}

# Limb palette: legs light/base-low, arms base/mid.
LEG_FILL, LEG_SHADE = "6", "4"
ARM_FILL, ARM_SHADE = "5", "3"


def empty() -> np.ndarray:
    return np.zeros((CELL_H, CELL_W, 4), dtype=np.uint8)


def put(dst: np.ndarray, x: int, y: int, ch: str) -> None:
    if 0 <= x < CELL_W and 0 <= y < CELL_H:
        dst[y, x, :3] = C[ch]
        dst[y, x, 3] = 255


def stamp_rows(dst: np.ndarray, src: np.ndarray, y0: int, y1: int, dy: int = 0) -> None:
    """Copy opaque pixels of src rows [y0, y1) shifted down by dy."""
    for y in range(y0, y1):
        ny = y + dy
        if not (0 <= ny < CELL_H):
            continue
        for x in range(CELL_W):
            px = src[y, x]
            if px[3]:
                dst[ny, x] = px


def torso(dst: np.ndarray, idle: np.ndarray, y0: int, y1: int, rows: dict[int, str], x0: int, dy: int) -> None:
    stamp_rows(dst, idle, y0, y1, dy)
    for y, row in rows.items():
        for i, ch in enumerate(row):
            if ch != ".":
                put(dst, x0 + i, y + dy, ch)


def line_mask(path: list[tuple[int, int]], width: int) -> np.ndarray:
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


def draw_limb(dst: np.ndarray, path: list[tuple[int, int]], width: int, fill: str, shade: str) -> None:
    fm = line_mask(path, width)
    om = np.zeros_like(fm)
    ys, xs = np.where(fm)
    for y, x in zip(ys, xs):
        for ddy in (-1, 0, 1):
            for ddx in (-1, 0, 1):
                ny, nx = y + ddy, x + ddx
                if 0 <= ny < CELL_H and 0 <= nx < CELL_W and not fm[ny, nx]:
                    om[ny, nx] = True
    for y, x in zip(*np.where(om)):
        dst[y, x, :3] = C["#"]
        dst[y, x, 3] = 255
    for y, x in zip(ys, xs):
        ch = shade if (y + 1 >= CELL_H or not fm[y + 1, x]) else fill
        dst[y, x, :3] = C[ch]
        dst[y, x, 3] = 255


def _limb_key(pose: str) -> str:
    return "fall" if pose in ("fall1", "fall2") else pose


def build_jump_frames(direction: str, idle_frame: Image.Image) -> list[Image.Image]:
    """Return 8 hand-posed 20x32 jump frames for a canonical direction S/SE/E/NE/N."""
    if direction not in ("S", "SE", "E", "NE", "N"):
        raise ValueError(f"direction must be S, SE, E, NE or N (got {direction!r})")
    idle = np.asarray(idle_frame.convert("RGBA"))
    if idle.shape[:2] != (CELL_H, CELL_W):
        raise ValueError(f"idle frame must be {CELL_W}x{CELL_H}")

    frames: list[Image.Image] = []
    for pose, dy, _grounded in POSES:
        if pose == "recover":
            frames.append(Image.fromarray(idle.copy(), "RGBA"))
            continue
        key = _limb_key(pose)
        a = empty()

        # legs first (behind the torso)
        if direction in ("S", "N"):
            legs = LEGS_SN[key]
        elif direction == "SE":
            legs = LEGS_SE[key]
        elif direction == "NE":
            legs = LEGS_NE[key]
        else:
            legs = LEGS_E[key]
        for path in legs:
            draw_limb(a, [(x, y + dy) for x, y in path], width=2, fill=LEG_FILL, shade=LEG_SHADE)

        # arms (front/back/profile rigs): S/SE/NE/N arms sit behind the torso; the single
        # E-profile near arm is drawn in front after the body so it reads as attached.
        if direction != "E":
            for path in ARMS[key]:
                draw_limb(a, [(x, y + dy) for x, y in path], width=1, fill=ARM_FILL, shade=ARM_SHADE)

        # body (idle head/shoulders + clean torso core) on top hides limb roots
        if direction == "S":
            torso(a, idle, 2, 16, TORSO_BN, 5, dy)
        elif direction == "SE":
            torso(a, idle, 3, 16, TORSO_SE, 5, dy)
        elif direction == "E":
            torso(a, idle, 3, 15, TORSO_E, 7, dy)
        elif direction == "NE":
            torso(a, idle, 2, 16, TORSO_NE, 5, dy)
        else:  # N
            torso(a, idle, 2, 16, TORSO_N, 5, dy)
        if direction == "E":
            draw_limb(a, [(x, y + dy) for x, y in E_ARM[key]], width=1, fill=ARM_FILL, shade=ARM_SHADE)

        frames.append(Image.fromarray(a, "RGBA"))
    return frames


CANONICAL_JUMPS = ["S", "SE", "E", "NE", "N"]
MIRROR_JUMP = {"NW": "NE", "W": "E", "SW": "SE"}


def build_all_jump_frames(idle_frames: dict[str, list[np.ndarray]]) -> dict[str, list[np.ndarray]]:
    """Build jump frames for all 8 directions from idle frame 0 per direction.

    idle_frames: dir -> list of 20x32 RGBA arrays (idle frame 0 is used).
    Returns dir -> list of 8 RGBA arrays; left-facing dirs are exact mirrors.
    """
    out: dict[str, list[np.ndarray]] = {}
    for d in CANONICAL_JUMPS:
        frames = build_jump_frames(d, Image.fromarray(idle_frames[d][0], "RGBA"))
        out[d] = [np.asarray(f) for f in frames]
    for dst, src in MIRROR_JUMP.items():
        out[dst] = [np.ascontiguousarray(np.fliplr(f)) for f in out[src]]
    return out


if __name__ == "__main__":
    # Review helper: write generated jump strips for all 8 directions.
    out_dir = STRIPS_DIR
    out_dir.mkdir(parents=True, exist_ok=True)
    for d in ["S", "SE", "E", "NE", "N", "NW", "W", "SW"]:
        idle_path = out_dir / f"hero_idle_{d}_native.png"
        im = Image.open(idle_path).convert("RGBA")
        idle0 = np.asarray(im)[:, :CELL_W]
        if d in ("NW", "W", "SW"):
            continue
        frames = build_jump_frames(d, Image.fromarray(idle0, "RGBA"))
        strip = Image.new("RGBA", (CELL_W * len(frames), CELL_H), (0, 0, 0, 0))
        for i, f in enumerate(frames):
            strip.alpha_composite(f, (i * CELL_W, 0))
        strip.save(out_dir / f"hero_jump_{d}_native.png")
    print("wrote canonical jump strips (mirrors are added by build_traversal_8dir.py)")
