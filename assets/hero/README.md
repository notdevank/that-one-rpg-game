# Hero traversal spritesheets — 8-direction base mannequin · native 20×32

Production sheets for the main character's traversal set, built from the user-supplied
Gemini **8-direction base-mannequin** board plus hand-posed Jump and derived Float:
**idle, walk, run, jump, float** in **S / SE / E / NE / N / NW / W / SW**.
All frames are native **20×32** (1 pixel = 1 game pixel, no runtime resampling or shrink).
Directions are **S, SE, E, NE, N authored** from the board; **NW ← NE, W ← E, SW ← SE** are exact
per-cell horizontal mirrors.

The source board only contained **idle, walk and run**. **Jump** is hand-posed on top of the
extracted idle frames (`jump_poses_8dir.py`) and **Float** is derived from the idle head+shoulders
(`float_poses_8dir.py`). The earlier 4-direction set is preserved in
[`pixel_chars/hero/legacy_4dir/`](../../pixel_chars/hero/legacy_4dir/README.md).

## Files

| File | Size | Purpose |
|---|---|---|
| `hero_traversal_sheet.png` | 640×256 | Master atlas: 8 direction rows × 32 frame columns. |
| `hero_traversal_sheet.json` | — | Machine-readable row/column index, game Dir8 mapping, timings, anchors, provenance, QA summary. |
| `hero_idle_8dir.png` | 80×256 | Idle — 4 frames × 8 directions. |
| `hero_walk_8dir.png` | 120×256 | Walk — 6 frames × 8 directions. |
| `hero_run_8dir.png` | 120×256 | Run — 6 frames × 8 directions. |
| `hero_jump_8dir.png` | 160×256 | Jump — 8 phase frames × 8 directions. |
| `hero_float_8dir.png` | 160×256 | Float — 8 loop frames × 8 directions; head + shoulders only. |
| `preview_traversal_grid.png` | 1526×716 | Labelled 2× review sheet (all directions × all clips). |
| `preview_contact_sheet.png` | 840×608 | Checkerboard contact sheet (`create-game-assets` QA). |
| `qa_report.json` | — | Build-time QA checks, bounds, duplicates, hashes. |
| `qa_tool_report.json` | — | `create-game-assets/scripts/asset_report.py` results (all exit 0). |
| `asset-manifest.json` | — | Asset manifest with provenance and verification state. |
| `../../pixel_chars/hero/legacy_4dir/` | — | Archived 4-direction set (previous idle/walk/run + hand-posed jump + float). |

## Atlas layout

- Cell: **20×32**; columns hold frames left to right, rows hold directions top to bottom.
- Row order (same counter-clockwise compass order as the source board):
  **S, SE, E, NE, N, NW, W, SW** (rows 5–7 are exact per-cell mirrors of rows 3, 2, 1).
- Columns: **idle 0–3** (4 frames), **walk 4–9** (6), **run 10–15** (6),
  **jump 16–23** (8), **float 24–31** (8).
- Frame `f` of `(clip, dir)` in the master atlas is at
  `x = (clip_start_col + f) × 20`, `y = dir_row × 32`, size `20×32`.

Source board → sheet mapping:

| Row | Sheet id | View | Game `Dir8` (index) | Source |
|---|---|---|---|---|
| 0 | `S` | south / front | `Down` (0) | authored |
| 1 | `SE` | south-east / 3/4 front right | `DownRight` (7) | authored |
| 2 | `E` | east / right profile | `Right` (6) | authored |
| 3 | `NE` | north-east / 3/4 back right | `UpRight` (5) | authored |
| 4 | `N` | north / back | `Up` (4) | authored |
| 5 | `NW` | north-west / 3/4 back left | `UpLeft` (3) | mirror of `NE` |
| 6 | `W` | west / left profile | `Left` (2) | mirror of `E` |
| 7 | `SW` | south-west / 3/4 front left | `DownLeft` (1) | mirror of `SE` |

## Timing & anchors

| Clip | Frames | Loop | Timing | Notes |
|---|---|---|---|---|
| idle | 4 | yes | 220 ms/frame → 880 ms loop | Matches runtime `IDLE_FRAME_TIME = 0.22 s`. |
| walk | 6 | yes | 9 fps reference (111.1 ms/frame) | Runtime distance-syncs the 6-frame cycle to `WALK_CYCLE_PX = 32` px. |
| run | 6 | yes | 12 fps reference (83.3 ms/frame) | Runtime distance-syncs the 6-frame cycle to `RUN_CYCLE_PX = 44` px. |
| jump | 8 | no | phase-driven | Grounded frames (0,1,6,7) reach row 31; airborne frames (2–5) stay above it. See phases below. |
| float | 8 | yes | 425 ms/frame → 3.4 s loop | Head + shoulders only; row 15 is the waterline; rows 16–31 fully transparent. |

