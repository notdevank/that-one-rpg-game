# 05c — Player port (fixed-scene explorer): rules, sprite, shadows, integration

Status: implemented and verified (`godot/scripts/player.gd`, `godot/scripts/player_art.gd`,
`godot/tests/test_player.gd`). 269 checks pass in the real project, 242 in a bare project
without the reference dump; `godot --headless --path godot --quit-after 12` runs the live
Beach scene clean and a rendered capture shows the explorer on the sand.

## 1. Art decision (important)

`src/player.rs` (the six **fixed scenes**: Cenote, River, Beach, Pond, Swamp, Ocean) does
**not** use `player_art.rs`. It paints a **20x28, 4-facing** sprite procedurally every
frame with `draw_character_pixels` (`src/player.rs:898-1276`), sampled from
`Facing::{Down, Up, Left, Right}`. The 20x32 **8-direction, 13-clip** pack sprite
(`PlayerAnim`, `Dir8` in `src/player_art.rs`) is used only by the separate
*smooth-terrain world* runtime (`src/smooth_terrain/runtime.rs`, `anim.rs`).

Per the lead's correction, this slice ports the **fixed-scene player exactly**: the
procedural pixel function is the sprite, and the 8-dir pack is deferred to the world
phase. `player_art.gd` still ships a tolerant loader for the baked pack atlas/manifest
(section 7) so the later phase does not need a new art pipeline, but `player.gd` does
not use it.

## 2. Files and public API

### `godot/scripts/player.gd` — `class_name Player extends Node2D`

| member | meaning |
|---|---|
| `pos`, `prev_pos` | feet position in the 480x270 view (float, y down). Node `position` = `(round(pos.x), round(pos.y))`. |
| `facing` | `FACING_DOWN=0, FACING_UP=1, FACING_LEFT=2, FACING_RIGHT=3` (same values as `Facing::as_f32`, `src/player.rs:91-99`). |
| `walk_phase`, `swim_phase`, `jump_z`, `jump_vel`, `wading`, `swimming`, `in_water`, `wade_depth`, `sprinting`, `bob_px`, `moved_dist`, `elapsed` | the `PlayerState` fields the renderer/uniforms consume. |
| `idle_ripple_timer`, `was_in_water`, `was_swimming`, `scene_revision`, `step_wake_accum`, `trail_step_accum`, `afterimage_timer`, `step_left` | remaining `PlayerState` / trail state (same meanings). |
| `step(delta, input := {}, core := null)` | one tick. `delta` is clamped to 0.05 s for physics; `elapsed` uses the raw delta. `core` defaults to `water_core`, else dry flat land. |
| `char_info() -> Vector4` | `(view_x, view_y, in_water ? 1 : 0, facing 0..3)` — fixed-scene `CharReflectionUniform` layout (`src/player.rs:775-782`). |
| `char_anim() -> Vector4` | `(bob_px, walk_phase, jump_z, wade_depth)`. |
| `char_uniforms() -> Dictionary` | `{"char_info": Vector4, "char_anim": Vector4}`. |
| `shadow_info() -> Vector4` | `(view_x, view_y, 24.0, 7.0)`; while swimming `(view_x, view_y, 0.0, 0.0)` (cast shadow off, `src/player.rs:836-844`). Feeds `WorldFxLayer.update(..., player_info, ...)` → `u_player_info`. |
| `bind_core(core)` | sets `water_core`, arms the revision check. |
| `reset(start := (216, 82))` | state exactly as `spawn_player` (`src/player.rs:281-303`), e.g. on scene switch. Keeps `elapsed`, `scene_revision`. |
| `auto_step` | default `true`: `_physics_process(delta)` polls **physical** keys W/A/S/D + arrows, Shift, Space (edge-detected) and calls `step(delta, live_input, water_core)`. Set `false` in tests. |
| `sprite`, `shadow_sprite` | child `Sprite2D`s (created in `_ready()`); `Sprite` draws above `Shadow`. |
| `sprite_pixels() -> PackedByteArray` | RGBA8 pixels (20x28) most recently uploaded to the sprite. |

