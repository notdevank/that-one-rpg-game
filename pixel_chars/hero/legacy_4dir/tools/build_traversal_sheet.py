#!/usr/bin/env python3
"""Build the final hero traversal spritesheet from the native 20x32 strips.

Pipeline (deterministic, no resampling):
  1. Load idle / walk / run / jump / float strips (8 frames x 20x32 per direction).
  2. Align every full-body clip to ground row 31 (constant vertical shift per clip/direction).
  3. Author Jump with jump_poses.py: eight real phase poses (crouch, launch, rise,
     apex, fall x2, land, recover) built from the aligned idle head/shoulders and
     custom limb paths; grounded poses sit on row 31, airborne poses bake a modest
     lift/tuck. Frame 8 restores the aligned idle pose.
  4. Mirror East to West per cell (never mirror the whole strip: that would reverse frame order).
  5. Pack 4-direction clip sheets (160x128) and a clip-major master atlas (160x640).
  6. Write JSON metadata, a labelled 2x preview and a QA report.

Outputs: assets/hero/ + refined source strips in pixel_chars/hero/refined/.
"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Iterable

import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageOps

from jump_poses import AIRBORNE_FRAMES, GROUNDED_FRAMES, POSE_TABLE, build_jump_frames

ROOT = Path(__file__).resolve().parents[3]
SRC = ROOT / "pixel_chars" / "hero" / "strips"
REFINED = ROOT / "pixel_chars" / "hero" / "refined"
OUT = ROOT / "assets" / "hero"

CELL_W, CELL_H = 20, 32
FRAMES = 8
GROUND_ROW = 31          # full-body contact row (0-based)
FLOAT_WATERLINE = 15     # float: last visible row (rows 0..15 visible)
CLIPS = ["idle", "walk", "run", "jump", "float"]
SOURCE_DIRS = ["S", "E", "N"]
DIRS = ["S", "E", "N", "W"]
FULL_BODY = {"idle", "walk", "run", "jump"}

PALETTE: list[tuple[int, int, int]] = [
    (58, 34, 24),    # #3A2218 outline
    (118, 60, 40),   # #763C28 deep
    (165, 99, 65),   # #A56341 shade
    (190, 124, 79),  # #BE7C4F optional mid
    (220, 160, 100), # #DCA064 base
    (252, 204, 150), # #FCCC96 highlight
    (28, 38, 60),    # #1C263C eye lash / dark navy
    (33, 129, 178),  # #2181B2 iris
    (206, 238, 253), # #CEEEFD glint
]
PALETTE_SET = set(PALETTE)
PALETTE_HEX = ["#%02X%02X%02X" % c for c in PALETTE]

# Jump phase frames (0-based), posed by jump_poses.py:
# takeoff x2, rise, apex, fall x2, land x2
JUMP_PHASES = [
    {"name": "takeoff", "frames": [0, 1]},
    {"name": "rise", "frames": [2]},
    {"name": "apex", "frames": [3]},
    {"name": "fall", "frames": [4, 5]},
    {"name": "land", "frames": [6, 7]},
]


def load_frames(path: Path) -> list[Image.Image]:
    im = Image.open(path).convert("RGBA")
    expected = (CELL_W * FRAMES, CELL_H)
    if im.size != expected:
        raise ValueError(f"{path}: expected {expected}, got {im.size}")
    return [im.crop((i * CELL_W, 0, (i + 1) * CELL_W, CELL_H)) for i in range(FRAMES)]


def frames_to_strip(frames: Iterable[Image.Image]) -> Image.Image:
    frames = list(frames)
    out = Image.new("RGBA", (CELL_W * len(frames), CELL_H), (0, 0, 0, 0))
    for i, f in enumerate(frames):
        out.alpha_composite(f, (i * CELL_W, 0))
    return out


def arr(f: Image.Image) -> np.ndarray:
    return np.asarray(f.convert("RGBA"))


def opaque_count(f: Image.Image) -> int:
    return int((arr(f)[..., 3] > 0).sum())


def bottom_of(f: Image.Image) -> int:
    ys = np.where(arr(f)[..., 3] > 0)[0]
    return int(ys.max()) if len(ys) else -1


def top_of(f: Image.Image) -> int:
    ys = np.where(arr(f)[..., 3] > 0)[0]
    return int(ys.min()) if len(ys) else -1


def shift_frame(f: Image.Image, dy: int) -> Image.Image:
    if dy == 0:
        return f.copy()
    out = Image.new("RGBA", f.size, (0, 0, 0, 0))
    out.alpha_composite(f, (0, dy))
    return out


def mirror_frame(f: Image.Image) -> Image.Image:
    return ImageOps.mirror(f)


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


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> int:
    REFINED.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)

    # ---------- 1. load sources ----------
    source = {
        clip: {d: load_frames(SRC / f"hero_{clip}_{d}_native.png") for d in SOURCE_DIRS}
        for clip in CLIPS if clip != "jump"
    }

    # ---------- 2. align full-body clips to ground row 31 ----------
    aligned: dict[str, dict[str, list[Image.Image]]] = {}
    alignment: dict[str, dict[str, dict]] = {}
    for clip in ["idle", "walk", "run"]:
        aligned[clip] = {}
        alignment[clip] = {}
        for d in SOURCE_DIRS:
            frames = source[clip][d]
            before = max(bottom_of(f) for f in frames)
            dy = GROUND_ROW - before
            shifted = [shift_frame(f, dy) for f in frames]
            if sum(opaque_count(f) for f in shifted) != sum(opaque_count(f) for f in frames):
                raise RuntimeError(f"{clip} {d}: shift of {dy}px clipped pixels")
            after = max(bottom_of(f) for f in shifted)
            if after != GROUND_ROW:
                raise RuntimeError(f"{clip} {d}: ground row {after} != {GROUND_ROW}")
            aligned[clip][d] = shifted
            alignment[clip][d] = {
                "max_bottom_before": before,
                "shift_down": dy,
                "max_bottom_after": after,
                "top_after": min(top_of(f) for f in shifted),
            }

    # ---------- 3. author Jump poses from the aligned idle frames ----------
    aligned["jump"] = {}
    for d in SOURCE_DIRS:
        aligned["jump"][d] = build_jump_frames(d, aligned["idle"][d][0])

    # ---------- 4. float stays as authored; W is cell-wise mirror of E ----------
    aligned["float"] = {d: [f.copy() for f in source["float"][d]] for d in SOURCE_DIRS}

    final: dict[str, dict[str, list[Image.Image]]] = {}
    for clip in CLIPS:
        final[clip] = {d: aligned[clip][d] for d in SOURCE_DIRS}
        final[clip]["W"] = [mirror_frame(f) for f in aligned[clip]["E"]]

    # save refined strips (8 frames x 20x32 each, 160x32)
    for clip in CLIPS:
        for d in DIRS:
            frames_to_strip(final[clip][d]).save(REFINED / f"hero_{clip}_{d}_native.png")

    # ---------- 5. pack per-clip 4-dir sheets and master atlas ----------
    clip_sheets: dict[str, Image.Image] = {}
    for clip in CLIPS:
        sheet = Image.new("RGBA", (CELL_W * FRAMES, CELL_H * len(DIRS)), (0, 0, 0, 0))
        for r, d in enumerate(DIRS):
            sheet.alpha_composite(frames_to_strip(final[clip][d]), (0, r * CELL_H))
        clip_sheets[clip] = sheet
        sheet.save(OUT / f"hero_{clip}_4dir.png")

    master = Image.new("RGBA", (CELL_W * FRAMES, CELL_H * len(DIRS) * len(CLIPS)), (0, 0, 0, 0))
    for ci, clip in enumerate(CLIPS):
        master.alpha_composite(clip_sheets[clip], (0, ci * CELL_H * len(DIRS)))
    master.save(OUT / "hero_traversal_sheet.png")

    # ---------- 6. QA ----------
    checks: dict[str, bool] = {}
    palette_used: set[tuple[int, int, int]] = set()
    duplicates: dict[str, dict[str, list[list[int]]]] = {}
    adjacent_diffs: dict[str, dict[str, list[int]]] = {}
    bounds: dict[str, dict[str, dict]] = {}
    all_frames = 0

    for clip in CLIPS:
        duplicates[clip] = {}
        adjacent_diffs[clip] = {}
        bounds[clip] = {}
        for d in DIRS:
            fr = final[clip][d]
            if len(fr) != FRAMES:
                raise RuntimeError(f"{clip} {d}: {len(fr)} frames")
            all_frames += len(fr)
            for f in fr:
                a = arr(f)
                rgb = {tuple(int(v) for v in px) for px in a[a[..., 3] > 0][:, :3]}
                palette_used |= rgb
                if not rgb <= PALETTE_SET:
                    raise RuntimeError(f"{clip} {d}: colors outside palette: {rgb - PALETTE_SET}")
                alpha = set(int(v) for v in np.unique(a[..., 3]))
                if not alpha <= {0, 255}:
                    raise RuntimeError(f"{clip} {d}: non-binary alpha {alpha}")
            tops = [top_of(f) for f in fr]
            bots = [bottom_of(f) for f in fr]
            bounds[clip][d] = {
                "top_min": min(tops), "top_max": max(tops),
                "bottom_min": min(bots), "bottom_max": max(bots),
                "opaque_pixels": [opaque_count(f) for f in fr],
            }
            diffs = []
            eq = []
            for i in range(FRAMES):
                nxt = (i + 1) % FRAMES
                if arr(fr[i]).shape != arr(fr[nxt]).shape:
                    raise RuntimeError("frame shape mismatch")
                neq = int((arr(fr[i]) != arr(fr[nxt])).any(axis=2).sum())
                diffs.append(neq)
                if neq == 0:
                    eq.append([i + 1, nxt + 1])  # 1-based frame pairs
            adjacent_diffs[clip][d] = diffs
            duplicates[clip][d] = eq

    # checks
    checks["8_frames_per_clip_direction"] = all(len(final[c][d]) == FRAMES for c in CLIPS for d in DIRS)
    checks["all_pixels_in_locked_palette"] = palette_used <= PALETTE_SET
    checks["binary_alpha_only"] = True  # enforced above
    checks["ground_row_31_for_full_body_clips"] = all(
        max(bottom_of(f) for f in final[c][d]) == GROUND_ROW for c in FULL_BODY for d in DIRS
    )
    checks["jump_grounded_frames_reach_row_31"] = all(
        bottom_of(final["jump"][d][i]) == GROUND_ROW for d in DIRS for i in GROUNDED_FRAMES
    )
    checks["jump_airborne_frames_lifted_above_ground"] = all(
        bottom_of(final["jump"][d][i]) < GROUND_ROW for d in DIRS for i in AIRBORNE_FRAMES
    )
    checks["jump_recover_frame_is_aligned_idle"] = all(
        np.array_equal(arr(final["jump"][d][7]), arr(final["idle"][d][0])) for d in DIRS
    )
    checks["float_only_rows_0_15_visible"] = all(
        all(
            all(arr(f)[16:, :, 3].ravel() == 0) and bottom_of(f) == FLOAT_WATERLINE
            for f in final["float"][d]
        )
        for d in DIRS
    )
    checks["W_is_exact_cell_mirror_of_E"] = all(
        all(
            np.array_equal(arr(final[c]["W"][i]), arr(mirror_frame(final[c]["E"][i])))
            for i in range(FRAMES)
        )
        for c in CLIPS
    )
    checks["no_pixels_on_left_or_right_cell_borders"] = all(
        int(arr(f)[:, 0, 3].sum()) == 0 and int(arr(f)[:, -1, 3].sum()) == 0
        for c in CLIPS for d in DIRS for f in final[c][d]
    )
    checks["no_pixels_on_top_cell_border"] = all(
        int(arr(f)[0, :, 3].sum()) == 0 for c in CLIPS for d in DIRS for f in final[c][d]
    )
    checks["all_cells_non_empty"] = all(
        min(bounds[c][d]["opaque_pixels"]) > 0 for c in CLIPS for d in DIRS
    )
    if not all(checks.values()):
        failed = [k for k, v in checks.items() if not v]
        raise RuntimeError(f"QA checks failed: {failed}")

    # ---------- metadata ----------
    rows_meta = []
    row_index: dict[str, dict[str, int]] = {}
    row = 0
    for clip in CLIPS:
        row_index[clip] = {}
        for d in DIRS:
            row_index[clip][d] = row
            rows_meta.append({
                "row": row,
                "clip": clip,
                "dir": d,
                "sheet_row": DIRS.index(d),
                "source_dir": "E" if d == "W" else d,
                "mirror_x": d == "W",
                "y": row * CELL_H,
                "x": 0,
                "width": CELL_W * FRAMES,
                "height": CELL_H,
            })
            row += 1

    meta = {
        "schema": "dsh.hero.traversal.atlas.v1",
        "generated_by": "pixel_chars/hero/tools/build_traversal_sheet.py",
        "created": "2026-12-28",
        "image": "hero_traversal_sheet.png",
        "image_size": [CELL_W * FRAMES, CELL_H * len(DIRS) * len(CLIPS)],
        "cell": [CELL_W, CELL_H],
        "frames_per_row": FRAMES,
        "frame_order": "columns 0..7 are playback frames (left to right)",
        "row_order": "clip-major: idle, walk, run, jump, float; within each clip: S, E, N, W",
        "directions": [
            {"id": "S", "index": 0, "view": "south / front"},
            {"id": "E", "index": 1, "view": "east / right profile"},
            {"id": "N", "index": 2, "view": "north / back"},
            {"id": "W", "index": 3, "view": "west / left profile", "mirror_of": "E", "flip_x": True},
        ],
        "row_index": row_index,
        "rows": rows_meta,
        "anchors": {
            "full_body": {
                "x": CELL_W // 2,
                "ground_row": GROUND_ROW,
                "bottom_margin_rows": CELL_H - 1 - GROUND_ROW,
                "applies_to": ["idle", "walk", "run", "jump"],
                "note": "Pixel row 31 is the contact row (0-based from cell top); X=10 is the cell centre. Content never crosses the left/right/top cell borders.",
            },
            "float": {
                "x": CELL_W // 2,
                "waterline_row": FLOAT_WATERLINE,
                "visible_rows": [0, FLOAT_WATERLINE],
                "note": "Head + shoulders only; rows 16..31 are fully transparent. Place row 15 on the water surface.",
            },
        },
        "clips": {
            "idle": {
                "label": "Idle",
                "row_start": row_index["idle"]["S"],
                "loop": True,
                "frame_count": FRAMES,
                "frame_ms": 425,
                "loop_ms": 425 * FRAMES,
                "anchor": "full_body",
                "sheet": "hero_idle_4dir.png",
                "notes": "Calm standing breath: 1px upper-block lift over 8 frames; base frames are held (duplicate frames are intentional).",
            },
            "walk": {
                "label": "Walk",
                "row_start": row_index["walk"]["S"],
                "loop": True,
                "frame_count": FRAMES,
                "fps": 9,
                "frame_ms": 111.11,
                "anchor": "full_body",
                "sheet": "hero_walk_4dir.png",
                "notes": "8-frame walk; W is the mirror of E. Play at 9 FPS (skill recommendation).",
            },
            "run": {
                "label": "Run",
                "row_start": row_index["run"]["S"],
                "loop": True,
                "frame_count": FRAMES,
                "fps": 12,
                "frame_ms": 83.33,
                "anchor": "full_body",
                "sheet": "hero_run_4dir.png",
                "per_direction": {
                    "N": {
                        "frame_count": 6,
                        "play_order": [0, 1, 2, 4, 5, 6],
                        "notes": "Stored frames 4 and 8 repeat the passing pose; skip them when playing to avoid a held frame during the run. 6 frames at 12 FPS.",
                    },
                },
                "notes": "8-frame run at 12 FPS; W mirrors E.",
            },
            "jump": {
                "label": "Jump (phase sheet)",
                "row_start": row_index["jump"]["S"],
                "loop": False,
                "frame_count": FRAMES,
                "anchor": "full_body",
                "phases": JUMP_PHASES,
                "grounded_frames": GROUNDED_FRAMES,
                "airborne_frames": AIRBORNE_FRAMES,
                "per_frame": POSE_TABLE,
                "sheet": "hero_jump_4dir.png",
                "notes": "Hand-posed jump: crouch, launch, rise, apex, fall1, fall2, land, recover. Grounded frames (0,1,6,7) land on row 31; airborne frames (2-5) bake a modest lift/tuck so the jump reads in place, and the engine may still add vertical jump_z. Frame 8 restores the aligned idle pose.",
            },
            "float": {
                "label": "Float",
                "row_start": row_index["float"]["S"],
                "loop": True,
                "frame_count": FRAMES,
                "frame_ms": 425,
                "loop_ms": 425 * FRAMES,
                "anchor": "float",
                "waterline_row": FLOAT_WATERLINE,
                "sheet": "hero_float_4dir.png",
                "notes": "Floating loop: head and shoulders only, W mirrors E, rows 16..31 fully transparent. No water ring, tint or splash baked in.",
            },
        },
        "palette": PALETTE_HEX,
        "render": {
            "filtering": "nearest",
            "mipmaps": False,
            "color_space": "sRGB",
            "alpha": "binary 0/255, straight (not premultiplied)",
            "padding": 0,
            "resampling": "none: all frames are authored at 20x32; scale only with integer nearest-neighbour",
        },
        "provenance": {
            "tool": "Google Nano Banana 3 via the Gemini web relay (manual card generation) + deterministic project assembly",
            "generated_pixels": ["walk S", "walk E", "walk N", "run S", "run E"],
            "derived_or_edited": [
                "idle S/E/N: derived from locked stand frames with 1px breathing bob",
                "run N: recoloured native Body_A back-run cycle, symmetric back-head patch",
                "jump S/E/N: hand-posed rig frames authored from the aligned idle head/shoulders plus custom limb paths (pixel_chars/hero/tools/jump_poses.py); frame 8 restores idle",
                "float S/E/N: derived from idle, head+shoulders only",
                "all W rows: exact cell-wise mirror of E",
                "baseline alignment: constant vertical shift per clip/direction to ground row 31",
                "palette snap: 9-colour locked palette",
            ],
            "third_party": "Anokolisa World Build - Character Pack 0.2 (Body_A) used as design reference and for the recoloured Run N back cycle; commercial use allowed, not for standalone redistribution.",
            "contains_ai_generated_pixels": True,
            "pose_authoring": "pixel_chars/hero/tools/jump_poses.py",
            "source_strips": "pixel_chars/hero/strips/",
            "refined_strips": "pixel_chars/hero/refined/",
        },
        "qa": {
            "checks": checks,
            "alignment": alignment,
            "bounds": bounds,
            "exact_duplicate_adjacent_frames_1based": duplicates,
            "adjacent_frame_diffs": adjacent_diffs,
            "palette_used_count": len(palette_used),
            "frames": all_frames,
            "jump_pose": {
                "grounded_frames": GROUNDED_FRAMES,
                "airborne_frames": AIRBORNE_FRAMES,
                "pose_table": POSE_TABLE,
            },
        },
    }
    (OUT / "hero_traversal_sheet.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")

    # ---------- QA report (own checks + hashes) ----------
    files = {
        "hero_traversal_sheet.png": sha256(OUT / "hero_traversal_sheet.png"),
        **{f"hero_{c}_4dir.png": sha256(OUT / f"hero_{c}_4dir.png") for c in CLIPS},
    }
    qa = {
        "schema": "dsh.hero.traversal.qa.v1",
        "result": "pass",
        "checks": checks,
        "alignment": alignment,
        "bounds": bounds,
        "exact_duplicate_adjacent_frames_1based": duplicates,
        "adjacent_frame_diffs": adjacent_diffs,
        "palette": {
            "expected_count": len(PALETTE),
            "used_count": len(palette_used),
            "used": ["#%02X%02X%02X" % c for c in sorted(palette_used)],
        },
        "frames_checked": all_frames,
        "jump_pose": {
            "grounded_frames": GROUNDED_FRAMES,
            "airborne_frames": AIRBORNE_FRAMES,
            "pose_table": POSE_TABLE,
        },
        "cell": [CELL_W, CELL_H],
        "ground_row": GROUND_ROW,
        "float_waterline_row": FLOAT_WATERLINE,
        "files": files,
    }
    (OUT / "qa_report.json").write_text(json.dumps(qa, indent=2) + "\n", encoding="utf-8")

    # ---------- labelled 3x preview grid (5 clip columns x 4 direction rows) ----------
    SCALE = 2
    M = 20
    LEFT_W = 120
    GAP_X = 16
    GAP_Y = 16
    TITLE_H = 74
    HEADER_H = 42
    block_w = clip_sheets["idle"].width * SCALE
    block_h = clip_sheets["idle"].height * SCALE
    W = M + LEFT_W + len(CLIPS) * block_w + (len(CLIPS) - 1) * GAP_X + M
    H = M + TITLE_H + HEADER_H + len(DIRS) * block_h + (len(DIRS) - 1) * GAP_Y + M
    board = Image.new("RGBA", (W, H), (24, 33, 29, 255))
    draw = ImageDraw.Draw(board)
    f_title = font("bold", 28)
    f_sub = font("regular", 13)
    f_col = font("bold", 19)
    f_col_sub = font("regular", 12)
    f_row = font("bold", 21)
    f_row_sub = font("regular", 11)
    f_frame = font("regular", 10)

    draw.text((M, M), "HERO — TRAVERSAL SPRITESHEET", font=f_title, fill=(245, 240, 226, 255))
    draw.text(
        (M, M + 38),
        "Native 20×32 cells · 8 frames per row · 5 clips × 4 directions · ground row 31 · float waterline row 15 · W = mirror of E",
        font=f_sub,
        fill=(178, 193, 179, 255),
    )
    headers = {
        "idle": ("IDLE", "8f · 425 ms/f · 3.4 s loop"),
        "walk": ("WALK", "8f · 9 fps · loop"),
        "run": ("RUN", "8f · 12 fps · loop · N plays 6"),
        "jump": ("JUMP", "8 phase frames · no loop"),
        "float": ("FLOAT", "8f · 425 ms/f · head+shoulders"),
    }
    dir_labels = [
        ("S", "south / front"),
        ("E", "east / right"),
        ("N", "north / back"),
        ("W", "west / mirror of E"),
    ]

    header_y = M + TITLE_H
    for ci, clip in enumerate(CLIPS):
        x = M + LEFT_W + ci * (block_w + GAP_X)
        title, sub = headers[clip]
        draw.text((x + 2, header_y), title, font=f_col, fill=(245, 240, 226, 255))
        draw.text((x + 2, header_y + 25), sub, font=f_col_sub, fill=(160, 180, 165, 255))
    body_y = header_y + HEADER_H
    for ri, (d, dsub) in enumerate(dir_labels):
        y = body_y + ri * (block_h + GAP_Y)
        draw.text((M, y + block_h // 2 - 24), d, font=f_row, fill=(245, 240, 226, 255))
        draw.text((M, y + block_h // 2 + 3), dsub, font=f_row_sub, fill=(160, 180, 165, 255))
        for ci, clip in enumerate(CLIPS):
            x = M + LEFT_W + ci * (block_w + GAP_X)
            panel = Image.new("RGBA", (block_w, block_h), (40, 57, 49, 255) if (ri + ci) % 2 == 0 else (36, 52, 45, 255))
            draw.rectangle((x - 1, y - 1, x + block_w, y + block_h), outline=(62, 83, 72, 255))
            row_sheet = clip_sheets[clip].crop((0, ri * CELL_H, clip_sheets[clip].width, (ri + 1) * CELL_H))
            big = row_sheet.resize((block_w, block_h), Image.NEAREST)
            panel.alpha_composite(big)
            board.alpha_composite(panel, (x, y))
            # frame numbers (small, bottom-left of each cell)
            for fi in range(FRAMES):
                fx = x + fi * (CELL_W * SCALE) + 4
                fy = y + block_h - 16
                draw.text((fx, fy), str(fi + 1), font=f_frame, fill=(160, 180, 165, 190))
    preview = (OUT / "preview_traversal_grid.png")
    board.convert("RGB").save(preview)

    print(json.dumps({
        "ok": True,
        "files": [str(OUT / "hero_traversal_sheet.png"), str(OUT / "hero_traversal_sheet.json"), str(preview)],
        "size": master.size,
        "checks": checks,
        "alignment": alignment,
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
