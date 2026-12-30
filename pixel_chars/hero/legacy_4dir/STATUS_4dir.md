# Hero sprite — native 20×32 set

Locked character: [ref/hero_ref1_locked_native20x32.png](ref/hero_ref1_locked_native20x32.png)
Palette (8 colours): outline `#3A2218`, deep `#763C28`, shade `#A56341`, base `#DCA064`,
highlight `#FCCC96`, lash `#1C263C`, iris `#2181B2`, glint `#CEEEFD` (optional mid `#BE7C4F`).
Every sheet: 20×32 cells, 1 authored pixel = 1 game pixel, S/E/N authored, W = mirror of E.

## Clips (`strips/hero_<clip>_<dir>_native.png`)

| Clip | Frames | Notes |
|---|---|---|
| `idle` | 8 | Breathing loop (1px upper-block lift), 3.4 s loop. |
| `walk` | 8 | S 8 unique; E/N 8 slots with slots 4 & 8 repeating the passing pose (6-frame cycle F1,F2,F3,F5,F6,F7). |
| `run` | 8 | 8 slots with slots 4 & 8 repeating the passing pose (6-frame cycle F1,F2,F3,F5,F6,F7). |
| `jump` | 8 | Hand-posed phases: crouch, launch, rise, apex, fall ×2, land, recover. Grounded frames land on row 31; airborne frames bake a small lift/tuck. |
| `float` | 8 | Floating loop: **head and shoulders only** — rows 0–15 kept, rows 16–31 fully transparent. Place row 15 on the waterline. No water ring/tint baked. |

**Swim stroke clips removed on request** (S/E/N archived under `tmp/unused_swim/`); only the float
loop remains for the water state. Jump, float and swim-derivation details are stored in the history below.

## North-facing head/shoulders final pass

After the first symmetry pass, Float N still read as a front/ambiguous face because the cut to
head+shoulders left face-like bilateral light patches and an asymmetric nape. Final pass rebuilds the
N idle/float base with:
- a symmetric back head (symmetric silhouette and shading);
- a **nape shadow** band under the head (`#DssD#` on the neck);
- symmetric shoulders/upper back with a centre **spine crease**.
Float N uses only rows 0–15 of that base; Idle N uses the full frame; Jump N uses it as its
head/shoulders base (see Jump rework below).
Idle N now uses the neutral **Walk N F7** stance (both feet planted), replacing the walk-stance F3 base:
[out/hero_idle_N_old_vs_new.png](out/hero_idle_N_old_vs_new.png). Run N keeps the symmetric
back-head patch; Walk N was already symmetric.
See [out/hero_float_SEN_compare.png](out/hero_float_SEN_compare.png) and
[out/hero_float_N_native20x32_review.png](out/hero_float_N_native20x32_review.png).

## Jump rework (final)

The earlier jump row reused walk/run frames and read as running, not jumping. It is replaced with
eight real hand-posed phases per source direction, authored by
`tools/jump_poses.py` from the aligned idle head/shoulders + custom limb paths:

1. **crouch** (grounded, body lowered 2px, knees bent, arms back)
2. **launch** (grounded, legs driving, arms up)
3. **rise** (airborne, knees bent, arms up)
4. **apex** (airborne, legs tucked, arms up)
5. **fall 1** (airborne, legs extending, arms up)
6. **fall 2** (airborne, lower, reaching for ground)
7. **land** (grounded crouch, arms out/down)
8. **recover** (exact aligned idle frame)

Grounded frames (0, 1, 6, 7) reach ground row 31; airborne frames (2–5) stay above it and bake a
modest lift/tuck so the jump reads even before engine `jump_z` is added. S/E/N are authored, W is the
cell-wise mirror of E. Full-size review:
[out/jump_phase_review.png](out/jump_phase_review.png).
Old walk/run-reuse jump strips are archived under `tmp/old_jump_runreuse/`.

## Preview images (`out/`)

- All moves (idle, walk, run, jump, float): [S](out/hero_all_moves_S_preview.png) · [E](out/hero_all_moves_E_preview.png) · [N](out/hero_all_moves_N_preview.png)
- Jump phases × directions: [jump_phase_review.png](out/jump_phase_review.png)
- Float directions: [S/E/N comparison](out/hero_float_SEN_compare.png) · [Float N](out/hero_float_N_native20x32_review.png) · [Float S](out/hero_float_S_native20x32_review.png) · [Float E](out/hero_float_E_native20x32_review.png)
- Earlier head fix record: [north_heads_before_after.png](out/north_heads_before_after.png)

## Rejected / not used

- studio_64 64px→20×32 pilot (downscale rejected by user)
- NB3 Idle S card: 31px tall vs 29px locked (`raw/hero_idle_S_nb3_unused_2x4.png`)
- NB3 Walk E v1: chibi guide produced balloon head/slab arm (`raw/hero_walk_E_nb3_unused_2x4.png`)
- NB3 Run N: unstable 26–30px height and shifted feet (`raw/hero_run_N_nb3_unused_2x4.png`);
  replaced by the clean native Body_A back-run cycle recoloured to the locked palette.
- NB3 floating card (`raw/hero_float_nb3_unused_2x4.png`): mixes views (front/left/back/right),
  bakes the water ring + blue leg tint, and overflows 20×32 (frames 34 px tall × 19–22 wide → clipped).
- Legacy 4-frame `swimidle`, old full-body swim sheets and old waterline previews: `tmp/legacy_swimidle/`,
  `tmp/unused_swim/`.
- Old jump row that reused walk/run frames: `tmp/old_jump_runreuse/`.
- Second Gemini N-float card (`raw/hero_float_N_gemini_unused_2x4.png`): all 8 frames correctly back-view
  but figures are 22–26 px wide × 33–35 px tall in the 104×78 grid (bigger than the 20×32 cell; extraction
  clipped, leak 13–19%, var 18.6) and the water ring/splash/tinted legs are baked in. Not used.

## Final production sheets (2026-12-28)

- Atlas: `assets/hero/hero_traversal_sheet.png` (160×640, 5 clips × 4 dirs × 8 frames)
- Metadata: `assets/hero/hero_traversal_sheet.json`
- Per-clip 4-dir sheets: `assets/hero/hero_{idle,walk,run,jump,float}_4dir.png`
- Preview: `assets/hero/preview_traversal_grid.png`
- QA: `assets/hero/qa_report.json`, `assets/hero/qa_tool_report.json`
- Manifest: `assets/hero/asset-manifest.json` · Integration notes: `assets/hero/README.md`
- Build script: `pixel_chars/hero/tools/build_traversal_sheet.py`
- Jump pose source: `pixel_chars/hero/tools/jump_poses.py`
See `assets/hero/README.md` for layout, timings, anchors and provenance. Not yet wired into `PlayerArt`.