Signals (render-only events the Rust code pushes into other plugins; safe to ignore):
`splash(view_x, view_y, count, speed)` (`SplashBurstEvent`), `startle(view_x, view_y, radius)`
(`FishStartleQueue`), `trail_step(foot_pos, side, in_water, swimming, wading, sprinting)`
(footprint/dust accumulation interval crossed), `afterimage(view_pos, in_water, jump_z)`
(sprint/air afterimage cadence 0.085 s).

Static helpers (pure, directly testable): `water_posture(depth)`, `water_speed_mult(posture,
depth)`, `depth_water_tint(depth)`, `shadow_level(jump_z)`, `scene_start(scene_kind)`,
`draw_character_pixels(facing, walk_phase, swim_phase, wading, swimming, wade_depth,
airborne, elapsed) -> PackedByteArray` (20x28 RGBA8, zero-filled, exact Rust port).

`input` dictionary (all optional): `"left"`, `"right"`, `"up"`, `"down"` (bool raw axis),
`"dir"` (Vector2 added to the axis), `"sprint"` (bool), `"jump"` (bool, **edge** — pressed
this tick; the live poller edge-detects Space).

`water_core` is duck-typed:
* required: `wading_depth(x, y) -> float`, `can_player_enter(x, y) -> bool`
  (`WaterCore`: `rust_core/src/lib.rs:236-252`); a null core or one missing these falls
  back to dry flat land;
* optional: `inject_disturbance_view(x, y, radius, strength)`,
  `inject_wake_segment(x0, y0, x1, y1, radius, strength)` (sim cells, ints),
  `revision()` + `scene_kind()` (teleport to `scene_start` on change),
  `sample_flow_view(x, y)` + `scene_kind()` (river current; needs `beach_shore_y(x)` and
  `elapsed()` for the beach surge) — inactive until the extension exposes them.

### `godot/scripts/player_art.gd`

* `shadow_frame(level) -> PackedByteArray` — exact port of `player_art::shadow_frame`
  (`src/player_art.rs:321-357`): 18x6 / 14x5 / 10x4, RGB [12,18,28], alpha 104/76/44.
* `shadow_textures() -> Array[ImageTexture]` — the three contact-shadow textures, loaded
  from the baked golden PNGs (`res://assets/player/shadow_*.png` or
  `res://tests/golden/player/shadow_*.png`) when present, else built from `shadow_frame`
  (identical bytes — asserted when the goldens exist).
* Pack-atlas helpers for the later 8-dir phase: `load_manifest(path := "")`,
  `cell_size(m)`, `atlas_grid(m)`, `anims_list(m)`, `clip_frames(m, name)`,
  `frame_region(m, anim, dir_index, frame)`, `atlas_texture(m)` (section 7).

## 3. Rules implemented (source references)

All line numbers are in `src/player.rs` unless noted. Port order follows
`move_and_splash_player` (`347-783`).

