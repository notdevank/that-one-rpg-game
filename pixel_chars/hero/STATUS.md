# Hero sprite — native 20×32 set (current: 8-direction base mannequin)

Last updated: 2026-12-30

Active drop: `assets/hero/` — rebuilt from the user-supplied Gemini **8-direction base-mannequin**
board (`raw/hero_traversal_8dir_gemini.webp`, lossless copy `.png`, 1728×2304).

## Current production set

- **Clips:** `idle` (4 frames), `walk` (6 frames), `run` (6 frames), `jump` (8 phase frames),
  `float` (8-frame head+shoulders loop).
- **Directions:** 8 — S, SE, E, NE, N, NW, W, SW (rows in that order).
  S/SE/E/NE/N are extracted from the board; **NW ← NE, W ← E, SW ← SE** are exact per-cell mirrors.
  Jump and float use the same canonical-five + mirror scheme.
- **Cell:** 20×32, 1 authored pixel = 1 game pixel. Anchor pixel (10, 31); ground row 31.
- **Layout:** master `hero_traversal_sheet.png` = 640×256, 32 columns × 8 rows;
  idle columns 0–3, walk 4–9, run 10–15, jump 16–23, float 24–31.
- **Clip sheets:** `hero_idle_8dir.png` (80×256), `hero_walk_8dir.png` (120×256),
  `hero_run_8dir.png` (120×256), `hero_jump_8dir.png` (160×256), `hero_float_8dir.png` (160×256).
- **Timing:** idle 4 × 220 ms = 880 ms loop (matches runtime `IDLE_FRAME_TIME`);
  walk 6 frames, 9 fps reference, runtime distance-syncs 32 px/cycle;
  run 6 frames, 12 fps reference, runtime distance-syncs 44 px/cycle;
  jump phase-driven (takeoff [0,1], rise [2], apex [3], fall [4,5], land [6,7]);
  float 8 × 425 ms = 3.4 s loop.
- **Frame counts** match the runtime `PlayerAnim` Idle/Walk/Run clips (4/6/6) and map to `Dir8`:
  S=Down(0), SE=DownRight(7), E=Right(6), NE=UpRight(5), N=Up(4), NW=UpLeft(3), W=Left(2), SW=DownLeft(1).
- **Palette (10 colours):** outline `#2B1918`, deep `#5A3528`, shade_dark `#7A4E3C`,
  cloth_shade `#916854`, skin_shadow `#A87961`, mid `#BE8C6D`, base_low `#D6A17B`,
  base `#E5B08A`, light `#EEBD94`, highlight `#F6CFAA`.

## Extraction (deterministic, no extra generation)

`tools/extract_gemini8_sheet.py`:
- detects the 8 source rows and 16 source columns from warm skin/cloth pixels;
- crops every figure with one fixed 90×190 source window per column/row; Lanczos resamples to 20×32;
- binary alpha from the warm key; 0.55 px Gaussian + UnsharpMask(120%) to suppress AI shading noise
  while keeping eyes/brows and arm/leg seams readable;
- nearest-colour snap to the 10-colour palette; 1 px outline ring `#2B1918`; fills 1–2 px enclosed
  holes; keeps the 4 px NE/NW idle-4 leg slit;
- mirrors NE/E/SE to NW/W/SW (per cell), dropping the board's own left-facing rows and its
  bottom-right sparkle watermark.

`tools/build_traversal_8dir.py` packs sheets, metadata, QA and the labelled preview.

Jump and float are generated on top of the extracted idle frames:

- `tools/jump_poses_8dir.py`: hand-posed 8-phase jump (crouch, launch, rise, apex, fall1, fall2,
  land, recover) using the idle head/shoulders + custom torso/limb paths in the 10-colour palette.
  Body dy is capped at −1 px because the 20×32 mannequin already starts at row 2; airborne frames
  2–5 sit 2–5 px above ground. Frame 7 is exact idle frame 0.
- `tools/float_poses_8dir.py`: 8-frame loop cropped from idle rows 0–15, cycling the 4 idle frames
  twice with a 1 px upper-body bob on frames 2–5; rows 16–31 transparent, waterline row 15.

Generated strips (`hero_jump_*`, `hero_float_*`) are written into `strips_8dir/` by the build.

## QA

- `qa_report.json`: all checks pass (256 frames, palette, binary alpha, borders, mirrors exact for
  all 5 clips, idle grounded, walk/run touch row 31, jump grounded/airborne/recover checks, float
  rows 0–15 only with waterline row 15, no holes/islands in extracted clips, master slices equal strips).
- `qa_tool_report.json`: `create-game-assets/scripts/asset_report.py` returns exit 0 and
  `problems: []` for master + all 5 clip sheets.
- Previews: `assets/hero/preview_traversal_grid.png` (labelled 2×) and
  `assets/hero/preview_contact_sheet.png` (checker contact sheet).

## Known gaps / next steps

- Jump and float are **not from the supplied board** (it only had idle/walk/run); they are
  hand-authored/derived on the new base. Polish them if the user wants different poses.
- Wired into `src/player_art.rs` and the smooth-terrain `PlayerArt` runtime: sheets are embedded
  at compile time, jump phases map onto the runtime's split jump clips, and deep-water float
  clips crop to `FLOAT_VISIBLE_ROWS = 16` (row 15 waterline) with no submerged leg silhouette.
  The old 4-dir `Body_A` code is archived at `legacy_4dir/player_art_body_a.rs`.
- Previous 4-direction set remains archived under `legacy_4dir/` (`assets_hero/`, `strips/`,
  `refined/`, `tools/`, `STATUS_4dir.md`, `README.md`); see `legacy_4dir/README.md`.

## Old 4-direction history

The full history of the previous 4-direction set — idle/walk/run/jump/float builds, hand-posed jump
rework, north-facing head fixes, float N back design, swim removal and rejected cards — is kept in
[`legacy_4dir/STATUS_4dir.md`](legacy_4dir/STATUS_4dir.md) and the archived README at
`legacy_4dir/assets_hero/README.md`.
