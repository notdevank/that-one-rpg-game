#!/usr/bin/env python3
"""Build the 8-direction hero traversal spritesheet from the extracted native strips.

Input : pixel_chars/hero/strips_8dir/hero_<clip>_<dir>_native.png
        (idle/walk/run from extract_gemini8_sheet.py on the Gemini 8-dir board;
         jump authored here from the idle frames by jump_poses_8dir.py;
         float derived from the idle frames by float_poses_8dir.py)
Output: assets/hero/
        hero_traversal_sheet.png  640x256  (32 cols x 8 rows of 20x32 cells)
        hero_idle_8dir.png         80x256  (4 frames x 8 rows)
        hero_walk_8dir.png        120x256  (6 frames x 8 rows)
        hero_run_8dir.png         120x256  (6 frames x 8 rows)
        hero_jump_8dir.png        160x256  (8 phase frames x 8 rows)
        hero_float_8dir.png       160x256  (8 loop frames x 8 rows)
        hero_traversal_sheet.json, qa_report.json, preview_traversal_grid.png

Atlas layout (same order as the source board):
  rows    : S, SE, E, NE, N, NW, W, SW  (rows 5..7 are exact mirrors of 3, 2, 1)
  columns : idle 0..3, walk 4..9, run 10..15, jump 16..23, float 24..31
Idle/Walk/Run frame counts match the runtime's clips (4/6/6); Jump is 8 phase frames;
Float is an 8-frame head+shoulders loop (waterline row 15, no baked water).

Usage:
    python3 pixel_chars/hero/tools/build_traversal_8dir.py
"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from extract_gemini8_sheet import (
    CELL_H,
    CELL_W,
    CLIPS,
    DIRECTIONS,
    GROUND_ROW,
    PALETTE,
    PALETTE_HEX,
    ROOT,
    STRIPS_DIR,
)
from float_poses_8dir import (
    FLOAT_FRAME_MS,
    FLOAT_POSE_TABLE,
    FLOAT_WATERLINE_ROW,
    build_all_float_frames,
)
from jump_poses_8dir import (
    AIRBORNE_FRAMES,
    GROUNDED_FRAMES,
    POSE_TABLE as JUMP_POSE_TABLE,
    build_all_jump_frames,
)

OUT = ROOT / "assets" / "hero"
RAW_BOARD = ROOT / "pixel_chars" / "hero" / "raw" / "hero_traversal_8dir_gemini.png"

CLIP_SPECS = {
    "idle": {
        "label": "Idle",
        "frames": 4,
        "start_col": 0,
        "loop": True,
        "frame_ms": 220,
        "fps": None,
        "notes": "4-frame breathing loop. 220 ms/frame = 880 ms loop, matching the runtime IDLE_FRAME_TIME (0.22 s).",
    },
    "walk": {
        "label": "Walk",
        "frames": 6,
        "start_col": 4,
        "loop": True,
        "fps": 9,
        "frame_ms": 111.11,
        "notes": "6-frame stride. Runtime distance-syncs the cycle to WALK_CYCLE_PX = 32 px; 9 fps is the reference in-place cadence.",
    },
    "run": {
        "label": "Run",
        "frames": 6,
        "start_col": 10,
        "loop": True,
        "fps": 12,
        "frame_ms": 83.33,
        "notes": "6-frame stride. Runtime distance-syncs the cycle to RUN_CYCLE_PX = 44 px; 12 fps is the reference in-place cadence.",
    },
    "jump": {
        "label": "Jump (hand-posed phase sheet)",
        "frames": 8,
        "start_col": 16,
        "loop": False,
        "fps": None,
        "frame_ms": None,
        "notes": "Hand-posed jump: crouch, launch, rise, apex, fall1, fall2, land, recover. Grounded frames (0,1,6,7) land on row 31; airborne frames (2-5) lift/tuck above it. Frame 8 restores idle frame 0. Engine may add vertical jump_z.",
    },
    "float": {
        "label": "Float",
        "frames": 8,
        "start_col": 24,
        "loop": True,
        "fps": None,
        "frame_ms": FLOAT_FRAME_MS,
        "notes": "Floating loop: head + shoulders only (rows 0..15 kept, rows 16..31 transparent). Row 15 is the waterline; no ring/tint/splash baked in. 8 frames at 425 ms = 3.4 s loop.",
    },
}
DIR_IDS = [d[0] for d in DIRECTIONS]
MIRROR_PAIRS = {d[0]: d[4] for d in DIRECTIONS if d[4] is not None}
TOTAL_COLS = sum(spec["frames"] for spec in CLIP_SPECS.values())
TOTAL_ROWS = len(DIRECTIONS)
MASTER_SIZE = (CELL_W * TOTAL_COLS, CELL_H * TOTAL_ROWS)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def font(name: str, size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = {
        "regular": [
            Path.home() / ".local/share/fonts/onest/Onest-Regular.ttf",
            Path("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        ],
        "bold": [
            Path.home() / ".local/share/fonts/onest/Onest-Bold.ttf",
            Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
        ],
    }
    for p in candidates[name]:
        if p.exists():
            try:
                return ImageFont.truetype(str(p), size)
            except OSError:
                pass
    return ImageFont.load_default()


def _components(mask: np.ndarray) -> list[list[tuple[int, int]]]:
    seen = np.zeros_like(mask)
    h, w = mask.shape
    out: list[list[tuple[int, int]]] = []
    for y in range(h):
        for x in range(w):
            if mask[y, x] and not seen[y, x]:
                comp: list[tuple[int, int]] = []
                stack = [(y, x)]
                seen[y, x] = True
                while stack:
                    yy, xx = stack.pop()
                    comp.append((yy, xx))
                    for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        ny, nx = yy + dy, xx + dx
                        if 0 <= ny < h and 0 <= nx < w and mask[ny, nx] and not seen[ny, nx]:
                            seen[ny, nx] = True
                            stack.append((ny, nx))
                out.append(comp)
    return out


def _transparent_holes(alpha: np.ndarray) -> list[int]:
    """Sizes of transparent regions not reachable from the cell border (4-connected)."""
    h, w = alpha.shape
    transparent = alpha == 0
    outside = np.zeros_like(transparent)
    stack: list[tuple[int, int]] = []
    for x in range(w):
        for y in (0, h - 1):
            if transparent[y, x] and not outside[y, x]:
                outside[y, x] = True
                stack.append((y, x))
    for y in range(h):
        for x in (0, w - 1):
            if transparent[y, x] and not outside[y, x]:
                outside[y, x] = True
                stack.append((y, x))
    while stack:
        y, x = stack.pop()
        for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            ny, nx = y + dy, x + dx
            if 0 <= ny < h and 0 <= nx < w and transparent[ny, nx] and not outside[ny, nx]:
                outside[ny, nx] = True
                stack.append((ny, nx))
    return sorted((len(c) for c in _components(transparent & ~outside)), reverse=True)


def load_frames() -> dict[str, dict[str, list[np.ndarray]]]:
    data: dict[str, dict[str, list[np.ndarray]]] = {}
    for d in DIR_IDS:
        data[d] = {}
        for clip, _count in CLIPS:
            path = STRIPS_DIR / f"hero_{clip}_{d}_native.png"
            im = Image.open(path).convert("RGBA")
            expected_w = CELL_W * CLIP_SPECS[clip]["frames"]
            if im.size != (expected_w, CELL_H):
                raise ValueError(f"{path}: expected {expected_w}x{CELL_H}, got {im.size}")
            arr = np.asarray(im)
            data[d][clip] = [arr[:, i * CELL_W:(i + 1) * CELL_W].copy() for i in range(CLIP_SPECS[clip]["frames"])]
    return data


def pack_clip_sheet(data: dict[str, dict[str, list[np.ndarray]]], clip: str) -> Image.Image:
    frames = CLIP_SPECS[clip]["frames"]
    sheet = Image.new("RGBA", (CELL_W * frames, CELL_H * TOTAL_ROWS), (0, 0, 0, 0))
    for ri, d in enumerate(DIR_IDS):
        for fi, cell in enumerate(data[d][clip]):
            sheet.alpha_composite(Image.fromarray(cell, "RGBA"), (fi * CELL_W, ri * CELL_H))
    return sheet


def build_preview(data: dict[str, dict[str, list[np.ndarray]]], times: dict[str, object], out_path: Path) -> None:
    SCALE = 2
    M = 20
    LEFT_W = 158
    TOP = 142
    GROUP_GAP = 12
    ROW_GAP = 6
    cell_w, cell_h = CELL_W * SCALE, CELL_H * SCALE
    group_w = {clip: spec["frames"] * cell_w for clip, spec in CLIP_SPECS.items()}
    content_w = sum(group_w.values()) + GROUP_GAP * (len(CLIP_SPECS) - 1)
    width = M + LEFT_W + content_w + M
    height = TOP + len(DIRECTIONS) * cell_h + ROW_GAP * (len(DIRECTIONS) - 1) + M
    board = Image.new("RGBA", (width, height), (22, 30, 27, 255))
    draw = ImageDraw.Draw(board)
    f_title = font("bold", 26)
    f_sub = font("regular", 12)
    f_group = font("bold", 18)
    f_group_sub = font("regular", 11)
    f_col = font("regular", 9)
    f_row = font("bold", 19)
    f_row_sub = font("regular", 10)

    draw.text((M, M), "HERO — 8-DIRECTION TRAVERSAL SPRITESHEET", font=f_title, fill=(245, 240, 226, 255))
    draw.text(
        (M, M + 36),
        "Native 20×32 cells · idle 4 / walk 6 / run 6 / jump 8 / float 8 · S, SE, E, NE, N authored · NW ← NE, W ← E, SW ← SE · 10-colour palette",
        font=f_sub,
        fill=(170, 188, 173, 255),
    )

    # Column group headers
    gx = M + LEFT_W
    col_x0: dict[str, int] = {}
    for clip, spec in CLIP_SPECS.items():
        col_x0[clip] = gx
        if clip == "jump":
            title = "JUMP · 8 phase frames"
            sub = "crouch → launch → rise → apex → fall → land · no loop"
        elif clip == "float":
            title = "FLOAT · 8 frames"
            sub = "425 ms/frame · head + shoulders · waterline row 15"
        else:
            title = f"{spec['label'].upper()} · {spec['frames']} frames"
            sub = f"{spec['frame_ms']:.0f} ms/frame" if spec["fps"] is None else f"{spec['fps']} fps · {spec['frame_ms']:.1f} ms/frame"
        draw.text((gx + 2, TOP - 62), title, font=f_group, fill=(245, 240, 226, 255))
        draw.text((gx + 2, TOP - 38), sub, font=f_group_sub, fill=(150, 177, 158, 255))
        for fi in range(spec["frames"]):
            draw.text((gx + fi * cell_w + 3, TOP - 18), str(fi + 1), font=f_col, fill=(150, 177, 158, 255))
        gx += group_w[clip] + GROUP_GAP

    # Rows
    for ri, (d, game_name, game_idx, view, mirror_of) in enumerate(DIRECTIONS):
        y = TOP + ri * (cell_h + ROW_GAP)
        draw.text((M, y + cell_h // 2 - 24), d, font=f_row, fill=(245, 240, 226, 255))
        draw.text((M, y + cell_h // 2), view, font=f_row_sub, fill=(160, 180, 165, 255))
        tag = f"mirror of {mirror_of}" if mirror_of else f"game Dir8: {game_name} ({game_idx})"
        draw.text((M, y + cell_h // 2 + 16), tag, font=f_row_sub, fill=(120, 146, 130, 255))

        for clip, spec in CLIP_SPECS.items():
            frames = data[d][clip]
            x0 = col_x0[clip]
            for fi, cell in enumerate(frames):
                cx = x0 + fi * cell_w
                panel = Image.new("RGBA", (cell_w, cell_h), (40, 57, 49, 255) if (ri + fi) % 2 == 0 else (36, 52, 45, 255))
                pdraw = ImageDraw.Draw(panel)
                if clip != "float":
                    pdraw.rectangle((0, cell_h - SCALE, cell_w - 1, cell_h - 1), fill=(52, 73, 60, 255))
                else:
                    # Preview-only waterline guide at row 15's lower edge (not baked in the sheet).
                    pdraw.line((0, (FLOAT_WATERLINE_ROW + 1) * SCALE, cell_w - 1, (FLOAT_WATERLINE_ROW + 1) * SCALE), fill=(74, 118, 132, 255))
                pdraw.rectangle((0, 0, cell_w - 1, cell_h - 1), outline=(64, 86, 74, 255))
                panel.alpha_composite(Image.fromarray(cell, "RGBA").resize((cell_w, cell_h), Image.NEAREST))
                board.alpha_composite(panel, (cx, y))

    board.convert("RGB").save(out_path)


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    data = load_frames()

    # ---------- author Jump / float from the extracted idle frames ----------
    idle_arrays = {d: data[d]["idle"] for d in DIR_IDS}
    jump_frames = build_all_jump_frames(idle_arrays)
    float_frames = build_all_float_frames(idle_arrays)
    for d in DIR_IDS:
        data[d]["jump"] = jump_frames[d]
        data[d]["float"] = float_frames[d]
        # keep strips_8dir complete and reproducible
        for clip in ("jump", "float"):
            frames = data[d][clip]
            strip = Image.new("RGBA", (CELL_W * len(frames), CELL_H), (0, 0, 0, 0))
            for i, cell in enumerate(frames):
                strip.alpha_composite(Image.fromarray(cell, "RGBA"), (i * CELL_W, 0))
            strip.save(STRIPS_DIR / f"hero_{clip}_{d}_native.png")

    # ---------- pack sheets ----------
    clip_sheets: dict[str, Image.Image] = {}
    clip_sizes: dict[str, list[int]] = {}
    for clip, spec in CLIP_SPECS.items():
        sheet = pack_clip_sheet(data, clip)
        clip_sheets[clip] = sheet
        clip_sizes[clip] = [sheet.width, sheet.height]
        sheet.save(OUT / f"hero_{clip}_8dir.png")

    master = Image.new("RGBA", MASTER_SIZE, (0, 0, 0, 0))
    for clip, spec in CLIP_SPECS.items():
        master.alpha_composite(clip_sheets[clip], (CELL_W * spec["start_col"], 0))
    master.save(OUT / "hero_traversal_sheet.png")

    # ---------- QA ----------
    checks: dict[str, bool] = {}
    palette_used: set[tuple[int, int, int]] = set()
    palette_set = set(PALETTE)
    bounds: dict[str, dict[str, dict]] = {}
    duplicates: dict[str, dict[str, list[list[int]]]] = {}
    adjacent_diffs: dict[str, dict[str, list[int]]] = {}
    hole_report: list[dict] = []
    isolated_opaque = 0
    total_frames = 0

    for d in DIR_IDS:
        bounds[d] = {}
        duplicates[d] = {}
        adjacent_diffs[d] = {}
        for clip, spec in CLIP_SPECS.items():
            fr = data[d][clip]
            if len(fr) != spec["frames"]:
                raise RuntimeError(f"{d} {clip}: {len(fr)} frames != {spec['frames']}")
            total_frames += len(fr)
            for fi, cell in enumerate(fr):
                a = cell
                if a.shape != (CELL_H, CELL_W, 4):
                    raise RuntimeError("bad cell shape")
                if set(int(v) for v in np.unique(a[..., 3])) - {0, 255}:
                    raise RuntimeError(f"{d} {clip}: non-binary alpha")
                rgb = {tuple(int(v) for v in px) for px in a[a[..., 3] > 0][:, :3]}
                palette_used |= rgb
                if not rgb <= palette_set:
                    raise RuntimeError(f"{d} {clip}: colours outside palette: {rgb - palette_set}")
                holes = _transparent_holes(a[..., 3])
                if holes:
                    hole_report.append({"dir": d, "clip": clip, "frame": fi + 1, "sizes": holes})
                for comp in _components(a[..., 3] > 0):
                    if len(comp) < 3:
                        isolated_opaque += 1

            tops = [int(np.where(cell[..., 3] > 0)[0].min()) for cell in fr]
            bots = [int(np.where(cell[..., 3] > 0)[0].max()) for cell in fr]
            bounds[d][clip] = {
                "top_min": min(tops), "top_max": max(tops),
                "bottom_min": min(bots), "bottom_max": max(bots),
                "opaque_pixels": [int((cell[..., 3] > 0).sum()) for cell in fr],
            }
            diffs = []
            eq = []
            for i in range(len(fr)):
                j = (i + 1) % len(fr)
                neq = int((fr[i] != fr[j]).any(axis=2).sum())
                diffs.append(neq)
                if neq == 0:
                    eq.append([i + 1, j + 1])
            adjacent_diffs[d][clip] = diffs
            duplicates[d][clip] = eq

    checks["sheet_sizes_expected"] = (
        master.size == MASTER_SIZE
        and all(clip_sheets[c].size == (CELL_W * s["frames"], CELL_H * TOTAL_ROWS) for c, s in CLIP_SPECS.items())
    )
    checks["expected_256_frames"] = total_frames == 256
    checks["all_pixels_in_10_colour_palette"] = palette_used <= palette_set
    checks["binary_alpha_only"] = True
    checks["all_cells_non_empty"] = all(b["opaque_pixels"] and min(b["opaque_pixels"]) > 0 for d in DIR_IDS for b in bounds[d].values())
    checks["no_pixels_on_left_right_top_borders"] = all(
        int(cell[:, 0, 3].sum() + cell[:, -1, 3].sum() + cell[0, :, 3].sum()) == 0
        for d in DIR_IDS for clip in CLIP_SPECS for cell in data[d][clip]
    )
    checks["mirror_directions_exact"] = all(
        all(np.array_equal(np.asarray(data[dst][clip][i]), np.fliplr(data[src][clip][i]))
            for clip, spec in CLIP_SPECS.items() for i in range(spec["frames"]))
        for dst, src in MIRROR_PAIRS.items()
    )
    checks["idle_all_frames_touch_row_31"] = all(
        bounds[d]["idle"]["bottom_min"] == GROUND_ROW and bounds[d]["idle"]["bottom_max"] == GROUND_ROW
        for d in DIR_IDS
    )
    checks["walk_run_touch_row_31"] = all(
        bounds[d][clip]["bottom_max"] == GROUND_ROW for d in DIR_IDS for clip in ("walk", "run")
    )
    checks["jump_grounded_frames_reach_row_31"] = all(
        int(np.where(data[d]["jump"][i][..., 3] > 0)[0].max()) == GROUND_ROW
        for d in DIR_IDS for i in GROUNDED_FRAMES
    )
    checks["jump_airborne_frames_lifted_above_ground"] = all(
        int(np.where(data[d]["jump"][i][..., 3] > 0)[0].max()) < GROUND_ROW
        for d in DIR_IDS for i in AIRBORNE_FRAMES
    )
    checks["jump_recover_frame_is_aligned_idle"] = all(
        np.array_equal(data[d]["jump"][7], data[d]["idle"][0]) for d in DIR_IDS
    )
    checks["float_only_rows_0_15_visible"] = all(
        int(data[d]["float"][i][16:, :, 3].sum()) == 0
        and int(np.where(data[d]["float"][i][..., 3] > 0)[0].max()) == FLOAT_WATERLINE_ROW
        for d in DIR_IDS for i in range(CLIP_SPECS["float"]["frames"])
    )
    base_clip_ids = {c for c, _n in CLIPS}
    checks["extracted_clips_no_transparent_holes_under_3px"] = all(
        size >= 3 for hole in hole_report if hole["clip"] in base_clip_ids for size in hole["sizes"]
    )
    checks["no_isolated_opaque_islands"] = isolated_opaque == 0
    checks["master_slices_equal_strips"] = all(
        np.array_equal(
            np.asarray(master)[ri * CELL_H:(ri + 1) * CELL_H,
                              CLIP_SPECS[clip]["start_col"] * CELL_W:(CLIP_SPECS[clip]["start_col"] + CLIP_SPECS[clip]["frames"]) * CELL_W],
            np.concatenate(data[d][clip], axis=1),
        )
        for ri, d in enumerate(DIR_IDS) for clip in CLIP_SPECS
    )
    if not all(checks.values()):
        failed = [k for k, v in checks.items() if not v]
        raise RuntimeError(f"QA checks failed: {failed}")

    # ---------- metadata ----------
    directions_meta = [
        {
            "id": d,
            "row": ri,
            "game_dir8": game_name,
            "game_index": game_idx,
            "view": view,
            "source_row": ri if mirror_of is None else DIRECTIONS.index(next(x for x in DIRECTIONS if x[0] == mirror_of)),
            "mirror_of": mirror_of,
            "mirror_x": mirror_of is not None,
            "y": ri * CELL_H,
            "x": 0,
            "width": CELL_W * TOTAL_COLS,
            "height": CELL_H,
        }
        for ri, (d, game_name, game_idx, view, mirror_of) in enumerate(DIRECTIONS)
    ]
    columns_meta = [
        {"clip": clip, "start_col": spec["start_col"], "frames": spec["frames"],
         "x": spec["start_col"] * CELL_W, "width": spec["frames"] * CELL_W}
        for clip, spec in CLIP_SPECS.items()
    ]
    meta = {
        "schema": "dsh.hero.traversal8.atlas.v2",
        "generated_by": "pixel_chars/hero/tools/build_traversal_8dir.py",
        "created": "2026-12-30",
        "image": "hero_traversal_sheet.png",
        "image_size": list(MASTER_SIZE),
        "cell": [CELL_W, CELL_H],
        "frame_layout": {
            "rows": DIR_IDS,
            "columns": columns_meta,
            "note": "Row = direction (top to bottom). Idle columns 0..3, walk 4..9, run 10..15, jump 16..23, float 24..31. Each clip has its own sheet too.",
        },
        "directions": directions_meta,
        "clip_sheets": {
            clip: {"file": f"hero_{clip}_8dir.png", "size": clip_sizes[clip], "frames": spec["frames"]}
            for clip, spec in CLIP_SPECS.items()
        },
        "anchors": {
            "full_body": {
                "x": CELL_W // 2,
                "ground_row": GROUND_ROW,
                "applies_to": ["idle", "walk", "run", "jump"],
                "note": "Pixel (10, 31) is the foot anchor. Idle frames touch row 31 in every direction; walk/run contact frames touch row 31 and lifted frames may sit 1-2 px above it; jump grounded frames (0,1,6,7) reach row 31 and airborne frames (2-5) stay above it. Content never touches left/right/top cell borders.",
            },
            "float": {
                "x": CELL_W // 2,
                "waterline_row": FLOAT_WATERLINE_ROW,
                "visible_rows": [0, FLOAT_WATERLINE_ROW],
                "applies_to": ["float"],
                "note": "Head + shoulders only; rows 16..31 are fully transparent. Place row 15 on the water surface. No ring, tint or splash is baked in.",
            },
        },
        "clips": {
            clip: (
                {
                    "label": spec["label"],
                    "frames": spec["frames"],
                    "frame_count": spec["frames"],
                    "loop": spec["loop"],
                    "fps": spec["fps"],
                    "frame_ms": spec["frame_ms"],
                    "loop_ms": spec["frame_ms"] * spec["frames"] if spec["frame_ms"] is not None else None,
                    "columns": [spec["start_col"], spec["start_col"] + spec["frames"] - 1],
                    "sheet": f"hero_{clip}_8dir.png",
                    "notes": spec["notes"],
                }
                | (
                    {
                        "phases": [
                            {"name": "takeoff", "frames": [0, 1]},
                            {"name": "rise", "frames": [2]},
                            {"name": "apex", "frames": [3]},
                            {"name": "fall", "frames": [4, 5]},
                            {"name": "land", "frames": [6, 7]},
                        ],
                        "grounded_frames": GROUNDED_FRAMES,
                        "airborne_frames": AIRBORNE_FRAMES,
                        "per_frame": JUMP_POSE_TABLE,
                    }
                    if clip == "jump"
                    else {}
                )
                | (
                    {
                        "waterline_row": FLOAT_WATERLINE_ROW,
                        "visible_rows": [0, FLOAT_WATERLINE_ROW],
                        "per_frame": FLOAT_POSE_TABLE,
                    }
                    if clip == "float"
                    else {}
                )
            )
            for clip, spec in CLIP_SPECS.items()
        },
        "palette": {
            "count": len(PALETTE),
            "colors": PALETTE_HEX,
            "names": ["outline", "deep", "shade_dark", "cloth_shade", "skin_shadow", "mid", "base_low", "base", "light", "highlight"],
            "note": "Outline #2B1918 is reserved for the 1px silhouette ring; interior pixels snap to the other nine warm tones.",
        },
        "render": {
            "filtering": "nearest",
            "mipmaps": False,
            "color_space": "sRGB",
            "alpha": "binary 0/255, straight (not premultiplied)",
            "resampling": "none at runtime: authored at native 20x32; scale only with integer nearest-neighbour",
        },
        "provenance": {
            "source_kind": "Gemini-generated 8-direction base-mannequin presentation board (user-supplied 2026-12-30), deterministically extracted; jump and float authored/derived from the extracted idle frames",
            "source_file": "pixel_chars/hero/raw/hero_traversal_8dir_gemini.png",
            "source_size": [1728, 2304],
            "source_webp": "pixel_chars/hero/raw/hero_traversal_8dir_gemini.webp",
            "extract_tool": "pixel_chars/hero/tools/extract_gemini8_sheet.py",
            "build_tool": "pixel_chars/hero/tools/build_traversal_8dir.py",
            "jump_tool": "pixel_chars/hero/tools/jump_poses_8dir.py",
            "float_tool": "pixel_chars/hero/tools/float_poses_8dir.py",
            "extracted_clips": ["idle", "walk", "run"],
            "generated_clips": {
                "jump": "8 hand-posed phase frames (crouch, launch, rise, apex, fall1, fall2, land, recover) from the idle head/torso plus custom arms/legs",
                "float": "8-frame head+shoulders loop derived from the 4 idle frames with a 1 px upper-body bob",
            },
            "authored_pixels": ["S", "SE", "E", "NE", "N"],
            "mirrored_pixels": MIRROR_PAIRS,
            "extraction": "Fixed-window LANCZOS resample to 20x32; binary warm-key alpha; 0.55 px Gaussian smoothing; nearest-colour snap to a 10-colour palette; 1 px outline ring; 1-2 px hole fill.",
            "board_rows_not_used": "The board's own NW/W/SW rows were not used (mirrored rows are exact and clean; this also removes the sparkle watermark in the board's bottom-right SW frame).",
            "contains_ai_generated_pixels": True,
            "coverage_note": "Full 8-direction traversal drop: idle 4, walk 6, run 6, jump 8, float 8. The source board only supplied idle/walk/run; jump and float were built on top of the extracted idle frames. The earlier 4-direction set remains archived under pixel_chars/hero/legacy_4dir/.",
        },
        "qa": {
            "checks": checks,
            "bounds": bounds,
            "exact_duplicate_adjacent_frames_1based": duplicates,
            "adjacent_frame_diffs": adjacent_diffs,
            "enclosed_transparent_holes": hole_report,
            "isolated_opaque_islands": isolated_opaque,
            "palette_used_count": len(palette_used),
            "frames": total_frames,
            "jump_pose": {
                "grounded_frames": GROUNDED_FRAMES,
                "airborne_frames": AIRBORNE_FRAMES,
                "pose_table": JUMP_POSE_TABLE,
            },
            "float_pose": {
                "waterline_row": FLOAT_WATERLINE_ROW,
                "pose_table": FLOAT_POSE_TABLE,
            },
        },
    }
    (OUT / "hero_traversal_sheet.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")

    files = {
        "hero_traversal_sheet.png": sha256(OUT / "hero_traversal_sheet.png"),
        **{f"hero_{c}_8dir.png": sha256(OUT / f"hero_{c}_8dir.png") for c in CLIP_SPECS},
    }
    qa = {
        "schema": "dsh.hero.traversal8.qa.v2",
        "result": "pass",
        "checks": checks,
        "sizes": {"master": list(MASTER_SIZE), "clips": clip_sizes},
        "bounds": bounds,
        "exact_duplicate_adjacent_frames_1based": duplicates,
        "adjacent_frame_diffs": adjacent_diffs,
        "enclosed_transparent_holes": hole_report,
        "isolated_opaque_islands": isolated_opaque,
        "palette": {
            "expected_count": len(PALETTE),
            "used_count": len(palette_used),
            "used": ["#%02X%02X%02X" % c for c in sorted(palette_used)],
        },
        "frames_checked": total_frames,
        "cell": [CELL_W, CELL_H],
        "ground_row": GROUND_ROW,
        "jump_pose": {
            "grounded_frames": GROUNDED_FRAMES,
            "airborne_frames": AIRBORNE_FRAMES,
            "pose_table": JUMP_POSE_TABLE,
        },
        "float_pose": {
            "waterline_row": FLOAT_WATERLINE_ROW,
            "pose_table": FLOAT_POSE_TABLE,
        },
        "files": files,
    }
    (OUT / "qa_report.json").write_text(json.dumps(qa, indent=2) + "\n", encoding="utf-8")

    build_preview(data, CLIP_SPECS, OUT / "preview_traversal_grid.png")

    print(json.dumps({
        "ok": True,
        "files": [str(OUT / "hero_traversal_sheet.png"), str(OUT / "hero_traversal_sheet.json"), str(OUT / "preview_traversal_grid.png")],
        "size": list(MASTER_SIZE),
        "checks": checks,
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