| Rule | Bevy source | Godot |
|---|---|---|
| Tick clamp `dt = min(delta, 0.05)`, `elapsed` unclamped | 360, 894 | `step()`; `elapsed += raw_dt` |
| Scene revision change → teleport to scene start, clear jump/water/swim_phase | 361-374 | `_maybe_follow_scene()` (clears `jump_z/vel, wading, swimming, was_*, wade_depth, swim_phase, in_water, bob_px, moved_dist`; keeps facing/walk_phase) |
| Input axes W/A/S/D + arrows, normalise if non-zero | 375-391 | `step()` |
| Facing: if `abs(dx) >= abs(dy)` Left/Right, else Up/Down | 392-405 | `step()` (ties go to x) |
| Sprint = Shift | 407-408 | `input.sprint` |
| `wade_d = wading_depth(pos)`, posture, `in_water_now = posture != Dry && jump_z <= 0.5`, `swimming_now = posture == Swim && jump_z <= 0.5` | 409-412 | `step()` |
| Speed 68 / 104, `× water_speed_mult` when `in_water_now` | 414-421 | `step()`; `water_speed_mult` port 53-65 (Dry 1.0, Ankle .86, Knee .72, Waist `0.66-0.11*t`, Swim .68) |
| `step = (dir.x*speed*dt, dir.y*speed*0.72*dt)` | 423-424 | `step_vec`, `Y_STEP_FACTOR` |
| River current push (`sample_flow_view`, `RIVER_FLOW_MAX_PX_PER_SEC=34`, factor .56 swimming else .18+.28*depth/.36) | 425-437 | **guarded** (`core.has_method("sample_flow_view")` + `scene_kind()==1`), dormant on current WaterCore |
| Beach surge push (`beach_shore_y`, `BEACH_WAVE_*`, `BEACH_SURGE_MAX=18`) | 438-457 | **guarded** (`sample_flow_view` + `beach_shore_y` + `scene_kind()==2`), dormant |
| Axis-separated move, each axis only if `can_player_enter(nx, pos.y)` / `(pos.x, ny)`; `moved_dist += abs(step_axis)` | 459-473 | `step()` |
| `move_dir` (or (1,0) if <0.001), `perp = (-my, mx)` | 475-481 | `step()` (used for trail step position) |
| `walk_phase += dt*(sprint?14:9.5)` when moved; `swim_phase += dt*(sprint?9.8:6.2)` when swimming_now; else `walk_phase=0`, `swim_phase += dt*2.1` when swimming_now | 483-494 | `step()` |
| Jump only if Space just pressed and `jump_z <= 0.01`: `jump_vel = 48 if swimming_now else 78`; gravity 250; land at `jump_z <= 0` → zero both; `just_landed = was_airborne && jump_z == 0` | 496-508 | `step()` (`input.jump` edge) |
| Post-move water: `in_water_after = posture != Dry && jump_z <= 2.0`, `swimming = posture == Swim && jump_z <= 2.0`, `wading = in_water_after && !swimming`, `wade_depth = depth if in_water_after else 0` | 510-515 | `step()` |
| Wake segment when `in_water_after && moved > 0.12`: radius `2.6*1.12` swimming else `2.6*(0.78+0.25*d/0.36)`; strength `-0.98 * {swim sprint .64, swim walk .44, wade sprint .48, wade walk .30}`; endpoints `prev_pos - move_dir` → `pos - move_dir`, `view_to_sim` then round to i32 | 528-557 | `step()`; `view_to_sim = *0.5` (480x270→240x135, `src/water.rs:3266-3271`) |
| Idle treading ripple when no movement and swimming: timer starts 0.45, reload 0.65, disturbance `(x, y-1, CLICK*0.56, CLICK*0.20)` = `(2.128, -0.52)` | 288, 558-570 | `step()` |
| Entering water `!was_in_water`: disturbance `(x, y, CLICK*0.68, CLICK*0.46)` = `(2.584, -1.196)` + splash burst (4, 24.0) | 572-585 | `step()` + `splash` signal |
| Wading→swimming `swimming && !was_swimming`: `(CLICK*0.90, CLICK*0.58)` = `(3.42, -1.508)` + burst (6, 28.0) | 586-601 | `step()` + `splash` signal |
| `just_landed` in water: `(CLICK*1.25, CLICK*1.35)` = `(4.75, -3.51)` + burst (12, 48.0) + fish startle (radius 78) | 602-617 | `step()` + `splash` / `startle` signals |
| `was_in_water = in_water_after`, `was_swimming = swimming` | 764-765 | `step()` |
| `bob_px`: swimming & `jump_z == 0` → `sin(swim_phase) > 0.35 ? 1 : 0`; else moved & `jump_z == 0` → `round(|sin(2*walk_phase)|)`; else 0 | 767-773 | `step()` |
| `char_refl` fields (x, y, wading=in_water_after, wade_depth, facing, bob, walk_phase, jump_height) | 775-782 | `char_info()`, `char_anim()` |
| Contact shadow level: `>7.5 → 2`, `>2.5 → 1`, else 0; hidden while `swimming` | 164-179 | `shadow_level()`, `_sync_visuals()` |
| Shadow sprite position: `(round(pos.x), round(pos.y) + 1)`; occluder height 24 / radius 7, both 0 while swimming | 184-189, 826-866 | `_sync_visuals()`, `shadow_info()` |
| Sprite: centre `(round(pos.x), round(pos.y) - 14 - round(jump_z))`; `airborne = jump_z > 0.8`; repaint every tick | 868-896 | `_sync_visuals()` |
| Procedural sprite (swim pose with submerged torso, arms, bow wave; dry/wade pose with sink, stride, waterline tint/wobble, meniscus, boots, satchel/tunic, face) | 898-1276 | `draw_character_pixels()` (+`_draw_face`, `_blend_px`, `_set_px`, `_submerge_px_style`) |
| Movement trails: step interval 7.5 / sprint 5.5 / wading 4.0-5.5 / swimming 3.5-4.8 px, afterimage every 0.085 s while sprinting+moving or `jump_z > 1.5`; dust/prints/foam are particle work | 623-762 | accumulators kept; `trail_step` / `afterimage` signals (see §6) |
| `PlayerShadowOccluder` → world shadow mask | `src/world_fx.rs:154-159, 451-453` | `shadow_info()` |

