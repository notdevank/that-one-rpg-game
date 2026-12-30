# Batch 1 — native 20×32 idle / walk / run

S walk and the face/build are locked from your approved native pilot.
All 8 cards below are authored **directly at 20×32** (one block = one game pixel); nothing gets downscaled.

## Fixed input for every card

- **Image 1 (character):** [hero_ref1_locked_native20x32.png](../ref/hero_ref1_locked_native20x32.png)
- **Settings:** **4:3**, **2K** (1152×864 from the web tool is acceptable)
- **Fresh chat per card** (or clear all attachments and old prompt) so facing/cycle don't bleed between cards.
- Attach **Image 1 first**, then **Image 2** from the table; paste the prompt; generate.

![All eight native pose guides](../out/guides_batch1_contact.png)

## Card list — do these 8

| # | Cycle | Dir | Image 2 (pose guide) | Prompt | Save / name the result |
|---|---|---|---|---|---|
| 1 | Idle | S (front) | [native_idle_S_guide.png](../ref/guides/native_idle_S_guide.png) | [04_idle_S.txt](../prompts/04_idle_S.txt) | `raw/hero_idle_S_native_2x4.png` |
| 2 | Idle | E (right profile) | [native_idle_E_guide.png](../ref/guides/native_idle_E_guide.png) | [05_idle_E.txt](../prompts/05_idle_E.txt) | `raw/hero_idle_E_native_2x4.png` |
| 3 | Idle | N (back) | [native_idle_N_guide.png](../ref/guides/native_idle_N_guide.png) | [06_idle_N.txt](../prompts/06_idle_N.txt) | `raw/hero_idle_N_native_2x4.png` |
| 4 | Walk | E (right profile) | [native_walk_E_guide.png](../ref/guides/native_walk_E_guide.png) | [07_walk_E.txt](../prompts/07_walk_E.txt) | `raw/hero_walk_E_native_2x4.png` |
| 5 | Walk | N (back) | [native_walk_N_guide.png](../ref/guides/native_walk_N_guide.png) | [08_walk_N.txt](../prompts/08_walk_N.txt) | `raw/hero_walk_N_native_2x4.png` |
| 6 | Run | S (front) | [native_run_S_guide.png](../ref/guides/native_run_S_guide.png) | [09_run_S.txt](../prompts/09_run_S.txt) | `raw/hero_run_S_native_2x4.png` |
| 7 | Run | E (right profile) | [native_run_E_guide.png](../ref/guides/native_run_E_guide.png) | [10_run_E.txt](../prompts/10_run_E.txt) | `raw/hero_run_E_native_2x4.png` |
| 8 | Run | N (back) | [native_run_N_guide.png](../ref/guides/native_run_N_guide.png) | [11_run_N.txt](../prompts/11_run_N.txt) | `raw/hero_run_N_native_2x4.png` |

W (left) is auto-mirrored from E later — do **not** generate a separate left card.

## What to keep

- All 8 frames of the 2×4 sheet inside their slots; flat magenta; no grid lines, shadow, sparkle or watermark.
- Native 20×32 pixel art: **12–18 px wide × 28–29 px tall**, 1px warm-umber outline, crisp 2×2 blue eyes.
- **Idle:** feet planted, tiny 1px breathing — no stride.
- **Walk/Run:** follow the guide's stride; run has forward lean + pumping arms.
- **E cards:** character faces screen-RIGHT in every frame, exactly one blue eye visible. Never left, never front/back.
- **N cards:** back view only in every frame — ZERO eyes, ZERO face.
- **No clothing, hair, shoes or accessories anywhere**; body stays Body_A athletic and bare.

## When done

Either save the eight files under `raw/` with the names above, or drop them in this chat in table order
and tell me **batch 1 ready**. I will extract all eight at native 20×32 (no scaling), snap them to the
locked palette, and show you the full 4-direction idle/walk/run proof before we build Jump and Swim.
