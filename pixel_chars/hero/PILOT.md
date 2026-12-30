# Hero base body — NATIVE 20×32 pilot

You were right: generating at 64px and downscaling throws away detail. The old studio_64
pilot is kept only as a shape/design reference, not as the production path.

Everything below is authored on the game's **exact 20×32 pixel cell** — the figure is
**13–15 px wide × 28–29 px tall**, one authored pixel = one game pixel, no resampling later.
The card's virtual grid is 104×78 blocks, so at 2K each final pixel gets ~20px of real
area and the 1px details stay crisp.

## Files for this pilot

| Use | File |
| --- | --- |
| Image 1 — native Body_A reference, warm-umber outline, 2×2 blue eyes (enlarged 16×, no smoothing) | [hero_ref1_native20x32.png](ref/hero_ref1_native20x32.png) |
| Image 2 — native-build 8-pose walk guide on the 104×78 grid | [native_walk_S_guide.png](ref/native_walk_S_guide.png) |
| Prompt | [03_hero_walk_S_native.txt](prompts/03_hero_walk_S_native.txt) |
| Save the generated card as | `raw/hero_walk_S_native_2x4.png` |

## Generate the one pilot card

1. Fresh Nano Banana 3 chat.
2. Attach **Image 1** = `ref/hero_ref1_native20x32.png`.
3. Attach **Image 2** = `ref/native_walk_S_guide.png` (keep it second).
4. Set **4:3**, **2K** (or the highest 4:3 size your web tool offers).
5. Paste the whole of `prompts/03_hero_walk_S_native.txt` and generate.
6. Keep a result that:
   - keeps **Body_A athletic build**, bald, bare tan skin, blue eyes, no clothes;
   - has clean native 20×32 pixel art: 1px outline, crisp 2×2 eyes, readable hands/feet;
   - has all 8 frames fully inside their slots, pure flat magenta, no grid lines or shadow;
   - faces South in every frame (both eyes visible, no back turn).
7. Save as `raw/hero_walk_S_native_2x4.png`, then tell me **native pilot ready**.

I will then run `tools/extract_native20x32.py`, which cuts eight **20×32** frames directly
(no scaling) and show you the loop before we batch walk E/N, idle, run, jump and swim.

If your web tool produces 1152×864 instead of 2K, still send it — at 104×78 blocks that is
~11px per block and extracts cleanly.

---

Next: [BATCH1.md](BATCH1.md) — idle / walk / run cards after this pilot is locked.