Facing value in the shader: the fixed-scene paths of `src/water_pixel.wesl` and
`godot/shaders/water_pixel.gdshader` never read `char_info.w` (grep: only the *world*
wake path, `water_pixel.gdshader:2410-2417` / `water_pixel.wesl:2472-2476`, which expects
Dir8 0..7). So writing `Facing 0..3` is faithful and visually inert in the fixed scenes;
`char_info.w` is kept 0..3 exactly as `Facing::as_f32` writes it.

## 4. Constants (single source: `player.gd` top + `water.rs`)

`SPRITE_W=20, SPRITE_H=28`, `VIEW 480x270`, `SIM 240x135`, `WALK 68`, `SPRINT 104`,
`SWIM ×0.68`, y factor `0.72`, `JUMP 78` / swim jump `48`, `GRAVITY 250`, dt clamp `0.05`,
phase rates `9.5 / 14 / 6.2 / 9.8 / 2.1`, `MAX_WADE_DEPTH 0.36`, ankle `<=0.14`, knee
`<=0.25`, dry `<=0.001`, shadow body `24`, foot radius `7`, `CLICK_SPLASH (3.8, -2.6)`,
`DRAG_WAKE (2.6, -0.98)`, idle ripple `0.45`/`0.65`, afterimage `0.085`,
snake: `RIVER_FLOW_MAX 34`, `BEACH_SURGE_MAX 18`, `BEACH_WAVE_SPEED 1.85`,
`BEACH_WAVE_FREQ 0.31`, `BEACH_WAVE_SHOAL_POW 0.82`, shadow levels `2.5 / 7.5`.
Scene starts: Cenote (72,162), River (112,224), Beach (216,82), Pond (240,236),
Swamp (240,246), Ocean (240,208).

## 5. Sprite pixel parity — how it was proven

* Extracted `Facing`, `WaterPosture`, `classify_water_posture`, `depth_water_tint`,
  `draw_character_pixels` verbatim from `src/player.rs` into a throw-away Rust binary and
  rendered **23 poses** (4 idle facings, walk/sprint frames, airborne, ankle/knee/waist
  wading at several depths/facings, swim moving/idle/up/left/right, swim-flagged airborne).
  SHA-256 of each 2240-byte buffer is pinned in `tests/test_player.gd` (`POSE_REFERENCE`).
* `tests/test_player.gd` recomputes `Player.draw_character_pixels` for all 23 poses:
  **all match byte-for-byte** (identical SHA-256; also verified with a direct memory diff
  during development: “mismatches=0”). Seven representative poses additionally assert
  the non-transparent bounds (e.g. dry idle x 3..16, y 2..26; swimming x 0..19, y 7..24)
  and sample pixels including translucent submerged rows (e.g. swim (7,24) = [20,56,76,56]).
* Ported Rust unit-test expectations (`wade_and_swim_sprite_rendering_all_facings`,
  `src/player.rs:1468-1500`): dry ≠ ankle ≠ waist ≠ swim; >10 translucent submerged
  pixels while swimming; all four facings render opaque pixels swimming and waist-deep;
  four idle facings distinct; contact-shadow rows 25/26 on the grounded sprite.