- **Full-body anchor:** pixel `(10, 31)`; row 31 is the ground contact row (0-based from cell top).
  Idle frames touch row 31 in every direction. Walk/run contact frames touch row 31; lifted frames
  sit 1–2 px above it. Jump grounded frames reach row 31; jump airborne frames are 2–5 px above it.
- **Float anchor:** row 15 is the waterline (visible rows 0–15, rows 16–31 transparent).
- **Directions:** S = south/front, SE = front-right, E = right profile, NE = back-right 3/4,
  N = back, NW = back-left 3/4, W = left profile, SW = front-left 3/4.
- **Rendering:** nearest filtering, no mipmaps, sRGB, straight alpha (0/255 only), no padding.
- Content never touches the left, right or top cell borders.

## Jump phases

| Frame | Pose | Phase | Grounded? | Body dy | Notes |
|---|---|---|---|---|---|
| 0 | crouch | takeoff | yes | +2 px | Knees bent, body lowered, arms back/down. |
| 1 | launch | takeoff | yes | 0 | Legs driving straight, arms thrown up. |
| 2 | rise | rise | no | −1 px | Knees bent, arms up. |
| 3 | apex | apex | no | −1 px | Legs tucked, arms up. |
| 4 | fall 1 | fall | no | −1 px | Legs starting to extend, arms up/out. |
| 5 | fall 2 | fall | no | 0 | Legs reaching toward the ground, still 1 px clear. |
| 6 | land | land | yes | +2 px | Grounded crouch, arms out/down. |
| 7 | recover | land | yes | 0 | Exact idle frame 0. |

Playback phases: takeoff `[0,1]`, rise `[2]`, apex `[3]`, fall `[4,5]`, land `[6,7]`.
The 8 frames also line up with the runtime's split jump clips (takeoff 2, rise 1, apex 1,
fall 2, land 2). Because the 20×32 mannequin fills rows 2–31 at rest, upward body travel is capped
at 1 px so row 0 stays clear; the jump reads through the crouch/stretch, leg tuck and arm swing,
and the engine can still add its own `jump_z`.

## Float

Float is an 8-frame loop built from the four idle frames (cycled twice) with a gentle 1 px
upper-body bob on frames 2–5 (0, 0, −1, −1, −1, −1, 0, 0 px), using 425 ms/frame for a 3.4 s loop.
Only source idle rows 0–15 are kept (on bobbed frames the crop reads rows 1–16 so the waterline
still carries the shoulder edge). Rows 16–31 are always transparent; no ring, tint or splash is
baked in. Frame table is in `hero_traversal_sheet.json` under `clips.float.per_frame`.

## Palette (10 colours)

| Name | Hex | Use |
|---|---|---|
| outline | `#2B1918` | 1 px silhouette ring and limb outlines |
| deep | `#5A3528` | deepest interior shading / eyes |
| shade_dark | `#7A4E3C` | deep skin shadow |
| cloth_shade | `#916854` | cloth / mid shadow |
| skin_shadow | `#A87961` | skin shadow |
| mid | `#BE8C6D` | mid tone |
| base_low | `#D6A17B` | lower base tone |
| base | `#E5B08A` | main skin base |
| light | `#EEBD94` | light |
| highlight | `#F6CFAA` | highlight |

Outline `#2B1918` is applied as a crisp 1 px boundary ring / limb outline after palette snapping;
interior pixels snap to the other tones. Jump limbs use base/mid arms and light/base-low legs so
they sit in the same palette as the extracted body.

## QA

All build checks pass (`qa_report.json`):

- Master 640×256 and clip sheets at expected sizes; **256 frames** = 8 directions ×
  (4 idle + 6 walk + 6 run + 8 jump + 8 float).
- Every opaque pixel is inside the 10-colour palette; alpha is strictly 0/255.
- No pixels on left/right/top cell borders; every cell non-empty.
- `NW`, `W`, `SW` are exact per-frame horizontal mirrors of `NE`, `E`, `SE`, for **all five clips**.
- Idle all frames touch row 31; walk/run touch row 31.
- Jump: grounded frames (0,1,6,7) reach row 31; airborne frames (2–5) stay above; frame 7 equals
  idle frame 0 in every direction.
- Float: only rows 0–15 are visible; bottom visible row is always row 15 (waterline) in every
  direction.
- Extracted idle/walk/run clips have no remaining enclosed transparent holes under 3 px; no
  isolated opaque islands anywhere; master slices equal the native strips.
- `create-game-assets` asset report: all six sheets pass (RGBA, problems `[]`).

## Source, extraction & authored clips

