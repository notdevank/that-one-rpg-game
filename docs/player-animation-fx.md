# Explorer (World Build pack), animation & player FX

Status: updated 2026-12-28 for procedural locomotion (`src/smooth_terrain/locomotion.rs`):
movement is now velocity-smoothed (accelerate/brake), slope-aware, gait (Walk/Run) follows
actual input-driven speed with hysteresis, stride follows surface-aware distance, hop keeps
horizontal momentum, and the runtime applies rough-contour steering / alternate axis orders
plus prop tangent slides. Earlier controller details below that assume raw `speed * dt`
steps, Shift-key-only Run, ground-only stride or a fixed x-then-y order are superseded; the
art, collision, animation-clip and FX facts remain valid. See README **Procedural locomotion
& rough-terrain traversal**.

The explorer uses **Anokolisa's World Build – Character Pack 0.2**
(`assets/World Build - Character Pack - 0.2/Character/Body_A/`) assembled from the pack's
modular parts, smart-downsampled to a **20×32** cell, and driven by the existing animation
state machine, shadows and player FX. It now walks in **8 directions** (pack-derived diagonal
views) with a **9×5 feet box** and safe cliff-drop landings, and **wades / swims by depth**
in the open-world water (13 clips × 8 facings = 39 frames/facing, 312 frames).

## 1. Current state (after size, facing, 8-way, collision, head-anchor and 3/4-face fixes)

| Area | Earlier pass | Current |
|---|---|---|
| Sprite | Hand-drawn 24×32 Wayfarer | Pack `Body_A` assembled from embedded part sheets: 96×128 pack cell → 40×64 crop → **20×32** smart downsample (2×2); 13 clips × 8 facings = 39 frames/facing, **312 frames** (5 native recipes, 3 mirrored left partners); `SwimIdle` (4) + `Swim` (6) are 100% upright pack-part floating composites (`Idle` upper + `Walk` legs for calm float; `Walk` head/chest + `Run` paddling arms + `Walk` legs for moving float) paired with an 11-row waterline crop + tinted underwater leg slice |
| Base art | Procedural rig | Pack Idle (4), Walk (6), Run (6): Down, Side, Top/Up; five layers `Legs`, `Arm_L`, `Chest`, `Head`, `Arm_R` embedded with `include_bytes!` |
| Orientation | — | Pack **Side faces Right**. Right = native Side; **Left = horizontal mirror of Right**. Layer order for Side: `Arm_R` (far) behind, Chest, Head, then `Arm_L` (near) in front. Down/Up layer order: Legs→Arm_L→Arm_R→Chest→Head. **Diagonals:** `DownRight` = Side body + Down front head, `UpRight` = Side body + Up back head; each head frame is **neck-anchored** to the native Side head (bottom row + centre) so it stays attached through the Walk/Run bob. Down diagonals are also **turned to 3/4**: one near eye + far cheek shade. `DownLeft`/`UpLeft` are exact mirrors |
| Cell & anchor | 24×32 | 20×32; art x≈1..18, y≈2..31 (diagonal front heads may reach x=19), bottom-centre anchor; mirrors keep the same anchor |
| Shadows | 18×6 / 14×5 / 10×4 | **18×6 grounded / 14×5 mid-air / 10×4 high-air** (soft bands 104/76/44 of `[12,18,28]`) |
| Walk / Run | 8 frames | **6 frames** each (pack cycle); stride still 32 px walk / 44 px run, footfalls every 16/22 px (half-cycle) |
| FX | 128×16 atlas, rings 20→36, walk 2–3 tiny puffs, run 4–5 mid puffs | **128×16 atlas**, rings **20×6 → 28×8 → 36×10**, same puff counts, 9 palettes, 192 pool, 26 ambient cap |
| Collision | 8×4 feet box, drop solver landed wherever the gradient flattened | **9×5 feet box** (matches 20×32 boots). Walls are structural: `HeightField::is_cliff_at` (crisp cliff transition `tier_width ≤ CRISP_CLIFF_W 6 px` with an active tier band, waterfall lips, or gradient > `WALK_SLOPE_MAX 4.5`) gates the centre step, feet-box corners, centre→corner segments and drop clearance, so steep soft/ramp banks and hidden shoulders are walkable while crisp cliffs still wall & slide. Step/drop tolerances scale with the walk limit (`STEP_UP/DOWN + limit·len`). Drop landings require a non-wall centre + all 12 feet-box samples and ≥1 legal 8-way 1.2 px walk exit; drops with no such landing (narrow pits) are refused like walls. Verified: 0 stuck landings / 0 traps across 6 seeds, plus the seed-7 snow-bank regression and the 6-seed refused-step invariant |
| Space hop | Allowed anywhere on the ground | **Refused near a high wall / cliff face** (`|Δz| > 10 px` within 9 px of the feet, 8 directions); while airborne, a would-be Drop is blocked like a wall so a hop cannot carry you off a ledge. Still allowed on flat ground, ramps, rolling hills and during landing recovery. Grounded walking off a ledge (Drop) is unchanged |
| Water / depth | Walked through water at full speed; no swim state | **Depth-based wading + swimming** (`src/smooth_terrain/swim.rs`): posture from the same normalized depth the water tiles/shaders use (Dry ≤ 0.02, Ankle ≤ 0.14, Knee ≤ 0.25, Waist ≤ 0.36, Swim > 0.36). Speed scales down with depth (0.86 / 0.72 / 0.66→0.55 / 0.68 swim, Shift = fast swim), hop power scales (0.85 ankle / 0.65 knee / refused at waist+ and while swimming), currents push grounded waders/swimmers, wading sinks the clipped 20×32 cell by 1–10 rows over a tinted submerged silhouette, and deep water floats into `SwimIdle` / `Swim` with contact + cast shadows hidden and the water shader reflection + minimal dithered movement trail active (no rings) |