* `ImageTexture.get_image()` does not follow `ImageTexture.update()` — tests compare
  `Player.sprite_pixels()` and the internal `_sprite_img` instead; the live rendered
  capture (`godot --path godot -- --capture … --ticks 30`) was inspected and shows the
  hooded explorer + contact shadow on the Beach at (216, 82).
* Cost: ~0.25 ms per `draw_character_pixels` call (GDScript, headless measurement), i.e.
  well under 2 % of a 60 Hz frame; the pixel buffer is only re-uploaded when it changes.

## 6. Simplified / deferred

1. **Particle sprites** (dust puffs on grass, landing dust burst, sprint/air afterimage
   quads, boot prints, wake foam, sand grains) are spawned by Bevy code in `player.rs`
   (trail entities) and `WaterParticlesPlugin`. Not drawn here. The accumulators
   (`trail_step_accum`, `step_left`, `afterimage_timer`) and the exact intervals are kept,
   and signals (`splash`, `startle`, `trail_step`, `afterimage`) emit the same payloads
   for a future FX layer. Water disturbances themselves (portion of the wake/splash that
   lives in the wave PDE and the shader) are fully emitted.
2. **SplashBurstEvent / FishStartleQueue**: signals only (no particle system yet).
3. **River current & beach surge** (`sample_flow_view`, `beach_shore_y`, `elapsed`):
   code is present but guarded; current `WaterCore` exposes none of `sample_flow_view` /
   `beach_shore_y` / `view_kinds` (`rust_core/src/lib.rs`), so no push happens on
   River/Beach yet. Once added, the path activates without touching `player.gd`.
4. **Tile-aware trails**: Bevy samples `sim.view_kinds[vidx(round(pos))]` to pick
   grass/sand dust colours; not exposed by `WaterCore`; part of (1) anyway.
5. **`can_player_stand`** is not needed by the fixed player (Bevy's `player.rs` only uses
   `can_player_enter`); it is used by scene setup / world runtime.
6. **`step_wake_accum`** is vestigial in the Rust code (always reset to 0) and kept as a
   field for parity.
7. **8-dir pack art / 13-clip animator** (`smooth_terrain/anim.rs`) is intentionally not
   wired into this node (see §1). The world runtime's wade waterline crop
   (`wade_submerge_px` 1..10, `FLOAT_SUBMERGE_PX=11`, tinted submerged slice, `SwimIdle`/
   `Swim` clips) belongs to that later phase; `player_art.gd` already parses its atlas.
8. **Input polling** is physical-key based (WASD + arrows, Shift, Space), not InputMap
   actions, so it works without `project.godot` input definitions. `_physics_process` does
   not pause when the HUD toggles; any UI focus handling is `main.gd`'s concern.

## 7. 8-dir pack atlas / manifest (baked by reference-parity; world phase)

The reference dumper (`godot/tools/ref_dump`, `ref_dump player`) writes
`godot/tests/golden/player/`:

| file | contents |
|---|---|
| `atlas.png` | 120×3328 RGBA (6 columns × 104 rows), cell 20×32. **row = anim_index*8 + dir_index, col = frame**, unused cells transparent. |
| `atlas.rgba` | same pixels raw RGBA8 (1597440 bytes). |
| `manifest.json` | schema `pixel_water_sim.player_golden/v1`: `cell:[20,32]`, `dirs:[{index,name,is_back,is_diagonal}]`, `anims:[{name,index,frames,looping,base_offset_y,dirs,cell,sheet,frame_files_dir}]`, `atlas:{png:"atlas.png",w,h,cols:6,rows:104,cell_w,cell_h,sha256,…}`, `shadows:[{level,w,h,png,rgba,sha256,bytes}]`, `anim_order`. |
| `shadow_0/1/2.png` (+ `.rgba`) | 18×6, 14×5, 10×4 soft contact shadows. |
| `frames/<anim>/<dir>_<frame>.png` | 312 single frames (RGBA8, 20×32). |
| `sheets/<anim>.png` | 4× contact sheets: rows = 8 dirs, cols = frames, cell 80×128. |

