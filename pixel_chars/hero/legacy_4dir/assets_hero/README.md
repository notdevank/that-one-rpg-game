# Hero traversal spritesheets — 4-way · native 20×32

Production sheets for the main character's traversal set: **idle, walk, run, jump, float**.
All frames are authored natively at **20×32** (1 pixel = 1 game pixel, no resampling or shrink).
Directions are **S / E / N / W**; W is an exact cell-wise horizontal mirror of E.
There are **no swim clips** in this drop (removed on request).

## Files

| File | Size | Purpose |
|---|---|---|
| `hero_traversal_sheet.png` | 160×640 | Master atlas: 20 rows × 8 frame columns. |
| `hero_traversal_sheet.json` | — | Machine-readable row index, timings, anchors, provenance, QA summary. |
| `hero_idle_4dir.png` | 160×128 | Idle — rows S, E, N, W. |
| `hero_walk_4dir.png` | 160×128 | Walk — rows S, E, N, W. |
| `hero_run_4dir.png` | 160×128 | Run — rows S, E, N, W. |
| `hero_jump_4dir.png` | 160×128 | Jump phase sheet — rows S, E, N, W. |
| `hero_float_4dir.png` | 160×128 | Float — rows S, E, N, W; head + shoulders only. |
| `preview_traversal_grid.png` | 1824×1228 | Labelled 2× review sheet (all clips × all directions). |
| `preview_contact_sheet.png` | 840×608 | Checkerboard contact sheet (create-game-assets QA). |
| `qa_report.json` | — | Build-time QA checks, bounds, alignment, duplicates, hashes. |
| `qa_tool_report.json` | — | `create-game-assets/scripts/asset_report.py` results (all exit 0). |
| `asset-manifest.json` | — | Asset manifest with provenance and verification state. |

## Atlas layout

- Cell: **20×32**; columns = **8 playback frames**, left to right.
- Row = `clip_index × 4 + dir_index`, with clips `[idle, walk, run, jump, float]`
  and directions `[S, E, N, W]`.
- Frame `f` of `(clip, dir)` is at `x = f × 20`, `y = (clip_index × 4 + dir_index) × 32`,
  size `20×32`.
- Per-clip sheets use the same rows without the clip offset: row = `dir_index`.

| Clip | S row | E row | N row | W row |
|---|---|---|---|---|
| idle | 0 | 1 | 2 | 3 |
| walk | 4 | 5 | 6 | 7 |
| run | 8 | 9 | 10 | 11 |
| jump | 12 | 13 | 14 | 15 |
| float | 16 | 17 | 18 | 19 |

## Timing & anchors

| Clip | Frames | Loop | Timing | Anchor / notes |
|---|---|---|---|---|
| idle | 8 | yes | 425 ms/frame → 3.4 s loop | Ground row 31. 1px upper-block breath; held frames are intentional. |
| walk | 8 | yes | 9 fps (111.1 ms/frame) | Ground row 31. |
| run | 8 stored / 6 played for N | yes | 12 fps (83.3 ms/frame) | Ground row 31. N row: skip stored frames 4 and 8 (0-based 3 and 7); play order `[0,1,2,4,5,6]`. |
| jump | 8 | no | phase-driven | Hand-posed phases: crouch, launch, rise, apex, fall1, fall2, land, recover. Grounded frames (0,1,6,7) land on ground row 31; airborne frames (2–5) bake a modest internal lift/tuck above row 31. Engine may still add vertical `jump_z`. Frame 8 (index 7) restores the aligned idle pose. |
| float | 8 | yes | 425 ms/frame → 3.4 s loop | Waterline row 15. Rows 0–15 kept (head + shoulders), rows 16–31 transparent. No ring/tint/splash baked in. |

- **Full-body anchor:** pixel `(10, 31)` in every 20×32 cell; row 31 is the ground contact row (0-based
  from the cell top). Content never touches the top row or left/right borders.
- **Float anchor:** pixel `(10, 15)`; place row 15 on the water surface.
- **Directions:** `S` = south/front, `E` = east/right profile, `N` = north/back, `W` = west/left profile
  (`W` is the exact mirror of `E`; it can instead be flipped at runtime).
