# Legacy 4-direction hero set (archived 2026-12-30)

This folder keeps the previous 4-direction hero traversal set and its pipeline when the main
hero sheet was replaced by the 8-direction Gemini base-mannequin sheet (see
[`assets/hero/README.md`](../../../assets/hero/README.md)).

Nothing here is loaded by the active hero build.

| Path | Contents |
|---|---|
| `assets_hero/` | The old production drop that used to live in `assets/hero/`: `hero_traversal_sheet.png` (160x640, 4 dirs x 8 frames x [idle, walk, run, jump, float]), per-clip 4-dir sheets, jump phase review links, previews, metadata, QA, manifest and README. |
| `strips/` | Old 4-dir source strips, including the walk/run-reuse jump placeholders (kept in `../tmp/old_jump_runreuse/` as well). |
| `refined/` | Old 4-dir aligned strips including the final hand-posed Jump (crouch/launch/rise/apex/fall/land/recover). |
| `tools/` | Old pipeline scripts: `build_traversal_sheet.py`, `jump_poses.py`, `extract_native20x32.py`. These were written for the original paths and are kept for reference, not as a runnable current build. |
| `STATUS_4dir.md` | Snapshot of the old `STATUS.md` before the 8-direction switch. |

## Why archived

The user supplied a new Gemini 8-direction base-mannequin board (idle 4 / walk 6 / run 6) and
asked to use it for the hero spritesheet. That board matches the runtime's 8-way facing and its
Idle/Walk/Run frame counts. Jump and float were then hand-posed/derived on the new 8-dir idle
frames (see the active `assets/hero/README.md`). The old 4-dir jump/float sheets remain available
here under `assets_hero/` (`hero_jump_4dir.png`, `hero_float_4dir.png`) as history.