Clip order / frame counts / looping (`PlayerAnim::ALL`, `src/player_art.rs:119-166`):

| # | clip | frames | looping | # | clip | frames | looping |
|---|---|---|---|---|---|---|---|
| 0 | Idle | 4 | yes | 7 | JumpRise | 1 | yes |
| 1 | IdleBlink | 1 | no | 8 | JumpApex | 1 | yes |
| 2 | IdleLook | 2 | no | 9 | JumpFall | 2 | yes |
| 3 | Walk | 6 | yes | 10 | Land | 2 | no |
| 4 | Run | 6 | yes | 11 | SwimIdle | 4 | yes |
| 5 | Turn | 2 | no | 12 | Swim | 6 | yes |
| 6 | JumpTakeoff | 2 | no | | | | |

Dir order (clockwise from Down, `Dir8::ALL`): `down`(0), `down_left`(1), `left`(2),
`up_left`(3), `up`(4), `up_right`(5), `right`(6), `down_right`(7). Anchor is
bottom-centre of the 20×32 cell (`base_offset_y = 0` for all clips in the current dump).

**Bake commands**
* Machine-readable (used by `player_art.gd`):
  `./godot/tools/ref_dump/target/release/ref_dump player` (or `cargo run --release
  --manifest-path godot/tools/ref_dump/Cargo.toml -- player`), output under
  `godot/tests/golden/player/`.
* Human previews: `cargo run --release --bin player_sheet` → `target/terrain_previews/`
  (`player_animation_sheet_1x.png`, `player_anim_*.png`, `player_water_sheet.png`).

**Loader contract** (`player_art.gd`): `load_manifest(path := "")` tries
`res://assets/player/player_manifest.json`, `res://assets/player/manifest.json`, then
`res://tests/golden/player/manifest.json` (or an explicit path). `frame_region(m, "Walk",
dir, frame)` returns `Rect2(frame*20, (anim_index*8 + dir)*32, 20, 32)` and wraps frame
indices modulo the clip's frame count; `atlas_texture(m)` loads the `atlas.png` beside the
manifest. To ship the pack art, copy `manifest.json` (as `player_manifest.json` or
`manifest.json`), `atlas.png` and optionally `shadow_*.png` into `godot/assets/player/`
and include those files in the export filter (they are loaded with `Image.load_png_from_buffer`,
so no `.import` step is required).

Shadow PNG loading in `player.gd` searches `res://assets/player/` first, then
`res://tests/golden/player/`; if neither exists the identical procedural
`shadow_frame()` bytes are used. **Recommendation:** copy `shadow_0..2.png` to
`godot/assets/player/` before release so the game does not depend on `tests/`; it is
cosmetic today because the bytes are identical.

## 8. Integration notes for `main.gd`

`main.gd` already wires the node (as of this writing: `_setup_player()` at ~line 202,
`_physics_process` ~236, `_update_all` ~254, `_push_player_uniforms` ~283,
`_switch_scene` ~307). The contract:

1. **Add**: `var p = load("res://scripts/player.gd").new()` under a `CanvasLayer(layer=4)`
   so it sits above the water canvas (layer 0) and the world-FX surface pass (layer 1),
   and below the world-FX shadow pass (layer 5) — this reproduces Bevy's z order
   (water < contact shadow 1.05 < trails 1.1 < afterimage 1.25 < sprite 1.5 < shadow pass).
   The node is self-contained: it creates its own `Sprite` and `Shadow` children in
   `_ready()`; do not add a `Sprite2D` yourself.
2. **Core**: `p.bind_core(core)` and leave `auto_step = true`; `_physics_process` then
   polls WASD/arrows, Shift, Space and calls `step(delta, input, core)`. Because the node
   is a descendant of Main, its `_physics_process` runs after Main's, so the core has
   already ticked this frame. (If you prefer manual driving, set `auto_step = false` and
   call `p.step(dt, {"left": …, "sprint": …, "jump": <edge>}, core)` yourself.)
3. **Scene switch/reset**: after `core.start()/switch_scene()`, call
   `p.reset(Player.scene_start(kind))` (or leave it: the revision check teleports on the
   next step because `bind_core`/`_maybe_follow_scene` compare `core.revision()`).