- **Base source:** user-supplied Gemini-generated board
  [`hero_traversal_8dir_gemini.png`](../../pixel_chars/hero/raw/hero_traversal_8dir_gemini.png)
  (1728×2304; lossless PNG copy of the supplied webp): 8 direction rows × (4 idle + 6 walk + 6 run).
- **Base extraction** (`pixel_chars/hero/tools/extract_gemini8_sheet.py`, deterministic, no extra
  generation): detect rows/columns from warm pixels → fixed-window crop per frame → Lanczos resample
  to 20×32 → binary alpha key → 0.55 px Gaussian + UnsharpMask(120%) → nearest-colour snap to the
  10-colour palette → 1 px outline ring → fill 1–2 px holes.
- **Mirroring:** the board's own NW/W/SW rows were not used; they are exact mirrors of NE/E/SE per
  cell (this also removes the source board's sparkle watermark in its bottom-right SW run frame).
- **Jump** (`pixel_chars/hero/tools/jump_poses_8dir.py`): hand-posed rig on the extracted idle
  head/shoulders + custom torso rows/limbs, canonical S/SE/E/NE/N; NW/W/SW mirrored.
- **Float** (`pixel_chars/hero/tools/float_poses_8dir.py`): derived from idle head+shoulders;
  canonical S/SE/E/NE/N; NW/W/SW mirrored.
- **AI-generated pixels:** yes (Gemini base board). Jump/float are hand-authored/derived project
  pixels.
- **History:** previous 4-direction set and pipeline are archived in
  [`pixel_chars/hero/legacy_4dir/`](../../pixel_chars/hero/legacy_4dir/README.md).

## Rebuild & validation

```bash
# 1. extract idle/walk/run native strips from the raw board
python3 pixel_chars/hero/tools/extract_gemini8_sheet.py
# 2. author jump/float, pack sheets, metadata, QA and the labelled review grid
python3 pixel_chars/hero/tools/build_traversal_8dir.py
```

Step 2 also refreshes the generated jump/float strips in `pixel_chars/hero/strips_8dir/`.

External QA (from the project root):

```bash
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py \
  assets/hero/hero_traversal_sheet.png --expect-size 640x256 --require-alpha --max-colors 12
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py \
  assets/hero/hero_idle_8dir.png --expect-size 80x256 --require-alpha --max-colors 12
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py \
  assets/hero/hero_walk_8dir.png --expect-size 120x256 --require-alpha --max-colors 12
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py \
  assets/hero/hero_run_8dir.png --expect-size 120x256 --require-alpha --max-colors 12
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py \
  assets/hero/hero_jump_8dir.png --expect-size 160x256 --require-alpha --max-colors 12
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py \
  assets/hero/hero_float_8dir.png --expect-size 160x256 --require-alpha --max-colors 12
```

Contact sheet:

```bash
uv run --with pillow --with numpy python3 \
  ~/.dsh/skills/create-game-assets/scripts/build_preview_sheet.py \
  assets/hero/hero_idle_8dir.png assets/hero/hero_walk_8dir.png assets/hero/hero_run_8dir.png \
  assets/hero/hero_jump_8dir.png assets/hero/hero_float_8dir.png \
  --out assets/hero/preview_contact_sheet.png --columns 3 --cell-size 256
```

## Integration state

Wired into the game through `src/player_art.rs` (embedded at compile time, no runtime file
loading) and the `PlayerArt` resource in `src/smooth_terrain/runtime.rs`:

- `Idle` / `Walk` / `Run` read their sheets directly (4 / 6 / 6 frames).
- The 8 jump phases drive the runtime's split clips: `JumpTakeoff` 0–1, `JumpRise` 2,
  `JumpApex` 3, `JumpFall` 4–5, `Land` 6–7 (`Land[1]` is idle frame 0).
- `SwimIdle` (4) and `Swim` (6) sample the 8-frame float loop (`[0,2,4,6]` / `[0,1,2,4,5,6]`).
  Deep-water rendering crops the float clips to `FLOAT_VISIBLE_ROWS = 16` so row 15 sits on the
  waterline, and skips the tinted submerged-leg silhouette (rows 16–31 are transparent).
- `IdleBlink` closes the deep eye pixels of idle frame 0; `IdleLook` samples idle frames 1/3;
  `Turn` samples walk frames 1/4.
- Directions use the sheet rows S, SE, E, NE, N, NW, W, SW; `Dir8` is mapped in
  `player_art::sheet_row` (Down=S, DownRight=SE, Right=E, UpRight=NE, Up=N, UpLeft=NW, Left=W,
  DownLeft=SW).

The legacy 4-direction `Body_A` composition in `src/player_art.rs` has been retired (archive:
`pixel_chars/hero/legacy_4dir/player_art_body_a.rs`).