- **Rendering:** nearest filtering, no mipmaps, sRGB, straight alpha (0/255 only), no padding.
- **Palette (9 colours):** `#3A2218` outline, `#763C28` deep, `#A56341` shade, `#BE7C4F` optional mid,
  `#DCA064` base, `#FCCC96` highlight, `#1C263C` lash, `#2181B2` iris, `#CEEEFD` glint.
  The N-facing clips use a 6-colour subset (no eye colours).

## Jump phases

The jump row is a real jump cycle, not a run-frame placeholder: frames 1–8 are **crouch** (grounded,
body lowered, knees bent, arms back), **launch** (grounded, legs driving, arms up), **rise** (airborne),
**apex** (tucked legs, arms up), **fall 1**, **fall 2**, **land** (grounded crouch, arms out), and
**recover** (exact aligned idle frame). Phases in playback order: takeoff `[0,1]`, rise `[2]`, apex
`[3]`, fall `[4,5]`, land `[6,7]`. S, E and N are authored; W mirrors E cell by cell.

Hand-posed phase review (all directions): [jump_phase_review.png](../../pixel_chars/hero/out/jump_phase_review.png).

## QA

All build checks pass (`qa_report.json`):

- 160 frames = 5 clips × 4 directions × 8 frames; all cells non-empty.
- Every opaque pixel is inside the 9-colour locked palette; alpha is strictly 0/255.
- Full-body clips (idle/walk/run/jump) align to ground row 31 after constant per-clip shifts:
  idle S +2 / N +2; walk S +1 / N +1; E and run unchanged.
- Jump QA: grounded frames (0,1,6,7) reach row 31 in all directions; airborne frames (2–5) stay above
  row 31; frame 8 equals the aligned idle frame; W mirrors E.
- Float clips keep only rows 0–15; bottom row 15 is the waterline; rows 16–31 are fully transparent.
- W is an exact cell-wise mirror of E for every clip.
- No pixels on the left/right/top cell borders.
- `create-game-assets` asset report: all six sheets pass (RGBA, 10 colours incl. transparent, no problems).

## Provenance

- **AI-generated pixels:** Google **Nano Banana 3** via the Gemini web relay (manual card generation):
  walk S/E/N, run S, run E. References and prompts live in `pixel_chars/hero/ref/` and
  `pixel_chars/hero/prompts/`.
- **Derived/edited:** idle S/E/N (locked stand frames + 1px breathing bob); run N (recoloured native
  Body_A back-run cycle with a symmetric back-head patch); jump S/E/N (hand-posed rig frames authored
  from the aligned idle head/shoulders plus custom limb paths in
  `pixel_chars/hero/tools/jump_poses.py`); float S/E/N (derived from idle, head + shoulders only);
  all W rows (mirror of E); baseline alignment; 8/9-colour palette snap; north-facing head/shoulder
  cleanup.
- **Third-party:** Anokolisa *World Build – Character Pack 0.2* (Body_A) used as design reference and
  for the recoloured Run N back cycle. Its terms allow commercial use in a game but not resale or
  standalone redistribution. The game bundle must stay integrated with the game.
- **Contains AI-generated content:** yes.

## Rebuild & validation

```bash
python3 pixel_chars/hero/tools/build_traversal_sheet.py
# refresh the authored jump source strips after the build (optional, keeps strips/ in sync)
python3 pixel_chars/hero/tools/jump_poses.py --write-strips
```

Source strips are read from `pixel_chars/hero/strips/`; refined strips are written to
`pixel_chars/hero/refined/`; final sheets + JSON + preview + QA report are written here.
Jump strips are generated by `pixel_chars/hero/tools/jump_poses.py`; the traversal build always
re-authors Jump from the aligned idle frames, so Jump never falls back to walk/run slices.

External QA command used (from the project root):

```bash
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py assets/hero/hero_*_4dir.png \
  --expect-size 160x128 --require-alpha --max-colors 12
python3 ~/.dsh/skills/create-game-assets/scripts/asset_report.py assets/hero/hero_traversal_sheet.png \
  --expect-size 160x640 --require-alpha --max-colors 12
```

## Integration state

Not yet wired into `src/player_art.rs` / `PlayerArt`. The atlas and metadata are ready for a
frame-source swap; `PlayerArt` currently still builds the old Body_A composite in code.