4. **Water shader uniforms**: every render frame,
   `var cu = p.char_uniforms(); water_canvas.set_char(cu["char_info"], cu["char_anim"])`.
   Layout is the fixed-scene one: `char_info=(x, y, in_water, facing 0..3)`,
   `char_anim=(bob_px, walk_phase, jump_height, wade_depth)`. (If a world/unified mode
   with `scene_mode == 6` is ever enabled, the shader's world branch instead wants
   `char_anim = (moving, stride_phase, jump, wade_depth)` and a Dir8 index in
   `char_info.w` — derive those from `moved_dist > 0`, `walk_phase`/`swim_phase` and the
   8-way direction of the input when that phase lands.)
5. **Shadow mask**: `player_info = p.shadow_info()` → `WorldFxLayer.update(...)`'s
   `player_info` parameter; it is `(x, y, 24, 7)` on land/shallow water, `(x, y, 0, 0)`
   while swimming (the mask shader only draws when `z > 0.5 && w > 0.5`). The local
   contact shadow (golden `shadow_0..2.png`) is handled entirely inside the player node.
6. **FX hooks (optional)**: connect `p.splash`, `p.startle`, `p.trail_step`,
   `p.afterimage` when the particle layer lands; payloads mirror `SplashBurstEvent`
   (`view_x, view_y, count, speed`), fish startle (`x, y, radius=78`), trail step
   (`foot_pos, side ±1, in_water, swimming, wading, sprinting`) and afterimage cadence.
7. **Captures**: `--ticks N` fast-forwards `core` without stepping the player; the
   player stays at the scene start idling in place (water entry splash may differ from a
   real run). For a deterministic mid-walk capture, drive `p.step(1/60, input, core)` per
   simulated tick or set `auto_step = false` and script the steps.

## 9. Tests

```
godot --headless --path godot --script res://tests/test_player.gd
```

* Result in the real project: **PLAYER TEST: 269 passed, 0 failed** (exit 0).
* Result in a bare `/tmp` project (only `scripts/player.gd`, `scripts/player_art.gd`,
  `tests/test_player.gd`, minimal `project.godot`, no golden dump): **242 passed, 0
  failed** — procedural shadow fallback exercised, pack-atlas checks skipped.
* Coverage: constants & rule functions; movement (68/104/0.72/diagonal/dt clamp/depth
  bands/swim); blocking & axis sliding; jump (78/48, apex, airtime, held key, landing
  splash); facing; wake/ripple/splash cadence & payloads (incl. wading→swim transition,
  treading period, dry-land silence, signals); uniforms & bob; scene revision; pixel
  parity (23 SHA-256 + non-transparent bounds/sample pixels of 7 poses + Rust test
  expectations); shadow frames (procedural vs golden);
  node visuals (children, snapping, shadow swaps 18x6→14x5→10x4, hidden while swimming,
  uploaded pixels == draw_character_pixels); pack atlas loader (manifest, regions, atlas
  cell vs single frame, unused cells, tolerant minimal manifest).
* `test_pipeline.gd` / `check_shaders.gd` / `test_hud.gd` are untouched by this work;
  `godot --headless --path godot --quit-after 12` runs the assembled scene without errors.

## 10. Open issues / follow-ups

1. River/beach current push is dormant until `WaterCore` exposes `sample_flow_view(x,y)`
   (and `beach_shore_y(x)`) — `rust_core/src/lib.rs` currently has neither.
2. Particle/trail visuals (dust, afterimage, footprints, wake foam) are signals only;
   schedule with the particle phase. Water wave/splash/ripple injection is complete.
3. Pack 8-dir art (`player_art.gd` loader + atlas) is ready but unused until the
   smooth-terrain world phase.
4. Golden shadow PNGs live under `tests/golden/player`; consider copying them to
   `godot/assets/player/` for release (procedural fallback is byte-identical anyway).
5. Headless tests cannot read back `ImageTexture` pixels after `update()`; visual
   upload was verified through a real rendered capture instead. If a pixel-exact
   in-engine assertion is ever needed, compare with `sprite_pixels()`.