## 2. Research (used for the animation & FX design)

- **Silhouette & structure.** Block the silhouette first; distinct shape, outline/value contrast
  and one accent carry small-size readability
  ([SpriteGen](https://www.spritegen.io/guides/how-to-draw-a-pixel-art-character),
  [AI Game Dev readability](https://aigamedev.ai/tutorials/visual-readability-in-games/)).
- **Top-down 3/4 set.** Four directions, subtle idle, secondary cloth/accessory motion,
  terrain-coloured footstep/landing dust, and a contact shadow that sells jump height
  ([Sandro Maglione](https://www.sandromaglione.com/articles/pixel-art-top-down-game-sprite-design-and-animation)).
- **Walk/run cycles.** Contact/down/passing/up; run adds lean, pumping bent arms and a flight
  beat; sync cadence to move speed to avoid foot sliding
  ([Loopixel run cycle](https://loopixel.com/blog/pixel-art-run-cycle)).
- **Idle.** Small upper-body movement, planted feet, slow timing, optional blink/cloth beat
  ([Loopixel idle](https://loopixel.com/blog/pixel-art-idle-animation)).
- **Jump phases.** squash → stretch, rise, compact apex, fall, land recover; pick phases from
  vertical speed; keep one pivot, never scale the node
  ([Gridwright](https://gridwright.dev/blog/pixel-art-jump-animation)).
- **Particles.** Feet-level dust bursts scaled by impact, gone in ~0.5 s; grow/erode through
  pre-drawn frames; hard budget; never cover the character
  ([AI Game Dev particles](https://aigamedev.ai/tutorials/game-particle-effects)).
- **Swimming cycles.** Freestyle biomechanics puts the shoulder roll at ~50° each side and the
  hips at ~18–25°, with the arms half a cycle apart and the stroke split into entry/catch →
  pull → push → recovery
  ([What makes it tick](https://whatmakesittick.github.io/freestyle-swim/),
  [EatSleepSwimCoach](https://www.eatsleepswimcoach.com/freestyle-body-rotation-an-introduction/));
  [Animation Mentor's swimming tutorial](https://www.animationmentor.com/blog/tutorial-how-to-animate-swimming/)
  frames a swim cycle around rhythm/flow in a weightless body instead of foot contacts.
  Pixel-game practice: [Paddle](https://csaf.itch.io/mz-paddle) (RPG Maker MZ) derives its
  crawl / tread / dive set from each character's own walking sheet — body pixels moved whole,
  arms drawn in the sheet's own colors, a chest-deep waterline with a few tinted rows visible
  below, a foam ring + wake per stroke, ~3 drawings per stroke; top-down pixel guides stress a
  1-px body bob and a visible ripple for swimming
  ([Sandro Maglione](https://www.sandromaglione.com/articles/pixel-art-top-down-game-sprite-design-and-animation),
  [Pixeli top-down rule](https://pixeli.pebbly.space/knowledge/rules/47-top-down-animation)).
  Applied here: 100% upright World Build `Body_A` pack-part floating composites (calm `Idle`
  upper body + soft `Walk` leg flutter for `SwimIdle`; `Walk` head/chest + `Run` paddling arms +
  `Walk` legs for `Swim`), a 2-px vertical buoyancy bob (`[0, 1, 2, 1]` / `[0, 1, 2, 1, 0, 1]`
  px), and a fixed `FLOAT_SUBMERGE_PX = 11` waterline crop with the underwater leg slice tinted
  by water depth below the surface.
- **Modern top-down pixel look.** Layered bespoke art, fixed perspective
  ([Game Developer, Eastward](https://www.gamedeveloper.com/art/eastward-s-creators-share-insights-on-making-pixel-art-adventures)).
  The World Build pack is built on a 32×32 grid with a 32×64 modular character
  ([Anokolisa, World Building](https://anokolisa.itch.io/world-build-pack)).

## 3. Pack assembly (`src/player_art.rs`)

- **Source:** 45 embedded part PNGs (Idle/Walk/Run × Down/Side/Top-Up × 5 layers) from
  `assets/World Build - Character Pack - 0.2/Character/Body_A/`, decoded once and cached.
  No runtime disk I/O, no resampling of the source files.
- **Crop + downsample:** pack frames are 96×128; we crop `x=28..68, y=32..96` (40×64) and apply
  a deterministic **2×2 smart downsample** to 20×32:
  - transparent blocks stay transparent;
  - silhouette blocks (some transparent) keep the darkest opaque pixel so the 1 px contour
    survives;
  - opaque blocks containing a blue eye pixel keep it (eyes survive);
  - otherwise the most frequent colour wins, ties resolved toward darker linework.
  This keeps the pack's body proportions (≈13×29 px character) while matching the 16-px world
  scale; the full 40×64 version was visibly too large.
- **Layer order:** Down/Up `Legs → Arm_L → Arm_R → Chest → Head`; Side (faces **Right**)
  `Legs → Arm_R (far) → Chest → Head → Arm_L (near)`. Left is the exact mirror of Right.
- **Eight-way diagonals:** five native views are composed once — `Down`, `Up`, `Right`,
  `DownRight` (Side body layers + **Down head**) and `UpRight` (Side body layers + **Up
  head**). The Side body supplies legs, far arm, chest and near arm with the Side layer
  order. **Head attachment:** the Down/Up head art bobs at different heights than the Side
  head (in Run 0/3 it sits 3–5 source px higher), so a fixed offset left the head floating
  above the shoulders. Each diagonal frame now measures the native Side head's **neck
  anchor** — its bottom-most opaque row and the centre of that row — and translates the
  replacement head so its anchor matches exactly (e.g. Idle +1 px x, Walk +1 with y ±1,
  Run +2 with y 0/+2/+3/+5 in the 40×64 crop). The whole diagonal silhouette is one
  4-connected piece in every clip (tested). `Left` mirrors `Right`, `DownLeft` mirrors
  `DownRight`, `UpLeft` mirrors `UpRight` (evaluated after the eye/face edits, so they mirror
  too). All diagonal clips ride the Side body's pose picks (walk/run stride, turn, jump
  phases, land); the head comes from the diagonal's front/back source at the same pack frame
  index.
- **Turned down-diagonal face:** the pack's Down head has two symmetric blue eyes, which on
  the Side body read as a straight stare. `DownRight` runs a small 20×32 face-turn pass:
  hide the far (left) eye to skin and mark its socket/cheek with one shade pixel
  (`[162,101,67]`), keeping only the near (facing-side) eye. The near eye stays exactly where
  the anchored head places it — it is **not** nudged per frame — so it moves 1:1 with the
  head's own lean/bob and holds a stable column in every cycle (Idle/Walk x=11, Run x=12).
  An earlier extra +1 nudge only fired when the next pixel was skin, which made the eye hop
  between x=12 and x=13 inside the Run cycle; that eye-jitter bug is fixed and tested.
  `DownLeft` mirrors the result to look down-left. Front-view blink/glance edit that single
  near eye.
- **Eyes (20×32):** `Down` blue eyes at (8,9)/(11,9), `Right` at (11,9), `DownRight`'s turned
  3/4 face near eye at (11,9) (Run leans the anchored head one cell right: x=12, rows 9/10
  with the pack bob) with far cheek shade at (9,10); mirrored `Left` eye at (8,9) and
  `DownLeft` near eye at (8,9) (Run x=7) with shade at (10,10). `Up`, `UpLeft`, `UpRight`
  show the back of the head and have no visible eyes, so the animator skips blink/glance for
  all three.
- **Pack direction names:** Idle/Walk use `Top` for the back view; Run uses `Up`. The embedded
  table normalizes both to `Up`.
- **Provenance / licence:** Anokolisa — *World Build - Character Pack - 0.2*
  (`Character/Terms.txt`): may be altered and used in commercial products; may not be resold or
  redistributed as a standalone product. Pack 0.2 Body_A ships **without clothes or hair** (the
  author's devlog says outfit/hair sets were planned later), so the explorer is the supplied
  base body. The extracted pack stays under `assets/World Build - Character Pack - 0.2/`.

### Clip catalogue (13 clips; 39 frames per facing; 312 total)

| Clip | Frames | Source | Notes |
|---|---|---|---|
| `Idle` | 4 | pack Idle | 0.22 s/frame (~0.88 s loop) |
| `IdleBlink` | 1 | pack Idle[0], visible 1-px blue eye pixel(s) cleared to skin (Down: x=8,11 y=9; Right: x=11 y=9; DownRight: x=11 y=9, the turned near eye; left views mirror these) | Back views `Up`/`UpLeft`/`UpRight`: Idle[1]; runtime skips blink there |
| `IdleLook` | 2 | pack Idle[0], visible blue eye pixel(s) shifted −1 / +1 px (front diagonals keep their single turned near eye) | Back views: Idle[1]/Idle[2]; runtime skips glance there |
| `Walk` | 6 | pack Walk | distance-synced, 32 px cycle |
| `Run` | 6 | pack Run | distance-synced, 44 px cycle |
| `Turn` | 2 | pack Walk[1] / Walk[4] | quick pivot; skid FX sells the slide |
| `JumpTakeoff` | 2 | pack Walk[1] (gather) → Run[0] (drive) | 0.10 s push-off |
| `JumpRise` | 1 | Run[0] Down, Run[2] Side, Run[2] Up | v > +24 px/s |
| `JumpApex` | 1 | Run[2] Down, Run[4] Side, Run[0] Up | \|v\| ≤ 24 px/s; apex glints once |
| `JumpFall` | 2 | Run [1,4] Down, [5,2] Side, [4,2] Up | v < −24 px/s flutter |
| `Land` | 2 | Walk[3] contact → Idle[0] | 0.12–0.18 s normal hop, 0.20–0.30 s heavy |
| `SwimIdle` | 4 | `PackSheet::with_parts`: `Head`/`Chest`/`Arm_L`/`Arm_R` from `Idle` `[0,1,2,3]` + `Legs` from `Walk` `[1,2,5,2]` (`dy = -2` hi-res / `-1` px) + `SWIM_IDLE_BOB_HI` `[0,2,4,2]` (`0, +1, +2, +1` px) | calm buoyant floating / treading water; 0.26 s/frame (~1.04 s loop); upright pack silhouette cropped 11 rows at the waterline with tinted legs underneath |
| `Swim` | 6 | `PackSheet::with_parts`: `Head`/`Chest` from `Walk` `0..6` + `Arm_L`/`Arm_R` from `Run` `0..6` + `Legs` from `Walk` `0..6` (`dy = -2` hi-res / `-1` px) + `SWIM_FLOAT_BOB_HI` `[0,2,4,2,0,2]` (`0, +1, +2, +1, 0, +1` px) | distance-synced, `SWIM_CYCLE_PX = 30`; calm upright head + bent-elbow paddling arms at the waterline + soft underwater leg kicks; cropped 11 rows (`FLOAT_SUBMERGE_PX`) at the waterline |

The pack has no jump/turn/land/blink/glance/swim or diagonal clips; the land derivations are
built from the pack's own Walk/Run/Idle frames (diagonals recompose the pack's Side body with a
front/back head) plus tiny eye edits. The two deep-water float clips stay **100% upright
World Build `Body_A` pack-part composites** assembled via `PackSheet::with_parts`:
- **`SwimIdle` (4 frames — calm floating / treading):** `Head`, `Chest`, `Arm_L` and `Arm_R`
  come from `Idle` `[0, 1, 2, 3]` with clean shoulder alignment; `Legs` come from `Walk`
  `[1, 2, 5, 2]` lifted `-2` hi-res px (`-1` px at 20×32) for a gentle alternating underwater
  flutter; and `SWIM_IDLE_BOB_HI = [0, 2, 4, 2]` adds a `0 → +1 → +2 → +1` px buoyancy bob
  aligned to the 2×2 downsample grid.
- **`Swim` (6 frames — upright gliding / paddling float when moving):** `Head` and `Chest`
  come from `Walk` `0..6` (keeping the head calm and upright instead of `Run`'s sprint crouch);
  `Arm_L` and `Arm_R` come from `Run` `0..6` (bent elbows paddling cleanly right at the
  waterline across all five native views); `Legs` come from `Walk` `0..6` lifted `-2` hi-res px
  so knees never poke above the surface; and `SWIM_FLOAT_BOB_HI = [0, 2, 4, 2, 0, 2]` adds the
  buoyancy bob.
- **Diagonals & mirrors:** `DownRight` / `UpRight` use `PackSheet` neck-anchor alignment against
  the native Side head (`Idle` for `SwimIdle`, `Walk` for `Swim`), `DownRight` runs
  `turn_down_diagonal_face`, and `Left` / `DownLeft` / `UpLeft` are exact horizontal mirrors.
The runtime crops the lowest `FLOAT_SUBMERGE_PX` (`11`) rows at the waterline and draws the
hidden leg rows below the surface as the water-tinted `PlayerSubmergedSprite` (alpha 150,
`depth_water_tint`), so `11 → 12 → 13 → 12` rows submerge smoothly as the sprite bobs across a
fixed waterline. No custom limb blobs, no rotated bodies, and no baked foam — the water
shader's reflection + minimal dithered movement trail and the pixel splash FX own the waterline.

## 4. Animation state machine (`src/smooth_terrain/anim.rs`)

- **Distance-synced stride:** phase advances by moved px; Walk maps TAU to 6 pack frames over
  32 px (16 px/step), Run maps to 6 frames over 44 px (22 px/step). Footfalls fire on half-cycle
  crossings with alternating L/R. Pushing into a wall holds Walk[0] and bumps every 0.36 s.
- **Jump phases:** takeoff → rise/apex/fall from vertical speed (78 px/s launch, 250 px/s²
  gravity, ≈12.2 px apex) → Land; apex fires once; fresh Space cancels Land.
- **Cliff fall:** `Explorer.fall` interpolates the drop arc; `JumpFall` flutters; touchdown
  starts `Land` + heavy FX. If a hop lands on the same frame a ledge drop begins, cliff flight
  wins (runtime clears the stale landing event; animator prioritises `cliff_falling`).
- **Turn/skid:** sharp reversal (dot < −0.45) while moving or resuming the opposite direction
  within 0.16 s of stopping (tap-reverse); 0.11 s one-shot, 0.28 s cooldown.
- **8-way facing:** `Dir8` order runs clockwise from `Down`: `Down, DownLeft, Left, UpLeft,
  Up, UpRight, Right, DownRight`. `Dir8::from_vec` picks one of 8 45° sectors from the input
  vector, so two keys give a diagonal and releasing one returns to the cardinal; the facing
  persists while idle. Walk/Run/jump/turn/land use the diagonal view's sprites. `Turn`
  skid/reversal logic is vector-based and unchanged.
- **Subtle idle:** 4-frame breathing loop; blink every 2.6–5.4 s (0.13 s); glance every
  6.5–11 s (0.64 s); both skipped for all back-facing views (`Up`, `UpLeft`, `UpRight`, no
  visible eyes). Front diagonals (`DownLeft`, `DownRight`) show the face, so blink/glance
  play there.
- **Swimming:** `AnimInput.swimming` (true while grounded in deep water, `WaterPosture::Swim`)
  owns the body and is checked right after cliff-flight: it beats landings, takeoff, turns and
  the ground idle. Moving plays `Swim` with `swim_phase += moved × TAU / 30` (distance-synced;
  a half-cycle crossing emits `AnimEvents.swim_stroke = Some(side)` alternating L/R); no
  movement plays `SwimIdle` on a 0.26 s/frame clock. Footstep, skid, bump and landing events are
  never emitted in swim state. Leaving the water hands control to the ground machine on the same
  frame (no dropped input); re-entering starts a fresh stroke session at frame 0.
- **Fallbacks:** landing clears the previous travel direction; dt clamped to 0.05 s.

## 5. Player FX (`src/smooth_terrain/fx.rs`)

- **Pool & atlas:** 192 top-level pooled sprites, one **128×16** nearest-filtered atlas of 32
  grayscale masks (alpha 0/255) tinted per biome with `Sprite.color`; 21 sequences; no runtime
  scaling/rotation/alpha fade. Dust steps light → mid → deep and erodes through `puff_a..h`;
  heavy-drop rings use three dashed stages **20×6 → 28×8 → 36×10** (stage 0 is already wider
  than the 18×6 shadow; stage 2 is 2× the shadow width).
- **Layers:** `Z_GROUND = 2.30` (rings/streaks behind all sprites/props), `Z_BACK = 2.33`
  (dust behind the hero; below props z ≈ 2.365 and below the worst uphill-hop player z ≈ 2.42),
  `Z_FRONT = 3.00` (above tall off-screen-base trees z ≈ 2.80 and player z max ≈ 2.64). Event
  dust goes Front when its ground row is in front of the event row, else Back.
- **Biome palettes:** dust light/mid/deep, chip A/B, glint, glow, streak, ring light/deep per
  biome, validated for distinctness and contrast against biome ground:

| Biome | Dust light → deep | Accent / ambient |
|---|---|---|
| EmeraldMeadow | `[246,232,196] → [176,148,104]` | grass/gold chips, pollen glints |
| AutumnWoodland | `[242,206,150] → [162,112,66]` | orange/red/gold leaf fall |
| BorealTaiga | `[214,220,206] → [124,138,128]` | pine chips + cool glints, drifting mist |
| SnowyAlpine | `[255,255,255] → [168,206,240]` | blue ring/streaks, drifting snowflakes |
| GloamfenMarsh | `[172,156,102] → [88,76,54]` | teal/yellow-green firefly glow, bog motes |
| SunlitSavanna | `[252,232,170] → [178,136,72]` | straw/dry-brown chips, seed fluff |
| SunbakedDesert | `[255,238,190] → [206,158,98]` | warm glints, wind-blown sand wisps |
| Rainforest | `[172,134,92] → [88,62,42]` | bright leaf/aqua accents, fireflies/drops |
| HighlandRock | `[226,224,214] → [136,134,130]` | slate/lichen chips, grit wisps |

- **Event tiers:**
  - **Walk footstep:** 2–3 tiny puffs (~0.28–0.32 s), occasional chip every other step.
  - **Run footstep:** 4–5 mid puffs + 1–2 chips + 55% streak.
  - **Takeoff:** 4–6 tiny puffs + 2–3 chips.
  - **Apex:** 1–2 short glints; optional second floats 2–5 px higher. Runtime passes the air row
    (`ground_y − jump_z`); sim adds 8–12 px lift.
  - **Land:** normal Space hop lands at impact ≈0.56 → **full** tier: 6–8 mid puffs + 1–2 chips
    + occasional streak. Gentle <0.38 (4–5 tiny puffs) is a reserved soft tier. Cliff drops
    (`heavy = true`) → 9–12 big puffs + 0.4 s ring (20→36 px) + 2–4 chips + 1–2 streaks.
    Landing particles expire within ~0.55 s.
  - **Skid:** 3–4 mid puffs + streaks kicked opposite the new direction.
  - **Bump:** 2 tiny puffs + chip.
  - **Ambient (API only, not requested by the runtime):** 1–2 slow motes, capped at 26 live;
    never spawns when fewer than 40 pool slots are free. The runtime no longer emits
    `PlayerFxEvent::Ambient`, so no motes trail the explorer.
- **Determinism & bounds:** seeded xorshift, finite positions, dt clamped, `Clear` on
  seed/biome teleport, all particles expire when idle (6 s no-event test).

## 6. Integration map (`src/smooth_terrain/runtime.rs`)

- `Explorer` owns `facing: Dir8` and `anim: PlayerAnimator`, plus the water
  state sampled each frame: `water_depth` (normalized depth at the feet), `posture`
  (`WaterPosture`), `wading` and `swimming`. `PlayerArt` pre-bakes every clip × 8 facings ×
  frame (312 images) plus the 3 shadow sizes into nearest-filtered `Image` handles. Input sets
  `facing` via `Dir8::from_vec(dir.x, dir.y)`; `sync_visuals` draws
  `player_art::frame(clip, explorer.facing, frame)`.
- **Depth-based water mechanics (`src/smooth_terrain/swim.rs` + `runtime.rs`):** the water
  under the feet is sampled with `water_world::water_at(terrain, x, y)` — the exact classifier
  the water tiles bake with (`classify_water`, including the shoreline wobble; a unit test
  compares it to the baked `meta.g` depth byte). `move_explorer` computes the launch posture
  before moving, scales ground speed by `posture.speed_multiplier(depth)`, adds
  `swim::current_push` while grounded in flowing water (34 px/s × flow speed × 0.18→0.46 wading /
  0.56 swimming; zero on dry land/still water), and scales the Space hop by
  `hop_velocity(JUMP_VEL, depth)` (0.85 ankle / 0.65 knee / 0 waist and swim). After moving it
  resamples the depth, derives `swimming` (grounded in Swim posture; not while airborne or
  falling) and `wading`, and suppresses dry dust FX (`Footstep`/`Takeoff`/`Apex`/`Skid`/`Bump`/
  `Land`) whenever the explorer is in water — the water pipeline owns those visuals. A
  hop/cliff landing in deep water clears the Land event so the swim state starts immediately.
- **Waterline rendering:** while grounded in water (and not airborne/falling), `sync_visuals`
  crops the main `PlayerSprite` with `Sprite.rect` to its top `32 − submerge_rows` rows via
  `posture.submerge_px(depth)` (`wade_submerge_px` = 1..10 rows while wading; `FLOAT_SUBMERGE_PX`
  = 11 rows while floating in deep water), keeping the bottom pinned to the water surface row
  so the body sinks with depth and bobs smoothly across a fixed waterline. A second
  `PlayerSubmergedSprite` (anchor TOP_CENTER, 1 px below the waterline, `Sprite.rect` = the
  hidden bottom rows) shows the submerged legs/body as a water-coloured silhouette (alpha 150,
  tint from `depth_water_tint(depth)`: shoal → shallow → mid → deep → abyss). Airborne
  hops/drops use the full 20×32 cell. The contact shadow (and the shader-FX player cast-shadow
  emitter, parked off-screen while swimming) hides in swim state; wading keeps the contact
  shadow as waterline grounding.
- **Swim water FX (`water_world.rs`, trail-only):** the shader's `char_anim` receives the
  explorer's own depth and locomotion phase — `swim_phase` while swimming, walk stride
  otherwise — so its existing swim branch (`char_depth > 0.36`: scanline reflection and
  duckweed parting) switches exactly with the mechanics. `WorldWater` adds only a purely
  visual trail while the explorer is moving through water: tiny world-anchored ordered-dither
  specks every ~4 world px (`WakeTrail`, 14 points) that fade out. No wake rings, step arcs,
  PDE furrow, step/stroke ripple or foam injection, and nothing while standing still (the
  pixel splash bursts still play on entry and landing); the duckweed still parts around a
  floating idle swimmer.
- Update order (enforced): `SmoothSet::Input` → `SmoothSet::Move` (input, physics, animator,
  FX queue, ambient clock) → `PlayerFxSet` (`.after(Move).before(Camera)`: ingest → step → sync)
  → Camera → Stream → Sync → HUD.
- `sync_visuals` plays `(clip, frame)` and picks the shadow by lift (`>2.5 px` mid 14×5,
  `>7.5 px` high 10×4). `SmoothTerrainPlugin` adds `PlayerFxPlugin` only if not already added.
- **Wall collision & landings:** movement uses the engine's `advance_explorer` with a **9×5 px**
  feet box (`FEET_HALF_W 4.5`, `FEET_HALF_H 2.5`). Each 2 px axis substep is checked at the
  centre (`try_step`) and at the feet-box corners via `corners_clean`: a corner vetoes only
  when some point on the centre→corner segment (25/50/75/100% samples) is cliff-steep
  (`> SLOPE_MAX 3.0`) and `try_step` to the corner is `Blocked`, and only when that relative
  corner was not already blocked at the old position. Gentle ramps/hills never veto, even
  when the uphill corner is >4 px above the centre; a blocked axis stops only itself so input
  slides along walls.
  Cliffs and pits: `try_step` resolves a `Drop` through `slide_to_rest`, which descends in
  fixed 0.7 px steps, pushes away from steep feet-box contacts, and only accepts a landing
  with centre slope ≤ 1, all 12 feet-box samples (corners, edge midpoints, quarter-diagonal
  points) off cliff faces, and at least one legal axis-separated 1.2 px walking exit
  (`landing_has_exit`, checked with the same mover rules). If no such landing exists within a
  30 px ring scan, `try_step` returns `Blocked` — you cannot fall into a narrow pit or land on
  a boxed-in shelf, and ordinary cliff drops land clear and can walk away.
- **No hopping from high walls:** `high_wall_or_cliff_nearby(field, feet)` probes 8 directions
  at 4.95 px and 9 px; if any probe differs from the current ground height by more than
  `HOP_CLIFF_CLEARANCE_PX = 10 px`, the Space hop is ignored (on cliff tops, cliff bases and
  next to vertical walls). Walkable ramps (gradient ≤ 0.65 → < 6 px over 9 px) and rolling
  hills never trigger it. In addition, while the hop is airborne a would-be ledge Drop is
  treated like a wall (the explorer stops at the edge instead of hopping off it); grounded
  walking off a cliff still drops normally. Together these mean the Space hop can never carry
  the explorer off a high wall/cliff.
- Controls: **WASD/Arrows** 8-way walk / wade / swim (two keys = diagonal facing/animation), **Shift** sprint or fast swim, **Space** hop (open ground and ankle/knee water; refused next to high walls and in waist+ water or while swimming), **N** seed, **C** type seed, **R** random world, **B** next biome, **H** HUD. Teleports reset the animator, water state and push FX `Clear`.
- Legacy cell-terrain runtime/previews call `player_frame(facing, 0|1)` (Idle[0] / Walk[2],
  20×32) and `player_shadow()` (18×6) through the shared wrapper.

## 7. Previews & verification

- `cargo run --release --bin player_sheet` →
  - `target/terrain_previews/player_anim_{down,down_left,left,up_left,up,up_right,right,down_right}.png`
    — eight labelled 4× sheets of all 13 clips × 6 slots. Cells are 20×36: full 20×32 frame at
    the top-left (never clipped) plus 4 extra rows below the ground edge holding the shipped
    contact shadow (centre 1 px below). Grounded clips show 18×6; JumpRise 14×5; JumpApex 10×4;
    JumpFall 10×4 then 14×5.
  - `player_animation_sheet_1x.png` — true 1× overview, 4×2 grid of all eight facings (576×1040).
  - `player_showcase.png` — 1×/2× on meadow/sand/snow/dark (rotating cardinal + diagonal
    views), 2× greyscale pairs, 3× all eight facings on biome swatches, 2× solid-black
    silhouettes, 8× structural close-ups including diagonals (1200×1030).
  - `player_key_poses.png` — eight facings × 8 key poses at 4× (720×1220).
  - `player_water_sheet.png` — 3× depth-based water sheet: eight facings at Dry / Ankle 0.10 /
    Knee 0.20 / Waist 0.34 / SwimIdle / Swim on each depth's water-palette background, drawing
    the exact wade/float crop + tinted submerged slice (no shadow while swimming; 771×942).
  - `player_swim_strip.png` — 3×, all 8 facings × SwimIdle 0–3 and Swim 0–5 (one blank gap
    column) drawn through the exact 11-row waterline crop + tinted underwater leg slice on the
    water palette (859×1194).
- `cargo run --release --bin player_fx_preview` → `player_fx_atlas.png`, `player_fx_themes.png`
  (real 20×32 hero + 18×6 shadow at 1× in scene, palette chips, 4× masks), and
  `player_fx_burst_strip.png`.
- `cargo run --release --bin terrain_cells_preview -- --seed 7 --player-sheet target/terrain_previews/terrain_player_sheet.png`
  regenerates the legacy 2-frame sheet (20×36 cells: Down/Up/Left/Right, idle/walk).
- `player_in_world_seed42_3x.png` is an in-world 3× crop with proper scale and facing.
- Diagonal views are also checked directly: `DownRight`/`UpRight` are assembled from Side
  body + front/back head, their left partners are exact mirrors, and all eight facings are
  pairwise distinct for every clip.

Verified on 2026-12-27 (~19:40 IST) — buoyant upright floating revision:

- `cargo test --lib --release` → **240 passed, 0 failed** (the count moves with the
  parallel terrain lane), including: **18 `player_art` tests** (14 pre-existing + 4 float tests:
  `swim_clips_show_distinct_frames_all_eight_facings_and_no_land_frame_reuse`,
  `swim_frames_are_one_attached_silhouette` (every upright pack-part composite is one
  4-connected component across every frame/facing),
  `swim_frames_use_pack_palette_and_buoyant_bob` (only the six pack colours; upright head
  crown `2..=7`, bottom `29..=31`, silhouette ≥9×23, and frame 2 peak-sink crown sits lower
  than frame 0 across every facing), and `swim_frames_keep_pack_eyes_per_view` (2 Down /
  1 Right & Left / 1 turned DownRight & DownLeft / 0 back); `every_frame_is_20x32_rgba_and_non_empty`
  enforces the ≥4-colour floor on all 13 clips including float); **7 `smooth_terrain::swim`
  tests** (including `FLOAT_SUBMERGE_PX = 11` and `submerge_px`); **18 `PlayerAnimator`
  tests** (3 swim); **runtime headless** `explorer_wades_and_swims_by_water_depth_headless`
  (postures, 1–10-row wade crop + tinted slice, 11-row float crop + tinted leg slice, hidden
  contact shadow while floating, damped knee hop vs refused waist/swim Space, deep-water
  touchdown straight to swim, swim speed ~68×0.68 px/s, dry-land restoration) and
  `explorer_drifts_with_river_current_but_never_on_dry_land_headless`; **water-world**
  `gameplay_water_sampler_matches_the_baked_tile_under_it`.
- `cargo run --release --bin player_sheet` → regenerated 8 facing sheets (619×1966), 1×
  overview (576×1040), showcase, key poses, `player_water_sheet.png` (771×942) and
  `player_swim_strip.png` (859×1194), visually verified via `read_image`. A subsequent
  `cargo check --bins --release` hit an unrelated in-flight edit in the parallel
  `crates/terrain_smooth` lane (`paint.rs` argument mismatch).
- Swim art history: (1) hand-posed upright torso/arms + baked foam collar → rejected;
  (2) upright pack upper bodies cropped at the waterline → torso too rigid; (3) pack
  arm-layer shifts + torso lean/roll + tinted underwater leg slice → still read as standing;
  (4) horizontal rotated pack bodies + breaststroke Down/Up → strongly rejected by user;
  (5) current pass: **100% upright World Build `Body_A` pack-part floating composites**
  (`Idle` upper + `Walk` legs for `SwimIdle`, `Walk` head/chest + `Run` paddling arms + `Walk`
  legs for `Swim`) with a 2-px surface bob, `FLOAT_SUBMERGE_PX = 11` waterline crop, and
  water-tinted `PlayerSubmergedSprite` underwater leg slice. No GUI visual playtest by the
  agent (project rule); the user reviews by playing.
- Earlier revision checks kept here for history: 2026-12-27 ~19:15 full suite passed 239/0 on
  the prior horizontal-swimmer pass before the pivot to upright floating.

Verified on 2026-12-26 (~21:10 IST):

- `cargo test --lib` → **174 passed, 0 failed** (counts/ignored can move with the parallel terrain
  lane), including:
  - `player_art` (14): **232** frames exact 20×32/RGBA, binary alpha, opaque/colour floors,
    content inside x=0..19/y=1..31, grounded feet in rows 28..31 (Idle exactly 31), every one of
    the 8 facings pairwise distinct per clip, **Left/DownLeft/UpLeft are exact mirrors of
    Right/DownRight/UpRight**; Right-facing eye at (11,9) → Left at (8,9); DownRight is a
    turned 3/4 face with one near eye at (11,9), far eye cleared and far cheek shade at (9,10)
    (mirrored DownLeft at (8,9)/(10,10)); blink/glance edit only row 9 and keep the single eye
    count on front diagonals; all three back views (Up/UpLeft/UpRight) show zero blue eye
    pixels; **anchored diagonal heads**: every diagonal clip/frame is one 4-connected opaque
    component with no transparent neck gap (Run 0/3 included), and the anchor uses each
    frame's own neck position; **eye stability**: the turned near eye keeps exactly one x
    column across all frames of Idle, Walk and Run (no 12↔13 hop) and one blue eye per frame;
    Walk/Run use all 6 pack frames in every facing; `Dir8::from_vec` sector mapping; shadows
    18×6/14×5/10×4 with three alpha bands; legacy wrapper; metadata (29 frames/facing, 232
    total);
  - `smooth_terrain::anim` (15): jump phase order + single apex, landing priority & jump
    cancel, cliff flight wins over same-frame landing, cliff fall flutter, 6-frame
    distance-synced walk with alternating footfalls, run faster than walk, reversal skid /
    tap-reverse memory, no skid on 90° turns or stale direction, periodic wall bumps, idle
    breath/blink/look, blink/glance suppressed for **all three** back views and active in the
    front diagonal `DownRight`, diagonal movement plays the diagonal facing, reset;
  - `smooth_terrain::fx` (15): atlas bounds/alpha/names, palettes/contrast, walk-vs-run budgets,
    landing tiers + heavy ring (20/28/36), pool cap under 100× spam, ambient cap/headroom,
    finite long play, expiry/Clear, determinism, anchor/layer math, headless plugin;
  - `smooth_terrain::runtime`: headless plugin test (assets exist for all 8 facings, D+S selects
    `DownRight`, releasing S returns to `Right`, D=Walk, Shift=Run, release=Idle, Space steps
    Takeoff→Rise→Apex→Fall→Land→Idle, landing `jump_z==0`, takeoff/landing FX visible, shadow
    shrinks at height, standing still spawns no ambient FX, `N` clears FX with none left) plus
    `space_hop_is_refused_next_to_high_walls_or_cliff_edges` (cliff top/base, vertical wall
    blocked; flat, ramp slope 0.65, rolling hills allowed; far from cliff allowed).
- Collision / traversal:
  - `cargo test -p terrain_smooth --release --lib` → **20 passed, 0 failed**.
  - `cargo test -p terrain_smooth --release --test movement_collision` → **3 passed, 0 failed**:
    generated-terrain drop scan (seeds 7/2025; every landing has centre slope ≤ 1, all 12
    feet-box samples off cliff faces and ≥1 legal walking direction), narrow-pit refusal
    (`try_step`/`advance_explorer` never drop into an inescapable shaft), and a clear-cliff
    counterpart that drops, clears the feet box, cannot climb back and can walk away.
  - The engine's unit tests (20) and `movement_collision` (3) pass. The broader terrain
    contract suite belongs to the parallel terrain lane; it passed 19/19 at the last stable
    field revision and is being re-tuned alongside that lane's field/painter work.
  - Scratch probe over seeds 7/42/1337/2025/31/9001 (±300 px around spawn, 3 px grid × 8
    directions): **0 stuck landings across 6,930 drops**; 20,000 random-walk steps per seed:
    **0 trapped**; 0 drops into narrow pits (now refused as `Blocked`).
- `cargo check --bins` → all binaries compile; release builds for terrain/preview bins succeed.
- No GUI playtest was run (project rule); the user reviews by playing the game.

## 8. Known limits / next

- **2× downsample trade-off.** 20×32 is half the pack's native resolution; the smart 2×2
  downsample preserves silhouette/outline, stance, stride and 1-px blue eyes, but fine
  internal pack detail (eye highlights, subtle collarbone/abs linework, some hand/boot pixels)
  is simplified. This was the fix for the character being too big at 40×64; a future option is
  a native 20×32 redraw of the pack character with more controlled detail.
- **No clothes/hair in pack 0.2.** Body_A is the modular base body; the explorer uses it as
  supplied. Outfit/hair layers are the natural next step.
- **Derived clips are best-fit pack poses** (Turn, Jump, Land) and 1-px eye edits (blink/glance);
  the pack has no jump/turn/land/blink art. The 40×64 pass had dedicated squash/stretch art,
  now retired with the bigger cell.
- **Side art is one orientation + derived diagonals.** Pack Side faces Right; Left is an exact
  mirror, including highlight direction. Down/Up are pack-native. The four diagonal views are
  **pack-derived hybrids** (Side body + neck-anchored front/back head), not separately drawn
  pack frames: the torso stays in side profile while the head turns front/back, and the
  down-diagonal 3/4 face is a deterministic edit (single near eye, far eye hidden, one cheek
  shade pixel) rather than dedicated drawn frames. They read as 3/4 diagonal movement and the
  head stays attached; a hand-drawn diagonal set would allow a rotated torso, a fully modeled
  far eye and per-direction stride — the natural art upgrade if wanted.
- **Swimming is surface-only and depth-classified.** Deep water (> 0.36 normalized depth) floats
  the explorer into `Swim`/`SwimIdle`; there is no dive/underwater layer, breath or stamina.
  Both wading and floating use a whole-pixel `Sprite.rect` waterline crop (1..10 rows wading;
  `FLOAT_SUBMERGE_PX = 11` rows floating) plus the water-tinted `PlayerSubmergedSprite` slice
  underneath, rather than a continuous waterline.
  `SwimIdle` and `Swim` are 100% upright `Body_A` pack-part composites (`Idle` upper + `Walk`
  legs for calm float; `Walk` head/chest + `Run` paddling arms + `Walk` legs for moving float;
  the pack ships no dedicated swim clip). The water shader's character reflection still
  uses its legacy cloak/teal colours rather than the pack's skin palette. Moving through
  water relies on the minimal dithered movement trail (no rings) and the `WaterStep` splash FX.
- **Space hop only fails near cliffs/high walls;** walking off ledges (Drop) is unchanged by
  design (it's locomotion, not a jump). If you want ledge walking disabled too, that's a
  separate traversal rule.
- **Tool actions** in the pack (Axe/Pickaxe strike, Watering, Holding) are not wired; the game
  has no attack/interact action yet.
- **Soft landing tier (<0.38)** is reserved; normal hops are full (≈0.56), cliff drops heavy.
- **Ring sizes** are tuned to the 18×6 shadow / 20×32 hero; rescale `shadow_frame` and
  `RING_SPRITES` together if the cell changes.
